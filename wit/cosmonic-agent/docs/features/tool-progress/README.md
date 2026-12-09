# Tool progress: what a running tool call says while it works

A tool call can take minutes: a browser working through seven pages, a test suite, a large download.
Until now a person watching the session saw nothing between the call and its result.
Tool progress lets the tool say how it is going ("page 3 of 7 loaded"), and lets whoever shows the session display it.

Progress is for a person to see. It is never the call's result, the model never reads it, and nobody journals it.

```mermaid
flowchart LR
    agent["Agent"]
    host["Host<br>(tool dispatcher)"]
    tool["Typed tool"]
    view["Session view"]
    agent -->|"tools.call"| host
    agent -.->|"tool-progress.watch-progress"| host
    host -->|"its own function"| tool
    tool -.->|"tool-reporting.report"| host
    host -.->|"progress"| view
```

This page explains the model. [SPEC.md](SPEC.md) gives the design and its reasons,
and [CONFORMANCE.md](CONFORMANCE.md) says what a host, a bridge, and a typed tool must do.

## The model in one page

| Question | Answer |
| --- | --- |
| How does a typed tool report? | It imports `tool-reporting` and calls `report` while its own exported function is still running. Its signatures do not change. |
| How does an agent follow a call? | It imports `tool-progress` beside `tools` and calls `watch-progress` with the `tool-call.id` it passes to `tools.call`. |
| How is a call cancelled? | As before: drop the pending `tools.call`. Dropping a progress stream only stops listening. |
| What is in a frame? | A short message, a count (`done`, optional `total`, optional `unit`), or both. The numbers are `f64`, like MCP's. |
| Is every frame delivered? | No. Each frame replaces the one before it, so a host may drop or merge frames, and a missing frame is normal. |
| When does the stream end? | When the call ends, before its result resolves. A closed stream says nothing about success. |
| Does the model see it? | No. A harness that tells the model a tool is still running uses its own words and measured facts, such as elapsed time. |
| Is it trusted? | No. It is text the tool wrote. It is shown only as plain text and never decides anything. Nothing here blocks prompt injection. |
| Does it change `tools`? | No. `tools` is unchanged, so existing tool providers and agents are unaffected. |

## For tool authors

Add one import to your tool's world. Your exported functions stay exactly as they are.

```wit
package my:browser@0.1.0;

world browser {
    import cosmonic:agent/tool-reporting@0.4.6;
    export steps;
}
```

Then, inside a long function, report as you go:

```rust
use cosmonic::agent::tool_progress_types::{ToolProgress, ToolProgressCount, ToolProgressReport};
use cosmonic::agent::tool_reporting::report;

for (i, step) in steps.iter().enumerate() {
    run_step(step).await?;
    report(ToolProgress::Report(ToolProgressReport {
        message: Some(format!("step {} of {} done", i + 1, steps.len())),
        count: Some(ToolProgressCount {
            done: (i + 1) as f64,
            total: Some(steps.len() as f64),
            unit: Some("steps".into()),
        }),
    }))
    .await;
}
```

Your component then imports `tool-reporting` and `tool-progress-types` from `cosmonic:agent`, and nothing else from it.
`report` returns promptly whether or not anyone is watching, so you never need to spawn a task for it.

- Report a snapshot each time: the whole count so far, never an increment.
- Keep `done` from going down, and keep both numbers finite and not negative. A host ignores a frame that breaks this.
- Keep each message to one line under 200 characters.
- Reaching `total` does not finish the call. Returning from your function does.
- Never put anything in progress that the model needs. Put it in the result.

A host that does not serve `tool-reporting` cannot bind your tool. If you want the tool to run on such hosts too, publish a build without the import.

## For agents and harnesses

Import `tool-progress` beside `tools`. To follow a call, start `watch-progress` with the call's id at the same time as `tools.call`, and read the stream until it ends.

- Start the watch just before or just after the call. A host waits a short, bounded time for a call it has not seen yet, then ends the stream empty.
- A retry with the same id is a new attempt. Watch again to follow it.
- The result comes only from `tools.call`. Never infer success from a stream that ended.
- Never pass the tool's message to the model. If the model should know a tool is slow, say so yourself from facts you measured.

An agent that only needs results ignores `tool-progress` entirely.

## For hosts and bridges

[CONFORMANCE.md](CONFORMANCE.md) is the contract. In short:

- **Serve `tool-progress` beside `tools`** for the calls you dispatch, and `tool-reporting` to the typed tools you run.
- **Attribute each report to the call you are serving.** When you cannot tell which call a report belongs to, drop it.
- **Never let progress hold anything up.** Keep at most the latest unread frame per stream, drop the rest, and never make `report` wait for a reader.
- **End the stream before the result.** Drop any unread frame, end the stream, then resolve `tools.call`.
- **Bound it.** Message length, frame rate, open streams per caller, and the wait for an unknown id are your policy; section 6 of the conformance page lists defaults.
- **Never journal it, never show it to the model, and render it as plain text.**
- **MCP bridges** map `notifications/progress` onto frames, keep `progressToken` inside the bridge, and drop unknown or late notifications.

## Using the unstable feature

**Status: unstable.** These interfaces are part of `cosmonic:agent` 0.4.6, behind the `agent-tool-progress` feature,
which needs no other feature: for wit-bindgen or `wasm-tools`, `features: ["agent-tool-progress"]`.
They may change in any patch release, so pin the exact version.

| File | Contents |
| --- | --- |
| [`tool-progress-types.wit`](../../../tool-progress-types.wit) | `tool-progress-types`: the frame, with no functions |
| [`tool-progress.wit`](../../../tool-progress.wit) | `tool-progress`: `watch-progress`, imported by an agent |
| [`tool-reporting.wit`](../../../tool-reporting.wit) | `tool-reporting`: `report`, imported by a typed tool |
