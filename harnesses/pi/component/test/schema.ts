/*
 * Test the schema text helpers with Node's test runner: minifying keeps every
 * token as written, and removing size and range keywords touches only
 * keywords in a schema position. Registers tests; no main.
 */

import assert from 'node:assert/strict';
import { test } from 'node:test';

import { minified, withoutLimits } from '../../../shared/js/schema.ts';

test('minifying keeps strings, key order and numbers as written', () => {
    const schema = '{\n  "z a": {"enum": ["a \\" b", "$$", "$&"]},\n  "const": 9007199254740993, "a": 1.50 }';
    assert.equal(minified(schema), '{"z a":{"enum":["a \\" b","$$","$&"]},"const":9007199254740993,"a":1.50}');
});

test('limits are removed only where they are keywords', () => {
    const schema = `{ "type": "object", "maxProperties": 3,
        "properties": {
            "maxLength": { "type": "string", "maxLength": 80, "enum": ["minimum"] },
            "n": { "type": "integer", "minimum": 0, "maximum": 9007199254740993, "const": 1.50 },
            "list": { "type": "array", "maxItems": 2, "items": { "type": "string", "minLength": 1 } }
        },
        "anyOf": [ { "required": ["n"], "minProperties": 1 } ]
    }`;
    assert.equal(
        withoutLimits(schema),
        '{"type":"object","properties":{"maxLength":{"type":"string","enum":["minimum"]},' +
            '"n":{"type":"integer","const":1.50},' +
            '"list":{"type":"array","items":{"type":"string"}}},"anyOf":[{"required":["n"]}]}',
    );
});

test('a schema with no limits, with minContains or maxContains, or that is not JSON, gives null', () => {
    assert.equal(withoutLimits('{"type":"object"}'), null);
    // Removing these would turn "forbid 1" into "require 1".
    assert.equal(
        withoutLimits('{"type":"array","maxItems":3,"contains":{"const":1},"minContains":0,"maxContains":0}'),
        null,
    );
    assert.equal(withoutLimits('{not json'), null);
});
