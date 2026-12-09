# Tool documentation: conformance

What must hold for `tool-documentation` beyond the WIT signatures.
[README.md](README.md) explains the model and [SPEC.md](SPEC.md) gives the reasons.
Everything is unstable.

The two parties are **the host**, which pulls, admits, and binds tool components and builds the tool definitions a model sees,
and **a provider**, the component that serves `tool-documentation`, usually generated and composed into a typed tool.

## At a glance

| If you implement | Read | The hardest requirements |
| --- | --- | --- |
| The host | 1 to 6 | Never offer the export as a tool, read statically only a provider of the exact shape, call only after approval, bound the size before copying, and use no doc unless the whole package validates. |
| A provider | 7 | Import nothing, return the same bytes every time, and compose after the tool's last build step. |

## 1. Not a tool

A host offers no function of any `cosmonic:agent` interface a component exports as a tool, `tool-documentation` included,
and grants a component nothing because it exports one.
A host ignores `tool-documentation` on a component that exports no interface outside `wasi:*` and `cosmonic:agent`, such as a bridge that exports `tools`.

## 2. Finding the export

The export is named `cosmonic:agent/tool-documentation@<version>`. A host matches only versions it implements, exactly, because the interface is unstable.

## 3. Reading statically

A host may read the package without running guest code only from a provider of exactly this shape, found by following the component's export to the instance that supplies it:

1. A component that imports nothing, and contains one core module and one instance of it.
2. The core module imports nothing, defines one memory, and has one active data segment, at offset 0 of that memory.
3. `wit-package` is lifted with `canon lift`, the module's memory, and no `realloc` or `post-return`, from a core function that takes no parameters, returns one `i32`, and whose body is exactly `i32.const 0`.
4. The first 8 bytes of the data segment are two little-endian `u32`s, an offset and a length, and offset plus length lies within the segment.

The package is then the `length` bytes at `offset` within the segment.
For any other shape, a host does not read statically: it calls the export (section 4) or uses no docs.
A static read and a call of a provider of this shape return the same bytes.

## 4. Calling

A host calls `wit-package` only after the component is admitted and approved, with the component's own grants,
and under the deadline, memory limit, and cancellation it applies to any guest call.
It calls once per component digest, at most, and may reuse the validated result for every binding of that digest.
A trap, a timeout, or a cancelled call means no docs.

## 5. Size

A host fixes a bound, 1 MiB unless it has a reason to choose another, and checks the length before it copies the bytes out of guest memory or the data segment.
A longer package means no docs.

## 6. Using the docs

### 6.1 Validation

A host decodes the package and uses its docs only when:

1. every interface the component exports, other than `wasi:*` and `cosmonic:agent` ones, is in the package under the same name, version included; and
2. every function the component exports from those interfaces is in the package with the same parameters, by name and type, and the same result.

Items in the package that the component does not export are ignored and never offered.

### 6.2 All or nothing

On any mismatch, or bytes that do not decode, a host uses no doc from the package,
and offers the tools undocumented or refuses the component, as its policy says.
It never adopts the docs of the interfaces that matched and drops the rest.

### 6.3 One source per component

A host takes a component's docs from exactly one source.
For a component that exports `tool-documentation`, that is the export, and the host does not also pin a separate WIT package for it.
It never falls back from one source to another at run time.

### 6.4 Untrusted text

The docs are the publisher's text and reach a model as input.
A host that shows them to a person before approval shows them as what the tool says about itself.
Whatever a host records to bind an approval to the tool definitions covers the descriptions it adopted.
Nothing here blocks prompt injection, and a host does not describe validation as a safety check on the prose.

## 7. Providers

1. A provider imports nothing.
2. `wit-package` returns the same bytes on every call, on every instance, computed from nothing the provider imports.
3. The bytes are exactly what `wasm-tools component wit <dir> --wasm` writes for the package that defines the interfaces the tool exports.
4. A provider meant to be read statically has the shape in section 3. The recipe in [README.md](README.md#for-tool-authors-the-recipe) generates it.
5. The tool author composes it after the tool's last build step, and computes the digest, signs, and publishes only the composed component.

## 8. Cases a conforming host passes

| Case | Expected |
| --- | --- |
| A composed tool whose package matches | Tools offered with the package's descriptions; the export offered as no tool. |
| The same tool documented by a pinned package instead | The same tool definitions. |
| A provider of the section 3 shape, before approval | Descriptions read with no guest code run. |
| A provider of another shape, before approval | No descriptions until a call after approval. |
| A package over the bound | No docs; nothing copied past the bound. |
| A package with one parameter renamed | No docs at all. |
| A package with an extra function the component does not export | Docs used; the extra function not offered. |
| A provider that traps | No docs; the tool's own functions still bind, or the component is refused, by policy. |
