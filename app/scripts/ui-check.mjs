// Drives the built app through the Chrome DevTools Protocol and checks the
// library workflow end to end. Screenshots capture only Cubit's own window.
//
//   CUBIT_SAVES=<folder with world copies> node scripts/ui-check.mjs [output folder]
//
// The app runs with a throwaway settings folder. Point CUBIT_SAVES at copies
// of worlds, never at the real saves folder.
import { spawn, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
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
  env: { ...process.env, CUBIT_SAVES: saves, CUBIT_USER_DATA: userData, CUBIT_BACKUPS: backups },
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
