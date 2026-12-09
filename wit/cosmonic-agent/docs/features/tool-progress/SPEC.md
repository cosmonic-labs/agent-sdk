# Tool progress: specification

The design of tool progress, and the reason for each decision in it:
its shape, what was considered and not adopted, and what is still open.
[README.md](README.md) explains the model, and [CONFORMANCE.md](CONFORMANCE.md) says what must hold.

## 1. Shape

### 1.1 Progress is a side subscription, and `call` keeps cancellation

`tools.call` stays the one way to run a call and the one way to cancel it. Progress is a separate subscription by call id:
`tool-progress.watch-progress(call-id) -> stream<tool-progress>`.

The first sketch had a second call shape, `call-with-progress`, returning a progress stream and a future for the result,
with dropping the future as the cancel signal. A runtime probe (wasmtime 48.0.11, wit-bindgen 0.62.0) ruled that out.
A guest that returns a future cannot observe the caller dropping it until it writes the one value at the end,
and dropping both halves did not cancel the guest's work: every case ran to completion.
Ordinary async call cancellation, dropping a pending call, reached a guest callee in about 0.1 ms.
So a guest provider, such as an MCP bridge, could not honor "drop the result to cancel", while it already honors "drop the call to cancel".
Keeping cancellation on `call` keeps the one mechanism that works, and keeps approvals, repeat detection, the output cap,
and the `agent.op.v1` rules on `call` without restating them.

Dropping a progress stream only stops listening. A caller that wants no progress never watches.

### 1.2 A separate interface, not a function on `tools`

`watch-progress` lives in its own interface, `tool-progress`, not in `tools`.
Adding a function to `tools` changes the contract of every component that exports it, such as an MCP bridge,
and every agent that imports it under the feature. As its own interface, it leaves `tools` byte for byte as it was:
a provider that serves no progress is unchanged, and an agent that does not import `tool-progress` is unaffected.
Whatever serves an agent's `tools` serves `tool-progress` beside it, because only it knows which calls are running.

### 1.3 Typed tools report through an import

A typed tool calls `tool-reporting.report` while its ordinary exported function is still pending.
Its signatures do not change, so `agent-typed-tools` keeps refusing every stream and future,
deadlines and cancellation work exactly as they do today, and every report precedes the return.

The alternative was a return shape of `tuple<stream<tool-progress>, future<result<T, E>>>`. It was not adopted because:

- the same probe showed its future gives a guest no cancellation signal;
- it makes the author spawn a task that outlives the function;
- it is the streaming path that blocks in TinyGo today; and
- a tool package that uses a type from the full `tool-types` interface pulls `inference-types` into the tool's world,
  so the tool would import two `cosmonic:agent` interfaces it never calls and pin itself to one SDK patch version.

The cost of the import is one small power: write-only text a person may see. A host lists it among the tool's grants like any other import.

### 1.4 The types stand alone

`tool-progress-types` has no functions and uses no other interface. A typed tool that reports progress
imports `tool-reporting` and `tool-progress-types` and nothing else from `cosmonic:agent`.
A sample typed-tool world was validated to resolve with exactly those two imports.

### 1.5 One frame, shaped like MCP's

MCP sends `progress`, an optional `total`, and an optional `message` together in one notification. The frame does the same:

```wit
variant tool-progress { report(tool-progress-report), other(string) }
record tool-progress-report { message: option<string>, count: option<tool-progress-count> }
record tool-progress-count { done: f64, total: option<f64>, unit: option<string> }
```

A message and a count travel in one frame, so replacing frames never separates a message from the count it describes.
An earlier sketch split them into `status` and `advanced` cases, which a host could merge apart.
The numbers are `f64` because MCP allows fractional progress, so a bridge maps them without scaling.
`unit` is ours; an MCP bridge sends none.
`other(string)` follows the package's catch-all convention: a frame of a kind this version does not name, which a receiver ignores.

### 1.6 Snapshots, so anything may be dropped

Each frame replaces the one before it for that call. That one rule makes every bound safe:
a host holds at most one unread frame per stream, may drop or merge any frame, and never has to choose between stalling the tool and corrupting the display.
It is also why there is no `partial` output case: partial output is a sequence of deltas, which cannot be dropped or merged without corrupting it,
and it would be a second output channel with none of `tool-response`'s rules (no cap, no truncation note, no `is-error`, no journal entry).
Text the model reads arrives once, in the result.

### 1.7 Bounds are behavior in the WIT and numbers in conformance

The WIT states what always holds: snapshot semantics, that a host may drop or merge frames,
that progress never stalls the tool, never extends a deadline, and that messages are one short line.
The numbers (message length, frame rate, open streams, the wait for an unknown id) are host policy,
with defaults in [CONFORMANCE.md section 6](CONFORMANCE.md#6-bounds).

### 1.8 Ordering

The implementer ends the progress stream before the call's result resolves, dropping any unread frame, so no frame ever follows the result.
A stream that ends says nothing about how the call went. This matches `run`, whose events end before its outcome resolves.

### 1.9 Never journaled, never the model's

Progress is never written to the session, never part of `agent.op-result.v1`, and never shown to the model.
A reopened conversation shows none. `session.wit` notes this beside the reserved entry kinds.
A harness that tells a model a tool is slow uses its own words and facts it measured, so tool-authored text does not reach the model by this path.

### 1.10 Untrusted text

Progress is text the tool wrote. Whoever shows it renders it only as plain text, never as markup, a link, host UI, or an approval prompt,
and never parses it to decide anything. It grants no authority, answers no approval, extends no deadline, and is no reason to retry.
These rules narrow what a misleading message can do. They do not make it safe to read, and nothing here blocks prompt injection.

## 2. Not adopted, for now

### 2.1 A run event

A `tool-progress` case on `run-event` would let a driver show progress through the agent.
WIT cannot gate a variant case, so the case would change `run-event` for every `agent-run` consumer,
and a driver and an agent on different patch versions would stop linking.
A host that dispatches the tool already has the progress and can show it directly, which also keeps tool-authored text out of the agent.
When one is added later: events for a call id arrive only between the step that requested the call and the step that answers it,
a driver clears the display at that step, and it ignores ids it does not know.

### 2.2 Subagent progress

`spawn-types.run-progress` is contentless on purpose, and a subagent's progress has its own disclosure rules.
This type is not reused for it.

### 2.3 An explicit cancel call

If a caller ever needs cancellation with an observable final response, that is a new operation on `tools`, not a meaning given to dropping a progress stream.

## 3. MCP bridge mapping

A bridge that exports `tools` and `tool-progress` maps MCP progress like this:

| MCP | Frame |
| --- | --- |
| `_meta.progressToken` on `tools/call` | Allocated by the bridge, unique among its active requests, and mapped to the `tool-call.id`. Never exposed. |
| `notifications/progress` `progress` | `count.done` |
| `total` | `count.total` |
| `message` | `message` |
| (none) | `count.unit` is `none` |
| A notification with an unknown token, or after the call's result | Dropped. |
| Progress that does not increase, or is not finite | The frame is dropped; the call continues. |
| A task (MCP 2025-11-25 tasks) | The token stays mapped until the task ends, not only until the first response. |

`progress == total` is not a result in MCP either. The call ends when the bridge resolves `tools.call`.

## 4. Open questions

1. **Attribution inside one instance.** A host attributes a report to the call the component is serving.
   When one instance serves several calls at once, a host may not be able to tell which call made a report, and drops it.
   Is that good enough, or should hosts that run calls concurrently in one instance be required to track the calling task?
2. **A type-only import.** A typed tool's world imports `tool-progress-types`, an instance with no functions.
   Every host linker must accept that without a definition. Not yet tested at runtime.
3. **When to stabilize.** Once at least two hosts serve it, and the MCP bridge maps it.
