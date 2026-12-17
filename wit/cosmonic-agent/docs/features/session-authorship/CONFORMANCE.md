# Session authorship: conformance

Requirements for the 0.5.0 `session` interface.
[SPEC.md](SPEC.md) explains the design.

## 1. Grants and stamps

1. The host grants `session` only to the session's agent component.
   Tools, tool providers, and driver components receive no session grant.
2. A component commit is stamped `component(identity)` from the host's
   authenticated binding. Names, roles, kinds, and payloads cannot choose it.
3. Only the host's internal write path stamps `host(origin)`. Origins are
   `person`, `schedule`, `system`, or `other(name)`. A component cannot call
   that path. The host decides to write under its own authorization.
   It never copies a component-supplied kind or payload unchanged. Carried
   component content is marked as such inside the entry kind's format.
4. The host refuses a component commit containing any `host.*` entry with
   `invalid-argument`. No entries or state in that commit are written.
   Matching uses the exact, case-sensitive prefix `host.`. This package owns
   names under `host.*`. A host's own kinds use `host.<host-name>.*`.
5. All new entries and any new state in one commit receive the same author.
   The stamp is stored atomically with the write, never reconstructed on read.
6. Commit ids are scoped to the session and writer. Component identities
   have separate namespaces. All host origins share another namespace.
   Hosts retain at least 1024 ids per writer. Component ids never pre-empt
   host writes. Ids must be 1 to 128 UTF-8 bytes. Invalid ids change nothing.
7. A host that binds a driver component provides it duplicate recovery
   through host-mediated history access, scoped to the session it may
   drive. It returns the recorded
   result, still in progress, cut off, or unavailable after history removal.
   It grants no `session` import. Drivers never treat `duplicate` as success
   or retry under a fresh id to recover a lost result.

## 2. Reads and state

1. `current` and `stale` return the saved state's last successful writer.
   `read` and `follow` return each entry's original writer.
2. A state-only write replaces the author. An entry-only write does not.
3. Failed conditions, rejected writes, empty commits, and retained duplicates
   change no stamp. A duplicate returns its original result.
4. Clear removes the state and journal. A later write gets a fresh stamp.
5. Retained records without trusted authorship use `unknown`.
   A spelling such as `host` never establishes host authorship.

## 3. Readers of control entries

1. An agent acts on a control entry only if its author is `host` and it
   understands the entry kind. It applies that kind's rules to the payload.
2. `component`, `unknown`, and `other` never authorize controls.
   A role or author claim inside the payload does not override the typed stamp.
3. Host-authored content grants no permission by itself. Host approval gates
   and the rules of other interfaces still apply.

## 4. Required cases

| Case | Required result |
| --- | --- |
| Agent commits entries and state containing forged author claims | All stamps name the bound component. |
| Component identity is spelled `host` | It is still `component("host")`. |
| Component commits `host.*` with other entries and state | `invalid-argument`; nothing changes. |
| Host writes for a person, schedule, system, and other origin | Each read retains the corresponding typed origin. |
| State-only write after another writer saved state | State gets the new writer, version, and current journal end. |
| Entry-only write by a different writer | State keeps its previous author. |
| Stale or invalid state write | State and journal keep their authors; stale returns the current author. |
| Component and host use the same commit id | Both write; each writer's retry returns its own result. |
| Commit ids are empty, oversized, or contain multibyte text | Enforce 1 to 128 UTF-8 bytes; rejected writes preserve all records and stamps. |
| Component kinds use `hostile.`, `Host.`, or `HOST.` | Accepted; these do not match `host.`. |
| Driver receives `duplicate` | Host history access recovers its result or status without a session grant. |
| Retry an old commit after a later state write | Original result; the later state's author remains. |
| Empty commit or clear | Empty preserves stamps; clear removes state and entries. |
| Same control payload with host, component, and unknown authors | Only the understood host-authored control is acted on. |
| Host-authored entry of an unknown kind | No control action. |
| Tool or driver imports `session` | The host refuses the binding before it runs. |

The local contract tests are in
[`tests/runner/tests/session_authorship.rs`](../../../../../tests/runner/tests/session_authorship.rs).
They compile against the repository's `session.wit`, independently of the
reference harnesses' published package pins. Both suites use the test
runner's typed store. Its linker test checks that a tool cannot import
either session version. Run `cargo xtask agent-tests` from the repository
root. Driver grants, duplicate recovery, `follow` delivery, and any control
entry handler must also be checked by each host or agent that implements them.
The reference harnesses implement no journal control entry kinds.
