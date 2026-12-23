// node --test harnesses/shared/scripts/check-harness.test.mjs
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { harnessProblems, items } from './check-harness.mjs';

// `wasm-tools component wit` for components/minimal-agent built with Rust
// 1.100.1 for wasm32-wasip3. Every wasi:cli import here comes from std's panic
// path: stdin, the terminal queries, and the type-only `types`,
// `terminal-input`, and `terminal-output`.
const WASIP3_HARNESS = `
  import cosmonic:agent/inference-types@0.4.2;
  import cosmonic:agent/models@0.4.2;
  import cosmonic:agent/chat@0.4.2;
  import cosmonic:agent/session@0.4.2;
  import cosmonic:agent/tool-types@0.4.2;
  import cosmonic:agent/tools@0.4.2;
  import wasi:clocks/types@0.3.0;
  import cosmonic:agent/run-types@0.4.2;
  import wasi:cli/environment@0.3.0;
  import wasi:cli/exit@0.3.0;
  import wasi:cli/types@0.3.0;
  import wasi:cli/stdin@0.3.0;
  import wasi:cli/stdout@0.3.0;
  import wasi:cli/stderr@0.3.0;
  import wasi:cli/terminal-input@0.3.0;
  import wasi:cli/terminal-output@0.3.0;
  import wasi:cli/terminal-stdin@0.3.0;
  import wasi:cli/terminal-stdout@0.3.0;
  import wasi:cli/terminal-stderr@0.3.0;
  import wasi:clocks/monotonic-clock@0.3.0;
  import wasi:clocks/system-clock@0.3.0;
  import wasi:random/random@0.3.0;
  import wasi:random/insecure-seed@0.3.0;

  export cosmonic:agent/run@0.4.2;
`;

// What std adds on wasm32-wasip2 (Rust 1.97.1): the same queries at 0.2,
// with wasi:io for the streams and no wasi:cli/types.
const WASIP2_STD = [
    'wasi:io/poll@0.2.9',
    'wasi:clocks/monotonic-clock@0.2.9',
    'wasi:io/error@0.2.9',
    'wasi:io/streams@0.2.9',
    'wasi:cli/stdout@0.2.9',
    'wasi:cli/stderr@0.2.9',
    'wasi:cli/stdin@0.2.9',
    'wasi:cli/environment@0.2.9',
    'wasi:cli/exit@0.2.9',
    'wasi:cli/terminal-input@0.2.9',
    'wasi:cli/terminal-output@0.2.9',
    'wasi:cli/terminal-stdin@0.2.9',
    'wasi:cli/terminal-stdout@0.2.9',
    'wasi:cli/terminal-stderr@0.2.9',
];

const AGENT = ['cosmonic:agent/chat@0.4.2', 'cosmonic:agent/tools@0.4.2'];
const RUN = ['cosmonic:agent/run@0.4.2'];

test('a wasm32-wasip3 Rust harness passes', () => {
    const imports = items(WASIP3_HARNESS, 'import');
    const exports = items(WASIP3_HARNESS, 'export');
    assert.equal(imports.length, 23);
    assert.deepEqual(harnessProblems(imports, exports), []);
});

test('a wasm32-wasip2 Rust harness passes', () => {
    assert.deepEqual(harnessProblems([...AGENT, ...WASIP2_STD], RUN), []);
});

test('reach stays refused', () => {
    for (const reach of [
        'wasi:http/client@0.3.0',
        'wasi:http/outgoing-handler@0.2.9',
        'wasi:sockets/types@0.3.0',
        'wasi:sockets/ip-name-lookup@0.3.0',
        'wasi:filesystem/types@0.3.0',
        'wasi:filesystem/preopens@0.2.9',
        'wasi:cli/run@0.3.0',
        'wasi:cli/types@0.2.9',
        'wasi:io/streams@0.3.0',
    ]) {
        assert.deepEqual(
            harnessProblems([...AGENT, reach], RUN),
            [`imports ${reach}, which an agent harness may not`],
            reach,
        );
    }
});
