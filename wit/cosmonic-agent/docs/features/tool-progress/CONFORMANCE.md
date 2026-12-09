# Tool progress: conformance

What must hold for `tool-progress`, `tool-reporting`, and `tool-progress-types` beyond the WIT signatures.
[README.md](README.md) explains the model and [SPEC.md](SPEC.md) gives the reasons.
Everything is unstable.

The parties are **a host**, which dispatches tool calls, serves `tools` and `tool-progress` to an agent, and serves `tool-reporting` to typed tools;
**a bridge**, a component that exports `tools` and `tool-progress` for tools defined elsewhere, such as an MCP bridge;
**a typed tool**, which imports `tool-reporting`; and **a caller**, the agent or harness that imports `tool-progress`.
"The implementer" is whichever of a host or a bridge serves `tool-progress` to the caller.
A host often dispatches to a bridge, and then it is the implementer for its caller and a watcher of the bridge (section 8).

An **attempt** is one `tools.call` with a given id, from when the implementer accepts it until it resolves, on every path:
a result, an error before dispatch, a cancellation, or a lost reply. A retry with the same id is a new attempt.
A caller's **scope** is its provider binding and its authenticated caller or session. Attempts are keyed by (scope, id, generation), where the generation counts the attempts with that id in that scope.

## At a glance

| If you implement | Read | The hardest requirements |
| --- | --- | --- |
| A host | 1 to 8 | Bind each watch to one attempt in the caller's scope, attribute reports only with evidence, never let progress hold anything up or move a timer, end the stream before the result, sanitize every string, and never journal progress or show it to a model. |
| A bridge | 1 to 7, and 9 | The same, plus map (connection epoch, token) to the whole scoped attempt and drop unknown, stale, or equal-value notifications. |
| A typed tool | 10 | Report whole snapshots, keep the numbers valid, and put nothing the model needs in progress. |
| A caller | 11 | Call, then watch; watch a retry anew; take results only from `tools.call`; discard progress read after the result. |

Section 12 lists the cases a conforming implementer passes.

## 1. Cancellation stays on `call`

1.1 Dropping a pending `tools.call` requests cancellation, exactly as without this feature.

1.2 Dropping a progress stream stops delivery to that stream and nothing else. The call, its deadline, and any other stream on it are unaffected.

1.3 A cancelled attempt ends its streams as any ended attempt does (section 3).

## 2. Watching and binding

2.1 `watch-progress` registers a stream and returns it promptly. Any wait (2.4) runs on the stream, never before the function returns.

2.2 The implementer binds a stream, within the caller's scope, to the most recent attempt with the id that it still knows of:

| Most recent attempt | The stream |
| --- | --- |
| Accepted and not ended, including one waiting for approval, a queue, or dispatch | Follows it. |
| Ended, and still remembered (2.8) | Ends at once, with no frames. |
| None, or ended and forgotten (2.8) | Waits the grace period (section 7) for one to be accepted, binds to it if one is, and otherwise ends with no frames. |

2.3 An attempt is registered when `tools.call` is accepted, before any approval or queue wait, so a watch can bind to it while it waits.

2.4 The grace timer starts when the stream is registered and stops when it binds. Waiting streams count toward the open-stream bound.

2.5 A bound stream never moves to another attempt. A watch started before a retry of an ended id ends at once while the ended attempt is remembered, and otherwise waits the grace period and may bind to the retry. So watching before a call is tolerated except across a reused id: a retry is followed by a new watch started after the retry is made.

2.6 Callers make attempts that reuse an id one after another. When two attempts with the same id are live at once in one scope, the id is ambiguous until both have ended: a stream not yet bound ends with no frames, even after one of the two ends, and a stream already bound keeps its attempt.

2.7 Only the caller that made the attempt, in its own scope, may watch it. The same id in another scope names a different attempt. Knowing an id grants nothing, and a watch from another scope behaves as if no attempt exists.

2.8 The implementer remembers ended attempts per scope for a bounded time and number (section 7). When the number is reached, it forgets the oldest ended attempt first. An id whose ended attempt has expired or been forgotten this way counts as having no remembered attempt, and a watch for it takes the grace path.

## 3. Delivery, lifetime, and ordering

3.1 The implementer keeps the latest accepted `report` for each live attempt, and starts each new stream with it. It never retains or replays an `other` frame, keeps no other history, and keeps nothing once the attempt ends.

3.2 After that, frames arrive in the order the tool reported them, less any that were dropped or replaced.

3.3 Before the call's result resolves, the implementer stops writing to the attempt's streams, cancels any delivery in flight, discards every frame it still holds, and ends the streams. Then it resolves `tools.call`.

3.4 A frame that a pending read had already taken can still reach the caller after the result. That is allowed; the caller discards it (11.3).

## 4. Never holding anything up

4.1 `report` returns promptly whether or not anyone is watching. A host never makes it wait for a reader.

4.2 The implementer keeps at most the latest unread frame per stream. A newer `report` replaces it. An `other` frame never replaces an unread `report`: the implementer drops the `other` frame.

4.3 No timer or deadline a host enforces on a call moves because of progress: idle timers, absolute deadlines, and approval timeouts all ignore it. The one exception is a bridge's own MCP request timeout (9.6).

4.4 Bound work where a frame arrives: validate and drop before anything is queued.

## 5. Frames

5.1 A `report` replaces the whole display for its attempt. A field that is `none` clears what that field showed, and a report with neither field clears the display.

5.2 Whoever drops or replaces frames keeps whole reports and never combines fields from different reports.

5.3 A frame is malformed when `done` or `total` is not finite or is negative, or when `done` is less than the `done` of the last count accepted in the same attempt, however many count-free reports came between. An equal `done` is valid from a typed tool. A malformed frame is dropped and never fails the call.

5.4 `done` equal to `total` never ends a call or implies its result.

5.5 A receiver that does not know an `other` kind ignores it, and it never replaces what a `report` showed. Its name is never empty.

5.6 A host may shorten a message (section 7), cutting at a character boundary.

## 6. Text

6.1 Every string in a frame is tool-written text: the message, the unit, and an `other` name.

6.2 Whoever shows or logs a frame, a host or a caller, first removes or escapes control characters (including newlines, carriage returns, and ESC) and bidirectional formatting characters (embeddings, overrides, and isolates) in every such string.

6.3 Whoever shows a frame renders its strings only as plain text, never as markup, a link, host UI, or an approval prompt, and never parses them to decide anything.

6.4 Progress grants no authority, answers no approval, and is no reason to retry. Nothing here blocks prompt injection, and no document should say it does.

## 7. Bounds

These are host policy. The values are defaults; a host may change them and states its own in its documentation.

| Bound | Default |
| --- | --- |
| Grace for an id with no attempt yet | 2 seconds |
| Remembered ended attempts | 30 seconds each, and at most 256 per caller scope, oldest forgotten first |
| Message shown | 200 characters (Unicode scalar values), cut at a character boundary |
| Message accepted at all | 4 KiB of UTF-8; a longer one makes the frame malformed |
| `unit` | 32 characters (Unicode scalar values); a longer one is dropped from the frame |
| `other` name | 64 bytes; a longer one makes the frame malformed |
| Frames delivered per stream | 4 per second; in between, a newer frame replaces the unread one |
| A bridge's MCP request timeout, however often progress resets it (9.6) | Capped at 5 minutes from the request, and never past the call's deadline |
| Open streams per caller, waiting or bound | 64; past that, `watch-progress` returns a stream that ends with no frames |

## 8. Hosts

8.1 A host that implements `agent-tool-progress` should serve `tool-reporting` to the typed tools it runs, as a bounded no-op if it shows progress nowhere. The import still goes through the host's import admission like any other.

8.2 A host accepts an import of `tool-progress-types` with no definition: it is an interface of value types only, with no functions and no resources.

8.3 A host forwards a report only with evidence that it comes from one particular live attempt, such as the runtime's identity for the calling task, or an instance that serves no other attempt in its lifetime. It never infers the attempt from being the only one running, or from state kept for the whole instance. Without evidence it drops the report. Examples it drops: a report made during instantiation, a report a finished attempt left behind that arrives during the next one, and a report from one of several attempts on one instance that it cannot tell apart.

8.4 Where a host cannot tell an instance's attempts apart, it should give each attempt of a tool that imports `tool-reporting` a fresh instance that serves no other attempt in its lifetime. Otherwise that tool's attempts show no progress, and the host documents it.

8.5 A host that dispatches to a provider component exporting `tool-progress`, such as a bridge, watches that component with the id it passed to the component's `call`, and relays what it reads to its own caller as untrusted reports under sections 3 to 7.

8.6 Progress is never written to the session journal, never appears in `agent.op-result.v1`, and never reaches a model. A reopened conversation shows none.

8.7 A host may log progress for diagnosis under its usual bounded logging policy, after 6.2. A log is not a journal and is never replayed.

## 9. MCP bridges

9.1 A bridge sets `_meta.progressToken` on `tools/call` and maps (connection epoch, token) to the whole scoped attempt. The token is exchanged with the MCP server but never exposed through the WIT API.

9.2 It never reuses a token while a notification for its earlier use can still arrive, and it rejects notifications from an earlier connection epoch.

9.3 It maps each `notifications/progress` to one frame: `progress` to `count.done`, `total` to `count.total`, `message` to `message`, and `unit` to `none`. A notification without `message` clears the message, as 5.1 says.

9.4 It drops a notification whose token is unknown, belongs to an attempt that has ended, or comes from an earlier epoch. It also drops one whose `progress` does not increase over the last accepted value: MCP requires each value to increase, so an equal value is invalid on this path even though a typed tool may repeat one.

9.5 When a mapping is lost, such as on a reconnect that does not keep the request, the bridge ends the streams bound to that attempt. It never attaches them to a new attempt.

9.6 A bridge may reset its own MCP request timeout when a notification arrives, as MCP allows, but only under an absolute cap (section 7) and never past the call's deadline.

9.7 For an MCP task, `tools.call` stays pending until the task's terminal result, not only until the server answers the task's creation, and the token stays mapped until then.

## 10. Typed tools

10.1 Report whole snapshots: the whole count so far, never an increment, and the message that goes with it.

10.2 Keep `done` and `total` finite and not negative, and never let `done` go down. Repeating a value is fine.

10.3 Keep each message to one line under 200 characters.

10.4 Put nothing the model needs in progress. The result is the only thing a model reads.

10.5 For hosts that do not implement `agent-tool-progress`, publish a build without the import, or compose a small no-op `tool-reporting` component into the tool.

## 11. Callers

11.1 Start `tools.call`, then `watch-progress` with the same id, without awaiting the call in between.

11.2 To follow a retry, start a new watch after the retry is made. Make attempts that reuse an id one after another.

11.3 Take the result only from `tools.call`. Once you have it, discard any progress you read and drop the stream. A stream that ended says nothing about success.

11.4 Never pass any part of a frame to a model.

11.5 A caller that shows or logs a frame, a terminal harness included, applies 6.2 and 6.3.

## 12. Cases

| Case | Expected |
| --- | --- |
| Call, then watch | The stream binds to the attempt and starts with its latest accepted `report`, if any. |
| Watch awaited first, call started after | `watch-progress` returned at once; the stream binds when the call is accepted within the grace period. |
| Watch for an id never used | The stream ends with no frames after the grace period. |
| Watch for a call waiting for approval longer than the grace period | The stream is bound to that attempt and stays open. |
| Watch for an attempt that ended and is still remembered | The stream ends at once with no frames. |
| Watch for an id whose ended attempt expired | Treated as no attempt: the stream waits the grace period, then ends with no frames. |
| Watch for an id evicted when the scope reached its ended-attempt bound | The oldest ended attempt was forgotten first; treated as no attempt. |
| Watch before a retry of a remembered ended id | The stream ends at once; a watch after the retry follows the retry. |
| Watch before a retry of a forgotten ended id | The stream waits the grace period and binds to the retry if it is accepted in time. |
| Watch during a retry | Follows the retry. |
| A bound stream when its attempt ends and a retry starts | The stream ends with the first attempt; it never moves to the retry. |
| Two live attempts with the same id in one scope | An unbound watch ends with no frames; a bound one keeps its attempt. |
| One of two concurrent attempts with the same id has ended, the other is live | The id is still ambiguous: an unbound watch ends with no frames. |
| The same id in two sessions | Each watch sees only its own session's attempt. |
| A watch for another caller's id | Behaves as an id never used. |
| A call whose tool reports nothing | The stream ends with the call, with no frames. |
| A caller that never reads the stream | `report` returns promptly, and the result resolves on time. |
| Many reports while the reader is slow | The reader sees the latest report, never an older one after a newer one. |
| `report`, then `other`, unread | The reader gets the `report`; the `other` is dropped. |
| `report`, then `other`, then a new watcher | The new watcher starts with the `report`. |
| A report with no count after one with a count | The count clears from the display; a later count is still compared with the earlier one. |
| A report with neither field | The display clears. |
| `done` equal to the previous `done`, from a typed tool | Accepted. |
| `done` decreasing, negative, or `NaN` | Dropped; the call continues. |
| `done == total` | Shown as progress; the call is still running. |
| A message with ESC, newlines, or a bidi override | Shown and logged, by a host or a caller, with those characters removed or escaped. |
| The caller drops the stream | The call continues and resolves normally. |
| The caller drops the pending `tools.call` | Cancellation is requested; the streams end before the attempt resolves. |
| A frame read after the result | The caller discards it. |
| Progress arrives while an idle timer runs | The timer is not reset. |
| Two calls interleaved on one instance, no task identity | Their reports are dropped. |
| A report left behind by a finished call, arriving during the next call on the same instance | Dropped; never shown as the next call's. |
| A fresh instance per call, serving no other call | Each call's reports reach only its own watchers. |
| An instance reused for the next call, no task identity | Reports are dropped. |
| A report during instantiation | Dropped. |
| A host relaying from a bridge that exports `tool-progress` | The host's caller sees the bridge's frames, bounded, and still treated as untrusted. |
| A tool importing `tool-reporting` on a host that admits and serves it but shows no progress | The tool binds, and every report is dropped. |
| A component importing `tool-progress-types` with no definition | Accepted. |
| More open streams than the bound | The extra stream ends with no frames. |
| MCP: a notification with an unknown token | Dropped. |
| MCP: a notification after the attempt ended | Dropped. |
| MCP: a notification from an earlier connection epoch | Dropped. |
| MCP: an equal consecutive `progress` | Dropped. |
| MCP: fractional `progress` and `total` | Delivered unchanged. |
| MCP: a reconnect that loses the request | The bound streams end. |
| MCP: a task | `tools.call` stays pending, and frames keep arriving, until the task's terminal result. |
| A reopened conversation | Shows no progress. |
