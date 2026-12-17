// Checks the feedback a user gets, in the built app, from Bernd's report
// of 2026-12-09:
//
// - The box tool marks the first corner at once, the box grows to the
//   cursor, and the hint says which step comes next.
// - A fill with a block that has properties (oak_log) is drawn as logs, and
//   the saved world holds oak_log[axis=y] as the game writes it, not the
//   bare id the core wrote before.
// - Worlds can be added from anywhere: the Add world button, folders
//   dropped on the window, with words for what happened and why not.
//
//   CUBIT_SAVES=<folder with world copies> node scripts/feedback-check.mjs [world folder name]
//
// Needs the release command line: cargo build --release -p cubit-cli
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { gunzipSync } from 'node:zlib';

import { differingPixels, launchApp, repoDir, resize } from './harness.mjs';

const saves = process.env.CUBIT_SAVES;
if (!saves) throw new Error('Set CUBIT_SAVES to a folder with copies of worlds');
const worldFolder = process.argv[2] ?? 'BuildMuseum';
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

/** The palette names and their counts in a Sponge schematic, as `name[props]` strings. */
function paletteCounts(file) {
  const d = gunzipSync(readFileSync(file));
  let p = 0;
  const u8 = () => d[p++];
  const i16 = () => ((p += 2), d.readInt16BE(p - 2));
  const u16 = () => ((p += 2), d.readUInt16BE(p - 2));
  const i32 = () => ((p += 4), d.readInt32BE(p - 4));
  const str = () => {
    const n = u16();
    p += n;
    return d.toString('utf8', p - n, p);
  };
  const tag = (t) => {
    switch (t) {
      case 1: return u8();
      case 2: return i16();
      case 3: return i32();
      case 4: p += 8; return 0;
      case 5: p += 4; return 0;
      case 6: p += 8; return 0;
      case 7: { const n = i32(); p += n; return d.subarray(p - n, p); }
      case 8: return str();
      case 9: { const et = u8(); const n = i32(); return Array.from({ length: n }, () => tag(et)); }
      case 10: { const o = {}; for (;;) { const et = u8(); if (et === 0) return o; o[str()] = tag(et); } }
      case 11: { const n = i32(); p += 4 * n; return n; }
      case 12: { const n = i32(); p += 8 * n; return n; }
      default: throw new Error(`tag ${t}`);
    }
  };
  u8();
  str();
  let root = tag(10);
  if (root.Schematic) root = root.Schematic;
  const names = Object.fromEntries(Object.entries(root.Blocks.Palette).map(([k, v]) => [v, k]));
  const data = root.Blocks.Data;
  const counts = {};
  for (let i = 0; i < data.length; ) {
    let v = 0;
    let s = 0;
    for (;;) {
      const x = data[i++];
      v |= (x & 0x7f) << s;
      s += 7;
      if (!(x & 0x80)) break;
    }
    counts[names[v]] = (counts[names[v]] ?? 0) + 1;
  }
  return counts;
}

// ---- The box tool and the fill ---------------------------------------------
const copy = mkdtempSync(path.join(os.tmpdir(), 'cubit-feedback-saves-'));
const world = path.join(copy, worldFolder);
cpSync(path.join(saves, worldFolder), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
let box = null;
let harness = await launchApp({ saves: copy });
try {
  const { page, consoleErrors } = harness;
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator('[data-world]').first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await page.waitForFunction(() => document.querySelector('.world-view-canvas')?.dataset.pending === '0', null, { timeout: 180000, polling: 'raf' });

  const canvas = await page.locator('.world-view-canvas').boundingBox();
  const at = (f) => ({ x: canvas.x + canvas.width * f, y: canvas.y + canvas.height * f });
  const hint = () => page.locator('.world-view-hint').innerText();
  const around = { x: canvas.x + canvas.width * 0.5 - 140, y: canvas.y + canvas.height * 0.5 - 140, width: 280, height: 280 };
  const shot = async () => (await page.screenshot({ clip: around })).toString('base64');

  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('b');
  check('Before a click the hint says how to make a box: a drag, or a click for each corner', /^Drag from one block to another .* or click a block for each corner/.test(await hint()), await hint());
  await page.mouse.move(at(0.5).x, at(0.5).y);
  await page.waitForTimeout(400);
  const plain = await shot();
  await page.mouse.click(at(0.5).x, at(0.5).y);
  await page.waitForFunction(() => /^First corner at/.test(document.querySelector('.world-view-hint')?.textContent ?? ''), null, { timeout: 5000 }).catch(() => {});
  const first = await hint();
  check('The first click is answered at once: the hint names the corner and the next step', /^First corner at -?\d+ -?\d+ -?\d+\. Now click the opposite corner/.test(first), first);
  check('The step waited for stands out', await page.locator('.world-view-hint.waiting').isVisible());
  await page.waitForTimeout(300);
  const marked = await shot();
  const markedPixels = await differingPixels(page, plain, marked);
  // 40 pixels in a view 609 px high, where this was first measured; a block's
  // picture scales with the view's height (the field of view is vertical), so
  // a shorter view (a taller panel under it) needs fewer.
  const markNeeded = 40 * (canvas.height / 609) ** 2;
  check('The clicked block is marked in the view', markedPixels > markNeeded, `${markedPixels} pixels changed, ${Math.round(markNeeded)} needed in a view ${Math.round(canvas.height)} px high`);
  await page.mouse.move(at(0.57).x, at(0.57).y, { steps: 6 });
  await page.waitForTimeout(400);
  const grown = await shot();
  const grownPixels = await differingPixels(page, marked, grown);
  check('The box grows from the corner to the cursor before the second click', grownPixels > 40, `${grownPixels} pixels changed`);
  await page.mouse.click(at(0.57).x, at(0.57).y);
  await page.waitForFunction(() => /^Selected/.test(document.querySelector('.world-view-hint')?.textContent ?? ''), null, { timeout: 5000 }).catch(() => {});
  const chosen = await hint();
  check('The second click says what was selected and what to do next', /^Selected \d+ x \d+ x \d+, [\d.,]+ blocks\. Choose what to do on the right/.test(chosen), chosen);
  const names = ['From X', 'From Y', 'From Z', 'To X', 'To Y', 'To Z'];
  box = await Promise.all(names.map(async (n) => Number(await page.getByRole('textbox', { name: n, exact: true }).inputValue())));

  // Fill it with oak logs, by name as a user types it.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Shift+F');
  const field = page.getByRole('textbox', { name: 'Block 1', exact: true });
  await field.fill('oak_log');
  await field.press('Tab');
  const before = await shot();
  await page.keyboard.press('Control+Enter');
  await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 30000 });
  await page.mouse.move(5, 5);
  await page.waitForTimeout(800);
  const after = await shot();
  const changed = await differingPixels(page, before, after);
  check('The view draws the logs that were filled in', changed > 400, `${changed} pixels changed`);
  await page.mouse.move(at(0.5).x, at(0.5).y);
  const hover = await page.waitForFunction(() => document.querySelector('.world-view-hover')?.innerText ?? null, null, { timeout: 5000 }).then((h) => h.jsonValue(), () => '');
  check('The block under the cursor is the log, named with its state', /^minecraft:oak_log\[axis=y\] at /.test(String(hover)), String(hover));
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state')?.textContent ?? ''), null, { timeout: 30000 }).catch(() => {});
  check('Save writes it', /No unsaved changes/.test(await page.locator('.world-view-edit-state').innerText()));
  check('No console errors in the world', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} finally {
  await harness.close();
}
if (box) {
  const file = path.join(copy, 'filled.schem');
  const r = spawnSync(cubit, ['stage', world, 'export', ...box.map(String), file], { encoding: 'utf8', env: { ...process.env, CUBIT_STAGES: mkdtempSync(path.join(os.tmpdir(), 'cubit-feedback-stage-')) } });
  const counts = r.status === 0 ? paletteCounts(file) : {};
  const logs = Object.entries(counts).filter(([k]) => k.startsWith('minecraft:oak_log'));
  check(
    'The saved world holds oak_log[axis=y], every property as the game writes it',
    logs.length === 1 && logs[0][0] === 'minecraft:oak_log[axis=y]',
    logs.map(([k, n]) => `${n} ${k}`).join(', ') || `${r.stdout}${r.stderr}`.trim(),
  );
}
rmSync(copy, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });

// ---- Adding worlds -------------------------------------------------------
const lib = mkdtempSync(path.join(os.tmpdir(), 'cubit-feedback-library-'));
const savesOnly = path.join(lib, 'saves');
mkdirSync(savesOnly);
cpSync(path.join(saves, worldFolder), path.join(savesOnly, worldFolder), { recursive: true });
const elsewhere = path.join(lib, 'elsewhere', 'Server');
// A server's folder: its world is the "world" folder inside.
cpSync(path.join(saves, worldFolder), path.join(elsewhere, 'world'), { recursive: true });
const empty = path.join(lib, 'empty');
mkdirSync(empty);
const zip = path.join(lib, 'world.zip');
writeFileSync(zip, 'PK');
for (const w of [path.join(savesOnly, worldFolder), path.join(elsewhere, 'world')]) rmSync(path.join(w, 'session.lock'), { force: true });
harness = await launchApp({ saves: savesOnly, env: { CUBIT_TEST_ADD_FOLDER: elsewhere } });
try {
  const { page, consoleErrors } = harness;
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  const add = page.locator('.app-sources').getByRole('button', { name: 'Add world' });
  check('The library has an Add world button beside the list', await add.isVisible());
  check('The corner picture is gone', (await page.locator('.sidebar-art, .cubit-island').count()) === 0);
  const rows = () => page.locator('[data-world]').count();
  check('It starts with the one world of the saves folder', (await rows()) === 1);

  await page.evaluate(() => {
    const dt = new DataTransfer();
    dt.items.add(new File(['x'], 'World'));
    window.dispatchEvent(new DragEvent('dragenter', { dataTransfer: dt, bubbles: true }));
  });
  await page.waitForTimeout(100);
  const overlay = await page.locator('.file-drop').innerText().catch(() => '');
  check('Dragging files over the window says what a drop does', /Drop to add to the library[\s\S]*server's folder/.test(overlay), overlay.replace(/\s+/g, ' '));
  await page.evaluate(() => {
    const dt = new DataTransfer();
    dt.items.add(new File(['x'], 'World'));
    window.dispatchEvent(new DragEvent('dragleave', { dataTransfer: dt, bubbles: true }));
  });
  await page.waitForTimeout(100);
  check('Leaving takes the message away', (await page.locator('.file-drop').count()) === 0);

  // The button: the folder chosen (here the server's folder) adds the world inside it, selected and named.
  await add.click();
  await page.waitForFunction(() => /is in the library/.test(document.querySelector('.app-note')?.textContent ?? ''), null, { timeout: 10000 }).catch(() => {});
  const said = await page.locator('.app-note').innerText().catch(() => '');
  check('Add world adds the world inside a server folder and says so', /is in the library\./.test(said) && (await rows()) === 2, said);
  const selected = await page.locator('[data-world][aria-selected="true"]').getAttribute('data-world').catch(() => '');
  check('The added world is selected', (selected ?? '').endsWith(`Server${path.sep}world`) && (await page.locator('.details-name h2').innerText()) === worldFolder, selected ?? '');
  const r2 = await page.evaluate((p) => window.cubit.library.addPaths(p), [zip, empty]);
  check('An archive and a folder without worlds say why they add nothing', r2.added.length === 0 && /archive\. Unpack it first/.test(r2.problems[0] ?? '') && /holds no Minecraft world/.test(r2.problems[1] ?? ''), r2.problems.join(' | '));
  const r3 = await page.evaluate((p) => window.cubit.library.addPaths(p), [path.join(savesOnly, worldFolder)]);
  check('A world already shown is only named again, not added twice', r3.added.length === 1 && r3.library.sources.length === 2, `${r3.library.sources.length} sources`);
  check('No console errors in the library', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} finally {
  await harness.close();
  rmSync(lib, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}

const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length} of ${results.length} passed`);
process.exit(failed.length === 0 ? 0 : 1);
