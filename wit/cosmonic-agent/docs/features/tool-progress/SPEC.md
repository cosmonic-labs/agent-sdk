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
Dropping a pending call from a guest caller is guest canonical subtask cancellation, and it reached a guest callee
suspended at an await in about 0.1 ms. That figure is for a guest caller at a suspension point. In the same probe,
dropping a host's `call_concurrent` future did not cancel the guest, so a host still needs its own explicit cancellation
and instance-lifetime machinery for the calls it dispatches.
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

A message and a count travel in one frame, so dropping or merging frames never separates a message from the count it describes.
An earlier sketch split them into `status` and `advanced` cases, which a host could keep one of and drop the other.
The numbers are `f64` because MCP allows fractional progress, so a bridge maps them without scaling.
`unit` is ours; an MCP bridge sends none.
`other(string)` follows the package's catch-all convention: a frame of a kind this version does not name, which a receiver ignores.

### 1.6 Snapshots, so anything may be dropped

Each `report` replaces the whole display for its attempt: a field that is `none` clears what it showed, and a report with neither field clears the display.
Whoever drops or replaces frames keeps whole reports and never combines fields from different ones, so an old count is never paired with a new message.
An `other` frame never replaces a `report`, so a frame a receiver must ignore cannot evict one it could show.
Counts compare with the last accepted count in the attempt, however many count-free reports came between.
That rule makes every bound safe:
a host holds at most one unread frame per stream, may drop or replace any frame, and never has to choose between stalling the tool and corrupting the display.
The implementer keeps the latest accepted `report` for each live attempt, never an `other` frame, and gives it to a new watcher first, so a watch started after the tool's first report still shows it.
It keeps no history, and nothing after the attempt ends.
It is also why there is no `partial` output case: partial output is a sequence of deltas, which cannot be dropped or replaced without corrupting it,
and it would be a second output channel with none of `tool-response`'s rules (no cap, no truncation note, no `is-error`, no journal entry).
Text the model reads arrives once, in the result.

### 1.7 Bounds are behavior in the WIT and numbers in conformance

The WIT states what always holds: snapshot semantics, that a host may drop or replace frames,
that progress never stalls the tool, never moves a timer a host enforces, and that messages are one short line.
The numbers (message length, frame rate, open streams, the grace for an id with no attempt, and how long ended attempts are remembered)
are host policy, with defaults in [CONFORMANCE.md section 7](CONFORMANCE.md#7-bounds).

Timers ignore progress entirely. An idle timer that progress reset would let a tool keep a call alive by reporting,
and progress is the tool's own claim, not evidence of useful work. The one allowance is a bridge's own MCP request timeout,
which MCP lets a notification reset; even then it stays under an absolute cap and never runs past the call's deadline.

### 1.8 Ordering

Before the call's result resolves, the implementer stops writing, cancels any delivery in flight, discards the frames it still holds, and ends the stream.
That is all a producer can promise: a frame that a pending read had already taken can still reach the caller after it sees the result,
and waiting for the caller to consume it would let a reader hold up the call. So the caller discards progress it reads once it has the result,
and drops the stream when `tools.call` resolves. A stream that ends says nothing about how the call went.

### 1.9 Never journaled, never the model's

Progress is never written to the session, never part of `agent.op-result.v1`, and never shown to the model.
A reopened conversation shows none. `session.wit` notes this beside the reserved entry kinds.
A harness that tells a model a tool is slow uses its own words and facts it measured, so tool-authored text does not reach the model by this path.

### 1.10 Untrusted text

Every string in a frame is text the tool wrote: the message, the unit, and an `other` name.
Plain text is not enough for a terminal or a log, where a newline, ESC, or a bidirectional override can fake a line of host output,
so whoever shows or logs a frame first removes or escapes control and bidirectional formatting characters.
It then renders the strings only as plain text, never as markup, a link, host UI, or an approval prompt,
and never parses them to decide anything. No part of a frame reaches a model.
Progress grants no authority, answers no approval, moves no timer, and is no reason to retry.
These rules narrow what a misleading message can do. They do not make it safe to read, and nothing here blocks prompt injection.

### 1.11 Binding a watch to one attempt

An id alone does not say which attempt a watch means, because a retry reuses it.
The caller's scope is its provider binding and its authenticated caller or session, and attempts are keyed by (scope, id, generation).
Within its scope, a watch binds to the most recent attempt with the id:
a live one, including one waiting for approval or dispatch, which it follows; one that ended and is still remembered, which ends the watch at once;
or none, for which the watch waits a short grace period. A bound stream never moves to another attempt.
Ended attempts are remembered for a bounded time and number per scope, oldest forgotten first, and a forgotten one counts as none,
so watching before a call is tolerated except across a reused id.
The recommended order is to start `tools.call`, then watch without awaiting the call in between. A guest's import call reaches the implementer when it is made,
so that order is deterministic, and the grace period only covers a watch started just before its call.
`watch-progress` returns its stream at once and waits on the stream, so a caller that awaits the watch first still makes its call in time.
Callers make attempts that reuse an id one after another; concurrent reuse is ambiguous until every such attempt has ended, so an unbound watch ends empty rather than guess.
Only the caller that made an attempt may watch it, so knowing an id grants nothing.

### 1.12 Attribution needs evidence

A host forwards a report only with evidence that it comes from one particular live attempt: the runtime's identity for the calling task, or an instance that serves no other attempt in its lifetime.
"The only call running" is not evidence, because a report a finished call left behind can arrive while the same instance serves the next one.
Dropping an unattributable report is always safe, since wrong attribution is the only harmful outcome, so this does not require any one runtime mechanism.
A host that cannot tell an instance's calls apart gives each call of a reporting tool a fresh instance that serves no other call, or its calls show no progress.
Reusing an instance for a later call without task identity is not enough, for the same reason.

### 1.13 Hosts serve the import, even as a no-op

A tool that imports `tool-reporting` does not bind where nothing serves it. A host that implements this feature should therefore serve it,
as a bounded no-op if it shows progress nowhere, still subject to its import admission. For hosts that predate the feature,
a tool author publishes a build without the import, or composes a small no-op `tool-reporting` component into the tool.

`tool-progress-types` is an interface of value types only, with no functions and no resources.
Wasmtime accepts an import of such an interface with no definition: the 48.0.11 component linker skips type exports when matching an instance import,
and a component importing the same shape ran under the Wasmtime 45.0.1 CLI with no stub. A host that admits imports by its own list must still allow it.
The claim covers value types only; an interface with resources can need a definition at runtime.

## 2. Not adopted, for now

### 2.1 A run event

A `tool-progress` case on `run-event` would let a driver show progress through the agent.
WIT cannot gate a variant case, so the case would change `run-event` for every `agent-run` consumer,
and a driver and an agent on different patch versions would stop linking.
A host that dispatches the tool already has the progress and can show it directly, without a round trip through the agent.
`watch-progress` serves a harness that keeps a view of its own, such as a terminal agent.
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
| `_meta.progressToken` on `tools/call` | Allocated by the bridge. (connection epoch, token) maps to the whole scoped attempt. Exchanged with MCP but never exposed through the WIT API, and never reused while a notification for its earlier use can arrive. |
| `notifications/progress` `progress` | `count.done` |
| `total` | `count.total` |
| `message` | `message` |
| (none) | `count.unit` is `none`; a notification without `message` clears the message |
| A notification with an unknown token, after the attempt ended, or from an earlier connection epoch | Dropped. |
| `progress` that does not increase, or is not finite | Dropped; the call continues. MCP requires each value to increase, so an equal value is dropped on this path, though a typed tool may repeat one. |
| A reconnect that loses the request | The streams bound to that attempt end; they never attach to a new attempt. |
| A task (MCP 2025-11-25 tasks) | `tools.call` stays pending, and the token stays mapped, until the task's terminal result. |
| The bridge's MCP request timeout | May reset on a notification, under an absolute cap and never past the call's deadline. |

`progress == total` is not a result in MCP either. The call ends when the bridge resolves `tools.call`.

## 4. Open questions

1. **When to stabilize.** Once at least two hosts serve it, and the MCP bridge maps it.
2. **A synchronous `report`.** `report` never waits, so it could be a plain `func` that needs no suspension point.
   It is `async` like every other function in the package; revisit if a guest toolchain finds the async import costly.
