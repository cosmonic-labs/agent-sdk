---
name: agent-sdk-contribution
description: Cosmonic Agent SDK commit, pull request, and documentation conventions, covering the rule against writing migration information between versions, how to state a breaking change, and what docs describe. Use when writing a commit message, preparing or reviewing a pull request, or editing Markdown docs such as README.md or files under docs/.
---

# Contribution conventions

Read only the sections relevant to the current task.
These conventions describe how to prepare a contribution; they do not authorize creating a PR or publishing changes.

## Migration information

Do not write migration information between versions unless the person you are working for explicitly asks for it.
A request to make a change, even a breaking one, is not such a request.

This covers every form it takes:

- A new migration guide, such as `docs/migrating-to-<version>.md`.
- Additions to an existing one, such as `wit/cosmonic-agent/docs/migrating-to-0.4.md`.
- "Migrating", "Upgrading", or "What changed since" sections in a README, guide, or doc comment.
- Before-and-after or upgrade steps for consumers in a commit message or PR body.

If you think migration information is needed, say so in your report and leave the writing to the person.

## Commits and pull requests

- Mark a breaking change with `!` in the title, for example `feat(wit)!: make effort a variant`.
- Say in one line what broke. Stop there; see [Migration information](#migration-information).
- Keep the PR body succinct: a few bullets on what changed and why.

## Documentation

- Docs describe the code as it now is, not how it got there.
- Update the doc comments, READMEs, and guides a change makes wrong, in the same PR.
