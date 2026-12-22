// Formulas and Revolve in the built app, on a copy of the corpus's 26.3 world.
//
// The command line clears a space before the camera and lays a stone plate,
// saved before the app opens the world. In the app Generate takes the Ring
// example over a box, whose count, outline and preview must be what the
// expression gives here; hollow keeps fewer; a mistyped expression is named
// and stops it. Deform moves a stair and its chest; Revolve repeats them to
// four around an axis; the noise examples make land and cells of wool by
// their old numbers; Deform takes the pillar from the copy; the Biome mode holds a biome to an expression.
// Ctrl+S saves and the command line reads the blocks back.
//
//   node scripts/formula-check.mjs [output folder]
//
// Needs the corpus's 26.3 world and `cargo build --release -p cubit-cli`.
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-formula-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

/** The Ring example over 21 x 21 x 21 blocks, as the expression has it. */
const ring = (i, j, k) => (0.75 - Math.sqrt(((i - 10) / 10) ** 2 + ((k - 10) / 10) ** 2)) ** 2 + ((j - 10) / 10) ** 2 < 0.25 ** 2;
let RING = 0;
let HOLLOW = 0;
for (let i = 0; i < 21; i++)
  for (let j = 0; j < 21; j++)
    for (let k = 0; k < 21; k++)
      if (ring(i, j, k)) {
        RING++;
        if ([[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]].some(([a, b, c]) => !ring(i + a, j + b, k + c))) HOLLOW++;
      }

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-formula-saves-'));
const world = path.join(saves, 'World 26.3');
cpSync(path.join(corpus, 'worlds', '26.3'), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
const stages = mkdtempSync(path.join(os.tmpdir(), 'cubit-formula-setup-'));
const setup = (...args) => spawnSync(cubit, ['stage', world, ...args], { encoding: 'utf8', env: { ...process.env, CUBIT_STAGES: stages, CUBIT_BACKUPS: path.join(stages, 'backups') } });
setup('fill', '-70', '84', '-44', '-26', '84', '-4', 'stone');
setup('fill', '-70', '85', '-44', '-26', '112', '-4', 'air');
const saved = setup('save');
if (saved.status !== 0) throw new Error(`setting up the space failed: ${saved.stdout}${saved.stderr}`);
/** How many blocks of a kind the space holds, as the command line counts them. */
const count = (block, a = [-70, 84, -44], b = [-26, 112, -4]) =>
  setup('count', ...[...a, ...b].map(String)).stdout.split(/\r?\n/).map((l) => l.split('\t')).filter((c) => c[1]?.replace(/\[.*/, '') === `minecraft:${block}`).reduce((n, c) => n + Number(c[0]), 0);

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

  const panel = async () => (await page.locator('.edit-panel').innerText()).replace(/\s+/g, ' ');
  const panelSays = async (want) => {
    await page.waitForFunction((w) => new RegExp(w).test((document.querySelector('.edit-panel')?.textContent ?? '').replace(/\s+/g, ' ')), want.source, { timeout: 10000 }).catch(() => {});
    return panel();
  };
  const previewButton = () => page.getByRole('button', { name: 'Preview' });
  const expression = page.locator('textarea.edit-formula');

  // Generate.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Shift+T');
  check('Shift+T chooses Formula', (await page.locator('.edit-title').innerText()) === 'Formula');
  check('Without an expression it says what to do', /Write an expression, or choose an example/.test(await status()) && (await previewButton().isDisabled()), await status());
  await setBox([-58, 88, -34], [-38, 108, -14]);
  await expression.fill('x^2 + w < 1');
  await page.waitForFunction(() => /not known/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 10000 }).catch(() => {});
  check('A mistake is named and nothing can run', /"w" is not known/.test(await status()) && (await previewButton().isDisabled()), await status());
  await page.getByRole('combobox', { name: 'Examples' }).selectOption('Ring');
  check('An example fills the expression in', /0\.75 - sqrt/.test(await expression.inputValue()));
  const counted = await panelSays(new RegExp(`${number(RING)} blocks, outlined in amber`));
  check(`Its ${RING} blocks are counted and outlined as it is typed`, new RegExp(`${number(RING)} blocks, outlined`).test(counted), counted.slice(0, 400));
  await page.waitForTimeout(300);
  await page.screenshot({ path: path.join(out, '1-ring.png') });
  await page.getByRole('checkbox', { name: /^Hollow/ }).check();
  const hollow = await panelSays(new RegExp(`${number(HOLLOW)} blocks, outlined in amber`));
  check(`Hollow keeps ${HOLLOW}`, new RegExp(`${number(HOLLOW)} blocks, outlined`).test(hollow));
  await page.getByRole('checkbox', { name: /^Hollow/ }).uncheck();
  await field('Block 1').fill('gold_block');
  const would = await preview();
  check('The preview changes exactly those', new RegExp(`Would change ${number(RING)} blocks`).test(would), would);
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  await waitChanges(1).catch(() => {});
  const row = await firstRow();
  check('The step is named for it', /^1 Generate gold_block where \(0\.75 - sqrt/.test(row), row);

  // Deform: the ring leant over by its example.
  await page.getByRole('radio', { name: 'Deform', exact: true }).click();
  await setBox([-64, 88, -34], [-32, 108, -14]);
  await page.getByRole('combobox', { name: 'Examples' }).selectOption('Lean');
  check('The example brings its coordinates', (await page.getByRole('radio', { name: 'Center', exact: true }).getAttribute('aria-checked')) === 'true');
  const lean = await preview();
  check('A deformation previews', /Would change [\d.,]+ blocks/.test(lean) && !/change 0 /.test(lean), lean);
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  await waitChanges(2).catch(() => {});
  await page.waitForTimeout(800);
  await page.screenshot({ path: path.join(out, '2-lean.png') });

  // Revolve: a pillar beside the axis, to four.
  await page.getByRole('button', { name: /^Fill/ }).first().click();
  await setBox([-48, 85, -32], [-48, 87, -31]);
  await field('Block 1').fill('diamond_block');
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  await waitChanges(3).catch(() => {});
  await page.keyboard.press('Shift+K');
  check('Shift+K chooses Revolve, which asks for the axis', (await page.locator('.edit-title').innerText()) === 'Revolve' && /Say where the axis/.test(await status()), await status());
  for (const [name, v] of [['Axis X', '-48'], ['Axis Z', '-24.5']]) {
    await field(name).fill(v);
    await field(name).press('Enter');
  }
  await field('Copies around the axis').fill('6');
  await field('Copies around the axis').press('Enter');
  await page.waitForTimeout(300);
  await page.screenshot({ path: path.join(out, '3-revolve.png') });
  await field('Copies around the axis').fill('2');
  await field('Copies around the axis').press('Enter');
  const two = await preview();
  check('Two around an axis between blocks add the six opposite', /Would change 6 blocks/.test(two), two);
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  await waitChanges(4).catch(() => {});
  const turned = await firstRow();
  check('The step names the axis', /^4 Revolve to 2 around -48 -24\.5 6 /.test(turned), turned);

  // The noise examples: land, and wool chosen by its old numbers.
  await page.keyboard.press('Shift+T');
  await page.getByRole('radio', { name: 'Generate', exact: true }).click();
  await setBox([-68, 104, -43], [-59, 111, -36]);
  await page.getByRole('combobox', { name: 'Examples' }).selectOption('Rolling land');
  const land = Number((/([\d.,]+) blocks, outlined in amber/.exec(await panelSays(/[1-9][\d.,]* blocks, outlined in amber/))?.[1] ?? '0').replace(/[.,]/g, ''));
  check('Rolling land fills a part of the box', land > 100 && land < 540, `${land} of 640`);
  await page.getByRole('combobox', { name: 'Examples' }).selectOption('Cells of wool');
  const cellsOfWool = await preview();
  check('Cells of wool fills it all', /Would change 640 blocks/.test(cellsOfWool), cellsOfWool);
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  await waitChanges(5).catch(() => {});
  await page.waitForTimeout(800);
  await page.screenshot({ path: path.join(out, '4-wool.png') });

  // Deform from the copy: the pillar laid over a box as large as it.
  await page.getByRole('radio', { name: 'Deform', exact: true }).click();
  await expression.fill('y += 0');
  await page.getByRole('radio', { name: 'Center', exact: true }).click();
  await page.getByRole('checkbox', { name: 'Take the blocks from the copy' }).check();
  await page.waitForFunction(() => /Copy something/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 10000 }).catch(() => {});
  check('Without a copy it says so', /Copy something to take its blocks/.test(await status()) && (await previewButton().isDisabled()), await status());
  await setBox([-48, 85, -32], [-48, 87, -31]);
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+c');
  await page.waitForFunction(() => !/Copy something/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
  await page.keyboard.press('Shift+T');
  await setBox([-40, 104, -42], [-40, 106, -41]);
  const copied = await preview();
  check('The copy lands in the box', /Would change 6 blocks/.test(copied), copied);
  await page.screenshot({ path: path.join(out, '5-copy.png') });
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  await waitChanges(6).catch(() => {});
  const fromCopy = await firstRow();
  check('The step says it is the copy', /^6 Deform the copy by y \+= 0/.test(fromCopy), fromCopy);

  // A biome where an expression is above 0.
  await page.keyboard.press('y');
  await setBox([-64, 108, -32], [-49, 111, -17]);
  await page.getByRole('option', { name: /Mushroom Fields/ }).first().click().catch(() => page.getByText('Mushroom Fields').first().click());
  const all = await preview();
  await field('Only where above 0').fill('x < 0');
  await panelSays(/run from -1 to 1 across/);
  const half = await preview();
  const cells = (t) => Number((/Would change ([\d.,]+)/.exec(t)?.[1] ?? '0').replace(/[.,]/g, ''));
  check('A biome is held to an expression: half the cells', cells(all) === 16 && cells(half) === 8, `${all} | ${half}`);
  await page.locator('.world-view-canvas').focus();

  await page.keyboard.press('Control+s');
  await waitChanges(0).catch(() => {});
  check('Ctrl+S saves', /No unsaved changes/.test(await badge()), await badge());
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await page.screenshot({ path: path.join(out, 'formula-error.png') }).catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
await harness.close();

check('Saved: the pillar and its copy', count('diamond_block', [-48, 85, -32], [-48, 87, -31]) === 6 && count('diamond_block', [-48, 85, -18], [-48, 87, -17]) === 6, `${count('diamond_block')} diamond`);
check('Saved: the pillar from the copy', count('diamond_block', [-40, 104, -42], [-40, 106, -41]) === 6);
const wools = setup('count', '-68', '104', '-43', '-59', '111', '-36').stdout.split(/\r?\n/).filter((l) => /_wool/.test(l)).map((l) => Number(l.split('\t')[0]));
check('Saved: wool of several colours', wools.length > 3 && wools.reduce((a, b) => a + b, 0) === 640, wools.join(' '));
check('Saved: the ring leans, its middle in place', count('gold_block') > RING * 0.8 && count('gold_block', [-58, 98, -24], [-38, 98, -24]) > 0, `${count('gold_block')} gold of ${RING}`);
rmSync(saves, { recursive: true, force: true });
rmSync(stages, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
