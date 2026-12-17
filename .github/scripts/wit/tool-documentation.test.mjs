import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import test from "node:test";
import { readVersion } from "./build.mjs";
import {
  BUDGETS, EXPORT_NAME, FIXED, INTERFACE, Invalid, MAX_PACKAGE, MIN_BOUND, NotStatic, VERSION,
  buildModule, buildProvider, cat, exportSection, findDocumentation, generateProvider, moduleParts,
  readProvider, section, str, u32, vec,
} from "./tool-documentation.mjs";

const fixture = (name) => {
  const url = new URL(`fixtures/tool-documentation/out/${name}`, import.meta.url);
  if (!existsSync(url)) throw new Error(`missing ${name}: run fixtures/tool-documentation/make.sh first`);
  return readFileSync(url);
};
const PACKAGE = fixture("package.wasm");
const COMPOSED = fixture("composed.wasm");
const COMPONENT = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x0d, 0x00, 0x01, 0x00]);

// wasm-tools 1.258.0's encoding of the recipe's provider for the bytes "abc",
// with its name sections stripped.
const GOLDEN_ABC = [
  "0061736d0d00010001450061736d010000000105016000017f0302010005030100010710",
  "02066d656d6f727902000367657400000a0601040041000b0b11010041000b0b08000000",
  "03000000616263020401000000060c0100020100066d656d6f7279070702707d40000000",
  "0609010000010003676574080801000000010300010512010101000b7769742d7061636b",
  "61676501000b2d010027636f736d6f6e69633a6167656e742f746f6f6c2d646f63756d65",
  "6e746174696f6e40302e352e30050000",
].join("");

const provider = (parts = moduleParts(PACKAGE), opts) => buildProvider(buildModule(parts), opts);
const getterBody = cat(u32(4), [0x00, 0x41, 0x00, 0x0b]);
const voidBody = (...code) => cat(u32(code.length + 2), [0x00, ...code, 0x0b]);
const twoTypes = vec([[0x60, 0x00, 0x01, 0x7f], [0x60, 0x00, 0x00]]);
const segment = (bytes) => vec([cat([0x00, 0x41, 0x00, 0x0b], u32(bytes.length), bytes)]);
const header = (offset, length, total) => {
  const b = Buffer.alloc(total);
  b.writeUInt32LE(offset, 0);
  b.writeUInt32LE(length, 4);
  return b;
};

// Instantiates a provider's core module and reads what `get` points at, the
// way a canonical-ABI lift would.
async function call(parts) {
  const { instance } = await WebAssembly.instantiate(buildModule(parts));
  const mem = Buffer.from(instance.exports.memory.buffer);
  const ret = instance.exports.get();
  const ptr = mem.readUInt32LE(ret);
  return Buffer.from(mem.subarray(ptr, ptr + mem.readUInt32LE(ret + 4)));
}

// A component composed the way wac composes one: the provider defined inline,
// instantiated with no arguments, its export aliased, and the alias exported.
// `prefix` sections come first, and `base` says how many instances and
// components they define.
function compose(p = generateProvider(PACKAGE), o = {}) {
  const name = o.name ?? EXPORT_NAME;
  const base = o.base ?? { instances: 0, components: 0 };
  const made = base.instances;
  const instantiate = o.instantiate ?? cat([0x00], u32(base.components), o.args ? vec([cat(str("x"), [0x05], u32(0))]) : vec([]));
  const alias = o.alias ?? cat([0x05, 0x00], u32(made), str(o.aliasName ?? name));
  const exportName = o.options ? cat([0x02], str(name), vec([])) : cat([0x00], str(name));
  const exp = cat(exportName, o.sort ?? [0x05], o.index ?? u32(made + 1), o.typed ? [0x01, 0x05, 0x00] : [0x00]);
  return cat(
    COMPONENT,
    ...(o.prefix ?? []).map(([id, body]) => section(id, body)),
    section(4, p),
    section(5, vec([instantiate])),
    section(6, vec([alias])),
    section(11, vec([exp, ...(o.extraExports ?? [])])),
  );
}

// Sections that add to the instance and component index spaces in every way
// the walk counts: imports of each kind, an inline-export instance, outer and
// export aliases, and exports with and without a type.
const PREFIX = [
  [10, vec([
    cat([0x00], str("a"), [0x05], u32(0)),
    cat([0x00], str("b"), [0x04], u32(0)),
    cat([0x00], str("c"), [0x03, 0x01]),
    cat([0x00], str("d"), [0x03, 0x00], u32(0)),
    cat([0x00], str("e"), [0x01], u32(0)),
    cat([0x00], str("f"), [0x00, 0x11], u32(0)),
    cat([0x02], str("g"), vec([cat([0x01], str("1.0.0"))]), [0x05], u32(0)),
  ])],
  [5, vec([cat([0x01], vec([cat([0x00], str("x"), [0x01], u32(0))]))])],
  [6, vec([
    cat([0x04, 0x02], u32(1), u32(0)),
    cat([0x05, 0x00], u32(0), str("y")),
    cat([0x00, 0x11, 0x02], u32(0), u32(0)),
    cat([0x03, 0x00], u32(0), str("t")),
  ])],
  [11, vec([
    cat([0x00], str("z"), [0x05], u32(0), [0x00]),
    cat([0x00], str("w"), [0x04], u32(0), [0x01, 0x04], u32(0)),
  ])],
  [7, Buffer.from([0x00])],
];
const PREFIX_BASE = { instances: 5, components: 3 };

test("the script writes the package version it lives beside", () => {
  assert.equal(readVersion(new URL("../../../wit/cosmonic-agent", import.meta.url).pathname, "agent"), VERSION);
  assert.equal(EXPORT_NAME, `${INTERFACE}@${VERSION}`);
  assert.equal(MAX_PACKAGE, 1048576);
  assert.equal(MIN_BOUND, 262144);
});

test("the generated provider matches wasm-tools' encoding of the recipe", () => {
  assert.equal(provider(moduleParts(Buffer.from("abc"))).toString("hex"), GOLDEN_ABC);
});

test("a static read and a call return the same bytes", async () => {
  const read = readProvider(generateProvider(PACKAGE));
  assert.deepEqual(read.package, PACKAGE);
  assert.equal(read.offset, 8);
  assert.deepEqual(await call(moduleParts(PACKAGE)), PACKAGE);

  const large = cat(COMPONENT, Buffer.alloc(70000, 7));
  const parts = moduleParts(large);
  assert.deepEqual(readProvider(generateProvider(large)).package, large);
  assert.deepEqual(await call(parts), large);
  assert.deepEqual(parts.memories, vec([cat([0x00], u32(2))]));
});

test("generate refuses what is not a WIT package, and one over 1 MiB", () => {
  assert.throws(() => generateProvider(Buffer.from("abc")), /not a binary WIT package/);
  assert.throws(() => generateProvider(cat(COMPONENT, Buffer.alloc(MAX_PACKAGE))), /no host accepts/);
});

test("a start function that rewrites the header is not read statically", async () => {
  const parts = {
    ...moduleParts(PACKAGE),
    types: twoTypes,
    functions: vec([u32(0), u32(1)]),
    start: u32(1),
    // i32.const 0, i32.const 48, i32.store: the header now points 40 bytes in.
    code: vec([getterBody, voidBody(0x41, 0x00, 0x41, 0x30, 0x36, 0x02, 0x00)]),
  };
  assert.ok(WebAssembly.validate(buildModule(parts)));
  assert.notDeepEqual(await call(parts), PACKAGE);
  assert.throws(() => readProvider(provider(parts)), /core module sections/);
});

test("a second exported function is refused for being exported", () => {
  const parts = {
    ...moduleParts(PACKAGE),
    types: twoTypes,
    functions: vec([u32(0), u32(1)]),
    exports: vec([cat(str("memory"), [0x02], u32(0)), cat(str("get"), [0x00], u32(0)), cat(str("poke"), [0x00], u32(1))]),
    code: vec([getterBody, voidBody(0x41, 0x00, 0x41, 0x30, 0x36, 0x02, 0x00)]),
  };
  assert.ok(WebAssembly.validate(buildModule(parts)));
  assert.throws(() => readProvider(provider(parts)), /not exactly two core exports/);
});

test("a data segment larger than the memory is not read statically", async () => {
  const parts = { ...moduleParts(cat(COMPONENT, Buffer.alloc(70000))), memories: vec([[0x00, 0x01]]) };
  assert.ok(WebAssembly.validate(buildModule(parts)));
  await assert.rejects(WebAssembly.instantiate(buildModule(parts)));
  assert.throws(() => readProvider(provider(parts)), /does not fit/);
});

// One vector per check in the provider reader. Each departs from the shape in
// exactly one way and names the check it must trip.
test("each provider check has a vector that trips it", () => {
  const base = moduleParts(PACKAGE);
  const exportsWith = (...e) => ({ ...base, exports: vec(e) });
  const mem = cat(str("memory"), [0x02], u32(0));
  const get = cat(str("get"), [0x00], u32(0));
  const cases = [
    [provider({ ...base, preamble: [0x00, 0x61, 0x73, 0x6d, 0x02, 0x00, 0x00, 0x00] }), /not a core module/],
    [provider({ ...base, customs: [["metadata.code.branch_hint", Buffer.alloc(1)]] }), /custom section 'metadata/],
    [provider({ ...base, imports: vec([cat(str("env"), str("f"), [0x00], u32(0))]) }), /core module sections/],
    [provider({ ...base, globals: vec([[0x7f, 0x00, 0x41, 0x00, 0x0b]]) }), /core module sections/],
    [provider({ ...base, tables: vec([[0x70, 0x00, 0x00]]) }), /core module sections/],
    [provider({ ...base, exports: undefined }), /core module sections/],
    [provider(exportsWith(mem, get, cat(str("again"), [0x00], u32(0)))), /not exactly two core exports/],
    [provider({ ...base, exports: cat(vec([mem, get]), [0x00]) }), /trailing bytes in the core export section/],
    [provider(exportsWith(cat(str("memory"), [0x00], u32(0)), get)), /'memory' is not memory 0/],
    [provider(exportsWith(mem, cat(str("get"), [0x02], u32(0)))), /'get' is not function 0/],
    [provider(exportsWith(mem, cat(str("got"), [0x00], u32(0)))), /'get' is not function 0/],
    [provider({ ...base, types: twoTypes }), /type section/],
    [provider({ ...base, functions: vec([u32(0), u32(0)]) }), /function section/],
    [provider({ ...base, dataCount: u32(2) }), /data count/],
    [provider({ ...base, memories: vec([[0x00, 0x01], [0x00, 0x01]]) }), /exactly one memory/],
    [provider({ ...base, memories: vec([[0x03, 0x01, 0x01]]) }), /shared, 64-bit/],
    [provider({ ...base, memories: vec([[0x04, 0x01]]) }), /shared, 64-bit/],
    [provider({ ...base, memories: vec([[0x01, 0x02, 0x01]]) }), /maximum below/],
    [provider({ ...base, memories: vec([cat([0x00], u32(65537))]) }), /larger than 4 GiB/],
    [provider({ ...base, memories: cat(vec([[0x00, 0x01]]), [0x00]) }), /trailing bytes in the memory section/],
    [provider({ ...base, memories: vec([[0x00, 0x81, 0x00]]) }), /shortest form/],
    [provider({ ...base, code: vec([cat(u32(6), [0x01, 0x01, 0x7f, 0x41, 0x00, 0x0b])]) }), /without locals/],
    [provider({ ...base, code: vec([cat(u32(4), [0x00, 0x41, 0x04, 0x0b])]) }), /without locals/],
    [provider({ ...base, data: vec([cat([0x00, 0x41, 0x00, 0x0b], u32(1), [0]), cat([0x00, 0x41, 0x00, 0x0b], u32(1), [0])]) }), /exactly one data segment/],
    [provider({ ...base, data: vec([cat([0x00, 0x41, 0x08, 0x0b], u32(3), Buffer.from("abc"))]) }), /active at/],
    [provider({ ...base, data: cat(segment(header(8, 0, 8)), [0x00]) }), /trailing bytes in the data section/],
    [provider({ ...base, data: segment(Buffer.alloc(70000)) }), /does not fit/],
    [cat([0x00, 0x61, 0x73, 0x6d, 0x0e, 0x00, 0x01, 0x00], provider().subarray(8)), /not a component/],
    [provider(base, { customs: [["something-else", Buffer.alloc(0)]] }), /custom section 'something-else'/],
    [cat(provider(), section(11, vec([]))), /component sections/],
    [provider(base, { sections: { instantiate: vec([cat([0x00], u32(0), u32(1), str("x"), [0x12], u32(0))]) } }), /core instance is not/],
    [provider(base, { sections: { aliasMemory: vec([cat([0x00, 0x02, 0x01], u32(0), str("mem"))]) } }), /first alias/],
    [provider(base, { sections: { types: vec([[0x70, 0x7d], [0x43, 0x00, 0x00, 0x00]]) } }), /types are not/],
    [provider(base, { sections: { aliasGet: vec([cat([0x00, 0x00, 0x01], u32(0), str("got"))]) } }), /second alias/],
    [provider(base, { sections: { lift: vec([cat([0x00, 0x00], u32(0), vec([[0x03, 0x00], [0x04, 0x00]]), u32(1))]) } }), /lift is not/],
    [provider(base, { sections: { lift: vec([cat([0x00, 0x00], u32(0), vec([[0x03, 0x00], [0x06]]), u32(1))]) } }), /lift is not/],
    [provider(base, { sections: { instance: vec([cat([0x01], vec([cat([0x00], str("wit-pkg"), [0x01], u32(0))]))]) } }), /instance does not export/],
    [provider(base, { sections: { export: vec([cat([0x00], str(EXPORT_NAME), [0x05, 0x00, 0x00]), cat([0x00], str("x"), [0x05, 0x00, 0x00])]) } }), /not exactly one export/],
    [provider(base, { sections: { export: vec([cat([0x02], str(EXPORT_NAME), vec([]), [0x05, 0x00, 0x00])]) } }), /export name has options/],
    [provider(base, { sections: { export: vec([cat([0x00], str(EXPORT_NAME), [0x01, 0x00, 0x00])]) } }), /instance 0 without a type/],
    [provider(base, { sections: { export: vec([cat([0x00], str(EXPORT_NAME), [0x05, 0x00, 0x01, 0x05, 0x00])]) } }), /instance 0 without a type/],
    [provider(base, { sections: { export: cat(exportSection(EXPORT_NAME), [0x00]) } }), /trailing bytes in the export section/],
    [provider(base, { exportName: "cosmonic:agent/tools@0.5.0" }), /provider exports/],
    [provider(base, { sections: { export: vec([cat([0x00], u32(2), [0xc3, 0x28], [0x05, 0x00, 0x00])]) } }), /not valid UTF-8/],
    [provider({ ...base, data: segment(Buffer.alloc(4)) }), /shorter than its 8-byte header/],
    [provider({ ...base, data: segment(header(4, 4, 12)) }), /points into the header/],
    [provider({ ...base, data: segment(header(13, 0, 12)) }), /offset is past the segment/],
    [provider({ ...base, data: segment(header(8, 5, 12)) }), /runs past the segment/],
    [cat(COMPONENT, [0x01]), /unexpected end/],
    [cat(COMPONENT, [0x01, 0xff, 0xff, 0xff, 0xff, 0x7f]), /out of range/],
    [cat(COMPONENT, [0x01, 0x80, 0x80, 0x80, 0x80, 0x80, 0x00]), /too long/],
    [cat(COMPONENT, [0x01, 0x05, 0x00]), /a section runs past the end/],
    [provider(base, { sections: { export: vec([cat([0x00], u32(40))]) } }), /bytes run past the end of their section/],
  ];
  for (const [bytes, pattern] of cases) {
    assert.throws(() => readProvider(bytes), (e) => e instanceof NotStatic && pattern.test(e.message), String(pattern));
  }
  assert.throws(() => readProvider(generateProvider(PACKAGE), { maxPackage: PACKAGE.length - 1 }), Invalid);
  assert.equal(readProvider(generateProvider(PACKAGE), { maxPackage: PACKAGE.length }).length, PACKAGE.length);
});

test("name, producers, and component-name sections are ignored", () => {
  const parts = { ...moduleParts(PACKAGE), customs: [["name", Buffer.alloc(0)], ["producers", Buffer.alloc(0)]] };
  const bytes = provider(parts, { customs: [["component-name", Buffer.alloc(0)]] });
  assert.deepEqual(readProvider(bytes).package, PACKAGE);
});

test("a component composed with wac, around a tool with imports and a nested component, is read statically", () => {
  const found = findDocumentation(COMPOSED);
  assert.equal(found.status, "ok");
  assert.equal(found.version, VERSION);
  assert.deepEqual(found.package, PACKAGE);
});

test("the walk counts every kind of import, instance, alias, and export", () => {
  assert.deepEqual(findDocumentation(compose(undefined, { prefix: PREFIX, base: PREFIX_BASE })).package, PACKAGE);
  // Off by one in either index space, and the chain no longer resolves.
  assert.equal(findDocumentation(compose(undefined, { prefix: PREFIX, base: { ...PREFIX_BASE, instances: 4 } })).status, "not-static");
  assert.equal(findDocumentation(compose(undefined, { prefix: PREFIX, base: { ...PREFIX_BASE, components: 2 } })).status, "not-static");
  // Integers outside the provider may be padded, as WebAssembly allows.
  assert.equal(findDocumentation(compose(undefined, { index: Buffer.from([0x81, 0x00]) })).status, "ok");
});

// One vector per check on the way from the export to the provider.
test("each check on the export and its chain has a vector that trips it", () => {
  const p = generateProvider(PACKAGE);
  const later = `${INTERFACE}@0.5.1`;
  const inlineFirst = [[5, vec([cat([0x01], vec([]))])]];
  const importedComponent = [[10, vec([cat([0x00], str("k"), [0x04], u32(0))])]];
  const status = (bytes, expected, pattern) => {
    const r = findDocumentation(bytes);
    assert.equal(r.status, expected, `${pattern}: ${r.reason}`);
    if (pattern) assert.match(r.reason, pattern);
  };
  status(cat(COMPONENT, section(4, p)), "absent");
  status(compose(p, { extraExports: [cat([0x00], str(later), [0x05], u32(1), [0x00])] }), "invalid", /2 tool-documentation exports/);
  status(compose(p, { name: INTERFACE }), "invalid", /no version/);
  assert.deepEqual(findDocumentation(compose(p, { name: later })), { status: "unsupported-version", version: "0.5.1" });
  status(compose(p, { sort: [0x01] }), "invalid", /not an instance/);
  status(compose(p, { options: true }), "not-static", /export name has options/);
  status(compose(p, { typed: true }), "not-static", /type ascription/);
  status(compose(p, { index: u32(0) }), "not-static", /not an alias of an instance export/);
  status(compose(p, { index: u32(7) }), "not-static", /not an alias of an instance export/);
  status(compose(p, { aliasName: "other" }), "not-static", /another name/);
  status(compose(p, { prefix: inlineFirst, base: { instances: 1, components: 0 }, alias: cat([0x05, 0x00], u32(0), str(EXPORT_NAME)) }), "not-static", /not an instantiated component/);
  status(compose(p, { args: true }), "not-static", /with arguments/);
  status(compose(p, { prefix: importedComponent, base: { instances: 0, components: 1 }, instantiate: cat([0x00], u32(0), vec([])) }), "not-static", /not defined in this component/);
  status(compose(generateProvider(PACKAGE, { version: "0.4.5" })), "not-static", /different name/);
  status(compose(provider({ ...moduleParts(PACKAGE), types: twoTypes })), "not-static", /type section/);
  status(compose(p), "ok");
});

test("each malformed outer section has a vector that trips it", () => {
  const p = generateProvider(PACKAGE);
  const cases = [
    [[10, vec([cat([0x03], str("a"), [0x05], u32(0))])], /unknown name encoding/],
    [[10, vec([cat([0x00], str("a"), [0x00, 0x10], u32(0))])], /unknown core extern/],
    [[10, vec([cat([0x00], str("a"), [0x02, 0x00], u32(0))])], /value imports/],
    [[10, vec([cat([0x00], str("a"), [0x03, 0x02])])], /unknown type bound/],
    [[10, vec([cat([0x00], str("a"), [0x06], u32(0))])], /unknown extern kind/],
    [[10, cat(vec([cat([0x00], str("a"), [0x05], u32(0))]), [0x00])], /trailing bytes in an import section/],
    [[5, vec([[0x02]])], /unknown instance expression/],
    [[5, cat(vec([cat([0x01], vec([]))]), [0x00])], /trailing bytes in an instance section/],
    [[6, vec([cat([0x05, 0x03], u32(0))])], /unknown alias target/],
    [[6, cat(vec([cat([0x04, 0x02], u32(1), u32(0))]), [0x00])], /trailing bytes in an alias section/],
    [[11, vec([cat([0x00], str("a"), [0x05], u32(0), [0x02])])], /unknown export type tag/],
    [[11, cat(vec([cat([0x00], str("a"), [0x05], u32(0), [0x00])]), [0x00])], /trailing bytes in an export section/],
    [[10, cat(u32(0xffff))], /count larger than the section/],
    [[10, vec([cat([0x00], u32(2), [0xff, 0xfe], [0x05], u32(0))])], /not valid UTF-8/],
  ];
  for (const [prefix, pattern] of cases) {
    const r = findDocumentation(compose(p, { prefix: [prefix] }));
    assert.equal(r.status, "not-static", String(pattern));
    assert.match(r.reason, pattern);
  }
});

// Each walk budget, at the smallest value that reads the fixture and one
// below it. Running out of a walk budget means not read statically.
test("each walk budget holds at its boundary and fails as not-static below it", () => {
  const smallest = (key) => {
    let lo = 0;
    let hi = BUDGETS[key];
    while (lo < hi) {
      const mid = Math.floor((lo + hi) / 2);
      if (findDocumentation(COMPOSED, { budgets: { [key]: mid } }).status === "ok") hi = mid;
      else lo = mid + 1;
    }
    return lo;
  };
  const reasons = {
    componentBytes: /component byte budget/,
    sections: /section budget/,
    items: /item budget/,
    nameBytes: /name budget/,
    allocation: /allocation budget/,
  };
  for (const [key, pattern] of Object.entries(reasons)) {
    const n = smallest(key);
    assert.ok(n > 0 && n < BUDGETS[key], key);
    assert.equal(findDocumentation(COMPOSED, { budgets: { [key]: n } }).status, "ok", key);
    const below = findDocumentation(COMPOSED, { budgets: { [key]: n - 1 } });
    assert.equal(below.status, "not-static", key);
    assert.match(below.reason, pattern);
  }
  assert.equal(smallest("componentBytes"), COMPOSED.length);
  assert.throws(() => readProvider(generateProvider(PACKAGE), { budgets: { componentBytes: 10 } }), /component byte budget/);
});

test("a package over the bound is invalid, not merely unread", () => {
  assert.equal(findDocumentation(COMPOSED, { maxPackage: PACKAGE.length - 1 }).status, "invalid");
  assert.equal(findDocumentation(COMPOSED, { maxPackage: PACKAGE.length }).status, "ok");
});
