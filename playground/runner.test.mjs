import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { createStdout, runExercise } from './runner.mjs';

const asset = new URL('./checked-add.wasm', import.meta.url);

test('runs checked addition in the built guest with a clean stdout for every case', async ({ mock }) => {
  const bytes = await readFile(asset);
  const fetchAsset = mock.method(globalThis, 'fetch', async (url, options) => {
    assert.equal(url.href, asset.href);
    assert.equal(options.credentials, 'omit');
    assert.equal(options.mode, 'same-origin');
    assert.equal(options.redirect, 'error');
    return new Response(bytes);
  });
  const controller = new AbortController();
  assert.equal(await runExercise('inRange', { signal: controller.signal }), 'Some(42)\n');
  assert.equal(fetchAsset.mock.calls[0].arguments[1].signal, controller.signal);
  assert.equal(await runExercise('atLimit'), 'Some(255)\n');
  assert.equal(await runExercise('overflow'), 'None\n');
  assert.equal(await runExercise('inRange'), 'Some(42)\n');
  await assert.rejects(runExercise('toString'), /supplied exercise cases/);
  assert.equal(fetchAsset.mock.callCount(), 4);
});

test('rejects missing, malformed, oversized and wrong-interface modules', async ({ mock }) => {
  const emptyWasmModule = Uint8Array.from([0, 97, 115, 109, 1, 0, 0, 0]);
  const responses = [
    new Response('', { status: 404 }),
    new Response('this is not Wasm'),
    new Response(new Uint8Array(16_385)),
    new Response(emptyWasmModule),
  ];
  mock.method(globalThis, 'fetch', async () => responses.shift());
  await assert.rejects(runExercise('inRange'), /could not be loaded/);
  await assert.rejects(runExercise('overflow'), WebAssembly.CompileError);
  await assert.rejects(runExercise('overflow'), /size limit/);
  await assert.rejects(runExercise('overflow'), /Unexpected WebAssembly exercise interface/);
});

test('stdout validates every vector and the return pointer before modifying output', () => {
  const memory = new WebAssembly.Memory({ initial: 1, maximum: 1 });
  const stdout = createStdout();
  const view = new DataView(memory.buffer);
  new Uint8Array(memory.buffer, 80, 3).set([65, 66, 67]);
  view.setUint32(16, 80, true);
  view.setUint32(20, 3, true);
  view.setUint32(24, 65_535, true);
  view.setUint32(28, 2, true);
  view.setUint32(48, 0x1234, true);

  assert.notEqual(stdout.write(1, 16, 1, 48), 0, 'memory must be attached');
  stdout.attach(memory);
  assert.notEqual(stdout.write(2, 16, 1, 48), 0, 'only stdout is supported');
  assert.notEqual(stdout.write(1, 16, 9, 48), 0, 'vector count is bounded');
  assert.notEqual(stdout.write(1, -1, 1, 48), 0, 'vector array must fit');
  assert.notEqual(stdout.write(1, 16, 2, 48), 0, 'second vector payload must fit');
  assert.notEqual(stdout.write(1, 16, 1, 65_534), 0, 'return pointer must fit');
  assert.equal(view.getUint32(48, true), 0x1234);
  assert.equal(stdout.output(), '');

  view.setUint32(24, 81, true);
  view.setUint32(28, 2, true);
  assert.equal(stdout.write(1, 16, 2, 48), 0);
  assert.equal(view.getUint32(48, true), 5);
  assert.equal(stdout.output(), 'ABCBC');
});

test('stdout enforces its cumulative cap without changing guest memory on rejection', () => {
  const memory = new WebAssembly.Memory({ initial: 1, maximum: 1 });
  const stdout = createStdout();
  stdout.attach(memory);
  const view = new DataView(memory.buffer);
  const data = new Uint8Array(memory.buffer, 100, 240);
  data.fill(65);
  view.setUint32(0, 100, true);
  view.setUint32(4, 240, true);
  assert.equal(stdout.write(1, 0, 1, 48), 0);
  assert.equal(view.getUint32(48, true), 240);
  view.setUint32(4, 17, true);
  assert.notEqual(stdout.write(1, 0, 1, 48), 0);
  assert.equal(view.getUint32(48, true), 240);
  assert.equal(stdout.output(), 'A'.repeat(240));
  view.setUint32(4, 16, true);
  assert.equal(stdout.write(1, 0, 1, 48), 0);
  assert.equal(stdout.output(), 'A'.repeat(256));
});
