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
| How does an agent follow a call? | It imports `tool-progress` beside `tools`, starts `tools.call`, then calls `watch-progress` with the same `tool-call.id`. The watch binds to that one attempt. |
| How is a call cancelled? | As before: drop the pending `tools.call`. Dropping a progress stream only stops listening. |
| What is in a frame? | A short message, a count (`done`, optional `total`, optional `unit`), or both. The numbers are `f64`, like MCP's. |
| Is every frame delivered? | No. Each report replaces the whole display, so a host may drop or replace whole reports, and a missing frame is normal. A new watcher gets the latest report first. |
| When does the stream end? | When the call ends, before its result resolves. A closed stream says nothing about success, and a caller discards any frame it reads after the result. |
| Does the model see it? | No. A harness that tells the model a tool is still running uses its own words and measured facts, such as elapsed time. |
| Is it trusted? | No. Every string in it is text the tool wrote. Whoever shows or logs it strips or escapes control and bidirectional characters, shows it only as plain text, and never lets it decide anything. Nothing here blocks prompt injection. |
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

- Report a whole snapshot each time: the whole count so far, never an increment, with the message that goes with it. A field you leave out clears what it showed.
- Keep `done` from going down, and keep both numbers finite and not negative. Repeating a value is fine. A host ignores a frame that breaks this.
- Keep each message to one line under 200 characters.
- Reaching `total` does not finish the call. Returning from your function does.
- Never put anything in progress that the model needs. Put it in the result.

A host that implements this feature should serve `tool-reporting`, as a no-op if it shows progress nowhere, though it still decides whether to admit the import.
A host that predates it cannot bind your tool; for those, publish a build without the import, or compose a small no-op `tool-reporting` component into the tool.
A host that cannot otherwise tell your calls apart may give each call a fresh instance that serves no other call; without that, your calls show no progress there.

## For agents and harnesses

Import `tool-progress` beside `tools`. To follow a call, start `tools.call`, then call `watch-progress` with the same id without awaiting the call in between,
and read the stream while the call is pending.

- `watch-progress` returns its stream at once. A watch started just before its call is tolerated, except for an id you used before: the stream waits a short grace period for the call.
- A watch binds to one attempt and never moves. A retry with the same id is a new attempt: start a new watch after the retry is made.
  Make attempts that reuse an id one after another.
- The result comes only from `tools.call`. When it resolves, drop the stream and discard any frame you read after it. Never infer success from a stream that ended.
- Never pass any part of a frame to the model. If you show or log progress yourself, in a terminal or anywhere else, strip or escape control and bidirectional characters first. If the model should know a tool is slow, say so yourself from facts you measured.

An agent that only needs results ignores `tool-progress` entirely.

## For hosts and bridges

[CONFORMANCE.md](CONFORMANCE.md) is the contract. In short:

- **Serve `tool-progress` beside `tools`** for the calls you dispatch, and you should serve `tool-reporting` to the typed tools you admit, as a no-op if you show nothing.
- **Bind each watch to one attempt** in the caller's own scope: follow a live one, end at once for an ended one you still remember, or wait a short grace for one to start.
- **Attribute a report only with evidence** of the live call it came from, such as the calling task's identity or a fresh instance per call. Otherwise drop it.
- **Never let progress hold anything up or move a timer.** Keep at most the latest unread frame per stream, and never make `report` wait for a reader.
- **End the stream before the result.** Stop writing, cancel delivery in flight, discard what you hold, end the stream, then resolve `tools.call`.
- **Bound it.** Message length, frame rate, open streams, the grace period, and how long ended attempts are remembered are your policy; section 7 of the conformance page lists defaults.
- **Sanitize every string, never journal it, and never show it to the model.**
- **In front of a bridge** that exports `tool-progress`, watch it and relay what it sends as untrusted reports.
- **MCP bridges** map (connection epoch, token) to the attempt, never expose the token through the WIT API, and drop unknown, stale, or non-increasing notifications.

## Using the unstable feature

**Status: unstable.** These interfaces are part of `cosmonic:agent` 0.4.6, behind the `agent-tool-progress` feature,
which needs no other feature: for wit-bindgen or `wasm-tools`, `features: ["agent-tool-progress"]`.
They may change in any patch release, so pin the exact version.

| File | Contents |
| --- | --- |
| [`tool-progress-types.wit`](../../../tool-progress-types.wit) | `tool-progress-types`: the frame, with no functions |
| [`tool-progress.wit`](../../../tool-progress.wit) | `tool-progress`: `watch-progress`, imported by an agent |
| [`tool-reporting.wit`](../../../tool-reporting.wit) | `tool-reporting`: `report`, imported by a typed tool |
