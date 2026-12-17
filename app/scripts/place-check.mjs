// Game feature in the built app, on a copy of the corpus's 26.3 world: the
// game's own server places one of its features or templates into the
// selection as it is staged.
//
// Before the app starts, the command line stages (and does not save) a floor
// of grass blocks at y 99 under a box of air (x -10 to 10, y 100 to 130,
// z -10 to 10), high above the land. In the app that box is selected and
// Game feature (Shift+P) chosen: the version's features are offered; oak,
// typed without its namespace, is previewed, which agrees to the EULA first
// and runs the 26.3 server on the staged chunks (the grass is there only
// staged, so a tree that grows proves the server got the land as staged);
// Apply stages one step named for it without running the server again; a
// box of air above (y 140 to 160) refuses a diamond ore vein, which has no
// stone there to replace, with the game's own words (a tree, in the game's
// place command, grows in the air too);
// the template minecraft:igloo/top is loaded into the first box's west part;
// Save writes it all. On disk the box holds oak logs on the grass and the
// igloo's snow, and the world reads back byte for byte.
//
//   node scripts/place-check.mjs [output folder]
//
// Needs the corpus's 26.3 world and `cargo build --release -p cubit-cli`;
// reaches Mojang's servers the first time.
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-place-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-place-saves-'));
const world = path.join(saves, 'World 26.3');
cpSync(path.join(corpus, 'worlds', '26.3'), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });

const harness = await launchApp({ saves });
const cli = (...args) => spawnSync(cubit, args, { encoding: 'utf8', env: { ...process.env, CUBIT_STAGES: harness.stages, CUBIT_BACKUPS: harness.backups } });
/** How many of a block, by id whatever its state, the box holds as staged. */
const found = (block, box) => {
  const line = cli('stage', world, 'count', ...box, 'blocks').stdout.split(/\r?\n/).find((l) => l.split('\t')[1] === `minecraft:${block}`);
  return Number(line?.split('\t')[0] ?? 0);
};
const BOX = ['-10', '100', '-10', '10', '130', '10'];
cli('stage', world, 'fill', '-10', '100', '-10', '10', '130', '10', 'air');
cli('stage', world, 'fill', '-10', '99', '-10', '10', '99', '10', 'grass_block');
// A marker in the box, staged only: it comes back with the box only if the server got the box as staged.
cli('stage', world, 'fill', '8', '110', '8', '8', '110', '8', 'gold_block');
check('Before: a floor of grass under a box of air with one gold block, staged and not saved', found('grass_block', ['-10', '99', '-10', '10', '99', '10']) === 441 && found('oak_log', BOX) === 0 && found('gold_block', BOX) === 1);

/** Selects a box by its typed corners. */
async function selectBox(page, [x1, y1, z1, x2, y2, z2]) {
  for (let pass = 0; pass < 2; pass++) {
    for (const [name, v] of [['From X', x1], ['From Y', y1], ['From Z', z1], ['To X', x2], ['To Y', y2], ['To Z', z2]]) {
      const f = page.getByRole('textbox', { name, exact: true });
      await f.fill(v);
      await f.press('Enter');
    }
  }
}

/** Previews and waits for its count or an error; the status line or the error. */
async function preview(page) {
  await page.getByRole('button', { name: 'Preview', exact: true }).click();
  await page.waitForFunction(() => /Would change|The game's server/i.test(document.querySelector('.edit-panel')?.textContent ?? ''), null, { timeout: 600000 }).catch(() => {});
  return (await page.locator('.edit-panel').innerText()).replace(/\s+/g, ' ');
}

try {
  const { page, consoleErrors } = harness;
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator('[data-world]').first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });

  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('b');
  const view = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(view.x + view.width * 0.5, view.y + view.height * 0.5);
  await page.mouse.click(view.x + view.width * 0.55, view.y + view.height * 0.55);
  await page.getByRole('textbox', { name: 'From X', exact: true }).waitFor({ timeout: 10000 });
  await selectBox(page, BOX);

  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Shift+P');
  const pressed = await page.getByRole('button', { name: /^Game feature/ }).first().getAttribute('aria-pressed');
  await page.waitForFunction(() => (document.querySelectorAll('#edit-place-ids option').length ?? 0) > 50, null, { timeout: 20000 }).catch(() => {});
  const offered = await page.locator('#edit-place-ids option').evaluateAll((os) => os.map((o) => o.value));
  check('Shift+P opens Game feature with the version\'s features', pressed === 'true' && offered.includes('minecraft:oak') && offered.length > 100, `${offered.length} offered; pressed ${pressed}`);
  const field = page.getByRole('combobox', { name: 'The feature to place' }).or(page.getByRole('textbox', { name: 'The feature to place' }));
  await field.fill('oak');
  const panel = (await page.locator('.edit-panel').innerText()).replace(/\s+/g, ' ');
  check('It says where it places and what it keeps', /Placed at 0 100 0, the middle of the selection's floor/.test(panel) && /what would reach beyond it is left out/.test(panel), panel.slice(panel.indexOf('Placed at'), panel.indexOf('Placed at') + 120));
  await page.getByRole('button', { name: 'I agree to the EULA' }).click();

  const tree = await preview(page);
  const blocks = Number(/Would change ([\d.,]+) blocks/.exec(tree)?.[1]?.replace(/[.,]/g, '') ?? 0);
  check('The preview counts the tree the server grew on the staged grass', blocks >= 5, /Would change[^.]*\./.exec(tree)?.[0] ?? tree.slice(0, 200));
  await page.locator('.world-view-canvas').focus();
  const applyStarted = Date.now();
  await page.keyboard.press('Control+Enter');
  await page.waitForFunction(() => /Place minecraft:oak/.test(document.querySelector('.history-content')?.textContent ?? ''), null, { timeout: 120000 }).catch(() => {});
  const applySeconds = (Date.now() - applyStarted) / 1000;
  const history = (await page.locator('.history-content').innerText().catch(() => '')).replace(/\s+/g, ' ');
  check('Applying stages one step named for it, from the preview\'s land', /Place minecraft:oak/.test(history) && applySeconds < 30, `${applySeconds.toFixed(1)} s`);

  // In the air, an ore vein has no stone to replace: the game says so, nothing changes.
  await selectBox(page, ['-10', '140', '-10', '10', '160', '10']);
  await page.getByRole('textbox', { name: 'The feature to place' }).or(page.getByRole('combobox', { name: 'The feature to place' })).fill('minecraft:ore_diamond_small');
  const refused = await preview(page);
  check('Where the game cannot place it, its own words say so', /did not place it: Failed to place feature/.test(refused), (/The game's server[^.]*\.?/.exec(refused)?.[0] ?? refused).slice(0, 160));

  // A template, loaded by its lowest north-west corner.
  await selectBox(page, ['-10', '100', '-10', '-1', '130', '10']);
  await page.getByRole('radio', { name: 'Template' }).click();
  await page.getByRole('textbox', { name: 'The template to place' }).or(page.getByRole('combobox', { name: 'The template to place' })).fill('minecraft:igloo/top');
  const igloo = await preview(page);
  const iglooBlocks = Number(/Would change ([\d.,]+) blocks/.exec(igloo)?.[1]?.replace(/[.,]/g, '') ?? 0);
  check('A template is loaded at the selection\'s corner', iglooBlocks > 50, /Would change[^.]*\./.exec(igloo)?.[0] ?? igloo.slice(0, 200));
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  await page.waitForFunction(() => /Place minecraft:igloo\/top/.test(document.querySelector('.history-content')?.textContent ?? ''), null, { timeout: 120000 }).catch(() => {});
  await page.screenshot({ path: path.join(out, 'place.png') });
  await page.keyboard.press('Control+s');
  const saved = await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 180000 }).then(() => true, () => false);
  check('The placements are saved', saved);
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await harness.page.screenshot({ path: path.join(out, 'place-error.png') }).catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
const logs = found('oak_log', BOX);
const snow = found('snow_block', BOX);
const marker = found('gold_block', BOX);
const verified = cli('verify', world).stdout.trim().split(/\r?\n/).at(-1) ?? '';
await harness.close();
check('On disk: the oak grew on the grass, the igloo stands beside it', logs >= 4 && snow > 20, `${logs} oak logs, ${snow} snow blocks`);
check('The server worked on the box as staged: the staged gold block came back with it', marker === 1, `${marker} gold blocks`);
check('The world reads and writes back byte for byte', /byte for byte/.test(verified), verified);
rmSync(saves, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
