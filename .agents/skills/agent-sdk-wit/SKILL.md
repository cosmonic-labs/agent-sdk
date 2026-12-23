---
name: agent-sdk-wit
description: Changing a WIT package in the Cosmonic Agent SDK (anything under wit/, such as cosmonic:agent), covering which version a change bumps, the files that carry the version, catch-all cases, and the checks to run. Use before adding, changing, or removing an interface, type, function, or world in a .wit file, or releasing a new package version.
---

# WIT package changes

Read only the sections relevant to the current task.
The rules are in the [package README](../../../wit/cosmonic-agent/README.md#versioning); this is the procedure.
For interface design itself, load the published
[wit-interface-design](https://github.com/cosmonic-labs/skills/tree/main/wit-interface-design) skill if your harness supports it.

## Deciding the version

- A breaking change bumps the minor version (0.4.x to 0.5.0).
  Any change to the shape of a stable (`@since`) type is breaking:
  a new variant case, a new record field, an enum turned into a variant,
  or a new function on an interface a guest exports.
- An additive change bumps the patch version:
  new interfaces, and new functions on interfaces only the host serves.
  New stable items carry `@since` with the new version.
- Unstable items (`@unstable(feature = ...)`) may change shape in a patch release.
- A published version never changes.
  A merge to `main` that bumps the version publishes it,
  and CI fails a change under `wit/` that does not bump it.

If the change is breaking and you were not asked for a breaking release, stop and ask.

## Making the change

- Every `.wit` file in a package declares the same `package ...@<version>;`. Change them all.
- The version also appears in the docs under `wit/<package>/docs/`.
- For `cosmonic:agent` it also appears in `.github/scripts/wit/tool-documentation.mjs` (`VERSION`),
  the vectors in `tool-documentation.test.mjs`, and the fixtures beside them.
  See [Fixtures](#fixtures).
- Update the [`cosmonic-agent-sdk` skill](../../../skills/cosmonic-agent-sdk/SKILL.md) in the same PR:
  `cosmonic-agent-version` in its frontmatter, every `@<version>` it names,
  and any guidance the change makes wrong. It describes exactly one version.
- A variant that can grow ends in an `other` case.
  See [Catch-all cases](../../../wit/cosmonic-agent/README.md#catch-all-cases) for what it carries.
- Do not add a migration guide or upgrade notes for the change;
  see [Contribution conventions](../agent-sdk-contribution/SKILL.md#migration-information).

## Fixtures

The tool-documentation tests read committed fixtures in `.github/scripts/wit/fixtures/tool-documentation/`.
Rebuild them with `make.sh` in that directory, at the tool versions it checks for, and commit what it writes.

## Checks

```shell
node --test .github/scripts/wit/*.test.mjs
node .github/scripts/wit/build.mjs wit/cosmonic-agent agent <feature-set> ...
```

`build.mjs` needs `wash` and `wasm-tools`, at the versions pinned in `.github/workflows/wit.yml`.
Pass the feature sets listed there for the package,
and update that list when a feature or its prerequisites change.
