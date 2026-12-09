import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { readVersion } from "./build.mjs";
import {
  BUDGETS, EXPORT_NAME, INTERFACE, Invalid, MAX_PACKAGE, MIN_BOUND, NotStatic, VERSION,
  buildModule, buildProvider, cat, findDocumentation, generateProvider, moduleParts, readProvider,
  section, str, u32, vec,
} from "./tool-documentation.mjs";

const fixture = (name) => readFileSync(new URL(`fixtures/tool-documentation/${name}`, import.meta.url));
const PACKAGE = fixture("package.wasm");
const COMPONENT = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x0d, 0x00, 0x01, 0x00]);

// wasm-tools 1.258.0's encoding of the recipe's provider for the bytes "abc",
// with its name sections stripped.
const GOLDEN_ABC = [
  "0061736d0d00010001450061736d010000000105016000017f0302010005030100010710",
  "02066d656d6f727902000367657400000a0601040041000b0b11010041000b0b08000000",
  "03000000616263020401000000060c0100020100066d656d6f7279070702707d40000000",
  "0609010000010003676574080801000000010300010512010101000b7769742d7061636b",
  "61676501000b2d010027636f736d6f6e69633a6167656e742f746f6f6c2d646f63756d65",
  "6e746174696f6e40302e342e37050000",
].join("");

const notStatic = (bytes, pattern) => assert.throws(() => readProvider(bytes), (e) => e instanceof NotStatic && pattern.test(e.message));
const provider = (parts, opts) => buildProvider(buildModule(parts), opts);
const module = (pkg = PACKAGE) => moduleParts(pkg);
const getterBody = cat(u32(4), [0x00, 0x41, 0x00, 0x0b]);
const voidBody = (...code) => cat(u32(code.length + 2), [0x00, ...code, 0x0b]);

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
function compose(providerBytes, { name = EXPORT_NAME, extraExport, direct = false, args = false } = {}) {
  const instantiate = cat([0x00], u32(0), args ? vec([cat(str("x"), [0x04], u32(0))]) : vec([]));
  const exports = [cat([0x00], str(name), [0x05], u32(direct ? 0 : 1), [0x00])];
  if (extraExport) exports.push(cat([0x00], str(extraExport), [0x05], u32(1), [0x00]));
  return cat(
    COMPONENT,
    section(4, providerBytes),
    section(5, vec([instantiate])),
    section(6, vec([cat([0x05, 0x00], u32(0), str(name))])),
    section(11, vec(exports)),
  );
}

test("the script writes the package version it lives beside", () => {
  assert.equal(readVersion(new URL("../../../wit/cosmonic-agent", import.meta.url).pathname, "agent"), VERSION);
  assert.equal(EXPORT_NAME, `${INTERFACE}@${VERSION}`);
  assert.equal(MAX_PACKAGE, 1048576);
  assert.equal(MIN_BOUND, 262144);
});

test("the generated provider matches wasm-tools' encoding of the recipe", () => {
  assert.equal(provider(module(Buffer.from("abc"))).toString("hex"), GOLDEN_ABC);
});

test("a static read and a call return the same bytes", async () => {
  const read = readProvider(generateProvider(PACKAGE));
  assert.deepEqual(read.package, PACKAGE);
  assert.equal(read.offset, 8);
  assert.deepEqual(await call(module()), PACKAGE);

  const large = cat(COMPONENT, Buffer.alloc(70000, 7));
  const parts = module(large);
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
    ...module(),
    types: vec([[0x60, 0x00, 0x01, 0x7f], [0x60, 0x00, 0x00]]),
    functions: vec([u32(0), u32(1)]),
    start: u32(1),
    // i32.const 0, i32.const 48, i32.store: the header now points 40 bytes in.
    code: vec([getterBody, voidBody(0x41, 0x00, 0x41, 0x30, 0x36, 0x02, 0x00)]),
  };
  assert.ok(WebAssembly.validate(buildModule(parts)));
  assert.notDeepEqual(await call(parts), PACKAGE);
  notStatic(provider(parts), /core module sections/);
});

test("a second exported function is not read statically", () => {
  const parts = {
    ...module(),
    types: vec([[0x60, 0x00, 0x01, 0x7f], [0x60, 0x00, 0x00]]),
    functions: vec([u32(0), u32(1)]),
    exports: vec([cat(str("memory"), [0x02], u32(0)), cat(str("get"), [0x00], u32(0)), cat(str("poke"), [0x00], u32(1))]),
    code: vec([getterBody, voidBody(0x41, 0x00, 0x41, 0x30, 0x36, 0x02, 0x00)]),
  };
  assert.ok(WebAssembly.validate(buildModule(parts)));
  notStatic(provider(parts), /type section/);
});

test("a data segment larger than the memory is not read statically", async () => {
  const pkg = cat(COMPONENT, Buffer.alloc(70000));
  const parts = { ...module(pkg), memories: vec([[0x00, 0x01]]) };
  assert.ok(WebAssembly.validate(buildModule(parts)));
  await assert.rejects(WebAssembly.instantiate(buildModule(parts)));
  notStatic(provider(parts), /does not fit/);
});

test("every other departure from the shape is not read statically", () => {
  const base = module();
  const cases = [
    [{ ...base, imports: vec([cat(str("env"), str("f"), [0x00], u32(0))]) }, /core module sections/],
    [{ ...base, globals: vec([[0x7f, 0x00, 0x41, 0x00, 0x0b]]) }, /core module sections/],
    [{ ...base, tables: vec([[0x70, 0x00, 0x00]]) }, /core module sections/],
    [{ ...base, memories: vec([[0x03, 0x01, 0x01]]) }, /shared/],
    [{ ...base, memories: vec([[0x04, 0x01]]) }, /shared, 64-bit/],
    [{ ...base, code: vec([cat(u32(6), [0x01, 0x01, 0x7f, 0x41, 0x00, 0x0b])]) }, /without locals/],
    [{ ...base, code: vec([cat(u32(4), [0x00, 0x41, 0x04, 0x0b])]) }, /i32.const 0/],
    [{ ...base, data: vec([cat([0x00, 0x41, 0x08, 0x0b], u32(3), Buffer.from("abc"))]) }, /active at/],
    [{ ...base, data: vec([cat([0x00, 0x41, 0x00, 0x0b], u32(4), Buffer.alloc(4))]) }, /8-byte header/],
    [{ ...base, data: vec([cat([0x00, 0x41, 0x00, 0x0b], u32(12), Buffer.from([8, 0, 0, 0, 9, 0, 0, 0, 1, 2, 3, 4]))]) }, /within the segment/],
    [{ ...base, data: vec([cat([0x00, 0x41, 0x00, 0x0b], u32(12), Buffer.from([4, 0, 0, 0, 4, 0, 0, 0, 1, 2, 3, 4]))]) }, /within the segment/],
    [{ ...base, data: vec([cat([0x00, 0x41, 0x00, 0x0b], u32(8), Buffer.from([0xff, 0xff, 0xff, 0xff, 2, 0, 0, 0]))]) }, /within the segment/],
    [{ ...base, dataCount: u32(2) }, /data count/],
    [{ ...base, customs: [["metadata.code.branch_hint", Buffer.alloc(1)]] }, /custom section/],
  ];
  for (const [parts, pattern] of cases) notStatic(provider(parts), pattern);

  const realloc = vec([cat([0x00, 0x00], u32(0), vec([[0x03, 0x00], [0x04, 0x00]]), u32(1))]);
  notStatic(provider(base, { lift: realloc }), /memory 0 alone/);
  const asyncLift = vec([cat([0x00, 0x00], u32(0), vec([[0x03, 0x00], [0x06]]), u32(1))]);
  notStatic(provider(base, { lift: asyncLift }), /memory 0 alone/);
  notStatic(provider(base, { customs: [["something-else", Buffer.alloc(0)]] }), /custom section/);
  notStatic(provider(base, { exportName: "cosmonic:agent/tools@0.4.7" }), /the export is/);
  notStatic(cat(provider(base), section(11, vec([]))), /component sections/);
});

test("name, producers, and component-name sections are ignored", () => {
  const parts = { ...module(), customs: [["name", Buffer.alloc(0)], ["producers", Buffer.alloc(0)]] };
  const bytes = provider(parts, { customs: [["component-name", Buffer.alloc(0)]] });
  assert.deepEqual(readProvider(bytes).package, PACKAGE);
});

test("a package over the bound is invalid, not merely unread", () => {
  assert.throws(() => readProvider(generateProvider(PACKAGE), { maxPackage: PACKAGE.length - 1 }), Invalid);
  assert.equal(findDocumentation(compose(generateProvider(PACKAGE)), { maxPackage: 10 }).status, "invalid");
});

test("a component composed with wac is read statically", () => {
  const found = findDocumentation(fixture("composed.wasm"));
  assert.equal(found.status, "ok");
  assert.equal(found.version, VERSION);
  assert.deepEqual(found.package, PACKAGE);
});

test("the export is found only along the composed chain", () => {
  const p = generateProvider(PACKAGE);
  assert.deepEqual(findDocumentation(compose(p)).package, PACKAGE);
  assert.equal(findDocumentation(compose(p, { direct: true })).status, "not-static");
  assert.equal(findDocumentation(compose(p, { args: true })).status, "not-static");
  const withStart = provider({
    ...module(),
    types: vec([[0x60, 0x00, 0x01, 0x7f], [0x60, 0x00, 0x00]]),
    functions: vec([u32(0), u32(1)]),
    start: u32(1),
    code: vec([getterBody, voidBody()]),
  });
  assert.equal(findDocumentation(compose(withStart)).status, "not-static");
});

test("absent, unsupported, and duplicate exports are told apart", () => {
  const p = generateProvider(PACKAGE);
  assert.equal(findDocumentation(cat(COMPONENT, section(4, p))).status, "absent");
  const later = `${INTERFACE}@0.4.8`;
  assert.deepEqual(findDocumentation(compose(generateProvider(PACKAGE, { version: "0.4.8" }), { name: later })), {
    status: "unsupported-version",
    version: "0.4.8",
  });
  assert.equal(findDocumentation(compose(p, { extraExport: later })).status, "invalid");
});

test("counts larger than their section stop the walk before reading them", () => {
  const huge = cat(COMPONENT, section(10, cat(u32(0xffffffff))));
  assert.equal(findDocumentation(huge).status, "not-static");
  assert.ok(BUDGETS.items > 0 && BUDGETS.sections > 0);
});
