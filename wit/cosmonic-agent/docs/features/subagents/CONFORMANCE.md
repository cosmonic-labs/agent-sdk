# Subagents: conformance

What must hold for `tool-discovery`, `tool-loading`, `session-tree`, and `spawn`
beyond the WIT signatures.
The WIT comments say what a caller can observe and rely on;
this page says how those promises are kept.
[SPEC.md](SPEC.md) says why.
Everything is unstable.

Two parties keep these promises:

- **The host** is the layer that deploys workloads and binds sessions to them (section 2).
- **An implementer** serves one or more of the interfaces, for example as a host plugin (sections 3 to 12).

One program may be both.
"Must" is a requirement for anything that serves real agents.
Section 14 holds notes on particular runtimes; they illustrate, and require nothing.
A test double, or a policy layer in front of a conforming implementer,
may skip the mechanics but must not contradict what a caller observes.

## At a glance

| If you implement | Read | The hardest requirements |
| --- | --- | --- |
| The host | 1, 2 | Bind each workload to exactly one session for its whole life, put the session id in its bind configuration, give every root a finite budget, and refuse a root whose budget configuration is malformed instead of guessing (2.10). |
| Any of the interfaces | 1, 3, 4, 12 | Read reach from the pinned binary before running anything, keep a subagent within its ancestors' reach plus what a grantor approved for that subagent (7.1, 7.6), and re-check every approval against its snapshot when it is used. |
| `tool-discovery` | 5, 2.8, 3.16 | Answer from the same catalog, ceiling, policy and admission decision the loader uses, show each offer's import list, and report a failure before any offer as the call's error and one midway on the future, never as a short stream. |
| `tool-loading` | 6, 3.16, 10.9 | Serve the run in progress or answer `next-run`, follow the state table (6.10), set aside only `agent-loaded` tool components, and keep aliases fixed for the session. |
| `spawn` | 7, 8, 9, 10 | Authorize before matching a name, accept a subagent and its first run in one atomic step, never reuse a name, say who wrote each outcome field (7.20), withdraw narrowed authority within a bound (7.11), stop a subtree behind a barrier, and, across machines, fence every run with a lease. |
| `session-tree` | 11, 7.8, 7.15, 10.5 | List only sessions below the caller, return the same records as `spawn` with nothing a subagent chose below its direct subagents, cap open watches and end them with a reason, and report the caller's own budget figures exactly and its ancestors' coarsely. |

Section 13 lists the cases a conforming implementation passes.

## 1. Profiles

### 1.1 Single machine and across machines

| Requirement | Single machine | Sessions placed across machines |
| --- | --- | --- |
| Session store | Local, durable across restarts | Shared and linearizable (compare-and-swap) for leases, generations, names, approvals and limit reservations; a zone that cannot answer consistently answers `unavailable` |
| Leases and fencing | Met trivially: a run and its store share a process; a restart ends every run in progress as `interrupted` | Required (section 8) |
| Re-placement delay | Not needed | Required (8.5) |
| Brokered calls | Checked locally | A broker away from the run checks the generation with the store and fails closed |
| Placement | One machine | Operator policy (labels, zones); never a caller input |

### 1.2 Everything else applies to both

Every section not marked otherwise binds both profiles.

## 2. What the host guarantees

### 2.1 One session per workload

The host binds a workload that is offered these imports to exactly one session, for the workload's whole life.
None of the imports takes a session handle,
so this binding is what lets an implementer attribute a call to a session.

The host grants `session` only to that session's agent component, never to
tools, tool providers, or driver components. A subagent gets its own session.
Journal and state authorship follow the
[session authorship requirements](../session-authorship/CONFORMANCE.md).

### 2.2 Session id in the bind configuration

When it creates such a workload, the host makes the bound session's id available to the implementer
on every call into the workload, for example in the workload's bind configuration (3.1, 14.1).

### 2.3 Stable workload incarnation

The host mints a workload incarnation when it creates the workload
and keeps it across rollouts and restarts.
Deleting or recreating the workload ends the incarnation.

### 2.4 Run context

The host or implementer records, when it accepts a run,
that run's id, fencing generation, deadline and trace context,
and attaches them to every call the run makes.
It never takes them from a guest: no component, including one that drives runs through `run-client`,
can name a run, a generation or a deadline for a call it makes.
The implementer uses them for the stopping barrier, fencing, budget checks and trace propagation.
A root session not driven through `run` takes its context from whatever drives it
(a trigger or a person's request), with its own deadline and no parent generation.

### 2.5 Policy layers

A policy layer in front of an implementer is part of it: the host installs it,
and it passes the original caller through.
A guest component placed between a caller and the implementer becomes the caller.
It then acts within its own reach and ceiling, never the original caller's,
so it cannot widen anything, but it cannot act for the caller either.
There is no guest-side policy world (see [SPEC 4.1](SPEC.md#41-virtualization)).

### 2.6 Who decides

A grantor is a person, policy a person wrote, or an auditor.
An auditor is a decision service the host installs by policy to approve or refuse requests, remove approvals (2.7) and release outcomes.
It is never a session in the requesting tree, holds no reach of its own in that tree,
and treats every field of a request, snapshot and outcome it reads as untrusted input.
A spawned agent never holds approval authority.

### 2.7 Removing an approval

A session ceiling entry (4.2) is removed by a person in the host's UI,
or by policy or an auditor the host installed (2.5, 2.6).
No session in the requesting tree removes an entry, and no interface a guest imports does.
Policy or an auditor that removes one treats everything the tree supplied as untrusted input.
A session can still influence an auditor into removing an entry.
That only narrows reach and starts a cooldown, so at worst it is a denial of service inside the tree.
The host's UI lists every entry, bound or not, so a person can remove any of them.

### 2.8 Discovery adapter

The host offers the model-facing tool `find_tools` in a session whose agent holds discovery,
and `load_tools` in one whose agent holds loading,
so a harness that never imports the interfaces still gets them.
Each exists only with its own power:
in a session without it, a call to the name answers `unknown-tool`, whoever guessed the name.
The names are reserved: no other tool may take them.
They are an adapter over the interfaces (6.1).

`find_tools` holds the cap on what the model sees, since the model chooses from one answer in one step.
For a cap of N the host sets, it reads up to N + 1 offers from the `list-offers` stream
and shows the model the first N.
If an offer arrives past the N-th, it drops the stream and tells the model that more matched
and that a narrower query shows them.
If the stream ends first, it waits on the future to tell a complete answer from a failure.
If `list-offers` fails at once, it tells the model why.
`list-offers` itself has no cap.

### 2.9 Every root is finite

Every root session has a token budget over its whole tree (the root's own calls included)
and an active-time budget (`max-active-time`).
A session's active time is time during which at least one run in its subtree is in progress.
It is counted once however many runs overlap,
and a run waiting as `blocked(admission)` is not in progress for this purpose (7.2).
An operator may raise or lower them (10.13), never remove them.
A root granted no model alias has a token budget of zero, which is still a budget (2.10).
Section 2.10 says how the operator sets them.

### 2.10 Setting a root's budget

A root's budget has the items of `spawn-budget` but `max-duration`, under the same names.
A parent sets a subagent's budget in its spawn request; a root has no parent, so the operator sets its budget.
A root has no `max-duration`: its lifetime is its deployment's, and active time is what bounds it.

**Where.** The operator sets it in the root's spawn binding:
the bind configuration through which the host offers the root workload `session-tree` and `spawn`.
Bind configuration is a flat map of string keys to string values,
so each key is the `spawn-budget` field name behind the prefix `root-budget-`,
which keeps it apart from the keys of any other binding.

| Key | Value | What it bounds |
| --- | --- | --- |
| `root-budget-max-total-tokens` | count, 1 to 2^64 - 1 | Prompt plus completion tokens across the whole tree, the root's own calls included (10.1, 10.3) |
| `root-budget-max-active-time` | duration | Active time in the whole tree (2.9). Spent, it halts the tree until it is raised (10.1); it never ends the root |
| `root-budget-max-runs` | count, 1 to 2^32 - 1 | Runs accepted in the root's own session, whoever starts them |
| `root-budget-max-steps-per-run` | count, 1 to 2^32 - 1 | Model calls in any one run of the root's own session |
| `root-budget-max-spawns` | count, 0 to 2^32 - 1 | Subagents spawned in the whole tree; `0` means the root may not spawn |
| `root-budget-max-concurrent-runs` | count, 1 to 2^32 - 1 | Runs accepted and not yet ended in the whole tree, the root's own included |
| `root-budget-max-live-subagents` | count, 0 to 2^32 - 1 | Subagents not yet ended in the whole tree; `0` means the root may not spawn |

Tokens, spawns, concurrent runs, and live subagents are totals over the whole tree.
Runs and steps per run cover the root's own session only:
each subagent's own `spawn-budget` covers its runs and steps.
When `max-runs` is spent, the host accepts no further run in the root's session until it is raised.
The host keeps the `max-steps` of every run it drives in the root's session within `max-steps-per-run`,
as 10.4 requires for a subagent.
Each key accepts `0` exactly where `spawn-budget` accepts it for the same field (10.12).

**Value formats.** Each value has exactly one spelling.

- A **count** is a base-ten whole number in ASCII digits with no leading zero: `0|[1-9][0-9]*`.
  It has no sign, separator, exponent, fraction, unit, or multiplier suffix, and no surrounding whitespace.
  `2000000` is a count; `2_000_000`, `2e6`, `2M`, `+5`, `05`, and `00` are not.
- A **duration** is a count greater than zero followed by exactly one unit letter:
  `s` for seconds, `m` for minutes of 60 seconds, or `h` for hours of 60 minutes: `[1-9][0-9]*[smh]`.
  It must fit the WIT `duration` (a `u64` of nanoseconds).
  `90s`, `45m`, and `24h` are durations; `86400`, `1h30m`, `1.5h`, `1d`, `24H`, `PT24H`, `24 h`, and `0s` are not.
  A bare number is never a duration, because nothing says what unit it counts.

**Defaults and maximums.** The operator may set, for the host, a default and a maximum for each item,
by whatever means the host provides and in the same value formats.
A binding's key may set any value up to and including the maximum, and a default is no greater than the maximum.
For each item the host takes, in order:

1. the binding's value;
2. the operator's default for the host;
3. for `max-active-time`, `max-spawns`, `max-concurrent-runs`, and `max-live-subagents`, the implementer's own default (10.9 recommends values);
   for `max-runs` and `max-steps-per-run`, no limit;
   for `max-total-tokens`, nothing: see the next paragraph.

**Tokens must be set.** A root granted a model alias is refused
when neither its binding nor the operator's default supplies `max-total-tokens`.
No implementer default stands in: tokens are spend, and the host never chooses an amount of spend for the operator.
A root granted no model alias is the one exemption.
When neither supplies a value its token budget is zero:
it may make no model call, and neither may anything below it, because a subagent's model is one its parent was granted.
That satisfies 2.9, since zero is a budget, finite and the tightest there is,
and the broker enforces it as it does any other by refusing a call no budget on its path can cover (10.3).
Its lineage reports zero tokens remaining, and no session is halted on that account, since nothing was spent.

**Validation.** The host resolves and checks the whole budget before the root runs:
before any of its components is instantiated and before any model call is made for it.
It refuses the root, naming the key and the reason to whoever deployed it, when:

- a value does not match its format, or is outside the range the table gives;
- a key begins with `root-budget-` and is not in the table;
- a key is given more than once with different values;
- a value is greater than the operator's maximum for the host; or
- `max-total-tokens` must be set and is not.

The host never ignores a key it could not read, never substitutes a default for a malformed value,
and never lowers a value to fit a maximum.

**Never from a guest.** The host reads these keys only from the root's spawn binding,
never from anything a component supplies: a spawn request, an `interface-grant`'s config values, a message, or a tool result.
A spawn request that carries a `root-budget-` key in a grant's config values is `invalid`.
A subagent's budget is its `spawn-budget` and nothing else.

**Model bindings.** A model binding's own caps are separate limits and never stand in for the root's budget.
A cap on what one call generates (`max-tokens`) bounds that call, and sets the output the broker reserves for it (10.3).
A cap on what one model or one binding may spend bounds that model or binding.
A model call is made only when every one of them and every budget on its path allows it, and the tightest refuses.
The host never derives a root's `max-total-tokens` from a model binding,
and tokens count the same against the root's budget whichever model alias spent them.

**Changing it.** The operator may raise or lower a live root's budget, never remove it.
A new value is checked like the first, and one that fails leaves the old value standing.
Section 10.13 says what a change does to work under way.

**Reading it.** The root reads what is left through `session-tree.get-lineage` (10.5), as any session does.
For a root, `remaining.tokens` and `remaining.active-time` are always set, `remaining.duration` is always `none`,
`remaining.runs` is set only when `max-runs` is, and the ancestor figures repeat the root's own, coarse.
No interface reports the configured values to a guest, except as `max` in an `over-limit` answer (10.6).
The host shows the operator each root's resolved budget, and for each item whether the binding or a default supplied it,
and records it with the root's admission (12.1).

### 2.11 Standard input and terminals carry nothing

By default, the host serves every component an empty standard input and no terminal:

- Every read of `wasi:cli/stdin` finds end of file, with no bytes.
  In WASI 0.3, `read-via-stream` returns a stream that ends without a byte and a future that resolves `ok`.
  In WASI 0.2, the stream `get-stdin` returns yields no bytes, and `blocking-read` reports `closed`.
- `get-terminal-stdin`, `get-terminal-stdout`, and `get-terminal-stderr` return `none`,
  even when the host's own standard streams are terminals.

A component gets real input or a terminal only when the operator deliberately configures that component for it,
never through a grant a request carries.
Served this way, these interfaces give a component no input and tell it nothing about the host's terminal.
The baseline admits them (3.3); SPEC 3.3 says why.

## 3. Every implementer: identity and reach

### 3.1 Checking one session per workload

Serve these imports only to a workload bound to one session for its whole life,
and answer `disabled` otherwise,
including when the implementer cannot tell which one session a call belongs to.
Section 14.1 shows how one runtime provides this.

### 3.2 Attributing a call

Attribute each call by the caller's workload incarnation (2.3) and component name,
and map them to the session.

### 3.3 Reach is grants intersected with imports

Read a component's import list from the pinned binary before running anything.
Refuse (`invalid`) a component that imports a capability its baseline and grants do not cover.
The baseline is what every role gets (the first four rows below), plus the role's world:
`agent` for an agent component, plus the imports of the powers it was given;
for a tool component, nothing more.
Every other import needs a grant that covers it:

| Import | Covered by |
| --- | --- |
| `wasi:clocks`, `wasi:random`, `wasi:cli/environment`, `wasi:cli/exit`, `wasi:cli/stdout`, and `wasi:cli/stderr` | the baseline, for every role |
| `wasi:cli/stdin`, `wasi:cli/terminal-stdin`, `wasi:cli/terminal-stdout`, and `wasi:cli/terminal-stderr` | the baseline, for every role, served empty and with no terminal (2.11) |
| `wasi:io/error`, `wasi:io/poll`, and `wasi:io/streams` (WASI 0.2 only), which act only on an error, stream, or pollable another import returned | the baseline, for every role |
| Function-less type interfaces, such as `wasi:cli/types` (WASI 0.3 only), `wasi:cli/terminal-input`, `wasi:cli/terminal-output`, and `session-status-types` | the baseline, for every role |
| `wasi:filesystem` | a `volume-grant` |
| `wasi:http` (outgoing), `wasi:sockets` of every kind, `wasi:sockets/ip-name-lookup` | `allowed-hosts`; name lookup counts as network reach, since a query can carry data |
| `cosmonic:agent` model and tool interfaces | the agent role's world, never a grant (3.12) |
| anything else | an `interface-grant` naming exactly that interface |

Unless a row says otherwise, each `wasi:` row covers WASI 0.2 and WASI 0.3, at any patch version.

### 3.4 Unused grants are dropped

A grant for an interface the component does not import is dropped
before the ceiling check and before asking anyone.
It leaves the admitted snapshot, so it is never applied.

### 3.5 Unclassified imports

An import the implementer cannot classify
(an unfamiliar interface, or a bare function import)
counts as using every kind of grant,
and is refused (`invalid`) unless an `interface-grant` names it exactly.
It is never served from the baseline.

### 3.6 Powers a request does not give

A subagent component that imports a power its request does not give it is `invalid`.

### 3.7 Showing the import list

Show the import list to the grantor and in discovery offers.

### 3.8 What imports cannot show

An import list says what a component can call directly,
not where data flows through those calls (tool results, shared volumes)
or how an interface is configured.
Every agent imports `chat`, so its prompts reach its model's provider.
For a quarantined reader, use a model binding without provider-run tools or network access.

### 3.9 Fetching images

Read imports only from registries the operator allows,
with size and time caps and a pull rate per caller.
Answer every fetch failure the same way (`invalid`, with the same detail text),
so a caller cannot probe the implementer's network position.

### 3.10 Annotations never feed reach

Tool annotations such as `read-only` are publisher claims.
They never feed reach, admission or the ceiling.

### 3.11 Credentials without a broker

An implementer without a credential broker treats every credential reference as beyond the ceiling.

### 3.12 No agent powers by grant

Refuse an `interface-grant` naming a `cosmonic:agent` interface.
Powers reach a subagent only through `spawn-request.powers` (a list of `agent-power`), and only if the caller holds them.

### 3.13 The ceiling

A caller's ceiling is its own reach (by containment, 3.14): its grants limited to what it imports (3.3, 3.4),
so a grant the caller holds but cannot use never makes a request within its ceiling.
It also includes its tool component entries (by exact match):
declared tool components, a subagent's spawned tool components, and the session ceiling (4.2).
An entry's reach never counts as the caller's own.
A root's ceiling is its reach the same way: an unused grant is dropped from it too.

### 3.14 Containment

**Volumes.** A volume fits a caller's mount of the same storage; names are never compared.
A read-only request fits a read-only or read-write mount; a read-write request fits only a read-write one.

**Allowed hosts,** compared after normalization
(lowercase, A-labels, one trailing dot stripped, default ports dropped):

| The caller's entry | Contains |
| --- | --- |
| `*` | everything |
| A bare `h` | `h`, and `scheme://h` at the default port for `http`, `https`, `ws` and `wss` |
| `h:p` | `h:p` and `scheme://h:p` |
| `scheme://h[:p]` | only itself |
| `*.d` | hosts ending in `.d` at any depth, never `d`; and `*.sub.d` |
| A wildcard | never an IP literal, and never a location-dependent name (3.15) |

An entry with a scheme or port contains only that scheme and port.
An IP literal contains only itself, and only where 3.15 allows it.
A case the table does not settle does not fit.

**Model aliases.** An alias fits one the caller was granted.

**Credentials.** A credential reference fits only when it resolves to the same binding the caller holds,
and the request's `allowed-hosts` are contained in the destinations that binding names.
The broker applies a credential only to requests bound for the destinations its binding names,
whatever `allowed-hosts` the component holds, so a token never goes to another host.
Without a broker, 3.11 applies.

**Secrets.** A secret fits only when it resolves to the same secret the caller holds.
A spawned agent's own component is never given secrets:
a request that names one on `agent-spec.grants` is `invalid`.
Secrets go to a tool component.

**Anything else.** A grant whose reach cannot be compared does not fit.

### 3.15 Location-dependent hosts

Loopback, link-local and private-range addresses, single-label names and cluster-local names
mean different services on different machines.
A subagent whose grants (or whose tool components' grants) name one runs on its parent's machine.
A wildcard never covers one: `*` or `*.internal` reaches a location-dependent address
only for a subagent pinned to its parent's machine,
and the implementer refuses the connection everywhere else.
Any subagent runs only where its snapshot resolves identically
(the same storage, bindings and model).

### 3.16 The admission decision

One decision serves `load`, `spawn` and each offer's `fit` in `tool-discovery`,
so `fit` says exactly whether a load would wait on a grantor for this caller now.
It is taken per subject: the spawned agent's own component, each tool component, and each power.

**A spawned agent's own grants** (`agent-spec.grants`) must be contained in the caller's own reach.
Anything beyond it is `denied` and never approvable,
since an approval would give an agent component direct reach (7.1).
Powers follow 7.10.

**A tool component,** whether a subagent's or one the caller loads, takes the first row that applies:

| The request | Decision |
| --- | --- |
| Policy refuses it | `denied` |
| Reaches beyond what some ancestor above the caller covers, in its ceiling or in an approval already granted to it (7.12) | `denied` |
| Policy asks for a grantor | wait on a grantor |
| Within the caller's ceiling, and every digest is in the operator's catalog as an entry this caller would be offered, or matches a ceiling entry exactly (3.13) | admit, no grantor |
| Within the caller's ceiling, with any other digest | wait on a grantor |
| Beyond the caller's ceiling | wait on a grantor |

"Some ancestor above the caller" excludes the caller itself:
going beyond the caller's own ceiling is what a grantor decides.
A catalog entry hidden from this caller by policy counts as any other digest,
so naming its digest in a `custom` spec gains nothing a discovery answer would not.
An entry matched exactly is re-checked against its snapshot and current policy each time (4.2).

### 3.17 Tool components are dispatched, never linked

A tool component's exports are reached only through dispatch,
and its imports are served only by its own grants.
Refuse a tool component the runtime would link to a sibling
(for example a bridge that exports `tools`, under a served-within-workload rule).

### 3.18 Diagnostics

Detail strings returned to a caller are the implementer's own words, bounded (10.9), and safe for that caller to read.
Never put in them text a subagent or a tool wrote, secret or credential values,
names of bindings or storage the caller was not shown,
or addresses of the implementer's infrastructure.
Answer failures a caller must not tell apart with the same case and the same text.
These pairs must look alike:

| Must look alike | Answer |
| --- | --- |
| An image fetch that failed, whatever the reason (3.9) | `invalid`, one text |
| An unknown catalog name, and one policy hides from this caller | `invalid`, one text |
| An unknown model alias, volume, secret or credential reference, and one that exists but the caller does not hold | `invalid`, one text |

Keep the full detail in the implementer's own logs.

## 4. Approvals

### 4.1 Snapshot

Before asking, resolve the request into an immutable snapshot:
the storage behind each volume, the binding behind each credential,
the secret behind each name, the model behind the alias,
an agent definition's content, each interface grant's resource,
every executable digest and import list, and every default the request left open.
Show it to the grantor; never return it to the caller.
Show resolved resources (the storage, the binding, the registry digest), not the caller's strings for them.
Every caller-supplied string that does reach the grantor
(a component name, a mount path, an interface grant's config values, a display image reference)
is shown quoted, marked as chosen by the caller, and held to 4.8's character set and length.
Admitting re-resolves and compares; any difference asks again.

### 4.2 Loads and the session ceiling

A load beyond the ceiling waits as `awaiting-approval`;
a later identical `load` returns that state.
Two loads are identical when they name the same executable digests, resolve to the same reach,
and offer the same function set. Compare the functions selected by `offers-functions` as a set.
`all` selects every function the component provides. `some(names)` selects the named functions.
An empty list or an unknown name is `invalid`.
The snapshot records the function set and the grantor sees it.
A load that offers more functions than an entry is not identical to it and asks again;
one that offers fewer fits the entry.
A grant admits it and adds it to the **session ceiling**:
an entry keyed to the caller, the tool component and its snapshot.
A later identical load is within the ceiling,
re-checked against the snapshot and current policy each time.

### 4.3 Withdrawing a pending load

A pending load the caller sets aside is withdrawn, as a pending subagent is (7.4),
and leaves the listing.

### 4.4 Removal

Removing a session ceiling entry (2.7) withdraws what rests on it:
pending loads and pending subagents that name or rest on it,
a rollout adding it (not published; the load reports `denied`),
its binding, calls to it in flight,
and descendants' admissions that rested on it.
Withdrawal follows 7.11: it takes effect within the revocation bound,
and before any later dispatch or run acceptance.

### 4.5 Races with removal

Each removal advances the session's revocation generation.
The generation only detects races:
a step that started before a removal re-checks that its own entry still exists.

### 4.6 Cooldown

After a refusal or removal, matching requests
(the same executable digests and resolved reach, whatever the names)
answer `denied` without a prompt for the cooldown.
A root's refusal covers the tree; a descendant's covers its subtree.
`denied` because a request reaches beyond an ancestor (3.16) counts toward the same rate limit as prompts,
and is audited,
so a subagent cannot cheaply map which hosts or volumes its ancestors hold.
A cooldown a descendant meets says only `denied`, never whose refusal it was.

### 4.7 Caps on pending approvals

Pending approvals are capped per caller, per subagent subtree and per tree,
with one place kept for the root.
Prompts are rate-limited per subtree whatever they ask,
so varying one host cannot flood a grantor.

### 4.8 Grantor summaries

A summary uses catalog names, image references confirmed against the registry,
and caller-chosen names as quoted identifiers limited to `[a-z0-9-_./:]` and 64 characters,
each marked as the caller's choice.
Never caller free text.
A caller-chosen name never reads as the implementer's own words or as a verdict.
A summary is shown to the requesting caller only;
below the caller's direct subagents, a pending state carries the approval id alone.

## 5. `tool-discovery`

### 5.1 One catalog with the loader

`list-offers` answers from the same catalog, ceiling and policy that `tool-loading` admits against,
and `find_tools` answers from `list-offers` (6.1).

### 5.2 Imports in offers

Each offer carries the import list read from its pinned binary (3.7).

### 5.3 Streaming offers

Send offers best match first, with no cap of the implementer's own,
and produce them lazily where the catalog allows,
so a large or remote catalog costs only what the caller reads.
When the caller drops the stream, stop producing offers and resolve the future `ok`.
Resolve the future only after the stream has ended or been dropped.

Never report a failure as a stream that silently ends short:

| Discovery fails | The caller sees |
| --- | --- |
| Before any offer (for example `disabled` or `denied`) | The call's own error. No stream is returned. |
| Midway | The stream ends after the offers already sent, then the future resolves to the error. Those offers stay valid, but they are not all the matches. |

A stream that ends with the future resolving `ok` carried every match.

Cap open `list-offers` streams per caller (10.9); a call over the cap fails at once with `unavailable`.

## 6. `tool-loading`

### 6.1 One mechanism, two entry points

The `find_tools` and `load_tools` tools (2.8) are an adapter over `tool-discovery` and `tool-loading`,
each offered only where its power is held.
Calling `find_tools` is `list-offers` read up to the adapter's cap, plus one offer to tell whether more matched (2.8).
Calling `load_tools` is `tool-loading.load` made on the agent's behalf,
with the same authorization, catalog, admission decision (3.16), session approval, function budget and same-run behaviour.
Neither adapter can do what its interface would refuse the same caller.

### 6.2 Same run where possible

Tools are dispatched, so a new tool component can be callable while the caller's instance keeps running:
roll the workload out to a revision that adds the component,
route calls to it there,
and retire the old revision when the run ends.
An implementer that cannot do this reports `next-run`.
Before publishing, check the tool component's entry or admission still stands.

### 6.3 No blocking on a grantor

`load` resolves at `offered`, `next-run`, `awaiting-approval` or an error,
so a call never blocks on a grantor of any kind.
Nothing signals the caller when a grantor decides.
A caller learns the decision by calling `load` again or reading `list-loaded`, typically in a later run;
a repeat `load` of a request that is still waiting returns `awaiting-approval` at once.

### 6.4 Rollout deadline

Abandon a rollout not prepared within the deadline:
the tool component becomes `failed`, frees its place,
and a waiting `load` answers `unavailable`.
A revision prepared for the next run is kept until that run starts on it.
Rollouts are rate-limited per session, so a caller cycling `load` and `set-aside` at the component cap
cannot churn revisions without bound; past the rate, `load` answers `unavailable`.

### 6.5 Function budget

The budget comes from the model binding (`max-offered-functions`),
which the manifest may only lower,
and is the smallest among the caller's model aliases.

### 6.6 What may be set aside to make room

Set aside the least recently called tool component with origin `agent-loaded`
(never called first, then oldest).
Never set aside one with any other origin, including an unknown one,
nor one loaded or called within the residency window.

### 6.7 Unbinding

Unbind only at the component cap,
and only set-aside tool components with no call in flight.
An unbound tool component stays `set-aside` with its approval;
loading it again goes through `loading` without asking a grantor.

### 6.8 Aliases

Aliases are fixed for the session and never reused for another tool component's tool.
A call to a set-aside tool component's alias answers `unknown-tool`.
Record which digest each alias denoted in the tool list sent with each model call,
and refuse a call whose alias now denotes another.

### 6.9 Results

Tool results are bounded as `tool-types.tool-response` describes.

### 6.10 States

A tool component moves through `tool-component-state` as follows.
Approval, binding and availability in the current run are separate:
a set-aside tool component keeps its approval whether or not it is bound,
and one that could serve only the next run keeps that restriction while set aside.

| From | Event | To |
| --- | --- | --- |
| (not held) | `load` that waits on a grantor (3.16) | `awaiting-approval` |
| (not held) | `load` admitted at once | `loading` |
| `awaiting-approval` | granted, and the re-checks pass | `loading` |
| `awaiting-approval` | refused, or expired undecided | `denied` |
| `awaiting-approval` | `set-aside` (withdrawn) | not held |
| `loading` | ready, and the run in progress can call it | `offered` |
| `loading` | ready, and only the next run can call it | `next-run` |
| `loading` | rollout failed or out of time (6.4) | `failed` |
| `next-run` | the caller's next run starts | `offered` |
| `offered` or `next-run` | `set-aside`, or set aside to make room (6.6) | `set-aside` |
| `set-aside` | `load`, still bound, the run in progress can call it | `offered` |
| `set-aside` | `load`, still bound, it was `next-run` and that run has not started | `next-run` |
| `set-aside` | `load`, unbound meanwhile (6.7) | `loading` |
| `denied` or `failed` | `load` | as a new load (a refusal's cooldown still applies) |
| `denied` or `failed` | `set-aside` | not held |
| `denied` | the cooldown ends | stays `denied` until `load` or `set-aside` |
| any | its entry is removed (2.7, 4.4) | not held; a later `load` answers `denied` during the cooldown (4.6), then asks again |
| any | it no longer fits its ancestors' current reach or policy (7.11) | not held, within the revocation bound; a later `load` is decided again |

`set-aside` on a `loading` tool component answers `loading`;
on one already `set-aside` it does nothing.

## 7. `spawn`: subagents

A subagent moves through these states (`session-state`; `other` is for a state this version does not name):

```mermaid
stateDiagram-v2
    [*] --> pending: spawn that needs a grantor
    [*] --> live: spawn admitted at once
    pending --> live: granted, and re-checks pass (7.3)
    pending --> ended: refused, withdrawn, expired, end, re-check failed (7.3, 7.4),<br>parent ends, or spawner's identity ends (7.13)
    live --> halted: its own or an ancestor's budget spent (10.10),<br>revoked, or could not start
    halted --> live: budget raised or a reservation released (exhausted only, 10.1)
    live --> ended: end, its own max-duration, parent ends,<br>or spawner's identity ends (7.13)
    halted --> ended: the same triggers
```

In `live`, report the subagent's status as the implementer reports it under `session-status`,
with no `finish` text the subagent chose (7.14) and no run ids below the caller's direct subagents (7.15).

The last run a caller started in a subagent moves through these (`run-state`, in `session-info.last-sent-run`),
with contentless progress (`run-progress`) while it is in progress:

```mermaid
stateDiagram-v2
    state "in-progress" as in_progress {
        [*] --> working
        [*] --> blocked: admission or placement-delay
        working --> blocked: tool-approval or outcome-release
        blocked --> working: admitted, approved or placed
        working --> cancelling: cancel or end
        blocked --> cancelling: cancel or end
    }
    [*] --> in_progress: send, or spawn's first run, accepted
    in_progress --> done: ended with an outcome
    in_progress --> failed: cancelled, output-rejected,<br>not-admitted, withheld,<br>interrupted, revoked,<br>unresolved-tool-call, or failed
```

`expired` is not an ending: a run stays `done` or `failed` as it ended,
and `expired` is what `wait` and `watch-run` answer once its outcome is no longer kept (7.8).

A run held for `outcome-release` has finished its work:
it ends `done` when the outcome is released and `failed(withheld)` when it is not.
Each run records one terminal transition, and the first the store records wins (7.23).
`counts` progress frames report usage at any point and change no state,
and `other` is for a state this version does not name.

### 7.1 Spawning beyond the parent's ceiling

A subagent's own agent component gets reach only from its parent:
`agent-spec.grants` must be contained in the parent's reach (3.13, 3.14).
Anything beyond is `denied`, and never goes to a grantor,
so an approval can never give an agent component direct reach.
Reach the parent lacks goes in a tool component.

A subagent's tool component beyond the parent's ceiling goes to a grantor
only if every ancestor above the parent covers it, in its ceiling or in an approval already granted to it
(no ancestor needs to, for a root parent);
otherwise `spawn` answers `denied`.
Record that dependency for later re-checks.

### 7.2 Pending subagents

The subagent exists from the first accepted `spawn`, in `pending`, holding no instance and no reach.
Its first run waits as `blocked(admission)`, and that wait never counts as active time.
One approval admits one subagent:
it is a property of that session, so there is nothing to resend or consume.
`max-duration` starts at admission.

### 7.3 Admission is one atomic step

Granting a pending subagent re-checks, in one step:
a fresh snapshot, current policy,
the parent's and every ancestor's current ceiling,
the dependencies recorded at spawn,
limits and budgets,
and the stopping mark.
If any fails, the subagent is not admitted: it ends as `ended(some(revoked))`, with the failed check in the detail,
its place is freed, and its waiting runs fail `not-admitted`.
A run deferred while pending is re-checked the same way before it starts.

### 7.4 Ending a pending request

| Cause | The pending subagent |
| --- | --- |
| A grantor refuses | ends as `ended(some(denied))` |
| The operator's approval lifetime runs out (recommended 24 hours) | ends as `ended(some(withdrawn))` |
| `end` while pending | ends as `ended(some(withdrawn))`; its waiting runs fail `cancelled` |
| Removal of an entry, or any narrowing of an ancestor, that it rests on | ends as `ended(some(revoked))` |

In every case the implementer frees the subagent's place, keeps its name and withdraws the prompt.
Its waiting runs fail `not-admitted`, except after `end`, where they fail `cancelled`
because the caller stopped them.

### 7.5 A spawn's approved tool components

They become the subagent's own entries,
bound to that subagent's request (output shape, size limit, budget, powers).
They never join the parent's ceiling,
so the parent cannot load them and another subagent cannot use them.

### 7.6 Approvals do not extend to descendants

When a descendant's tool component matches only an entry approved for its parent's admission,
it counts as beyond the parent's ceiling, so 7.1 applies:
`denied` unless every higher ancestor covers it,
and then a grantor is asked as for the descendant's own request.
The grantor summary for a subagent given `spawn` says so.

### 7.7 Names are never reused

A subagent's name is scoped to the spawning component in its session, and a run's id to its subagent.
Both are `[a-z0-9-]`, 1 to 64 characters.

Authorize first: the caller's identity, that it holds `spawn` now, and that the handle is its own (7.17).
Then match the name before any other check, so a retry of a run in progress returns that run,
and only then check the barrier, limits and reservations for something new.
A retry that matches makes no new reservation and never restores access that was withdrawn:
it returns the subagent or run as it now stands.

A retry is identical when the request and first run (or message) are the same values as the caller sent them,
compared field by field before resolving catalog entries or defaults:
strings, including JSON schemas and structured values, byte for byte;
lists in order; attachments by the ids the caller sent (7.22).
Keep a record of every name used, with what it was accepted with,
for the life of the caller's session,
so a retry is always recognized and a handle can never reach a different subagent.

The caller's run id is the `run-id` the subagent's run is driven under,
so the subagent's `session-status` shows it to a direct parent.
A run started any other way (by a person, a trigger) keeps the id its driver gave it,
which may itself be in `[a-z0-9-]`, such as a UUID.
In every status this interface returns, show such an id under a prefix the implementer reserves,
containing a character outside `[a-z0-9-]` (for example `ext:`),
so it never collides with an id the caller chose.

### 7.8 Retention

| What | Kept for |
| --- | --- |
| A subagent's run outcomes | at least the 16 most recent per subagent; `wait` on an older run answers `failed(expired)` |
| Ended subagents in listings | a retention window (recommended the 100 most recent per tree) |
| An ended subagent, through `get-subagent` by name | the session's life; `wait`, `cancel` and `end` on it are ok |

### 7.9 Joint acceptance

A subagent and its first run are accepted in one atomic, durable step,
including their limit reservations.
If either cannot be accepted, neither is.
A retry compares both the request and the first run; any difference is `name-taken`.

### 7.10 Powers

Every spawned subagent may import `session-tree`, whatever powers it was given.
It reads only the subagent's own place and the sessions below it (11.1),
so a subagent without `spawn` lists no sessions.

The `mailbox` power gives a subagent a mailbox ([agent communication conformance](../agent-communication/CONFORMANCE.md)).
It is refused (`invalid`) together with a `structured-only` output,
and an implementer that does not serve `mailbox` refuses it the same way.

### 7.11 Authority by provenance, and revocation

For each of a subagent's grants, entries and powers, record what it rested on:
an ancestor's grant or entry, or a grantor's approval of this subagent.
At each run acceptance and each subagent load,
re-check against that authority as it stands and against current policy.

Narrowing does not wait for the next check.
When an authority a subagent rests on narrows
(a grant or entry removed, a power withdrawn, policy changed),
then within the revocation bound (10.9),
and before the implementer mediates any later dispatch, model call or brokered egress that relies on it:

- withdraw an affected tool component (its calls in flight are cancelled);
- for a subagent whose own grants or powers no longer fit,
  stop its run's instances as 9.2 describes, end that run `failed(revoked)`,
  and mark the subagent `halted(revoked)`;
- do the same for every descendant whose recorded authority rests on the change;
- when the spawner itself loses `spawn`, treat every subagent it spawned as resting on that power:
  withdraw its pending subagents (`ended(some(revoked))`),
  and stop the rest of its subtree behind the barrier (9.1) as `halted(revoked)`,
  since the spawner can no longer `cancel` or `end` them.

Reach already applied to a running instance cannot be narrowed in place, so the instance is stopped.
Direct egress through a component's own grants between the change and the stop is the limit of this guarantee (8.7).

### 7.12 A subagent's own loads

A subagent's own load beyond its ceiling goes to a grantor
only if every ancestor above it covers it, in its ceiling or in an approval already granted to it;
otherwise `denied` (3.16).

### 7.13 Lifetime

A subagent ends on `end`, its `max-duration`, its parent session's end,
or when the spawning component's identity ends (workload deleted or recreated).
Each of these stops the subagent's subtree as section 9 describes.
An orderly `end` of an admitted session reports `ended(none)`.
A run can finish successfully while its session stays live for another run.
A subagent that ended because its parent ended, or its spawner's identity ended,
reports `ended(some(parent-ended))`, and so does every descendant it takes with it.
A subagent's existence also rests on its spawner holding `spawn` (7.11).

### 7.14 Outputs

- Fill each outcome field from the source 7.20 gives it, under every output shape.
- Check every outcome as 7.21 describes, whatever the shape.
- Move attachments across the boundary as 7.22 describes.
- Enforce `max-runs` and `max-steps-per-run` by the implementer's own count, never the subagent's.
- In every `live` status, at any depth, a `finish` the subagent reported as `other` carries an empty string,
  and with `structured-only` the `finish` in `last-run` comes from the implementer's own records, as in the outcome.

### 7.15 No text a subagent chose reaches the grandparent

In every record `session-tree` or `spawn` returns for a session below the caller's direct subagents,
return no name, a pending state with the approval id only,
and a `live` status whose run ids (`activity.running`, `last-run.run`) are `none`.
Below direct subagents, also coarsen what a descendant could use to signal upward:
instants rounded down to a whole minute,
usage rounded down to a power of two tokens and runs,
and a `finish` in `last-run` replaced by the implementer's own, as `structured-only` does (7.20).
A descendant can still signal through how much it spends and when, at that coarser grain;
`spawn-types` states the channel.

### 7.16 Size caps

Cap instructions, schemas and messages (operator settings), answering `invalid`.
Cap open `session-run` subscriptions per caller (10.9);
past the cap, `send` and `watch-run` answer `unavailable` without opening another.
A `send` refused this way starts no run, so a retry once a subscription closes starts it once.

### 7.17 Handles

Keep one backing object per caller and name, recording the owning caller identity.
Every method checks it before anything else,
so a handle passed to another component acts on nothing:

| Method, called by another component | Answer |
| --- | --- |
| `get-name` | the name, which authorizes nothing |
| `get-info`, `cancel` | `not-owner` |
| `send` | `not-owner` |
| `watch-run`, `wait` | `not-owner` |
| `end` | `not-owner`; the handle is consumed and the subagent is untouched |

### 7.18 Ending through a handle

`end` consumes the handle even when it fails.
If it fails before marking the subtree, nothing changed.
Once the mark is set, ending is durable:
the implementer completes it whatever happens to the call,
and a repeated `end` (through `get-subagent`) is idempotent and resolves when it is done.

### 7.19 Resources served across stores

The only resource here is `spawn.subagent`, and it carries nothing but the subagent's name and owner:
all state is in the session store.
Where a runtime keeps an implementer-side object for each handle a caller holds,
a caller that crashes may leave that object behind (14.2).
Keep it small, one per caller and name,
and reclaim those whose caller's workload has stopped.
Durability never depends on a handle: `get-subagent` reaches the same subagent by name from any run or machine.

### 7.20 Who wrote each outcome field

| Field | `reply` | `reply-and-structured` | `structured-only` |
| --- | --- | --- | --- |
| `reply` | the subagent's | the subagent's | withheld: empty |
| `structured` | `none` | the subagent's, validated against the schema | the subagent's, validated against the schema |
| `finish` | the subagent's report | the subagent's report | the implementer's: a limit it enforced, `refusal` or `content-filter` as the provider answered, `awaiting-approval` when it returned `not-dispatched(awaiting-approval)` to one of the run's tool calls and the subagent reported `awaiting-approval`, otherwise `done` |
| `counts` | the implementer's metering | the same | the same |
| `model` | the implementer's record of the model that served the last call | the same | the same |

A field the subagent wrote is untrusted content: it can carry anything the subagent read,
and it authorizes nothing, even when it matches its schema.
A caller routes on a reported `finish` and never allows anything on it.

### 7.21 Checking outputs

- Validate every outcome against its output shape and `max-output-bytes`.
  `output-rejected` never quotes the rejected output.
- Schemas are JSON Schema 2020-12.
  Refuse at `spawn` (`invalid`) a schema that uses a keyword the implementer does not enforce,
  or refers outside itself.
  Validation is bounded (10.9); a schema whose cost the implementer cannot bound,
  such as a `pattern` it cannot run in linear time, is `invalid`.
  The schema is not checked for free strings: a schema with a string field passes subagent text through.
- A run whose last model call the provider answered with a refusal or a safety filter
  finishes `refusal` or `content-filter` with `structured` none, under every shape.
  It is not `output-rejected`.
  Under `structured-only` its reply stays withheld; the size limit still applies.
- A run that finishes `awaiting-approval`, when the implementer's own records show it returned `not-dispatched(awaiting-approval)` to one of that run's tool calls,
  has `structured` none under every shape and is not `output-rejected`: the subagent has no answer yet.
  Without such a record, the finish is the subagent's claim alone, and the outcome is checked like any other.
  Any other outcome without a valid structured value under a structured shape is `output-rejected`.
- The encoded size of an outcome is the sum of the UTF-8 byte lengths of every string in it as delivered
  (reply parts, the structured value's JSON text, a `finish` carrying `other` text)
  plus the length of each attachment's content.
  Count it after the output shape is applied and before attachment ids are reissued.
- The implementer decides whether an outcome matches its schema, never the subagent.
  `run-outcome.structured` is a candidate value (see `run-types`):
  a harness whose model's answer does not parse returns the answer with the reply and no structured value,
  and the check above turns it into `failed(output-rejected)`.
  For a caller, `failed(output-rejected)` from a schema means the subagent ran and answered in the wrong shape,
  so a later `send` asking for a correction may succeed;
  from `max-output-bytes` or an attachment, a schema correction does not help.
  `failed(failed)` remains a failure of the subagent itself (7.24),
  including a harness that ends its own run with `run-error.output-rejected`.
- When an output shape carries a schema, the implementer **should** pass it as `run-options.schema`
  on each run whose outcome returns to the caller (the first run `spawn` starts, and each `send`),
  so the subagent's harness can ask its model for that shape.
  This does not cover runs a person or a trigger starts in the subagent.
  Without the schema a harness returns no structured value,
  so under a structured shape the run fails `output-rejected`.
- A harness given a schema sends it as the response format (`chat-options.response-format`, case `json-schema`)
  when `models.describe` lists `json-schema` among the model's `response-formats`,
  and otherwise renders it once, minified, in its instructions, never both.
  A provider that enforces a schema by constrained decoding (generating only text the schema allows)
  may not take every keyword, often not size and range limits such as `maxLength`, `maxItems`, or `minimum`.
  A model call whose schema the provider cannot enforce answers `invalid-options`, whatever its `on-unrepresentable`:
  neither the implementer nor the provider removes keywords from the schema.
  The harness decides what to do next: strip those keywords itself and call again,
  or fall back to the schema in its instructions.
  The implementer validates every outcome against the full schema either way.
- An implementer that serves a model **should** list `json-schema` in its `response-formats`
  only if a call that sets that format and offers tools can still answer with tool calls.
  A harness that cannot rely on that sends the format only on calls that offer no tools.
- When an outcome fails its schema, the implementer **should** keep the subagent's final answer
  in the subagent's session as recorded, neither removing it nor rolling it back,
  so a later `send` can ask the subagent to correct its last answer.
  This changes nothing the caller sees: `output-rejected` still never quotes the output,
  and under `structured-only` the reply stays withheld.
  The answer is the subagent's own output in its own session,
  so keeping it there discloses nothing new to the parent
  and makes a correction cheaper and more reliable than restating the request.

### 7.22 Attachments in both directions

- **From subagent to caller.** Copy stored attachments across the boundary and reissue them in the caller's session;
  they count toward `max-output-bytes` (7.21).
  A URL attachment in a subagent's outcome is never passed on as a URL,
  since the caller's model call would fetch it under the caller's egress:
  fetch it under the subagent's own reach, and reissue its content as a stored attachment,
  or, if the subagent's reach does not cover it, reject the outcome (`output-rejected`).
  Drop `opaque` reply parts, which no check can read,
  and pass citations as text only, never as a URL anything fetches on the caller's behalf.
- **From caller to subagent**, in a first run or `send`, at acceptance:
  check that each stored attachment id belongs to the caller's session (`invalid` otherwise),
  copy it into the subagent's session under a new id, and count it toward the message size cap (7.16).
  Fetch a URL attachment then, under the caller's reach, and pass its content;
  the subagent never gains egress for it.
  Keep the copies while the run waits (for admission or placement).
- A retry compares the attachment ids the caller sent, never the copies.

### 7.23 Cancelling at every phase

`cancel` and `end` set the cancelling mark first (9.1).
From then on the stop is durable: it completes even if the call that started it is dropped.
Each run records one terminal transition, and the first the store records wins:
an outcome released before the mark ends `done`; after it, the run ends `failed(cancelled)`.

| The run is | On `cancel` or `end` |
| --- | --- |
| waiting for admission (`blocked(admission)`) | fails `cancelled`; the subagent stays `pending` on `cancel` and ends on `end` |
| waiting for placement (`blocked(placement-delay)`) | fails `cancelled` and is never placed |
| working | cancelled cooperatively, then by force (9.2); fails `cancelled` |
| waiting on a tool approval (`blocked(tool-approval)`) for a call it holds | the held request is withdrawn; fails `cancelled` |
| not started because a request an earlier run left pending is undecided (`blocked(tool-approval)`) | fails `cancelled`; the request stays pending |
| holding its outcome for release (`blocked(outcome-release)`) | the release request is withdrawn and the outcome discarded; fails `cancelled` |

### 7.24 How the endings relate

The caller's view of a run it sent (`run-state`) and the subagent's own last run (`session-status.run-end`)
describe the same run from two sides.
Report them consistently:

| `run-state` | The subagent's `last-run` |
| --- | --- |
| `done` | `replied`, with the subagent's `finish` |
| `failed(cancelled)` | `cancelled` |
| `failed(output-rejected)` or `failed(withheld)` | `replied`: the subagent finished; the caller's check or a release decision kept the outcome back |
| `failed(cancelled)` while holding its outcome for release | `replied`: `run` had already returned |
| `failed(interrupted)` or `failed(revoked)` | `interrupted`: the implementer cut the run off before `run` returned its outcome, even if the journal holds a result the agent wrote |
| `failed(unresolved-tool-call)` | `failed`: the agent returned `run-error.unresolved-tool-call` for a call the implementer's records show without a completed result (13.31) |
| `failed(failed)` | `failed`: the agent returned any other `run-error` (its own `output-rejected` included) or trapped |
| `failed(not-admitted)` | unchanged: the run never started |
| `failed(expired)`, as `wait` answers | not an ending: the outcome aged out after the run ended as the other rows say |

## 8. Runs, leases and fencing

For implementers that place sessions across machines (1.1).

### 8.1 Every run holds a lease

Root runs, runs a parent starts, and runs a person starts by talking to a subagent
each hold a lease with a fencing generation.
Each counts against budgets and limits and is stopped by its ancestors' `cancel`.

### 8.2 The store decides expiry

Expiry is recommended 60 seconds after the last renewal.
The generation closes when the run ends or the lease expires;
the store then rejects any write, outcome or dispatch it mediates under that generation.
Whichever machine next reads the subagent reports the run `interrupted`;
no particular machine has to be alive.

### 8.3 Self-fencing

The running machine stops the run's instances (agent and tool components) and cancels calls in flight
once its monotonic clock shows the store's timeout minus a margin (recommended 15 seconds)
since it *sent* its last renewal that succeeded.
A late reply does not revive a fenced run.

### 8.4 Brokered calls

Model calls, credential-brokered egress, tool dispatch and writes through a host-managed store
carry the generation.
A broker on the run's machine admits them while that machine's fence has not fired;
a broker elsewhere checks the store and fails closed.

### 8.5 Re-placement delay

After expiry, the subagent's next run is accepted
but starts only after a delay counted from expiry
(at least the self-fence margin, recommended 30 seconds),
shown as `blocked(placement-delay)`.
The waiting run holds its concurrency place and counts as active time.

### 8.6 Journal completion

After a run that did not finish, once its generation is closed and before a new lease opens,
append the closing entries the run could not:
`agent.op-result.v1` with outcome `unresolved` for each tool op with no result,
then `agent.run-result.v1` with outcome `cancelled` or `failed` and why.
Nothing is replayed.
The subagent's `live` status keeps reporting that run's `last-run` as `interrupted`,
since these entries are the implementer's, not the run's own result.

### 8.7 What fencing does not stop

Effects already under way when the fence fires,
and a machine whose clock misbehaves (a paused virtual machine),
can overlap a new run, within the subagent's own reach.
Direct egress through a component's own grants cannot be fenced.

## 9. Stopping

### 9.1 Barrier

`cancel`, `end` and a person's stop first mark the whole subtree as cancelling.
After the mark and until the stop completes, no run acceptance in the subtree succeeds:

| Attempt during the stop | Answer |
| --- | --- |
| `spawn` from inside the subtree | `stopping` |
| `send` into the subtree, from inside or outside it | `stopping` |
| A run a person or trigger would start | not accepted |

A store with per-key compare-and-swap meets this with one per-tree record
that every acceptance already updates for its reservation.

### 9.2 Force

Cancel cooperatively.
After the grace period (recommended 15 seconds),
stop each remaining run's instances as for self-fencing (8.3), stop metering,
and refuse that run's lease renewals, telling the renewing machine to stop.
A machine the request cannot reach is stopped by its lease.

### 9.3 Completion

`cancel` and `end` resolve when every run in the subtree has ended or lost its lease:
within the grace period plus the lease timeout.
Effects already under way are not undone.

## 10. Budgets and limits

### 10.1 Subtree charging

A session's spend counts against it and every ancestor.
When a token budget or an active-time budget (`max-active-time`) is spent,
the broker refuses every further model call below it.
A run in progress there ends however its agent handles that refusal, usually `failed`:
the implementer never writes a `finish` for the agent.
The sessions below it are `halted(exhausted)` until the budget has room again,
naming `max-total-tokens` or `max-active-time`.
A subagent whose own budget is spent is halted the same way.

A token budget is spent while settled usage plus outstanding reservations is at or above it (10.5),
so reservations alone can spend it, and a reservation can give room back:
a call that settles below what it reserved, or one the broker never sent, releases the difference (10.3).
The halt lifts by itself, in the same step as that settlement and with no act by an operator,
as soon as settled usage plus reservations is below the budget again.
It lifts the same way when an operator or person raises the budget (10.13).
An active-time budget holds no reservations, so only raising it lifts its halt.
No interface in this version raises a subagent's own budget,
so a subagent halted on its own budget stays halted until the operator raises it or its parent ends the subagent.

The broker never queues a call against a budget.
A model call it refused stays refused, a run that ended on that refusal stays ended,
and neither resumes when the halt lifts: the agent, or whoever drives it, tries again,
and a `send` that answered `halted` is sent again.

### 10.2 A subagent's own `max-duration`

It is a lifetime, not a budget.
It is wall-clock time measured from admission (never while `pending`), idle or not,
and passing it ends the subagent as `ended(some(exhausted(max-duration)))`.
Active time is `max-active-time`'s to bound (10.1).
Its descendants end with it, as when any parent ends, and report `ended(some(parent-ended))`.
When an ancestor's budget is spent at the same time, ending wins over halting.

### 10.3 Metering

Token budgets bound accounted usage, and the accounting never undercounts.
Before each model call, the broker serving it reserves the prompt as the implementer counts it
plus the call's maximum output, which the implementer sets on the call whatever the guest asked.
It refuses the call when any budget on the path cannot cover the reservation,
and settles real usage afterwards.
A call whose output it cannot bound is refused.
A provider that reports no usage is charged the full reservation.
A broker may instead draw down an allowance it holds locally,
as long as the sum of allowances never exceeds a budget.
Spend is recorded outside the run's generation, so a fenced run's spend still counts.

### 10.4 Per-run limits within the budget

The `run-options` the implementer passes when it drives a subagent's run stay within the subagent's `spawn-budget`:
a run's `max-steps` never exceeds `max-steps-per-run`.

### 10.5 Remaining budgets

`session-tree.get-lineage` reports the caller's own figures exactly and its ancestors' coarsely.

**What a figure counts.** Each figure is a limit minus everything held against it, reservations included, and never below zero.
It is what the caller's subtree could still take, not what it has been billed.

| Figure | Limit | Held against it |
| --- | --- | --- |
| `tokens` | `max-total-tokens` | Settled usage, plus every outstanding reservation and every allowance a broker holds (10.3) |
| `active-time` | `max-active-time` | Active time in the caller's subtree (2.9) |
| `duration` | `max-duration` | Wall-clock time since admission |
| `runs` | `max-runs` | Runs accepted in the caller's own session |
| `spawns` | `max-spawns` | Subagents spawned in the caller's subtree, pending and ended ones included |
| `concurrent-runs` | `max-concurrent-runs` | Runs accepted and not yet ended in the caller's subtree, the caller's own run and runs waiting as `blocked` included |
| `live-subagents` | `max-live-subagents` | Subagents not yet ended in the caller's subtree, pending ones included |

A spawn or a run holds its place from the moment it is accepted (10.8), and a retry that returns an existing subagent or run holds nothing new.

Tokens, worked through: with a budget of 100, 20 settled, and one call in flight that reserved 50, `tokens` is 30,
the most another call could reserve.
When that call settles at 35, `tokens` is 45.
Had the provider reported no usage, the call is charged its full reservation and `tokens` stays 30.
Had the broker never sent the call, its reservation is released whole and `tokens` is 80.

**Exact** means computed from the store's state at the read, with no rounding and no delay.
A figure is a reading, not a reservation: a later spawn, run, or model call may still be refused.
`tokens`, `active-time`, `duration`, and `runs` are `none` where the caller's own budget sets no limit,
so `duration` is always `none` for a root;
`spawns`, `concurrent-runs`, and `live-subagents` are always set, since each resolves to a number (10.7, 10.11),
whether or not the caller holds `spawn`.

**Ancestors.** Each ancestor figure is the smallest such figure among the caller's ancestors, computed the same way and then coarsened
(`ancestor-duration` is `none` when no ancestor has a `max-duration`):
tokens and counts rounded down to a power of two (zero stays zero), time rounded down to a whole minute,
and each refreshed at most once a minute.
For a caller that is not the root, the count figures leave out the place each tree-wide limit keeps for the root (10.11).
A figure never says which ancestor it came from.
A root's ancestor figures repeat its own, coarse.
Coarse figures narrow what a subtree learns of its siblings' spending without closing it:
a change in an ancestor's figure still says that something below that ancestor spent.

### 10.6 `over-limit`

`over-limit` reports the configured limit, never a live count.

### 10.7 `max-spawns`

It limits spawning only.
Unset, it is a quarter of what is left of the tree's total, rounded down:
the tree's `max-spawns`, less the subagents already spawned in the tree with this one counted, divided by four.
It is computed once when the request is first checked and fixed in the snapshot.
A share of zero means the subagent may not spawn (10.12); the spawn that created it still succeeds.

### 10.8 Reservations

Every spawn and run acceptance reserves its place atomically.

### 10.9 Defaults

These are recommended values, an implementer's and an operator's to change.
None is a token budget for a root: that has no default, and a root that needs one and has none is refused (2.10).

| Setting | Default |
| --- | --- |
| Depth | 3 |
| Runs in progress per tree (a root's `max-concurrent-runs`, 2.10) | 20 (fail fast, never queue) |
| Live subagents per tree (a root's `max-live-subagents`) | 50 |
| Subagents spawned per tree (a root's `max-spawns`) | 500 |
| A root's `max-active-time` when neither its binding nor the operator sets it (2.10) | 24 hours |
| Tool components bound per agent workload | 16 |
| Approval lifetime (pending, undecided) | 24 hours |
| `max-spawns` when unset | a quarter of what is left of the tree's total, rounded down (10.7) |
| Pending approvals | 3 per caller, 3 per subagent subtree, 5 per tree |
| Refusal cooldown | 1 hour |
| Offered functions | 32 hosted frontier models, 20 unknown, 10 local models up to about 14B parameters |
| Rollout preparation | 2 minutes, then abandoned |
| Residency before set-aside | 3 runs |
| Lease timeout, self-fence margin, re-placement delay | 60 s, 15 s, 30 s |
| Cancel grace period | 15 s |
| Revocation bound (7.11) | 60 s |
| Detail strings returned to a caller (3.18) | 256 bytes |
| `watch-subagents` streams | 4 per caller |
| `session-status` watches | 4 per caller |
| Open `list-offers` streams | 4 per caller |
| Open `session-run` subscriptions | 16 per caller |
| Instructions, schema, message (7.16) | 64 KiB, 64 KiB, 256 KiB |
| `max-output-bytes` when unset | 256 KiB |
| Image size, pull time, pulls (3.9) | 256 MiB, 2 minutes, 10 per minute per caller |
| Grantor prompts (4.7) | 5 per hour per subagent subtree |
| Rollouts (6.4) | 10 per hour per session |
| Schema validation (7.21) | 100 ms of work per outcome |
| A subagent's `max-runs` and `max-duration` when unset | 100 runs; 24 hours |
| A subagent's `max-active-time` when unset | No limit of its own; its ancestors' still applies |
| A subagent subtree's `max-concurrent-runs` and `max-live-subagents` when unset (10.11) | half of the tree's, rounded down |

### 10.10 `max-runs`

It counts runs accepted in the subagent's own session, whoever starts them (its parent, a person, a trigger).
A retry that returns an existing run counts nothing.
A descendant's runs count under its own `max-runs`;
runs in progress are bounded per subagent subtree and across the tree (10.11).

When a session's own `max-runs` or `max-total-tokens` is spent,
it becomes `halted(exhausted(max-runs))` or `halted(exhausted(max-total-tokens))`,
and `send` to it answers `halted` until its budget has room again (10.1).

### 10.11 Shares of tree-wide limits

Runs in progress, live subagents, and subagents spawned are limited across the tree
by the root's `max-concurrent-runs`, `max-live-subagents`, and `max-spawns` (2.10),
so one subtree could otherwise take every place.

**The root's place.** Each of the three keeps one place for the root.
Of a limit L, runs in sessions other than the root hold at most L - 1 places,
and subagents spawned by sessions other than the root hold at most L - 1.
A request that would take the last place for anyone but the root answers `over-limit`.

**Default shares.** Each subagent's `spawn-budget` carries `max-concurrent-runs` and `max-live-subagents` for its subtree.
Unset, each is half of the tree's limit, rounded down,
computed once when the request is first checked and fixed in the snapshot, as `max-spawns` is (10.7).
Half of L rounded down is never more than L - 1, so a default share never reaches the root's place.
A share is a ceiling, not a reservation: every limit on a session's path applies, and the tightest refuses.

**Small limits.** With a tree limit of 1, a default share is zero and no place is left below the root:

- `max-concurrent-runs` of 1 lets the root's own run proceed and no subagent's.
  A root that delegates needs at least 2.
- `max-live-subagents` of 1 lets the root hold one live subagent, which may hold none of its own.

**A zero share.** A `max-live-subagents` or `max-spawns` share of zero means the subagent may not spawn (10.12).
A `max-concurrent-runs` share that resolves to zero by default refuses the spawn, `over-limit` with `concurrent-runs` and the tree's `max`,
because the subagent could never take a run; written as `0` in the request it is `invalid` (10.12).

Retention of ended subagents in listings (7.8) is counted per caller, not per tree.

### 10.12 Zero

The same rule holds for a `spawn-budget` in a spawn request and for a root's budget (2.10).

| Field | `0` |
| --- | --- |
| `max-spawns`, `max-live-subagents` | Accepted. The session may not spawn: `spawn` answers `over-limit` with `total-subagents` or `live-subagents` and `max` 0 |
| `max-runs`, `max-steps-per-run`, `max-total-tokens`, `max-active-time`, `max-duration`, `max-concurrent-runs` | Refused: the session could never take a run or make a model call. `invalid` in a spawn request; a refused root in a binding |

A zero token budget arises only by the exemption for a root granted no model alias (2.10), never from a written `0`.

### 10.13 Changing a live budget

A change to a root's budget (2.10) takes effect in one atomic step at the store:
every reservation and acceptance decided after it is checked against the new values, and none against a mixture of old and new.

**Lowering stops nothing.** What was accepted or reserved before the change stands.
No run is cancelled, no subagent is ended, no reservation is revoked, and no model call in flight is refused.
Only what is asked for afterwards meets the new value:

| Item | Under way when lowered | Afterwards |
| --- | --- | --- |
| `max-total-tokens` | Outstanding reservations settle as usual (10.3), so accounted spend may pass the new value by at most what was reserved before the change | While settled usage plus reservations is at or above the new value the budget is spent, as in 10.1: further model calls below are refused, and `remaining.tokens` is 0. If the reservations settle for less and the sum falls below the new value, the halt lifts by itself (10.1) |
| `max-active-time` | Active time so far stays counted | Once it reaches the new value the budget is spent, as in 10.1 |
| `max-concurrent-runs` | Runs accepted and not yet ended go on | No run is accepted while as many or more are in progress; the remaining figure is 0 |
| `max-live-subagents` | Subagents not yet ended stay | No spawn is accepted while as many or more are live |
| `max-spawns`, `max-runs` | The count so far stands | Nothing more is accepted once the count reaches the new value |
| `max-steps-per-run` | A run in progress keeps the limit it was accepted with | Runs accepted afterwards take the new value |

**Shares are not recomputed.** A share fixed in a subagent's snapshot (10.7, 10.11) keeps its number when the tree's limit is raised or lowered.
A lowered tree limit still binds below at once, because every limit on a session's path applies.

**Recovery.** Acceptances resume, with no restart, as soon as counts fall below the limit because work ended,
or the operator raises it.
Raising a spent token or time budget lifts `halted(exhausted)` below it, and spend so far stays counted.
A token budget that reservations alone had spent also recovers when they settle for less (10.1).
Either way nothing that was refused resumes; it is tried again (10.1).
To stop work under way, stop it (section 9); a budget change never does.

## 11. `session-tree`

### 11.1 Only below the caller

`list-subagents` and `watch-subagents` cover only subagents the caller's own component spawned
and their descendants, never the caller's ancestors, siblings or their subtrees.
`get-lineage` reports the caller's own place and the budget figures of 10.5.

### 11.2 Same records as `spawn`

Listings and watches return the same `session-info` records `spawn` does,
under the same rules (7.15, 7.8).

### 11.3 Open watches

Cap open `watch-subagents` streams per caller (10.9);
a call over the cap fails at once with `unavailable`.

### 11.4 Ending a watch

Take the snapshot and the subscription together, so no change between them is lost.
After `synced`, send changes in order; a slow reader may miss intermediate ones but always gets each session's latest record.
When the caller drops the stream, resolve the future `ok`.
When the watch cannot continue, end the stream and resolve the future
with what a fresh call would answer at that moment:
`disabled` when the caller lost the power, `unavailable` when the store failed.
`session-status.watch` follows the same rule with its own cases
(`denied` when access to the status is withdrawn, since that interface has no power to lose).
A new watch starts with a fresh snapshot.

## 12. Audit and traces

### 12.1 Audit

Record every admission (catalog, entry or grantor), refusal, removal, withdrawal,
set-aside, unbind, cancel, end and lease expiry,
each naming what it rested on.

### 12.2 Traces

Start each subagent run in the calling run's trace
(W3C `traceparent` only, never `tracestate` or baggage):
as a subagent span while the calling run is in progress, a linked span after.
Use the session id as the conversation id.

## 13. Conformance cases

Each case names the property it checks.

### 13.1 One approval, one subagent

Spawn a beyond-ceiling subagent: it is `pending`, with no instance.
Spawn the same name and request again: the same subagent, still one approval.
Grant it: `live`.
Spawn another name with the same request: a new approval.
Deny one: `ended(some(denied(_)))`, its waiting first run fails `not-admitted`, its place is freed,
and a matching request in the cooldown answers `denied`.

### 13.2 The parent and a subagent's own subagents gain nothing

After approving a subagent's tool component that the root lacks,
the parent's `load` of it waits on a grantor,
a second subagent using it waits too,
and the subagent's own subagent using it is `denied`.

### 13.3 Admission re-checks

While a subagent is pending, narrow the parent's grants, remove an entry it rests on,
change policy, or start a stop:
a later grant does not admit it, and its waiting run does not start.

### 13.4 Session ceiling

Approve a load.
Set it aside and load again: `offered` with no prompt.
Remove its entry (2.7): a matching load answers `denied` during the cooldown (4.6), and after it waits on a grantor.
Remove it during its rollout: the rollout is not published.
Rebind its volume or publish a new digest: it waits again.

### 13.5 Reach from imports

A tool component that imports no HTTP or socket interface but is granted allowed hosts:
the hosts are dropped before the ceiling check.
A component importing a capability nothing grants: `invalid`.
An interface grant naming `cosmonic:agent/spawn`: `invalid`.
A tool component that imports `wasi:cli/stdin`, `wasi:cli/types`, and the five `terminal-*` interfaces at WASI 0.3,
as Rust's standard library adds for `wasm32-wasip3`: admitted with no grant.
The same imports at WASI 0.2, with `wasi:io/error`, `poll`, and `streams` and without `types`: admitted with no grant.
Either way, a read of its stdin finds end of file with no bytes (in 0.3, the future resolves `ok`),
and each `get-terminal-*` returns `none`, even when the host's own standard streams are terminals (2.11).

### 13.6 Never beyond an ancestor

A subagent whose agent grants exceed the parent's: `denied`, with no prompt, whatever policy says.
A subagent whose agent grants name a secret: `invalid`.
Narrow the parent's grants while the subagent runs:
within the revocation bound its run ends `failed(revoked)`, its state is `halted(revoked)`, and the next `send` answers `halted`.
Remove a parent's entry a subagent's tool component rested on: the subagent loses it before its next call to it.

### 13.7 Names and retries

Send run `r1`, drop the reply, send `r1` again with the same message: one run.
With another message: `name-taken`.
Drop the handle, call `get-subagent` from a fresh instance: the same subagent, `watch-run` on `r1` follows it, and `wait` on `r1` returns its outcome.
Spawn a name again with the same request but a JSON schema whose keys are reordered: `name-taken`.
Withdraw the caller's `spawn` power, then retry: `disabled`, not the existing subagent.

### 13.8 State, not notices

Start runs in three subagents and end the caller's run.
The next run's `list-subagents` shows each subagent's `last-sent-run` with its state.

### 13.9 Subtree stop

Cancel a subagent whose agent ignores cancellation:
after the grace period its instances stop, metering stops, renewals are refused, and `cancel` resolves.
During the stop, a `send` into the subtree and a spawn from inside both answer `stopping`.
Cancel a run in each blocked phase: each fails `cancelled`, a pending subagent stays pending,
and a run whose outcome was released before the mark stays `done`.
Drop the `cancel` call right after it starts: the stop still completes.

### 13.10 Lost machine

Cut off a subagent's machine mid-run:
within the lease timeout its `last-sent-run` is `failed(interrupted)` and its `live` status shows `last-run` ended `interrupted`;
a later write from that machine is rejected;
the next run shows `blocked(placement-delay)`;
the journal ends the interrupted run with `unresolved` op results.

### 13.11 Budgets

Spend in a subagent's own subagent counts against its parent and root.
Spend a root's tokens: further model calls below are refused and subagents are `halted(exhausted(max-total-tokens))`.
Spend a subagent's own `max-runs`: it is `halted(exhausted(max-runs))` and `send` answers `halted`.
Spend a subagent's own `max-active-time`: it and its subagents are `halted(exhausted(max-active-time))`, `send` answers `halted`, and none is ended.
Let a subagent's own `max-duration` pass while it is idle: it ends `ended(some(exhausted(max-duration)))` and its subagents end `ended(some(parent-ended))`.
Give one subagent `spawn` and have its subtree start runs until refused: the root can still start a run and spawn a subagent.
A sibling's `get-lineage` shows only coarse ancestor figures.
A provider that reports no usage is charged the full reservation.

### 13.12 Structured only

A subagent that writes text in its reply, finish reason and model name:
the caller sees only the structured value and the implementer's own fields,
in the outcome and in the `finish` of the subagent's `live` status.
A subagent whose provider refuses: the outcome finishes `refusal` with no structured value and no reply, not `output-rejected`.

### 13.13 Sessions apart

The same component in two sessions on a host that shares workloads: `disabled`.
Two sibling components: neither sees the other's subagents.

### 13.14 Same-run loading

`load` returns `offered` and the tool is callable in the same run,
or returns `next-run` and the tools are in the next run's `tools.list`.
A hung rollout answers `unavailable` after the deadline and the tool component shows `failed`.

### 13.15 Handles

End a subagent through its handle: the handle is consumed and the subagent ends.
Crash a caller holding handles: the subagents are unaffected and reachable by name.
Pass a handle to another component: each method answers as 7.17 says, and the subagent is untouched.

### 13.16 No subagent-chosen text upward

A subagent with `spawn` names its own runs and subagents with arbitrary text:
the grandparent's `list-subagents` with `descendants` shows no names,
no run ids in a `live` status (`activity.running` and `last-run.run` are `none`),
and pending states with ids only.
A subagent whose run finishes `other` with text shows an empty string there at every depth.
A subagent given no `spawn` lists no sessions, and no subagent's listing shows its parent or siblings.
A subagent spawned with a `structured-only` shape whose schema allows only a boolean
calls a tool the workload declared, with a call id that holds an arbitrary marker string, abandons the call,
and fails its run `unresolved-tool-call`:
the parent's `failed(unresolved-tool-call)` carries the tool's advertised name, the kind, and the implementer's own detail,
and the marker appears nowhere the parent can read, through `wait`, `watch-run`, or `last-sent-run`.
A subagent loads a tool component whose tool name is a marker string, calls that tool, abandons the call,
and fails its run `unresolved-tool-call`:
the parent's `failed(unresolved-tool-call)` has `name` `none`, and the marker appears nowhere the parent can read.

### 13.17 Disabled powers

On a host that shares workloads between sessions, every function answers `disabled`.
An implementer that cannot tell which one session a call belongs to answers `disabled` too.

### 13.18 Each adapter needs its power

In a session whose agent holds discovery but not loading:
the model is offered `find_tools` but not `load_tools`,
and a call to `load_tools` by name answers `unknown-tool`.
The reverse holds for loading without discovery.

### 13.19 Attachments into a subagent

Send a subagent a stored attachment from the caller's session: the subagent receives a copy under its own id.
Send one from another session: `invalid`.
Send a URL the caller may reach and the subagent may not: the subagent receives the content, and no egress.
Have a subagent with no egress return a URL attachment: the outcome is rejected, and nothing fetches the URL under the caller's egress.

### 13.20 Watches end with a reason

Open watches up to the cap: the next call fails at once with `unavailable`.
Withdraw the caller's power while a watch is open: the stream ends and the future resolves `disabled`.

### 13.21 Tool component states

Load a tool component that can serve only the next run, set it aside, and load it again before that run:
it is `next-run`, not `offered`.
Unbind a set-aside one at the cap and load it again: `loading`, then `offered`, with no prompt.
Load one approved for one function, set it aside, and load it again for every function: it asks again.

### 13.22 Losing the power to spawn

Withdraw `spawn` from a caller with a pending subagent and a running one:
the pending subagent ends `ended(some(revoked))`, and the running one stops and is `halted(revoked)`.

### 13.23 Admission subjects

Name, in a custom spec, the digest of a catalog entry policy hides from the caller: it waits on a grantor, as any other digest.
Have policy refuse a tool component inside the ceiling: `denied`.

### 13.24 Schema mismatches

Spawn a subagent with `structured-only` whose harness returns an answer that is not JSON, with no structured value:
the run fails `output-rejected`, whose detail quotes nothing of the answer,
and the subagent's `live` status shows its `last-run` as `replied`.
Have its harness instead end the run with `run-error.output-rejected`: the run fails `failed`.

### 13.25 A root's budget

Deploy a root granted a model alias with no `root-budget-max-total-tokens` on a host with no operator default for it:
the root is refused before any of its components runs, and the refusal names the key.
Add a model binding with `max-tokens` set: it is still refused.
Set an operator default for tokens and deploy the same root: it runs with that budget.
Deploy a root granted no model alias with no token budget: it runs, and `get-lineage` reports zero tokens remaining.
Set `root-budget-max-total-tokens` to each of `2e6`, `2_000_000`, `2M`, `0`, `-1`, `+5`, `05`, ` 5`, and `18446744073709551616`,
and `root-budget-max-active-time` to each of `86400`, `1h30m`, `1.5h`, `1d`, `24H`, `PT24H`, `24 h`, and `0s`:
each is refused, naming the key, and none runs with a default instead.
Set `root-budget-max-runs`, `root-budget-max-steps-per-run`, or `root-budget-max-concurrent-runs` to `0`: refused.
Set `root-budget-max-spawns` to `0`: the root runs, and its first `spawn` answers `over-limit` with `total-subagents` and `max` 0.
Send a spawn request with `max-spawns` 0: the subagent is admitted and cannot spawn; with `max-runs` 0: `invalid`.
Set `root-budget-max-token`: refused as an unknown key. Set `root-budget-max-duration`: refused as an unknown key, since a root has no `max-duration`.
Set a value equal to the operator's maximum: accepted. One above it: refused, not lowered.
Set `root-budget-max-total-tokens` to N: before any spend the root's `get-lineage` reports exactly N tokens remaining,
and calls by the root and by a subagent on a different model alias together are refused once N cannot cover the next reservation.
Set `root-budget-max-spawns` to `2`: the third spawn in the tree answers `over-limit` with `total-subagents` and `max` 2.
Send a spawn request whose grant config values carry `root-budget-max-total-tokens`: `invalid`, and the root's budget is unchanged.
Deploy one manifest that sets all seven keys on two conforming hosts: both resolve the same budget.

### 13.26 Active time

With `root-budget-max-active-time` of `2m`, run two subagents whose one-minute runs overlap entirely: one minute is consumed, not two.
Leave the tree with no run in progress for an hour: nothing is consumed.
Spawn a subagent that waits on a grantor, with its first run `blocked(admission)` and no other run in progress, for ten minutes: nothing is consumed.
After two minutes in which some run was in progress, model calls below the root are refused and subagents are `halted(exhausted(max-active-time))`.

### 13.27 Remaining figures

With a token budget of 100, 20 settled, and a call in flight that reserved 50: the root's `remaining.tokens` is 30.
Settle that call at 35: 45. Instead have the provider report no usage: 30. Instead have the broker never send it: 80.
With `max-spawns` 10, spawn three subagents, one still pending, and end one: `remaining.spawns` is 7.
With `max-concurrent-runs` 4, the root reads its lineage from inside a run while one subagent run is in progress and another waits `blocked(admission)`:
`remaining.concurrent-runs` is 1.
With `max-live-subagents` 5 and two subagents not yet ended, one of them pending: `remaining.live-subagents` is 3.
A subagent's lineage reports its own three figures exactly and the ancestor figures as powers of two or zero,
unchanged for a minute while a sibling spawns and runs.
A retry of an accepted spawn changes no figure.

### 13.28 Lowering a live budget

With 60 tokens settled and a call in flight that reserved 30, lower `max-total-tokens` from 200 to 50:
the call in flight completes and is charged, no run is cancelled, the next model call below the root is refused,
and `remaining.tokens` is 0.
Raise it to 300: calls are served again, and `remaining.tokens` counts the earlier spend.
With three runs in progress, lower `max-concurrent-runs` from 4 to 2: all three go on,
and a new run answers `over-limit` with `max` 2 for as long as two or more are in progress.
With three live subagents, lower `max-live-subagents` to 1: none is ended, and a spawn answers `over-limit` until none is live.
With a root run that has made five model calls, lower `max-steps-per-run` to 2: that run keeps its earlier limit, and the next run takes 2.
With 20 tokens settled and a call in flight that reserved 60, lower `max-total-tokens` from 200 to 80:
`remaining.tokens` is 0, a second model call is refused, and subagents are `halted(exhausted(max-total-tokens))`.
The call in flight settles at 20: with no act by an operator, `remaining.tokens` is 40, the subagents are `live`, and `send` is accepted.
The refused call is not replayed and the run that ended on it stays ended; the same call made again is served.
Change two items at once while spawns are being accepted: every acceptance sees both old values or both new ones.
Submit a malformed new value: it is refused, and the old budget stays in force.

### 13.29 Small limits

With `root-budget-max-concurrent-runs` of `1`: the root's run proceeds, and a spawn with an unset `max-concurrent-runs` answers `over-limit` with `concurrent-runs` and `max` 1.
With `2` or `3`: a subagent's default share is 1. With `20`: 10.
With `root-budget-max-live-subagents` of `1`: the root spawns one subagent, and that subagent's own spawn answers `over-limit` with `live-subagents`.
With `root-budget-max-spawns` of `6`: the first subagent's default `max-spawns` is 1 (five left, quartered, rounded down),
and with `3` it is 0 and that subagent may not spawn.
Have sessions below the root fill every place they can under each tree-wide limit: the root can still start a run and spawn a subagent.

### 13.30 Zero in a budget

Send a spawn request with `max-runs` 0: `invalid`.
With `max-steps-per-run` 0: `invalid`.
With `max-total-tokens` 0: `invalid`.
With `max-active-time` 0: `invalid`.
With `max-duration` 0: `invalid`.
With `max-concurrent-runs` 0: `invalid`.
None of the six creates a subagent or takes its name.
With `max-spawns` 0, or with `max-live-subagents` 0: the subagent is admitted and runs,
and its own `spawn` answers `over-limit` with `total-subagents` or `live-subagents` and `max` 0.
In a root's binding, `0` for `root-budget-max-runs`, `root-budget-max-steps-per-run`, `root-budget-max-total-tokens`,
or `root-budget-max-concurrent-runs`, and `0s` for `root-budget-max-active-time`, each refuses the root;
`0` for `root-budget-max-spawns` or `root-budget-max-live-subagents` is accepted.

### 13.31 Unresolved tool calls in a subagent

A subagent's harness returns `run-error.unresolved-tool-call` naming a call
the implementer's records show completed: the parent gets `failed(failed)`.
Naming a call the implementer answered `outcome-unknown(timed-out)`:
the parent gets `failed(unresolved-tool-call)` with kind `timed-out`,
and the name and detail come from the implementer's records.
Naming a call still running when the run ended: kind `unanswered`.
In each case the subagent's own `last-run` ends `failed`.

## 14. Notes on particular runtimes (not normative)

These show how one runtime meets the requirements above. They require nothing,
and are the one place these documents name a product.

### 14.1 Session id on wash-runtime

On wash-runtime 2.12, a host plugin gets the caller's workload and its per-workload bind configuration.
It reads the session id from that configuration, and answers `disabled` if there is not exactly one (3.1).

### 14.2 Handles proxied across stores

On a runtime where a resource served by a component host plugin is proxied into the caller's store,
a caller that crashes holding a handle leaves the plugin's side registered until the plugin restarts.
wash-runtime documents this in `crates/wash-runtime/src/engine/store/resource_bridge.rs`,
module documentation, section "Known limitations", item "Caller crash leaks reals" (wasmCloud/wasmCloud main).
A native host plugin, whose resources live in the caller's own store, has no such leak (7.19).
