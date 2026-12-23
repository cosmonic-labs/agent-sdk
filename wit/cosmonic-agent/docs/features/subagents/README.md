# Subagents: spawn and tool loading

An agent often needs to load tools or spawn additional agents.
These interfaces support both needs.

* **Tool loading** adds a tool component to the agent's own session while it works.
* **Spawn** starts a subagent: an agent session of its own,
  with its own model, tools, and budget, and collects what it returns.

```mermaid
flowchart TD
    root["Root session<br>(finite tokens and time)"]
    auth["Subagent<br>reviewer-pr-42-auth"]
    billing["Subagent<br>reviewer-pr-42-billing"]
    grand["Subagent of a subagent<br>(only if its parent holds spawn)"]
    root -->|"spawn-budget caps it"| auth
    root -->|"spawn-budget caps it"| billing
    auth -.->|"spawn-budget caps it"| grand
    grand -->|"spend counts here too"| auth
    auth -->|"spend counts here too"| root
    billing -->|"spend counts here too"| root
```

A parent sets each subagent's budget when it spawns it,
and everything a session spends also counts against every session above it,
so a root's budget bounds its whole tree.
A root has no parent, so the operator sets its budget, in the root's spawn binding
([Set a root's budget](#set-a-roots-budget)).

This page explains the model and walks through common tasks.
[SPEC.md](SPEC.md) specifies the design and why it is what it is,
[CONFORMANCE.md](CONFORMANCE.md) says what a host and an implementer must do,
and [Coordinate subagents with spawn](../../../../../docs/guides/coordinating-subagents.md)
shows how to coordinate several subagents from a parent's code.

## Glossary

| Term | Meaning |
| --- | --- |
| Tool | One function the model can call, such as `read_file`. |
| Tool component | One component, with its own grants, that offers tools: a typed tool (exports its own interfaces), or a bridge that exports `cosmonic:agent/tools`, such as an MCP bridge. |
| Session | The conversation that persists across runs, identified by a session id. |
| Run | One call of `run` on a session, from an incoming message to an outcome, with any number of model and tool calls between. A parent names each run it sends with a run id. |
| Subagent | A session another session spawned, running in its own workload and inheriting nothing. |
| Session tree | A root session and every session spawned below it, which works like an OS process tree: each session has one parent, and its subagents and their descendants sit below it. |
| Reach | What a component can actually touch: its grants, limited to the interfaces it imports. |
| Ceiling | What a caller may add without asking anyone: its own reach plus tool components already approved for it. |
| Grantor | Whoever may approve a request beyond a ceiling: a person, policy a person wrote, or an auditor the host installs by policy. Never a session in the requesting tree. |
| Implementer | Whatever serves these interfaces to the agent, for example a host plugin. |

## How it fits together

### Reach comes from the binary

What a component may touch is decided before it runs,
from two things a grantor can be shown:

```mermaid
flowchart LR
    grants["Grants<br>(hosts, volumes, interfaces,<br>secrets, credentials)"]
    imports["Imports<br>(read from the pinned binary)"]
    reach["Reach<br>= grants ∩ imports"]
    dropped["Dropped before<br>the ceiling check"]
    refused["Refused<br>(invalid)"]
    grants --> reach
    imports --> reach
    grants -.->|"grant for an interface<br>it does not import"| dropped
    imports -.->|"import neither its role's world<br>nor its grants cover"| refused
```

A grant for an interface the component does not import adds nothing, so it is dropped.
Imports are also covered by the component's role:
an agent may import what the `agent` world offers and the powers its parent gave it,
while a tool component gets only what every role gets:
clocks, randomness, its environment, exit, standard output and error,
an empty standard input with no terminal, WASI 0.2's stream plumbing, and function-less type interfaces (CONFORMANCE 3.3).
An import that neither its role nor its grants cover means the component is refused.
A tool that cannot open a socket is then a property of the binary, not a promise.
An agent loads, sets aside or hands to a subagent a whole tool component, never a single tool,
because reach and approval belong to the component.

### What `load` returns

`load` resolves once there is something to act on, so a call never blocks on a grantor.
Nothing tells the caller when a grantor decides: it calls `load` again or reads `list-loaded`,
usually in a later run (6.3).

```mermaid
flowchart TD
    load["load(source)"] --> grantor{"Needs a<br>grantor?"}
    grantor -->|"yes"| awaiting["awaiting-approval<br>finish the run, a grantor decides"]
    grantor -->|"no"| live{"Can tools change<br>during a run?"}
    live -->|"yes"| offered["offered<br>list tools again, carry on"]
    live -->|"no"| next["next-run<br>finish this run"]
    live -.->|"rollout fails<br>or times out"| error["error: unavailable"]
```

A catalog tool component within the caller's ceiling needs no grantor.
`load` also answers with an error when it is refused or malformed (`tool-load-error`).

### Delegating to a subagent

A parent hands a subagent a task and later collects one outcome.
It never sees the subagent's tool calls or conversation:

```mermaid
sequenceDiagram
    participant P as Parent agent
    participant I as Implementer
    participant C as Subagent session
    P->>I: spawn(name, request, first run "review")
    I->>C: admit and start run "review"
    I-->>P: subagent handle
    P->>I: watch-run("review")
    I-->>P: progress, then the outcome
    P->>I: get-info()
    I-->>P: last-sent-run: review, in-progress
    P->>I: wait("review")
    C->>I: outcome
    I->>I: check output shape and size
    I-->>P: run-outcome
    P->>I: end(subagent)
    I->>C: cancel what runs below, then end
```

`spawn` resolves as soon as the request is accepted,
so the parent can do other work and wait later, even from a later run.
`watch-run` follows any run the parent sent, including the first, as often as it likes.

A parent reads two things about a subagent in its `session-info`.
`state` says where the subagent stands; once admitted, it is `live`
with the subagent's `session-status`:
what is in progress, whether it holds something for a person,
and how its last run ended, whoever started it.
`last-sent-run` says how the last run this parent sent there stands, as the parent sees it,
including endings only the parent sees, such as `withheld` or `expired`.

## Interfaces

Each power is its own import, so a component's world says exactly what it may do.

| Interface | The agent may |
| --- | --- |
| `tool-discovery` | ask which tool components are available |
| `tool-loading` | load tool components into itself and set them aside |
| `session-tree` | read the session tree it belongs to: where it sits, its remaining budget, and the sessions below it (every spawned subagent may) |
| `spawn` | start subagent sessions and drive them |
| `mailbox` | exchange plain-text messages with its parent, its siblings, and its own subagents that hold the power too ([agent communication](../agent-communication/README.md)) |

Reading the session tree and acting on it are separate powers:
`session-tree` only reads, and `spawn` is the only power that acts.

These interfaces come with no worlds of their own:
a component imports the ones it needs into its own world,
so the import list shows exactly which powers it holds.

| Component | Usually imports | Exports |
| --- | --- | --- |
| An agent that finds and loads its own tools | `tool-discovery`, `tool-loading` | `run` |
| An agent that delegates to subagents | `spawn`, `session-tree` | `run` |
| A spawned subagent | `session-tree`, and the powers its parent gave it | `run` |
| A component that watches a subtree without driving it | `session-tree` | |
| An implementer or a test double | | the interfaces it serves, and `tools` with `tool-loading` |

An agent builds on `runnable-agent` and adds the powers it needs:

```wit
package acme:coder@1.0.0;

world coder {
    include cosmonic:agent/runnable-agent@0.5.0;

    import cosmonic:agent/tool-loading@0.5.0;
    import cosmonic:agent/session-tree@0.5.0;
    import cosmonic:agent/spawn@0.5.0;
}
```

## Guides

Section numbers below refer to [CONFORMANCE.md](CONFORMANCE.md).
The examples are Rust against wit-bindgen's generated bindings,
plus a few helpers a harness writes once and the bindings do not provide:
`pinned` builds a `component-ref`, `user` builds a `user-message`,
`schema_for` renders a JSON Schema, `Grants::none` and `Default` fill empty records,
and `structured` parses a run outcome's structured value.
Strings are passed as `&str` throughout; whether a record is passed by value or by reference
depends on your bindings' settings, so adjust the few `clone` calls to match.
For tasks that pass work between several subagents (a pipeline, a review loop, or fan-out and fan-in),
see [Coordinate subagents with spawn](../../../../../docs/guides/coordinating-subagents.md).

### Find a tool and use it in the same run

Goal: discover a tool component, load it, and call its tools before the run ends.

```rust
// Offers arrive on a stream, best match first. A caller that may not
// discover gets the error here, before any stream.
let (mut offers, done) = tool_discovery::list_offers(Some("archive".into())).await?;
let Some(offer) = offers.next().await else {
    done.await?; // the stream ended empty: a failure midway, or nothing matched
    return Err(NoTool);
};
drop(offers); // the best match is enough; dropping the stream stops the listing
// offer.imports lists what it can call: here, the filesystem only.
// offer.fit says whether loading it waits on a grantor.

let done = tool_loading::load(ToolComponentSource::Catalog(offer.name.clone())).await?;
match done.tool_component.state {
    ToolComponentState::Offered => {
        let tools = tools::list().await?; // the new tools are listed now
        // ...carry on with this run's next model call
    }
    ToolComponentState::NextRun => { /* finish this run; the tools arrive on the next */ }
    ToolComponentState::AwaitingApproval(p) => { /* finish the run; say what waits: p.summary */ }
    _ => {} // `other`: a state this version does not name
}
// A rollout that fails or runs out of time is an error (`unavailable`).
```

What happens:

- The caller reads as many offers as it wants; nothing caps the listing but the caller.
  An error before any offer is the call's own; one midway ends the stream and arrives on the future (5.3).
- When `fit` is `within-ceiling`, the tool component loads without asking
  and serves the run in progress (6.2, 3.16).
- Beyond it, `load` returns `awaiting-approval` at once rather than waiting (4.2).
- An approval lasts for the session, whichever grantor gave it:
  setting the tool component aside and loading it again needs no new approval,
  until the entry is removed (2.7, 4.2).

### Stay within the model's function budget

Goal: load another tool component when the model is offered nearly as many functions as it handles well.

```rust
let set = tool_loading::list_loaded().await?;
// set.offered_functions = 125, set.max_offered_functions = Some(128)

let done = tool_loading::load(ToolComponentSource::Catalog("git".into())).await?;
// done.set_aside = ["archive"]: set aside to make room; its approval stays.

tool_loading::load(ToolComponentSource::Catalog("archive".into())).await?; // back, no prompt
tool_loading::set_aside("git").await?;                           // set-aside, still approved
```

What happens:

- The function budget comes from the model binding;
  the WIT fixes no number, and 128 here is only an example (6.5).
- When a load would go over it,
  the implementer sets aside the least recently called tool component the agent loaded,
  never one the workload declared or a grantor added (6.6).
- A tool component in state `set-aside` keeps its approval:
  loading it again brings it back with no new approval (`offered`, or `next-run` where only the next run can call it),
  after the same checks, setting another aside if the budget needs room (6.10).

### Set a root's budget

Goal: as the operator, bound what one root session and everything it spawns may spend.

Set the budget in the configuration of the binding that offers the root workload `spawn` and `session-tree`.
The keys are the `spawn-budget` field names behind the prefix `root-budget-`:

```yaml
root-budget-max-total-tokens: "2000000"
root-budget-max-active-time: "8h"
root-budget-max-spawns: "40"
root-budget-max-concurrent-runs: "8"
```

What happens:

- Tokens, spawns, concurrent runs, and live subagents are totals over the whole tree, the root's own share included.
  `root-budget-max-runs` and `root-budget-max-steps-per-run` cover the root's own session.
- `root-budget-max-active-time` counts active time: time during which at least one run in the tree is in progress,
  counted once however many overlap, and not while a subagent waits to be admitted.
  When either budget is spent, the tree is halted, and nothing is ended.
  A token halt lifts when released reservations make room or the budget is raised.
  An active-time halt lifts only when the budget is raised. Refused calls are not replayed.
- A count is plain digits (`2000000`, never `2M` or `2e6`).
  A duration is a count and one unit, `s`, `m`, or `h` (`8h`, never `28800` or `7h30m`).
- `0` is accepted for `root-budget-max-spawns` and `root-budget-max-live-subagents`, where it means the root may not spawn,
  and refused for the others.
- A value the host cannot read, a `root-budget-` key it does not know, or a value above the operator's maximum for the host
  refuses the root before it runs. Nothing is ignored, defaulted, or lowered to fit.
- A model binding's `max-tokens` bounds one call. It is never the tree's budget, and both apply.
- A root that can call a model needs a token budget, from its binding or from a default the operator set for the host.
  Without one it is refused. The other items fall back to defaults.
- Lowering a budget on a live tree stops nothing: work under way finishes, and only new requests meet the new value.
- A root has no `max-duration`. A subagent can have both: `max-active-time` halts it like the tree's,
  and `max-duration` ends it once that much wall-clock time has passed since admission, idle or not.
- The agent reads what is left with `session-tree.get-lineage`: tokens, active time, wall-clock time, runs, spawns, runs in progress, and live subagents.
  It can never set or raise its own budget.

CONFORMANCE 2.10 has the full table, formats, and rules.

### Delegate a review to subagents

Goal: have two reviewers work on parts of a pull request at once,
and get a typed verdict from each.

```rust
#[derive(Deserialize, JsonSchema)]
struct Review { risks: Vec<String>, verdict: Verdict }

let request = SpawnRequest {
    agent: AgentSource::Custom(AgentSpec {
        component: pinned("ghcr.io/acme/agents/reviewer:1.2.0", "sha256:9f…"),
        model_alias: "frontier".into(),
        grants: Grants::none(),
        tool_components: vec![ToolComponentSource::Catalog("repo-fs-readonly".into())],
    }),
    instructions: "Review the PR and list risks.".into(),
    output: OutputShape::ReplyAndStructured(schema_for::<Review>()),
    max_output_bytes: Some(16_384), // caps each run's encoded outcome
    budget: SpawnBudget { max_runs: Some(3), max_steps_per_run: Some(12), ..Default::default() },
    powers: vec![], // no powers of its own
};
// Subagent names and run ids are 1 to 64 characters of [a-z0-9-].
let first = |msg: &str| Some(FirstRun { run_id: "review".into(), message: user(msg) });

// Two reviewers start and work at once; neither waits on the other.
let (auth, billing) = futures::join!(
    spawn::spawn("reviewer-pr-42-auth", request.clone(), first("Review the auth changes.")),
    spawn::spawn("reviewer-pr-42-billing", request, first("Review the billing changes.")),
);
let (auth, billing) = (auth?, billing?);

let info = auth.get_info().await?;
// info.name = Some("reviewer-pr-42-auth"), info.session_id = "ses-8c1f…",
// info.last_sent_run = Some(SentRun { run_id: "review", state: RunState::InProgress })

let progress = auth.watch_run("review").await?.progress; // working, blocked, counts…

let (a, b) = futures::join!(auth.wait("review"), billing.wait("review"));
let (auth_review, billing_review): (Review, Review) = (a?.structured()?, b?.structured()?);
futures::try_join!(Subagent::end(auth), Subagent::end(billing))?;
```

What happens:

- A subagent takes one run at a time, so work that should run in parallel goes to separate subagents.
- The parent names each subagent and each run, and a name is also an idempotency key:
  spawning `reviewer-pr-42-auth` again with the same values returns the same subagent,
  and sending run `review` to it again returns the same run (7.7, 7.9).
  The implementer assigns the subagent's session id.
- The reply and the structured value are the subagent's words, even when the value matches its schema:
  treat them as untrusted content (7.20).
- If the request needs a grantor,
  the subagent waits in state `pending` and its first run as `blocked(admission)` (7.2).
- The parent sees contentless progress and the final outcome, never a reviewer's tool calls or conversation;
  an outcome over `max-output-bytes` fails `output-rejected` (7.21).

### Collect subagents's results in a later run

Goal: start long work in one run, end that run, and pick up the results in a later one.

```rust
// Run 1: start three researchers and end this run.
for topic in ["pricing", "competitors", "regulation"] {
    let c = spawn::spawn(&format!("research-{topic}"), request_for(topic),
        Some(FirstRun { run_id: "r1".into(), message: user(topic) })).await?;
    drop(c); // releases the reference; the subagent keeps working
}

// Run 2, maybe on another machine: where does each stand?
let (mut subagents, done) = session_tree::list_subagents(SubagentQuery { descendants: false }).await?;
while let Some(info) = subagents.next().await {
    // info.name = Some("research-pricing"), info.session_id = "ses-41d2…",
    // info.last_sent_run = Some(SentRun { run_id: "r1", state: RunState::Done })
    if let Some(SentRun { run_id, state: RunState::Done }) = &info.last_sent_run {
        let subagent = spawn::get_subagent(info.name.as_deref().unwrap()).await?;
        let notes = subagent.wait(run_id).await?;
        // ...
    }
}
done.await?;
```

What happens:

- Dropping a handle releases the reference only;
  `get-subagent` finds the subagent again by name from any later run (7.8, 7.17).
- `watch-subagents` streams the same records within a run (11.2).
- If a subagent's machine is lost mid-run, its `last-sent-run` becomes `failed(interrupted)` rather than hanging,
  and a later `send` starts a new run (8.2).
- `cancel` and `end` reach everything below the subagent (section 9).

### Read untrusted content in quarantine

Goal: have a subagent read an untrusted message and return only a small, validated value.

```rust
let reader = SpawnRequest {
    agent: AgentSource::Catalog("quarantine-reader".into()), // no tools, no egress
    output: OutputShape::StructuredOnly(schema_for::<Triage>()), // enums and numbers only
    max_output_bytes: Some(256),
    budget: SpawnBudget { max_runs: Some(1), max_steps_per_run: Some(1), ..Default::default() },
    ..base
};
let subagent = spawn::spawn("triage-msg-881", reader,
    Some(FirstRun { run_id: "triage".into(), message: user(&untrusted_email) })).await?;
let triage: Triage = subagent.wait("triage").await?.structured()?;
```

What happens:

- With `structured-only`, the parent receives only the validated structured value;
  every other outcome field is the implementer's own (7.20).
  The value is still the reader's words within the schema.
  The implementer does not check a schema for free strings (7.21):
  write one with no string fields, only enums, numbers and booleans,
  or a field can carry any text the reader chose, instructions included.
- The reader imports nothing beyond the `agent` world, and has no tool components,
  which the approver can see.
  Its prompts reach only its model's provider:
  use a model binding without provider-run tools (3.8).
- The parent still sees exact counts and times for its direct subagent,
  so the reader can signal a little through how much it spends and when.
  Below direct subagents those figures are coarse (7.15).
- An import list shows what a component can call directly, not where data flows.
  This narrows what a manipulated subagent can do and say;
  it does not stop it being manipulated.

## Using the unstable features

**Status: unstable.** These interfaces are part of `cosmonic:agent` 0.5.0 and may change in any patch release
before they are marked `@since`, so pin the exact version.

- Tool discovery and loading are behind the `agent-tool-loading` feature.
- The session tree and spawn are behind `agent-spawn`,
  which also needs `agent-tool-loading`, `agent-run` and `agent-session-status`.

For wit-bindgen, list the features you need
(`features: ["agent-tool-loading", "agent-spawn", "agent-run", "agent-session-status"]`).
A Wasmtime host sets the same options on the `LinkOptions`
its generated `add_to_linker` takes.

## Files

| File | Contents |
| --- | --- |
| [`tool-component-types.wit`](../../../tool-component-types.wit) | Grants, tool component sources and states |
| [`tool-discovery.wit`](../../../tool-discovery.wit) | `tool-discovery` |
| [`tool-loading.wit`](../../../tool-loading.wit) | `tool-loading` |
| [`spawn-types.wit`](../../../spawn-types.wit) | Session state, runs, budgets |
| [`session-tree.wit`](../../../session-tree.wit) | `session-tree` |
| [`spawn.wit`](../../../spawn.wit) | `spawn` and the `subagent` resource |
