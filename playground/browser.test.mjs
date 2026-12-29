import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdir, readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { after, before, test } from 'node:test';
import { chromium } from 'playwright';

const pageTimeout = 5_000;
const guestPath = '/checked-add.wasm';
const assetFiles = [
  ['/', 'index.html', 'text/html; charset=utf-8'],
  ['/styles.css', 'styles.css', 'text/css; charset=utf-8'],
  ['/app.mjs', 'app.mjs', 'text/javascript; charset=utf-8'],
  ['/runner.mjs', 'runner.mjs', 'text/javascript; charset=utf-8'],
  [guestPath, 'checked-add.wasm', 'application/wasm'],
];
const screenshotDir = process.env.NEREUS_WASI_SCREENSHOT_DIR;
let browser;
let server;
let origin;
let guestBytes;

before(async () => {
  const assets = new Map(await Promise.all(assetFiles.map(async ([path, file, type]) => {
    const bytes = await readFile(new URL(file, import.meta.url));
    return [path, { type, bytes }];
  })));
  guestBytes = assets.get(guestPath).bytes;
  assert.equal(WebAssembly.validate(guestBytes), true, 'build the genuine WASI guest first');

  server = createServer((request, response) => {
    const asset = request.method === 'GET' && assets.get(request.url);
    if (!asset) {
      response.writeHead(404).end();
      return;
    }
    response.writeHead(200, {
      'Content-Type': asset.type,
      'Content-Length': asset.bytes.length,
      'Cache-Control': 'no-store',
    });
    response.end(asset.bytes);
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  origin = `http://127.0.0.1:${server.address().port}`;

  if (screenshotDir) await mkdir(screenshotDir, { recursive: true });
  browser = await chromium.launch({
    executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE,
    timeout: 10_000,
  });
  console.log(`Chromium ${browser.version()}`);
}, { timeout: 15_000 });

after(async () => {
  try {
    await browser?.close();
  } finally {
    if (server?.listening) {
      await new Promise((resolve, reject) => {
        server.close((error) => error ? reject(error) : resolve());
        server.closeAllConnections();
      });
    }
  }
}, { timeout: 10_000 });

async function openExercise(context, options) {
  const page = await browser.newPage(options);
  context.after(() => page.close(), { timeout: pageTimeout });
  page.setDefaultTimeout(pageTimeout);
  assert.equal((await page.goto(origin)).status(), 200);
  assert.equal(await page.locator('#practice-progress').textContent(), '0 of 3 cases completed');
  assert.equal(await page.locator('#comparison').isVisible(), false);
  return page;
}

async function runCase(page, submit, expectedOutput, expectedProgress) {
  const [response] = await Promise.all([
    page.waitForResponse((result) => result.url() === `${origin}${guestPath}`),
    submit(),
  ]);
  assert.equal(response.status(), 200);
  assert.equal(response.headers()['content-type'], 'application/wasm');
  assert.equal(response.headers()['content-length'], String(guestBytes.length));
  assert.equal(response.request().resourceType(), 'fetch');

  await page.locator('#reflection').waitFor();
  assert.equal(await page.locator('#output').textContent(), `${expectedOutput}\n`);
  assert.equal(await page.locator('#practice-progress').textContent(), `${expectedProgress} of 3 cases completed`);
}

async function isFocused(locator) {
  return locator.evaluate((element) => element === document.activeElement);
}

async function tabTo(page, locator) {
  for (let index = 0; index < 6; index++) {
    if (await isFocused(locator)) return;
    await page.keyboard.press('Tab');
  }
  assert.equal(await isFocused(locator), true, 'the target should be reachable with Tab');
}

async function checkCompletion(page, viewportName) {
  await page.getByRole('heading', { name: 'Compare all three results' }).waitFor();
  assert.equal(await page.locator('#next-case').isVisible(), false);
  if (screenshotDir) {
    await page.screenshot({
      path: join(screenshotDir, `wasi-${viewportName}.png`),
      fullPage: true,
    });
  }
}

test('completes the exercise with the desktop keyboard and resets on reload', { timeout: 40_000 }, async (context) => {
  const page = await openExercise(context, { viewport: { width: 1180, height: 860 } });
  const menu = page.getByLabel('Operands');
  const some = page.getByRole('radio', { name: 'Some(sum)', exact: true });
  const none = page.getByRole('radio', { name: 'None', exact: true });
  const run = page.getByRole('button', { name: 'Run exercise' });
  const next = page.getByRole('button', { name: 'Try the next untried case' });
  const submit = () => page.keyboard.press('Enter');

  await page.keyboard.press('Tab');
  assert.equal(await isFocused(menu), true);
  await page.keyboard.press('Tab');
  assert.equal(await isFocused(some), true);
  await page.keyboard.press('ArrowDown');
  assert.equal(await none.isChecked(), true);
  await tabTo(page, run);
  await runCase(page, submit, 'Some(42)', 1);
  assert.equal(await page.locator('#run-status').textContent(), 'The guest returned a different result from your prediction.');

  await tabTo(page, run);
  await runCase(page, submit, 'Some(42)', 1);
  await tabTo(page, next);
  await page.keyboard.press('Enter');
  assert.equal(await isFocused(menu), true);
  assert.equal(await menu.inputValue(), 'atLimit');
  assert.equal(await none.isChecked(), false);

  await tabTo(page, some);
  await page.keyboard.press('Space');
  await tabTo(page, run);
  await runCase(page, submit, 'Some(255)', 2);
  assert.equal(await page.locator('#run-status').textContent(), 'Your prediction matches the guest output.');
  await tabTo(page, next);
  await page.keyboard.press('Enter');
  assert.equal(await isFocused(menu), true);
  assert.equal(await menu.inputValue(), 'overflow');
  assert.equal(await some.isChecked(), false);

  await tabTo(page, some);
  await page.keyboard.press('ArrowDown');
  await tabTo(page, run);
  await runCase(page, submit, 'None', 3);
  await checkCompletion(page, 'desktop');

  assert.equal((await page.reload()).status(), 200);
  assert.equal(await page.locator('#practice-progress').textContent(), '0 of 3 cases completed');
  assert.equal(await page.locator('#output').textContent(), 'No exercise run yet.');
  assert.equal(await page.locator('#reflection').isVisible(), false);
  assert.equal(await page.locator('#comparison').isVisible(), false);

  await menu.selectOption('inRange');
  await some.check();
  await runCase(page, () => run.click(), 'Some(42)', 1);
});

test('completes the exercise with touch at a 360px mobile viewport', { timeout: 40_000 }, async (context) => {
  const page = await openExercise(context, {
    viewport: { width: 360, height: 740 },
    deviceScaleFactor: 2,
    isMobile: true,
    hasTouch: true,
  });
  const menu = page.getByLabel('Operands');
  const run = page.getByRole('button', { name: 'Run exercise' });
  const next = page.getByRole('button', { name: 'Try the next untried case' });
  const steps = [
    { name: 'Some(sum)', output: 'Some(42)', progress: 1, nextCase: 'atLimit' },
    { name: 'Some(sum)', output: 'Some(255)', progress: 2, nextCase: 'overflow' },
    { name: 'None', output: 'None', progress: 3 },
  ];

  for (const { name, output, progress, nextCase } of steps) {
    await page.getByRole('radio', { name, exact: true }).tap();
    await runCase(page, () => run.tap(), output, progress);
    if (nextCase) {
      await next.tap();
      assert.equal(await menu.inputValue(), nextCase);
      assert.equal(await isFocused(menu), true);
    }
  }

  assert.equal(await page.evaluate(() => window.innerWidth), 360);
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 360);
  await checkCompletion(page, 'mobile');
});

test('reports a failed guest download and allows retry without crediting the failure', { timeout: 20_000 }, async (context) => {
  const page = await openExercise(context);
  const guestUrl = `${origin}${guestPath}`;
  const run = page.getByRole('button', { name: 'Run exercise' });
  await page.getByRole('radio', { name: 'Some(sum)', exact: true }).check();

  await page.route(guestUrl, route => route.fulfill({ status: 503 }), { times: 1 });
  const [response] = await Promise.all([
    page.waitForResponse(result => result.url() === guestUrl),
    run.click(),
  ]);
  assert.equal(response.status(), 503);
  await page.getByText('The exercise could not run.', { exact: false }).waitFor();
  assert.equal(await run.isEnabled(), true);
  assert.equal(await page.locator('#output').textContent(), 'No exercise run yet.');
  assert.equal(await page.locator('#practice-progress').textContent(), '0 of 3 cases completed');
  assert.equal(await page.locator('#reflection').isVisible(), false);

  await runCase(page, () => run.click(), 'Some(42)', 1);
  assert.equal(await page.locator('#run-status').textContent(), 'Your prediction matches the guest output.');
});

test('aborts an in-flight download on case change and credits only the new case', { timeout: 20_000 }, async (context) => {
  const page = await openExercise(context);
  const guestUrl = `${origin}${guestPath}`;
  const menu = page.getByLabel('Operands');
  const prediction = page.getByRole('radio', { name: 'Some(sum)', exact: true });
  const run = page.getByRole('button', { name: 'Run exercise' });
  await prediction.check();

  await page.route(guestUrl, () => {
    // Hold the first request until the browser cancels it. Closing the page
    // also releases the interception if an assertion fails.
  }, { times: 1 });
  const [request] = await Promise.all([
    page.waitForRequest(result => result.url() === guestUrl),
    run.click(),
  ]);
  assert.equal(await run.isDisabled(), true);
  assert.equal(await page.locator('#run-status').textContent(), 'Running the WebAssembly exercise…');

  const [cancelled] = await Promise.all([
    page.waitForEvent('requestfailed', { predicate: result => result === request }),
    menu.selectOption('atLimit'),
  ]);
  assert.equal(cancelled.failure()?.errorText, 'net::ERR_ABORTED');
  assert.equal(await run.isEnabled(), true);
  assert.equal(await prediction.isChecked(), false);
  assert.equal(await page.locator('#run-status').textContent(), '');
  assert.equal(await page.locator('#output').textContent(), 'No exercise run yet.');
  assert.equal(await page.locator('#practice-progress').textContent(), '0 of 3 cases completed');
  assert.equal(await page.locator('#reflection').isVisible(), false);

  await prediction.check();
  await runCase(page, () => run.click(), 'Some(255)', 1);
  await page.getByRole('button', { name: 'Try the next untried case' }).click();
  assert.equal(await menu.inputValue(), 'inRange');
});
