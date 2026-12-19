// The magic wand's Hole in the built app, on a copy of the corpus's 26.3 world.
//
// The command line turns the ground around one spot into a stone plate with a
// shaft and, off its bottom, a room under an overhang, and saves before the
// app opens the world. In the app the wand's Hole, clicked on the shaft's
// floor side, must take the air the command line's fill-hole counts there;
// a radius too small must say the hole goes on, and a depth must cap it. The
// fill stages it and Ctrl+S saves; the command line finds no air left.
//
//   node scripts/hole-check.mjs [output folder]
//
// Needs the corpus's 26.3 world and `cargo build --release -p cubit-cli`.
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-hole-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-hole-saves-'));
const world = path.join(saves, 'World 26.3');
cpSync(path.join(corpus, 'worlds', '26.3'), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
const stages = mkdtempSync(path.join(os.tmpdir(), 'cubit-hole-setup-'));
const setup = (...args) => spawnSync(cubit, ['stage', world, ...args], { encoding: 'utf8', env: { ...process.env, CUBIT_STAGES: stages, CUBIT_BACKUPS: path.join(stages, 'backups') } });
// A plate before the camera, open above, with a pit 8 x 4 x 8 and a room 5 x 2 x 2 off its floor, under its west edge.
setup('fill', '-70', '70', '-40', '-26', '84', '-4', 'stone');
setup('fill', '-70', '85', '-40', '-26', '110', '-4', 'air');
setup('fill', '-52', '81', '-24', '-45', '84', '-17', 'air');
setup('fill', '-57', '81', '-21', '-53', '82', '-20', 'air');
const PIT = 8 * 4 * 8;
const ROOM = 5 * 2 * 2;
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
  await page.keyboard.press('m');
  await page.getByRole('radio', { name: 'Hole', exact: true }).click();
  const set = async (name, v) => {
    await field(name).fill(String(v));
    await field(name).press('Enter');
  };
  // Finds where the pit's floor shows: the hover names the block under the cursor.
  let spot = null;
  for (let fy = 0.3; fy < 0.95 && !spot; fy += 0.03) {
    for (let fx = 0.35; fx < 0.7 && !spot; fx += 0.04) {
      await page.mouse.move(view.x + view.width * fx, view.y + view.height * fy);
      await page.waitForTimeout(60);
      const hover = await page.locator('.world-view-hover').innerText().catch(() => '');
      const m = /at (-?\d+) (-?\d+) (-?\d+), (?:top|up)/.exec(hover.replace(/\s+/g, ' '));
      // In the pit itself: natural ground at that height may show before it.
      const inPit = m && Number(m[1]) >= -52 && Number(m[1]) <= -45 && Number(m[3]) >= -24 && Number(m[3]) <= -17;
      if (inPit && Number(m[2]) === 80) spot = [view.x + view.width * fx, view.y + view.height * fy];
    }
  }
  check("The pit's floor is in view", spot !== null);
  // From the floor: only the floor's level and nothing above.
  await page.mouse.click(...spot);
  const floor = await says(/blocks of air/);
  check('Clicked at the floor it takes that level and the room there, nothing above', new RegExp(`${number(64 + ROOM / 2)} blocks of air from`).test(floor), floor);
  await page.screenshot({ path: path.join(out, '1-floor.png') });
  await set('Hole radius', 3);
  await page.mouse.click(...spot);
  const short = await says(/goes on past the radius/);
  check('A radius too small says the hole goes on', /goes on past the radius/.test(short), short);
  await set('Hole radius', 24);

  // The whole pit from its rim: its wall's top level, by a click on the wall.
  let wall = null;
  for (let fy = 0.3; fy < 0.95 && !wall; fy += 0.015) {
    for (let fx = 0.35; fx < 0.7 && !wall; fx += 0.04) {
      await page.mouse.move(view.x + view.width * fx, view.y + view.height * fy);
      await page.waitForTimeout(60);
      const hover = (await page.locator('.world-view-hover').innerText().catch(() => '')).replace(/\s+/g, ' ');
      const m = /at (-?\d+) (-?\d+) (-?\d+), (north|south|west|east)/.exec(hover);
      const pit = m && Number(m[1]) >= -53 && Number(m[1]) <= -44 && Number(m[3]) >= -25 && Number(m[3]) <= -16;
      if (pit && Number(m[2]) === 84) wall = [view.x + view.width * fx, view.y + view.height * fy];
    }
  }
  check("The pit's wall is in view", wall !== null);
  await page.mouse.click(...wall);
  const whole = await says(new RegExp(`${number(PIT + ROOM)} blocks of air`));
  check('From its rim it takes the whole pit and the room under the overhang', new RegExp(`${number(PIT + ROOM)} blocks of air`).test(whole), whole);
  await page.screenshot({ path: path.join(out, '2-pit.png') });
  await page.getByRole('checkbox', { name: /Under overhangs too/ }).uncheck();
  await page.mouse.click(...wall);
  const down = await says(new RegExp(`${number(PIT)} blocks of air`));
  check('Straight down only, the room stays', new RegExp(`\\b${number(PIT)} blocks of air`).test(down), down);
  await set('Hole depth', 2);
  await page.mouse.click(...wall);
  const two = await says(new RegExp(`${number(PIT / 2)} blocks of air`));
  check('A depth of 2 takes two levels', new RegExp(`\\b${number(PIT / 2)} blocks of air`).test(two), two);

  await set('Hole depth', 64);
  await page.getByRole('checkbox', { name: /Under overhangs too/ }).check();
  await page.mouse.click(...wall);
  await says(new RegExp(`${number(PIT + ROOM)} blocks of air`));
  await page.getByRole('button', { name: /^Fill/ }).first().click();
  await field('Block 1').fill('water');
  const filled = await preview();
  check('A fill previews the hole', new RegExp(`Would change ${number(PIT + ROOM)} blocks`).test(filled), filled);
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  await waitChanges(1).catch(() => {});
  await page.waitForTimeout(800);
  await page.screenshot({ path: path.join(out, '3-water.png') });

  await page.keyboard.press('Control+s');
  await waitChanges(0).catch(() => {});
  check('Ctrl+S saves', /No unsaved changes/.test(await badge()), await badge());
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await page.screenshot({ path: path.join(out, 'hole-error.png') }).catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
await harness.close();

const left = setup('count', '-57', '81', '-24', '-45', '84', '-17').stdout;
const water = Number(left.split(/\r?\n/).map((l) => l.split('\t')).find((c) => c[1]?.startsWith('minecraft:water'))?.[0] ?? 0);
check('Saved: the hole is water, none of it air', water === PIT + ROOM && !/minecraft:air/.test(left), `${water} water`);
rmSync(saves, { recursive: true, force: true });
rmSync(stages, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
