// An MCEdit schematic from before 1.13 in the built app: a small one written
// here (stone and a chest holding a damaged, enchanted diamond sword below,
// red wool above, a pig named Bob) opened with Ctrl+O, Browse other files,
// into a world of the corpus's 26.3. The app says what it holds and that it
// was made before 1.13, pastes it, and saves the world; Cubit's command line
// then finds the pasted box the same as the file, brought into 26.3's form,
// block for block with the chest's sword.
//
//   node scripts/legacy-check.mjs [output folder]
//
// Needs the corpus's 26.3 world, `cargo build --release -p cubit-cli` and
// `cargo build --release -p cubit-world --example structure_check`.
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import zlib from 'node:zlib';

import { launchApp, repoDir, resize } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-legacy-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const exe = (name, dir = '') => path.join(repoDir, 'target', 'release', dir, process.platform === 'win32' ? `${name}.exe` : name);
const cubit = exe('cubit');
const structureCheck = exe('structure_check', 'examples');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

// ----- A tiny MCEdit schematic, written as big-endian NBT.
const nbt = {
  name: (s) => {
    const b = Buffer.from(s, 'utf8');
    const len = Buffer.alloc(2);
    len.writeUInt16BE(b.length);
    return Buffer.concat([len, b]);
  },
  tag(type, name, payload) {
    return Buffer.concat([Buffer.from([type]), this.name(name), payload]);
  },
  short: (v) => { const b = Buffer.alloc(2); b.writeInt16BE(v); return b; },
  int: (v) => { const b = Buffer.alloc(4); b.writeInt32BE(v); return b; },
  double: (v) => { const b = Buffer.alloc(8); b.writeDoubleBE(v); return b; },
  bytes(arr) { return Buffer.concat([this.int(arr.length), Buffer.from(arr.map((v) => v & 255))]); },
  compound(entries) { return Buffer.concat([...entries, Buffer.from([0])]); },
  list(type, items) { return Buffer.concat([Buffer.from([type]), this.int(items.length), ...items]); },
};
const sword = nbt.compound([
  nbt.tag(1, 'Slot', Buffer.from([0])),
  nbt.tag(8, 'id', nbt.name('minecraft:diamond_sword')),
  nbt.tag(2, 'Damage', nbt.short(7)),
  nbt.tag(1, 'Count', Buffer.from([1])),
  nbt.tag(10, 'tag', nbt.compound([nbt.tag(9, 'ench', nbt.list(10, [nbt.compound([nbt.tag(2, 'id', nbt.short(16)), nbt.tag(2, 'lvl', nbt.short(2))])]))])),
]);
const chest = nbt.compound([
  nbt.tag(8, 'id', nbt.name('minecraft:chest')),
  nbt.tag(3, 'x', nbt.int(1)), nbt.tag(3, 'y', nbt.int(0)), nbt.tag(3, 'z', nbt.int(0)),
  nbt.tag(9, 'Items', nbt.list(10, [sword])),
]);
const pig = nbt.compound([
  nbt.tag(8, 'id', nbt.name('Pig')),
  nbt.tag(9, 'Pos', nbt.list(6, [nbt.double(2.5), nbt.double(1), nbt.double(0.5)])),
  nbt.tag(8, 'CustomName', nbt.name('Bob')),
]);
// 3 x 2 x 1, y then z then x: stone, chest (south), stone; red wool, air, air.
const schematic = path.join(out, 'tiny.schematic');
writeFileSync(
  schematic,
  zlib.gzipSync(
    nbt.tag(10, 'Schematic', nbt.compound([
      nbt.tag(2, 'Width', nbt.short(3)), nbt.tag(2, 'Height', nbt.short(2)), nbt.tag(2, 'Length', nbt.short(1)),
      nbt.tag(8, 'Materials', nbt.name('Alpha')),
      nbt.tag(7, 'Blocks', nbt.bytes([1, 54, 1, 35, 0, 0])),
      nbt.tag(7, 'Data', nbt.bytes([0, 3, 0, 14, 0, 0])),
      nbt.tag(9, 'TileEntities', nbt.list(10, [chest])),
      nbt.tag(9, 'Entities', nbt.list(10, [pig])),
    ])),
  ),
);

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-legacy-saves-'));
const world = path.join(saves, 'World 26.3');
cpSync(path.join(corpus, 'worlds', '26.3'), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });

let pasteAt = null;
const harness = await launchApp({ saves, env: { CUBIT_TEST_OPEN_FILE: schematic } });
try {
  const { page, consoleErrors } = harness;
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator('[data-world]').first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+o');
  await page.getByRole('dialog', { name: 'Schematic library' }).waitFor({ timeout: 5000 });
  await page.getByRole('button', { name: 'Browse other files…' }).click();
  await page.waitForFunction(() => /Opened tiny\.schematic/.test(document.querySelector('.history-notice')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
  const opened = await page.locator('.history-notice').innerText().catch(() => '');
  check('Ctrl+O opens the MCEdit schematic and says what it holds', /Opened tiny\.schematic: 3 x 2 x 1/.test(opened), opened);
  const panel = (await page.locator('.edit-panel').innerText()).replace(/\s+/g, ' ');
  check('The paste panel says it was made before 1.13', /Made in a version before 1\.13 \(an MCEdit schematic/.test(panel), panel.slice(0, 300));
  const box = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await page.waitForFunction(() => document.querySelector('[aria-label="Paste X"]'), null, { timeout: 10000 }).catch(() => {});
  pasteAt = await Promise.all(['X', 'Y', 'Z'].map((a) => page.locator(`[aria-label="Paste ${a}"]`).inputValue().then(Number).catch(() => NaN)));
  check('A click places the paste', pasteAt.every(Number.isFinite), pasteAt.join(' '));
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 30000 }).catch(() => {});
  await page.keyboard.press('Control+s');
  const saved = await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 }).then(() => true, () => false);
  check('The paste is saved into the world', saved);
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await harness.page.screenshot({ path: path.join(out, 'legacy-error.png') }).catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
} finally {
  await harness.close();
}

if (pasteAt?.every(Number.isFinite)) {
  const far = pasteAt.map((v, i) => v + [3, 2, 1][i] - 1);
  const exported = path.join(out, 'pasted.nbt');
  const stages = mkdtempSync(path.join(os.tmpdir(), 'cubit-legacy-stage-'));
  const env = { ...process.env, CUBIT_STAGES: stages };
  const r = spawnSync(cubit, ['stage', world, 'export', ...pasteAt.map(String), ...far.map(String), exported], { encoding: 'utf8', env });
  rmSync(stages, { recursive: true, force: true });
  const same = r.status === 0 ? spawnSync(structureCheck, ['--same', schematic, exported], { encoding: 'utf8' }) : { status: 1, stdout: r.stderr };
  check('The saved world holds the schematic in 26.3\'s form, block for block, the chest\'s sword with it', same.status === 0, `${same.stdout ?? ''}${same.stderr ?? ''}`.split(/\r?\n/).slice(0, 3).join(' | '));
}
rmSync(saves, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
