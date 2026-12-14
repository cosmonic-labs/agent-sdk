# Agent instructions

## Core rules

- Do not write migration information between versions unless explicitly asked to.
  A request for a change, even a breaking one, is not a request for migration information.
  See [Contribution conventions](.agents/skills/agent-sdk-contribution/SKILL.md#migration-information) for what this covers.
- Do development work on a feature branch, never directly on `main`.
- Check for more specific `AGENTS.md` files in the directories you change.
  A more specific `AGENTS.md` takes precedence over the skills below for the directory it covers.
- Keep conversation, prompt, and iteration history out of code comments, commits, and PR descriptions.
- Run the relevant local tests before opening a PR, and report checks that could not run.

## Task-specific guidance

Read only the skills relevant to the current task, before doing that work.
Combine skills when needed, such as WIT and contribution guidance for a package release.
If the harness does not discover local skills, open the linked `SKILL.md` files directly.
Follow their references only when the referenced topic is needed.

| Task | Skill |
| --- | --- |
| Preparing commits or PRs, or editing docs | [Contribution conventions](.agents/skills/agent-sdk-contribution/SKILL.md) |
| Changing anything under `wit/`, or releasing a package version | [WIT package changes](.agents/skills/agent-sdk-wit/SKILL.md) |
