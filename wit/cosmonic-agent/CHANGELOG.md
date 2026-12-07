# Changelog

What each release of `cosmonic:agent` changed, newest first, starting at 0.4.6.
For 0.4.0 to 0.4.5, see [docs/migrating-to-0.4.md](docs/migrating-to-0.4.md) and the git history of this directory.
Unstable items can change in any patch release ([Versioning](README.md#versioning)).

## 0.4.6

A patch release. No stable type changes.

### Added

- `peers` (unstable, behind the new `agent-swarm` feature, which needs `agent-spawn` and the three features it needs):
  a mailbox for each session that holds the power, served by the implementer.
  `list-peers`, `send`, `forward`, and `receive` exchange plain-text messages between a parent,
  its subagents, and those subagents's siblings.
  The implementer stamps the sender, forwards by reference to a received message so the original sender cannot be forged,
  bounds each mailbox (64 unread by default, never more than 256) and each body (4 KiB by default, never more than 16 KiB),
  never lets `send` wait, and redelivers until the reader's cursor passes a message.
  No message carries authority.
  See [docs/peers](docs/peers/README.md) and [its conformance requirements](docs/peers/CONFORMANCE.md).
- Four reserved model-facing tool names a host offers as adapters over `peers`:
  `list_peers`, `send_to_peer`, `forward_to_peer`, and `receive_from_peers`.

### Changed

- `spawn.agent-power` (unstable, `agent-spawn`) gains the case `peers`, before `other`.
  This is a breaking change for components compiled against the unstable `agent-spawn` types in 0.4.5.
  A request that names `peers` with a `structured-only` output is `invalid`,
  and an implementer that does not serve `peers` answers `invalid` to the power.
- `spawn` (unstable, `agent-spawn`) renames the `child-session` resource to `subagent`,
  `get-child` to `get-subagent`, and `child-error` to `subagent-error`.
  Nothing else about them changes, and the caller's side of the relationship is still `parent`.
  A breaking change for components compiled against 0.4.5; there is no alias for the old names.
- "Subagent" replaces "child" everywhere, in names and in prose, with `parent` still the other side.
  In `session-tree`: `list-children` is `list-subagents`, `watch-children` is `watch-subagents`,
  `child-query` is `subagent-query`, and `child-event` is `subagent-event`.
  In `spawn`: `spawn-budget.max-live-children` is `max-live-subagents`, and `spawn-limit`'s `live-children` and `total-children`
  are `live-subagents` and `total-subagents`.
  In `peers`: `peer.child` is `peer.subagent`, and the model-facing adapters write it `subagent:<name>`.
  Breaking for components compiled against the unstable types in 0.4.5; no aliases.
