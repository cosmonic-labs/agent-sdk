//! The workload's tools: what the host offers, making a call the model asks
//! for, and its output as text.

use crate::agent::inference_types::{
    AssistantContent, AssistantMessage, Attachment, ToolCall, ToolDef, ToolOutput, ToolResult,
};
use crate::agent::tool_types::{CallError, ListError, OutcomeError};
use crate::agent::tools;
use crate::conversation::StoredResult;
use crate::describe::Describe;
use crate::events::Events;
use crate::journal::{
    Journal, OP_KIND, OP_RESULT_KIND, Op, OpResult, STEP_KIND, Step, arguments_value, entry,
};

/// What the host offers: the tools as the model sees them, and what each
/// one's provider says about being read only.
#[derive(Default)]
pub(crate) struct Offered {
    pub(crate) defs: Vec<ToolDef>,
    /// Each tool's `read-only` annotation, in the order of `defs`.
    read_only: Vec<Option<bool>>,
}

/// One listed tool as the model sees it, with its `read-only` annotation.
pub(crate) type Listed = (ToolDef, Option<bool>);

impl Offered {
    fn new(listed: Vec<Listed>) -> Self {
        let (defs, read_only) = listed.into_iter().unzip();
        Self { defs, read_only }
    }

    /// What the host lists now, in the order this offer had it: a tool still
    /// listed keeps its place, with the definition just listed, a newly
    /// listed tool goes at the end, and a tool no longer listed drops out.
    /// So a list that has not changed gives the model the same definitions,
    /// byte for byte, and the prompt prefix a provider cached for them still
    /// matches.
    pub(crate) fn relisted(self, listed: Vec<Listed>) -> Self {
        let previous: Vec<Listed> = self.defs.into_iter().zip(self.read_only).collect();
        Self::new(in_stable_order(&previous, listed, |(def, _)| &def.name))
    }

    /// The `read-only` annotation of the tool by this name: `Some(true)` only
    /// when every tool offered by that name says so, and `None` when none is
    /// offered by that name.
    fn read_only(&self, name: &str) -> Option<bool> {
        let mut flags = self
            .defs
            .iter()
            .zip(&self.read_only)
            .filter(|(def, _)| def.name == name)
            .map(|(_, flag)| flag);
        let first = *flags.next()?;
        flags.fold(first, |all, flag| match (all, flag) {
            (Some(true), Some(true)) => Some(true),
            (Some(true), other) => *other,
            (all, _) => all,
        })
    }
}

/// `listed` in the order of `previous`: each tool in `previous` that is
/// still listed keeps its place and takes its listed form, then the tools
/// `previous` did not have follow in the order listed. Tools are matched by
/// name and, when a name repeats, by which of that name they are.
pub(crate) fn in_stable_order<T>(
    previous: &[T],
    listed: Vec<T>,
    name: impl Fn(&T) -> &str,
) -> Vec<T> {
    // Each tool's name, and how many tools by that name came before it.
    fn keys<T>(items: &[T], name: &impl Fn(&T) -> &str) -> Vec<(String, usize)> {
        let mut seen = std::collections::HashMap::<&str, usize>::new();
        items
            .iter()
            .map(|item| {
                let n = name(item);
                let count = seen.entry(n).or_default();
                *count += 1;
                (n.to_string(), *count)
            })
            .collect()
    }
    let listed_keys = keys(&listed, &name);
    let mut left: Vec<Option<T>> = listed.into_iter().map(Some).collect();
    let mut ordered = Vec::with_capacity(left.len());
    for key in keys(previous, &name) {
        let kept = listed_keys
            .iter()
            .position(|k| *k == key)
            .and_then(|i| left.get_mut(i))
            .and_then(Option::take);
        ordered.extend(kept);
    }
    ordered.extend(left.into_iter().flatten());
    ordered
}

/// What the host offers, described to the model as the provider describes
/// it. Empty when the workload grants no tools; an error when listing failed,
/// which the run records before it carries on without tools.
pub(crate) async fn offered_tools() -> Result<Offered, ListError> {
    listed_tools().await.map(Offered::new)
}

/// The tools the host lists now, in its order.
pub(crate) async fn listed_tools() -> Result<Vec<Listed>, ListError> {
    Ok(tools::list()
        .await?
        .into_iter()
        .map(|t| {
            let read_only = t.annotations.read_only;
            let def = ToolDef {
                name: t.name,
                title: t.title,
                description: t.description,
                input: t.input,
                output_schema: t.output_schema,
            };
            (def, read_only)
        })
        .collect())
}

/// Whether a call error stops the run. An unknown outcome does, so the run
/// never goes past a call that may have taken effect, with one exception: a
/// timeout on a tool whose provider says it is read only. That claim is taken
/// at its word (it is the provider's, unchecked), so the model reads the
/// timeout and can ask for less. A missing `read-only` annotation counts as
/// not read only.
fn stops_the_run(error: &CallError, read_only: Option<bool>) -> bool {
    match error {
        CallError::NotDispatched(_) => false,
        CallError::OutcomeUnknown(OutcomeError::TimedOut) => read_only != Some(true),
        CallError::OutcomeUnknown(_) => true,
    }
}

/// How one tool call ended, for the run.
pub(crate) enum Called {
    Done(ToolResult),
    /// The journal moved on under this run; it stops before the next call.
    Superseded,
    /// The driver dropped the event stream after the call returned.
    Gone,
    /// Whether the call took effect is unknown. The run stops here, before
    /// the model can ask for it again and before the stored conversation
    /// moves past it: a person resolves it.
    Unresolved(String),
}

/// Make one tool call the model asked for, recorded around the dispatch: the
/// op before, so a restart knows it may have happened, and the result after.
pub(crate) async fn call_tool(
    events: &mut Events,
    journal: &mut Journal,
    offered: &Offered,
    call: &ToolCall,
    run: &str,
) -> Called {
    let op = Op {
        op: &call.id,
        target: "tool",
        name: &call.name,
        arguments: Some(arguments_value(&call.arguments)),
    };
    if journal.append(vec![entry(OP_KIND, &op)]).await.is_err() {
        return Called::Superseded;
    }

    let mut unresolved = None;
    let (output, is_error, outcome) = match tools::call(call.clone()).await {
        Ok(r) if r.is_error => (r.output, true, "failed"),
        Ok(r) => (r.output, false, "succeeded"),
        // Not made: the model gets the reason, so it can try again. The
        // session conventions (`agent.op-result.v1` in `session`) have
        // recorded a call that was not dispatched as cancelled since
        // cosmonic:agent 0.3.0, and `not-dispatched` (0.4.0) is how an agent
        // knows; failed is for a call that returned.
        Err(e @ CallError::NotDispatched(_)) => {
            (vec![ToolOutput::Text(e.describe())], true, "cancelled")
        }
        // Made, or perhaps made, and whether it took effect is not known.
        // The session conventions say never to advance state past it.
        Err(e) if stops_the_run(&e, offered.read_only(&call.name)) => {
            let why = e.describe();
            unresolved = Some(why.clone());
            (vec![ToolOutput::Text(why)], true, "unresolved")
        }
        // A read-only tool that timed out: nothing to resolve, so it is
        // closed as failed and the model reads the timeout.
        Err(e) => (vec![ToolOutput::Text(e.describe())], true, "failed"),
    };
    let text = output_text(&output);
    let names = [call.name.as_str()];
    let response = Step {
        role: "tool",
        text: &text,
        blocks: &["toolResponse"],
        tools: &names,
        run: Some(run),
    };
    let entries = vec![
        entry(
            OP_RESULT_KIND,
            &OpResult {
                op: &call.id,
                outcome,
            },
        ),
        entry(STEP_KIND, &response),
    ];
    let seq = journal.record(entries).await;
    let result = ToolResult {
        call_id: call.id.clone(),
        output,
        is_error,
    };
    if !events.tools(vec![result.clone()], seq).await {
        return Called::Gone;
    }
    match unresolved {
        Some(why) => Called::Unresolved(format!(
            "the {} tool call {} stopped the run: {why}. It was not made again; check \
             whether it took effect before asking again",
            call.name, call.id
        )),
        None => Called::Done(result),
    }
}

/// A tool call the run will not make because its time limit passed: no op,
/// since nothing was dispatched, but a tool step and an error result, so the
/// person sees why and the stored conversation has a result for every call.
pub(crate) async fn skip_tool(
    events: &mut Events,
    journal: &mut Journal,
    call: &ToolCall,
    run: &str,
) -> Called {
    let text = "Not called: the run's time limit passed.";
    let names = [call.name.as_str()];
    let response = Step {
        role: "tool",
        text,
        blocks: &["toolResponse"],
        tools: &names,
        run: Some(run),
    };
    let seq = journal.record(vec![entry(STEP_KIND, &response)]).await;
    let result = ToolResult {
        call_id: call.id.clone(),
        output: vec![ToolOutput::Text(text.to_string())],
        is_error: true,
    };
    if !events.tools(vec![result.clone()], seq).await {
        return Called::Gone;
    }
    Called::Done(result)
}

/// The tool calls in a reply, in order.
pub(crate) fn tool_calls(message: &AssistantMessage) -> Vec<ToolCall> {
    message
        .content
        .iter()
        .filter_map(|part| match &part.content {
            AssistantContent::ToolUse(call) => Some(call.clone()),
            _ => None,
        })
        .collect()
}

/// A tool's output as text: the model sees attachments themselves, the
/// journal and the stored conversation a note naming each one.
fn output_text(output: &[ToolOutput]) -> String {
    output
        .iter()
        .map(|o| match o {
            ToolOutput::Text(text) => text.clone(),
            ToolOutput::Attachment(Attachment { media_type, .. }) => {
                format!("[{media_type} attachment]")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn stored_result(result: &ToolResult) -> StoredResult {
    StoredResult {
        call_id: result.call_id.clone(),
        text: output_text(&result.output),
        is_error: result.is_error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::inference_types::ToolInput;
    use crate::agent::tool_types::DispatchError;

    fn def(name: &str, description: &str) -> ToolDef {
        ToolDef {
            name: name.into(),
            title: None,
            description: description.into(),
            input: ToolInput::JsonSchema("{}".into()),
            output_schema: None,
        }
    }

    fn listed(tools: &[(&str, Option<bool>)]) -> Vec<Listed> {
        tools.iter().map(|(n, r)| (def(n, n), *r)).collect()
    }

    fn offered(tools: &[(&str, Option<bool>)]) -> Offered {
        Offered::new(listed(tools))
    }

    fn names(offered: &Offered) -> Vec<&str> {
        offered.defs.iter().map(|d| d.name.as_str()).collect()
    }

    /// Everything the model is given about each tool, as one string.
    fn sent(offered: &Offered) -> String {
        format!("{:?}", offered.defs)
    }

    #[test]
    fn a_read_only_tool_that_timed_out_does_not_stop_the_run() {
        let timed_out = CallError::OutcomeUnknown(OutcomeError::TimedOut);
        assert!(!stops_the_run(&timed_out, Some(true)));
    }

    #[test]
    fn a_tool_that_is_not_read_only_stops_the_run_when_it_times_out() {
        let timed_out = CallError::OutcomeUnknown(OutcomeError::TimedOut);
        assert!(stops_the_run(&timed_out, Some(false)));
    }

    #[test]
    fn a_tool_with_no_read_only_annotation_stops_the_run_when_it_times_out() {
        let timed_out = CallError::OutcomeUnknown(OutcomeError::TimedOut);
        assert!(stops_the_run(&timed_out, None));
        // Nor does a tool the host never offered count as read only.
        assert_eq!(offered(&[("grep", Some(true))]).read_only("rm"), None);
    }

    #[test]
    fn other_unknown_outcomes_stop_the_run_even_for_a_read_only_tool() {
        for e in [
            OutcomeError::Upstream("x".into()),
            OutcomeError::Cancelled,
            OutcomeError::Other("x".into()),
        ] {
            assert!(stops_the_run(&CallError::OutcomeUnknown(e), Some(true)));
        }
        let never = CallError::NotDispatched(DispatchError::TimedOut);
        assert!(!stops_the_run(&never, None));
    }

    #[test]
    fn a_name_is_read_only_only_if_every_tool_by_it_says_so() {
        assert_eq!(offered(&[("a", Some(true))]).read_only("a"), Some(true));
        for other in [Some(false), None] {
            let both = offered(&[("a", Some(true)), ("a", other)]);
            assert_ne!(both.read_only("a"), Some(true));
            let both = offered(&[("a", other), ("a", Some(true))]);
            assert_ne!(both.read_only("a"), Some(true));
        }
    }

    #[test]
    fn a_tool_added_between_model_calls_is_offered_next_at_the_end() {
        let before = offered(&[("read", Some(true)), ("grep", Some(true))]);
        let after = before.relisted(listed(&[
            ("write", Some(false)),
            ("read", Some(true)),
            ("grep", Some(true)),
        ]));
        assert_eq!(names(&after), ["read", "grep", "write"]);
        assert_eq!(after.read_only("write"), Some(false));
    }

    #[test]
    fn an_unchanged_list_gives_identical_definitions() {
        let before = offered(&[("read", Some(true)), ("grep", Some(true))]);
        let first = sent(&before);
        // The same tools, listed in another order.
        let after = before.relisted(listed(&[("grep", Some(true)), ("read", Some(true))]));
        assert_eq!(sent(&after), first);
    }

    #[test]
    fn a_removed_tool_drops_out_and_is_no_longer_read_only() {
        let before = offered(&[
            ("read", Some(true)),
            ("gone", Some(true)),
            ("grep", Some(true)),
        ]);
        let after = before.relisted(listed(&[("read", Some(true)), ("grep", Some(true))]));
        assert_eq!(names(&after), ["read", "grep"]);
        assert_eq!(after.read_only("gone"), None);
    }

    #[test]
    fn kept_tools_keep_their_places_and_take_the_listed_definition() {
        let before = Offered::new(vec![(def("a", "old"), Some(true)), (def("b", "b"), None)]);
        let listed = vec![
            (def("c", "c"), None),
            (def("b", "b"), None),
            (def("a", "new"), Some(true)),
        ];
        let after = before.relisted(listed);
        assert_eq!(names(&after), ["a", "b", "c"]);
        assert!(after.defs.first().is_some_and(|d| d.description == "new"));
    }

    #[test]
    fn tools_sharing_a_name_are_matched_in_turn() {
        let order = in_stable_order(
            &[("x", 1), ("y", 2), ("x", 3)],
            vec![("y", 2), ("x", 1), ("x", 3), ("x", 4)],
            |t| t.0,
        );
        assert_eq!(order, [("x", 1), ("y", 2), ("x", 3), ("x", 4)]);
    }
}
