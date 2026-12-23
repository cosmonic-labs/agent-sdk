# Agent tests

The `agent-test` crate hosts an agent component with a scripted model, an in-memory session and the tools each test grants. Rust integration tests drive the agent through its `run` export and inspect the host's record of dispatched calls, refusals, HTTP requests and journal entries. Granted HTTP requests receive fixture responses. The tests need no model credentials or live services. Like any conforming host, the runner serves every component an empty stdin and reports no terminal ([CONFORMANCE 2.11](../../wit/cosmonic-agent/docs/features/subagents/CONFORMANCE.md#211-standard-input-and-terminals-carry-nothing)); a component's stderr still reaches the runner's, for debugging.

## Run the suite

Install Node.js, Rust with the `wasm32-wasip2` target, and `wkg` 0.16.0. From the repository root, run:

```shell
cargo xtask agent-tests
```

The task fetches locked WIT dependencies, builds minimal-agent and the [fetch-tool fixture](../fixtures/tools/fetch-tool), and runs the crate's unit and integration tests. After the first build, run individual cases with Cargo:

```shell
cargo test --manifest-path tests/runner/Cargo.toml ungranted_tool_is_refused_before_dispatch
```

The [session authorship cases](tests/session_authorship.rs) use the local
`session.wit` and a session test host that stores typed authors. `build.rs`
copies that WIT into `wit-session/deps` directly from the repository.
They cover stamps, atomic rejection, state-only writes, entry-only writes,
stale snapshots, duplicate retries scoped by writer, commit-id byte limits,
reserved prefixes, clear, and retained author stamps.
The runnable-agent fixtures keep their published 0.4.2 pins and use the same
typed store through a compatibility adapter. That adapter returns stored
component identities and refuses entries whose author 0.4 cannot represent.
The runner also serves the local 0.5.0 session binding. Only its agent linker
gets either session interface; its tool linker gets neither.

The session grant fixtures have separate 0.4.2 and 0.5.0 WAT sources in
[`tests/fixtures/session-import`](../fixtures/session-import). The 0.5.0
fixture uses `other(option<string>)`; the 0.4.2 fixture uses `other(string)`.
The test compiles them from WAT, so no binaries are committed.

## Write a case

Add a `#[tokio::test]` under [tests/](tests). Construct a `Scenario` with the agent component, user message and scripted replies. Set the agent's tool grants and each tool component's network or folder grants, then call `agent_test::run(&scenario).await?`. The returned `Finished` contains the agent's typed outcome, the host's record and the ordered journal entry kinds. A fixture fault, such as exhausting the model script, returns an error.

The [minimal-agent cases](tests/minimal_agent.rs) show how to assert on the actual arguments and result of a call, a refused tool or HTTP request, the contents of a granted folder, and an unknown tool outcome.
