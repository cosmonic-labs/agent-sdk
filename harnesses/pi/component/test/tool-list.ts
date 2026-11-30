/*
 * Test the order Pi offers the host's tools in when it lists them again
 * during a run, with Node's test runner.
 */

import assert from 'node:assert/strict';
import { test } from 'node:test';

import { getCurrentTools, getDeclaredTools } from '@earendil-works/pi-ai';

import { inDeclaredOrder, inStableOrder } from '../../../shared/js/tool-list.ts';

const tools = (...names: string[]) => names.map((name) => ({ name, description: name }));
const names = (list: { name: string }[]) => list.map((t) => t.name);

test('a tool added between model calls goes at the end', () => {
    const after = inStableOrder(tools('read', 'grep'), tools('write', 'read', 'grep'));
    assert.deepEqual(names(after), ['read', 'grep', 'write']);
});

test('an unchanged list comes out identical, whatever order it is listed in', () => {
    const before = tools('read', 'grep', 'patch');
    const after = inStableOrder(before, tools('patch', 'read', 'grep'));
    assert.equal(JSON.stringify(after), JSON.stringify(before));
});

test('a removed tool drops out and the rest keep their places', () => {
    const after = inStableOrder(tools('read', 'gone', 'grep'), tools('grep', 'read'));
    assert.deepEqual(names(after), ['read', 'grep']);
});

test('a kept tool takes its listed form, and new ones follow in listed order', () => {
    const before = [
        { name: 'a', description: 'old' },
        { name: 'b', description: 'b' },
    ];
    const listed = [
        { name: 'e', description: 'e' },
        { name: 'b', description: 'b' },
        { name: 'd', description: 'd' },
        { name: 'a', description: 'new' },
    ];
    const after = inStableOrder(before, listed);
    assert.deepEqual(names(after), ['a', 'b', 'e', 'd']);
    assert.equal(after[0].description, 'new');
});

test('tools sharing a name are matched in turn', () => {
    const before = [
        { name: 'x', description: '1' },
        { name: 'y', description: '2' },
        { name: 'x', description: '3' },
    ];
    const listed = [
        { name: 'y', description: '2' },
        { name: 'x', description: '1' },
        { name: 'x', description: '3' },
        { name: 'x', description: '4' },
    ];
    assert.deepEqual(
        inStableOrder(before, listed).map((t) => t.description),
        ['1', '2', '3', '4'],
    );
});

test('a tool whose definition changes mid-run keeps its place on the wire', () => {
    const tool = (name: string, description: string) => ({ name, description, parameters: { type: 'object' } });
    // How Pi's transcript declares the tools: the first set, then a step that
    // redefines `a` (a removal and an addition) and adds `c`.
    const messages = [
        { role: 'system', content: 'You are Pi.', toolsAdded: [tool('a', 'old'), tool('b', 'b')], timestamp: 0 },
        { role: 'user', content: 'hi', timestamp: 1 },
        { role: 'system', content: '', toolsRemoved: [{ name: 'a' }], toolsAdded: [tool('a', 'new'), tool('c', 'c')], timestamp: 2 },
    ] as unknown as Parameters<typeof getCurrentTools>[0];
    // Replayed as it stands, `a` moves to the end.
    assert.deepEqual(names(getCurrentTools(messages)), ['b', 'a', 'c']);
    const sent = inDeclaredOrder(getCurrentTools(messages), getDeclaredTools(messages));
    assert.deepEqual(names(sent), ['a', 'b', 'c']);
    assert.equal(sent[0].description, 'new');
});

test('a removed tool leaves the declared order of the rest alone', () => {
    const current = tools('a', 'c');
    assert.deepEqual(names(inDeclaredOrder(current, tools('a', 'b', 'c'))), ['a', 'c']);
});
