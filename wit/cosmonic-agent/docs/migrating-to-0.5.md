# Migrating to cosmonic:agent 0.5

0.5.0 is a breaking release with one change to the stable types: `effort`
in `inference-types` is a variant instead of an enum, so it can carry a level
a model or provider has under its own name. Update imports from
`cosmonic:agent@0.4.x` to the latest 0.5.x release. The published 0.4
artifacts remain unchanged.

- Match `effort` as a variant. The six levels (`minimal`, `low`, `medium`,
  `high`, `xhigh`, `maximum`) keep their names, and `other(string)` carries a
  level this list lacks under the name the model or provider gives it, such
  as `pro`. Generated bindings change with it: in Rust, `Effort` is no longer
  `Copy`.
- A provider that does not know the name in `other` reports
  `option-ignored(effort)`, as for any effort it cannot map, or refuses when
  `on-unrepresentable` is `refuse`.
- `chat-options.effort` and `run-options.effort` (unstable, `agent-run`) both
  take the new type; an agent still passes the run's effort on unchanged.
- `inference-types` and `effort` carry `@since(version = 0.5.0)`. Everything
  else keeps the version that introduced its current shape.
- The error variants released in 0.4 keep `other(string)` in 0.5.0.
