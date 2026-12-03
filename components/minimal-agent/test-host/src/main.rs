//! Scripted end-to-end checks for minimal-agent's `cosmonic:agent/run`
//! export. Each run gets a fresh instance and only the host's session
//! survives, as on Cosmonic Desktop.
//!
//! cargo run -- ../target/wasm32-wasip2/release/minimal_agent.wasm
mod host;

use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use tokio::sync::{mpsc, oneshot};
use wasmtime::component::{
    Component, FutureConsumer, Linker, ResourceTable, Source, StreamConsumer, StreamResult,
};
use wasmtime::{Config, Engine, Store, StoreContextMut};
use wasmtime_wasi::WasiCtxBuilder;

use host::run_types::{
    Finish, ReplyPart, RunError, RunEvent, RunOptions, RunOutcome, StartError, StepContent,
};
use host::types::{Effort, Message, ToolArguments, ToolInput, UserMessage, UserPart};
use host::{MinimalAgent, Shared, State, lock};

/// Reads a run's events; with a limit, drops the stream after that many,
/// which is how a driver cancels a run.
struct EventSink {
    tx: mpsc::UnboundedSender<RunEvent>,
    limit: Option<usize>,
}

impl<D> StreamConsumer<D> for EventSink {
    type Item = RunEvent;
    fn poll_consume(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        mut store: StoreContextMut<D>,
        mut source: Source<'_, RunEvent>,
        _finish: bool,
    ) -> Poll<wasmtime::Result<StreamResult>> {
        let this = self.get_mut();
        while source.remaining(&mut store) > 0 {
            if this.limit == Some(0) {
                return Poll::Ready(Ok(StreamResult::Dropped));
            }
            let mut one = None;
            source.read(&mut store, &mut one)?;
            if let Some(ev) = one {
                let _ = this.tx.send(ev);
                this.limit = this.limit.map(|n| n.saturating_sub(1));
            }
        }
        Poll::Ready(Ok(StreamResult::Completed))
    }
}

type Outcome = std::result::Result<RunOutcome, RunError>;
struct OutcomeSink(Arc<Mutex<Option<oneshot::Sender<Outcome>>>>);

impl<D> FutureConsumer<D> for OutcomeSink {
    type Item = Outcome;
    fn poll_consume(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        store: StoreContextMut<D>,
        mut source: Source<'_, Outcome>,
        _finish: bool,
    ) -> Poll<wasmtime::Result<()>> {
        let mut one = None;
        source.read(store, &mut one)?;
        let tx = self.0.lock().ok().and_then(|mut tx| tx.take());
        if let (Some(v), Some(tx)) = (one, tx) {
            let _ = tx.send(v);
        }
        Poll::Ready(Ok(()))
    }
}

enum Ran {
    Started {
        events: Vec<RunEvent>,
        outcome: Outcome,
    },
    Refused(StartError),
}

/// How the driver asks for a run.
struct Ask<'a> {
    id: &'a str,
    text: &'a str,
    schema: Option<&'a str>,
    effort: Option<Effort>,
    max_steps: u32,
    /// Drop the event stream after this many events.
    limit: Option<usize>,
}

impl<'a> Ask<'a> {
    fn new(id: &'a str, text: &'a str) -> Self {
        Self {
            id,
            text,
            schema: None,
            effort: None,
            max_steps: 8,
            limit: None,
        }
    }
}

struct Fixture {
    engine: Engine,
    component: Component,
    linker: Linker<State>,
    host: Shared,
}

impl Fixture {
    fn new(path: &str) -> Result<Self> {
        let mut config = Config::new();
        config.wasm_component_model_async(true);
        let engine = Engine::new(&config)?;
        let component = Component::from_file(&engine, path)
            .map_err(|e| anyhow::anyhow!("loading {path}: {e}"))?;
        let mut linker = Linker::new(&engine);
        wasmtime_wasi::p2::add_to_linker_async(&mut linker)?;
        wasmtime_wasi::p3::add_to_linker(&mut linker)?;
        host::add_to_linker(&mut linker)?;
        Ok(Self {
            engine,
            component,
            linker,
            host: Shared::default(),
        })
    }

    fn host(&self) -> std::sync::MutexGuard<'_, host::Host> {
        lock(&self.host)
    }

    async fn run(&self, ask: Ask<'_>) -> Result<Ran> {
        let mut store = Store::new(
            &self.engine,
            State {
                table: ResourceTable::new(),
                wasi: WasiCtxBuilder::new().inherit_stderr().build(),
                host: self.host.clone(),
            },
        );
        let agent =
            MinimalAgent::instantiate_async(&mut store, &self.component, &self.linker).await?;
        let message = UserMessage {
            content: vec![UserPart::Text(ask.text.into())],
            name: None,
        };
        let options = RunOptions {
            run_id: ask.id.into(),
            instructions: Some("Be brief.".into()),
            schema: ask.schema.map(str::to_string),
            max_steps: Some(ask.max_steps),
            max_total_tokens: None,
            max_duration: Some(60_000_000_000),
            effort: ask.effort,
            trace_parent: None,
        };
        let limit = ask.limit;
        let ran = tokio::time::timeout(
            Duration::from_secs(60),
            store.run_concurrent(async |acc| -> Result<Ran> {
                let started = agent
                    .cosmonic_agent_run()
                    .call_run(acc, message, options)
                    .await?;
                let (events, outcome) = match started {
                    Ok(p) => p,
                    Err(e) => return Ok(Ran::Refused(e)),
                };
                let (tx, mut rx) = mpsc::unbounded_channel();
                let (otx, orx) = oneshot::channel();
                acc.with(|mut s| -> Result<()> {
                    events.pipe(&mut s, EventSink { tx, limit })?;
                    outcome.pipe(&mut s, OutcomeSink(Arc::new(Mutex::new(Some(otx)))))?;
                    Ok(())
                })?;
                let mut seen = Vec::new();
                while let Some(ev) = rx.recv().await {
                    seen.push(ev);
                }
                let outcome = orx
                    .await
                    .context("the outcome future closed without a value")?;
                Ok(Ran::Started {
                    events: seen,
                    outcome,
                })
            }),
        )
        .await
        .context("the run timed out")???;
        Ok(ran)
    }
}

fn started(ran: Ran) -> Result<(Vec<RunEvent>, RunOutcome)> {
    match ran {
        Ran::Started {
            events,
            outcome: Ok(outcome),
        } => Ok((events, outcome)),
        Ran::Started {
            outcome: Err(e), ..
        } => bail!("the run failed: {e:?}"),
        Ran::Refused(e) => bail!("the run did not start: {e:?}"),
    }
}

fn reply_text(outcome: &RunOutcome) -> String {
    outcome
        .reply
        .iter()
        .filter_map(|p| match p {
            ReplyPart::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .collect()
}

fn describe(ev: &RunEvent) -> String {
    match ev {
        RunEvent::TextDelta(t) => format!("text-delta {t:?}"),
        RunEvent::ReasoningDelta(t) => format!("reasoning-delta {t:?}"),
        RunEvent::Step(s) => {
            let what = match &s.content {
                StepContent::Assistant(m) => format!("assistant, {} parts", m.content.len()),
                StepContent::Tool(r) => format!("tool, {} results", r.len()),
                StepContent::Error(t) => format!("error {t:?}"),
                StepContent::User(_) | StepContent::Other(_) => "other".into(),
            };
            format!("step {what} (seq {:?})", s.seq)
        }
        RunEvent::Counts(c) => format!("counts steps={} tools={}", c.steps, c.tool_calls),
        RunEvent::Compacted(_) => "compacted".into(),
        RunEvent::Plan(_) => "plan".into(),
        RunEvent::Other(o) => format!("other {o}"),
    }
}

/// One run with a tool call: streamed deltas, the call through the host's
/// tools import, its output back to the model, and the journal around it.
async fn tool_turn(f: &Fixture) -> Result<()> {
    let (events, outcome) = started(f.run(Ask::new("r1", "echo hello")).await?)?;
    for ev in &events {
        println!("    {}", describe(ev));
    }
    ensure!(
        reply_text(&outcome) == "The tool said: hello",
        "reply: {:?}",
        outcome.reply
    );
    ensure!(matches!(outcome.finish, Finish::Done));
    ensure!(
        outcome.counts.steps == 2 && outcome.counts.tool_calls == 1,
        "counts {:?}",
        outcome.counts
    );
    ensure!(outcome.counts.usage.prompt_tokens == Some(200));
    ensure!(
        outcome
            .model
            .as_ref()
            .is_some_and(|m| m.alias == host::ALIAS && m.model == host::MODEL)
    );
    ensure!(
        events
            .iter()
            .any(|e| matches!(e, RunEvent::ReasoningDelta(t) if t == "Planning the call.")),
        "no reasoning delta"
    );
    ensure!(
        events
            .iter()
            .any(|e| matches!(e, RunEvent::TextDelta(t) if t == "Using the tool.")),
        "no text delta"
    );
    ensure!(
        events.iter().any(|e| matches!(e, RunEvent::Step(s)
            if s.seq.is_some()
                && matches!(&s.content, StepContent::Tool(r) if r.first().is_some_and(|r| r.call_id == "call-1")))),
        "no tool step with its journal seq"
    );
    ensure!(
        matches!(events.last(), Some(RunEvent::Step(s)) if matches!(s.content, StepContent::Assistant(_))),
        "the final reply is not the last event"
    );

    let host = f.host();
    ensure!(
        host.tool_calls.len() == 1 && host.tool_calls[0].name == "echo",
        "host tool calls: {:?}",
        host.tool_calls
    );
    ensure!(host.chats.len() == 2, "{} model calls", host.chats.len());
    let first = &host.chats[0];
    ensure!(
        first.tools
            == [
                "echo", "explode", "shout", "stall", "peek", "queue", "count"
            ],
        "tools offered: {:?}",
        first.tools
    );
    ensure!(
        matches!(&first.inputs[..], [
            ToolInput::JsonSchema(echo),
            ToolInput::JsonSchema(_),
            ToolInput::Text,
            ToolInput::JsonSchema(_),
            ToolInput::JsonSchema(_),
            ToolInput::JsonSchema(_),
            ToolInput::Grammar(count),
        ] if echo.contains("\"required\"") && count.definition == "[0-9]+"),
        "tool inputs not passed through: {:?}",
        first.inputs
    );
    ensure!(
        matches!(&first.messages[0], Message::System(s) if s == "Be brief."),
        "the driver's instructions come first"
    );
    ensure!(
        matches!(host.chats[1].messages.last(), Some(Message::Tool(r)) if r[0].call_id == "call-1" && !r[0].is_error)
    );

    let kinds = host.kinds(0);
    println!("    journal: {}", kinds.join(" "));
    ensure!(
        kinds
            == [
                "agent.step.v1",
                "agent.run.v1",
                "agent.op.v1",
                "agent.op-result.v1",
                "agent.step.v1",
                "agent.op.v1",
                "agent.op-result.v1",
                "agent.step.v1",
                "agent.op.v1",
                "agent.op-result.v1",
                "agent.step.v1",
                "agent.run-result.v1",
            ],
        "journal kinds"
    );
    let user = host.entries[0].json();
    ensure!(
        user["role"] == "user" && user["text"] == "echo hello" && user["run"] == "r1",
        "{user}"
    );
    let tool_op = host.entries[5].json();
    ensure!(
        tool_op["op"] == "call-1" && tool_op["arguments"]["text"] == "hello",
        "{tool_op}"
    );
    let result = host.entries.last().context("empty journal")?.json();
    ensure!(
        result["run"] == "r1" && result["outcome"] == "done" && result["finish"] == "done",
        "{result}"
    );
    let roles: Vec<String> = host
        .turns()
        .iter()
        .map(|t| t["role"].as_str().unwrap_or("?").to_string())
        .collect();
    ensure!(
        roles == ["user", "assistant", "tool", "assistant"],
        "stored turns: {roles:?}"
    );
    Ok(())
}

/// The next run, on a fresh instance, continues from the stored conversation.
async fn second_turn(f: &Fixture) -> Result<()> {
    let ask = Ask {
        effort: Some(Effort::Low),
        ..Ask::new("r2", "and now plain text")
    };
    let (_, outcome) = started(f.run(ask).await?)?;
    ensure!(
        reply_text(&outcome) == "Reply to: and now plain text",
        "reply: {:?}",
        outcome.reply
    );
    let host = f.host();
    let last = host.chats.last().context("no model call")?;
    // Instructions and system prompt, the first run's four messages, and this
    // one.
    ensure!(
        last.messages.len() == 7,
        "the model saw {} messages",
        last.messages.len()
    );
    ensure!(
        matches!(last.effort, Some(Effort::Low)),
        "effort: {:?}",
        last.effort
    );
    ensure!(host.turns().len() == 6);
    Ok(())
}

/// A repeated run id is refused before anything is written.
async fn duplicate(f: &Fixture) -> Result<()> {
    let before = f.host().entries.len();
    match f.run(Ask::new("r1", "echo again")).await? {
        Ran::Refused(StartError::Duplicate) => {}
        Ran::Refused(e) => bail!("expected duplicate, got {e:?}"),
        Ran::Started { .. } => bail!("a repeated run id started"),
    }
    ensure!(
        f.host().entries.len() == before,
        "a duplicate wrote to the session"
    );
    Ok(())
}

/// A message with no text is invalid input, and nothing is written.
async fn invalid(f: &Fixture) -> Result<()> {
    let before = f.host().entries.len();
    match f.run(Ask::new("r-empty", "   ")).await? {
        Ran::Refused(StartError::InvalidInput(_)) => {}
        Ran::Refused(e) => bail!("expected invalid-input, got {e:?}"),
        Ran::Started { .. } => bail!("an empty message started a run"),
    }
    ensure!(f.host().entries.len() == before);
    Ok(())
}

/// A request the model refuses fails the run as model-refused, recorded.
async fn refused(f: &Fixture) -> Result<()> {
    let from = f.host().entries.len();
    match f.run(Ask::new("r3", "refuse please")).await? {
        Ran::Started {
            outcome: Err(RunError::ModelRefused(_)),
            ..
        } => {}
        Ran::Started { outcome, .. } => bail!("expected model-refused, got {outcome:?}"),
        Ran::Refused(e) => bail!("did not start: {e:?}"),
    }
    let host = f.host();
    let result = host.entries.last().context("empty journal")?.json();
    ensure!(
        result["outcome"] == "failed" && result["error"] == "model-refused",
        "{result}"
    );
    let steps = host
        .kinds(from)
        .iter()
        .filter(|k| **k == "agent.step.v1")
        .count();
    ensure!(steps == 2, "the user and error steps, got {steps}");
    Ok(())
}

/// A reply the model declines finishes `refusal`, keeps the refusal text,
/// and carries no structured answer even when a schema was asked for.
async fn declined(f: &Fixture) -> Result<()> {
    let ask = Ask {
        schema: Some(r#"{"type": "object"}"#),
        ..Ask::new("r4", "decline this")
    };
    let (_, outcome) = started(f.run(ask).await?)?;
    ensure!(
        matches!(outcome.finish, Finish::Refusal),
        "finish: {:?}",
        outcome.finish
    );
    ensure!(
        matches!(outcome.reply.as_slice(), [ReplyPart::Refusal(t)] if t == "I can't help with that."),
        "reply: {:?}",
        outcome.reply
    );
    ensure!(outcome.structured.is_none());
    let result = f.host().entries.last().context("empty journal")?.json();
    ensure!(result["finish"] == "refusal", "{result}");
    Ok(())
}

/// With a schema and a model whose response formats are unknown, the
/// schema goes in the instructions once, minified, and the reply comes back
/// as structured JSON.
async fn schema(f: &Fixture) -> Result<()> {
    let ask = Ask {
        schema: Some(r#"{ "type": "object" }"#),
        ..Ask::new("r5", "json please")
    };
    let (_, outcome) = started(f.run(ask).await?)?;
    ensure!(
        outcome.structured.as_deref() == Some("{\"ok\": true}"),
        "structured: {:?}",
        outcome.structured
    );
    let first = f.host();
    let asked = first.chats.last().context("no model call")?;
    ensure!(
        matches!(&asked.messages[0], Message::System(s) if s.matches(r#"{"type":"object"}"#).count() == 1),
        "the minified schema is not in the instructions once"
    );
    ensure!(
        matches!(asked.response_format, host::types::ResponseFormat::Text),
        "response format: {:?}",
        asked.response_format
    );
    Ok(())
}

/// A model that takes a JSON Schema gets it as the response format, and the
/// instructions do not repeat it.
async fn native_schema(f: &Fixture) -> Result<()> {
    f.host().response_formats = Some(host::types::ResponseFormats::JSON_SCHEMA);
    let ask = Ask {
        schema: Some(r#"{ "type": "object" }"#),
        ..Ask::new("r5b", "json again")
    };
    let ran = f.run(ask).await;
    f.host().response_formats = None;
    let (_, outcome) = started(ran?)?;
    ensure!(
        outcome.structured.is_some(),
        "structured: {:?}",
        outcome.structured
    );
    let host = f.host();
    let asked = host.chats.last().context("no model call")?;
    ensure!(
        matches!(&asked.response_format, host::types::ResponseFormat::JsonSchema(s) if s == r#"{"type":"object"}"#),
        "response format: {:?}",
        asked.response_format
    );
    ensure!(
        matches!(&asked.messages[0], Message::System(s) if !s.contains("\"object\"")),
        "the instructions repeat the schema"
    );
    Ok(())
}

/// A provider that cannot enforce the schema answers `invalid-options`:
/// the call is made again with the schema in the instructions instead.
async fn refused_schema(f: &Fixture) -> Result<()> {
    {
        let mut host = f.host();
        host.response_formats = Some(host::types::ResponseFormats::JSON_SCHEMA);
        host.refuse_schema_with = Some("");
    }
    let ask = Ask {
        schema: Some(r#"{ "type": "object" }"#),
        ..Ask::new("r5d", "json once more")
    };
    let ran = f.run(ask).await;
    {
        let mut host = f.host();
        host.response_formats = None;
        host.refuse_schema_with = None;
    }
    let (_, outcome) = started(ran?)?;
    ensure!(
        outcome.structured.is_some(),
        "structured: {:?}",
        outcome.structured
    );
    ensure!(
        outcome.counts.steps == 1,
        "the refused call is not a step: {:?}",
        outcome.counts
    );
    let host = f.host();
    let [.., refused, asked] = host.chats.as_slice() else {
        bail!("expected two model calls");
    };
    ensure!(
        matches!(
            refused.response_format,
            host::types::ResponseFormat::JsonSchema(_)
        ),
        "first call: {:?}",
        refused.response_format
    );
    ensure!(
        matches!(asked.response_format, host::types::ResponseFormat::Text),
        "retry: {:?}",
        asked.response_format
    );
    ensure!(
        matches!(&asked.messages[0], Message::System(s) if s.contains(r#"{"type":"object"}"#)),
        "the retry's instructions do not carry the schema"
    );
    Ok(())
}

/// Run `ask` with the model taking a JSON Schema response format, and the
/// provider refusing a schema that contains `refuse` (any, when empty).
async fn with_native(f: &Fixture, refuse: Option<&'static str>, ask: Ask<'_>) -> Result<Ran> {
    {
        let mut host = f.host();
        host.response_formats = Some(host::types::ResponseFormats::JSON_SCHEMA);
        host.refuse_schema_with = refuse;
    }
    let ran = f.run(ask).await;
    let mut host = f.host();
    host.response_formats = None;
    host.refuse_schema_with = None;
    ran
}

/// A provider that refuses the schema for a size limit takes it once the
/// harness removes its size and range keywords: the response format stays
/// a JSON Schema, without them.
async fn refused_limits(f: &Fixture) -> Result<()> {
    let chats = f.host().chats.len();
    let ask = Ask {
        schema: Some(r#"{"type":"object","properties":{"a":{"type":"string","maxLength":5}}}"#),
        ..Ask::new("r5e", "json with limits")
    };
    let (_, outcome) = started(with_native(f, Some("maxLength"), ask).await?)?;
    ensure!(
        outcome.structured.is_some(),
        "structured: {:?}",
        outcome.structured
    );
    let host = f.host();
    let formats: Vec<_> = host.chats[chats..]
        .iter()
        .map(|c| &c.response_format)
        .collect();
    ensure!(
        matches!(formats.as_slice(), [
            host::types::ResponseFormat::JsonSchema(full),
            host::types::ResponseFormat::JsonSchema(fewer),
        ] if full.contains("maxLength") && fewer == r#"{"type":"object","properties":{"a":{"type":"string"}}}"#),
        "formats: {formats:?}"
    );
    Ok(())
}

/// After a fallback, every later call in the run sends text: one refused
/// call, then a tool call and the answer, both without a schema format.
async fn fallback_persists(f: &Fixture) -> Result<()> {
    let chats = f.host().chats.len();
    let ask = Ask {
        schema: Some(r#"{"type": "object"}"#),
        ..Ask::new("r5f", "echo hi")
    };
    let (_, outcome) = started(with_native(f, Some(""), ask).await?)?;
    ensure!(
        outcome.counts.tool_calls == 1 && outcome.counts.steps == 2,
        "counts: {:?}",
        outcome.counts
    );
    let host = f.host();
    let formats: Vec<_> = host.chats[chats..]
        .iter()
        .map(|c| &c.response_format)
        .collect();
    ensure!(
        matches!(
            formats.as_slice(),
            [
                host::types::ResponseFormat::JsonSchema(_),
                host::types::ResponseFormat::Text,
                host::types::ResponseFormat::Text,
            ]
        ),
        "formats: {formats:?}"
    );
    Ok(())
}

/// A native schema still lets the model call tools: every call carries the
/// schema format, and the tool runs.
async fn native_tool_call(f: &Fixture) -> Result<()> {
    let chats = f.host().chats.len();
    let ask = Ask {
        schema: Some(r#"{"type": "object"}"#),
        ..Ask::new("r5g", "echo native")
    };
    let (_, outcome) = started(with_native(f, None, ask).await?)?;
    ensure!(
        outcome.counts.tool_calls == 1,
        "counts: {:?}",
        outcome.counts
    );
    let host = f.host();
    ensure!(host.chats.len() - chats == 2, "two model calls");
    ensure!(
        host.chats[chats..].iter().all(|c| matches!(
            c.response_format,
            host::types::ResponseFormat::JsonSchema(_)
        )),
        "every call carries the schema"
    );
    Ok(())
}

/// An answer that did not parse stays in the conversation: the next run's
/// model call sees it, so a correction can refer to it.
async fn unparsed_kept(f: &Fixture) -> Result<()> {
    let chats = f.host().chats.len();
    started(
        f.run(Ask::new("r5h", "please correct your last answer"))
            .await?,
    )?;
    let host = f.host();
    let asked = host.chats.get(chats).context("no model call")?;
    ensure!(
        asked.messages.iter().any(
            |m| matches!(m, Message::Assistant(a) if format!("{a:?}").contains("Sure! Here it is"))
        ),
        "the earlier answer is not in the conversation"
    );
    Ok(())
}

/// An answer that does not parse as JSON is the driver's to judge: the run
/// ends done, with the reply and no structured value, and records it.
async fn unparsed(f: &Fixture) -> Result<()> {
    let ask = Ask {
        schema: Some(r#"{"type": "object"}"#),
        ..Ask::new("r5c", "not json")
    };
    let (_, outcome) = started(f.run(ask).await?)?;
    ensure!(
        matches!(outcome.finish, Finish::Done),
        "finish: {:?}",
        outcome.finish
    );
    ensure!(
        outcome.structured.is_none(),
        "structured: {:?}",
        outcome.structured
    );
    ensure!(
        matches!(outcome.reply.as_slice(), [ReplyPart::Text(t)] if t.starts_with("Sure!")),
        "reply: {:?}",
        outcome.reply
    );
    let result = f.host().entries.last().context("empty journal")?.json();
    ensure!(result["outcome"] == "done", "{result}");
    Ok(())
}

/// A reply that ends pause-turn is handed back and the model called again.
async fn paused(f: &Fixture) -> Result<()> {
    let (events, outcome) = started(f.run(Ask::new("r6", "pause for a moment")).await?)?;
    ensure!(
        reply_text(&outcome) == "Carrying on after the pause.",
        "reply: {:?}",
        outcome.reply
    );
    ensure!(
        outcome.counts.steps == 2,
        "two model calls: {:?}",
        outcome.counts
    );
    ensure!(matches!(outcome.finish, Finish::Done));
    let assistant_steps = events
        .iter()
        .filter(
            |e| matches!(e, RunEvent::Step(s) if matches!(s.content, StepContent::Assistant(_))),
        )
        .count();
    ensure!(
        assistant_steps == 2,
        "the paused reply and the final one, got {assistant_steps}"
    );
    let host = f.host();
    ensure!(
        matches!(
            host.chats.last().and_then(|c| c.messages.last()),
            Some(Message::Assistant(_))
        ),
        "the paused reply was not handed back"
    );
    Ok(())
}

/// Dropping the event stream cancels the run: it ends `cancelled`, recorded.
async fn cancelled(f: &Fixture) -> Result<()> {
    let ask = Ask {
        limit: Some(1),
        ..Ask::new("r7", "a long answer")
    };
    match f.run(ask).await? {
        Ran::Started {
            outcome: Err(RunError::Cancelled),
            ..
        } => {}
        Ran::Started { outcome, .. } => bail!("expected cancelled, got {outcome:?}"),
        Ran::Refused(e) => bail!("did not start: {e:?}"),
    }
    let host = f.host();
    let result = host.entries.last().context("empty journal")?.json();
    ensure!(
        result["run"] == "r7" && result["outcome"] == "cancelled",
        "{result}"
    );
    let op_result = host
        .entries
        .iter()
        .rev()
        .find(|e| e.kind == "agent.op-result.v1")
        .context("no op result")?
        .json();
    ensure!(op_result["outcome"] == "cancelled", "{op_result}");
    Ok(())
}

/// A plain text tool is offered as `text`, and the model's call reaches it
/// as text, verbatim, and is recorded as a JSON string.
async fn freeform(f: &Fixture) -> Result<()> {
    let from = f.host().entries.len();
    let (_, outcome) = started(f.run(Ask::new("r-shout", "shout quiet {words}")).await?)?;
    ensure!(
        reply_text(&outcome) == "The tool said: QUIET {WORDS}",
        "reply: {:?}",
        outcome.reply
    );
    let host = f.host();
    let call = host.tool_calls.last().context("no tool call")?;
    ensure!(
        call.name == "shout"
            && matches!(&call.arguments, ToolArguments::Text(t) if t == "quiet {words}"),
        "tool call: {call:?}"
    );
    let op = host.entries[from..]
        .iter()
        .map(|e| e.json())
        .find(|e| e["op"] == "call-shout")
        .context("no op entry for the call")?;
    ensure!(op["arguments"] == "quiet {words}", "{op}");
    Ok(())
}

/// A tool call whose outcome is unknown stops the run: it is recorded as
/// unresolved, the calls after it are not made, the model is not called
/// again, and the stored conversation does not move past it.
async fn unresolved(f: &Fixture) -> Result<()> {
    let (from, chats, calls, turns) = {
        let host = f.host();
        (
            host.entries.len(),
            host.chats.len(),
            host.tool_calls.len(),
            host.turns(),
        )
    };
    let events = match f.run(Ask::new("r-stall", "stall then echo")).await? {
        Ran::Started {
            events,
            outcome: Err(RunError::Failed(why)),
        } => {
            ensure!(why.contains("call-stall"), "failure: {why}");
            // The person reads what the model would: the call ran out of
            // time, and what to ask for instead.
            ensure!(
                why.contains("reached its time limit") && why.contains("ask for less"),
                "failure: {why}"
            );
            events
        }
        Ran::Started { outcome, .. } => bail!("expected failed, got {outcome:?}"),
        Ran::Refused(e) => bail!("did not start: {e:?}"),
    };
    let host = f.host();
    ensure!(
        host.chats.len() == chats + 1,
        "the model was called again after an unresolved call"
    );
    let made: Vec<&str> = host.tool_calls[calls..]
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    ensure!(made == ["stall"], "tool calls made: {made:?}");
    let entries: Vec<serde_json::Value> = host.entries[from..].iter().map(|e| e.json()).collect();
    let run = &host.entries[from..];
    let recorded = run
        .iter()
        .position(|e| {
            let j = e.json();
            j["op"] == "call-stall" && j["outcome"] == "unresolved"
        })
        .context("the call is not recorded as unresolved")?;
    // The tool result is journaled as the step after the op's result, and the
    // event carries that step's seq.
    let step = run[recorded..]
        .iter()
        .find(|e| e.kind == "agent.step.v1")
        .context("no journaled step for the unresolved call")?;
    ensure!(
        events.iter().any(|e| matches!(e, RunEvent::Step(s)
            if s.seq == Some(step.seq)
                && matches!(&s.content, StepContent::Tool(r)
                    if r.first().is_some_and(|r| r.call_id == "call-stall" && r.is_error
                        && tool_text(r).contains("may have done some or all of its work"))))),
        "no error tool step for the unresolved call at its journal seq"
    );
    ensure!(
        !entries.iter().any(|e| e["op"] == "call-after-stall"),
        "the call after it was recorded"
    );
    let result = entries.last().context("empty journal")?;
    ensure!(
        result["run"] == "r-stall" && result["outcome"] == "failed",
        "{result}"
    );
    ensure!(host.turns() == turns, "the stored conversation moved on");
    Ok(())
}

/// A tool call that timed out before it started had no effect, so the run
/// goes on: the call is closed as cancelled, and the model gets the timeout's
/// text, which tells it to ask for less rather than repeat the call.
async fn timed_out_before_start(f: &Fixture) -> Result<()> {
    let from = f.host().entries.len();
    let (events, outcome) = started(f.run(Ask::new("r-queue", "queue it")).await?)?;
    ensure!(
        matches!(outcome.finish, Finish::Done),
        "finish: {:?}",
        outcome.finish
    );
    let said = reply_text(&outcome);
    ensure!(
        said.contains("had no effect") && said.contains("Do not repeat the same call"),
        "reply: {said}"
    );
    ensure!(
        events.iter().any(|e| matches!(e, RunEvent::Step(s)
            if matches!(&s.content, StepContent::Tool(r)
                if r.first().is_some_and(|r| r.call_id == "call-queue" && r.is_error)))),
        "no error tool step for the call"
    );
    ensure!(
        f.host().entries[from..].iter().any(|e| {
            let j = e.json();
            j["op"] == "call-queue" && j["outcome"] == "cancelled"
        }),
        "the call is not closed as cancelled"
    );
    Ok(())
}

/// A read-only tool that timed out has no effects to resolve, so the run goes
/// on: the call is closed as failed, the model gets the timeout's text, and
/// the stored conversation moves on.
async fn read_only_timed_out(f: &Fixture) -> Result<()> {
    let (from, turns) = {
        let host = f.host();
        (host.entries.len(), host.turns().len())
    };
    let (events, outcome) = started(f.run(Ask::new("r-peek", "peek at it")).await?)?;
    ensure!(
        matches!(outcome.finish, Finish::Done),
        "finish: {:?}",
        outcome.finish
    );
    let said = reply_text(&outcome);
    ensure!(
        said.contains("may have done some or all of its work")
            && said.contains("Do not repeat the same call"),
        "reply: {said}"
    );
    ensure!(
        events.iter().any(|e| matches!(e, RunEvent::Step(s)
            if matches!(&s.content, StepContent::Tool(r)
                if r.first().is_some_and(|r| r.call_id == "call-peek" && r.is_error
                    && tool_text(r).contains("Do not repeat the same call"))))),
        "no error tool step with the timeout's text for the call"
    );
    let host = f.host();
    ensure!(
        host.entries[from..].iter().any(|e| {
            let j = e.json();
            j["op"] == "call-peek" && j["outcome"] == "failed"
        }),
        "the call is not closed as failed"
    );
    let stored = host.turns();
    ensure!(
        stored.len() > turns,
        "the stored conversation did not move on"
    );
    ensure!(
        stored[turns..]
            .iter()
            .any(|t| t["results"].as_array().is_some_and(|rs| rs
                .iter()
                .any(|r| r["call_id"] == "call-peek"
                    && r["is_error"] == true
                    && r["text"].as_str().is_some_and(|t| t.contains("time limit"))))),
        "the stored conversation has no error result for the call"
    );
    Ok(())
}

/// A tool result's text parts, joined.
fn tool_text(r: &host::types::ToolResult) -> String {
    r.output
        .iter()
        .filter_map(|o| match o {
            host::types::ToolOutput::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A request too long for the model's context is retried once with a
/// shorter conversation, but never past the run's step limit.
async fn too_long_at_the_limit(f: &Fixture) -> Result<()> {
    let chats = f.host().chats.len();
    let ask = Ask {
        max_steps: 1,
        ..Ask::new("r-long", "too long for one step")
    };
    let outcome = match f.run(ask).await? {
        Ran::Started { outcome, .. } => outcome,
        Ran::Refused(e) => bail!("did not start: {e:?}"),
    };
    let calls = f.host().chats.len() - chats;
    ensure!(calls == 1, "{calls} model calls with max-steps 1");
    ensure!(
        matches!(outcome, Err(RunError::ModelRefused(_))),
        "expected model-refused, got {outcome:?}"
    );
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "../target/wasm32-wasip2/release/minimal_agent.wasm".into());
    let f = Fixture::new(&path)?;
    // The schema cases' own session, so their runs leave the others'
    // conversation as it was.
    let schemas = Fixture::new(&path)?;
    let checks: [(&str, _); 21] = [
        ("a run with a tool call", tool_turn(&f).await),
        ("the next run continues", second_turn(&f).await),
        ("a repeated run id is a duplicate", duplicate(&f).await),
        ("an empty message is invalid input", invalid(&f).await),
        ("a refused request fails the run", refused(&f).await),
        ("a declined reply finishes refusal", declined(&f).await),
        ("a schema gives a structured reply", schema(&f).await),
        (
            "a native schema is the response format",
            native_schema(&schemas).await,
        ),
        (
            "a refused schema falls back to the instructions",
            refused_schema(&schemas).await,
        ),
        (
            "a schema refused for its limits is retried without them",
            refused_limits(&schemas).await,
        ),
        (
            "a fallback lasts for the rest of the run",
            fallback_persists(&schemas).await,
        ),
        (
            "a native schema still allows tool calls",
            native_tool_call(&schemas).await,
        ),
        (
            "an answer that does not parse ends done",
            unparsed(&schemas).await,
        ),
        (
            "an answer that did not parse stays in the conversation",
            unparsed_kept(&schemas).await,
        ),
        ("a paused reply is continued", paused(&f).await),
        ("a freeform tool gets its text", freeform(&f).await),
        ("dropping the events cancels", cancelled(&f).await),
        (
            "an unknown tool outcome stops the run",
            unresolved(&f).await,
        ),
        (
            "a timeout before a call starts goes back to the model",
            timed_out_before_start(&f).await,
        ),
        (
            "a read-only tool's timeout goes back to the model",
            read_only_timed_out(&f).await,
        ),
        (
            "a retry stays within max-steps",
            too_long_at_the_limit(&f).await,
        ),
    ];
    let mut failed = 0;
    for (name, result) in &checks {
        match result {
            Ok(()) => println!("ok   {name}"),
            Err(e) => {
                failed += 1;
                println!("FAIL {name}: {e:#}");
            }
        }
    }
    println!("{} passed, {failed} failed", checks.len() - failed);
    if failed > 0 {
        std::process::exit(1);
    }
    Ok(())
}
