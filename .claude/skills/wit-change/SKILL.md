---
name: wit-change
description: Change a WIT package in this repository (anything under wit/, such as cosmonic:agent) - adding, changing or removing an interface, type, function or world, or releasing a new package version. Covers which version to bump, the files that carry the version, and the checks to run. Use before editing any .wit file here.
---

# Changing a WIT package

The rules are in [`wit/cosmonic-agent/README.md`](../../../wit/cosmonic-agent/README.md#versioning). Read that section first; this is the procedure.

## 1. Decide the version

- **Breaking** bumps the minor version (0.4.x to 0.5.0). Any change to the shape of a stable (`@since`) type is breaking: a new variant case, a new record field, an enum turned into a variant, a new function on an interface a guest exports.
- **Additive** bumps the patch version: new interfaces, new functions on interfaces only the host serves. New stable items carry `@since` with the new version.
- **Unstable** items (`@unstable(feature = ...)`) may change shape in a patch release.
- A published version never changes. A merge to main that bumps the version publishes it, and CI fails a change to `wit/` that does not bump it.

If the change is breaking and you were not asked for a breaking release, stop and ask.

## 2. Make the change

- Every `.wit` file in the package declares the same `package ...@<version>;`. Change them all.
- The version also appears in the docs under `wit/<package>/docs/` and, for `cosmonic:agent`, in `.github/scripts/wit/tool-documentation.mjs` (`VERSION`), the vectors in `tool-documentation.test.mjs`, and the fixtures beside them. Rebuild the fixtures with `make.sh` in `.github/scripts/wit/fixtures/tool-documentation/` and commit what it writes.
- A variant that can grow ends in an `other` case. See "Catch-all cases" in the README for what it carries.
- Update the doc comments and the README so they describe the package as it now is.

## 3. Do not write migration information

Do not create or extend a migration guide (`docs/migrating-to-*.md`), add a "Migrating" or "Upgrading" section anywhere, or write consumer upgrade steps in a commit or pull request, unless the person you are working for explicitly asked for it. A breaking change is not such a request. Say in one line of the pull request that the change is breaking and what broke. If you think a guide is needed, say so in your report.

## 4. Check

```shell
node --test .github/scripts/wit/*.test.mjs
node .github/scripts/wit/build.mjs wit/cosmonic-agent agent <feature-set> ...
```

`build.mjs` needs `wash` and `wasm-tools`, at the versions pinned in `.github/workflows/wit.yml`. Pass the feature sets listed there for the package, and update that list when a feature or its prerequisites change.
