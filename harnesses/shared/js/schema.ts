/*
 * A run's schema as text: minified, and without the size and range keywords
 * a provider's constrained decoding often cannot enforce. Both work on the
 * schema's tokens as written, so numbers, key order and strings come out
 * unchanged; nothing is parsed into JavaScript numbers. The driver validates
 * every answer against the full schema.
 *
 * No host imports, so it can be tested under Node.
 */

const LIMITS = new Set([
    'minLength',
    'maxLength',
    'minimum',
    'maximum',
    'exclusiveMinimum',
    'exclusiveMaximum',
    'multipleOf',
    'minItems',
    'maxItems',
    'minProperties',
    'maxProperties',
]);

// Keywords whose removal can narrow a schema rather than widen it: an omitted
// `minContains` means 1, so removing `"minContains": 0` would start requiring
// a match. A schema that carries one is not stripped at all.
const UNSAFE = new Set(['minContains', 'maxContains']);

// Keywords whose value is a schema, or (`items` in older drafts) a list of them.
const SCHEMA = new Set([
    'items',
    'additionalItems',
    'additionalProperties',
    'unevaluatedItems',
    'unevaluatedProperties',
    'contains',
    'propertyNames',
    'not',
    'if',
    'then',
    'else',
]);
// Keywords whose value is a list of schemas.
const SCHEMAS = new Set(['prefixItems', 'allOf', 'anyOf', 'oneOf']);
// Keywords whose value maps names to schemas.
const NAMED = new Set(['properties', 'patternProperties', '$defs', 'definitions', 'dependentSchemas']);

// The schema without the whitespace between tokens. It was checked to be
// JSON when the run was accepted.
export function minified(schema: string): string {
    let out = '';
    let inString = false;
    let escaped = false;
    for (const c of schema) {
        if (inString) {
            out += c;
            if (escaped) {
                escaped = false;
            } else if (c === '\\') {
                escaped = true;
            } else if (c === '"') {
                inString = false;
            }
        } else if (c === '"') {
            inString = true;
            out += c;
        } else if (!/\s/.test(c)) {
            out += c;
        }
    }
    return out;
}

type Raw = { object: [string, Raw][] } | { array: Raw[] } | { token: string };

function parse(text: string): Raw | null {
    let at = 0;
    const ws = () => {
        while (at < text.length && ' \t\n\r'.includes(text[at])) {
            at++;
        }
    };
    const string = (): string | null => {
        if (text[at] !== '"') {
            return null;
        }
        const start = at++;
        while (at < text.length) {
            if (text[at] === '\\') {
                at += 2;
            } else if (text[at++] === '"') {
                return text.slice(start, at);
            }
        }
        return null;
    };
    const value = (): Raw | null => {
        ws();
        const c = text[at];
        if (c === '{') {
            at++;
            const members: [string, Raw][] = [];
            ws();
            if (text[at] === '}') {
                at++;
                return { object: members };
            }
            for (;;) {
                ws();
                const key = string();
                ws();
                if (key === null || text[at++] !== ':') {
                    return null;
                }
                const v = value();
                if (!v) {
                    return null;
                }
                members.push([key, v]);
                ws();
                const next = text[at++];
                if (next === '}') {
                    return { object: members };
                }
                if (next !== ',') {
                    return null;
                }
            }
        }
        if (c === '[') {
            at++;
            const items: Raw[] = [];
            ws();
            if (text[at] === ']') {
                at++;
                return { array: items };
            }
            for (;;) {
                const v = value();
                if (!v) {
                    return null;
                }
                items.push(v);
                ws();
                const next = text[at++];
                if (next === ']') {
                    return { array: items };
                }
                if (next !== ',') {
                    return null;
                }
            }
        }
        if (c === '"') {
            const s = string();
            return s === null ? null : { token: s };
        }
        const start = at;
        while (at < text.length && !',]} \t\n\r'.includes(text[at])) {
            at++;
        }
        return at > start ? { token: text.slice(start, at) } : null;
    };
    const v = value();
    ws();
    return v && at === text.length ? v : null;
}

function write(v: Raw): string {
    if ('token' in v) {
        return v.token;
    }
    if ('array' in v) {
        return `[${v.array.map(write).join(',')}]`;
    }
    return `{${v.object.map(([k, x]) => `${k}:${write(x)}`).join(',')}}`;
}

// Remove the limits from a schema and from the schemas inside it. Keys are
// compared as written: a keyword spelled with escapes is left alone.
function strip(schema: Raw, found: { unsafe: boolean }): boolean {
    if (!('object' in schema)) {
        return false;
    }
    const name = (k: string) => k.slice(1, -1);
    found.unsafe ||= schema.object.some(([k]) => UNSAFE.has(name(k)));
    const before = schema.object.length;
    schema.object = schema.object.filter(([k]) => !LIMITS.has(name(k)));
    let removed = schema.object.length !== before;
    for (const [k, v] of schema.object) {
        const key = name(k);
        if (SCHEMA.has(key)) {
            removed = ('array' in v ? v.array.map((x) => strip(x, found)).some(Boolean) : strip(v, found)) || removed;
        } else if (SCHEMAS.has(key) && 'array' in v) {
            removed = v.array.map((x) => strip(x, found)).some(Boolean) || removed;
        } else if (NAMED.has(key) && 'object' in v) {
            removed = v.object.map(([, s]) => strip(s, found)).some(Boolean) || removed;
        }
    }
    return removed;
}

// The schema, minified, without its size and range keywords, or null when it
// has none to remove, carries a keyword whose removal could narrow it
// (UNSAFE), or is not JSON. Every keyword removed only widens what the schema
// accepts. Only keywords in a schema position are
// removed: a property named `maxLength`, or a value inside `enum`, `const` or
// `default`, stays. For a harness's own retry after invalid-options.
export function withoutLimits(schema: string): string | null {
    const v = parse(schema);
    const found = { unsafe: false };
    return v && strip(v, found) && !found.unsafe ? write(v) : null;
}
