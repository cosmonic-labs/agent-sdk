# Tool progress: conformance

What must hold for `tool-progress`, `tool-reporting`, and `tool-progress-types` beyond the WIT signatures.
[README.md](README.md) explains the model and [SPEC.md](SPEC.md) gives the reasons.
Everything is unstable.

The parties are **a host**, which dispatches tool calls, serves `tools` and `tool-progress` to an agent, and serves `tool-reporting` to typed tools;
**a bridge**, a component that exports `tools` and `tool-progress` for tools defined elsewhere, such as an MCP bridge;
**a typed tool**, which imports `tool-reporting`; and **a caller**, the agent or harness that imports `tool-progress`.
"The implementer" is whichever of a host or a bridge serves `tool-progress`.

## At a glance

| If you implement | Read | The hardest requirements |
| --- | --- | --- |
| A host | 1 to 7 | Attribute every report or drop it, never let progress hold up a tool, end the stream before the result, never journal progress or show it to a model, and render it as plain text. |
| A bridge | 1 to 6, and 8 | The same, plus keep `progressToken` inside the bridge and drop unknown or late notifications. |
| A typed tool | 9 | Report snapshots, keep the numbers valid, and put nothing the model needs in progress. |
| A caller | 10 | Take results only from `tools.call`, and never pass a tool's message to a model. |

Section 11 lists the cases a conforming implementer passes.

## 1. Cancellation stays on `call`

1.1 Dropping a pending `tools.call` requests cancellation, exactly as without this feature.

1.2 Dropping a progress stream stops delivery to that stream and nothing else. The call, its deadline, and any other stream on it are unaffected.

1.3 A call that is cancelled ends its progress streams as any ended call does (section 3).

## 2. Attribution

2.1 A host attributes a report to the call the reporting component is serving when it reports.

2.2 When a host cannot tell which call a report belongs to, it drops the report. Examples: several calls running at once on one instance with no way to tell them apart,
a report during instantiation, and a report after the call's function returned.

2.3 A report never reaches a caller other than the one that made the call.

## 3. Lifetime and ordering

3.1 `watch-progress(id)` follows the caller's own call with that `tool-call.id`, made through the `tools` the same implementer serves.

3.2 When no such call is running, the implementer waits for one to start for a bounded time (section 6), then ends the stream with no frames.
An id the caller has not used, or one another caller used, is treated the same way and reveals nothing.

3.3 A stream for a call that already ended ends at once with no frames.

3.4 When a call ends, for any reason, the implementer drops any unread frame on each of its streams, ends them, and only then resolves `tools.call`.
No frame is delivered after the result.

3.5 A stream follows one attempt. A retry with the same id needs a new watch.

3.6 Frames are delivered in the order the tool reported them, less any that were dropped or replaced.

## 4. Never holding anything up

4.1 `report` returns promptly whether or not anyone is watching. A host never makes it wait for a reader.

4.2 The implementer keeps at most the latest unread frame per stream. A newer frame replaces it.

4.3 Progress never delays a call's result, its cancellation, or its deadline. Reporting never extends a deadline: a host that resets an idle timer on progress also keeps an absolute limit, so a tool cannot keep itself running by reporting.

4.4 Bound work at the point a frame arrives: validate and drop before anything is queued.

## 5. Frames

5.1 A frame is malformed when `done` or `total` is not finite or is negative, or when `done` is less than the `done` of the call's previous accepted frame.
A malformed frame is dropped. It never fails the call.

5.2 `done` equal to `total` never ends a call or implies its result.

5.3 A frame of kind `other` is ignored by a receiver that does not know the kind. Its name is never empty.

5.4 A host may shorten a message (section 6), cutting at a character boundary.

5.5 Progress is rendered only as plain text, never as markup, a link, host UI, or an approval prompt, and is never parsed to decide anything.
It grants no authority, answers no approval, and is no reason to retry. Nothing here blocks prompt injection, and no document should say it does.

## 6. Bounds

These are host policy. The values are defaults; a host may change them and states its own in its documentation.

| Bound | Default |
| --- | --- |
| Message shown | 256 bytes of UTF-8, cut at a character boundary |
| Message accepted at all | 4 KiB; a longer one makes the frame malformed |
| `unit` | 32 bytes; a longer one is dropped from the frame |
| `other` name | 64 bytes; a longer one makes the frame malformed |
| Frames delivered per stream | 4 per second; in between, a newer frame replaces the unread one |
| Wait for an unknown id | 10 seconds |
| Open streams per caller | 64; past that, `watch-progress` returns a stream that ends with no frames |

## 7. Journal and model

7.1 Progress is never written to the session journal and never appears in `agent.op-result.v1`. A reopened conversation shows none.

7.2 A host never shows progress to a model. A harness that tells a model a tool is still running uses its own words and facts it measured, such as elapsed time.

7.3 A host may log progress for diagnosis under its usual bounded logging policy. A log is not a journal and is never replayed.

## 8. MCP bridges

8.1 A bridge sets `_meta.progressToken` on `tools/call`, unique among its active requests, and maps it to the `tool-call.id`. The token never leaves the bridge.

8.2 It maps each `notifications/progress` to one frame: `progress` to `count.done`, `total` to `count.total`, `message` to `message`, and `unit` to `none`.

8.3 It drops a notification whose token is unknown, belongs to a call that has ended, or breaks section 5.1.

8.4 For an MCP task, the token stays mapped until the task ends.

## 9. Typed tools

9.1 Report snapshots: the whole count so far, never an increment.

9.2 Keep `done` and `total` finite and not negative, and keep `done` from decreasing.

9.3 Keep each message to one line under 200 characters.

9.4 Put nothing the model needs in progress. The result is the only thing a model reads.

## 10. Callers

10.1 Start `watch-progress` just before or just after `tools.call`, with the same id.

10.2 Take the result only from `tools.call`. A stream that ended says nothing about success.

10.3 Never pass a tool's progress message to a model.

## 11. Cases

| Case | Expected |
| --- | --- |
| A call whose tool reports nothing | The stream ends with the call, with no frames. |
| A watch started before the call | Frames arrive once the call starts. |
| A watch for an id never used | The stream ends with no frames after the bounded wait. |
| A watch for another caller's call id | The same as an id never used. |
| A watch for a call that already ended | The stream ends at once with no frames. |
| A caller that never reads the stream | The tool's `report` calls return promptly, and the call's result resolves on time. |
| Many reports while the reader is slow | The reader sees the latest frame, never an older one after a newer one. |
| The caller drops the stream | The call continues and resolves normally. |
| The caller drops the pending `tools.call` | Cancellation is requested; the stream ends before or with the call's end. |
| A frame read after the result resolved | Never happens: the stream ended first. |
| A frame with `done` decreasing, negative, or `NaN` | Dropped; the call continues. |
| A frame with `done == total` | Shown as progress; the call is still running. |
| A frame of kind `other` | Ignored by a receiver that does not know the kind. |
| A report with no call being served | Dropped. |
| A retry with the same id | The old stream has ended; a new watch follows the retry. |
| More open streams than the bound | The extra stream ends with no frames. |
| MCP: a notification with an unknown token | Dropped. |
| MCP: a notification after the result | Dropped. |
| MCP: fractional `progress` and `total` | Delivered unchanged. |
| A reopened conversation | Shows no progress. |
