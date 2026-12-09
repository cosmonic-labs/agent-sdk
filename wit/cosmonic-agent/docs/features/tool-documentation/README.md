# Tool documentation: docs that travel inside a typed tool

A model picks and calls a typed tool from its description: the doc comments on the tool's WIT functions and record fields.
A built component keeps the types of what it exports and drops those doc comments,
so until now each typed tool shipped as two artifacts, the component and its WIT package,
and a host pinned both and matched them up.

The `tool-documentation` interface puts the docs back inside the component.
A tool author composes a tiny generated provider into the tool. The provider imports nothing
and returns the tool's binary WIT package, docs included, as constant data.
The composed tool is still one component in one OCI layer, so the docs share its digest, its signature, and its admission.

```mermaid
flowchart LR
    wit["Tool WIT package<br>(with docs)"]
    provider["Docs provider<br>(generated, imports nothing)"]
    tool["Tool component"]
    composed["Composed tool<br>(one component)"]
    host["Host"]
    defs["Tool definitions<br>(what the model sees)"]
    wit -->|"embedded as data"| provider
    tool --> composed
    provider --> composed
    composed -->|"static read, or one call"| host
    host -->|"validated against the exported types"| defs
```

This page explains the model and gives the recipe. [SPEC.md](SPEC.md) gives the design and its reasons,
and [CONFORMANCE.md](CONFORMANCE.md) says what a host and a provider must do.

## The model in one page

| Question | Answer |
| --- | --- |
| What does the export return? | The binary WIT package that defines the tool's interfaces, with docs: exactly what `wasm-tools component wit <dir> --wasm` writes, the same bytes a tool publishes as its WIT package today. One package in this version. |
| Who serves it? | A generated provider composed into the tool (the `tool-documentation-provider` world). The tool's own code never does. |
| Is it a tool? | No. A host offers no function of any `cosmonic:agent` interface a component exports to a model, this one included. |
| How does a host get the bytes? | By reading them without running guest code from a provider of one exact shape, or by calling `wit-package` once it may instantiate the component. |
| Can it read them before anyone approves the tool? | From the exact shape, yes. A call instantiates the whole composed tool, so it waits until the host may instantiate it, and its result still needs approval. |
| How large can they be? | Every host accepts up to 256 KiB, and none more than 1 MiB. The Wikipedia tool's package is 10 KiB. |
| When are the docs used? | Only when the package matches the component's exported types exactly. Otherwise none of them are used, and the component is refused by default. |
| Are they trusted? | No. They are the publisher's text, read by a model. Nothing here blocks prompt injection. |

## The exception to "typed tools export nothing from `cosmonic:agent`"

A typed tool exports its own interfaces and nothing from `cosmonic:agent`, with this one exception.
`tool-documentation` is metadata about the tool, not a tool and not a power.
A host already leaves `wasi:*` and `cosmonic:agent/*` exports out of tool discovery
(see [what makes a component a tool](../../../README.md#what-makes-a-component-a-tool)),
so exporting it adds no tool to what a model sees, and the tool's own interfaces stay exactly as they were.

## For tool authors: the recipe

Compose after the tool's last build step (stripping, optimization, and any other composition),
and before you compute its digest, sign it, or publish it.
You need `wasm-tools`, `wac`, Node, and a checkout of this repository at the release you target,
for [`tool-documentation.mjs`](../../../../../.github/scripts/wit/tool-documentation.mjs).
The script writes the provider for the `cosmonic:agent` version it ships with.

**1. Encode the tool's WIT package, with its docs.** This is the step a typed tool's build already runs.

```sh
wasm-tools component wit <tool-wit-dir> --wasm -o dist/package.wasm
```

**2. Generate the provider.** It is a component with one core module:
a memory, one data segment holding an 8-byte header and the package, and a function that returns where the header is.

```sh
node .github/scripts/wit/tool-documentation.mjs generate dist/package.wasm -o dist/docs-provider.wasm
wasm-tools validate --features all dist/docs-provider.wasm
wasm-tools component targets --features agent-tool-documentation \
  <cosmonic-agent.wasm> dist/docs-provider.wasm --world tool-documentation-provider
```

`<cosmonic-agent.wasm>` is the published `cosmonic:agent` 0.4.7 binary package,
or `dist/agent.wasm` after `node .github/scripts/wit/build.mjs wit/cosmonic-agent agent` in this repository.
The last command checks that the provider conforms to the `tool-documentation-provider` world.
It does not check the provider's internal shape; step 4 does.

**3. Compose it into the tool.** Save this as `compose.wac`:

```wac
package local:documented;

let tool = new local:tool { ... };
let docs = new local:docs {};

export tool...;
export docs...;
```

```sh
wac compose compose.wac \
  --dep local:tool=dist/tool.wasm \
  --dep local:docs=dist/docs-provider.wasm \
  -o dist/tool.documented.wasm
wasm-tools validate --features all dist/tool.documented.wasm
```

**4. Verify it.** This reads the docs back the way a host reads them statically, and compares them with the package:

```sh
node .github/scripts/wit/tool-documentation.mjs verify dist/tool.documented.wasm --package dist/package.wasm
```

It prints `"status":"ok"` with the package's offset and length.
`wasm-tools component wit dist/tool.documented.wasm` lists the tool's own exports, unchanged, and `export cosmonic:agent/tool-documentation@0.4.7;`.
Its imports are the tool's imports, unchanged: the provider adds none.

**What it costs.** The provider is the package plus about 200 bytes, and composing it in adds a little over 5 KiB more.
Each instance starts with `ceil((8 + package bytes) / 65536)` more 64 KiB pages of guest memory, the provider's own:
one page for a 10 KiB package, and 17 at the 1 MiB ceiling.

**Changing the docs changes the tool.** The docs are part of the component, so editing one doc comment means a new component digest,
and a new release with the same pin, signature, and admission updates as any other.

## For hosts

[CONFORMANCE.md](CONFORMANCE.md) is the contract. In short:

- **Find one export.** `cosmonic:agent/tool-documentation@<version>`, for a version you implement, whose type is an instance with only `wit-package: func() -> list<u8>`.
  More than one such export, at any versions, is invalid, and so is one with no version. A version you do not implement counts as absent.
- **Read statically only the exact shape.** The [section 4](CONFORMANCE.md#4-reading-statically) shape is closed: one core module with one function whose body is `i32.const 0`, one memory that holds one segment, no start function, and the fixed sections the recipe writes, reached along the one chain `wac` writes.
  Under that shape a static read returns exactly what a call would, and runs no guest code, so you can show a tool's descriptions before anyone approves it.
  Check the shape at admission if you hold the bytes then. Any other shape you do not read statically.
- **Or call it once you may instantiate the component.** With the tool's own grants and your usual deadline, memory limit, and cancellation.
  A timeout or a trap means no docs for this bind; try again at the next one and cache nothing.
  Surface every trap to the person or operator, and treat the docs as invalid once a digest has trapped at three binds in a row.
- **Bound everything.** Accept packages up to your bound, between 256 KiB and 1 MiB, and check the length before copying where your runtime allows it.
  Bound the static read's walk too: the component's size before reading it, sections, counts, names, and bytes held.
  Running out of a walk budget only means you do not read statically. Running out while decoding or matching the docs makes them invalid.
- **Validate before use.** Every exported tool interface must be in the package under the same name, and every exported function must match in kind, parameters, and result, all the way down.
  Any mismatch makes the docs invalid: refuse the component by default, and never adopt part of the docs or switch to another source.
- **Approve the definitions, not just the component.** Freeze the accepted docs, compute the tool-definition digest over the names, descriptions, and schemas, and bind it to an approval before a model sees any tool.
  Docs from a call are adopted only if that digest equals the approved one. The definition digest and the artifact digest are different things.
- **Never offer it as a tool, and treat the text as untrusted.** It is metadata, and the publisher wrote it. Nothing here blocks prompt injection.

## Migrating from a separately pinned WIT package

| Who | What changes |
| --- | --- |
| A tool author | Add steps 2 to 4 to the build. Keep publishing the WIT package beside the component for hosts that do not read the export yet. |
| A host | For a component with a `tool-documentation` export you recognize, take its docs from the export and drop that entry's separate WIT package pin. Keep the pin for components without one. |
| Both | One source per component, decided from the component before anything runs. A host never falls back from one to the other after a failure. |

The tool definitions a model sees, and the definition digest a host computes over them, come out the same either way,
because the package bytes and the validation rule are the same.
What changes is that the host fetches one artifact, under one credential, with one artifact digest.

## Using the unstable feature

**Status: unstable.** `tool-documentation` is part of `cosmonic:agent` 0.4.7, behind the `agent-tool-documentation` feature,
which needs no other feature: for wit-bindgen or `wasm-tools`, `features: ["agent-tool-documentation"]`.
It may change in any patch release, so pin the exact version. The provider needs no bindings at all.

| File | Contents |
| --- | --- |
| [`tool-documentation.wit`](../../../tool-documentation.wit) | `tool-documentation` |
| [`world.wit`](../../../world.wit) | `tool-documentation-provider` |
| [`tool-documentation.mjs`](../../../../../.github/scripts/wit/tool-documentation.mjs) | The provider generator and the static-shape recognizer, with [its tests](../../../../../.github/scripts/wit/tool-documentation.test.mjs). |
