# minimal-agent

The smallest useful agent harness on `cosmonic:agent@0.4.2`. An agent harness is the code that runs an agent's loop: it takes a person's message, calls a model, calls the tools the model asks for, and repeats until the model answers. This one is a WebAssembly component (`wasm32-wasip2`, WASI 0.3) in about 2,000 lines of Rust, and it builds to a 326 KB component.

It holds nothing of its own. It names no model endpoint, carries no API key, has no network access (`allowedHosts: []`), reads no files and serves no HTTP. The host gives it a model by the alias `default`, the tools the workload grants, and a session store for the conversation. Only the host can start a run.

## What it imports and exports

[`wit/world.wit`](wit/world.wit) is the full list of what it can call:

| Import | For |
| --- | --- |
| `cosmonic:agent/inference-types`, `models`, `chat` | A model, by the alias `default` |
| `cosmonic:agent/tools` | The tools the workload grants |
| `cosmonic:agent/session` | This workload's conversation and journal |
| `wasi:clocks/monotonic-clock` 0.3 | The run's time limit |
| `wasi:random/random` 0.3 | Ids for calls and commits |

It exports one interface, `cosmonic:agent/run@0.4.2`: a message in, a stream of events while the agent works (text as it arrives, each tool call and result, token counts), and an outcome at the end. `run` is unstable in `cosmonic:agent` 0.4 (feature `agent-run`), so its shape may still change.

`wasm-tools component wit` also lists the type-only interfaces `cosmonic:agent/tool-types`, `cosmonic:agent/run-types` and `wasi:clocks/types`, which grant nothing, and fourteen `wasi:cli`, `wasi:io` and `wasi:clocks` 0.2 imports that Rust's standard library brings in to print a panic message. None of them reach the network or the filesystem.

## How it works

1. Read the stored conversation from the session and open the model named `default`.
2. List the tools before each model call that offers them. Tools that are still available keep
   their places and take their latest definitions. Removed tools drop out and new tools go at
   the end in the order the host lists them. If only the host's order changes, the model sees
   identical definitions.
3. Call the model with the conversation and the available tools. If it asks for tools, run the
   calls, add their results to the conversation, and repeat from step 2.
4. Return the model's answer. The default limit is eight model calls, and the driver can set
   a limit of up to 64. The final allowed call offers no tools so the model can answer.

The harness journals each model and tool call before and after it runs. A fresh instance can
continue the stored conversation after a restart. If a restart interrupts a tool call, the
harness never repeats it. See [the turn loop](src/turn.rs).

### Tool timeouts and unknown outcomes

A timeout carries no result text. The harness explains what happened and advises asking for
less work in one call. Other harnesses can reuse [the timeout wording](src/describe.rs).

- **`not-dispatched`** means the call never started. The model learns that the call had no
  effect, and the run continues.
- **`outcome-unknown`** means the tool may have done some or all of its work. If the provider
  marked the tool `read-only: true`, the harness records the timed-out call as failed, gives
  the model the explanation, and continues. The host does not verify this annotation. If the provider
  mislabels a tool, the run can continue past a write.

For any other unknown outcome, including a timeout with a missing or false `read-only`
annotation, the run fails and the person sees the error. The harness makes no further calls
and saves no conversation past the unresolved call.

To stay minimal it keeps no working plan, never summarizes old context (it drops the oldest half when the model's context is full), and never asks the person a question.

## Prerequisites

- [`wash`](https://wasmcloud.com/docs/installation) 2.7.0 or newer
- Rust 1.94 or newer with the `wasm32-wasip2` target: `rustup target add wasm32-wasip2`

## Build

```shell
export WKG_CONFIG_FILE=$PWD/../../wit/wkg-registries.toml
wash build
```

`wash build` fetches `cosmonic:agent@0.4.2` from `ghcr.io` (pinned by digest in [`wkg.lock`](wkg.lock)) into `wit/deps`, then writes the component to `target/wasm32-wasip2/release/minimal_agent.wasm`. The variable tells it where the `cosmonic` packages are published.

### A smaller build

CI also publishes `ghcr.io/cosmonic-labs/components/minimal-agent-small`: the same source on the same stable toolchain, about 283 KB. It links the core module without making it a component, shrinks it with [`wasm-opt`](https://github.com/WebAssembly/binaryen), then makes the component. Its imports and exports are identical, and CI fails the build if they are not.

```shell
RUSTFLAGS="-C link-arg=--skip-wit-component" CARGO_TARGET_DIR=target/small \
  cargo build --target wasm32-wasip2 --release
wasm-opt -Oz --mvp-features --enable-bulk-memory --enable-nontrapping-float-to-int \
  --enable-sign-ext --enable-mutable-globals --enable-multivalue --enable-reference-types \
  target/small/wasm32-wasip2/release/minimal_agent.wasm -o target/small/optimized.wasm
wasm-tools component new target/small/optimized.wasm -o target/small/minimal_agent_small.wasm
```

Keep the feature list as it is. With `--all-features`, `wasm-opt` uses proposals Wasmtime does not enable by default, and the component fails to load.

## Test

```shell
cargo test
```

covers the parts of a run that need no host. [`test-host/`](test-host/) runs the built component end to end in a small [Wasmtime](https://wasmtime.dev) host that plays the model, the session store and a few tools, starting every run on a fresh instance:

```shell
cd test-host
cargo run -- ../target/wasm32-wasip2/release/minimal_agent.wasm
```

The [Rust integration tests](../../tests/runner/tests/minimal_agent.rs) exercise minimal-agent with a scripted model and check the host's record of tool calls, network requests and grant refusals. Run them from the repository root with `cargo xtask agent-tests`.

## Run it in Cosmonic Desktop

1. Push the component to Desktop's built-in registry:

   ```shell
   wash oci push --insecure oci.localhost:8200/examples/minimal-agent:dev \
     target/wasm32-wasip2/release/minimal_agent.wasm
   ```

2. In **Agents**, open the agent chooser (the **Agent:** button, which shows the current agent's name) and select **Add a new agent…**.
3. Enter a **Name**, enter `oci.localhost:8200/examples/minimal-agent:dev` as the **Image**, and select **Check and save**. Desktop checks the component's imports and exports and refuses an agent that can reach the network or the filesystem.
4. Start a session with it and send a message.

Desktop runs each session as its own workload: this component, named `agent`, with `allowedHosts: []`, plus the session store, the model you picked and the session's tools, each granted to `agent` alone. [`manifests/workload.yaml`](manifests/workload.yaml) shows the shape of that workload. You don't apply it yourself: Desktop writes it and adds the binding that drives `run`.

By default the model comes from a local [Ollama](https://ollama.com). Tool calling needs a model that supports it.

## Run it in Cosmonic Control

Cosmonic Control is the clustered host, deployed on Kubernetes, and runs agents from 0.15.0.
Agent support is experimental and off by default.
Control drives the same `run` export over HTTP (in the OpenAI Responses API format) or NATS,
with the session, model and tools served by Control's agent plugins.
[Run an agent on Cosmonic Control](https://cosmonic.com/docs/agent-sdk/run-on-control/) deploys this component.

## License

Apache-2.0.
