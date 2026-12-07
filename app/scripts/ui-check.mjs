// Drives the built app through the Chrome DevTools Protocol and checks the
// library workflow end to end. Screenshots capture only Cubit's own window.
//
//   CUBIT_SAVES=<folder with world copies> node scripts/ui-check.mjs [output folder]
//
// The app runs with a throwaway settings folder. Point CUBIT_SAVES at copies
// of worlds, never at the real saves folder.
import { spawn, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { inflateSync } from 'node:zlib';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import electronPath from 'electron';
import { chromium } from 'playwright-core';

const appDir = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const saves = process.env.CUBIT_SAVES;
if (!saves) throw new Error('Set CUBIT_SAVES to a folder with copies of worlds');
const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-ui-check'));
mkdirSync(out, { recursive: true });
const userData = mkdtempSync(path.join(os.tmpdir(), 'cubit-ui-data-'));
const backups = mkdtempSync(path.join(os.tmpdir(), 'cubit-ui-backups-'));

// Hold "New World" the way the game does, so the library must show it as open in game.
const lockedWorld = path.join(saves, 'New World');
const repo = path.dirname(appDir);
const build = spawnSync('cargo', ['build', '--release', '-q', '-p', 'cubit-session', '--example', 'hold_lock'], {
  cwd: repo,
  stdio: 'inherit',
  shell: process.platform === 'win32',
});
if (build.status !== 0) throw new Error('could not build the hold_lock example');
const holdLock = path.join(repo, 'target', 'release', 'examples', process.platform === 'win32' ? 'hold_lock.exe' : 'hold_lock');
const holder = spawn(holdLock, [lockedWorld, '600'], { stdio: ['ignore', 'pipe', 'inherit'] });
await new Promise((resolve, reject) => {
  holder.stdout.once('data', resolve);
  holder.once('exit', (code) => reject(new Error(`hold_lock exited with ${code}`)));
});
const port = 9339;

const app = spawn(electronPath, ['.', `--remote-debugging-port=${port}`], {
  cwd: appDir,
  env: { ...process.env, CUBIT_SAVES: saves, CUBIT_USER_DATA: userData, CUBIT_BACKUPS: backups, CUBIT_IGNORE_OS_MOUSE: '1' },
  stdio: 'ignore',
});

/** The clipboard's text, or null where it cannot be read (only Windows is supported here). */
function clipboardText() {
  if (process.platform !== 'win32') return null;
  const r = spawnSync('powershell', ['-NoProfile', '-Command', '[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Clipboard -Raw'], { encoding: 'utf8' });
  return r.status === 0 ? r.stdout.replace(/\r\n/g, '\n').replace(/\n$/, '') : null;
}

function setClipboardText(text) {
  if (process.platform !== 'win32') return;
  spawnSync('powershell', ['-NoProfile', '-Command', '$input | Out-String | Set-Clipboard'], { input: text, encoding: 'utf8' });
}

/**
 * Counts the colours of an 8-bit RGB or RGBA PNG, as screenshots are: how
 * many distinct ones, and the share of pixels the commonest covers.
 */
function decodePng(png) {
  let at = 8;
  let width = 0;
  let height = 0;
  let channels = 0;
  const data = [];
  while (at < png.length) {
    const length = png.readUInt32BE(at);
    const type = png.toString('latin1', at + 4, at + 8);
    const body = png.subarray(at + 8, at + 8 + length);
    if (type === 'IHDR') {
      width = body.readUInt32BE(0);
      height = body.readUInt32BE(4);
      if (body[8] !== 8 || (body[9] !== 2 && body[9] !== 6) || body[12] !== 0) throw new Error('unexpected PNG format');
      channels = body[9] === 6 ? 4 : 3;
    } else if (type === 'IDAT') data.push(body);
    at += 12 + length;
  }
  const raw = inflateSync(Buffer.concat(data));
  const stride = width * channels;
  const rows = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)];
    for (let x = 0; x < stride; x++) {
      const v = raw[y * (stride + 1) + 1 + x];
      const a = x >= channels ? rows[y * stride + x - channels] : 0;
      const b = y > 0 ? rows[(y - 1) * stride + x] : 0;
      const c = x >= channels && y > 0 ? rows[(y - 1) * stride + x - channels] : 0;
      const p = a + b - c;
      const paeth = Math.abs(p - a) <= Math.abs(p - b) && Math.abs(p - a) <= Math.abs(p - c) ? a : Math.abs(p - b) <= Math.abs(p - c) ? b : c;
      const predicted = [0, a, b, (a + b) >> 1, paeth][filter];
      rows[y * stride + x] = (v + predicted) & 255;
    }
  }
  const counts = new Map();
  for (let i = 0; i < rows.length; i += channels) {
    const key = (rows[i] << 16) | (rows[i + 1] << 8) | rows[i + 2];
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  return { distinct: counts.size, dominant: Math.max(...counts.values()) / (width * height) };
}

const results = [];
function check(name, ok, detail = '') {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
}

async function connect() {
  for (let attempt = 0; attempt < 50; attempt += 1) {
    try {
      return await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
    } catch {
      await new Promise((r) => setTimeout(r, 200));
    }
  }
  throw new Error('Could not connect to the app');
}

let browser;
try {
  browser = await connect();
  const page = await (async () => {
    for (let attempt = 0; attempt < 50; attempt += 1) {
      const found = browser.contexts().flatMap((c) => c.pages()).find((p) => p.url().endsWith('index.html'));
      if (found) return found;
      await new Promise((r) => setTimeout(r, 200));
    }
    throw new Error('The app window did not open');
  })();
  // Errors the page logs, such as WebGPU validation errors, fail the run at its end.
  const consoleErrors = [];
  page.on('console', (m) => {
    if (process.env.CUBIT_UI_DEBUG) console.log(`  console.${m.type()}: ${m.text()}`);
    if (m.type() === 'error') consoleErrors.push(m.text());
  });
  page.on('pageerror', (e) => consoleErrors.push(String(e)));
  // Electron's DevTools endpoint has no Browser window commands, so sizes are
  // set by viewport emulation: the page lays out exactly as in a window of
  // that content size.
  const resize = async (width, height) => {
    await page.setViewportSize({ width, height });
    await page.waitForTimeout(300);
  };

  const started = Date.now();
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  check('Library loads', true, `${Date.now() - started} ms`);
  await resize(1440, 900);
  await page.waitForTimeout(400);
  const fonts = await page.evaluate(async () => {
    await document.fonts.ready;
    const failed = [...document.fonts].filter((f) => f.status === 'error').map((f) => f.family);
    return { failed: [...new Set(failed)], inter: document.fonts.check('12px Inter') };
  });
  check('Every font the page uses loads', fonts.failed.length === 0 && fonts.inter, fonts.failed.join(', '));
  await page.screenshot({ path: path.join(out, '1-library.png') });

  const rows = page.locator('.world-body .world-row');
  const count = await rows.count();
  check('Every world folder is listed', count >= 3, `${count} rows`);

  await page.locator('.world-body').focus();
  await page.keyboard.press('End');
  check('End selects the last row', (await rows.last().getAttribute('aria-selected')) === 'true');
  await page.keyboard.press('Home');
  check('Home selects the first row', (await rows.first().getAttribute('aria-selected')) === 'true');

  await page.keyboard.press('Control+f');
  await page.keyboard.type('new');
  check('Filter narrows the list', (await rows.count()) === 1);
  await page.fill('input[aria-label="Filter worlds"]', '');

  await rows.filter({ hasText: 'BuildMuseum2' }).click();
  // The world the game holds: marked, and nothing that reads or copies it can start.
  const locked = rows.filter({ hasText: 'New World' });
  check('A world open in the game is marked', (await locked.locator('.badge', { hasText: 'Open in game' }).count()) === 1);
  check('Other worlds are not marked', (await page.locator('.world-body .badge', { hasText: 'Open in game' }).count()) === 1);
  await locked.click();
  check('Check world waits for the game to close it', await page.getByRole('button', { name: 'Check world' }).isDisabled());
  check('Back up now waits too', await page.getByRole('button', { name: 'Back up now' }).isDisabled());
  check('The details say why', (await page.locator('.details-in-use').count()) === 1);
  await page.screenshot({ path: path.join(out, '2a-open-in-game.png') });

  // Backing up a world: the list starts empty and gains the new backup.
  await rows.filter({ hasText: 'BuildMuseum2' }).click();
  await page.getByText('No backups yet').waitFor({ timeout: 5000 }).then(
    () => check('A world without backups says so', true),
    () => check('A world without backups says so', false),
  );
  await page.getByRole('button', { name: 'Back up now' }).click();
  await page.locator('.backups-list li', { hasText: 'Backed up by hand' }).waitFor({ timeout: 120000 }).then(
    () => check('Back up now adds a backup to the list', true),
    () => check('Back up now adds a backup to the list', false),
  );

  await page.getByRole('button', { name: 'Check world' }).click();
  await page.waitForSelector('.check-bar', { timeout: 5000 }).then(
    () => check('Check shows progress', true),
    () => check('Check shows progress', false),
  );
  await page.waitForSelector('.check-headline', { timeout: 120000 });
  const headline = await page.locator('.check-headline').innerText();
  check('Check reports every item exact', headline.includes('Every one comes back exactly'), headline.replace(/\s+/g, ' '));
  await page.getByRole('button', { name: /warnings/ }).click();
  const groups = await page.locator('.findings.warning .findings-group h4').allInnerTexts();
  check('Identical warnings share one heading', groups.length === 1, groups.join(' | ').replace(/\s+/g, ' '));
  const firstChunk = await page.locator('.findings.warning tbody tr td:last-child').first().innerText();
  check('Warnings name world chunk coordinates', /^-?\d+, -?\d+$/.test(firstChunk), firstChunk);
  await page.screenshot({ path: path.join(out, '2-check.png') });

  // The copy goes to the system clipboard; its text is read and then restored.
  const before = clipboardText();
  await page.getByRole('button', { name: 'Copy report' }).click();
  await page.getByRole('button', { name: 'Copied' }).waitFor({ timeout: 3000 }).catch(() => {});
  const copied = clipboardText();
  if (before !== null) setClipboardText(before);
  check(
    'Copy report puts every finding on the clipboard',
    copied !== null && copied.includes('Warnings (10)') && copied.includes(' chunk '),
    `${copied?.length ?? 0} characters`,
  );

  // The window's minimum is 1100 x 680 including its frame; test a little smaller.
  await resize(1080, 660);
  await page.screenshot({ path: path.join(out, '3-minimum-size.png') });
  const overflow = await page.evaluate(() =>
    [...document.querySelectorAll('.app, .app-main, .world-table, .world-body, .details')].filter(
      (el) => el.scrollWidth > el.clientWidth + 1,
    ).map((el) => el.className),
  );
  check('No horizontal overflow at the minimum size', overflow.length === 0, overflow.join(', '));
  const clipped = await page.evaluate(() =>
    [...document.querySelectorAll('.world-head [role="columnheader"]')]
      .filter((el) => getComputedStyle(el).display !== 'none' && el.scrollWidth > el.clientWidth + 1)
      .map((el) => el.textContent),
  );
  check('No column heading is cut off at the minimum size', clipped.length === 0, clipped.join(', '));
  const names = await page.evaluate(() =>
    // Unrounded widths: an overflow of a fraction of a pixel already draws the ellipsis.
    [...document.querySelectorAll('.world-body .world-name')]
      .map((el) => {
        const range = document.createRange();
        range.selectNodeContents(el);
        return { name: el.textContent, box: el.getBoundingClientRect().width, text: range.getBoundingClientRect().width };
      })
      .filter((m) => m.text > m.box + 0.01)
      .map((m) => `${m.name} ${m.box.toFixed(2)}/${m.text.toFixed(2)}`),
  );
  check('World names are not cut off at the minimum size', names.length === 0, names.join(', '));

  // The 3D view, judged on its pixels: a frame the GPU rejects leaves the
  // DOM looking fine and the canvas black.
  await resize(1440, 900);
  // Both BuildMuseum copies carry the level name BuildMuseum and only overworld chunks.
  await rows.filter({ has: page.locator('.world-name', { hasText: /^BuildMuseum$/ }) }).first().click();
  await page.getByRole('button', { name: 'Open', exact: true }).click();
  const status = page.locator('.world-view-status');
  const drawn = await page
    .waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 })
    .then(() => true, () => false);
  const overlay = (await page.locator('.world-view-overlay').count()) ? await page.locator('.world-view-overlay').innerText() : '';
  check('The 3D view draws the world', drawn && overlay === '', (overlay || (await status.innerText())).replace(/\s+/g, ' '));
  // Let streaming settle, then read the canvas's pixels.
  await page.waitForTimeout(3000);
  const pixels = decodePng(await page.locator('.world-view-canvas').screenshot());
  check(
    'The canvas shows terrain, not one colour',
    pixels.distinct > 2000 && pixels.dominant < 0.8,
    `${pixels.distinct} colours, the commonest covers ${(pixels.dominant * 100).toFixed(0)}%`,
  );
  await page.screenshot({ path: path.join(out, '4-world-view.png') });
  // Picking: through the cursor while it is free, along the crosshair while
  // locked. Every wait is for a condition, and its time is reported.
  const canvasBox = await page.locator('.world-view-canvas').boundingBox();
  // Read in one go: the element comes and goes with the pick.
  const hoverText = () => page.evaluate(() => document.querySelector('.world-view-hover')?.innerText ?? '');
  const frames = () => page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  /** Polls `probe` until `accept` takes its value; the value and the milliseconds it took. */
  const until = async (probe, accept, timeout = 5000) => {
    const start = Date.now();
    for (;;) {
      const value = await probe();
      if (accept(value) || Date.now() - start > timeout) return { value, ms: Date.now() - start, ok: accept(value) };
      await page.waitForTimeout(16);
    }
  };
  const moveTo = (fx, fy) => page.mouse.move(canvasBox.x + canvasBox.width * fx, canvasBox.y + canvasBox.height * fy);
  const named = /^minecraft:\S+ at -?\d+ -?\d+ -?\d+, (down|up|north|south|west|east) side$/;
  const centreClip = { x: canvasBox.x + canvasBox.width / 2 - 60, y: canvasBox.y + canvasBox.height / 2 - 60, width: 120, height: 120 };
  const bareCentre = async () => {
    await page.mouse.move(5, 5);
    await until(hoverText, (t) => t === '');
    await frames();
    return page.screenshot({ clip: centreClip });
  };
  const bare = await bareCentre();
  await moveTo(0.5, 0.5);
  const free = await until(hoverText, (t) => named.test(t));
  check('The block under the cursor is named', free.ok, `${free.value}, after ${free.ms} ms`);
  await frames();
  const outlined = await page.screenshot({ clip: centreClip });
  await page.screenshot({ path: path.join(out, '5-pick.png') });
  // The same view without the outline again: the difference is the outline, not streaming.
  const bareAgain = await bareCentre();
  check('The block under the cursor is outlined', bare.equals(bareAgain) && !bare.equals(outlined), bare.equals(bareAgain) ? '' : 'the view changed meanwhile');
  await page.locator('.world-view-canvas').click({ position: { x: canvasBox.width / 2, y: canvasBox.height / 2 } });
  const crosshairShown = () =>
    page.evaluate(
      () => document.pointerLockElement?.classList.contains('world-view-canvas') === true && document.querySelectorAll('.world-view-crosshair').length === 1,
    );
  const lockedNow = await until(crosshairShown, (v) => v);
  check('A click locks the pointer and shows the crosshair', lockedNow.ok, `after ${lockedNow.ms} ms`);
  const crosshair = await until(hoverText, (t) => t === free.value);
  check('The crosshair picks the block the cursor did', crosshair.ok, crosshair.value);
  // Held, the mouse turns the camera: the crosshair moves on, and back.
  const centre = { x: canvasBox.x + canvasBox.width / 2, y: canvasBox.y + canvasBox.height / 2 };
  await page.mouse.move(centre.x + 240, centre.y, { steps: 4 });
  const turned = await until(hoverText, (t) => t !== free.value);
  await page.mouse.move(centre.x, centre.y, { steps: 4 });
  const back = await until(hoverText, (t) => t === free.value);
  check('Held, the mouse turns the camera', turned.ok && back.ok, `${turned.value || 'nothing'}, then ${back.value}`);
  await page.keyboard.press('Escape');
  const released = await until(
    () => page.evaluate(() => document.pointerLockElement === null && document.querySelectorAll('.world-view-crosshair').length === 0),
    (v) => v,
  );
  check('Esc lets go of the pointer', released.ok, `after ${released.ms} ms`);
  // Let go, the mouse moves the cursor again and the camera stays.
  await moveTo(0.5, 0.05);
  const sky = await until(hoverText, (t) => t === '');
  check('Sky picks nothing', sky.ok, sky.value);
  await moveTo(0.5, 0.5);
  const again = await until(hoverText, (t) => t === free.value);
  check('Let go, the mouse moves the cursor, not the camera', again.ok, again.value);
  await moveTo(0.5, 0.5);
  await until(hoverText, (t) => t === free.value);
  await page.mouse.move(5, 5);
  const left = await until(hoverText, (t) => t === '');
  check('Leaving the canvas clears the pick', left.ok, left.value);

  const empty = [];
  for (const name of ['Nether', 'End']) {
    const radio = page.getByRole('radio', { name });
    if ((await radio.getAttribute('aria-disabled')) === 'true' && (await radio.getAttribute('title'))?.includes('no chunks')) empty.push(name);
  }
  check('Dimensions without chunks are unavailable and say why', empty.length === 2, empty.join(', '));
  await page.getByRole('button', { name: 'Library' }).click();
  check('Library returns from the 3D view', (await rows.count()) === count);
  check('The page logged no errors', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  const firstLine = String(error?.message ?? error).split(/\r?\n/)[0];
  check('Run completes', false, firstLine);
} finally {
  await browser?.close().catch(() => {});
  const exited = new Promise((resolve) => (app.exitCode !== null ? resolve() : app.once('exit', resolve)));
  app.kill();
  await exited;
  rmSync(userData, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  holder.kill();
  rmSync(backups, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}

const failed = results.filter((r) => !r.ok).length;
console.log(`\n${results.length - failed} passed, ${failed} failed. Screenshots in ${out}`);
process.exit(failed ? 1 : 0);
