// Masks and the global mask in the built app, on a copy of the corpus's 26.3
// world.
//
// The command line lays a row in cleared air at y 102, z -10, saved before
// the app opens the world: an oak log (x -248), a birch log, oak planks,
// stone, and air (-244). In the app the box selection takes the row and
// Replace takes masks in WorldEdit's mask language: a tag less a block, a
// list with a space after its comma, a tag the version lacks named as the
// reason; `#region` is the selection it was set with, `#dregion` the one there
// is now, `#clipboard` what is still as it was copied. The global mask `=y<102` holds a fill, a cut (Ctrl+X) and the
// selection's history names; a mistyped one holds every edit but a biome's.
// Ctrl+S saves and the command line reads the blocks back.
//
//   node scripts/masks-check.mjs [output folder]
//
// Needs the corpus's 26.3 world and `cargo build --release -p cubit-cli`.
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-masks-check'));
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
const ROW = [
  [-248, 'oak_log'],
  [-247, 'birch_log'],
  [-246, 'oak_planks'],
  [-245, 'stone'],
];

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-masks-saves-'));
const world = path.join(saves, 'World 26.3');
cpSync(path.join(corpus, 'worlds', '26.3'), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
const stages = mkdtempSync(path.join(os.tmpdir(), 'cubit-masks-setup-'));
const setup = (...args) => spawnSync(cubit, ['stage', world, ...args], { encoding: 'utf8', env: { ...process.env, CUBIT_STAGES: stages, CUBIT_BACKUPS: path.join(stages, 'backups') } });
setup('fill', '-252', '98', '-14', '-232', '110', '-6', 'air');
for (const [x, block] of ROW) setup('fill', ...[x, Y, Z, x, Y, Z].map(String), block);
const saved = setup('save');
if (saved.status !== 0) throw new Error(`setting up the row failed: ${saved.stdout}${saved.stderr}`);
/** What a block is, as `cubit stage <world> count` names it. */
const cell = (x, y) => setup('count', ...[x, y, Z, x, y, Z].map(String)).stdout.split(/\r?\n/)[0]?.split('\t')[1] ?? '';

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
const reason = async (want) => {
  await page.waitForFunction((w) => new RegExp(w).test(document.querySelector('.edit-status')?.textContent ?? ''), want.source, { timeout: 10000 }).catch(() => {});
  return status();
};
const previewButton = () => page.getByRole('button', { name: 'Preview' });
const globalShown = () => page.locator('.world-view-global-mask');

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

  // Replace with masks.
  await page.locator('.world-view-canvas').focus();
  await page.getByRole('button', { name: /^Replace/ }).first().click();
  await setBox([-248, Y, Z], [-244, Y, Z]);
  await field('Block 1').fill('gold_block');
  const mask = field('Replace only');
  const without = await reason(/Name the blocks to replace/);
  check('Replace without a mask says what to name', /##logs/.test(without) && (await previewButton().isDisabled()), without);
  await mask.fill('##nologs');
  const unknown = await reason(/not a block tag/);
  check("A tag the world's version lacks is named, and nothing can run", /##nologs/.test(unknown) && (await previewButton().isDisabled()), unknown);
  await mask.fill('stone, oak_planks');
  const list = await preview();
  check('A list with a space after its comma matches both blocks', /Would change 2 blocks/.test(list), list);
  await mask.fill('mymod:crate');
  const mod = await preview();
  check("A mod's block is taken as written", /Would change 0 blocks|no blocks|nothing/i.test(mod), mod);
  await mask.fill('#clipboard');
  const uncopied = await reason(/copied/);
  check('#clipboard without a copy says so', /copied/.test(uncopied) && (await previewButton().isDisabled()), uncopied);
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+c');
  await page.waitForFunction(() => !/copied/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
  await page.getByRole('button', { name: /^Replace/ }).first().click();
  await field('Block 1').fill('gold_block');
  await mask.fill('##logs !birch_log');
  const logs = await preview();
  check('##logs !birch_log matches the oak log alone', /Would change 1 block\b/.test(logs), logs);
  await page.screenshot({ path: path.join(out, '1-replace.png') });
  await page.keyboard.press('Control+Enter');
  await waitChanges(1).catch(() => {});
  const replaced = await firstRow();
  check('The history names the mask', /^1 Replace ##logs !birch_log with gold_block /.test(replaced), replaced);

  await mask.fill('#clipboard');
  const same = await preview();
  check('#clipboard matches what is still as it was copied', /Would change 4 blocks/.test(same), same);
  await mask.fill('#existing');
  await setBox([-247, Y, Z], [-246, Y, Z]);
  await field('Global mask').fill('#region');
  await globalShown().waitFor({ timeout: 10000 }).catch(() => {});
  await setBox([-248, Y, Z], [-244, Y, Z]);
  await field('Block 1').fill('glass');
  const fixed = await preview();
  check('#region stays the selection it was set with', /Would change 2 blocks/.test(fixed), fixed);
  await field('Global mask').fill('#dregion');
  await page.waitForFunction(() => /#dregion/.test(document.querySelector('.world-view-global-mask')?.textContent ?? ''), null, { timeout: 10000 }).catch(() => {});
  const moving = await preview();
  check('#dregion follows the selection', /Would change 4 blocks/.test(moving), moving);
  await field('Global mask').fill('');
  await page.waitForFunction(() => !document.querySelector('.world-view-global-mask'), null, { timeout: 10000 }).catch(() => {});

  // The global mask holds a fill.
  await page.getByRole('button', { name: /^Fill/ }).first().click();
  await setBox([-240, 100, Z], [-240, 103, Z]);
  await field('Block 1').fill('glass');
  const global = field('Global mask');
  await global.fill('=y<');
  const bad = await reason(/The global mask/);
  check('A mistyped global mask holds the fill and says why', /ends too soon/.test(bad) && (await previewButton().isDisabled()), bad);
  check('It is not shown as set', (await globalShown().count()) === 0);
  await global.fill('=y<102');
  await globalShown().waitFor({ timeout: 10000 }).catch(() => {});
  const shown = await globalShown().innerText().catch(() => '');
  check('The status bar shows the global mask', /Global mask =y<102/.test(shown), shown);
  const fill = await preview();
  check('A fill of four blocks changes the two it matches', /Would change 2 blocks/.test(fill), fill);
  await page.screenshot({ path: path.join(out, '2-global.png') });
  await page.keyboard.press('Control+Enter');
  await waitChanges(2).catch(() => {});
  const filled = await firstRow();
  check('The history names the global mask', /^2 Fill with glass, within =y<102 /.test(filled), filled);

  // Typed and taken back at once, the mask in force is the one typed last.
  await global.fill('=y<101');
  await global.fill('=y<102');
  await page.waitForTimeout(500);
  await field('Block 1').fill('stone');
  const again = await preview();
  check('A mask typed and taken back leaves the last one in force', /Would change 2 blocks/.test(again), again);

  // A cut copies the whole box and clears only what the mask matches.
  await setBox([-240, 100, Z], [-240, 101, Z]);
  await global.fill('=y<101');
  await page.waitForFunction(() => /=y<101/.test(document.querySelector('.world-view-global-mask')?.textContent ?? ''), null, { timeout: 10000 }).catch(() => {});
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+x');
  await waitChanges(3).catch(() => {});
  const cut = await firstRow();
  check('A cut is held to it too', /^3 Cut, within =y<101 /.test(cut), cut);

  await global.fill('');
  await page.waitForFunction(() => !document.querySelector('.world-view-global-mask'), null, { timeout: 10000 }).catch(() => {});
  check('An empty field frees the edits', (await globalShown().count()) === 0);

  // Find takes the same language.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+f');
  const find = page.getByRole('textbox', { name: 'Blocks to find' });
  await find.fill('glass =x==-240 && z==-10');
  await page.getByRole('button', { name: 'Find', exact: true }).click();
  await page.waitForFunction(() => document.querySelectorAll('.find-row, .find-list li, .find-result').length > 0, null, { timeout: 60000 }).catch(() => {});
  const found = (await page.locator('.activity').innerText().catch(() => page.locator('body').innerText())).replace(/\s+/g, ' ');
  check('Find takes an expression and finds the glass left', /-240,? 101,? -10/.test(found), found.slice(0, 160));

  await page.keyboard.press('Control+s');
  await waitChanges(0).catch(() => {});
  check('Ctrl+S saves', /No unsaved changes/.test(await badge()), await badge());
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await page.screenshot({ path: path.join(out, 'masks-error.png') }).catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
await harness.close();

const expect = [
  [-248, Y, 'minecraft:gold_block', 'the oak log is gold'],
  [-247, Y, 'minecraft:birch_log', 'the birch log stays'],
  [-246, Y, 'minecraft:oak_planks', 'the planks stay'],
  [-240, 100, 'minecraft:air', 'the cut cleared the glass it matches'],
  [-240, 101, 'minecraft:glass', 'the cut left the glass above'],
  [-240, 102, 'minecraft:air', 'the fill stopped below y 102'],
];
for (const [x, y, block, what] of expect) {
  const got = cell(x, y);
  check(`Saved: ${what}`, got.startsWith(block), got);
}
rmSync(saves, { recursive: true, force: true });
rmSync(stages, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
