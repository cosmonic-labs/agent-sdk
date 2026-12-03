//! The contract every harness's typed `run` and `compact` exports meet,
//! checked the same way for each: a plain run, a duplicate run id, a run
//! cancelled by dropping its events, and the `compact` export (nothing to
//! summarize, a summary with the person's focus that the next run reads, a
//! repeated id, one asked for during a run, a refused summary, a spent limit,
//! one dropped mid-summary). Then the checks that only hold for the agents
//! that keep the person's latest exchange verbatim.

use std::future::Future;

use anyhow::{Context as _, Result, bail, ensure};
use serde_json::json;

use crate::fixture::*;
use crate::host::run_types::{CompactionTrigger, Finish, RunError, RunEvent, StartError, StepContent};
use crate::host::types::Message;
use crate::host::{self, Entry};

/// Each case's outcome, printed as it ends, and the count of each.
#[derive(Default)]
pub(crate) struct Tally {
    pub(crate) passed: usize,
    pub(crate) failed: usize,
}

impl Tally {
    pub(crate) async fn case(&mut self, name: &str, check: impl Future<Output = Result<()>>) {
        match check.await {
            Ok(()) => {
                self.passed += 1;
                println!("ok   {name}");
            }
            Err(e) => {
                self.failed += 1;
                println!("FAIL {name}: {e:#}");
            }
        }
    }
}

/// What a requested summary covers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Covers {
    /// Everything before the person's latest message, which is kept verbatim
    /// with what followed it (Pi).
    BeforeLatestExchange,
    /// The whole journal so far (Codex).
    All,
}

/// The shared contract, in order on one fresh session.
pub(crate) async fn contract_suite(t: &mut Tally, f: &Fixture, covers: Covers) {
    t.case("a compaction on an empty session has nothing to summarize: done, silent", requested_nothing(f)).await;
    t.case("a plain run", plain_run(f)).await;
    t.case("a repeated run id is a duplicate", duplicate(f)).await;
    t.case("dropping the events cancels the run, recorded", cancelled(f)).await;
    t.case("three more exchanges", more_runs(f)).await;
    t.case("a requested compaction summarizes with the person's focus", requested(f, covers)).await;
    t.case("the next run reads the summary, not what it replaced", after_requested(f, covers)).await;
    t.case("the same compaction id again is a duplicate", requested_again(f)).await;
    t.case("a compaction during a run is busy", requested_busy(f)).await;
    t.case("a refused summary is never committed", requested_refused(f)).await;
    t.case("a spent limit stops a compaction before its call", requested_limit(f)).await;
    t.case("dropping a compaction mid-summary cancels it at once", compaction_dropped_mid_summary(f)).await;
}

/// Long enough that a summary is smaller than what it replaces.
fn padded(topic: &str) -> String {
    format!("Tell me about {topic}. {}", "Some context the summary can drop. ".repeat(40))
}

/// The seq of the last entry before the person's latest step at or before
/// `covered`: the end of what a summary that keeps that message covers.
fn before_last_person(entries: &[Entry], covered: u64) -> Option<u64> {
    let upto: Vec<&Entry> = entries.iter().filter(|e| e.seq <= covered).collect();
    let person = upto.iter().rfind(|e| e.kind == "agent.step.v1" && e.json()["role"] == "user")?.seq;
    upto.iter().map(|e| e.seq).rfind(|s| *s < person)
}

fn state_bytes(f: &Fixture) -> usize {
    f.agent().state.as_ref().map_or(0, |s| s.value.len())
}

/// A compaction on an empty session has nothing to summarize: done, no
/// event, no model call, agent.compact-result.v1 alone after its acceptance,
/// and no state written.
async fn requested_nothing(f: &Fixture) -> Result<()> {
    let (events, outcome) = started(f.compact("c0", None, |_| {}).await?)?;
    ensure!(events.is_empty(), "events: {:?}", events.iter().map(describe).collect::<Vec<_>>());
    ensure!(matches!(outcome.finish, Finish::Done) && outcome.reply.is_empty() && outcome.structured.is_none());
    ensure!(outcome.counts.steps == 0, "{:?}", outcome.counts);
    let agent = f.agent();
    ensure!(agent.chats.is_empty(), "a model call was made");
    ensure!(agent.kinds(0) == ["agent.compact.v1", "agent.compact-result.v1"], "journal: {:?}", agent.kinds(0));
    let result = agent.entries[1].json();
    ensure!(result == json!({"compact": "c0", "outcome": "done", "finish": "done", "compacted": false}), "{result}");
    ensure!(agent.state.is_none(), "the state was written");
    Ok(())
}

/// A plain run: the reply, and the journal around it.
async fn plain_run(f: &Fixture) -> Result<()> {
    let from = f.agent().entries.len();
    let (_, outcome) = started(f.run("r1", "hello", None).await?)?;
    ensure!(reply_text(&outcome) == "Reply to: hello", "reply: {:?}", outcome.reply);
    ensure!(matches!(outcome.finish, Finish::Done));
    let agent = f.agent();
    let kinds = agent.kinds(from);
    ensure!(kinds.first().map(String::as_str) == Some("agent.step.v1"), "journal: {kinds:?}");
    ensure!(kinds.last().map(String::as_str) == Some("agent.run-result.v1"), "journal: {kinds:?}");
    Ok(())
}

/// A repeated run id is refused as a duplicate: nothing written, no call.
async fn duplicate(f: &Fixture) -> Result<()> {
    let before = f.agent().entries.len();
    let chats = f.agent().chats.len();
    match f.run("r1", "echo again", None).await? {
        Ran::Refused(StartError::Duplicate) => {}
        Ran::Refused(e) => bail!("expected duplicate, got {e:?}"),
        Ran::Started { .. } => bail!("a repeated run id started"),
    }
    ensure!(f.agent().entries.len() == before, "a duplicate wrote to the session");
    ensure!(f.agent().chats.len() == chats, "a duplicate called the model");
    Ok(())
}

/// Dropping the event stream after the first event cancels the run: the
/// agent stops at its next write, never runs the tool the model asked for,
/// leaves no op open, and the journal ends with agent.run-result.v1
/// cancelled.
async fn cancelled(f: &Fixture) -> Result<()> {
    let calls = f.agent().tool_calls.len();
    match f.run_reading("r-cancel", "echo stop me", None, Some(1)).await? {
        Ran::Started { outcome: Err(RunError::Cancelled), events } => ensure!(events.len() == 1, "{} events read", events.len()),
        Ran::Started { outcome, .. } => bail!("expected cancelled, got {outcome:?}"),
        Ran::Refused(e) => bail!("did not start: {e:?}"),
    }
    let agent = f.agent();
    ensure!(agent.tool_calls.len() == calls, "the tool ran after the driver went away");
    let last = agent.entries.last().context("no journal")?;
    ensure!(last.kind == "agent.run-result.v1", "last entry {}", last.kind);
    ensure!(last.json() == json!({"run": "r-cancel", "outcome": "cancelled", "error": "cancelled"}), "{}", last.data);
    let mut open = std::collections::BTreeSet::new();
    for entry in &agent.entries {
        match entry.kind.as_str() {
            "agent.op.v1" => {
                open.insert(entry.json()["op"].to_string());
            }
            "agent.op-result.v1" => {
                open.remove(&entry.json()["op"].to_string());
            }
            _ => {}
        }
    }
    ensure!(open.is_empty(), "ops left open: {open:?}");
    Ok(())
}

/// Three more exchanges, so there is something to summarize.
async fn more_runs(f: &Fixture) -> Result<()> {
    for (id, topic) in [("r2", "comets"), ("r3", "moons"), ("r4", "rings")] {
        let text = padded(topic);
        let (_, outcome) = started(f.run(id, &text, None).await?)?;
        ensure!(reply_text(&outcome) == format!("Reply to: {text}"), "reply to {id}: {:?}", outcome.reply);
    }
    Ok(())
}

/// The driver asks for a summary between runs, with a focus: the model is
/// sent the summary request and the person's focus as their own message
/// right after it, never as instructions; agent.compaction.v1 (trigger
/// requested), the smaller state and agent.compact-result.v1 land in one
/// commit after the op's result; the events are compacted then counts; the
/// outcome is done with no reply.
async fn requested(f: &Fixture, covers: Covers) -> Result<()> {
    let focus = "keep what was said about moons";
    let from = f.agent().entries.len();
    let chats = f.agent().chats.len();
    let bytes = state_bytes(f);
    let covered = f.agent().state.as_ref().and_then(|s| s.through).context("no state")?;
    let through = match covers {
        Covers::All => covered,
        Covers::BeforeLatestExchange => before_last_person(&f.agent().entries, covered).context("no person's step")?,
    };
    let (events, outcome) = started(f.compact("c1", Some(focus), |_| {}).await?)?;
    println!("    events: {}", events.iter().map(describe).collect::<Vec<_>>().join(", "));
    ensure!(matches!(&events[..], [RunEvent::Compacted(_), RunEvent::Counts(_)]), "compacted then counts");
    ensure!(matches!(outcome.finish, Finish::Done) && outcome.reply.is_empty() && outcome.structured.is_none());
    ensure!(outcome.counts.steps == 1 && outcome.counts.tool_calls == 0, "{:?}", outcome.counts);
    ensure!(outcome.model.as_ref().is_some_and(|m| m.model == host::MODEL), "model: {:?}", outcome.model);

    let agent = f.agent();
    ensure!(agent.chats.len() == chats + 1, "{} summary calls", agent.chats.len() - chats);
    let request = &agent.chats[chats];
    ensure!(request.tools.is_empty(), "a summary offers no tools: {:?}", request.tools);
    let at = host::summary_request(&request.messages).context("not a summary request")?;
    ensure!(
        request.messages.get(at + 1).and_then(host::user_text).as_deref() == Some(focus),
        "the focus is the person's own message right after the request"
    );
    ensure!(
        !request.messages.iter().any(|m| matches!(m, Message::System(s) if s.contains(focus))),
        "the focus is never instructions"
    );

    let kinds = agent.kinds(from);
    println!("    journal: {}", kinds.join(" "));
    ensure!(
        kinds == ["agent.compact.v1", "agent.op.v1", "agent.op-result.v1", "agent.compaction.v1", "agent.compact-result.v1"],
        "journal kinds"
    );
    ensure!(agent.entries[from].json() == json!({"compact": "c1", "focus": focus}), "{}", agent.entries[from].json());
    let op = agent.entries[from + 1].json();
    ensure!(op["target"] == "model" && op["purpose"] == "compaction", "{op}");
    let op_result = agent.entries[from + 2].json();
    ensure!(op_result == json!({"op": op["op"], "outcome": "succeeded"}), "{op_result}");
    let entry = agent.entries[from + 3].json();
    println!("    compaction: kept={} tokens {} -> {}, through {}", entry["kept"], entry["tokensBefore"], entry["tokensAfter"], entry["through"]);
    ensure!(entry["trigger"] == "requested" && entry["focus"] == focus, "{entry}");
    ensure!(entry["through"] == json!({"start": 0, "end": through}), "through {}", entry["through"]);
    if covers == Covers::BeforeLatestExchange {
        ensure!(entry["kept"] == 2, "the latest exchange is kept: {}", entry["kept"]);
    }
    ensure!(entry["summary"].as_str().is_some_and(|s| s.contains(focus)), "summary {}", entry["summary"]);
    let result = agent.entries[from + 4].json();
    ensure!(result == json!({"compact": "c1", "outcome": "done", "finish": "done", "compacted": true}), "{result}");
    ensure!(agent.state.as_ref().and_then(|s| s.through) == Some(agent.entries[from + 4].seq), "one commit with the state");

    let RunEvent::Compacted(c) = events[0] else { unreachable!() };
    ensure!(
        matches!(c.trigger, CompactionTrigger::Requested)
            && c.through.start == 0
            && c.through.end == through
            && u64::from(c.kept) == entry["kept"].as_u64().unwrap_or_default()
            && c.seq == Some(agent.entries[from + 3].seq)
            && c.tokens_before.is_some_and(|b| c.tokens_after.is_some_and(|a| a < b)),
        "compacted event: {c:?}"
    );
    drop(agent);
    let after = state_bytes(f);
    println!("    state: {bytes} bytes -> {after}");
    ensure!(after < bytes, "the state did not shrink");
    Ok(())
}

/// The next run reads the summary, and never a reply it summarized; an
/// agent that keeps the latest exchange sends that exchange, and none of the
/// person's earlier messages.
async fn after_requested(f: &Fixture, covers: Covers) -> Result<()> {
    let (_, outcome) = started(f.run("r5", "and after the summary?", None).await?)?;
    ensure!(reply_text(&outcome) == "Reply to: and after the summary?", "reply: {:?}", outcome.reply);
    let agent = f.agent();
    let sent = format!("{:?}", agent.chats.last().context("no model call")?.messages);
    ensure!(sent.contains("SUMMARY:"), "the summary is not in the next run's request");
    ensure!(!sent.contains("Reply to: Tell me about comets"), "a summarized reply was sent again");
    if covers == Covers::BeforeLatestExchange {
        ensure!(sent.contains("Tell me about rings"), "the kept exchange is not in the next run's request");
        ensure!(!sent.contains("Tell me about comets"), "a summarized message was sent again");
    }
    Ok(())
}

/// The same compaction id again is a duplicate: nothing written, no call.
/// A run may still use the same id: a namespace apart.
async fn requested_again(f: &Fixture) -> Result<()> {
    let before = f.agent().entries.len();
    let chats = f.agent().chats.len();
    match f.compact("c1", Some("anything"), |_| {}).await? {
        Ran::Refused(StartError::Duplicate) => {}
        Ran::Refused(e) => bail!("expected duplicate, got {e:?}"),
        Ran::Started { .. } => bail!("a repeated compaction id started"),
    }
    ensure!(f.agent().entries.len() == before, "a duplicate wrote to the session");
    ensure!(f.agent().chats.len() == chats, "a duplicate called the model");
    let (_, outcome) = started(f.run("c1", "a run named like a compaction", None).await?)?;
    ensure!(reply_text(&outcome) == "Reply to: a run named like a compaction", "reply: {:?}", outcome.reply);
    Ok(())
}

/// A compaction asked for while a run is in progress on the same instance is
/// refused busy, writing nothing; the run is unaffected.
async fn requested_busy(f: &Fixture) -> Result<()> {
    let (compacting, ran) = f.compact_during_run("r-busy", "c-busy").await?;
    ensure!(matches!(compacting, Err(StartError::Busy)), "expected busy, got {compacting:?}");
    let (_, outcome) = started(ran)?;
    ensure!(reply_text(&outcome) == "Reply to: a run in progress", "reply: {:?}", outcome.reply);
    let agent = f.agent();
    ensure!(
        !agent.entries.iter().any(|e| e.kind == "agent.compact.v1" && e.json()["compact"] == "c-busy"),
        "the busy compaction was accepted"
    );
    Ok(())
}

/// A summary the model refuses is never committed: its op closes as failed
/// with the compaction's result, the state is unchanged, and the compaction
/// fails without a compacted event.
async fn requested_refused(f: &Fixture) -> Result<()> {
    // Something to summarize again.
    started(f.run("r6", &padded("asteroids"), None).await?)?;
    let from = f.agent().entries.len();
    let version = f.agent().state.as_ref().map(|s| s.version.clone());
    match f.compact("c-refused", Some(host::REFUSE_SUMMARY), |_| {}).await? {
        Ran::Started { events, outcome: Err(RunError::Failed(m)) } => {
            ensure!(m.contains("refused"), "{m}");
            ensure!(!events.iter().any(|e| matches!(e, RunEvent::Compacted(_))), "a compacted event");
        }
        Ran::Started { outcome, .. } => bail!("expected failed, got {outcome:?}"),
        Ran::Refused(e) => bail!("did not start: {e:?}"),
    }
    let agent = f.agent();
    let kinds = agent.kinds(from);
    ensure!(kinds == ["agent.compact.v1", "agent.op.v1", "agent.op-result.v1", "agent.compact-result.v1"], "journal: {kinds:?}");
    ensure!(agent.entries[from + 2].json()["outcome"] == "failed");
    let result = agent.entries[from + 3].json();
    ensure!(result == json!({"compact": "c-refused", "outcome": "failed", "error": "failed", "compacted": false}), "{result}");
    ensure!(agent.state.as_ref().map(|s| s.version.clone()) == version, "the state changed");
    Ok(())
}

/// A limit already spent stops a compaction before its call: done with that
/// finish, and nothing summarized.
async fn requested_limit(f: &Fixture) -> Result<()> {
    let chats = f.agent().chats.len();
    let (events, outcome) = started(f.compact("c-limit", None, |o| o.max_total_tokens = Some(0)).await?)?;
    ensure!(events.is_empty(), "events: {}", events.len());
    ensure!(matches!(outcome.finish, Finish::MaxTotalTokens), "{:?}", outcome.finish);
    ensure!(f.agent().chats.len() == chats, "the summary call was made");
    let result = f.agent().entries.last().context("no journal")?.json();
    ensure!(result["finish"] == "max-total-tokens" && result["compacted"] == false, "{result}");
    Ok(())
}

/// Dropping a compaction's events while its summary call is still running
/// stops the call within a heartbeat, not when the model answers: nothing is
/// committed and the compaction is recorded as cancelled.
async fn compaction_dropped_mid_summary(f: &Fixture) -> Result<()> {
    let from = f.agent().entries.len();
    f.agent().reply_delay_ms = 5000;
    let began = std::time::Instant::now();
    let ran = f.compact_reading("c-dropped", None, |_| {}, Some(0)).await;
    f.agent().reply_delay_ms = 0;
    match ran? {
        Ran::Started { outcome: Err(RunError::Cancelled), .. } => {}
        Ran::Started { outcome, .. } => bail!("expected cancelled, got {outcome:?}"),
        Ran::Refused(e) => bail!("did not start: {e:?}"),
    }
    ensure!(began.elapsed() < std::time::Duration::from_secs(4), "the summary ran to the end: {:?}", began.elapsed());
    let kinds = f.agent().kinds(from);
    ensure!(!kinds.iter().any(|k| k == "agent.compaction.v1"), "a summary was committed: {kinds:?}");
    let agent = f.agent();
    let result = agent.entries[from..].iter().rev().find(|e| e.kind == "agent.compact-result.v1").context("no compact result")?;
    ensure!(result.json()["outcome"] == "cancelled", "{}", result.data);
    Ok(())
}

/// A tool call whose outcome is unknown ends the run with an error. Its op
/// closes as unresolved with an error step naming it, the run result says
/// failed, and nothing else is called: no second model call, and the tool is
/// never asked again. The saved state stays as it was before the reply that
/// asked for the call. Run on a fresh session.
pub(crate) async fn unknown_outcome_stops(f: &Fixture) -> Result<()> {
    f.agent().unknown_outcome = true;
    match f.run("r-unknown", "echo once only", None).await? {
        Ran::Started { outcome: Err(RunError::Failed(m)), .. } => {
            ensure!(m.contains("call-1"), "the error does not name the call: {m}")
        }
        Ran::Started { outcome, .. } => bail!("expected the run to fail, got {outcome:?}"),
        Ran::Refused(e) => bail!("did not start: {e:?}"),
    }
    let agent = f.agent();
    ensure!(agent.chats.len() == 1, "{} model calls; the run went on after the call", agent.chats.len());
    ensure!(agent.tool_calls.len() == 1, "{} tool calls; the call was made again", agent.tool_calls.len());
    let results: Vec<serde_json::Value> =
        agent.entries.iter().filter(|e| e.kind == "agent.op-result.v1").map(Entry::json).collect();
    ensure!(
        results.len() == 1 && results[0]["op"] == "call-1" && results[0]["outcome"] == "unresolved",
        "op results: {results:?}"
    );
    let at = agent.entries.iter().position(|e| e.kind == "agent.op-result.v1").context("no op result")?;
    ensure!(
        agent.entries[at + 1..].iter().any(|e| e.kind == "agent.step.v1" && e.json()["role"] == "error"),
        "no error step after the unresolved call"
    );
    let result = agent.entries.last().context("empty journal")?.json();
    ensure!(result["run"] == "r-unknown" && result["outcome"] == "failed", "{result}");
    let state = agent.state.as_ref().context("no saved state")?;
    ensure!(
        !String::from_utf8_lossy(&state.value).contains("call-1"),
        "the saved state moved past the unresolved call"
    );
    Ok(())
}

/// One exchange and nothing before it: an agent that keeps the latest
/// exchange verbatim has nothing to summarize. Done, no event, no model
/// call, and agent.compact-result.v1 alone after its acceptance; the state
/// as it was.
pub(crate) async fn requested_after_one_exchange(f: &Fixture) -> Result<()> {
    started(f.run("r1", "hello", None).await?)?;
    let from = f.agent().entries.len();
    let chats = f.agent().chats.len();
    let version = f.agent().state.as_ref().map(|s| s.version.clone());
    let (events, outcome) = started(f.compact("c0", None, |_| {}).await?)?;
    ensure!(events.is_empty(), "events: {:?}", events.iter().map(describe).collect::<Vec<_>>());
    ensure!(matches!(outcome.finish, Finish::Done) && outcome.reply.is_empty() && outcome.structured.is_none());
    ensure!(outcome.counts.steps == 0, "{:?}", outcome.counts);
    let agent = f.agent();
    ensure!(agent.chats.len() == chats, "a model call was made");
    ensure!(agent.kinds(from) == ["agent.compact.v1", "agent.compact-result.v1"], "journal: {:?}", agent.kinds(from));
    let result = agent.entries[from + 1].json();
    ensure!(result == json!({"compact": "c0", "outcome": "done", "finish": "done", "compacted": false}), "{result}");
    ensure!(agent.state.as_ref().map(|s| s.version.clone()) == version, "the state was written");
    Ok(())
}

/// Past 90 percent of a small window, a run summarizes before its first
/// model call: the summary call between its op and op-result, its result
/// with agent.compaction.v1 (trigger threshold) and the smaller state, then
/// the compacted event, before the reply.
pub(crate) async fn auto_threshold(f: &Fixture) -> Result<()> {
    f.agent().context_length = Some(1200);
    let from = f.agent().entries.len();
    let chats = f.agent().chats.len();
    f.agent().tool_changes = vec![(chats + 1, vec!["shout", "patch", "echo", "explode"])];
    let ran = f.run("r-threshold", "past the threshold", None).await;
    f.agent().tool_changes.clear();
    f.agent().context_length = None;
    let (events, outcome) = started(ran?)?;
    ensure!(reply_text(&outcome) == "Reply to: past the threshold", "reply: {:?}", outcome.reply);
    let agent = f.agent();
    ensure!(agent.chats[chats].tools.is_empty(), "the summary offers no tools");
    ensure!(agent.chats[chats + 1].tools.last().is_some_and(|name| name == "shout"), "the reply offers the tool added during compaction");
    let kinds = agent.kinds(from);
    println!("    journal: {}", kinds.join(" "));
    let at = kinds.iter().position(|k| k == "agent.compaction.v1").context("no compaction")?;
    ensure!(kinds[at - 2] == "agent.op.v1" && kinds[at - 1] == "agent.op-result.v1", "the summary call is an op");
    let entry = agent.entries[from + at].json();
    ensure!(entry["trigger"] == "threshold", "{entry}");
    let person = agent.entries[from..].iter().find(|e| e.kind == "agent.step.v1").context("no person's step")?.seq;
    let through = agent.entries.iter().map(|e| e.seq).filter(|s| *s < person).max().context("nothing before")?;
    ensure!(entry["through"] == json!({"start": 0, "end": through}), "through {}", entry["through"]);
    let compacted: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            RunEvent::Compacted(c) => Some(*c),
            _ => None,
        })
        .collect();
    ensure!(compacted.len() == 1, "{} compacted events", compacted.len());
    let c = compacted[0];
    ensure!(
        matches!(c.trigger, CompactionTrigger::Threshold)
            && c.through.end == through
            && c.seq == Some(agent.entries[from + at].seq),
        "compacted event: {c:?}"
    );
    let compacted_at = events.iter().position(|e| matches!(e, RunEvent::Compacted(_)));
    let reply_at = events.iter().position(|e| matches!(e, RunEvent::TextDelta(_) | RunEvent::Step(_)));
    ensure!(compacted_at < reply_at, "compacted streams before the reply");
    Ok(())
}

/// A run whose tools change between model calls, as when a host loads a tool
/// or a person adds or removes one mid-run. After the first call the host
/// adds `shout`; after the second it drops `explode` and lists the rest in a
/// new order; then nothing changes. The model calls `echo`, then `shout`,
/// then `explode`, then answers.
///
/// A tool added between calls is offered on the next call, after the tools
/// the agent already had. A removed tool drops out and the others keep their
/// places. An unchanged list is sent as identical definitions. The call to
/// the removed tool is answered by the agent as an error and never reaches
/// the host.
pub(crate) async fn tools_relisted(f: &Fixture) -> Result<()> {
    f.agent().tool_changes = vec![
        (1, vec!["echo", "explode", "patch", "shout"]),
        (2, vec!["shout", "patch", "echo"]),
        (3, vec!["echo", "shout", "patch"]),
        (4, vec!["explode", "patch", "shout", "echo"]),
    ];
    let (events, outcome) = started(f.run("r-relist", host::RELIST, None).await?)?;
    let agent = f.agent();
    let offered: Vec<&Vec<String>> = agent.chats.iter().map(|c| &c.tools).collect();
    ensure!(offered.len() == 5, "{} model calls: {offered:?}", offered.len());
    ensure!(offered[0].iter().any(|n| n == "explode") && !offered[0].iter().any(|n| n == "shout"), "first call: {:?}", offered[0]);
    let mut added = offered[0].clone();
    added.push("shout".into());
    ensure!(*offered[1] == added, "after shout was added: {:?}, expected {added:?}", offered[1]);
    let removed: Vec<String> = added.into_iter().filter(|n| n != "explode").collect();
    ensure!(*offered[2] == removed, "after explode was removed: {:?}, expected {removed:?}", offered[2]);
    ensure!(agent.chats[2].defs == agent.chats[3].defs, "an unchanged list was sent with different definitions");
    let mut returned = removed;
    returned.push("explode".into());
    ensure!(*offered[4] == returned, "re-added tool: {:?}, expected {returned:?}", offered[4]);
    let called: Vec<&str> = agent.tool_calls.iter().map(|c| c.name.as_str()).collect();
    ensure!(called == ["echo", "shout", "echo"], "the host was asked to run {called:?}");
    let refused = events.iter().find_map(|e| match e {
        RunEvent::Step(s) => match &s.content {
            StepContent::Tool(results) => results.iter().find(|r| r.call_id == "relist-3"),
            _ => None,
        },
        _ => None,
    });
    ensure!(refused.is_some_and(|r| r.is_error), "the call to the removed tool: {refused:?}");
    ensure!(reply_text(&outcome).contains("TWO"), "reply: {:?}", outcome.reply);
    for chat in &agent.chats {
        ensure!(
            !chat.messages.iter().any(|m| matches!(m, Message::System(t) if t.trim().is_empty())),
            "an empty system message was sent"
        );
    }
    Ok(())
}

/// The retry must use the refreshed tools for both the request and dispatch.
pub(crate) async fn tools_after_overflow(f: &Fixture) -> Result<()> {
    // Give Pi an earlier exchange it can summarize.
    started(f.run("r-seed", "hello", None).await?)?;
    let start = f.agent().chats.len();
    f.agent().tool_changes = vec![(start + 2, vec!["shout", "echo"])];
    let (_, outcome) = started(f.run("r-overflow", host::OVERFLOW_TOOL, None).await?)?;
    let agent = f.agent();
    let [refused, summary, retry, answer] = &agent.chats[start..] else {
        bail!("expected refusal, summary, retry and answer, got {} calls", agent.chats.len() - start);
    };
    ensure!(!refused.tools.iter().any(|t| t == "shout"), "first offer: {:?}", refused.tools);
    ensure!(summary.tools.is_empty(), "the summary offers no tools");
    ensure!(retry.tools.last().is_some_and(|t| t == "shout"), "retry offer: {:?}", retry.tools);
    ensure!(retry.defs == answer.defs, "tools changed after retry");
    ensure!(outcome.counts.steps == 4, "model call count: {:?}", outcome.counts);
    ensure!(reply_text(&outcome).contains("AFTER SUMMARY"), "new tool was not executed: {:?}", outcome.reply);
    Ok(())
}

const SCHEMA: &str = r#"{ "type": "object" }"#;
const MINIFIED: &str = r#"{"type":"object"}"#;

fn system_texts(chat: &host::ChatRecord) -> Vec<&str> {
    chat.messages
        .iter()
        .filter_map(|m| match m {
            Message::System(s) => Some(s.as_str()),
            _ => None,
        })
        .collect()
}

/// A run with a schema, for a model whose response formats the host does not
/// report: the schema is in the system instructions once, minified, the
/// response format is text, and the answer comes back structured.
pub(crate) async fn schema_in_instructions(f: &Fixture) -> Result<()> {
    let (_, outcome) = started(f.run("s1", r#"json {"ok": true}"#, Some(SCHEMA)).await?)?;
    ensure!(outcome.structured.as_deref() == Some(r#"{"ok": true}"#), "structured: {:?}", outcome.structured);
    let agent = f.agent();
    let chat = agent.chats.last().context("no model call")?;
    ensure!(matches!(chat.response_format, host::types::ResponseFormat::Text), "response format: {:?}", chat.response_format);
    let times: usize = system_texts(chat).iter().map(|s| s.matches(MINIFIED).count()).sum();
    ensure!(times == 1, "the minified schema is in the instructions {times} times");
    Ok(())
}

/// A model that takes a JSON Schema gets the schema as the response format,
/// minified, and the system instructions do not repeat it.
pub(crate) async fn schema_as_response_format(f: &Fixture) -> Result<()> {
    f.agent().response_formats = Some(host::types::ResponseFormats::JSON_SCHEMA);
    let ran = f.run("s2", r#"json {"ok": true}"#, Some(SCHEMA)).await;
    f.agent().response_formats = None;
    let (_, outcome) = started(ran?)?;
    ensure!(outcome.structured.as_deref() == Some(r#"{"ok": true}"#), "structured: {:?}", outcome.structured);
    let agent = f.agent();
    let chat = agent.chats.last().context("no model call")?;
    ensure!(
        matches!(&chat.response_format, host::types::ResponseFormat::JsonSchema(s) if s == MINIFIED),
        "response format: {:?}",
        chat.response_format
    );
    ensure!(!system_texts(chat).iter().any(|s| s.contains(MINIFIED)), "the instructions repeat the schema");
    Ok(())
}

/// A provider that cannot enforce the schema answers `invalid-options`: the
/// call is made again, with a text response format and the schema in the
/// system instructions, and the answer still comes back structured.
pub(crate) async fn schema_refused_falls_back(f: &Fixture) -> Result<()> {
    {
        let mut agent = f.agent();
        agent.response_formats = Some(host::types::ResponseFormats::JSON_SCHEMA);
        agent.refuse_schema_with = Some("");
    }
    let ran = f.run("s4", r#"json {"ok": true}"#, Some(SCHEMA)).await;
    {
        let mut agent = f.agent();
        agent.response_formats = None;
        agent.refuse_schema_with = None;
    }
    let (_, outcome) = started(ran?)?;
    ensure!(outcome.structured.as_deref() == Some(r#"{"ok": true}"#), "structured: {:?}", outcome.structured);
    let agent = f.agent();
    let [.., refused, retried] = agent.chats.as_slice() else { bail!("expected two model calls") };
    ensure!(matches!(refused.response_format, host::types::ResponseFormat::JsonSchema(_)), "first: {:?}", refused.response_format);
    ensure!(matches!(retried.response_format, host::types::ResponseFormat::Text), "retry: {:?}", retried.response_format);
    let times: usize = system_texts(retried).iter().map(|s| s.matches(MINIFIED).count()).sum();
    ensure!(times == 1, "the retry carries the minified schema {times} times");
    Ok(())
}

/// An answer that does not parse as JSON is the driver's to judge: the run
/// ends done, recorded as done, with the reply and no structured value.
pub(crate) async fn schema_unparsed_answer(f: &Fixture) -> Result<()> {
    let (_, outcome) = started(f.run("s3", "not json", Some(SCHEMA)).await?)?;
    ensure!(matches!(outcome.finish, Finish::Done), "finish: {:?}", outcome.finish);
    ensure!(outcome.structured.is_none(), "structured: {:?}", outcome.structured);
    ensure!(reply_text(&outcome) == "Reply to: not json", "reply: {:?}", outcome.reply);
    let agent = f.agent();
    let result = agent.entries.iter().rev().find(|e| e.kind == "agent.run-result.v1").context("no run result")?;
    ensure!(result.json()["outcome"] == "done", "run result: {}", result.json());
    Ok(())
}

/// Run `text` with `schema`, the model taking a JSON Schema response format,
/// and the provider refusing a schema that contains `refuse` (any, when
/// empty).
async fn run_native(f: &Fixture, id: &str, text: &str, schema: &str, refuse: Option<&'static str>) -> Result<Ran> {
    {
        let mut agent = f.agent();
        agent.response_formats = Some(host::types::ResponseFormats::JSON_SCHEMA);
        agent.refuse_schema_with = refuse;
    }
    let ran = f.run(id, text, Some(schema)).await;
    let mut agent = f.agent();
    agent.response_formats = None;
    agent.refuse_schema_with = None;
    ran
}

/// A provider that refuses the schema for a size limit takes it once the
/// harness removes its size and range keywords: the next call's response
/// format is the schema without them.
pub(crate) async fn schema_limits_dropped(f: &Fixture) -> Result<()> {
    let chats = f.agent().chats.len();
    let schema = r#"{"type":"object","properties":{"a":{"type":"string","maxLength":5}}}"#;
    let (_, outcome) = started(run_native(f, "s5", r#"json {"a": "x"}"#, schema, Some("maxLength")).await?)?;
    ensure!(outcome.structured.as_deref() == Some(r#"{"a": "x"}"#), "structured: {:?}", outcome.structured);
    let agent = f.agent();
    let formats: Vec<_> = agent.chats[chats..].iter().map(|c| &c.response_format).collect();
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
pub(crate) async fn schema_fallback_lasts(f: &Fixture) -> Result<()> {
    let chats = f.agent().chats.len();
    let (_, outcome) = started(run_native(f, "s6", "echo hi", SCHEMA, Some("")).await?)?;
    ensure!(outcome.counts.tool_calls == 1, "counts: {:?}", outcome.counts);
    let agent = f.agent();
    let formats: Vec<_> = agent.chats[chats..].iter().map(|c| &c.response_format).collect();
    ensure!(
        matches!(formats.as_slice(), [
            host::types::ResponseFormat::JsonSchema(_),
            host::types::ResponseFormat::Text,
            host::types::ResponseFormat::Text,
        ]),
        "formats: {formats:?}"
    );
    Ok(())
}

/// A native schema still lets the model call tools: each call carries the
/// schema format, and the tool runs.
pub(crate) async fn schema_native_tool_call(f: &Fixture) -> Result<()> {
    let chats = f.agent().chats.len();
    let (_, outcome) = started(run_native(f, "s7", "echo native", SCHEMA, None).await?)?;
    ensure!(outcome.counts.tool_calls == 1, "counts: {:?}", outcome.counts);
    let agent = f.agent();
    ensure!(agent.chats.len() - chats == 2, "two model calls");
    ensure!(
        agent.chats[chats..].iter().all(|c| matches!(c.response_format, host::types::ResponseFormat::JsonSchema(_))),
        "every call carries the schema"
    );
    Ok(())
}

/// An answer that did not parse stays in the conversation: the next run's
/// model call sees it, so a correction can refer to it. Runs after
/// `schema_unparsed_answer`.
pub(crate) async fn schema_unparsed_kept(f: &Fixture) -> Result<()> {
    let chats = f.agent().chats.len();
    started(f.run("s8", "please correct your last answer", None).await?)?;
    let agent = f.agent();
    let chat = agent.chats.get(chats).context("no model call")?;
    ensure!(
        chat.messages.iter().any(|m| matches!(m, Message::Assistant(a) if format!("{a:?}").contains("Reply to: not json"))),
        "the earlier answer is not in the conversation"
    );
    Ok(())
}

/// A summary made during a run with a schema is not the run's answer: it
/// carries no schema format, and its instructions neither the schema nor
/// the line about the response format.
pub(crate) async fn schema_not_in_summary(f: &Fixture) -> Result<()> {
    let chats = f.agent().chats.len();
    f.agent().context_length = Some(400);
    let ran = run_native(f, "s9", r#"json {"ok": true}"#, SCHEMA, None).await;
    f.agent().context_length = None;
    started(ran?)?;
    let agent = f.agent();
    let summary = agent.chats[chats..]
        .iter()
        .find(|c| host::summary_request(&c.messages).is_some())
        .context("no summary call")?;
    ensure!(matches!(summary.response_format, host::types::ResponseFormat::Text), "format: {:?}", summary.response_format);
    ensure!(
        !system_texts(summary).iter().any(|s| s.contains("response format asks for") || s.contains(MINIFIED)),
        "the summary's instructions carry the schema"
    );
    Ok(())
}

/// A fallback writes the schema into the instructions exactly as given:
/// `$` sequences and large numbers come through unchanged.
pub(crate) async fn schema_fallback_literal(f: &Fixture) -> Result<()> {
    let schema = r#"{ "type": "object", "properties": { "a": { "const": "$$ $& $1" }, "n": { "const": 9007199254740993 } } }"#;
    let written = r#"{"type":"object","properties":{"a":{"const":"$$ $& $1"},"n":{"const":9007199254740993}}}"#;
    started(run_native(f, "s10", r#"json {"a": "$$ $& $1", "n": 9007199254740993}"#, schema, Some("")).await?)?;
    let agent = f.agent();
    let retried = agent.chats.last().context("no model call")?;
    let times: usize = system_texts(retried).iter().map(|s| s.matches(written).count()).sum();
    ensure!(times == 1, "the schema is in the instructions {times} times as written");
    Ok(())
}

/// A schema whose limits cannot be removed safely skips the stripped retry:
/// removing `"minContains": 0` would turn "forbid 1" into "require 1", so a
/// refused call goes straight to text with the full schema.
pub(crate) async fn schema_unsafe_limits_skip_stripping(f: &Fixture) -> Result<()> {
    let chats = f.agent().chats.len();
    let schema = r#"{"type":"object","properties":{"a":{"type":"array","maxItems":3,"contains":{"const":1},"minContains":0,"maxContains":0}}}"#;
    started(run_native(f, "s11", r#"json {"a": [2]}"#, schema, Some("")).await?)?;
    let agent = f.agent();
    let formats: Vec<_> = agent.chats[chats..].iter().map(|c| &c.response_format).collect();
    ensure!(
        matches!(formats.as_slice(), [host::types::ResponseFormat::JsonSchema(_), host::types::ResponseFormat::Text]),
        "formats: {formats:?}"
    );
    let retried = agent.chats.last().context("no model call")?;
    ensure!(system_texts(retried).iter().any(|s| s.contains(r#""minContains":0"#)), "the instructions carry the full schema");
    Ok(())
}
