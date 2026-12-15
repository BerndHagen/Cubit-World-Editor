// Drives the region operations in the built app on a fresh copy of a world:
// the box changed by amounts and stretched to full height, a fill of its
// walls, an overlay, a move whose selection follows, a sphere and a hollow
// pyramid placed with the shape tool, a line, and a curve thick and hollow;
// each previewed, applied
// and taken back. Checks that the inspectors fit the smallest window.
//
//   CUBIT_SAVES=<folder with world copies> node scripts/regions-check.mjs [world folder name] [output folder]
//
// The world (BuildMuseum by default) is copied to a temporary saves folder
// first; the original is never written, and nothing is saved.
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { differingPixels, launchApp, resize } from './harness.mjs';

const saves = process.env.CUBIT_SAVES;
if (!saves) throw new Error('Set CUBIT_SAVES to a folder with copies of worlds');
const worldFolder = process.argv[2] ?? 'BuildMuseum';
const out = path.resolve(process.argv[3] ?? path.join(os.tmpdir(), 'cubit-regions-check'));
mkdirSync(out, { recursive: true });
const copy = mkdtempSync(path.join(os.tmpdir(), 'cubit-regions-saves-'));
cpSync(path.join(saves, worldFolder), path.join(copy, worldFolder), { recursive: true });
rmSync(path.join(copy, worldFolder, 'session.lock'), { force: true });

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

async function openWorld(page) {
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator('[data-world]').first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await page.waitForFunction(() => document.querySelector('.world-view-canvas')?.dataset.pending === '0', null, { timeout: 180000, polling: 'raf' });
}

const number = (text) => Number(String(text).replace(/[.,\s]/g, ''));
const blurInputs = (page) => page.evaluate(() => (document.activeElement instanceof HTMLElement ? document.activeElement.blur() : undefined));
const historyRows = (page) => page.locator('.history-body .history-row');
const firstRow = async (page) => (await historyRows(page).first().innerText()).replace(/\s+/g, ' ');
const changes = (n) => (n === 0 ? /^No unsaved changes$/ : new RegExp(`^${n} unsaved change${n === 1 ? '' : 's'}$`));
const waitChanges = (page, n) =>
  page.waitForFunction((re) => new RegExp(re).test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), changes(n).source, { timeout: 60000 });
async function previewText(page) {
  await page.getByRole('button', { name: 'Preview' }).click();
  await page
    .waitForFunction(() => /Would change/.test(document.querySelector('.edit-status')?.textContent ?? '') || !!document.querySelector('.edit-error'), null, { timeout: 60000 })
    .catch(() => {});
  return (await page.locator('.edit-status').innerText()).replace(/\s+/g, ' ');
}
const count = (text) => number(/Would change ([\d.,]+) blocks/.exec(text)?.[1] ?? 'NaN');
const rowBlocks = (row) => number(/^\d+ .+? ([\d.,]+) [\d.,]+ [\d.,]+ ms$/.exec(row)?.[1] ?? 'NaN');
/** A whole number field of the inspector by its label. */
const field = (page, name) => page.getByRole('textbox', { name, exact: true });
async function setField(page, name, value) {
  await field(page, name).fill(String(value));
  await field(page, name).press('Enter');
}
const corners = async (page) =>
  Promise.all(['From X', 'From Y', 'From Z', 'To X', 'To Y', 'To Z'].map(async (n) => Number(await field(page, n).inputValue())));

/** The blocks of WorldEdit's sphere of radius r: centres within r + 0.5. */
function sphereBlocks(r) {
  let n = 0;
  const R = Math.ceil(r + 0.5);
  for (let x = -R; x <= R; x++) for (let y = -R; y <= R; y++) for (let z = -R; z <= R; z++) n += x * x + y * y + z * z <= (r + 0.5) ** 2 ? 1 : 0;
  return n;
}

const harness = await launchApp({ saves: copy });
try {
  const { page, consoleErrors } = harness;
  await openWorld(page);
  const canvas = await page.locator('.world-view-canvas').boundingBox();
  const at = (fx, fy) => [canvas.x + canvas.width * fx, canvas.y + canvas.height * fy];
  const press = async (key) => {
    await blurInputs(page);
    await page.keyboard.press(key);
  };
  const shot = async () => (await page.locator('.world-view-canvas').screenshot()).toString('base64');
  /** Moves the cursor off the view so hover lines are gone, and waits for the frame. */
  const offView = async () => {
    await page.mouse.move(5, 5);
    await page.waitForFunction(() => !document.querySelector('.world-view-hover'), null, { timeout: 5000 }).catch(() => {});
    await page.waitForTimeout(400);
  };
  const waitHover = () => page.waitForFunction(() => !!document.querySelector('.world-view-hover'), null, { timeout: 5000 }).catch(() => {});
  await field(page, 'Block 1').fill('glass');

  // A box, then changed by amounts.
  await press('b');
  await page.mouse.move(...at(0.46, 0.55));
  await waitHover();
  await page.mouse.click(...at(0.46, 0.55));
  await page.mouse.move(...at(0.54, 0.6));
  await waitHover();
  await page.mouse.click(...at(0.54, 0.6));
  // The second corner is in once the amounts show.
  await page.waitForFunction(() => !!document.querySelector('[aria-label="Change the box by an amount"]'), null, { timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(200);
  const box = await corners(page);
  check('Two clicks make a box, and its amounts show', box.every(Number.isFinite) && (await page.locator('[aria-label="Change the box by an amount"]').count()) === 1, box.join(' '));
  await setField(page, 'Amount', 3);
  await page.getByRole('combobox', { name: 'Sides' }).selectOption('up');
  await page.getByRole('button', { name: 'Expand', exact: true }).click();
  let now = await corners(page);
  check('Expand grows the box upwards by the amount', now[4] === box[4] + 3 && now[1] === box[1], now.join(' '));
  await page.getByRole('button', { name: 'Contract', exact: true }).click();
  now = await corners(page);
  check('Contract shrinks it back', now.join(' ') === box.join(' '), now.join(' '));
  await page.getByRole('combobox', { name: 'Sides' }).selectOption('north');
  await page.getByRole('button', { name: 'Shift', exact: true }).click();
  now = await corners(page);
  check('Shift moves the box north, not its size', now[2] === box[2] - 3 && now[5] === box[5] - 3 && now[0] === box[0], now.join(' '));
  await page.getByRole('combobox', { name: 'Sides' }).selectOption('south');
  await page.getByRole('button', { name: 'Shift', exact: true }).click();
  await page.getByRole('button', { name: 'Full height', exact: true }).click();
  await page.waitForFunction((y) => Number(document.querySelector('[aria-label="From Y"]')?.value) !== y, box[1], { timeout: 5000 }).catch(() => {});
  now = await corners(page);
  check('Full height reaches from the bottom of the world to its top', now[1] < 0 && now[4] > 255 && (now[4] - now[1] + 1) % 16 === 0, `${now[1]} to ${now[4]}`);
  for (const [i, n] of [[1, 'From Y'], [4, 'To Y']]) await setField(page, n, box[i]);
  now = await corners(page);
  check('The corners can be typed back', now.join(' ') === box.join(' '), now.join(' '));

  // Fill: the whole box, then only its walls.
  await press('Shift+F');
  const whole = count(await previewText(page));
  await page.getByRole('radio', { name: 'Walls', exact: true }).click();
  const wallsMeta = await page.locator('[aria-labelledby="edit-part"] .edit-meta').innerText();
  const walls = count(await previewText(page));
  check('Walls change fewer blocks than the whole box, no more than the part holds', walls > 0 && walls < whole && walls <= number(/([\d.,]+) blocks/.exec(wallsMeta)?.[1] ?? 'NaN'), `${walls} of ${whole}; ${wallsMeta}`);
  await page.keyboard.press('Control+Enter');
  await waitChanges(page, 1).catch(() => {});
  const wallRow = await firstRow(page);
  check('Apply stages the walls, named so', /^1 Fill with glass, walls /.test(wallRow) && rowBlocks(wallRow) === walls, wallRow);
  await page.screenshot({ path: path.join(out, '1-walls.png') });
  await press('Control+z');
  await waitChanges(page, 0);
  await page.getByRole('radio', { name: 'Whole box', exact: true }).click();

  // Overlay: one layer of snow on the box's ground.
  await press('t');
  check('T chooses Overlay, with its sections', (await page.locator('.edit-title').innerText()) === 'Overlay' && (await page.locator('#edit-layers').count()) === 1);
  await field(page, 'Block 1').fill('snow_block');
  const overlay = count(await previewText(page));
  const [sx, , sz, ex, , ez] = box;
  const columns = (ex - sx + 1) * (ez - sz + 1);
  check('An overlay lays at most one block a column', overlay > 0 && overlay <= columns, `${overlay} of ${columns} columns`);
  await page.keyboard.press('Control+Enter');
  await waitChanges(page, 1).catch(() => {});
  const overlayRow = await firstRow(page);
  check('Apply stages the overlay', /^1 Overlay snow_block /.test(overlayRow) && rowBlocks(overlayRow) === overlay, overlayRow);
  await press('Control+z');
  await waitChanges(page, 0);
  await field(page, 'Block 1').fill('glass');

  // Move: 20 blocks up; the amber box shows where, and the selection follows.
  await press('v');
  await offView();
  const before = await shot();
  await setField(page, 'Move by Y', 20);
  await offView();
  const withDestination = await shot();
  const drawn = await differingPixels(page, before, withDestination);
  check('The move shows where the blocks go', drawn > 100, `${drawn} pixels differ`);
  const moved = count(await previewText(page));
  check('A move previews what it changes', moved > 0, String(moved));
  await page.screenshot({ path: path.join(out, '2-move.png') });
  await page.keyboard.press('Control+Enter');
  await waitChanges(page, 1).catch(() => {});
  const moveRow = await firstRow(page);
  check('Apply stages the move as one operation', /^1 Move by 0 20 0 /.test(moveRow) && rowBlocks(moveRow) === moved, moveRow);
  now = await corners(page);
  check('The selection follows the blocks', now[1] === box[1] + 20 && now[4] === box[4] + 20, now.join(' '));
  await press('Control+z');
  await waitChanges(page, 0);

  // Shape: a sphere of radius 4 against the block clicked, then a hollow pyramid.
  await press('h');
  check('H chooses the shape tool', (await page.locator('.edit-title').innerText()) === 'Shape');
  await offView();
  const noShape = await shot();
  await page.mouse.move(...at(0.5, 0.5));
  await waitHover();
  await page.mouse.click(...at(0.5, 0.5));
  await page.waitForFunction(() => /blocks, the amber outline/.test(document.querySelector('[aria-labelledby="edit-placed"]')?.textContent ?? ''), null, { timeout: 10000 }).catch(() => {});
  const placedText = await page.locator('[aria-labelledby="edit-placed"] .edit-meta').innerText().catch(() => '');
  check('A click places the sphere, counted as WorldEdit counts it', number(/([\d.,]+) blocks/.exec(placedText)?.[1] ?? 'NaN') === sphereBlocks(4), `${placedText}; WorldEdit ${sphereBlocks(4)}`);
  await offView();
  const withShape = await shot();
  const shapeDrawn = await differingPixels(page, noShape, withShape);
  check('The view outlines the shape before it is applied', shapeDrawn > 100, `${shapeDrawn} pixels differ`);
  await page.screenshot({ path: path.join(out, '3-sphere.png') });
  const sphere = count(await previewText(page));
  check('The sphere previews no more than its blocks', sphere > 0 && sphere <= sphereBlocks(4), String(sphere));
  await page.keyboard.press('Control+Enter');
  await waitChanges(page, 1).catch(() => {});
  const sphereRow = await firstRow(page);
  check('Apply stages the sphere, named with its radius', /^1 Sphere of glass, radius 4 /.test(sphereRow) && rowBlocks(sphereRow) === sphere, sphereRow);
  await page.getByRole('radio', { name: 'Pyramid', exact: true }).click();
  await setField(page, 'Size', 3);
  await page.getByRole('checkbox', { name: /^Hollow/ }).check();
  await page.waitForFunction(() => /^25 blocks/.test(document.querySelector('[aria-labelledby="edit-placed"] .edit-meta')?.textContent ?? ''), null, { timeout: 10000 }).catch(() => {});
  const pyramidText = await page.locator('[aria-labelledby="edit-placed"] .edit-meta').innerText().catch(() => '');
  check('A hollow pyramid of size 3 is its three rings: 16, 8 and 1', /^25 blocks/.test(pyramidText), pyramidText);
  await page.screenshot({ path: path.join(out, '4-pyramid.png') });
  await press('Escape');
  check('Esc clears the shape', /Not placed yet/.test(await page.locator('[aria-labelledby="edit-placed"]').innerText()));
  await press('Control+z');
  await waitChanges(page, 0);

  // Line: two clicks, one block thick.
  await press('n');
  await page.mouse.move(...at(0.4, 0.6));
  await waitHover();
  await page.mouse.click(...at(0.4, 0.6));
  await page.mouse.move(...at(0.6, 0.45));
  await waitHover();
  await page.mouse.click(...at(0.6, 0.45));
  await page.waitForFunction(() => /Blocks/.test(document.querySelector('[aria-label="Line points"]')?.textContent ?? ''), null, { timeout: 10000 }).catch(() => {});
  // Once shown, the count is the line's own, never the one-point line's before it.
  await page.waitForTimeout(300);
  const facts = (await page.locator('[aria-label="Line points"]').innerText().catch(() => '')).replace(/\s+/g, ' ');
  const lineBlocks = number(/Blocks ([\d.,]+)/.exec(facts)?.[1] ?? 'NaN');
  check('Two clicks make a line, its blocks counted', lineBlocks > 1, facts);
  const line = count(await previewText(page));
  await page.keyboard.press('Control+Enter');
  await waitChanges(page, 1).catch(() => {});
  const lineRow = await firstRow(page);
  check('Apply stages the line and starts the next afresh', /^1 Line of glass /.test(lineRow) && rowBlocks(lineRow) === line && line <= lineBlocks && /No points yet/.test(await page.locator('[aria-labelledby="edit-line"]').innerText()), `${lineRow}; previewed ${line} of ${lineBlocks}`);
  await press('Control+z');
  await waitChanges(page, 0);

  // Curve: three clicks, then Curved; thick, then hollow.
  const lineCount = async () => {
    await page.waitForTimeout(400);
    const text = (await page.locator('[aria-label="Line points"]').innerText().catch(() => '')).replace(/\s+/g, ' ');
    return number(/Blocks ([\d.,]+)/.exec(text)?.[1] ?? 'NaN');
  };
  for (const [x, y] of [[0.35, 0.6], [0.5, 0.4], [0.65, 0.6]]) {
    await page.mouse.move(...at(x, y));
    await waitHover();
    await page.mouse.click(...at(x, y));
  }
  await page.waitForFunction(() => /Blocks/.test(document.querySelector('[aria-label="Line points"]')?.textContent ?? ''), null, { timeout: 10000 }).catch(() => {});
  const straight = await lineCount();
  await page.getByRole('radio', { name: 'Curved' }).click();
  const curved = await lineCount();
  check('Curved draws another line through the same three points', curved > 1 && curved !== straight, `straight ${straight}, curved ${curved}`);
  await setField(page, 'Thickness', 2);
  const thick = await lineCount();
  await page.getByRole('checkbox', { name: /^Hollow/ }).check();
  const hollow = await lineCount();
  check('Hollow keeps only the outside of a thick curve', thick > curved && hollow > 0 && hollow < thick, `thick ${thick}, hollow ${hollow}`);
  await page.screenshot({ path: path.join(out, '5-curve.png') });
  const curvePreview = count(await previewText(page));
  await page.keyboard.press('Control+Enter');
  await waitChanges(page, 1).catch(() => {});
  const curveRow = await firstRow(page);
  check('Apply stages it as a curve', /^1 Curve of glass, 2 thick, hollow /.test(curveRow) && rowBlocks(curveRow) === curvePreview, curveRow);
  await press('Control+z');
  await waitChanges(page, 0);
  await page.getByRole('radio', { name: 'Straight' }).click();
  await page.getByRole('checkbox', { name: /^Hollow/ }).uncheck();
  await setField(page, 'Thickness', 0);

  // The smallest window with each new inspector.
  await resize(page, 1080, 660);
  const fit = () =>
    page.evaluate(() => {
      const over = (sel) => {
        const el = document.querySelector(sel);
        return el ? el.scrollWidth - el.clientWidth : -1;
      };
      return { toolbar: over('.world-view-toolbar'), tools: over('.world-view-tools'), panel: over('.edit-panel') };
    });
  const fits = [];
  for (const [key, name] of [['h', 'shape'], ['n', 'line'], ['b', 'box'], ['t', 'overlay'], ['v', 'move'], ['Shift+G', 'terrain'], ['Shift+R', 'restore'], ['Shift+F', 'fill']]) {
    await press(key);
    fits.push({ name, ...(await fit()) });
  }
  await page.getByRole('radio', { name: 'Faces', exact: true }).click();
  fits.push({ name: 'faces', ...(await fit()) });
  await page.screenshot({ path: path.join(out, '5-minimum-faces.png') });
  check('At 1080 x 660 the tool row and every new inspector fit', fits.every((f) => f.toolbar <= 0 && f.tools <= 0 && f.panel <= 0), JSON.stringify(fits.filter((f) => f.toolbar > 0 || f.tools > 0 || f.panel > 0)));
  await resize(page, 1440, 900);
  check('The page logged no errors', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
} finally {
  await harness.close();
  rmSync(copy, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}

const failed = results.filter((r) => !r.ok).length;
console.log(`\n${results.length - failed} passed, ${failed} failed. Screenshots in ${out}`);
process.exit(failed ? 1 : 0);
