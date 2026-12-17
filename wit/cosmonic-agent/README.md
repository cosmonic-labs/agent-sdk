# cosmonic:agent

`cosmonic:agent` lets an agent be written once, as a WebAssembly component, and
run on any host that serves it. It holds the interfaces an agent component uses
to call models, call tools and keep a durable conversation, and the export a
host uses to hand it work. The host decides what each of those reaches, so the
agent never holds an endpoint or a credential. This page is the design note for
the package: how the pieces fit, and what a host, an agent, or a tool author can
rely on. The `.wit` files are the contract;
[`world.wit`](world.wit) lists the worlds, and
[docs/migrating-to-0.4.md](docs/migrating-to-0.4.md) lists what changed from
0.3.0.

## Two sides of an agent

An agent has two interfaces, and they stay separate.

- **What it uses** (the `agent` world): `models` to get a model by a
  workload-scoped alias, `chat` to call it, `tools` to list and call tools,
  and `session` to read and append its conversation. The host serves all four
  and decides what each reaches. An agent never names an endpoint or holds a
  credential.
- **How it is driven** (`runnable-agent`, unstable feature `agent-run`): the
  agent exports `run`, and whatever drives it (a chat UI, an HTTP ingress, an
  event trigger, a parent agent) calls that. `compactable-agent` adds
  `compact`, so a driver can ask for a summary between runs.

```mermaid
flowchart LR
    driver["Driver<br>(chat UI, HTTP ingress,<br>trigger, parent agent)"]
    agent["Agent component"]
    host["Host"]
    tools["Tools<br>(tool components)"]
    driver -->|"calls run"| agent
    agent -->|"models, chat,<br>tools, session"| host
    host -->|"dispatches tool calls"| tools
```

Exporting `run` adds no power: the agent reaches exactly what its imports
allow.

## Where to go next

- **Writing an agent:** target the `agent` world, or `runnable-agent` to be
  driven through `run`. Read [Running an agent](#running-an-agent) and
  [What an agent sees](#what-an-agent-sees). To load tools or start subagents
  while it works, see [docs/features/subagents](docs/features/subagents/README.md); to let
  those subagents exchange messages, see [docs/features/agent-communication](docs/features/agent-communication/README.md).
- **Writing a tool:** read
  [What makes a component a tool](#what-makes-a-component-a-tool), then export
  a typed interface of your own. Export `tools` only to bridge tools defined
  elsewhere, such as an MCP server. To carry your tool's descriptions inside
  its component, see
  [docs/features/tool-documentation](docs/features/tool-documentation/README.md).
  To report how a long call is going, see
  [docs/features/tool-progress](docs/features/tool-progress/README.md).
- **Implementing a host:** the `.wit` files are the contract. Read
  [Running an agent](#running-an-agent), [Session status](#session-status) and
  [Versioning](#versioning), and for the unstable discovery, loading and spawn
  interfaces, [the conformance requirements](docs/features/subagents/CONFORMANCE.md), with
  [those for `mailbox`](docs/features/agent-communication/CONFORMANCE.md) and
  [those for tool progress](docs/features/tool-progress/CONFORMANCE.md).

## Running an agent

`run(message, options)` is one unit of work: the person's message in, the
agent's loop of model and tool calls, a reply out.

- **Acceptance.** `run` returns once the agent has committed the message (and
  `agent.run.v1`) to the session, so a run that fails later still shows what
  was asked. A refusal (`start-error`) writes nothing.
- **Progress.** A stream of `run-event`s: text deltas, whole steps, the
  agent's current `plan` (each event replaces the last) and `compacted` when it
  summarizes its context. Then a future resolves to a `run-outcome` or a
  `run-error`.
- **Cancellation.** Dropping the event stream asks the agent to stop. It ends
  its model call and pending tool calls, records them, and resolves
  `cancelled` once nothing of the run is still running. A driver that wants
  only the outcome still reads and discards events.
- **Unknown tool outcomes.** A tool call that may or may not have taken
  effect stops the run (a timeout on a tool marked read-only aside; see
  `tool-annotations`): the agent records it as unresolved and fails with
  `unresolved-tool-call`, naming the call, so a host can tell the person to
  check it before asking again.
- **Approvals that outlast a run.** A tool call the host holds for a
  grantor waits inside the run, but never past what the run has left. When
  the host stops holding it undecided, it returns
  `not-dispatched(awaiting-approval)` with its id for the request, which
  stays pending. The agent records the op as `cancelled`, tells the model
  the call has not run and waits on approval, and ends the run with
  `finish` `awaiting-approval`. A decision never runs anything by itself:
  the driver starts a later run, the model asks for the call again, and the
  host matches that call to the request by its tool, the tool's grants, and
  the argument bytes `tools.call` receives, then runs it once if approved or
  answers `denied`. When the new call is the recorded one written again, the
  agent sends the arguments it recorded for the first, once. A resume message
  the driver writes itself says the call has not run, never how it was
  decided. A decision no call uses expires. `run` and `tools.call` have the
  rules.
- **One run at a time per session.** The driver enforces it. The agent's own
  `busy` check is a backstop against two drivers on one session.
- **Limits.** `max-steps`, `max-total-tokens` and `max-duration` (counted from
  acceptance) are enforced by the agent so it can end with a reply. A driver
  also enforces what it can meter itself, such as a deadline and byte caps.
- **The journal.** `agent.run.v1`, `agent.run-result.v1`, `agent.plan.v1`,
  `agent.compaction.v1` and the compact entries are reserved in `session`, so
  a host can redraw a conversation from the journal alone.

The host chooses the session: `run` takes no session handle, and the session
stays an import the host binds. Approvals stay at the host's own gates, so an
agent can't fake one. When nobody is there to answer, a run ends
`input-required` and the answer starts the next run.

## Session authorship

The host grants `session` only to the session's agent component. Tools and
driver components never receive it. The host stamps every journal entry and
saved state with a typed `author`:

- `host(origin)` identifies a host action. Its origin is `person`, `schedule`,
  `system`, or `other(name)`.
- `component(identity)` identifies the writing component from its host binding.
- `unknown` means the host has no trusted record of the writer.
- `other(name)` is an unknown author category and carries no control authority.

These describe the writer. An agent that records a person's message still
writes as `component(identity)`. A component cannot choose its stamp or gain
host authorship by writing a role, a kind, or an identity string. `host.*`
kinds are reserved for the host, which refuses a component commit containing
one without writing entries or state.

An agent acts on a control entry only when it understands the kind and its
author is `host`. A host stamp does not make arbitrary payload text an
instruction or an approval. `state.author` identifies the last successful
state writer, even after later entries are appended. It changes atomically
with the state, including on a state-only write.

See the [specification](docs/features/session-authorship/SPEC.md) and
[conformance requirements](docs/features/session-authorship/CONFORMANCE.md).

## Tools

### What an agent sees

`tools.list` returns `tool-def`s: a name, a description, and an `input`:
a JSON Schema for the arguments (`json-schema`), text a grammar constrains
(`grammar`), or plain `text`. `tools.call` takes the model's
`tool-call` as it came, with `json` or `text` arguments, and returns a
`tool-response` with text and attachments, optional structured output, and
`is-error` for a call that ran and failed.

The agent relays what the model produced, JSON or text, so this boundary is
untyped. The agent doesn't need to know any tool's types at build time. The
host checks JSON arguments against the tool's schema; a grammar steers the
model but is not checked, so a tool validates its own text input.

Errors say what is known. `not-dispatched` means this attempt had no effect;
`outcome-unknown` means it may have. `not-dispatched(awaiting-approval)`
means a grantor was asked and has not decided: nothing ran, and it is not a
refusal (see [Running an agent](#running-an-agent)). `tools.list` fails with
`list-error` rather than returning an empty list. A host may cap a tool's output and note
the original size.

### What makes a component a tool

A component becomes a tool by exporting its own interface: it is a **typed
tool**. It exports nothing from `cosmonic:agent` except, optionally,
`tool-documentation`, which is metadata and never a tool. It may import
`tool-reporting` to report progress (see [Tool progress](#tool-progress)). For example, a `github`
package might have `pulls` and `issues` interfaces. A host that serves `tools`
offers its functions to the agent and translates between JSON and the WIT
types. The same component can be imported directly by code that wants the
real types, with no JSON at all.

A **tool provider** is the other side: whatever serves the `tools` interface
an agent imports (the `tool-provider` world). Usually that is the host's tool
dispatcher, which lists the tools the agent is offered and dispatches each
call. A component exports `tools` itself only when it is a bridge to tools
defined elsewhere. An MCP bridge in front of an MCP server works this way: it
lists its own definitions and parses JSON itself.

The types on this boundary live in `tool-types`: tool calls and their
arguments, definitions, responses, errors, and the content they carry (`json`,
attachments, and tool output). `tool-types` uses no other interface, and
`inference-types` uses these types from it, so a tool provider imports only
`tool-types` and nothing of the model side.

A typed tool is not marked as a tool in its WIT. Which components a session
offers as tools is the host's decision, from its catalog, so any component
with a suitable interface can serve, including one published by someone else.

A host translates typed tools like this:

- Every function of each exported interface outside `wasi:*` and
  `cosmonic:agent/*` becomes a tool. Its name is the function name in snake
  case (a host may present a different name to the model), and its
  description is the function's doc comment.
- A function whose only parameter is a record takes the record's fields as its
  arguments, so each field's doc comment describes one argument. Write the
  default an `option` field takes into its comment.
- JSON property names are the WIT names in snake case. `option<T>` may be
  omitted or `null`; a `bool` may be omitted and means `false`. A variant is
  `"case"`, or `{"case": payload}` with a payload; flags are a list of names.
- A `result`'s `err` is an error the model reads, not a failed call. A result
  record with a `text` field is shown as that text, with its other fields as a
  short JSON header. A field named `image`, a record of `media-type` and
  `data`, is passed to the model as an image.
- A function whose single parameter is a `string` and whose doc comment has a
  paragraph starting `Freeform:` is offered with `text` input.
- Functions that take or return resources, streams or futures have no JSON form
  and are not offered.
- Descriptions come from the tool's WIT package, because a built component
  keeps types but not doc comments. The package's standard binary encoding
  carries them (wit-component's `package-docs`), and a host uses them only
  when the package matches the component's types exactly.
- The package reaches the host one of two ways: pinned next to the component
  as a second artifact, or inside the component, from a generated provider
  that exports `tool-documentation` (unstable behind `agent-tool-documentation`).
  A host reads it without running guest code from a provider of the exact
  static shape, or calls it once it may instantiate the component, validates
  it the same way, and offers the export as no tool. See
  [docs/features/tool-documentation](docs/features/tool-documentation/README.md),
  its [specification](docs/features/tool-documentation/SPEC.md), and its
  [conformance](docs/features/tool-documentation/CONFORMANCE.md) requirements.

### Discovery and loading

An agent can find and add tools during a session.
Most harnesses need do nothing:
the host offers two tools of its own, `find_tools` where the agent may discover
and `load_tools` where it may load,
the model calls them,
and new tools appear in the next `tools.list`
(so list again before each model call).

A harness that manages tools in code imports `tool-discovery` and `tool-loading`
(unstable behind `agent-tool-loading`).
That covers preloading, telling `offered` from `next-run`, setting aside,
and waiting until a tool is callable in the same run.
Both are one mechanism:
the host's tools are an adapter over the interfaces,
with the same catalog, approvals and function budget.

`session-tree` and `spawn` (unstable behind `agent-spawn`)
let an agent read the session tree it belongs to and its remaining budget,
and start named subagents (agent sessions of their own), possibly on other machines.
A subagent's reach never exceeds its ancestors'.
See [docs/features/subagents](docs/features/subagents/README.md), its [specification](docs/features/subagents/SPEC.md)
and [conformance](docs/features/subagents/CONFORMANCE.md) requirements.

`mailbox` (unstable behind `agent-swarm`) lets the sessions of one tree communicate:
a parent and the subagents it chose each hold a mailbox, and exchange plain-text messages while they run.
The implementer routes every message and stamps its sender, and no message carries authority.
See [docs/features/agent-communication](docs/features/agent-communication/README.md) and its [conformance](docs/features/agent-communication/CONFORMANCE.md) requirements.

### Tool progress

`tool-progress` and `tool-reporting` (unstable behind `agent-tool-progress`,
which needs no other feature) let a long tool call say how it is going, for a
person to see. A typed tool imports `tool-reporting` and calls `report` while
its own function is still running, so its signatures do not change. An agent
imports `tool-progress` beside `tools`, starts a call, then calls
`watch-progress` with its id; the watch follows that one attempt. `tools.call` stays the only way to run and to cancel a call, and `tools`
itself is unchanged. Each frame is a snapshot holding a short message, a
count, or both, and a host may drop or replace frames. The stream ends before the call's result
resolves. Progress is untrusted text the tool wrote: it is shown only as plain
text, never journaled, and never shown to the model. See
[docs/features/tool-progress](docs/features/tool-progress/README.md), its
[specification](docs/features/tool-progress/SPEC.md), and its
[conformance](docs/features/tool-progress/CONFORMANCE.md) requirements.

## Session status

`session-status` (unstable behind the `agent-session-status` feature,
which needs `agent-run` as well) reports where a session stands, so every
implementer reports it the same way: a desktop app's session list, a
cluster's session API, and a component that drives an agent. Its types are in
`session-status-types`, an interface with no functions, so another interface
can carry a status without importing the functions. It reports three facts,
each independent of the others, so every combination is valid:

| Fact | What it says |
| --- | --- |
| `activity` | What is in progress now: `idle`, `running` with the run's id, or `compacting` when the driver asked for a compaction. A run is `running` from when the implementer accepts it, and a run waiting on a grantor, or on the person's answer, is still `running`. |
| `needs-input` | Set while the implementer holds something for a person, with what kind: `approval` (a tool call or outbound request waiting to be allowed), `tool-addition` (a tool waiting to be added) or `review` (a change waiting for review). It can be set with or without a run in progress. |
| `last-run` | The most recent run that ended, and how: `replied` with its `finish`, `failed` (a run error, or the agent trapped), `interrupted` (the implementer stopped or restarted before `run` returned, other than to cancel), or `cancelled` (the implementer carried out a cancellation). It stays set while the next run is in progress. A `run` call refused with a `start-error` never started, so it leaves `last-run` alone. Only a clear by the driver or a person resets it; a clear the agent makes itself does not. |

### The state to show

A badge or a session list shows one state. A caller derives it from the three
facts by taking the first row that applies:

| State | When |
| --- | --- |
| needs input | `needs-input` is set. |
| working | `activity` is not `idle`, including an activity this version does not name. |
| failed | `last-run` ended `failed` or `interrupted`. |
| done | `last-run` ended `replied`. |
| idle | Otherwise: no run has ended since the session began or was cleared, the last run was cancelled, or it ended in a way this version does not name. |

### What sets the facts

The implementer, whatever serves the import, sets all three facts only from
what it observed itself: the run or compaction it is driving, what it holds
at its gates, and how each run it drove ended, by the outcome or error `run`
returned, a cancellation it carried out, a trap, or a stop or restart that cut
the run off. An agent can't set any of them, and a model can't either: even
the agent's own `session.clear` leaves `last-run` as it was. The run result an
agent writes to the journal is the agent's own report, so a run cut off before
`run` returned is `interrupted` even when the journal holds a result for it.

The one value the agent reports is the `finish` inside `replied`, which
arrived in the run's outcome. A caller routes on it, to tell a finished run
from one stopped at a limit or one that asked a question, and never allows
anything on it. `needs-input` comes from the implementer's gates, never from
a reply that asks a question: a run that finishes `input-required` ends
`replied`, and the person's answer starts the next run.

The activities, the kinds of hold and the run endings will grow. Until a
release names a new one, the implementer reports it as `other` with its
kebab-case name, and a caller may show the name but treats the value as
unknown. An unknown value on one fact leaves the other two readable.

Every string the implementer puts in a status or an error is its own words,
at most 256 bytes. It never holds text an agent, a model or a tool wrote, a
secret or credential value, or a binding, storage or infrastructure name the
caller was not shown. The agent's `finish` is the one exception, and it is
marked as the agent's own.

### Reading and watching

`get` reads the status once. `watch` follows it: it returns a stream whose
first item is the status when the watch began, then each change in order, and
a future that says why the stream ended. The future resolves `ok` when the
caller dropped the stream. Otherwise it carries what a fresh `get` would
answer at that moment: `ended` when the session ended, `denied` when the
caller's access was withdrawn, or `unavailable` when the implementer could not
keep the watch going. After `unavailable`, a caller that watches again starts
from the status then, so it loses no change beyond the short-lived values a
slow reader may miss anyway. Clearing the session is a change on the stream,
not an end. An implementer bounds how many watches a caller holds open.

The import is all a component needs to read the status, so watching a session
never grants driving it. Times are `wasi:clocks/system-clock` instants, so
the import (or `session-status-types` alone) also brings in `system-clock`,
which lets the component read the wall clock. Like `session` and `run`, it
never names a session: the implementer binds the one it reports. It stays unstable until more than one
implementer adopts it, so its shape can still change.

## Holds

A hold is something the host keeps at one of its gates until a grantor (a
person, policy a person wrote, or an auditor the host installs) decides it:
a tool call waiting to be allowed, a tool waiting to be added, or a change
waiting for review. `session-status` says whether one is held for a person.
`holds` (unstable behind `agent-holds`, which needs `agent-run` and
`agent-session-status`) lists each pending hold, with the tool call and
arguments it asks about, follows them as they change, and decides approvals
of tool calls: `approve` or `deny`, each with an optional note. A hold is
decidable there exactly when it carries a tool call. A tool waiting to be
added, or a subagent waiting for admission, is approved on its full reach,
which `holds` does not carry, so those stay with the host's own approval
flow, as does an outbound request held at egress.

- **Only a grantor's component holds it.** The host grants `holds` to a
  driver that asks a person, or to an auditor, never to the agent, a tool
  component, or any session in the agent's tree. The agent never sees or
  decides an approval.
- **One id everywhere.** A hold's id is the one
  `not-dispatched(awaiting-approval)` carries and the one `pending-approval`
  shows, so an adapter that serves an approvals endpoint can join them. The
  agent knows the id too, so it is not a secret and grants nothing: such an
  adapter authenticates the grantor itself.
- **Show what the host wrote.** A grantor's component renders what is about
  to be decided from `pending`, never from the agent's journal. The host
  checks the caller against each hold's route, so a hold routed to another
  grantor answers `denied`.
- **A decision applies where the hold is.** A call still held in its run gets
  its answer at once. A call that already returned
  `not-dispatched(awaiting-approval)` gets nothing: the decision waits for
  the matching call a later run makes, as
  [Running an agent](#running-an-agent) describes.
- **`watch` follows them.** It streams each hold as it is raised and what
  became of it (approved, denied, used, expired, or withdrawn), each with
  the `op` of the tool call it concerns, so a caller learns of holds without
  polling. Holds are never written to the agent's journal, which the agent
  can read and clear.

## Versioning

Every change to this package lands here first, as a pull request, before
hosts and agents adopt it.

- A breaking change bumps the minor version (0.4.0 to 0.5.0). Adding a case to
  a variant, a field to a record or a function to an interface a guest exports
  (`tools`, `run`) is breaking for compiled consumers, and so is turning an
  enum into a variant, as 0.5.0 did to `effort`.
- An additive change bumps the patch version (0.4.0 to 0.4.1) and carries
  `@since` for the new items. New interfaces, and new functions on interfaces
  the host serves, are additive.
- Published artifacts never change. Interfaces that may still move are behind
  `@unstable` features (`agent-run`, `agent-session-status`,
  `agent-tool-loading`, `agent-spawn`, `agent-swarm`,
  `agent-tool-documentation`, `agent-tool-progress`, and `agent-holds`
  today). An unstable item can change
  shape in any patch release, and no compatibility holds across patches for
  it, so a consumer of an unstable feature pins the exact version.
- `agent-run` and `agent-tool-loading` can each be enabled on their own.
  `agent-session-status` requires `agent-run`. Enable all three when using
  `agent-spawn`, and all four when using `agent-swarm` (the gate on `mailbox`).
  `agent-spawn` does not resolve without its three, so neither does
  `agent-swarm`. `agent-holds` requires `agent-run` and
  `agent-session-status`. CI checks each of these combinations. A stable item
  cannot use an unstable one, so features stabilize in that order:
  `agent-run`, then `agent-session-status` and `agent-tool-loading`, then
  `agent-spawn` and `agent-holds`, then `agent-swarm`. `agent-tool-documentation` and
  `agent-tool-progress` each need no other feature and can stabilize on
  their own.
- Versions never contain "draft".

### Catch-all cases

A variant that can grow ends in an `other` case, so an implementer can
report a case this version does not name without a breaking release. What
it carries depends on what the variant is:

- A variant that names something (a state, a kind, a source, a limit, an
  event) ends in `other(string)`: the kebab-case name of the unnamed case,
  never empty. Each says what a receiver does with an unknown case, and a
  variant the caller builds says the implementer answers `invalid`.
- A failure ends in `other(option<string>)`: diagnostic detail a caller
  logs and never parses.

This follows WASI 0.3, whose error codes carry `option<string>` and whose
`wasi:http` method and scheme carry `string`. `finish` is the one variant
whose `other` carries text the agent wrote; wherever that text could reach someone
it should not, such as a subagent's status shown to its parent, the implementer
replaces it with an empty string.
