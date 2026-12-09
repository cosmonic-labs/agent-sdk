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
    composed -->|"static read, or one call at bind"| host
    host -->|"validated against the exported types"| defs
```

This page explains the model and gives the recipe. [SPEC.md](SPEC.md) gives the design and its reasons,
and [CONFORMANCE.md](CONFORMANCE.md) says what a host and a provider must do.

## The model in one page

| Question | Answer |
| --- | --- |
| What does the export return? | The binary WIT package that defines the tool's interfaces, with docs: exactly what `wasm-tools component wit <dir> --wasm` writes, the same bytes a tool publishes as its WIT package today. |
| Who serves it? | A generated provider composed into the tool (the `tool-documentation-provider` world). The tool's own code never does. |
| Is it a tool? | No. A host offers no function of any `cosmonic:agent` interface a component exports to a model, this one included. |
| How does a host get the bytes? | By reading them statically from a provider it recognizes, which runs no guest code, or by calling `wit-package` once when it binds the component. |
| Can it read them before anyone approves the tool? | Statically, yes. A call instantiates the whole composed tool, so it waits for approval and runs with the tool's own grants. |
| How large can they be? | A host bounds the length before it copies anything. 1 MiB is the recommended bound; the Wikipedia tool's package is 10 KiB. |
| When are the docs used? | Only when the package matches the component's exported types exactly. Otherwise none of them are used. |
| Are they trusted? | No. They are the publisher's text, read by a model. Nothing here blocks prompt injection. |

## The exception to "typed tools export nothing from `cosmonic:agent`"

A typed tool exports its own interfaces and nothing from `cosmonic:agent`, with this one exception.
`tool-documentation` is metadata about the tool, not a tool and not a power.
A host already leaves `wasi:*` and `cosmonic:agent/*` exports out of tool discovery
(see [what makes a component a tool](../../../README.md#what-makes-a-component-a-tool)),
so exporting it adds no tool to what a model sees, and the tool's own interfaces stay exactly as they were.

## For tool authors: the recipe

Compose after the tool's last build step (stripping, optimizing, any other composition),
and before you compute its digest, sign it, or publish it.
You need `wasm-tools`, `wac`, and Python 3.

**1. Encode the tool's WIT package, with its docs.** This is the step a typed tool's build already runs.

```sh
wasm-tools component wit <tool-wit-dir> --wasm -o dist/package.wasm
```

**2. Generate the provider.** Save this as `make-docs-provider.py`. It writes a component with one core module:
a memory, one data segment holding the package, and a function that returns where it is.

```python
import struct, sys

pkg = open(sys.argv[1], "rb").read()
data = struct.pack("<II", 16, len(pkg)) + bytes(8) + pkg
pages = (len(data) + 0xFFFF) // 0x10000
esc = "".join(f"\\{b:02x}" for b in data)
print(f"""(component
  (core module $m
    (memory (export "memory") {pages})
    (data (i32.const 0) "{esc}")
    (func (export "get") (result i32) i32.const 0))
  (core instance $i (instantiate $m))
  (alias core export $i "memory" (core memory $mem))
  (type $bytes (list u8))
  (func $get (result $bytes) (canon lift (core func $i "get") (memory $mem)))
  (instance $docs (export "wit-package" (func $get)))
  (export "cosmonic:agent/tool-documentation@0.4.7" (instance $docs)))""")
```

```sh
python3 make-docs-provider.py dist/package.wasm > dist/docs-provider.wat
wasm-tools parse dist/docs-provider.wat -o dist/docs-provider.wasm
wasm-tools component targets --features agent-tool-documentation \
  <cosmonic-agent> dist/docs-provider.wasm --world documentation-provider
```

`<cosmonic-agent>` is the `cosmonic:agent` 0.4.7 package: a WIT directory with its dependencies, or its binary encoding.
The last command checks that the provider exports exactly what the `tool-documentation-provider` world says.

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
wasm-tools component wit dist/tool.documented.wasm
```

The last command lists the tool's own exports, unchanged, and `export cosmonic:agent/tool-documentation@0.4.7;`.
Its imports are the tool's imports, unchanged: the provider adds none.

**What it costs.** The provider is the package plus about 300 bytes. For a 10 KiB package, the composed tool grows by about 15 KiB.
Each instance starts with one more 64 KiB page of guest memory, the provider's own.

**Changing the docs changes the tool.** The docs are part of the component, so editing one doc comment means a new component digest,
and a new release with the same pin, signature, and admission updates as any other.

## For hosts

**Find it.** Look for an export named `cosmonic:agent/tool-documentation@<version>`, for a version you know.
It is unstable, so match the exact version.

**Read statically when you can.** The provider the recipe generates is constant data: one data segment at offset 0,
whose first 8 bytes are the offset and length of the package within it, and a `get` function whose body is `i32.const 0`.
A host that finds exactly that shape behind the export reads the bytes from the data segment and runs no guest code,
so it can show a tool's descriptions in a preview before anyone approves the tool.
[CONFORMANCE.md](CONFORMANCE.md#3-reading-statically) gives the shape it must check.
For any other provider, a host calls the export or uses no docs.

**Or call it once at bind.** Calling `wit-package` instantiates the whole composed tool, the tool's own initialization included.
Do it once, after the tool is admitted and approved, with the tool's own grants and under your usual deadline, memory limit, and cancellation.
A trap, a timeout, or an error means no docs. Cache the validated result by component digest:
the bytes are constant for a given component.

**Bound the size.** Read the length the call returns, or the length in the data segment, before copying anything,
and treat a package over your bound as no docs. 1 MiB is the recommended bound.

**Validate before use.** Decode the package and use its docs only when every interface the component exports,
other than `wasi:*` and `cosmonic:agent` ones, is in the package under the same name,
and every function the component exports from them has the same parameters, by name and type, and the same result there.
Items in the package that the component does not export are ignored.
On any mismatch, or bytes that do not decode, use no doc from the package at all,
and offer the tools undocumented or refuse the component, as your policy says.
This is the same check a host already applies to a separately pinned WIT package,
so a tool documented either way yields the same tool definitions.

**Never offer it as a tool.** It is metadata. Leave every `cosmonic:agent` export out of tool discovery.

**Treat the text as untrusted.** The docs are what the tool's publisher wrote, and they reach a model as tool descriptions.
Validation proves they describe the functions the component exports, not that the prose is accurate or safe.
Nothing here blocks prompt injection.

## Migrating from a separately pinned WIT package

| Who | What changes |
| --- | --- |
| A tool author | Add steps 2 and 3 to the build. Keep publishing the WIT package beside the component for hosts that have not moved yet. |
| A host | For a component that exports `tool-documentation`, take its docs from the component and drop that entry's separate WIT package pin. Keep the pin for components that do not export it yet. |
| Both | One source per component. A host never picks between embedded docs and a pinned package for the same component at run time. |

The tool definitions a model sees, and any digest a host computes over them, come out the same either way,
because the package bytes and the validation rule are the same.
What changes is that the host fetches one artifact, under one credential, with one digest.

## Using the unstable feature

**Status: unstable.** `tool-documentation` is part of `cosmonic:agent` 0.4.7, behind the `agent-tool-documentation` feature,
which needs no other feature: for wit-bindgen or `wasm-tools`, `features: ["agent-tool-documentation"]`.
It may change in any patch release, so pin the exact version. The provider in the recipe needs no bindings at all.

| File | Contents |
| --- | --- |
| [`tool-documentation.wit`](../../../tool-documentation.wit) | `tool-documentation` |
| [`world.wit`](../../../world.wit) | `tool-documentation-provider` |
