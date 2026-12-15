// Draining and settling fluids in the built app, on a copy of the corpus's
// 26.3 world.
//
// The command line walls in a row of single cells at y 102, z -10 with
// stone and fills them, saved before the app opens the world: flowing water
// (x -248), flowing lava (-246), a water source (-244), kelp (-242), a
// waterlogged slab (-240) and a lava source (-238). In the app the box
// selection takes the row; Shift+L chooses Fluids. Settle with water and lava
// makes the two flowing ones sources; drain with water and "Dry waterlogged
// blocks", lava unchecked, empties the source and the kelp, dries the slab
// and leaves the lava. Each preview must name what the apply stages, and
// unchecking both fluids must stop the operation with a reason. Ctrl+S saves;
// the command line then reads each cell back.
//
//   node scripts/fluids-check.mjs [output folder]
//
// Needs the corpus's 26.3 world and `cargo build --release -p cubit-cli`.
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-fluids-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const Y = 102;
const Z = -10;
const CELLS = [
  [-248, 'water[level=3]'],
  [-246, 'lava[level=5]'],
  [-244, 'water'],
  [-242, 'kelp'],
  [-240, 'oak_slab[type=bottom,waterlogged=true]'],
  [-238, 'lava'],
];

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-fluids-saves-'));
const world = path.join(saves, 'World 26.3');
cpSync(path.join(corpus, 'worlds', '26.3'), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
const stages = mkdtempSync(path.join(os.tmpdir(), 'cubit-fluids-setup-'));
const setup = (...args) => spawnSync(cubit, ['stage', world, ...args], { encoding: 'utf8', env: { ...process.env, CUBIT_STAGES: stages, CUBIT_BACKUPS: path.join(stages, 'backups') } });
setup('fill', '-250', '100', '-12', '-236', '104', '-8', 'stone');
for (const [x, block] of CELLS) setup('fill', ...[x, Y, Z, x, Y, Z].map(String), block);
const saved = setup('save');
if (saved.status !== 0) throw new Error(`setting up the cells failed: ${saved.stdout}${saved.stderr}`);
/** What a cell holds, as `cubit stage <world> count` names it. */
const cell = (x) => setup('count', ...[x, Y, Z, x, Y, Z].map(String)).stdout.split(/\r?\n/)[0]?.split('\t')[1] ?? '';

const harness = await launchApp({ saves });
const { page, consoleErrors } = harness;
const field = (name) => page.getByRole('textbox', { name, exact: true });
const setBox = async (from, to) => {
  for (let pass = 0; pass < 2; pass++) {
    for (const [i, axis] of ['X', 'Y', 'Z'].entries()) {
      for (const [name, v] of [[`From ${axis}`, from[i]], [`To ${axis}`, to[i]]]) {
        await field(name).fill(String(v));
        await field(name).press('Enter');
      }
    }
  }
};
const status = async () => (await page.locator('.edit-status').innerText().catch(() => '')).replace(/\s+/g, ' ');
const badge = () => page.locator('.world-view-edit-state .badge').innerText();
const waitChanges = (n) =>
  page.waitForFunction((n) => new RegExp(n === 0 ? 'No unsaved changes' : `^${n} unsaved change`).test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), n, { timeout: 120000 });
const preview = async () => {
  await page.getByRole('button', { name: 'Preview' }).click();
  await page.waitForFunction(() => /Would change/.test(document.querySelector('.edit-status')?.textContent ?? '') || !!document.querySelector('.edit-error'), null, { timeout: 60000 }).catch(() => {});
  return status();
};
const firstRow = async () => (await page.locator('.history-body .history-row').first().innerText()).replace(/\s+/g, ' ');
const setChecked = async (name, on) => {
  const box = page.getByRole('checkbox', { name, exact: true });
  if ((await box.isChecked()) !== on) await box.click();
};

try {
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator(`[data-world="${world.replace(/\\/g, '\\\\')}"]`).first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('b');
  const view = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(view.x + view.width * 0.5, view.y + view.height * 0.8);
  await page.mouse.click(view.x + view.width * 0.55, view.y + view.height * 0.85);
  await field('From X').waitFor({ timeout: 10000 });

  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Shift+L');
  check('Shift+L chooses Fluids, with its section', (await page.locator('.edit-title').innerText()) === 'Fluids' && (await page.locator('#edit-fluids').count()) === 1);

  // Settle the two flowing cells: water and lava.
  await setBox([-248, Y, Z], [-246, Y, Z]);
  await page.getByRole('radio', { name: 'Settle', exact: true }).click();
  check('Settle hides the waterlogged option, which only draining has', (await page.getByRole('checkbox', { name: 'Dry waterlogged blocks', exact: true }).count()) === 0);
  await setChecked('Water', false);
  await setChecked('Lava', false);
  const none = await status();
  check('With neither fluid checked the operation says why it cannot run', /Choose water, lava or both/.test(none) && (await page.getByRole('button', { name: 'Preview' }).isDisabled()), none);
  await setChecked('Water', true);
  await setChecked('Lava', true);
  const settle = await preview();
  check('Settle previews the two flowing cells', /Would change 2 blocks/.test(settle), settle);
  await page.keyboard.press('Control+Enter');
  await waitChanges(1).catch(() => {});
  const settleRow = await firstRow();
  check('Apply stages it, named for the fluids', /^1 Settle water and lava /.test(settleRow), settleRow);

  // Drain water, drying the slab; lava stays.
  await setBox([-244, Y, Z], [-238, Y, Z]);
  await page.getByRole('radio', { name: 'Drain', exact: true }).click();
  await setChecked('Lava', false);
  await setChecked('Dry waterlogged blocks', true);
  const drain = await preview();
  check('Drain previews the source, the kelp and the slab, not the lava', /Would change 3 blocks/.test(drain), drain);
  await page.screenshot({ path: path.join(out, '1-drain.png') });
  await page.keyboard.press('Control+Enter');
  await waitChanges(2).catch(() => {});
  const drainRow = await firstRow();
  check('Apply stages it, named for what it takes', /^2 Drain water and waterlogged blocks /.test(drainRow), drainRow);

  await page.keyboard.press('Control+s');
  await waitChanges(0).catch(() => {});
  check('Ctrl+S saves both', /No unsaved changes/.test(await badge()), await badge());
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await page.screenshot({ path: path.join(out, 'fluids-error.png') }).catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
await harness.close();

const held = Object.fromEntries(CELLS.map(([x]) => [x, cell(x)]));
const expect = [
  [-248, 'minecraft:water', 'the flowing water is a source'],
  [-246, 'minecraft:lava', 'the flowing lava is a source'],
  [-244, 'minecraft:air', 'the water source is air'],
  [-242, 'minecraft:air', 'the kelp is air'],
  [-240, 'minecraft:oak_slab', 'the slab holds no water'],
  [-238, 'minecraft:lava', 'the lava stays'],
];
for (const [x, block, what] of expect) check(`Saved: ${what}`, held[x] === block || (block === 'minecraft:oak_slab' && /^minecraft:oak_slab(\[type=bottom\])?$/.test(held[x])), held[x]);
rmSync(saves, { recursive: true, force: true });
rmSync(stages, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
