# Session authorship: specification

Typed authorship in `session` identifies the writer of entries and state.
The WIT comments are the contract.
[CONFORMANCE.md](CONFORMANCE.md) states what hosts and agents must do.

## 1. The host stamps the writer

`entry.author` and `state.author` use the same `author` variant.
`host(host-origin)` records a host action. `component(string)` records the
stable component identity from the host's authenticated binding.
`unknown` means the host has no trusted record of the writer.
`other(string)` follows the package's catch-all convention. Its payload is
a nonempty kebab-case category name, and readers treat it as unknown.

The host determines authorship from its own action or the authenticated
caller. It never infers it from entry kinds, JSON roles, payload text,
component names, or claims inside saved state. Neither `new-entry` nor
`commit` takes an author. A component cannot claim any `host` case.

The host stamps `host` only for writes it decided to make under its own
authorization. It never copies a component-supplied kind or payload unchanged
into a host-authored entry. If it carries component content, the entry kind's
format must mark that content as such.

Host origins are source categories. `person` is an action the host
authenticated as a person's action. `schedule` is a scheduled action the host
starts. `system` is the host's own orchestration. `other(name)` names an
origin this version does not name. Readers treat it as a host action of
unknown origin. Origins carry no personal identity or schedule identifier.
A driver is whatever calls `run`. That role gives it no host authorship.

Authorship describes who performed the write. An agent that journals a
person's message writes as `component(identity)`, as it does when recording
model output, tool output, or a subagent's reply. Quoting or copying content
never transfers the original source's authorship.

## 2. Only the agent holds the session interface

Hosts must grant `session` only to the session's agent component.
They must not grant it to a tool, a tool provider, or a driver component.
This applies to reads, writes, following entries, and clearing the session.
A driver uses the agent's `run` and optional `compact` exports.
A subagent gets its own session, never its parent's session grant.

The host must provide authorized drivers a way to recover a duplicate run
or compaction through host-mediated history access. The host authenticates
the driver and scopes access to the session it may drive. It returns the
recorded result for that operation id, or says the operation is still in
progress or was cut off. If the history was cleared or expired, it reports
that the result is unavailable. A driver never treats `duplicate` as success
or retries under a fresh id to recover a lost result. This host service is
outside `session`; it grants no journal writes, state access, or clear.
A host that is itself the driver may read its store directly.

Host writes use a host-internal path. That path can record host actions
without exposing a way for a component to choose host authorship.
These rules do not prescribe a storage engine or host architecture.

## 3. Host authorship for control entries

Agents must act on control entries only when authored by `host` and when
they understand the entry kind. A control entry asks the agent to change
its behavior, such as stopping work or changing its configuration.
This package defines no control entry kinds or payload schemas.
Replaying the agent's own `agent.step.v1` into context is not a control.
A control entry is a request. The host enforces permissions at its own gates,
since the agent can clear the journal, including host-authored entries.

Kinds with the exact, case-sensitive prefix `host.` are reserved for
host-authored entries. This package owns names under `host.*`. A host's own
kinds must use `host.<host-name>.*`, with a segment identifying that host.
A component commit containing a reserved kind fails with `invalid-argument`
and writes nothing, including no state.
Readers still check authorship. A kind alone is not evidence of its source,
including in retained or imported history.

Component-authored entries and unknown authors never serve as controls.
The `agent.*` journal conventions remain agent reports. A `user` role inside
one does not change that. Host authorship is a necessary check for controls,
not an approval or a claim that the payload is safe. Readers still apply
the entry kind's rules and ignore kinds they do not understand.

## 4. State remembers its own writer

The host stamps `state.author` in the same atomic write as `value`, `version`,
and `through`. All entries and any state written by one commit get the same
author. A state-only write gets a new stamp too.

Entry-only commits leave the saved state's author unchanged. A failed
condition, a rejected write, an empty commit, and a retained duplicate
change no author. `current` and a `stale` result return the stored author.
`read` and `follow` preserve each entry's original author. Readers never
derive the state writer from the latest journal entry.

Clearing the session removes its state and entries, including their stamps.
It does not change the existing rules for versions or sequence numbers.
An author identifies the writer, not the state format. Readers still parse
opaque state defensively.

Commit ids are scoped to the session and writer. Each authenticated component
identity has its own namespace. Host writes share a separate namespace across
all host origins. A component cannot pre-empt a host commit id. A retained
duplicate from the same writer returns the original result without writing.
Hosts retain at least the most recent 1024 ids per writer.

## 5. Existing records

A host may migrate a retained string author to `component(identity)` when
trusted records establish that identity. It may use a `host` case only when
trusted records establish a host action and its origin. It must not infer
the state writer from the last entry or promote a string such as `host`.
Use `unknown` for a retained entry or state whose author cannot be
established. Such entries carry no control authority.
