// Generates and recognizes the provider that carries a typed tool's
// documentation: a component that exports cosmonic:agent/tool-documentation
// and returns the tool's binary WIT package as constant data. The shape it
// writes and the shape it accepts are the ones in
// wit/cosmonic-agent/docs/features/tool-documentation/CONFORMANCE.md, section 4.
//
//   node .github/scripts/wit/tool-documentation.mjs generate <package.wasm> -o <provider.wasm>
//   node .github/scripts/wit/tool-documentation.mjs verify <component.wasm> [--package <package.wasm>] [-o <out.wasm>]
//   node .github/scripts/wit/tool-documentation.mjs verify --provider <provider.wasm> [--package <package.wasm>]
//
// It needs only Node. It does not validate WebAssembly; run
// `wasm-tools validate` on what it writes and on what it reads.
import { readFileSync, realpathSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

export const INTERFACE = "cosmonic:agent/tool-documentation";
// The cosmonic:agent version this script writes. A test checks it against the
// package declaration in wit/cosmonic-agent.
export const VERSION = "0.4.7";
export const EXPORT_NAME = `${INTERFACE}@${VERSION}`;

// 1 MiB is 1,048,576 bytes. No host accepts a longer package, and every host
// accepts one of up to 256 KiB.
export const MAX_PACKAGE = 1048576;
export const MIN_BOUND = 262144;
export const HEADER = 8;
const PAGE = 65536;

// Budgets for walking a composed component. Exceeding one means the shape is
// not recognized.
export const BUDGETS = { sections: 100000, items: 1000000, nameBytes: 65536 };

const COMPONENT = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x0d, 0x00, 0x01, 0x00]);
const MODULE = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
const MODULE_CUSTOM = new Set(["name", "producers"]);
const COMPONENT_CUSTOM = new Set(["component-name", "producers"]);

// ---- Encoding --------------------------------------------------------------

export const cat = (...parts) => Buffer.concat(parts.map((p) => (Buffer.isBuffer(p) ? p : Buffer.from(p))));

export function u32(n) {
  if (!Number.isInteger(n) || n < 0 || n > 0xffffffff) throw new Error(`not a u32: ${n}`);
  const out = [];
  do {
    let b = n & 0x7f;
    n = Math.floor(n / 128);
    if (n) b |= 0x80;
    out.push(b);
  } while (n);
  return Buffer.from(out);
}

const le32 = (n) => {
  const b = Buffer.alloc(4);
  b.writeUInt32LE(n);
  return b;
};
export const str = (s) => cat(u32(Buffer.byteLength(s)), Buffer.from(s, "utf8"));
export const section = (id, body) => cat([id], u32(body.length), body);
export const vec = (items) => cat(u32(items.length), ...items);

// The core module of the provider, as section bodies, so a test can change one.
export function moduleParts(pkg) {
  const data = cat(le32(HEADER), le32(pkg.length), pkg);
  const pages = Math.max(1, Math.ceil(data.length / PAGE));
  return {
    types: vec([[0x60, 0x00, 0x01, 0x7f]]),
    functions: vec([u32(0)]),
    memories: vec([cat([0x00], u32(pages))]),
    exports: vec([cat(str("memory"), [0x02], u32(0)), cat(str("get"), [0x00], u32(0))]),
    code: vec([cat(u32(4), [0x00, 0x41, 0x00, 0x0b])]),
    data: vec([cat([0x00, 0x41, 0x00, 0x0b], u32(data.length), data)]),
  };
}

const MODULE_ORDER = [
  ["types", 1], ["imports", 2], ["functions", 3], ["tables", 4], ["memories", 5], ["globals", 6],
  ["exports", 7], ["start", 8], ["elements", 9], ["dataCount", 12], ["code", 10], ["data", 11],
];

export function buildModule(parts) {
  const sections = MODULE_ORDER.filter(([k]) => parts[k]).map(([k, id]) => section(id, parts[k]));
  const customs = (parts.customs ?? []).map(([name, body]) => section(0, cat(str(name), body)));
  return cat(MODULE, ...sections, ...customs);
}

// The component sections after the core module. Each is fixed but the export.
const INSTANTIATE = vec([cat([0x00], u32(0), u32(0))]);
const ALIAS_MEMORY = vec([cat([0x00, 0x02, 0x01], u32(0), str("memory"))]);
const TYPES = vec([[0x70, 0x7d], [0x40, 0x00, 0x00, 0x00]]);
const ALIAS_GET = vec([cat([0x00, 0x00, 0x01], u32(0), str("get"))]);
const LIFT = vec([cat([0x00, 0x00], u32(0), vec([[0x03, 0x00]]), u32(1))]);
const INSTANCE = vec([cat([0x01], vec([cat([0x00], str("wit-package"), [0x01], u32(0))]))]);
const exportSection = (name) => vec([cat([0x00], str(name), [0x05], u32(0), [0x00])]);

export function buildProvider(module, { exportName = EXPORT_NAME, lift = LIFT, customs = [] } = {}) {
  return cat(
    COMPONENT,
    section(1, module),
    section(2, INSTANTIATE),
    section(6, ALIAS_MEMORY),
    section(7, TYPES),
    section(6, ALIAS_GET),
    section(8, lift),
    section(5, INSTANCE),
    section(11, exportSection(exportName)),
    ...customs.map(([name, body]) => section(0, cat(str(name), body))),
  );
}

export function generateProvider(pkg, { version = VERSION } = {}) {
  if (!Buffer.isBuffer(pkg)) pkg = Buffer.from(pkg);
  if (pkg.length > MAX_PACKAGE) throw new Error(`the package is ${pkg.length} bytes; no host accepts more than ${MAX_PACKAGE}`);
  if (pkg.length < COMPONENT.length || !pkg.subarray(0, COMPONENT.length).equals(COMPONENT)) {
    throw new Error("not a binary WIT package: encode it with `wasm-tools component wit <dir> --wasm`");
  }
  return buildProvider(buildModule(moduleParts(pkg)), { exportName: `${INTERFACE}@${version}` });
}

// ---- Reading ---------------------------------------------------------------

// The shape is not one a host may read statically. The host may still call the
// export after approval, or use no docs.
export class NotStatic extends Error {}
// The provider has the static shape, but what it holds is invalid.
export class Invalid extends Error {}

const no = (msg) => {
  throw new NotStatic(msg);
};

class Reader {
  constructor(buf, start = 0, end = buf.length, budget = { items: BUDGETS.items }) {
    Object.assign(this, { buf, pos: start, end, budget });
  }
  done() {
    return this.pos >= this.end;
  }
  u8() {
    if (this.pos >= this.end) no("unexpected end");
    return this.buf[this.pos++];
  }
  u32() {
    let result = 0;
    for (let i = 0, shift = 1; i < 5; i++, shift *= 128) {
      const b = this.u8();
      result += (b & 0x7f) * shift;
      if (!(b & 0x80)) {
        if (result > 0xffffffff) no("integer out of range");
        return result;
      }
    }
    return no("integer too long");
  }
  take(n) {
    if (n > this.end - this.pos) no("length past the end");
    const out = this.buf.subarray(this.pos, this.pos + n);
    this.pos += n;
    return out;
  }
  sub(n) {
    if (n > this.end - this.pos) no("length past the end");
    const r = new Reader(this.buf, this.pos, this.pos + n, this.budget);
    this.pos += n;
    return r;
  }
  string() {
    const n = this.u32();
    if (n > BUDGETS.nameBytes) no("name over budget");
    return this.take(n).toString("utf8");
  }
  // A count, checked against the bytes left before anything is read for it.
  count() {
    const n = this.u32();
    if (n > this.end - this.pos) no("count larger than the section");
    this.budget.items -= n;
    if (this.budget.items < 0) no("item budget exceeded");
    return n;
  }
  rest() {
    return this.take(this.end - this.pos);
  }
  expect(bytes, what) {
    if (!this.take(bytes.length).equals(Buffer.from(bytes))) no(what);
  }
}

function sections(r, budget = BUDGETS.sections) {
  const out = [];
  while (!r.done()) {
    if (--budget < 0) no("section budget exceeded");
    const id = r.u8();
    out.push({ id, body: r.sub(r.u32()) });
  }
  return out;
}

function withoutCustoms(list, allowed) {
  return list.filter(({ id, body }) => {
    if (id !== 0) return true;
    const name = body.string();
    if (!allowed.has(name)) no(`custom section '${name}' is not one a static read ignores`);
    return false;
  });
}

const exact = (s, bytes, what) => {
  if (!s.body.rest().equals(Buffer.from(bytes))) no(what);
};

function readModule(bytes) {
  const r = new Reader(bytes);
  r.expect(MODULE, "not a core module");
  const list = withoutCustoms(sections(r), MODULE_CUSTOM);
  const ids = list.map((s) => s.id);
  const want = ids.includes(12) ? [1, 3, 5, 7, 12, 10, 11] : [1, 3, 5, 7, 10, 11];
  if (ids.join() !== want.join()) no(`core module sections ${ids.join(",")}, expected ${want.join(",")}`);
  const s = Object.fromEntries(list.map((x) => [x.id, x]));

  exact(s[1], [0x01, 0x60, 0x00, 0x01, 0x7f], "the type section is not one () -> i32");
  exact(s[3], [0x01, 0x00], "the function section is not one function of type 0");
  if (s[12]) exact(s[12], [0x01], "the data count is not 1");

  const mem = s[5].body;
  if (mem.count() !== 1) no("not exactly one memory");
  const flags = mem.u8();
  if (flags !== 0x00 && flags !== 0x01) no("memory is shared, 64-bit, or has a custom page size");
  const pages = mem.u32();
  if (flags === 0x01 && mem.u32() < pages) no("memory maximum below its minimum");
  if (pages > 65536) no("memory larger than 4 GiB");
  if (!mem.done()) no("trailing bytes in the memory section");

  const ex = s[7].body;
  if (ex.count() !== 2) no("not exactly two core exports");
  const seen = new Map();
  for (let i = 0; i < 2; i++) seen.set(ex.string(), [ex.u8(), ex.u32()]);
  if (!ex.done()) no("trailing bytes in the export section");
  const memory = seen.get("memory");
  const get = seen.get("get");
  if (!memory || memory[0] !== 0x02 || memory[1] !== 0) no("core export 'memory' is not memory 0");
  if (!get || get[0] !== 0x00 || get[1] !== 0) no("core export 'get' is not function 0");

  exact(s[10], [0x01, 0x04, 0x00, 0x41, 0x00, 0x0b], "the function is not `i32.const 0` without locals");

  const data = s[11].body;
  if (data.count() !== 1) no("not exactly one data segment");
  data.expect([0x00, 0x41, 0x00, 0x0b], "the data segment is not active at `i32.const 0` in memory 0");
  const segment = data.take(data.u32());
  if (!data.done()) no("trailing bytes in the data section");
  if (segment.length > pages * PAGE) no("the data segment does not fit the memory's initial size");
  return segment;
}

// Reads a provider component of exactly the static shape. Returns the package
// bytes as a view into `bytes`; nothing is copied.
export function readProvider(bytes, { maxPackage = MAX_PACKAGE } = {}) {
  const r = new Reader(Buffer.isBuffer(bytes) ? bytes : Buffer.from(bytes));
  r.expect(COMPONENT, "not a component");
  const list = withoutCustoms(sections(r), COMPONENT_CUSTOM);
  const ids = list.map((s) => s.id).join();
  if (ids !== "1,2,6,7,6,8,5,11") no(`component sections ${ids}, expected 1,2,6,7,6,8,5,11`);
  const segment = readModule(list[0].body.rest());
  exact(list[1], INSTANTIATE, "the core instance is not module 0 instantiated with no arguments");
  exact(list[2], ALIAS_MEMORY, "the first alias is not core memory 'memory' of core instance 0");
  exact(list[3], TYPES, "the types are not list<u8> and func() -> list<u8>");
  exact(list[4], ALIAS_GET, "the second alias is not core function 'get' of core instance 0");
  exact(list[5], LIFT, "the lift is not of core function 0 with memory 0 alone, as type 1");
  exact(list[6], INSTANCE, "the instance does not export only 'wit-package' as function 0");

  const ex = list[7].body;
  if (ex.count() !== 1) no("not exactly one export");
  if (ex.u8() !== 0x00) no("export name with options");
  const name = ex.string();
  ex.expect([0x05, 0x00, 0x00], "the export is not instance 0 without a type");
  if (!ex.done()) no("trailing bytes in the export section");
  if (!name.startsWith(`${INTERFACE}@`)) no(`the export is '${name}'`);

  if (segment.length < HEADER) no("the data segment is shorter than its 8-byte header");
  const offset = segment.readUInt32LE(0);
  const length = segment.readUInt32LE(4);
  if (offset < HEADER || offset > segment.length || length > segment.length - offset) {
    no("the header's offset and length do not lie within the segment after the header");
  }
  if (length > maxPackage) throw new Invalid(`the package is ${length} bytes, over the bound of ${maxPackage}`);
  return { name, version: name.slice(INTERFACE.length + 1), offset, length, package: segment.subarray(offset, offset + length) };
}

// ---- Finding the provider in a composed component -------------------------

function externName(r) {
  const tag = r.u8();
  if (tag > 0x02) no("unknown name encoding");
  const name = r.string();
  if (tag === 0x02) for (let n = r.count(); n > 0; n--) (r.u8(), r.string());
  return name;
}

// Returns 0x05 for instance, 0x04 for component, and so on; core sorts as 0x100 + core sort.
function sort(r) {
  const b = r.u8();
  return b === 0x00 ? 0x100 + r.u8() : b;
}

function externDesc(r) {
  const kind = r.u8();
  if (kind === 0x00) r.expect([0x11], "unknown core extern");
  else if (kind === 0x02) no("value imports are not supported");
  else if (kind === 0x03) {
    const bound = r.u8();
    if (bound === 0x00) r.u32();
    else if (bound !== 0x01) no("unknown type bound");
    return kind;
  } else if (kind > 0x05) no("unknown extern kind");
  r.u32();
  return kind;
}

// What a composed component says about its tool documentation:
//   ok                   the package, read statically
//   absent               no tool-documentation export
//   unsupported-version  one, at a version not in `versions`; counts as absent
//   invalid              more than one, not an instance, or over the bound
//   not-static           one, of a shape this reader does not read
export function findDocumentation(bytes, { versions = [VERSION], maxPackage = MAX_PACKAGE } = {}) {
  try {
    return find(Buffer.isBuffer(bytes) ? bytes : Buffer.from(bytes), versions, maxPackage);
  } catch (err) {
    if (err instanceof NotStatic) return { status: "not-static", reason: err.message };
    if (err instanceof Invalid) return { status: "invalid", reason: err.message };
    throw err;
  }
}

function find(bytes, versions, maxPackage) {
  const r = new Reader(bytes);
  r.expect(COMPONENT, "not a component");
  const instances = [];
  const components = [];
  const exports = [];
  for (const { id, body } of sections(r)) {
    if (id === 4) components.push({ inline: body.rest() });
    else if (id === 10) {
      for (let n = body.count(); n > 0; n--) {
        externName(body);
        const kind = externDesc(body);
        if (kind === 0x05) instances.push({ kind: "import" });
        if (kind === 0x04) components.push({});
      }
    } else if (id === 5) {
      for (let n = body.count(); n > 0; n--) {
        const tag = body.u8();
        if (tag === 0x00) {
          const component = body.u32();
          const args = body.count();
          for (let a = args; a > 0; a--) (body.string(), sort(body), body.u32());
          instances.push({ kind: "instantiate", component, args });
        } else if (tag === 0x01) {
          for (let e = body.count(); e > 0; e--) (externName(body), sort(body), body.u32());
          instances.push({ kind: "exports" });
        } else no("unknown instance expression");
      }
    } else if (id === 6) {
      for (let n = body.count(); n > 0; n--) {
        const s = sort(body);
        const target = body.u8();
        let from, name;
        if (target === 0x00 || target === 0x01) (from = body.u32()), (name = body.string());
        else if (target === 0x02) (body.u32(), body.u32());
        else no("unknown alias target");
        if (s === 0x05) instances.push({ kind: target === 0x00 ? "alias" : "other", from, name });
        if (s === 0x04) components.push({});
      }
    } else if (id === 11) {
      for (let n = body.count(); n > 0; n--) {
        const name = externName(body);
        const s = sort(body);
        const index = body.u32();
        const typed = body.u8();
        if (typed === 0x01) externDesc(body);
        else if (typed !== 0x00) no("unknown export type tag");
        if (s === 0x05) instances.push({ kind: "export" });
        if (s === 0x04) components.push({});
        exports.push({ name, sort: s, index });
      }
    }
  }

  const docs = exports.filter((e) => e.name === INTERFACE || e.name.startsWith(`${INTERFACE}@`));
  if (docs.length === 0) return { status: "absent" };
  if (docs.length > 1) throw new Invalid(`${docs.length} tool-documentation exports`);
  const [doc] = docs;
  const version = doc.name.slice(INTERFACE.length + 1);
  if (!versions.includes(version)) return { status: "unsupported-version", version };
  if (doc.sort !== 0x05) throw new Invalid("the tool-documentation export is not an instance");

  const alias = instances[doc.index];
  if (alias?.kind !== "alias" || alias.name !== doc.name) no("the export is not an alias of the same name");
  const made = instances[alias.from];
  if (made?.kind !== "instantiate" || made.args !== 0) no("the aliased instance is not a component instantiated with no arguments");
  const component = components[made.component];
  if (!component?.inline) no("the instantiated component is not defined in this component");
  const provider = readProvider(component.inline, { maxPackage });
  if (provider.name !== doc.name) no("the provider exports a different name");
  return { status: "ok", ...provider };
}

// ---- Command line ----------------------------------------------------------

function args(argv) {
  const out = { _: [] };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "-o" || a === "--out") out.out = argv[++i];
    else if (a === "--package") out.package = argv[++i];
    else if (a === "--provider") out.provider = true;
    else out._.push(a);
  }
  return out;
}

function main(argv) {
  const [command, ...rest] = argv;
  const a = args(rest);
  if (command === "generate" && a._.length === 1 && a.out) {
    const provider = generateProvider(readFileSync(a._[0]));
    writeFileSync(a.out, provider);
    console.log(`wrote ${a.out} (${provider.length} bytes, exports ${EXPORT_NAME})`);
    return 0;
  }
  if (command === "verify" && a._.length === 1) {
    const bytes = readFileSync(a._[0]);
    let result;
    if (a.provider) {
      try {
        result = { status: "ok", ...readProvider(bytes) };
      } catch (err) {
        if (!(err instanceof NotStatic || err instanceof Invalid)) throw err;
        result = { status: err instanceof Invalid ? "invalid" : "not-static", reason: err.message };
      }
    } else result = findDocumentation(bytes);
    const { package: pkg, ...summary } = result;
    console.log(JSON.stringify(summary));
    if (result.status !== "ok") return 1;
    if (a.package && !pkg.equals(readFileSync(a.package))) {
      console.error(`the embedded package differs from ${a.package}`);
      return 1;
    }
    if (a.out) writeFileSync(a.out, pkg);
    return 0;
  }
  console.error("usage: tool-documentation.mjs generate <package.wasm> -o <provider.wasm>");
  console.error("       tool-documentation.mjs verify [--provider] <component.wasm> [--package <package.wasm>] [-o <out.wasm>]");
  return 2;
}

if (process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  try {
    process.exitCode = main(process.argv.slice(2));
  } catch (err) {
    console.error(`::error::${err.message}`);
    process.exitCode = 1;
  }
}
