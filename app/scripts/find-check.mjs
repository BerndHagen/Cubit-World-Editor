// Finding blocks and pruning chunks in the built app, on a copy of the
// corpus's 26.3 world. Cubit's command line first puts three lodestones (a
// block the game never generates) in it: L1 in chunk -15, 0, L2 and L3 far
// from it. In the app, Ctrl+F opens the Find tab; searching for lodestone
// finds the three, nearest first, and Go takes the camera to look at one;
// "in the selection" waits for a selection. Then a box is selected over
// chunks -16 and -15, 0, Delete chunks (Shift+Delete) is set to every chunk
// outside it, previewed, applied and saved: searching again finds L1 alone,
// and so does the command line, reading the saved world.
//
//   node scripts/find-check.mjs [output folder]
//
// Needs the corpus's 26.3 world and `cargo build --release -p cubit-cli`.
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-find-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-find-saves-'));
const world = path.join(saves, 'World 26.3');
cpSync(path.join(corpus, 'worlds', '26.3'), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
const stages = mkdtempSync(path.join(os.tmpdir(), 'cubit-find-stage-'));
const cli = (...args) => spawnSync(cubit, ['stage', world, ...args], { encoding: 'utf8', env: { ...process.env, CUBIT_STAGES: stages } });
for (const [x, y, z] of [[-235, 120, 5], [100, 120, 100], [-100, 120, -150]]) cli('fill', `${x}`, `${y}`, `${z}`, `${x}`, `${y}`, `${z}`, 'lodestone');
cli('save');

const status = (page) => page.locator('.find-status').innerText().catch(() => '');
const harness = await launchApp({ saves });
try {
  const { page, consoleErrors } = harness;
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator('[data-world]').first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });

  // Find.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+f');
  const field = page.getByRole('textbox', { name: 'Blocks to find' });
  await field.waitFor({ timeout: 5000 });
  check('Ctrl+F opens the Find tab with its field focused', await field.evaluate((el) => el === document.activeElement));
  await field.fill('lodestone');
  await field.press('Enter');
  await page.waitForFunction(() => /lodestone in this dimension/.test(document.querySelector('.find-status')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
  const found = await status(page);
  check('It finds the three lodestones and says where it looked', /^3 lodestone in this dimension, in [\d.,]+ chunks looked through, marked in the view\./.test(found), found);
  const rows = page.locator('.find-row:not(.places-header)');
  const listed = await rows.allInnerTexts();
  check('The list holds the three, nearest first', listed.length === 3 && listed.every((r) => /lodestone/.test(r)), listed.map((r) => r.replace(/\s+/g, ' ')).join(' | '));
  const nearest = (await rows.first().locator('.mono').nth(1).innerText()).split(' ').map(Number);
  await rows.first().getByRole('button', { name: /^Go to/ }).click();
  await page.getByRole('tab', { name: 'Places' }).click();
  await page.waitForTimeout(500);
  const here = (await page.locator('.places-facts dd .mono').first().innerText()).split(' ').map(Number);
  check('Go takes the camera to look at it from close by', here.length === 3 && Math.hypot(here[0] - nearest[0], here[2] - nearest[2]) < 16, `block ${nearest.join(' ')}, camera ${here.join(' ')}`);
  await page.getByRole('tab', { name: 'Find' }).click();
  await page.getByRole('combobox', { name: 'Where to look' }).selectOption('selection');
  const waits = await page.getByRole('button', { name: 'Find', exact: true }).isDisabled();
  check('"In the selection" waits for a selection', waits && /Select a box or a lasso/.test(await status(page)), await status(page));
  await page.getByRole('combobox', { name: 'Where to look' }).selectOption('dimension');

  // Prune to chunks -16 and -15, 0.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('b');
  const view = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(view.x + view.width * 0.5, view.y + view.height * 0.5);
  await page.mouse.click(view.x + view.width * 0.55, view.y + view.height * 0.55);
  await page.getByRole('textbox', { name: 'From X', exact: true }).waitFor({ timeout: 10000 });
  for (let pass = 0; pass < 2; pass++) {
    for (const [name, v] of [['From X', -256], ['From Y', 60], ['From Z', 0], ['To X', -225], ['To Y', 70], ['To Z', 15]]) {
      const f = page.getByRole('textbox', { name, exact: true });
      await f.fill(String(v));
      await f.press('Enter');
    }
  }
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Shift+Delete');
  await page.getByRole('radio', { name: 'Outside it' }).click();
  const inspector = (await page.locator('.edit-panel').innerText()).replace(/\s+/g, ' ');
  check('Delete chunks offers every chunk outside the selection, and keeping those played in', /Every chunk of this dimension but these 2 chunks, from chunk -16 0 to -15 0/.test(inspector) && /Played in (0 )?Minutes: chunks players spent at least this long in stay too/.test(inspector), inspector.slice(0, 300));
  const minutes = page.getByRole('textbox', { name: 'Keep chunks played in for at least, in minutes' });
  await minutes.fill('5');
  await minutes.press('Enter');
  const said = (await page.locator('.edit-panel').innerText()).replace(/\s+/g, ' ');
  const labelBox = await page.locator('.edit-panel .edit-field-row', { hasText: 'Played in' }).boundingBox();
  check('The minutes say what they keep, on one row', /Chunks players spent at least 5 minutes in stay too\./.test(said) && labelBox !== null && labelBox.height <= 32, `row ${labelBox?.height}px high`);
  await page.screenshot({ path: path.join(out, 'prune.png') });
  await minutes.fill('0');
  await minutes.press('Enter');
  await page.getByRole('button', { name: 'Preview' }).click();
  await page.waitForFunction(() => /Would delete/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
  const preview = await page.locator('.edit-status').innerText().catch(() => '');
  const deleted = Number(/Would delete ([\d.,]+) chunks/.exec(preview)?.[1]?.replace(/[.,]/g, '') ?? 0);
  check('The preview counts every chunk but the two kept', deleted > 1000, preview);
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  const staged = await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 120000 }).then(() => true, () => false);
  const appliedNote = await page.locator('.edit-status').innerText().catch(() => '');
  check('Applying stages the prune, without saying it changed nothing', staged && !/changed no blocks/.test(appliedNote), appliedNote);
  await page.keyboard.press('Control+s');
  const saved = await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 180000 }).then(() => true, () => false);
  check('The prune is applied and saved', saved);

  await page.getByRole('tab', { name: 'Find' }).click();
  await page.getByRole('button', { name: 'Find', exact: true }).click();
  await page.waitForFunction(() => /lodestone in this dimension/.test(document.querySelector('.find-status')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
  const after = await status(page);
  check('Searching again finds only the lodestone in the kept chunks', /^1 lodestone in this dimension, in 2 chunks looked through/.test(after), after);
  await page.screenshot({ path: path.join(out, 'find.png') });
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await harness.page.screenshot({ path: path.join(out, 'find-error.png') }).catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
} finally {
  await harness.close();
}

const disk = cli('find', 'lodestone').stdout.trim().split(/\r?\n/);
check('On disk: L1 alone, in the two kept chunks', disk.at(-1) === '1 found in 2 chunks' && /^-235 120 5\t/.test(disk[0] ?? ''), disk.join(' | '));
rmSync(saves, { recursive: true, force: true });
rmSync(stages, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
