# Tool documentation: conformance

What must hold for `tool-documentation` beyond the WIT signatures.
[README.md](README.md) explains the model and [SPEC.md](SPEC.md) gives the reasons.
Everything is unstable.

The two parties are **a host**, which pulls, admits, and binds tool components and builds the tool definitions a model sees,
and **a provider**, the component that serves `tool-documentation`, generated and composed into a typed tool.

## At a glance

| If you implement | Read | The hardest requirements |
| --- | --- | --- |
| A host | 1 to 10 | Never offer the export as a tool, read statically only the exact shape in section 4, bound the size and the parsing work, use no doc unless the whole package matches, and bind the resulting definition digest to an approval before a model sees any tool. |
| A provider | 11 | Import nothing, return the same bytes every time, and have the section 4 shape, which `tool-documentation.mjs generate` writes. |

Section 12 lists the cases a conforming host passes.

## 1. Not a tool

A host offers no function of any `cosmonic:agent` interface a component exports as a tool, `tool-documentation` included,
and grants a component nothing because it exports one.
A host ignores `tool-documentation` on a component that exports no interface outside `wasi:*` and `cosmonic:agent`, such as a bridge that exports `tools`.

## 2. Finding the export

### 2.1 Name and version

The export is named `cosmonic:agent/tool-documentation@<version>`, with a version, as a plain name with no name options.
An export named `cosmonic:agent/tool-documentation` with no version is invalid (section 3).
A host lists the versions it implements and matches them exactly, because the interface is unstable.
When this package moves to a later version with `tool-documentation` unchanged, a host keeps recognizing the earlier versions too,
so a tool does not lose its docs because the package around the interface moved.
An export at a version a host does not implement counts as absent (section 3).

### 2.2 One export

A component that exports more than one `cosmonic:agent/tool-documentation` interface, at any versions, has invalid docs (section 3),
even on a host that implements only one of those versions. Every host then decides the same way.

### 2.3 Its type

The export is an instance that exports exactly one function, `wit-package`, synchronous, with no parameters, returning `list<u8>`.
A host checks this from the component's type before it reads or calls anything. Any other type is invalid.

## 3. Outcomes by cause

| Cause | Examples | Outcome |
| --- | --- | --- |
| Absent | No export, or an export at a version the host does not implement. | Host policy, decided from the component before anything runs: offer the tools undocumented, or use a separately pinned WIT package if the host keeps one for this component (section 9). |
| Transient | A call that times out, traps, is cancelled, or reaches the memory limit. | No docs for this bind. The host tries again at the next bind and never records "no docs" for the component digest. A trap is also surfaced to the person or operator each time, and a component digest whose call traps at three binds in a row has invalid docs from then on. |
| Invalid | More than one export, an unversioned export, the wrong type, bytes that do not decode, a package over the bound, a budget exceeded while decoding or matching the docs (6.3), or a package that does not match the component. | The host refuses the component by default. A host whose policy offers the tools undocumented instead tells the operator why. It never adopts part of the docs, and never replaces them with another source. |

Not reading statically (section 4) is none of these: a shape the host does not recognize, or a walk that runs out of budget (6.2), only means it does not read the docs that way.

## 4. Reading statically

A host is not required to read statically. One that does reads the package without running guest code only from a component that validates and holds a provider of exactly the shape below.
Anything else is not read statically: the host may call the export once it may instantiate the component (section 5), or use no docs.
The cases in section 12 marked "static", and section 4.7, apply only to a host that reads statically.
[`tool-documentation.mjs`](../../../../../.github/scripts/wit/tool-documentation.mjs) implements this recognizer, and its tests hold a vector for each of its checks.

Inside the provider every LEB128 integer is in its shortest form, and a padded one is a departure from the shape; outside the provider, integers are read as WebAssembly allows.
`"name"` stands for a name's length and its bytes, and every name the walk reads must be valid UTF-8, or the shape is not recognized.

### 4.1 The path to the provider

Index spaces count as the component model defines them: imports, definitions, aliases, and exports each add an item to the space of their sort. In the component the host received:

1. The export found in section 2 is of sort instance, with index *I*, with a plain name (no name options) and no type ascription. `wac` writes neither.
2. Instance *I* is defined by an alias section entry that aliases an export of component instance *J* (alias target `0x00`), with sort instance, under the same name as the export.
3. Instance *J* is defined by an instance section entry that instantiates component *K* (`0x00`) with no arguments.
4. Component *K* is defined by a component section of this same component: not imported, not an outer alias, and not nested deeper.
5. *K* is the provider in 4.2, and its own export has the same name.

This is the chain `wac compose` writes for the recipe. Any other path is not read statically.
A host walks only this component's own sections and the one nested component *K*, and skips every other nested component by its length.

### 4.2 The provider component

Apart from the custom sections in 4.4, its sections are exactly these, in this order:

| # | Section | Content |
| --- | --- | --- |
| 1 | core module (`0x01`) | The module in 4.3. |
| 2 | core instance (`0x02`) | `01 00 00 00`: one instance, module 0 instantiated with no arguments. |
| 3 | alias (`0x06`) | `01 00 02 01 00 "memory"`: core memory `memory` of core instance 0. |
| 4 | type (`0x07`) | `02 70 7d 40 00 00 00`: type 0 is `list<u8>`, type 1 is a synchronous `func() -> list<u8>`. |
| 5 | alias (`0x06`) | `01 00 00 01 00 "get"`: core function `get` of core instance 0. |
| 6 | canonical (`0x08`) | `01 00 00 00 01 03 00 01`: one `canon lift` of core function 0 with exactly one option, `memory 0`, as type 1. No `realloc`, `post-return`, `async`, `callback`, or string encoding. |
| 7 | instance (`0x05`) | `01 01 01 00 "wit-package" 01 00`: one instance whose only export is `wit-package`, function 0. |
| 8 | export (`0x0b`) | `01 00 "<name>" 05 00 00`: one export, with no name options, of instance 0, with no type ascription. `<name>` is the export name of section 2. |

Sections 2 to 7 match those bytes exactly.

### 4.3 The core module

Apart from the custom sections in 4.4, its sections are exactly type, function, memory, export, an optional data count, code, and data, in that order.
It has no import, table, global, start, element, or tag section.

| Section | Content |
| --- | --- |
| type | `01 60 00 01 7f`: exactly one type, `[] -> [i32]`. |
| function | `01 00`: exactly one function, of type 0. |
| memory | Exactly one memory, 32-bit, unshared, with the default page size: limits flag `0x00`, or `0x01` with a maximum not below the minimum. Its minimum, in 64 KiB pages, holds the whole data segment. |
| export | Exactly two exports, in either order: `memory` (memory 0) and `get` (function 0). |
| data count | If present, `01`. |
| code | `01 04 00 41 00 0b`: one body with no locals whose instructions are `i32.const 0` and `end`. |
| data | One segment, active in memory 0 (flag `0x00`), with the offset expression `41 00 0b` (`i32.const 0`, `end`). |

### 4.4 Custom sections

A static read ignores `name` and `producers` custom sections in the core module, and `component-name` and `producers` custom sections in the provider component.
Any other custom section in either means the shape is not recognized.
Custom sections of the component around the provider play no part.

### 4.5 The header and the package

The data segment is at least 8 bytes long.
Its first 8 bytes are two little-endian `u32`s, an offset and a length.
The offset is at least 8 and at most the segment's length, and the length is at most the segment's length minus the offset, checked so that nothing wraps.
The package is the `length` bytes at `offset` within the segment.
A length over the host's bound (6.1) makes the docs invalid, not merely unread.

### 4.6 Why a static read equals a call

Under this shape nothing runs when the provider is instantiated: there is no start function and no other function.
Memory starts as the data segment, and nothing writes it, since the one function only returns a constant and the memory is reachable only through the lift.
The provider imports nothing and exports only the lifted function, so the rest of the composed component cannot reach that memory.
A call therefore returns exactly the bytes a static read finds.

### 4.7 At admission

A host that reads statically and holds the component's bytes at admission checks the shape there, and records the result for the component digest.
What it shows before approval and what it uses at bind then come from one check.

## 5. Calling

### 5.1 Allowed to instantiate, not yet approved

Being allowed to instantiate a component is not approval of its tool definitions.
A host calls `wit-package` only on a component it is allowed to instantiate, with the component's own grants, and under the deadline, memory limit, and cancellation it applies to any guest call.
Calling instantiates the whole composed tool, its own initialization included.
The definitions the docs produce still need an approval (section 8).

### 5.2 A bounded copy

Where the runtime lets a host see the returned list before copying it, such as a borrowed view of guest memory, the host checks the length against its bound first.
Where the runtime copies the list out before the host sees its length, the guest memory limit bounds that copy, and the host checks the length before decoding.

## 6. Size and parsing budgets

### 6.1 The payload

A MiB is 1,048,576 bytes.
A host's bound is at least 262,144 bytes (256 KiB) and at most 1,048,576 bytes, and it accepts a package whose length is at most its bound.
A longer package is invalid.

### 6.2 Walk budgets

A host that reads statically bounds the walk:

- the component's size, checked before any of it is read or copied;
- the depth it walks, which is exactly one level: the component and the provider it defines;
- the sections it walks, and the items their counts announce, each count checked against the bytes left before anything is allocated for it;
- the longest name it decodes;
- the bytes it holds for names and records, as one budget shared across the component, the provider, and its core module.

Running out of a walk budget means the component is not read statically, and says nothing about the docs:
the host may still call the export once it may instantiate the component, or use no docs.
Walk budgets differ from host to host, so they never make docs invalid.
The reference recognizer allows a component of 256 MiB, 100,000 sections, 1,000,000 items, names of 64 KiB, and 16 MiB held.

### 6.3 Decode budgets

A host also bounds the work of using the docs: decoding the package, its `package-docs` metadata and the description text it yields, matching it against the component (section 7), and expanding types into JSON Schema.
Running out of one of these, like a package over the bound in 6.1, makes the docs invalid (section 3).

## 7. Validation

### 7.1 One package

The package covers every interface the component exports, other than `wasi:*` and `cosmonic:agent` ones, each under the same name, version included.
In this version that is one package, so a component whose tool interfaces come from two packages fails validation.

### 7.2 The same function

For each function the component exports from those interfaces, the package holds a function of the same name with:

1. the same kind: synchronous or asynchronous, and a free function or a constructor, method, or static function of the same resource;
2. the same parameters, in the same order, with the same names;
3. the same result;

with every type equal all the way down: the same type constructors, record fields and variant, enum, and flags cases with the same names in the same order, and resources by the same name.

### 7.3 Extra items

Items in the package that the component does not export are ignored and never offered.

### 7.4 All or nothing

On any mismatch, a host uses no doc from the package (section 3, invalid).
It never adopts the docs of the interfaces that matched and drops the rest.

## 8. Approval and digests

### 8.1 Two digests

The **artifact digest** identifies the component's bytes. The **definition digest** covers the tool definitions a model will see: names, adopted descriptions, and schemas.
They are distinct, and neither stands for the other. The docs are inside the artifact digest; only the definition digest says which descriptions were adopted.

### 8.2 The order

A host retrieves the docs, validates them, freezes the accepted result, computes the definition digest over it, and binds that digest to an approval before it exposes any of the tools to a model.

### 8.3 Docs from a call

Docs obtained by a call after the component was allowed to instantiate are adopted only if the resulting definition digest equals the approved one.
Otherwise the host asks for approval of the new definitions, or uses none of the docs.

### 8.4 The cache

A host may keep the frozen result for a component digest, and use it for every binding of that digest, until it drops it.
After it drops it, the host derives the docs again and compares the new definition digest with the approved one, as in 8.3.
An approval of the component is never proof that newly derived definitions are unchanged.

## 9. One source per component

A host takes a component's docs from exactly one source, decided from the component before anything runs:
the `tool-documentation` export when the component has one the host recognizes,
and otherwise, if it keeps one, a separately pinned WIT package.
It never switches to another source after a failure.

## 10. Untrusted text

The docs are the publisher's text and reach a model as input.
A host that shows them to a person shows them as what the tool says about itself.
Nothing here blocks prompt injection, and a host does not describe validation as a check on the prose.

## 11. Providers

1. A provider imports nothing.
2. `wit-package` returns the same bytes on every call, on every instance.
3. The bytes are exactly what `wasm-tools component wit <dir> --wasm` writes for the one package that defines the interfaces the tool exports.
4. A component has one provider, and exports one `tool-documentation` interface.
5. A provider has the shape in section 4, which `node .github/scripts/wit/tool-documentation.mjs generate` writes.
6. The tool author composes it after the tool's last build step, checks the result with `tool-documentation.mjs verify`, and computes the digest, signs, and publishes only the composed component.

## 12. Cases a conforming host passes

| Case | Expected |
| --- | --- |
| A composed tool whose package matches | Tools offered with the package's descriptions; the export offered as no tool. |
| The same tool documented by a pinned package instead | The same tool definitions and the same definition digest. |
| Static: the section 4 shape, before approval | Descriptions read with no guest code run, and the definition digest shown for approval. |
| Static: a core start function that rewrites the header | Not read statically. |
| Static: a second exported core function | Not read statically. |
| Static: a data segment larger than the memory's initial size | Not read statically. |
| Another shape, before approval | No descriptions until a call once the component may be instantiated, and approval of the definitions that call produces. |
| A call whose definitions differ from the approved digest | Not adopted: the host asks again or uses none. |
| A package over the bound | Invalid: refused by default; nothing copied past the bound where the runtime allows it. |
| One parameter renamed | Invalid: no docs at all. |
| A function synchronous in the component and asynchronous in the package | Invalid: the kinds differ. |
| An extra function in the package | Docs used; the extra function not offered. |
| Tool interfaces from two packages | Invalid. |
| Two `tool-documentation` exports | Invalid. |
| An export named `cosmonic:agent/tool-documentation`, with no version | Invalid. |
| Static: the documentation export with a type ascription, or with name options | Not read statically. |
| Static: a walk that runs out of a walk budget | Not read statically; the host may still call once it may instantiate the component. |
| A call that traps at three binds in a row | Each trap surfaced to the person or operator; from the third, the docs are invalid. |
| An export at a version the host does not implement | Absent: host policy. |
| A call that times out | No docs for this bind; tried again at the next bind; nothing cached. |
| A host that predates 0.4.7 | The export is a `cosmonic:agent` export, so it is not offered as a tool, and the component still binds. |
