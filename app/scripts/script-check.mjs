// Scripts in the built app, on a copy of the corpus's 26.3 world.
//
// The command line clears a space and lays a stone plate with a chest of
// items on it, saved before the app opens the world. In the app Shift+Y
// shows Cubit's own scripts; Maze previews and applies what the same script
// makes on the command line, as one undoable step; a setting out of its
// range and a wrong block stop it in words; the palette fills a block
// setting; the chest report prints its items and changes nothing; a script
// that never ends is cancelled; one written in the editor is checked as it
// is typed, saved as a file of its own, stops with its line, is mended from
// there and runs; a file put into the folder is listed when the window is
// come back to. Ctrl+S saves and the command line reads the blocks back.
//
//   node scripts/script-check.mjs [output folder]
//
// Needs the corpus's 26.3 world and `cargo build --release -p cubit-cli`.
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { appDir, launchApp, repoDir, resize } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-script-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${String(detail).slice(0, 300)})` : ''}`);
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-script-saves-'));
const world = path.join(saves, 'World 26.3');
cpSync(path.join(corpus, 'worlds', '26.3'), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
const stages = mkdtempSync(path.join(os.tmpdir(), 'cubit-script-setup-'));
const setup = (...args) => spawnSync(cubit, ['stage', world, ...args.map(String)], { encoding: 'utf8', env: { ...process.env, CUBIT_STAGES: stages, CUBIT_BACKUPS: path.join(stages, 'backups') } });
setup('fill', -70, 84, -44, -26, 84, -4, 'stone');
setup('fill', -70, 85, -44, -26, 112, -4, 'air');
setup('fill', -60, 85, -10, -60, 85, -10, 'chest');
setup('object', -60, 85, -10, 'item', 3, 'diamond', 12);
setup('object', -60, 85, -10, 'item', 4, 'bread', 2);
if (setup('save').status !== 0) throw new Error('setting up the space failed');
const MAZE = [[-58, 85, -42], [-38, 87, -22]];
const samples = path.join(appDir, 'src', 'scripts');
/** What the maze holds, made by the command line with the app's seed and settings, then discarded. */
const counted = () => setup('count', ...MAZE.flat()).stdout.split(/\r?\n/).filter((l) => /\tminecraft:/.test(l)).map((l) => l.replace(/\[.*/, '').trim()).sort().join('; ');
const made = setup('script', path.join(samples, 'maze.js'), ...MAZE.flat(), 'way=3').stdout;
const mazeBlocks = /- (\d+) blocks/.exec(made)?.[1];
const mazeCount = counted();
setup('discard');

const harness = await launchApp({ saves });
const { page, consoleErrors } = harness;
const field = (name) => page.getByRole('textbox', { name, exact: true });
const button = (name) => page.locator('.edit-panel').getByRole('button', { name, exact: true });
const setBox = async (from, to) => {
  for (let pass = 0; pass < 2; pass++)
    for (const [i, axis] of ['X', 'Y', 'Z'].entries())
      for (const [name, v] of [[`From ${axis}`, from[i]], [`To ${axis}`, to[i]]]) {
        await field(name).fill(String(v));
        await field(name).press('Enter');
      }
};
const textOf = async (selector) => (await page.locator(selector).innerText().catch(() => '')).replace(/\s+/g, ' ');
const status = () => textOf('.edit-status');
const until = async (want, selector = '.edit-status', timeout = 60000) => {
  await page.waitForFunction(([w, s]) => new RegExp(w).test((document.querySelector(s)?.textContent ?? '').replace(/\s+/g, ' ')), [want.source, selector], { timeout }).catch(() => {});
  return textOf(selector);
};
const waitChanges = (n) => page.waitForFunction((n) => new RegExp(n === 0 ? 'No unsaved changes' : `^${n} unsaved change`).test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), n, { timeout: 120000 }).then(() => true, () => false);
const choose = (label) => page.getByRole('combobox', { name: 'Script', exact: true }).selectOption({ label });
const digits = (n) => new RegExp(String(n).replace(/\B(?=(\d{3})+$)/g, '[.,]?'));

try {
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  const scriptsFolder = await page.evaluate(async () => (await window.cubit.scripts.list()).folder);
  await page.locator(`[data-world="${world.replace(/\\/g, '\\\\')}"]`).first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Shift+Y');
  check('Shift+Y chooses Script', (await textOf('.edit-title')) === 'Script');
  await page.waitForFunction(() => [...document.querySelectorAll('.edit-panel option')].some((o) => o.textContent === 'Maze'), null, { timeout: 10000 }).catch(() => {});
  const offered = await page.getByRole('combobox', { name: 'Script', exact: true }).locator('option').allInnerTexts();
  check("Cubit's own scripts are offered by name", ['Age a building', 'Gradient', 'Light every floor', 'Maze', 'Rolling hills', 'What the chests hold'].every((n) => offered.includes(n)), offered.join(', '));
  check('Without a selection it says to select', /Select blocks first/.test(await status()), await status());
  const view = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(view.x + view.width * 0.5, view.y + view.height * 0.8);
  await page.mouse.click(view.x + view.width * 0.55, view.y + view.height * 0.85);
  await field('From X').waitFor({ timeout: 10000 });
  await setBox(...MAZE);

  // A maze, with a setting changed.
  await choose('Maze');
  check('A script says what it does and asks for its settings', /Builds a maze/.test(await textOf('.edit-panel')) && (await field('Width of the ways').count()) === 1);
  await field('Width of the ways').fill('3');
  await field('Width of the ways').press('Enter');
  await button('Preview').click();
  const would = await until(/Would change/);
  check('Preview counts what the script makes on the command line', digits(mazeBlocks).test(would) && Number(mazeBlocks) > 200, `${would} / ${mazeBlocks}`);
  check('What it prints is shown', /A maze of 5 x 5/.test(await textOf('.script-printed')), await textOf('.script-printed'));
  check('Preview stages nothing', /No unsaved changes/.test(await textOf('.world-view-edit-state .badge')));
  await page.keyboard.press('Control+Enter');
  check('Ctrl+Enter applies it as one step', await waitChanges(1));
  await page.waitForTimeout(1500);
  await page.screenshot({ path: path.join(out, '1-maze.png') });
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+z');
  check('One undo takes it back', await waitChanges(0));
  await page.keyboard.press('Control+y');
  check('And redo brings it again', await waitChanges(1));

  // Settings that cannot be.
  await field('Walls').fill('nonsense_block');
  await button('Preview').click();
  const wrong = await until(/stopped/);
  check('A block that is none stops it in words, with the line', /nothing changed\. Line \d+: minecraft:nonsense_block is not a block/.test(wrong), wrong);
  await field('Walls').fill('');
  await field('Walls').focus();
  const palette = page.locator('.palette');
  await palette.getByRole('textbox', { name: 'Search blocks' }).fill('gold_block');
  await palette.locator('[role="option"][title="gold_block"]').click();
  check('The palette fills the block setting', (await field('Walls').inputValue()) === 'gold_block', await field('Walls').inputValue());
  await field('Walls').fill('4 stone_bricks, mossy_stone_bricks');

  // A report: nothing changes.
  await setBox([-70, 84, -44], [-26, 90, -4]);
  await choose('What the chests hold');
  await page.locator('.edit-actions .button.primary').click();
  const told = await until(/container/, '.script-printed');
  check('The chest report lists the items, the most first', /1 container 12 diamond 2 bread/.test(told), told);
  check('And changes nothing', /changed no blocks/.test(await status()) && /^1 unsaved/.test(await textOf('.world-view-edit-state .badge')), await status());

  // One of one's own.
  await button('New').click();
  const editor = page.locator('.script-editor');
  const text = editor.getByRole('textbox', { name: 'The script', exact: true });
  check('New opens a script to start from', /@name My script/.test(await text.inputValue()) && /reads as a script/.test(await until(/reads as/, '.script-editor-state', 5000)));
  await text.fill('// @name Forever\nlet n = 0;\nwhile (true) n++;\n');
  await editor.getByRole('textbox', { name: "The script's file name" }).fill('forever');
  await editor.getByRole('button', { name: 'Save and close' }).click();
  await editor.waitFor({ state: 'detached', timeout: 10000 }).catch(() => {});
  check('It is saved as a file of its own', existsSync(path.join(scriptsFolder, 'forever.js')));
  await button('Preview').click();
  await page.waitForTimeout(1200);
  const cancel = page.locator('.edit-job').getByRole('button', { name: 'Cancel' });
  check('A script that never ends can be cancelled', await cancel.click({ timeout: 5000 }).then(() => true, () => false));
  const stopped = await until(/Cancelled/, '.edit-status', 10000);
  check('And it is said', /Cancelled; nothing changed/.test(stopped), stopped);

  await button('New').click();
  await text.fill('let a = ;');
  const state = await until(/Line 1/, '.script-editor-state', 5000);
  check('A mistake is told as it is typed', /Line 1: a value is missing/.test(state), state);
  await text.fill("// @name Tower\n// @setting high integer 3 1..9 Height\nprint('start');\nconst { min } = selection;\nfor (let i = 0; i < settings.high; i++) world.put(min.x, min.y + i, min.z, 'gold_block');\n");
  await editor.getByRole('textbox', { name: "The script's file name" }).fill('tower');
  await page.screenshot({ path: path.join(out, '2-editor.png') });
  await page.keyboard.press('Escape');
  check('Esc with changes not saved asks first', /Not saved yet/.test(await textOf('.script-editor-state')));
  await text.press('Control+s');
  await page.waitForFunction((f) => f, true);
  await page.waitForTimeout(500);
  check('Ctrl+S saves and stays, and the world is not saved', existsSync(path.join(scriptsFolder, 'tower.js')) && (await editor.count()) === 1 && /^1 unsaved/.test(await textOf('.world-view-edit-state .badge')));
  await page.keyboard.press('Escape');
  await setBox([-32, 85, -10], [-30, 95, -8]);
  await page.locator('.edit-actions .button.primary').click();
  const broke = await until(/stopped/);
  check('A failing script says its line and changes nothing', /Line 5: world has no put\(\)/.test(broke) && /^1 unsaved/.test(await textOf('.world-view-edit-state .badge')), broke);
  check('What it printed until then is kept', /start/.test(await textOf('.script-printed')));
  await page.screenshot({ path: path.join(out, '3-failed.png') });
  await button('Go to line 5, where it stopped').click();
  const chosenText = await text.evaluate((t) => t.value.slice(t.selectionStart, t.selectionEnd));
  check('Go to line opens the editor there', /world\.put/.test(chosenText), chosenText);
  await text.fill((await text.inputValue()).replace('world.put', 'world.set'));
  await editor.getByRole('button', { name: 'Save and close' }).click();
  await editor.waitFor({ state: 'detached', timeout: 10000 }).catch(() => {});
  check('Mended, it is saved over its file', readFileSync(path.join(scriptsFolder, 'tower.js'), 'utf8').includes('world.set('));
  await page.locator('.edit-actions .button.primary').click();
  check('And runs', await waitChanges(2), await status());

  // A file from elsewhere.
  writeFileSync(path.join(scriptsFolder, 'from outside.js'), "// @name From outside\nprint('hello');\n");
  await page.evaluate(() => window.dispatchEvent(new Event('focus')));
  await page.waitForFunction(() => [...document.querySelectorAll('.edit-panel option')].some((o) => o.textContent === 'From outside'), null, { timeout: 10000 }).catch(() => {});
  check('A file put into the folder is listed', (await page.getByRole('combobox', { name: 'Script', exact: true }).locator('option').allInnerTexts()).includes('From outside'));

  await setBox([-68, 85, -42], [-30, 110, -14]);
  await choose('Rolling hills');
  await page.screenshot({ path: path.join(out, '4-hills.png') });
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+s');
  check('Ctrl+S saves the world', await waitChanges(0));
  check('The saved maze is the command line\'s, block for block in number', counted() === mazeCount && mazeCount.length > 20, `${counted()} / ${mazeCount}`);
  check('The tower stands', /3\tminecraft:gold_block/.test(setup('count', -32, 85, -10, -30, 95, -8).stdout));
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (e) {
  check('The check ran to its end', false, e.stack);
  await page.screenshot({ path: path.join(out, 'stopped.png') }).catch(() => {});
} finally {
  await harness.close();
  rmSync(saves, { recursive: true, force: true });
  rmSync(stages, { recursive: true, force: true });
}
const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed; pictures in ${out}`);
process.exit(failed ? 1 : 0);
