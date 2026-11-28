import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { resolve } from 'node:path';

const [playwright, original, output] = process.argv.slice(2).map((arg) => resolve(arg));
assert(playwright && original && output, 'usage: node capture.mjs <Playwright directory> <original harness> <output>');
const require = createRequire(resolve(playwright, 'package.json'));
const { chromium } = require('playwright');
await mkdir(output, { recursive: true });

const origin = 'http://localhost:17842';
const browser = await chromium.launch({args: ['--force-color-profile=srgb']});
try {
  const context = await browser.newContext({
    viewport: { width: 400, height: 600 }, deviceScaleFactor: 1, reducedMotion: 'reduce',
    permissions: ['clipboard-read', 'clipboard-write'],
  });
  const resources = {
    '/': ['index.html', 'text/html'], '/original.js': ['original.js', 'text/javascript'],
    '/original.css': ['original.css', 'text/css'], '/tokens.css': ['tokens.css', 'text/css'],
    '/geist.woff2': ['geist.woff2', 'font/woff2'], '/geist-mono.woff2': ['geist-mono.woff2', 'font/woff2'],
  };
  await context.route('**/*', async (route) => {
    const url = new URL(route.request().url());
    const asset = url.origin === origin && resources[url.pathname];
    if (!asset) return route.abort();
    const [file, contentType] = asset;
    await route.fulfill({ body: await readFile(resolve(original, file)), contentType });
  });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(String(error)));
  await page.goto(origin);
  const sheet = page.locator('.sheet');
  const copy = page.locator('.cmd');
  const done = page.getByRole('button', { name: 'Done' });
  await sheet.waitFor();
  await page.evaluate(() => document.fonts.ready);
  const selectors = {
    sheet: '.sheet', title: '.title', first: '.pic-steps li:nth-child(1)',
    second: '.pic-steps li:nth-child(2)', third: '.pic-steps li:nth-child(3)',
    firstBadge: '.pic-steps li:nth-child(1) .pic-n', secondBadge: '.pic-steps li:nth-child(2) .pic-n',
    thirdBadge: '.pic-steps li:nth-child(3) .pic-n', diff: '.diff', del: '.del', add: '.add',
    copy: '.cmd', copyIcon: '.cmd svg', done: '.btn.secondary',
  };
  const bounds = await page.evaluate((selectors) => Object.fromEntries(Object.entries(selectors).map(([name, selector]) => {
    const { x, y, width, height } = document.querySelector(selector).getBoundingClientRect();
    return [name, [x, y - 48, width, height]];
  })), selectors);
  await writeFile(resolve(output, 'browser-bounds.json'), `${JSON.stringify(bounds, null, 2)}\n`);
  const shot = (name) => sheet.screenshot({ path: resolve(output, `${name}.png`) });
  await shot('browser');
  await copy.hover();
  await shot('browser-hover');
  await page.mouse.move(0, 0);
  await page.keyboard.press('Tab');
  assert(await copy.evaluate((el) => el === document.activeElement));
  await page.keyboard.press('Enter');
  await page.locator('.cmd .lucide-check').waitFor();
  assert.equal(await page.evaluate(() => navigator.clipboard.readText()), 'keyhandoff run -- python app.py');
  await copy.evaluate((element) => element.blur());
  await shot('browser-copied');
  await done.click();
  await sheet.waitFor({ state: 'detached' });
  assert.deepEqual(errors, []);
  console.log('Original CodeSheet bounds, pixels, hover, keyboard copy and Done verified.');
} finally {
  await browser.close();
}
