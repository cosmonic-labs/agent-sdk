//! Scripted end-to-end checks for the agent harnesses that export
//! `cosmonic:agent`'s `run` and `compact`: each call gets a fresh instance and
//! only the host's session survives, as with any host. Every harness runs the
//! shared contract suite (agents.rs) on one session, then its own cases on
//! another. No model credentials are needed: the model is scripted.
//!
//! cargo run --locked -- codex ../../codex/dist/codex-harness.wasm
//! cargo run --locked -- pi ../../pi/dist/pi-harness.wasm
mod agents;
mod codex;
mod fixture;
mod host;

use anyhow::{Context as _, Result, bail, ensure};

use agents::{Covers, Tally, contract_suite};
use fixture::Fixture;

#[tokio::main]
async fn main() -> Result<()> {
    let usage = "usage: test-host <codex | pi> <component.wasm>";
    let harness = std::env::args().nth(1).context(usage)?;
    let path = std::env::args().nth(2).context(usage)?;
    // The shared contract's session, and the harness's own.
    let contract = Fixture::new(&path)?;
    let f = Fixture::new(&path)?;
    let mut t = Tally::default();
    match harness.as_str() {
        "codex" => {
            use codex::*;
            contract_suite(&mut t, &contract, Covers::All).await;
            t.case("a turn with a tool call", tool_turn(&f)).await;
            t.case("the next run continues the history", second_turn(&f)).await;
            t.case("an unknown tool gets Codex's unsupported-call output", unknown_tool(&f)).await;
            t.case("update_plan streams a plan event and stays in the agent", plan(&f)).await;
            t.case("a freeform tool gets the model's raw text unchanged", freeform(&f)).await;
            t.case("a refused model call fails the run, recorded", refused(&f)).await;
            t.case("pre-turn compaction at 90% of the window", compaction(&f)).await;
            t.case("a requested summary leaves the person's messages, then the summary", requested_history(&f)).await;
        }
        "pi" => {
            contract_suite(&mut t, &contract, Covers::BeforeLatestExchange).await;
            t.case("past 90% of the window a run compacts and streams compacted", agents::auto_threshold(&contract)).await;
            t.case("one exchange has nothing to summarize: done, silent", agents::requested_after_one_exchange(&f)).await;
        }
        other => bail!("no suite for {other}; {usage}"),
    }
    // The schema cases' own session.
    let schemas = Fixture::new(&path)?;
    t.case("a schema goes in the instructions once, minified", agents::schema_in_instructions(&schemas)).await;
    t.case("a schema the model takes is the response format only", agents::schema_as_response_format(&schemas)).await;
    t.case("a schema the provider refuses falls back to the instructions", agents::schema_refused_falls_back(&schemas)).await;
    t.case("a schema refused for its limits is retried without them", agents::schema_limits_dropped(&schemas)).await;
    t.case("a schema that cannot be stripped safely goes straight to text", agents::schema_unsafe_limits_skip_stripping(&schemas)).await;
    t.case("a fallback lasts for the rest of the run", agents::schema_fallback_lasts(&schemas)).await;
    t.case("a native schema still allows tool calls", agents::schema_native_tool_call(&schemas)).await;
    t.case("an answer that does not parse ends done, unstructured", agents::schema_unparsed_answer(&schemas)).await;
    t.case("an answer that did not parse stays in the conversation", agents::schema_unparsed_kept(&schemas)).await;
    t.case("a fallback writes the schema as given", agents::schema_fallback_literal(&schemas)).await;
    t.case("a summary during a schema run carries no schema", agents::schema_not_in_summary(&schemas)).await;
    let unknown = Fixture::new(&path)?;
    t.case("an unknown tool outcome ends the run, and nothing is called again", agents::unknown_outcome_stops(&unknown)).await;
    let relist = Fixture::new(&path)?;
    t.case("tools are listed again before each model call, in a stable order", agents::tools_relisted(&relist)).await;
    let overflow = Fixture::new(&path)?;
    t.case("an overflow retry can call a tool added during the summary", agents::tools_after_overflow(&overflow)).await;
    println!("{} passed, {} failed", t.passed, t.failed);
    ensure!(t.failed == 0, "{} case(s) failed", t.failed);
    for f in [&contract, &f] {
        ensure!(f.agent().open_models == 0, "model handles leaked: {}", f.agent().open_models);
    }
    Ok(())
}
