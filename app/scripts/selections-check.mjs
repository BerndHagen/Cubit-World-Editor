// Selections other than a box in the built app, on a copy of the corpus's 26.3
// world: the ellipsoid and the cylinder inscribed in a box, the convex hull of
// clicked corners, and several selections at once.
//
// The command line clears the space x -252 to -232, y 98 to 120, z -14 to 6
// and saves before the app opens the world. In the app an 11 x 11 x 11 box
// becomes its ellipsoid (the 739 blocks of WorldEdit's sphere of radius 5,
// counted here by its rule) and is filled; a cylinder is kept, a box added
// and both filled at once; the kept selection and the new one move together.
// The lasso makes a convex hull of corners clicked on the ground, whose count
// grows with a corner, and Backspace takes one back. Ctrl+S saves and the
// command line counts the blocks.
//
//   node scripts/selections-check.mjs [output folder]
//
// Needs the corpus's 26.3 world and `cargo build --release -p cubit-cli`.
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-selections-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

/** The blocks of WorldEdit's ellipsoid (or with no y its disc) of a radius: each offset's shares of radius + 0.5, squared, at most 1. */
const within = (r, flat = false) => {
  let n = 0;
  for (let y = flat ? 0 : -r; y <= (flat ? 0 : r); y++) for (let z = -r; z <= r; z++) for (let x = -r; x <= r; x++) if ((x * x + y * y + z * z) / (r + 0.5) ** 2 <= 1) n++;
  return n;
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-selections-saves-'));
const world = path.join(saves, 'World 26.3');
cpSync(path.join(corpus, 'worlds', '26.3'), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
const stages = mkdtempSync(path.join(os.tmpdir(), 'cubit-selections-setup-'));
const setup = (...args) => spawnSync(cubit, ['stage', world, ...args], { encoding: 'utf8', env: { ...process.env, CUBIT_STAGES: stages, CUBIT_BACKUPS: path.join(stages, 'backups') } });
setup('fill', '-252', '98', '-14', '-232', '120', '6', 'air');
const saved = setup('save');
if (saved.status !== 0) throw new Error(`setting up the space failed: ${saved.stdout}${saved.stderr}`);
/** How many blocks of a kind the space holds, as the command line counts them. */
const count = (block) => {
  const row = setup('count', '-252', '98', '-14', '-232', '120', '6').stdout.split(/\r?\n/).map((l) => l.split('\t')).find((c) => c[1] === `minecraft:${block}`);
  return Number(row?.[0] ?? 0);
};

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

  const sphere = within(5);
  const disc = within(3, true);
  // An ellipsoid where the camera looks, for the picture.
  const near = [];
  for (const axis of ['X', 'Y', 'Z']) near.push(Number(await field(`From ${axis}`).inputValue()));
  await setBox([near[0] - 8, near[1] - 2, near[2] - 8], [near[0] + 8, near[1] + 10, near[2] + 8]);
  await page.getByRole('radio', { name: 'Ellipsoid', exact: true }).click();
  await says(/its ellipsoid [\d.,]+ blocks/);
  await page.waitForTimeout(300);
  await page.screenshot({ path: path.join(out, '0-in-view.png') });

  // The ellipsoid in a box.
  await page.getByRole('button', { name: /^Fill/ }).first().click();
  await setBox([-250, 100, -12], [-240, 110, -2]);
  await page.getByRole('radio', { name: 'Ellipsoid', exact: true }).click();
  const ellipsoid = await says(new RegExp(`its ellipsoid ${number(sphere)} blocks`));
  check(`The ellipsoid in an 11-block cube holds the ${sphere} blocks of WorldEdit's sphere of radius 5`, new RegExp(`its ellipsoid ${number(sphere)} blocks`).test(ellipsoid), ellipsoid);
  check('Walls and faces are offered for the whole box only', (await page.locator('#edit-part').count()) === 0);
  await page.screenshot({ path: path.join(out, '1-ellipsoid.png') });
  await field('Block 1').fill('glass');
  const sphereFill = await preview();
  check('A fill previews exactly those', new RegExp(`Would change ${number(sphere)} blocks`).test(sphereFill), sphereFill);
  await page.keyboard.press('Control+Enter');
  await waitChanges(1).catch(() => {});

  // A cylinder kept, a box added: both at once.
  await setBox([-250, 112, -12], [-244, 114, -6]);
  await page.getByRole('radio', { name: 'Cylinder', exact: true }).click();
  const cylinder = await says(new RegExp(`its cylinder ${number(3 * disc)} blocks`));
  check(`The cylinder in a 7 x 3 x 7 box holds ${3 * disc} blocks`, new RegExp(`its cylinder ${number(3 * disc)} blocks`).test(cylinder), cylinder);
  await page.getByRole('button', { name: 'Add another', exact: true }).click();
  const kept = await meta();
  check('Add another keeps it and waits for the next', /1 kept; select another, or work on it/.test(kept), kept);
  const alone = await preview();
  check('A kept selection can be worked on alone', new RegExp(`Would change ${number(3 * disc)} blocks`).test(alone), alone);
  await page.locator('.world-view-canvas').focus();
  await page.mouse.click(view.x + view.width * 0.5, view.y + view.height * 0.8);
  await page.mouse.click(view.x + view.width * 0.55, view.y + view.height * 0.85);
  await field('From X').waitFor({ timeout: 10000 });
  await page.getByRole('radio', { name: 'Box', exact: true }).click();
  // One column of the box lies in the cylinder's axis: counted once.
  await setBox([-247, 112, -9], [-247, 118, -9]);
  const both = await says(/This one and 1 kept/);
  check('The panel says both are selected, and the box that holds them', /This one and 1 kept, within 7 x 7 x 7/.test(both), both);
  await field('Block 1').fill('gold_block');
  const bothFill = await preview();
  check('A fill takes both, the blocks in both once', new RegExp(`Would change ${number(3 * disc + 4)} blocks`).test(bothFill), bothFill);
  await page.screenshot({ path: path.join(out, '2-two.png') });
  await page.keyboard.press('Control+Enter');
  await waitChanges(2).catch(() => {});

  // Both moved together, the selections following.
  await page.getByRole('button', { name: /^Move/ }).first().click();
  await field('Move by X').fill('3');
  await field('Move by X').press('Enter');
  await page.keyboard.press('Control+Enter');
  await waitChanges(3).catch(() => {});
  // The field follows the selection a frame after the history shows the step.
  await page.waitForFunction(() => document.querySelector('input[aria-label="From X"]')?.value === '-244', null, { timeout: 5000 }).catch(() => {});
  const moved = Number(await field('From X').inputValue());
  check('A move takes both, and the selection follows', moved === -244, `From X ${moved}`);
  await page.getByRole('button', { name: /^Fill/ }).first().click();
  await field('Block 1').fill('diamond_block');
  const after = await preview();
  check('What is selected after the move is what moved', new RegExp(`Would change ${number(3 * disc + 4)} blocks`).test(after), after);
  await page.getByRole('button', { name: 'Clear', exact: true }).first().click();
  check('Clear drops the kept ones too', /Nothing selected/.test(await meta()), await meta());

  // A convex hull of corners clicked on the ground.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('o');
  await page.getByRole('radio', { name: 'Convex hull', exact: true }).click();
  const at = (fx, fy) => page.mouse.click(view.x + view.width * fx, view.y + view.height * fy);
  const blocks = (text) => Number((/corners?, ([\d.,]+) blocks?/.exec(text)?.[1] ?? '0').replace(/[.,]/g, ''));
  await at(0.3, 0.8);
  await at(0.5, 0.75);
  await at(0.45, 0.88);
  const three = await says(/3 corners, [\d.,]+ block/);
  await at(0.6, 0.85);
  const four = await says(/4 corners, [\d.,]+ block/);
  check('Each corner clicked grows the hull', blocks(four) > blocks(three) && blocks(three) >= 3, `${three} | ${four}`);
  const hullFill = await preview();
  check('A fill previews the blocks the panel counts', Number((/Would change ([\d.,]+) block/.exec(hullFill)?.[1] ?? '0').replace(/[.,]/g, '')) === blocks(four), hullFill);
  await page.screenshot({ path: path.join(out, '3-hull.png') });
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Backspace');
  const back = await says(/3 corners, [\d.,]+ block/);
  check('Backspace takes the last corner back', blocks(back) === blocks(three), back);
  await page.getByRole('radio', { name: 'Columns', exact: true }).click();
  const columns = await says(/Lasso/);
  check('The same corners become columns', /3 corners, within/.test(columns), columns);
  await page.locator('.world-view-canvas').focus();

  await page.keyboard.press('Control+s');
  await waitChanges(0).catch(() => {});
  check('Ctrl+S saves', /No unsaved changes/.test(await badge()), await badge());
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await page.screenshot({ path: path.join(out, 'selections-error.png') }).catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
await harness.close();

check('Saved: the sphere, less what nothing took', count('glass') === within(5), `${count('glass')} glass`);
check('Saved: the cylinder and the column, moved', count('gold_block') === 3 * within(3, true) + 4, `${count('gold_block')} gold`);
rmSync(saves, { recursive: true, force: true });
rmSync(stages, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
