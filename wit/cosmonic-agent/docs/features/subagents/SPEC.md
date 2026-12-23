# Subagents: specification

The design of `tool-discovery`, `tool-loading`, `session-tree`, and `spawn`, and the reason for each decision in it,
for people implementing them or reviewing the interfaces.
The WIT comments say what a caller can rely on;
[CONFORMANCE.md](CONFORMANCE.md) says what a host and an implementer must do;
[README.md](README.md) explains the model and walks through common tasks.
Everything is unstable and cheap to change before `@since`.

Each decision below is stated in its first sentence, followed by why.

## 1. Security model

### 1.1 A subagent never exceeds its ancestors

A subagent's reach (what it can read and send data to)
never exceeds what its ancestors hold plus what a grantor approved for that subagent.
This is checked again each time the subagent starts a run or loads a tool component,
by provenance: each of the subagent's grants and tool components records what it rested on
(an ancestor's grant or entry, or a grantor's approval of this subagent),
and that authority is checked as it stands now.
Anything beyond a caller's ceiling (what it may add without asking)
waits on a grantor: policy, an auditor, or a person.

### 1.2 Reach comes from the binary

Reach is a component's grants limited to the interfaces it actually imports,
read from the binary before it runs and shown to whoever approves it.

### 1.3 One enforcer

The implementer is the only enforcer, and every grantor's decision takes effect through it:
it serves every import, dispatches every tool call,
meters every model call and holds every budget.

### 1.4 What this does not claim

Redaction is not a boundary, since a model can paraphrase anything it read.
A subagent's final reply is a declassification channel by nature.
Nothing here blocks prompt injection.

## 2. Shape

### 2.1 Interfaces

| Interface | The caller may | Gate |
| --- | --- | --- |
| `tool-component-types` | (types only: grants, tool component sources, states) | `agent-tool-loading` |
| `tool-discovery` | ask which tool components are available | `agent-tool-loading` |
| `tool-loading` | load tool components into itself and set them aside | `agent-tool-loading` |
| `spawn-types` | (types only: session state, runs, budgets) | `agent-spawn` |
| `session-tree` | read the session tree it belongs to: where it sits, its remaining budget, and the sessions below it | `agent-spawn` |
| `spawn` | start subagent sessions and drive them | `agent-spawn` |

### 2.2 One power per interface

Each interface grants one power, so a component's import list says what it may do.
A leaf agent can read its place and remaining budget (`session-tree`) without being able to spawn,
and only a component that imports `spawn` can start or drive a session.

### 2.3 Reading the session tree is one power, acting on it is another

`session-tree` holds every read of the session tree,
in both directions: the caller's own place and remaining budget, and the sessions below it.
`spawn` is the only power that acts on the tree.
This merges what would otherwise be two read interfaces, one looking up and one looking down,
because the line that matters for what a component can do is reading versus acting.

- **Reading changes nothing.** Every record it returns is the implementer's own,
  and below the caller's direct subagents it carries nothing a subagent chose (CONFORMANCE 7.15).
- **Splitting reads protects nothing.** A caller sees only the sessions its own component spawned,
  so a subagent without `spawn` sees an empty list,
  and a separate interface for looking down would only lengthen the import list.
- **It is a familiar shape.** An OS process tree works the same way:
  a process reads its own parent and lists its subagents,
  and starting or signalling a process is a separate call.

### 2.4 Tool loading has its own gate

Tool loading has its own types and its own feature gate, and `agent-spawn` builds on it.
Tool loading needs no leases, trees or budgets,
so it can stabilize on its own schedule.
`agent-spawn` also builds on `agent-run` and `agent-session-status`, whose types it uses.

The WIT build in CI checks each feature with its prerequisites.
A stable item cannot use an unstable one, so the gates stabilize in this order:
`agent-run`, then `agent-session-status` and `agent-tool-loading`, then `agent-spawn`.

### 2.5 No worlds of their own

These interfaces come with no worlds; a component imports the ones it needs into its own world.
A world that only bundles imports saves a few lines
but hides which interfaces a component actually imports,
and the import list is the contract.
The README lists the usual imports for each kind of component.

### 2.6 Tool and tool component

The types name the tool component, not the tool, as the unit that is loaded and approved.
A tool is one function the model calls;
a tool component is one component, with its own grants, that offers tools.
Loading, setting aside, approval and reach all apply to a whole tool component.

## 3. Decisions

### 3.1 Waiting on a grantor is a state, not an error

A spawn beyond the caller's ceiling returns the subagent at once in state `pending`,
holding no instance and no reach, and a load waits as `awaiting-approval`.
The grant admits the subagent in place, after re-checking everything it rests on,
and a refusal or an expired request ends it.
As a state, "one approval admits one subagent" is structural:
the caller has nothing to resend,
and no ticket, request digest or resend rule needs to appear in a guest-facing comment.

### 3.2 One approval covers one subagent, not its descendants

What was approved for a subagent counts as beyond its ceiling when its own subagents ask,
so they are refused unless every higher ancestor holds it.
Reading it the other way would let one approval of a subagent that holds `spawn`
spread to a whole subtree nobody was asked about.

### 3.3 Reach is grants intersected with imports

The implementer refuses a component that imports something its grants do not cover,
drops grants for interfaces it does not import before checking the ceiling or asking anyone,
and shows the import list to the grantor and in discovery offers.
A component can call only what it imports, and the import list is in the binary,
so a tool that cannot open a socket is a property of the binary a person can be shown, not a promise.
One rule also covers cases that would otherwise each need a special refusal.

The baseline every role gets includes standard input and the terminal queries,
because Rust's standard library imports them on every panic path, and every async export has one.
Refusing them would refuse nearly every Rust component, whether built for WASI 0.2 or 0.3.
The host serves standard input empty and answers that no stream is a terminal (CONFORMANCE 2.11),
so admitting them gives a component no input and tells it nothing about the host's terminal.

### 3.4 State on the subagent, not a notice queue

What a parent needs about a subagent is the current state of the last run it started there,
carried in `session-info.last-sent-run`; `watch-subagents` covers the in-run case.
A subagent runs one run at a time, started by its parent, a person or a trigger,
so at the start of its next run a parent needs where each subagent stands,
not a stream of events delivered once.
State also needs no read-and-acknowledge protocol, sequence numbers or gap flag.

### 3.5 Subagents are named by the caller and acted on through a handle

The name, scoped to the spawning component and session, is the subagent's durable address and its idempotency key.
Spawning a name that exists returns that subagent (or `name-taken` if the request differs),
and run ids do the same for `send`.
A run id is the `run-id` the subagent's run is driven under,
so the subagent's own status and the parent's records use one term for one thing.
A `subagent` resource is a reference for acting on it:
dropping it releases the reference only, `end` consumes it,
and `get-subagent` finds the subagent again from any later run or machine.
Records (`session-info`) serve listing, so reads are batched rather than one call per field.

A name the caller chose plus a handle leaves nothing to forge,
where host-minted ids would need separate idempotency keys and rules that an id authorizes nothing.
A handle is a reference, not an owner,
because a handle whose drop ended the subagent could not outlive one parent run.

### 3.6 Illegal states are unrepresentable

The types are variants and named records wherever a flag or an empty field would allow nonsense.
`agent-source` and `tool-component-source` are variants (a catalog entry or a description),
so no field must be left empty and a catalog entry cannot be edited by the caller.
A catalog entry is named by `catalog-name`, a type alias, so the bindings say what the string is at no cost.
`output-shape` is one variant rather than a schema option plus a `structured-only` flag.
`session-state` is one variant rather than three fields with eight combinations.
`session-run`, `sent-run` and the `-limit-exceeded` records are records, not tuples, so their fields are named.

### 3.7 Each function has its own error

Errors are per function or per interface
(`spawn-error`, `send-error`, `wait-error`, `lookup-error`, `subagent-error`, `tool-load-error`, `tool-set-aside-error`, `tool-working-set-read-error`, `discovery-error`, `session-tree-error`),
so each names only what can be returned,
and each interface owns its errors: changing one never changes another interface's types.
Each error is split by what the caller can do about it,
so `send-error` tells waiting for a run (`busy`) from waiting for a stop (`stopping`)
from a subagent that takes no more runs (`halted`, `ended`).

### 3.8 Listing and watching stay two functions

`list-subagents` streams one snapshot of session records and ends.
`watch-subagents` streams events and stays open for changes after the snapshot.
Separate functions let a caller iterate the records directly when it only needs the snapshot.
Both take a `subagent-query` record instead of a bare flag, so a call site names what it asks for.
A record cannot gain a field without breaking (3.23), so a new filter arrives as a new function or at a breaking release.

### 3.9 Discovery streams its offers

`list-offers` fails at once when it cannot start (`disabled`, `denied`),
and otherwise returns a stream of offers, best match first,
and a future that reports an error midway,
the shape of `read-directory` in WASI 0.3's `wasi:filesystem`.
`watch-subagents` has the same shape, so every stream here ends with a reason.
The caller reads as many offers as it wants and drops the stream to stop.
The cap on what a model sees lives in the host's `find_tools` adapter (CONFORMANCE 2.8).

- **Callers differ.** A model chooses from one answer in one step, so it needs a cap.
  Agent code that filters or ranks offers itself should not be cut off at a number chosen for a model.
- **One shape for both.** The adapter reads one offer past its cap to tell the model that more matched;
  code reads on. Neither needs a page token or a `truncated` flag.
- **A large or remote catalog can be produced lazily.**
  The implementer computes only what the caller reads.
- **Errors keep their place.** An error before any offer is the call's own,
  so a caller never waits on a future to learn it was never allowed;
  an error midway arrives on the future, so a short stream is never mistaken for a complete one.

### 3.10 Implementer obligations live in a conformance document

Leases, fencing, the store's consistency, metering, the stopping barrier and the admission snapshot
are in CONFORMANCE.md, not in WIT comments.
A caller cannot observe them directly.
In WIT comments they would make generated bindings hard to read
and ask a test double for a linearizable store.
CONFORMANCE.md holds them with two profiles,
so a single-machine implementer meets the lease and fencing rules trivially.

### 3.11 One session per workload

A workload that is offered these imports serves exactly one session for its whole life.
These imports take no session handle,
so the implementer attributes each call by workload and component,
which is unambiguous only under this rule.
Tool components are components of the workload,
so a shared workload would also share tool components and removals across sessions.
The cost is density: sessions of one agent cannot share warm instances.
The alternative, a session context on every call including `tools.call`,
keeps sharing possible but widens every interface and every tool.
This is the starting point, not the final word.

### 3.12 Hierarchical budgets, not reservations

A subagent's budget is a ceiling,
and siblings together may exceed their parent's remainder, as cgroup v2 and KeyKOS meters work.
Splitting budgets by reservation would close the sibling-spend channel by construction
but forbid overcommit and need refunds;
coarse ancestor figures (3.15) are the cheaper fix.

### 3.13 `spawn-budget` beside `run-options`

`spawn-budget` is the parent's cap over the subagent's whole life and its subtree, across all its runs.
`run-options` has `max-steps` and `max-total-tokens`,
but those limit one run and the run's driver sets them.
Both are unstable, and they stay separate because their owners and scopes differ:
the parent caps a subagent it may never drive itself,
and the implementer, as the subagent's driver, keeps each run's limits within that cap.
The per-run field is named `max-steps-per-run` so it cannot be read as a lifetime total.

### 3.14 A load approval lasts for the session

An approval of a tool component holds for the session until it is removed, whichever grantor gave it.
Setting a tool component aside to make room in the function budget
should not cost another approval when it comes back.
Only the host's side should be able to remove it:
a person in the host's UI, or policy or an auditor the host installed,
never the tree that asked for it.
A session can still influence an auditor into removing an entry.
That only narrows reach and starts a cooldown, so at worst it is a denial of service inside the tree.

### 3.15 Every root is finite, and remaining budgets are coarse across subtrees

Every root session has a token and an active-time budget, budgets cover a session and its whole subtree,
and ancestor remainders are reported coarsely.
A tree that can spawn would otherwise have no bound on what it spends.
Exact ancestor figures would let one subtree read how much its siblings spend.
A root granted no model alias has a token budget of zero, which keeps the rule without an exception:
nothing in its tree can call a model, and zero is the budget that says so (3.34).

### 3.16 Stopping reaches the subtree

`cancel` and `end` stop every run below the subagent,
behind a barrier that refuses new runs, and by force after a grace period.
A subagent's subagents act on authority that rests on it, so they stop with it.
The barrier keeps a new run from starting while the stop is under way,
and force bounds a subagent that ignores cancellation.

### 3.17 A lost machine fails the run instead of hanging

A run whose machine is lost ends `failed(interrupted)`, the name the subagent's own `last-run` uses for the same event,
and leases and fencing keep the old machine from writing after that.
A parent can then decide what to do, rather than wait on a run that will never finish.
The limits of fencing (effects already under way, a misbehaving clock) are stated plainly in CONFORMANCE 8.7.

### 3.18 A load serves the run in progress, or says `next-run`

An implementer that can add tools to a running session does so,
and one that cannot answers `next-run`.
An agent that finds a tool halfway through a task usually needs it in that task,
and an honest `next-run` lets its harness end the run instead of waiting for tools that will not come.

### 3.19 Set-aside keeps the approval, and the function budget is per model

`set-aside` removes a tool component's tools from the model's list but keeps its component and approval,
and the budget on offered functions comes from the model binding.
Models choose less well among too many functions, and how many is too many depends on the model,
so the budget belongs to the binding and making room must be cheap to undo.

### 3.20 Tool components are dispatched, never linked

The caller reaches a tool component only through the implementer's dispatch.
Linking would join the tool component's reach to the agent's,
while dispatch keeps each component's grants its own
and lets the implementer see, meter and withdraw every call.

### 3.21 Every outcome field has a stated author

CONFORMANCE 7.20 says, for each output shape, which outcome fields the subagent wrote and which the implementer filled.
`model` and counts are always the implementer's.
With `structured-only`, the parent also gets `finish` from the implementer's records,
so nothing the subagent chose to write, other than the value its schema allows, reaches the parent.
A field the subagent wrote stays untrusted content even when it validates:
a schema limits its shape, not what it says.

### 3.22 Session status reports three facts

`session-status`, which a `live` subagent carries, reports three independent facts
rather than one state:
`activity` (what is in progress), `needs-input` (whether the implementer holds something for a person)
and `last-run` (how the most recent ended run ended).
The single state a badge shows is a fixed derivation from them, stated once in the interface.

- **It derives one way only.** The single state is a function of the three facts,
  but the facts cannot be recovered from it:
  one state cannot say whether a held session also has a run in progress,
  that a cancelled run happened at all,
  or that a run failed just before the next one started.
- **Needs-input is independent of activity.** An implementer holds things for a person with or without a run in progress,
  so it is a separate fact, not a kind of activity.
  Held time during a run counts toward that run's `max-duration`, and held time with no run does not.
- **It ages better.** Adding a variant case is breaking, so a value a version does not name arrives as `other`.
  With one state, an unknown value hides everything, including whether a person is needed;
  with three facts, the other two stay readable.
  One ordered state also makes each new value change the meaning of the ones below it.
- **It matches the subagent records.** `session-state` already keeps where a subagent stands apart from its runs,
  and `last-sent-run` keeps the caller's own view of the run it sent.
  A subagent's `last-run` is the session's last ended run, whoever started it;
  `last-sent-run` is the last run this caller started there, with endings only the caller sees.
- **It follows established practice.** The Kubernetes API conventions move away from a single phase field
  toward separate conditions, because a phase is a state machine that cannot grow without breaking clients,
  while conditions are observations a client combines for display.

### 3.23 Records grow only at a breaking release

Adding a field to a record breaks compiled consumers,
so budgets, usage, grants and the other records here change only at a breaking release.
Until then, new reach arrives as an `interface-grant` naming the interface that carries it,
and a new figure or filter arrives as a new function.
A list of open limit variants would let budgets grow,
but it allows duplicates and contradictions a record rules out (5.17).

### 3.24 Two kinds of catch-all

A variant that can grow ends in `other`, as WASI's do.
What `other` carries depends on what the variant is:

- **A variant that names something** (a state, a kind, a source, a limit, an event) ends in `other(string)`:
  the kebab-case name of a case this version does not name, never empty.
  The name is the value, so it is required, as in `wasi:http`'s `method` and `scheme`.
  Each such variant says what a receiver does with an unknown case,
  and a variant the caller builds says the implementer answers `invalid`, never substituting another case.
- **A failure** ends in `other(option<string>)`: diagnostic detail a caller logs and never parses,
  as WASI 0.3's error codes do. Named error cases in the unstable interfaces carry their detail the same way.

The WIT design guidance gives both rules, and WASI follows them.
Every failure in `cosmonic:agent` that ends in `other` carries `option<string>`.

### 3.25 Any run can be followed again

`watch-run` returns a fresh `session-run` for any run the caller sent, including the first run `spawn` started.
`spawn` returning a `session-run` beside the handle would cover only the first run and only the call that started it.
With `watch-run`, a caller that dropped its subscription, or a later run, follows the same run again,
and each subscription is independent of the others and of the outcome.

### 3.26 Revocation is bounded, not instant

When an authority a subagent rests on narrows, the implementer withdraws it within a stated bound
and before it mediates anything that relies on it,
and stops instances that hold the withdrawn reach directly.
Checking only at the next run acceptance would let a long run keep removed grants for its whole life.
A running instance's reach cannot be narrowed in place, so stopping it is the only way to withdraw what it holds.

### 3.27 A spawned agent's own grants are never approvable

A grantor can approve a tool component beyond the caller's ceiling, but never the agent component's own grants:
those stay within the caller's reach (CONFORMANCE 7.1).
An approved tool component is reached only through dispatch, so its reach stays behind the implementer's checks;
an agent component with direct reach would hold it for every model call and tool result that steers it.
Keeping the two apart is what lets a subagent gain new reach only in a form the implementer mediates.

### 3.28 The ceiling is reach, not grants

A caller's ceiling is its reach: its grants limited to what it imports.
A grant the caller holds but cannot use, such as a volume with no filesystem import,
would otherwise let it load a tool component that turns that inert grant live with no one asked.
Using reach also matches how a component is admitted (3.3), so one rule decides both.

### 3.29 A root's budget has `spawn-budget`'s items, and the operator sets it

A root's budget is the seven items of `spawn-budget` other than `max-duration`, under the same names, set by the operator (CONFORMANCE 2.10).
A parent caps each subagent, and the operator stands where a root's parent would,
so one vocabulary covers every session in the tree and an operator learns it once.
The tree-wide limits that already had defaults (runs in progress, live subagents, subagents spawned)
are the root's `max-concurrent-runs`, `max-live-subagents`, and `max-spawns`, which had no stated way to be set.

Each item bounds what its name says at the top of the tree:

- **Tokens, spawns, concurrent runs, and live subagents are totals over the whole tree,**
  as they are over a subagent's subtree.
- **Runs and steps per run cover the root's own session,** as a subagent's cover its own.
- **Active time halts, and a root has no lifetime.**
  `max-active-time` counts time during which some run in the subtree is in progress, and spending it halts.
  A subagent's `max-duration` is a separate lifetime from admission, idle or not, that ends it.
  A root is often a conversation a person returns to for weeks,
  so a lifetime would end it while idle, and ending would discard a conversation that raising the budget could resume.
  A root therefore takes `max-active-time` and no `max-duration`.

Depth is not a `spawn-budget` item and stays operator policy with a default (CONFORMANCE 10.9).

### 3.30 The root's budget lives on its spawn binding

The operator sets the budget in the bind configuration that offers the root workload `session-tree` and `spawn`,
under keys that are the `spawn-budget` field names behind the prefix `root-budget-`.

- **A guest never sets its own ceiling.** Bind configuration comes from whoever deploys the root, not from a call,
  so no import, spawn request, or grant can carry it,
  and a request that tries is `invalid` instead of ignored.
- **It travels with the manifest.** A budget kept only in a host's own settings would make one manifest behave differently on two hosts.
  On the binding, a manifest that sets a key means the same thing on every host.
- **It sits with the power it bounds.** The binding that makes a workload a root able to grow a tree is where its bound is read,
  beside the session id (CONFORMANCE 2.2).
- **The prefix prevents collisions.** Bind configuration is a flat map of strings, a runtime may merge the configuration of several bindings,
  and other bindings already use nearby names (`max-tokens`, `max-offered-functions`).
  A prefix plus the exact field name needs no lookup table and leaves room for other budgets.

Host-wide defaults and maximums stay the operator's, set however the host provides,
because they describe the host and not one root.

### 3.31 A budget value has one spelling, and a bad one refuses the root

A count is plain decimal digits, a duration is a count and one unit letter (`s`, `m`, or `h`),
and anything else refuses the root before it runs.

- **Two hosts must read one string as one number.** A bare `86400` is a day in seconds and a minute and a half in milliseconds.
  `2M` is two million or 2,097,152. With one spelling there is nothing to interpret.
- **The duration grammar is the common subset.** One count and one unit is valid in the duration syntaxes operators already write,
  and it needs no library, so every host parses it identically.
  Whole seconds are fine enough: ancestors see time in whole minutes.
- **An ignored key is an unbounded tree.** A typo in a key or a value that fell back to a default, or to no limit,
  would spend what nobody chose, and nothing would say so until the bill.
  So a key under the prefix that the host does not know is refused too,
  which also keeps a newer manifest from running unbounded on an older host.
- **Clamping hides a disagreement.** A manifest that asks for more than the operator allows is wrong about its host;
  lowering it silently would let it run with a budget its author never saw.
- **Zero means none only where none is useful.** `max-spawns` and `max-live-subagents` take `0`, meaning the session may not spawn,
  which an operator or a parent may well want to say.
  For the other five a zero leaves a session that can never take a run or make a model call,
  and is what a failed parse most often yields, so it is refused.
  The rule is the same in a spawn request and in a root's binding (CONFORMANCE 10.12), so one field never has two meanings.

### 3.32 A model binding's caps never stand in for the tree's budget

A model binding's caps and a root's budget are separate limits, every one applies, and the tightest refuses.
They bound different things: `max-tokens` bounds what one call generates,
a per-model cap bounds one model, and the root's budget bounds one tree across every model it uses.
Using a per-call cap as the tree's budget when none is set gives a tree a budget of a few thousand tokens,
or, read as "a cap exists", no tree budget at all.
The per-call cap still matters to the tree: it is the output the broker reserves before each call (CONFORMANCE 10.3).

### 3.33 Every limit that can refuse has a remaining figure

`remaining-spawn-budget` reports spawns, runs in progress, and live subagents beside tokens, active time, wall-clock time, and runs,
for the caller and, coarsely, for its tightest ancestor.
A root reads its budget through the same `get-lineage` as any session, and no function reports the configured values:
a guest plans against what is left, and the configuration is the operator's.

- **A limit a guest can only hit is a limit it cannot plan around.**
  `over-limit` reports a ceiling after a refusal, not what is free before one,
  so a parent deciding how wide to fan out had to guess or probe.
- **Fields, not a new function.** The record is unstable, and an unstable item may change shape in a patch release,
  so the figures sit where the others are instead of in a second call that could disagree with the first.
  The rule that records grow only at a breaking release (3.23) binds stable consumers; this breaks only those of the unstable gate.
- **Reservations count.** A figure is the limit less everything held against it,
  including tokens reserved for calls in flight and the place an accepted spawn or run holds.
  Reporting settled spend alone would show room that a new call or spawn cannot actually take,
  and would differ between implementers that settle at different times.
- **The count figures are always set.** Each of the three resolves to a number for every session, so `option` would only add a case nobody meets.
- **Ancestor counts are coarse for the same reason ancestor tokens are** (3.15):
  an exact count of free places above a subtree is a live reading of what its siblings are doing.

### 3.34 A root that can call a model must be given a token budget

A root granted a model alias is refused when neither its binding nor the operator's default for the host supplies `max-total-tokens`.
Tokens are spend, and any amount the host picked would be spend nobody chose (5.22),
so the only safe answer to a missing value is not to run.
An operator's default counts, because the operator is who the budget belongs to:
setting it once for a host is the same decision as setting it on each binding.
A manifest that carries the key behaves the same on every host; one that omits it depends on its host, and says so by omitting it.

A root granted no model alias is exempt, with a token budget of zero.
Requiring a key that can bound nothing would be ceremony,
and zero is exact: nothing in its tree can call a model, because a subagent's model is one its parent was granted.

Time and the tree-wide counts are different.
They bound how long and how wide, tokens bound the spend within them, and a sensible number exists,
so an implementer supplies a default and CONFORMANCE 10.9 recommends one (5.15).

### 3.35 Lowering a budget stops nothing

A change to a root's budget applies in one atomic step to what is asked for afterwards,
and everything accepted or reserved before it stands.

- **One rule for every item.** Tokens, places, and counts all behave the same way,
  so an operator can predict a change without knowing how each is metered.
- **No cancellation by side effect.** Cancelling work to fit a new limit would turn a budget edit into a stop,
  with partial effects and a choice of victims the operator never made.
  Stopping is its own act, with its own barrier (3.16).
- **The overshoot is bounded.** Spend can pass a lowered token budget only by what was already reserved,
  and occupancy falls on its own as work ends.
- **Room that comes back is usable without anyone acting.** Reservations are an upper bound, so a call often settles for less.
  A tree halted only by reservations recovers by itself when they settle,
  because holding it until an operator raised a budget that already has room would be a halt with no cause.
  Refused calls are not queued and replayed: a queue would hold work against a budget that may never recover,
  and a replay would run a call its agent has already handled as failed.
- **Atomic, so it is testable.** No acceptance is checked against one old value and one new one,
  so two hosts given the same change at the same point accept the same requests.
- **Shares stay fixed.** A subagent's default share was fixed in its snapshot, which is what its grantor approved;
  recomputing it would change an approved request after the fact. Ancestors' limits bind it either way.

### 3.36 Shares round down, and a tree limit of one belongs to the root

Default shares are half of the tree's limit, or a quarter of the spawns left, rounded down.
Rounding down never gives away the place each tree-wide limit keeps for the root, since half of L rounded down is at most L - 1,
and it is the one rounding every integer type agrees on.
With a limit of 1 the share is zero and the single place is the root's.
That is the reading that keeps the guarantee (the root can always run and spawn) at the smallest limit,
and it tells an operator plainly that delegation needs a limit of at least 2.
A subagent whose default share of concurrent runs is zero is refused at spawn instead of being created unable to run,
so the caller learns at once, with an `over-limit` that names the limit.

## 4. Where this departs from the WIT design guidance

### 4.1 Virtualization

Policy layers are part of the implementer rather than composed as guests.
The guidance asks that any import may be served by a peer component sitting in the middle,
but here caller identity is ambient (the calling workload, component and session).
A guest component placed in front of the implementer becomes the caller:
it can act only within its own reach and ceiling, so it cannot widen anything,
and it cannot act for the component behind it either.
Passing identity as an argument would let any guest claim to be another.
A test double can still export any of these interfaces,
and the normative text speaks of an abstract bound session and caller identity,
so an implementer that is not a host plugin can meet it.
Comments speak of the implementer and the caller, not the host.

### 4.2 Shared types interfaces

They are named `<topic>-types`, as elsewhere in the package,
because one package cannot hold several interfaces named `types`.

### 4.3 `spawn` is a verb

It follows `run` in this package and `wasi:cli/run`.

### 4.4 Grants by name

Volumes, secrets, credentials and models are named by string rather than by labeled imports,
because requests are built at run time;
the import-list rule ties each grant back to the world.

## 5. Considered and not adopted

### 5.1 Detached subagents

A subagent's authority rests on its ancestors, so it cannot outlive them.

### 5.2 Streaming a subagent's text to the parent

It would skip the output shape and size checks.

### 5.3 Conversation handoffs

They change reach without a grantor's approval.

### 5.4 Automatic restarts

A restarted agent repeats its effects.

### 5.5 A session context on every import

See 3.11.

### 5.6 Fencing every effect at the store

A partitioned machine cannot reach the store to check.

### 5.7 Resuming a lost run elsewhere

Effects cannot safely be replayed.

### 5.8 Grant handles a parent narrows and hands down

A parent cannot pass its imports to a subagent in another workload,
and requests beyond the ceiling must describe reach the caller does not hold.
Worth revisiting when runtimes can narrow a running instance's reach.

### 5.9 An approval returned in an error, with a resend

The caller would resend the identical request with a one-time ticket.
That needs a canonical request digest in a guest-facing comment
and rules about tickets, resends and coalesced waiters; a state needs none (3.1).

### 5.10 Placement hints from the caller

Placement is operator policy (labels, zones), never a caller input.

### 5.11 A trace-parent argument

The implementer already knows the calling run's trace.

### 5.12 A caller-chosen alias prefix

The prefix on model-facing tool aliases is operator configuration.

### 5.13 A wait argument on `load`

`load` resolves when the tool component is callable, will be on the next run, or waits on a grantor.
A caller that wants a shorter wait drops the call, and the load goes on.

### 5.14 Labels on subagents

The name already identifies a subagent.

### 5.15 Numeric defaults in type comments

Defaults are an implementer's and operator's choice; CONFORMANCE.md lists recommended ones in a table.

### 5.16 A canonical form for the request digest in the contract

Identity for retries is defined on the values the caller sent, field by field (CONFORMANCE 7.7).
How an implementer stores or digests them is its own detail.

### 5.17 Budgets as a list of limits

A `list<budget-limit>` over an open variant could gain dimensions without a breaking release,
but it admits a limit given twice or not at all, and every reader has to fold it.
Records state each limit once (3.23).

### 5.18 Trapping on a handle from another component

A trap would end the caller's instance for a mistake it can recover from,
and some bindings cannot catch it.
Each fallible method answers `not-owner` instead (CONFORMANCE 7.17).

### 5.19 `spawn` returning the first run's `session-run`

It covers only the first run and only the call that started it; `watch-run` covers every run (3.25).

### 5.20 Worlds that bundle these imports

See 2.5: the import list is the contract, and a bundling world hides it.

### 5.21 A strict schema mode for `structured-only`

An opt-in mode that refuses schemas with unbounded string fields would make quarantine safer by default.
It was not adopted: what counts as unbounded (a `maxLength`, an `enum`, a `pattern`) varies by use,
and a caller that writes its own schema can already leave strings out.
The guide says to, and CONFORMANCE 7.21 says plainly that the schema is not checked for them.

### 5.22 A numeric default token budget

Any number is wrong for most trees: token needs differ by orders of magnitude between a local model and a frontier one,
and between a one-line answer and a day of review.
A default low enough to be safe halts real work, and one high enough to be useful is spend nobody chose.
Time and counts get recommended defaults (CONFORMANCE 10.9) because tokens bound spend within them.

### 5.23 A model binding's `max-tokens` as the fallback token budget

See 3.32: it is a per-call cap, not a tree total.

### 5.24 Clamping a value to the operator's maximum

See 3.31: the root is refused instead.

### 5.25 Other spellings for a duration

A bare number of seconds reads as milliseconds or nanoseconds elsewhere, including in the WIT's own `duration`.
ISO 8601 (`PT24H`) is unambiguous but unfamiliar in configuration and needs a real parser.
Compound and fractional forms (`1h30m`, `1.5h`) give one value many spellings and each host its own edge cases.

### 5.26 A root budget in the WIT

A field on `run-options`, or a function to request a budget, would let a driver or a guest name the root's ceiling.
The ceiling belongs to the operator, and a guest already reads what is left (3.33).

### 5.27 Key names left to each host

A manifest would need one key per host it might land on,
and a host that recognized none of them would run the tree with a budget nobody set.

### 5.28 Requiring the token key on every binding

Counting only the binding's own key would make every manifest behave the same on every host,
but an operator could not set a budget once for a host, and every root would repeat it.
The operator's default is the operator's decision too (3.34).

### 5.29 Cancelling work to fit a lowered limit

See 3.35: a budget change never stops anything.

### 5.30 A separate function for the count figures

A second call could be read at a different moment from `get-lineage` and disagree with it,
and it would exist only to avoid changing an unstable record (3.33).

## 6. Still open

### 6.1 Narrowing a running instance's reach

It needs runtime support. Until then, revocation stops the instance (3.26).

### 6.2 Discovering agent definitions

`agent-source.catalog` takes a name the operator publishes; no interface lists agent definitions yet.
`tool-discovery` could list them beside tool components, with their own fit.

### 6.3 Goals and swarms

A host-checked "run until done" loop needs a session-level wait and ownership rules.
Peer messaging is now `mailbox` ([agent communication](../agent-communication/README.md)):
membership is a power, `agent-power.mailbox`, that a `structured-only` subagent cannot hold.
A guard against re-sending a subagent that keeps failing,
and input schemas for catalog agents, are notes for then.
