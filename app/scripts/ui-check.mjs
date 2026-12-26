// Drives the built app through the Chrome DevTools Protocol and checks the
// library workflow end to end. Screenshots capture only Cubit's own window.
//
//   CUBIT_SAVES=<folder with world copies> node scripts/ui-check.mjs [output folder]
//
// The app runs with a throwaway settings folder. Point CUBIT_SAVES at copies
// of worlds, never at the real saves folder: BuildMuseum, BuildMuseum2,
// New World, and the corpus world 26.3 (tools/corpus/build.mjs).
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { inflateSync } from 'node:zlib';
import os from 'node:os';
import path from 'node:path';

import { launchApp, refuseLinkedWorlds, repoDir as repo, resize as resizePage } from './harness.mjs';

const saves = process.env.CUBIT_SAVES;
if (!saves) throw new Error('Set CUBIT_SAVES to a folder with copies of worlds');
// Before anything is locked or written beside them.
refuseLinkedWorlds(saves);
const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-ui-check'));
mkdirSync(out, { recursive: true });

// Hold "New World" the way the game does, so the library must show it as open in game.
const lockedWorld = path.join(saves, 'New World');

// A server keeps the names of its players in usercache.json beside its worlds:
// one here names New World's player, so the library must show the name.
const userCache = path.join(saves, 'usercache.json');
const hadUserCache = existsSync(userCache);
const playerFile = readdirSync(path.join(lockedWorld, 'playerdata')).find((f) => f.endsWith('.dat'));
const TEST_NAME = 'CubitTester';
if (!hadUserCache && playerFile) {
  writeFileSync(userCache, JSON.stringify([{ name: TEST_NAME, uuid: playerFile.replace(/\.dat$/, ''), expiresOn: '2099-01-01 00:00:00 +0000' }]));
}
const build = spawnSync('cargo', ['build', '--release', '-q', '-p', 'cubit-session', '--example', 'hold_lock'], {
  cwd: repo,
  stdio: 'inherit',
});
if (build.status !== 0) throw new Error('could not build the hold_lock example');
const holdLock = path.join(repo, 'target', 'release', 'examples', process.platform === 'win32' ? 'hold_lock.exe' : 'hold_lock');
const holder = spawn(holdLock, [lockedWorld, '600'], { stdio: ['ignore', 'pipe', 'inherit'] });
await new Promise((resolve, reject) => {
  holder.stdout.once('data', resolve);
  holder.once('exit', (code) => reject(new Error(`hold_lock exited with ${code}`)));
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

let harness;
try {
  harness = await launchApp({ clients: null, saves, debug: Boolean(process.env.CUBIT_UI_DEBUG) });
  const { page, consoleErrors } = harness;
  const resize = (width, height) => resizePage(page, width, height);

  const started = Date.now();
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  check('Library loads', true, `${Date.now() - started} ms`);
  await resize(1440, 900);
  await page.waitForTimeout(400);
  const fonts = await page.evaluate(async () => {
    await document.fonts.ready;
    const failed = [...document.fonts].filter((f) => f.status === 'error').map((f) => f.family);
    const loaded = new Set([...document.fonts].filter((f) => f.status === 'loaded').map((f) => f.family.replace(/"/g, '')));
    return { failed: [...new Set(failed)], ui: loaded.has('IBM Plex Sans') };
  });
  check('Every font the page uses loads', fonts.failed.length === 0 && fonts.ui, fonts.failed.join(', ') || (fonts.ui ? '' : 'IBM Plex Sans did not load'));
  await page.screenshot({ path: path.join(out, '1-library.png') });

  // The table: the list view, which stays chosen for the rest of the run.
  await page.getByRole('radio', { name: 'List' }).click();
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
  await page.fill('input[placeholder="Filter worlds"]', '');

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
  await page.waitForSelector('.check .progress-bar', { timeout: 5000 }).then(
    () => check('Check shows progress', true),
    () => check('Check shows progress', false),
  );
  await page.waitForSelector('.check-verdict', { timeout: 120000 });
  const headline = await page.locator('.check-verdict').innerText();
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
  await page.locator('.details-open').click();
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
  // The block, the side the cursor is on, and the biome there when the world has one.
  const named = /^minecraft:\S+ at -?\d+ -?\d+ -?\d+, (down|up|north|south|west|east) side(, [^,]+)?$/;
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
  // What the browser says about the lock: each request, how it ended, and pointerlockerror events.
  await page.evaluate(() => {
    const log = [];
    window.__lockLog = log;
    document.addEventListener('pointerlockerror', () => log.push('pointerlockerror event'));
    document.addEventListener('pointerlockchange', () => log.push(`change: ${document.pointerLockElement ? 'locked' : 'free'}`));
    const request = Element.prototype.requestPointerLock;
    Element.prototype.requestPointerLock = function (...args) {
      log.push('requested');
      const p = request.apply(this, args);
      if (p && typeof p.then === 'function') p.then(() => log.push('request resolved'), (e) => log.push(`request rejected: ${e?.name}: ${e?.message}`));
      return p;
    };
  });
  await page.locator('.world-view-canvas').click({ position: { x: canvasBox.width / 2, y: canvasBox.height / 2 } });
  const crosshairShown = () =>
    page.evaluate(
      () => document.pointerLockElement?.classList.contains('world-view-canvas') === true && document.querySelectorAll('.world-view-crosshair').length === 1,
    );
  const lockedNow = await until(crosshairShown, (v) => v);
  // Pointer lock and held keys need the window focused; a failure says whether it was.
  const focus = async () => ((await page.evaluate(() => document.hasFocus())) ? 'window focused' : 'window not focused');
  const lockLog = lockedNow.ok ? '' : `; ${(await page.evaluate(() => window.__lockLog)).join(', ') || 'no request made'}`;
  check('A click locks the pointer and shows the crosshair', lockedNow.ok, `after ${lockedNow.ms} ms, ${await focus()}${lockLog}`);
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

  // Flight as in the game: the keys work with the pointer over the view, wherever the keyboard focus is;
  // Shift sinks, Ctrl flies faster, and letting go glides to a stop.
  const cam = async () => (await page.locator('.world-view-status span').first().innerText()).split(/\s+/).map(Number);
  await page.locator('.world-view-back').focus();
  await page.mouse.move(canvasBox.x + canvasBox.width * 0.5, canvasBox.y + canvasBox.height * 0.2);
  const hold = async (key, ms) => {
    await page.keyboard.down(key);
    await page.waitForTimeout(ms);
    await page.keyboard.up(key);
  };
  const flown = async (key, ms) => {
    const a = await cam();
    await hold(key, ms);
    await page.waitForTimeout(700);
    const b = await cam();
    return { a, b, d: Math.hypot(b[0] - a[0], b[2] - a[2]), dy: b[1] - a[1] };
  };
  const w = await flown('KeyW', 800);
  check('W flies forward with the pointer over the view, the focus elsewhere', w.d > 3, `${w.a.join(' ')} -> ${w.b.join(' ')}`);
  const down = await flown('ShiftLeft', 800);
  check('Shift sinks', down.dy < -3, `${down.dy.toFixed(1)} blocks, ${await focus()}`);
  const up = await flown('Space', 800);
  check('Space rises', up.dy > 3, `${up.dy.toFixed(1)} blocks`);
  await page.keyboard.down('ControlLeft');
  // Sprinting is forwards, as in the game; Ctrl+S stays Save while the pointer is free.
  const fast = await flown('KeyW', 800);
  await page.keyboard.up('ControlLeft');
  check('Ctrl flies faster', fast.d > w.d * 1.5, `${fast.d.toFixed(1)} against ${w.d.toFixed(1)} blocks`);
  // Gliding: a short tap still carries on after the key is let go.
  const tapA = await cam();
  await hold('KeyW', 150);
  const tapB = await cam();
  // From 22 blocks/s, slowed at 5 per second, to the 0.01 it stops at: a second and a half.
  await page.waitForTimeout(2300);
  const tapC = await cam();
  await page.waitForTimeout(400);
  const tapD = await cam();
  // How far depends on how long the key is really held; that it stands still after does not.
  const glided = Math.hypot(tapC[0] - tapB[0], tapC[2] - tapB[2]);
  check('Letting go glides to a stop', glided > 0.2 && tapC.join() === tapD.join() && Math.hypot(tapC[0] - tapA[0], tapC[2] - tapA[2]) < 12, [tapA, tapB, tapC, tapD].map((c) => c.join(' ')).join(' / '));

  const empty = [];
  for (const name of ['Nether', 'End']) {
    const radio = page.getByRole('radio', { name });
    if ((await radio.getAttribute('aria-disabled')) === 'true' && (await radio.getAttribute('title'))?.includes('no chunks')) empty.push(name);
  }
  check('Dimensions without chunks are unavailable and say why', empty.length === 2, empty.join(', '));
  await page.getByRole('button', { name: 'Library', exact: true }).click();
  check('Library returns from the 3D view', (await rows.count()) === count);

  // Since 26.1 the dimensions live in dimensions/minecraft/, and since 26.3
  // default states are stored by their id alone: the Nether of such a world
  // must be found, drawn and named with its full states.
  const modern = rows.filter({ has: page.locator('.world-name', { hasText: /^level-26\.3$/ }) });
  const modernCount = await modern.count();
  check('A 26.3 world is listed', modernCount === 1, modernCount === 1 ? '' : 'copy the corpus world 26.3 into CUBIT_SAVES');
  await modern.click();
  await page.locator('.details-open').click();
  const nether = page.getByRole('radio', { name: 'Nether' });
  await nether.waitFor();
  check('The Nether of a 26.3 world has chunks', (await nether.getAttribute('aria-disabled')) !== 'true', await nether.getAttribute('title'));
  await nether.click();
  const netherDrawn = await page
    .waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 })
    .then(() => true, () => false);
  await page.waitForTimeout(3000);
  const netherPixels = decodePng(await page.locator('.world-view-canvas').screenshot());
  check(
    'The 26.3 Nether is drawn',
    netherDrawn && netherPixels.distinct > 2000 && netherPixels.dominant < 0.8,
    `${netherPixels.distinct} colours, the commonest covers ${(netherPixels.dominant * 100).toFixed(0)}%`,
  );
  await page.screenshot({ path: path.join(out, '6-nether-26.3.png') });
  await page.getByRole('button', { name: 'Library', exact: true }).click();

  // The library's turning preview: the selected world around its spawn as a
  // cut-out, judged on its pixels, over time, and stopped.
  await rows.filter({ has: page.locator('.world-name', { hasText: /^BuildMuseum$/ }) }).first().click();
  const preview = page.locator('.world-preview');
  const previewReady = await page.waitForSelector('.world-preview.ready', { timeout: 60000 }).then(() => true, () => false);
  check('The selected world shows in the inspector', previewReady, previewReady ? '' : (await preview.innerText().catch(() => '')).replace(/\s+/g, ' '));
  if (previewReady) {
    await page.waitForTimeout(300);
    const a = await preview.screenshot();
    await page.waitForTimeout(800);
    const b = await preview.screenshot();
    const seen = decodePng(a);
    check('The preview draws the world, not one colour', seen.distinct > 500 && seen.dominant < 0.85, `${seen.distinct} colours, the commonest covers ${(seen.dominant * 100).toFixed(0)}%`);
    check('The preview turns', !a.equals(b));
    await page.screenshot({ path: path.join(out, '7-preview.png') });
    await page.getByRole('button', { name: 'Stop turning' }).click();
    await page.waitForTimeout(200);
    const c = await preview.screenshot();
    await page.waitForTimeout(800);
    const d = await preview.screenshot();
    check('Stopped, the preview stands still', c.equals(d));
    const pbox = await preview.boundingBox();
    await page.mouse.move(pbox.x + pbox.width * 0.3, pbox.y + pbox.height * 0.4);
    await page.mouse.down();
    await page.mouse.move(pbox.x + pbox.width * 0.6, pbox.y + pbox.height * 0.4, { steps: 6 });
    await page.mouse.up();
    await page.mouse.move(5, 5);
    await frames();
    check('Dragging turns it by hand', !(await preview.screenshot()).equals(d));
    await page.getByRole('button', { name: 'Turn the world' }).click();
  }
  const nobody = await page.locator('.players-note', { hasText: 'Nobody has played this world yet.' }).waitFor({ timeout: 10000 }).then(() => true, () => false);
  check('A world nobody played says so', nobody);

  // New World's player: its singleplayer host, with the face the game gives
  // them, and "Open here" starts the view at their eyes.
  await rows.filter({ hasText: 'New World' }).click();
  const playerRow = page.locator('.players-list li').first();
  const listed = await playerRow.waitFor({ timeout: 10000 }).then(() => true, () => false);
  const playerText = listed ? (await playerRow.innerText()).replace(/\s+/g, ' ') : '';
  check('The singleplayer host is listed with where they stood', listed && (await page.locator('.players-list li').count()) === 1 && playerText.includes('(host)') && /Overworld, -?\d+ -?\d+ -?\d+/.test(playerText), playerText);
  if (!hadUserCache) check("The game's user cache names the player", playerText.startsWith(`${TEST_NAME} (host)`), playerText);
  const faceShown = await page.waitForSelector('.players-list img.players-face', { timeout: 20000 }).then(() => true, () => false);
  const faceColours = faceShown ? decodePng(await page.locator('.players-list img.players-face').screenshot()).distinct : 0;
  const ownSkin = faceShown && (await page.locator('.players-list img.players-face').getAttribute('data-own')) === 'true';
  check("The host has a face: their own skin from Mojang, or the game's default when Mojang cannot be reached", faceShown && faceColours >= 4, `${faceColours} colours, ${ownSkin ? 'their own skin' : 'the default face'}`);
  await page.screenshot({ path: path.join(out, '8-players.png') });
  const stood = playerText.match(/(-?\d+) (-?\d+) (-?\d+)/)?.slice(1).map(Number);
  if (stood) {
    await page.getByRole('button', { name: /^Open the 3D view where/ }).click();
    await page
      .waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 })
      .catch(() => {});
    const cam = (await page.locator('.world-view-status span').first().innerText()).split(/\s+/).map(Number);
    const atEyes = cam.length === 3 && Math.floor(cam[0]) === stood[0] && Math.floor(cam[1] - 1.62) === stood[1] && Math.floor(cam[2]) === stood[2];
    check('Open here starts the view at their eyes', atEyes, `camera ${cam.join(' ')}, stood at ${stood.join(' ')}`);
    await page.screenshot({ path: path.join(out, '9-open-here.png') });
    await page.getByRole('button', { name: 'Library', exact: true }).click();
  }

  check('The page logged no errors', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  const firstLine = String(error?.message ?? error).split(/\r?\n/)[0];
  check('Run completes', false, firstLine);
} finally {
  await harness?.close();
  holder.kill();
  if (!hadUserCache) rmSync(userCache, { force: true });
}

// Selecting a world never downloads game files: with a game folder of its
// own that holds none, the preview says why instead.
let offline;
try {
  const emptyGame = mkdtempSync(path.join(os.tmpdir(), 'cubit-no-game-'));
  offline = await launchApp({ clients: null, saves, env: { CUBIT_MINECRAFT: emptyGame } });
  const { page } = offline;
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await page.locator('[data-world]').filter({ has: page.locator('.world-card-name, .world-name', { hasText: /^BuildMuseum$/ }) }).first().click();
  await page.waitForFunction(() => document.querySelector('.details-name h2')?.textContent === 'BuildMuseum', null, { timeout: 10000 }).catch(() => {});
  // Its own answer: until it comes, the preview may still show that of the world selected before.
  const says = () => document.querySelector('.world-preview.unavailable')?.textContent?.includes('not on this computer') ?? false;
  const said = (await page.waitForFunction(() => document.querySelector('.world-preview.loading') !== null, null, { timeout: 2000 }).catch(() => null), await page.waitForFunction(says, null, { timeout: 30000 }).then(() => true, () => false));
  // The cards' pictures need game files too: without them a card shows the world's icon,
  // once each card has tried (they are tried one at a time; until then a card shows it is being drawn).
  await page.waitForFunction(() => document.querySelectorAll('.world-card').length > 0 && document.querySelectorAll('.world-card .picture-loading').length === 0, null, { timeout: 60000 }).catch(() => {});
  const pictures = await page.locator('.world-card-picture > img').count();
  const fallbacks = await page.locator('.world-card-fallback').count();
  check('Without game files the cards show the world\'s icon, not a picture', pictures === 0 && fallbacks >= 3, `${pictures} pictures, ${fallbacks} icons`);
  const text = said ? (await page.locator('.world-preview').innerText()).replace(/\s+/g, ' ') : '';
  const gameCache = path.join(offline.userData, 'game');
  const downloaded = existsSync(gameCache) ? readdirSync(gameCache).filter((f) => f.endsWith('.jar')) : [];
  check('Without game files the preview says why and downloads nothing', said && text.includes('not on this computer') && downloaded.length === 0, text || 'no reason shown');
  rmSync(emptyGame, { recursive: true, force: true });
} catch (error) {
  check('The run without game files completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
} finally {
  await offline?.close();
}

const failed = results.filter((r) => !r.ok).length;
console.log(`\n${results.length - failed} passed, ${failed} failed. Screenshots in ${out}`);
process.exit(failed ? 1 : 0);
