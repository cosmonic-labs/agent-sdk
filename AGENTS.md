# Working in this repository

Guidance for coding agents contributing to the Cosmonic Agent SDK.
The [README](README.md) says what each directory holds.

## No migration information unless asked

Do not write migration information between versions unless the person you are working for explicitly asks for it.
A request to make a change, even a breaking one, is not a request for migration information.

This covers every form it takes:

- a new migration guide, such as `docs/migrating-to-<version>.md`
- additions to an existing one, such as `wit/cosmonic-agent/docs/migrating-to-0.4.md`
- "Migrating", "Upgrading" or "What changed since" sections in a README, guide or doc comment
- before-and-after instructions for consumers in a commit message or pull request body

Make the change, bump the version the change calls for, and keep the docs describing the current state of the code.
In a pull request, say that a change is breaking and what broke, in a line. Stop there.
If you think migration information is needed, say so in your report and leave the writing to the person.

## Changing a WIT package

Use the `wit-change` skill in [`.claude/skills/wit-change`](.claude/skills/wit-change/SKILL.md) for any change under `wit/`.
The versioning rules are in [`wit/cosmonic-agent/README.md`](wit/cosmonic-agent/README.md#versioning).
