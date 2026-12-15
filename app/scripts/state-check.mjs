// A block's state in Inspect in the built app, on a copy of the corpus's 26.3
// world.
//
// The command line lays a stone plate before the camera with a row of stairs
// on it, saved before the app opens the world. A click with Inspect on a
// stair shows its properties with the values each takes; a choice is one
// step, named, that undo takes back; stone has one state only; a dungeon
// chest turned keeps its loot table. Ctrl+S saves and the command line reads
// the blocks back.
//
//   node scripts/state-check.mjs [output folder]
//
// Needs the corpus's 26.3 world and `cargo build --release -p cubit-cli`.
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-state-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-state-saves-'));
const world = path.join(saves, 'World 26.3');
cpSync(path.join(corpus, 'worlds', '26.3'), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
const stages = mkdtempSync(path.join(os.tmpdir(), 'cubit-state-setup-'));
const setup = (...args) => spawnSync(cubit, ['stage', world, ...args], { encoding: 'utf8', env: { ...process.env, CUBIT_STAGES: stages, CUBIT_BACKUPS: path.join(stages, 'backups') } });
setup('fill', '-70', '84', '-40', '-26', '84', '-4', 'stone');
setup('fill', '-70', '85', '-40', '-26', '110', '-4', 'air');
setup('fill', '-50', '85', '-20', '-46', '85', '-20', 'oak_stairs[facing=east]');
const saved = setup('save');
if (saved.status !== 0) throw new Error(`setting up the space failed: ${saved.stdout}${saved.stderr}`);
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
const meta = async () => (await page.locator('section[aria-labelledby="edit-selection"]').innerText()).replace(/\s+/g, ' ');
const says = async (want) => {
  await page.waitForFunction((w) => new RegExp(w).test((document.querySelector('section[aria-labelledby="edit-selection"]')?.textContent ?? '').replace(/\s+/g, ' ')), want.source, { timeout: 10000 }).catch(() => {});
  return meta();
};
const number = (n) => `${n}`.replace(/\B(?=(\d{3})+$)/g, '[.,]?');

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

  await page.getByRole('button', { name: 'Clear', exact: true }).first().click();
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('i');
  /** A point of the view whose block passes, by what the status bar says under the cursor. */
  const find = async (passes) => {
    for (let fy = 0.35; fy < 0.95; fy += 0.02) {
      for (let fx = 0.3; fx < 0.7; fx += 0.03) {
        await page.mouse.move(view.x + view.width * fx, view.y + view.height * fy);
        await page.waitForTimeout(50);
        const m = /(minecraft:[a-z_]+)\S* at (-?\d+) (-?\d+) (-?\d+),/.exec((await page.locator('.world-view-hover').innerText().catch(() => '')).replace(/\s+/g, ' '));
        if (m && passes(m[1], m.slice(2, 5).map(Number))) return { at: m.slice(2, 5).map(Number), point: [view.x + view.width * fx, view.y + view.height * fy] };
      }
    }
    return null;
  };
  const title = () => page.locator('.object-panel .edit-title').innerText().catch(() => '');
  const value = (name) => page.locator('.object-panel').getByRole('combobox', { name, exact: true }).inputValue();
  const becomes = (name, v) => page.waitForFunction(([n, w]) => document.querySelector(`.object-panel select[aria-label="${n}"]`)?.value === w, [name, v], { timeout: 20000 }).then(() => true, () => false);
  const stair = await find((id) => id === 'minecraft:oak_stairs');
  check('A stair is in view', stair !== null, stair?.at.join(' '));
  await page.mouse.click(...stair.point);
  await becomes('facing', 'east');
  const names = await page.locator('.object-panel select').evaluateAll((all) => all.map((s) => s.getAttribute('aria-label')).sort().join(' '));
  check("A click shows the stair's properties", (await title()) === 'Oak Stairs' && names === 'facing half shape waterlogged' && (await value('facing')) === 'east', `${await title()}: ${names}`);
  const facings = await page.locator('.object-panel select[aria-label="facing"] option').allInnerTexts();
  check('Facing offers the four it takes', [...facings].sort().join(' ') === 'east north south west', facings.join(' '));
  await page.screenshot({ path: path.join(out, '1-stairs.png') });
  await page.locator('.object-panel').getByRole('combobox', { name: 'facing', exact: true }).selectOption('north');
  await waitChanges(1).catch(() => {});
  const row = await firstRow();
  check('A choice is one step, named', new RegExp(`^1 Set facing=north of oak_stairs at ${stair.at.join(' ')} 1 `).test(row) && (await becomes('facing', 'north')), row);
  await page.locator('.object-panel').getByRole('combobox', { name: 'half', exact: true }).selectOption('top');
  await waitChanges(2).catch(() => {});
  await becomes('half', 'top');
  check('The next choice keeps the first', (await value('facing')) === 'north' && (await value('half')) === 'top');
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+z');
  check('Undo takes back the last, and the panel follows', (await becomes('half', 'bottom')) && (await value('facing')) === 'north');

  const stone = await find((id) => id === 'minecraft:stone');
  await page.mouse.click(...stone.point);
  await page.waitForFunction(() => document.querySelector('.object-panel .edit-title')?.textContent === 'Stone', null, { timeout: 20000 }).catch(() => {});
  const plain = (await page.locator('.object-panel').innerText()).replace(/\s+/g, ' ');
  check('Stone has one state only', /This block has one state only/.test(plain), plain);

  // A dungeon chest, picked in the Objects tab.
  await page.keyboard.press('b');
  await page.mouse.click(view.x + view.width * 0.5, view.y + view.height * 0.8);
  await page.mouse.click(view.x + view.width * 0.55, view.y + view.height * 0.85);
  await setBox([16, -2, 46], [24, 2, 52]);
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('i');
  await page.getByRole('tab', { name: 'Objects' }).click();
  await page.locator('.history-content [role="row"]', { hasText: '18 -1 48' }).locator('.objects-pick').click();
  await becomes('facing', 'south');
  const loot = async () => /loot table chests\/simple_dungeon/.test((await page.locator('.object-panel').innerText()).replace(/\s+/g, ' '));
  check('A chest shows its contents and its state', (await value('facing')) === 'south' && (await loot()));
  await page.screenshot({ path: path.join(out, '2-chest.png') });
  await page.locator('.object-panel').getByRole('combobox', { name: 'facing', exact: true }).selectOption('west');
  check('Turned, it keeps its loot table', (await becomes('facing', 'west')) && (await loot()));
  await page.locator('.world-view-canvas').focus();

  await page.keyboard.press('Control+s');
  await waitChanges(0).catch(() => {});
  check('Ctrl+S saves', /No unsaved changes/.test(await badge()), await badge());
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await page.screenshot({ path: path.join(out, 'state-error.png') }).catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
await harness.close();

// A default state is stored, and named, by its id alone: a stair's faces north.
const facing = (x, y, z) => {
  const named = setup('count', ...[x, y, z, x, y, z].map(String)).stdout.split(/\r?\n/)[0] ?? '';
  return /facing=(\w+)/.exec(named)?.[1] ?? (/oak_stairs\t/.test(named) ? 'north' : named);
};
const row = [-50, -49, -48, -47, -46].map((x) => facing(x, 85, -20)).sort().join(' ');
check('Saved: one stair faces north, the others east', row === 'east east east east north', row);
const chest = setup('objects', '18', '-1', '48', '18', '-1', '48').stdout;
check('Saved: the chest faces west with its loot table', facing(18, -1, 48) === 'west' && /simple_dungeon/.test(chest), `${facing(18, -1, 48)} | ${chest.trim()}`);
rmSync(saves, { recursive: true, force: true });
rmSync(stages, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
