import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { readFile, readdir } from 'node:fs/promises';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { test } from 'node:test';
import { chromium } from 'playwright';

const mount = '/landing/playground/';
const contentTypes = {
  'index.html': /^text\/html\b/,
  'styles.css': /^text\/css\b/,
  'app.mjs': /^(?:text|application)\/javascript\b/,
  'runner.mjs': /^(?:text|application)\/javascript\b/,
  'checked-add.wasm': /^application\/wasm\b/,
  'lighthouse.svg': /^image\/svg\+xml\b/,
};

test('serves the packaged lesson from a project subpath', { timeout: 30_000 }, async (context) => {
  const root = process.env.NEREUS_PREVIEW_ROOT;
  assert.ok(root, 'set NEREUS_PREVIEW_ROOT to the staged site root');
  const files = await readdir(join(root, mount), { withFileTypes: true });
  assert.deepEqual(files.map(file => file.name).sort(), Object.keys(contentTypes).sort());
  assert.ok(files.every(file => file.isFile()));
  assert.deepEqual(
    await readFile(join(root, mount, 'lighthouse.svg')),
    await readFile(new URL('../assets/logo.svg', import.meta.url)),
  );

  const server = spawn('python3', ['-u', '-m', 'http.server', '0', '--bind', '127.0.0.1', '--directory', root], {
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  const exit = once(server, 'exit');
  context.after(async () => {
    server.kill();
    await exit;
  });
  const lines = createInterface({ input: server.stdout });
  const firstLine = await Promise.race([
    once(lines, 'line', { signal: AbortSignal.timeout(5_000) }).then(([line]) => line),
    exit.then(([code]) => { throw new Error(`Preview server exited before listening (${code})`); }),
  ]);
  const port = firstLine.match(/\bport (\d+)\b/)?.[1];
  assert.ok(port, firstLine);
  const origin = `http://127.0.0.1:${port}`;

  for (const [file, mime] of Object.entries(contentTypes)) {
    const response = await fetch(`${origin}${mount}${file}`, { signal: context.signal });
    assert.equal(response.status, 200, file);
    assert.match(response.headers.get('content-type') ?? '', mime, file);
    await response.arrayBuffer();
  }
  for (const path of ['/checked-add.wasm', '/app.mjs', '/.git/config', `${mount}guest.rs`, `${mount}package.json`]) {
    const response = await fetch(`${origin}${path}`, { signal: context.signal });
    assert.equal(response.status, 404, path);
    await response.arrayBuffer();
  }

  const browser = await chromium.launch({ executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE });
  context.after(() => browser.close());
  const session = await browser.newContext();
  await session.addCookies([{ name: 'preview_test', value: 'local', url: origin }]);
  const page = await session.newPage();
  page.setDefaultTimeout(5_000);
  const loadedAssets = new Set();
  page.on('response', response => {
    if (response.ok()) loadedAssets.add(response.url());
  });
  const foreignRequests = [];
  await page.route('**/*', route => {
    const url = new URL(route.request().url());
    if (url.origin === origin) return route.continue();
    foreignRequests.push(url.href);
    return route.abort();
  });
  const navigation = await page.goto(`${origin}${mount}`);
  assert.equal(navigation.status(), 200);
  assert.match(await navigation.request().headerValue('cookie'), /preview_test=local/);

  const cases = [
    ['inRange', 'Some(sum)', 'Some(42)'],
    ['atLimit', 'Some(sum)', 'Some(255)'],
    ['overflow', 'None', 'None'],
  ];
  const guestUrl = `${origin}${mount}checked-add.wasm`;
  for (const [index, [caseId, prediction, expected]] of cases.entries()) {
    await page.getByLabel('Operands').selectOption(caseId);
    await page.getByRole('radio', { name: prediction, exact: true }).check();
    const [response] = await Promise.all([
      page.waitForResponse(guestUrl),
      page.getByRole('button', { name: 'Run exercise' }).click(),
    ]);
    assert.equal(response.status(), 200);
    assert.equal(response.headers()['content-type'], 'application/wasm');
    assert.equal(await response.request().headerValue('cookie'), null);
    await page.locator('#reflection').waitFor();
    assert.equal(await page.locator('#output').textContent(), `${expected}\n`);
    assert.equal(await page.locator('#practice-progress').textContent(), `${index + 1} of 3 cases completed`);
  }
  await page.getByRole('heading', { name: 'Compare all three results' }).waitFor();
  for (const asset of ['styles.css', 'app.mjs', 'runner.mjs', 'checked-add.wasm']) {
    assert.ok(loadedAssets.has(`${origin}${mount}${asset}`), `Chromium did not load ${asset} at the subpath`);
  }
  assert.deepEqual(foreignRequests, []);
});
