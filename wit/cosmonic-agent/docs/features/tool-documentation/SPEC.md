# Tool documentation: specification

The design of `tool-documentation`, and the reason for each decision in it:
its shape, where it departs from the WIT design guidance, what was considered and not adopted, and what is still open.
[README.md](README.md) explains the model and gives the recipe, and [CONFORMANCE.md](CONFORMANCE.md) says what must hold.

## 1. Shape

### 1.1 The docs travel in the component

A typed tool's descriptions are its WIT doc comments, and every component build keeps types and drops docs.
The standard place for a package's docs is the package's own binary encoding, which wit-component writes with a `package-docs` section.
Until this version a tool therefore shipped two artifacts, and a host pinned the WIT package next to the component, fetched it separately, and matched the two.
That is a second pin to keep in step, a second fetch under a second credential, and a second digest an approval has to cover.
Carrying the package inside the component removes all three: the docs are inside the component's digest, and a host that can pull and admit the tool already has them.

### 1.2 A composed provider, not a change to the tool

The tool's code does not serve `tool-documentation`. A generated provider does, composed in after the tool is built.
The tool's own WIT, its bindings, its source, and its imports stay exactly as they were, and a tool in any language gets docs the same way.
The provider imports nothing, so composing it in widens no grant.
The composition uses stock `wac` and `wasm-tools`; no runtime, toolchain, or component model change is needed.

### 1.3 The payload is the standard package, unchanged

`wit-package` returns the bytes `wasm-tools component wit <dir> --wasm` writes, the same bytes a tool publishes as its WIT package today.
A host decodes them with the decoder it already has and applies the exact-shape check it already applies,
so a tool documented this way yields the same tool definitions as one documented by a pinned package.

### 1.4 Read statically, or call once

A host needs a tool's descriptions to show a person before approval, and it should not run the tool's code to get them.
So the provider the script generates has one closed shape (conformance section 4) under which nothing runs at instantiation
and nothing can write the memory that holds the package, so a static read returns exactly what a call would.
The shape is a whitelist, not a list of things to avoid: an earlier, looser rule admitted a start function that rewrote the header,
a second exported function that could do the same, and a segment larger than the memory, each of which made a static read and a call disagree.
The script in [`.github/scripts/wit/`](../../../../../.github/scripts/wit/tool-documentation.mjs) writes the shape and recognizes it, and its tests hold those three providers as negative vectors.

Any other provider is a guest function like any other. Calling it instantiates the whole composed tool,
so a call waits until the host may instantiate the component, and runs with the tool's grants and the host's usual limits.

### 1.5 Approval binds the definitions

Being allowed to instantiate a component is not approval of what its docs say.
A host freezes the docs it accepted, computes a digest over the tool definitions they produce, and binds that digest to an approval before a model sees any tool.
Docs that arrive by a call after the component may be instantiated are adopted only when they produce the approved digest,
so publisher text nobody approved never reaches a model, and a provider that answers differently on another instance or another host is caught.
The artifact digest says which bytes were admitted; the definition digest says which descriptions were adopted.

### 1.6 In `cosmonic:agent`, excluded from discovery

Every exported interface outside `wasi:*` and `cosmonic:agent` is a tool interface, so the export cannot live in the tool's own package without becoming a tool.
In `cosmonic:agent`, it is left out of discovery by the rule hosts already follow, and one interface serves every tool.

## 2. Where this departs from the WIT design guidance

### 2.1 A synchronous function

Every other function in this package is `async`. `wit-package` is not, on purpose.
It returns constant data and has nothing to wait for.
A synchronous lift keeps the generated provider to one core function whose body is `i32.const 0`,
and lets a host call it without the async calling convention.
It is also what makes a safe static rule possible: an asynchronous lift returns its result through `task.return`,
so its core function cannot be a single constant, and a host could not tell what it returns without running it.

### 2.2 No error type

The function returns `list<u8>`, not a `result`. Constant data has no failure to report.
A host tells failures apart by cause instead (conformance section 3):
a timeout or a trap during a call is transient and tried again at the next bind,
while bytes that fail validation are invalid, because they mean the build is broken or was altered, and the component is refused by default.

### 2.3 A typed tool exports something from `cosmonic:agent`

Elsewhere a typed tool exports only its own interfaces. This is the one exception, and it is metadata, not a power:
exporting it grants the tool nothing and offers the model nothing.

## 3. Considered and not adopted

### 3.1 Keep pinning a separate WIT package

It works today and stays supported during migration. Section 1.1 gives what it costs.

### 3.2 A custom section in the component

A namespaced custom section holding the same package bytes is smaller and runs no guest code.
It needs no export at all. It was not adopted because at least one runtime compiles a component and discards its original bytes before an extension can see them,
so a host would need new plumbing to carry the section through, while an export reaches a host through the dispatch it already has.
`wasm-tools strip` also removes custom sections, and composing an annotated component nests its section.
It can be revisited if hosts gain access to the original bytes.

### 3.3 The bare `package-docs` section on the runnable component

`package-docs` addresses docs by the owning package's worlds and interfaces.
The runnable component decodes as a different package, so the docs do not attach and the decode fails.
It is not a drop-in envelope for another package's docs.

### 3.4 A documentation interface in each tool's own package

It would be a tool interface by the discovery rule (1.6), and every package would define its own copy.

### 3.5 Descriptions as text or JSON

A host would lose the check that ties each description to a function by its exact signature, and this package would have to define a new format.

### 3.6 A `documented-tool` world

The composed tool's world is the tool's own world plus this export, which WIT cannot express once for every tool.
A tool's own world must not include `tool-documentation`, because the tool's code does not serve it.
`tool-documentation-provider` describes the one component that does.

### 3.7 Leaving the static read out of this version

A host could call the export and never read it statically.
It was not adopted because a host has to show what a tool says about itself before approval, without running the tool, and the closed shape makes that safe.
The cost is that the shape is normative, so the generator and a recognizer ship here with test vectors instead of being left to each tool and host.

### 3.8 Matching each version on its own

A component could export `tool-documentation` at two versions to serve old and new hosts.
Then a host that implements both would have to choose, and two hosts could adopt different docs for one component.
More than one export is invalid instead, and a host keeps recognizing earlier versions whose interface is unchanged.

## 4. Still open

- **More than one package.** A binary WIT package documents one package, so in 0.4.7 a tool whose interfaces come from two packages fails validation.
  A plural `wit-packages: func() -> list<list<u8>>` could return one standard package binary each,
  with unique decoded package identities, duplicates and conflicts rejected, a bound on the package count and on the total bytes,
  and every tool export covered or none adopted. Packages are never concatenated, and none is picked because it happens to match first.
  It changes the return layout, and with it the static shape, so it has to be settled before this interface is stable.
- **Stability.** It stays unstable until more than one host reads it.
