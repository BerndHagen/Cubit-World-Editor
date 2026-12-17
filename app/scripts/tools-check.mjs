// Drives the selection and painting tools in the built app on a fresh copy
// of a world: pencil and brush strokes (paint and smooth), the ruler, a
// lasso, the magic wand, stacking and smoothing a selection; then saves,
// starts the app again and finds the brushed block in the world.
//
//   CUBIT_SAVES=<folder with world copies> node scripts/tools-check.mjs [world folder name] [output folder]
//
// The world (BuildMuseum by default) is copied to a temporary saves folder
// first; the original is never written.
import { cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import zlib from 'node:zlib';
import os from 'node:os';
import path from 'node:path';

import { differingPixels, launchApp, resize } from './harness.mjs';

const saves = process.env.CUBIT_SAVES;
if (!saves) throw new Error('Set CUBIT_SAVES to a folder with copies of worlds');
const worldFolder = process.argv[2] ?? 'BuildMuseum';
const out = path.resolve(process.argv[3] ?? path.join(os.tmpdir(), 'cubit-tools-check'));
mkdirSync(out, { recursive: true });
const copy = mkdtempSync(path.join(os.tmpdir(), 'cubit-tools-saves-'));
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
  // The check clicks and measures at fractions of the view, worked out with
  // the panel under it 150 px high: that panel is pinned, whatever its default.
  await page.evaluate(() => localStorage.setItem('cubit.layout.activity', '150'));
  await page.locator('[data-world]').first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await page.waitForFunction(() => document.querySelector('.world-view-canvas')?.dataset.pending === '0', null, { timeout: 180000, polling: 'raf' });
}

/** The block named under the cursor at a point of the canvas, once picking settles. */
async function blockAt(page, fx, fy) {
  const box = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.move(5, 5);
  await page.waitForFunction(() => !document.querySelector('.world-view-hover'), null, { timeout: 5000 }).catch(() => {});
  await page.mouse.move(box.x + box.width * fx, box.y + box.height * fy);
  const handle = await page.waitForFunction(() => document.querySelector('.world-view-hover')?.innerText ?? null, null, { timeout: 5000 }).catch(() => null);
  return handle ? String(await handle.jsonValue()) : '';
}

const blurInputs = (page) => page.evaluate(() => (document.activeElement instanceof HTMLElement ? document.activeElement.blur() : undefined));
const badge = (page) => page.locator('.world-view-edit-state .badge').innerText();
const historyRows = (page) => page.locator('.history-body .history-row');
const firstRow = async (page) => (await historyRows(page).first().innerText()).replace(/\s+/g, ' ');
const changes = (n) => new RegExp(`^${n} unsaved change${n === 1 ? '' : 's'}$`);
const waitChanges = (page, n) =>
  page.waitForFunction((re) => new RegExp(re).test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), changes(n).source, { timeout: 60000 });
/** Waits until the inspector's status says what a preview would change, or shows an error; returns the text. */
async function previewText(page) {
  await page.getByRole('button', { name: 'Preview' }).click();
  await page
    .waitForFunction(() => /Would change/.test(document.querySelector('.edit-status')?.textContent ?? '') || !!document.querySelector('.edit-error'), null, { timeout: 60000 })
    .catch(() => {});
  return (await page.locator('.edit-status').innerText()).replace(/\s+/g, ' ');
}
const count = (text) => Number((/Would change ([\d.,]+) blocks/.exec(text)?.[1] ?? 'NaN').replace(/[.,]/g, ''));
const rowBlocks = (row) => Number((/^\d+ .+? ([\d.,]+) [\d.,]+ [\d.,]+ ms$/.exec(row)?.[1] ?? 'NaN').replace(/[.,]/g, ''));

let harness = await launchApp({ saves: copy });
let brushed = '';
try {
  const { page, consoleErrors } = harness;
  await openWorld(page);
  const canvas = await page.locator('.world-view-canvas').boundingBox();
  const at = (fx, fy) => [canvas.x + canvas.width * fx, canvas.y + canvas.height * fy];
  const press = async (key) => {
    await blurInputs(page);
    await page.keyboard.press(key);
  };
  const pressed = (name) => page.getByRole('button', { name, exact: true }).getAttribute('aria-pressed');
  const before = await blockAt(page, 0.5, 0.5);
  check('The block under the cursor is named', /^minecraft:\S+ at /.test(before), before);
  const beforeName = before.split(' at ')[0];

  // Paint with glass.
  await page.getByRole('textbox', { name: 'Block 1', exact: true }).fill('glass');

  // The pencil: a drag is one operation, and it paints the blocks it passes over.
  await press('p');
  check('P chooses the pencil, and the inspector says so', (await pressed('Pencil')) === 'true' && (await page.locator('.edit-title').innerText()) === 'Pencil');
  await page.mouse.move(...at(0.47, 0.5));
  await page.waitForFunction(() => !!document.querySelector('.world-view-hover'), null, { timeout: 5000 }).catch(() => {});
  await page.mouse.down();
  await page.mouse.move(...at(0.53, 0.5), { steps: 12 });
  await page.mouse.up();
  await waitChanges(page, 1).catch(() => {});
  const pencilRow = await firstRow(page);
  check('A pencil stroke is one operation in the history', /^1 Pencil: glass /.test(pencilRow) && rowBlocks(pencilRow) >= 3, pencilRow);
  await page.waitForTimeout(500);
  const painted = await blockAt(page, 0.5, 0.5);
  check('The pencil painted the blocks it passed over', painted.startsWith('minecraft:glass at'), painted);
  await page.screenshot({ path: path.join(out, '1-pencil.png') });
  await press('Control+z');
  await waitChanges(page, 0).catch(() => {});
  await page.waitForTimeout(500);
  check('Ctrl+Z takes the stroke back', (await blockAt(page, 0.5, 0.5)) === before);

  // The brush: one click is a stroke of one point; a sphere of radius 2 holds 33 blocks.
  await press('u');
  await page.getByRole('textbox', { name: 'Radius', exact: true }).fill('2');
  await page.getByRole('textbox', { name: 'Radius', exact: true }).press('Enter');
  check('The brush takes a radius', (await page.getByRole('slider', { name: 'Radius slider' }).inputValue()) === '2');
  await blurInputs(page);
  await page.keyboard.press(']');
  await page.keyboard.press('[');
  check('] and [ change the radius', (await page.getByRole('textbox', { name: 'Radius', exact: true }).inputValue()) === '2');
  await page.mouse.move(...at(0.5, 0.5));
  await page.waitForFunction(() => !!document.querySelector('.world-view-hover'), null, { timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(300);
  await page.screenshot({ path: path.join(out, '2-brush-tip.png') });
  await page.mouse.down();
  await page.mouse.up();
  await waitChanges(page, 1).catch(() => {});
  const brushRow = await firstRow(page);
  check('A click with a sphere of radius 2 sets its 33 blocks', /Brush, sphere 2: glass/.test(brushRow) && rowBlocks(brushRow) === 33, brushRow);
  await page.waitForTimeout(500);
  brushed = await blockAt(page, 0.5, 0.5);
  check('The view shows the brushed blocks', brushed.startsWith('minecraft:glass at'), brushed);

  // A smoothing stroke.
  const stroke = page.getByRole('combobox', { name: 'A stroke' });
  await stroke.selectOption('smooth');
  check('Smoothing hides the pattern and the palette', (await page.locator('#edit-pattern').count()) === 0 && (await page.locator('.palette-grid').count()) === 0);
  await page.getByRole('radio', { name: 'Cylinder' }).click();
  await page.getByRole('textbox', { name: 'Radius', exact: true }).fill('6');
  await page.getByRole('textbox', { name: 'Radius', exact: true }).press('Enter');
  // Over the flat plaza first: even ground, nothing to change, and the inspector says so.
  await page.mouse.move(...at(0.35, 0.65));
  await page.mouse.down();
  await page.mouse.move(...at(0.45, 0.65), { steps: 8 });
  await page.mouse.up();
  await page.waitForFunction(() => /already even/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 30000 }).catch(() => {});
  check('A stroke over even ground says it changed nothing', /already even/.test(await page.locator('.edit-status').innerText()) && changes(1).test(await badge(page)), await page.locator('.edit-status').innerText());
  // Then across the glass the brush left: a bump to even out.
  await page.mouse.move(...at(0.42, 0.5));
  await page.mouse.down();
  await page.mouse.move(...at(0.58, 0.5), { steps: 15 });
  await page.mouse.up();
  await waitChanges(page, 2).catch(() => {});
  const smoothRow = await firstRow(page);
  check('A smoothing stroke over a bump is one operation', /^2 Smooth, brush cylinder 6 x 5, 2 passes /.test(smoothRow) && rowBlocks(smoothRow) > 0, smoothRow);
  await page.screenshot({ path: path.join(out, '3-smooth-stroke.png') });

  // The terrain brushes, each one click on the glass: one operation each, with blocks changed.
  await page.getByRole('radio', { name: 'Sphere' }).click();
  await page.getByRole('textbox', { name: 'Radius', exact: true }).fill('3');
  await page.getByRole('textbox', { name: 'Radius', exact: true }).press('Enter');
  const clickBrush = async (n, pattern, what) => {
    await blurInputs(page);
    await page.mouse.move(...at(0.5, 0.5));
    await page.waitForTimeout(300);
    await page.mouse.down();
    await page.mouse.up();
    await waitChanges(page, n).catch(() => {});
    const row = await firstRow(page);
    check(`${what} is one operation that changes blocks`, pattern.test(row) && rowBlocks(row) > 0, row);
  };
  await stroke.selectOption('raise');
  await clickBrush(3, /^3 Raise, brush sphere 3 /, 'A raise click');
  await stroke.selectOption('heightmap');
  check('The heightmap has no tip shape to choose: it is a square', (await page.getByRole('radio', { name: 'Sphere' }).count()) === 0);
  const white = path.join(out, 'white.png');
  writeFileSync(white, png(8, 8, 255));
  await page.getByLabel('Heightmap picture').setInputFiles(white);
  await page.getByText('white.png, 8 x 8').waitFor({ timeout: 5000 });
  await page.getByRole('textbox', { name: 'Intensity' }).fill('3');
  await page.getByRole('textbox', { name: 'Intensity' }).press('Enter');
  check('The heightmap uses no blocks: no palette', (await page.locator('.palette-grid').count()) === 0);
  await page.screenshot({ path: path.join(out, '3b-heightmap-panel.png') });
  await clickBrush(4, /^4 Heightmap white\.png, raised 3, 7 wide /, 'A heightmap click');
  await stroke.selectOption('snow');
  await clickBrush(5, /^5 Snow, brush sphere 3 /, 'A snow click');
  // Thawing the same spot melts the snow just laid.
  await stroke.selectOption('thaw');
  await clickBrush(6, /^6 Thaw, brush sphere 3 /, 'A thaw click on the snow');
  await stroke.selectOption('green');
  check('Green offers coarse dirt too, off', (await page.getByRole('checkbox', { name: 'Coarse dirt too' }).isChecked()) === false);
  await stroke.selectOption('erode');
  await clickBrush(7, /^7 Erode, brush sphere 3 /, 'An erode click on the raised edge');
  await stroke.selectOption('morph');
  check("Morph shows its four numbers, WorldEdit's defaults", (await page.getByRole('textbox', { name: 'Erode faces' }).inputValue()) === '3' && (await page.getByRole('textbox', { name: 'Dilate passes' }).inputValue()) === '1');
  await page.screenshot({ path: path.join(out, '3c-morph-panel.png') });
  await stroke.selectOption('splatter');
  check('Splatter takes a pattern, as paint does', (await page.locator('#edit-pattern').count()) === 1);
  await page.getByRole('textbox', { name: 'Decay, 0 to 10' }).fill('0');
  await page.getByRole('textbox', { name: 'Decay, 0 to 10' }).press('Enter');
  await clickBrush(8, /^8 Splatter, brush sphere 3 /, 'A splatter click');
  // Taken back, so the steps below find the world as before.
  for (const n of [7, 6, 5, 4, 3, 2]) {
    await press('Control+z');
    await waitChanges(page, n);
  }
  await stroke.selectOption('paint');

  // The ruler: two clicks, the distance between their centres.
  await press('Shift+I');
  await page.mouse.click(...at(0.4, 0.55));
  await page.mouse.click(...at(0.6, 0.45));
  await page.waitForFunction(() => /Distance/.test(document.querySelector('.edit-facts')?.textContent ?? ''), null, { timeout: 5000 }).catch(() => {});
  const facts = await page.locator('.edit-facts dd').allInnerTexts();
  const [a, b] = [facts[0], facts[1]].map((t) => (t ?? '').split(' ').map(Number));
  const expected = a.length === 3 && b.length === 3 ? Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2]).toFixed(2) : 'none';
  check('The ruler measures between two blocks', facts[2] === `${expected} blocks` && Number(expected) > 0, facts.join(' | '));
  await page.screenshot({ path: path.join(out, '4-ruler.png') });

  // A lasso of three corners, filled.
  await press('o');
  for (const [fx, fy] of [[0.42, 0.55], [0.58, 0.55], [0.5, 0.42]]) await page.mouse.click(...at(fx, fy));
  await page.waitForFunction(() => /3 corners/.test(document.querySelector('.edit-panel')?.textContent ?? ''), null, { timeout: 5000 }).catch(() => {});
  const lassoMeta = await page.locator('.edit-meta').first().innerText().catch(() => '');
  check('Three clicks make a lasso of three corners', /^3 corners, within \d+ x \d+ x \d+/.test(lassoMeta), lassoMeta);
  await press('Shift+F');
  check('Fill works on the lasso', (await pressed('Lasso')) === 'true' && (await page.locator('.edit-title').innerText()) === 'Fill');
  const lassoPreview = await previewText(page);
  check('A fill of the lasso previews what it changes', count(lassoPreview) > 0, lassoPreview);
  await page.screenshot({ path: path.join(out, '5-lasso.png') });
  await press('Backspace');
  check('Backspace takes the last corner back', /^2 corners/.test(await page.locator('.edit-meta').first().innerText()));
  // With the cursor on a third block, lines run from the last corner to it and on to the first:
  // the strips between them and the cursor change when the cursor leaves the view, the lasso kept.
  await page.mouse.move(...at(0.5, 0.7));
  await page.waitForFunction(() => !!document.querySelector('.world-view-hover'), null, { timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(400);
  const strips = [[0.54, 0.625], [0.46, 0.625]].map(([fx, fy]) => ({ x: canvas.x + canvas.width * (fx - 0.025), y: canvas.y + canvas.height * (fy - 0.035), width: canvas.width * 0.05, height: canvas.height * 0.07 }));
  const stripShots = async () => Promise.all(strips.map(async (clip) => (await page.screenshot({ clip })).toString('base64')));
  const reaching = await stripShots();
  const reachingAgain = await stripShots();
  await page.screenshot({ path: path.join(out, '5-lasso-reach.png') });
  await page.mouse.move(5, 5);
  await page.waitForFunction(() => !document.querySelector('.world-view-hover'), null, { timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(400);
  const unreached = await stripShots();
  await press('Escape');
  const reachDrawn = await Promise.all(strips.map((_, i) => differingPixels(page, reaching[i], unreached[i])));
  const reachSteady = await Promise.all(strips.map((_, i) => differingPixels(page, reaching[i], reachingAgain[i])));
  check(
    'The lasso reaches from its last corner to the cursor and back to its first',
    reachDrawn.every((d, i) => d > 5 && reachSteady[i] < d / 10),
    `${reachDrawn.join(' and ')} pixels differ with the cursor on a block and off the view, ${reachSteady.join(' and ')} between two shots on it`,
  );

  // The magic wand, and a fill over exactly the blocks it selected.
  await press('m');
  // The first of a few places where the wand takes at least ten blocks (the plaza's tiles are single blocks).
  let wandText = '';
  let wandBlocks = NaN;
  for (const [fx, fy] of [[0.04, 0.6], [0.95, 0.55], [0.3, 0.62], [0.5, 0.25], [0.5, 0.7]]) {
    const previous = wandText;
    await page.mouse.click(...at(fx, fy));
    await page
      .waitForFunction((p) => { const t = document.querySelector('.edit-meta')?.textContent ?? ''; return /joined to/.test(t) && t !== p; }, previous, { timeout: 60000 })
      .catch(() => {});
    wandText = (await page.locator('.edit-meta').first().innerText().catch(() => '')).replace(/\s+/g, ' ');
    wandBlocks = Number((/^([\d.,]+) blocks? of/.exec(wandText)?.[1] ?? 'NaN').replace(/[.,]/g, ''));
    if (wandBlocks >= 10) break;
  }
  check('The wand selects the joined blocks of one kind', wandBlocks >= 10, wandText);
  const wandOf = /of (\S+) joined/.exec(wandText)?.[1] ?? '';
  const wandPreview = await previewText(page);
  check(
    'Filling the wand selection changes exactly the blocks it counted',
    wandOf === 'glass' ? count(wandPreview) === 0 : count(wandPreview) === wandBlocks,
    `${wandBlocks} selected, ${wandPreview}`,
  );
  await page.screenshot({ path: path.join(out, '6-wand.png') });
  // The selected blocks are outlined, not only their bounds: the view changes when the selection is cleared.
  check('The wand selection comes with its outline', /joined to/.test(wandText) && !/Too many to outline/.test(wandText), wandText);
  await page.mouse.move(5, 5);
  await page.waitForFunction(() => !document.querySelector('.world-view-hover'), null, { timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(400);
  const viewBox = await page.locator('.world-view-canvas').boundingBox();
  const shot = async () => (await page.screenshot({ clip: viewBox })).toString('base64');
  const outlined = await shot();
  const outlinedAgain = await shot();
  await press('Escape');
  await page.waitForTimeout(400);
  const cleared = await shot();
  const drawn = await differingPixels(page, outlined, cleared);
  const steady = await differingPixels(page, outlined, outlinedAgain);
  check('The outline is drawn in the view, and Esc clears it', drawn > 50 && steady < drawn / 10, `${drawn} pixels differ with and without, ${steady} between two shots with`);

  // A wand over the world's grass, more than a million blocks: it counts what it has found and can be cancelled.
  // The grass is found by its name under the cursor, outside the hotbar, which covers the bottom of the view.
  const hotbarBox = await page.locator('.hotbar').boundingBox();
  let grass = at(0.49, 0.93);
  find: for (let fy = 0.99; fy > 0.7; fy -= 0.02) {
    for (let fx = 0.3; fx < 0.71; fx += 0.04) {
      const [x, y] = at(fx, fy);
      if (hotbarBox && x >= hotbarBox.x - 4 && x <= hotbarBox.x + hotbarBox.width + 4 && y >= hotbarBox.y - 4 && y <= hotbarBox.y + hotbarBox.height + 4) continue;
      await page.mouse.move(x, y);
      const named = await page.waitForFunction(() => /^minecraft:grass_block/.test(document.querySelector('.world-view-hover')?.textContent ?? ''), null, { timeout: 300 }).then(() => true, () => false);
      if (named) {
        grass = [x, y];
        break find;
      }
    }
  }
  const jobText = () => page.locator('.edit-job').innerText().catch(() => '');
  await page.mouse.click(...grass);
  await page.waitForFunction(() => /[\d.,]+ blocks found/.test(document.querySelector('.edit-job')?.textContent ?? ''), null, { timeout: 30000, polling: 50 }).catch(() => {});
  const counting = (await jobText()).replace(/\s+/g, ' ');
  await page.locator('.edit-job').getByRole('button', { name: 'Cancel' }).click().catch(() => {});
  await page.waitForFunction(() => /Cancelled/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 30000 }).catch(() => {});
  const cancelNote = (await page.locator('.edit-status').innerText()).replace(/\s+/g, ' ');
  const afterCancel = await page.locator('.edit-meta').first().innerText().catch(() => '');
  check('A large wand selection counts the blocks it finds, and Cancel stops it', /blocks found/.test(counting) && /Cancelled; the selection is as it was/.test(cancelNote) && !/grass_block/.test(afterCancel), `${counting} | ${cancelNote}`);
  const started = Date.now();
  await page.mouse.click(...grass);
  await page.waitForFunction(() => /blocks? of grass_block/.test(document.querySelector('.edit-meta')?.textContent ?? ''), null, { timeout: 120000 }).catch(() => {});
  const grassText = (await page.locator('.edit-meta').first().innerText().catch(() => '')).replace(/\s+/g, ' ');
  const grassBlocks = Number((/^([\d.,]+) blocks? of/.exec(grassText)?.[1] ?? 'NaN').replace(/[.,]/g, ''));
  check('Left to finish, it selects the grass with its outline', grassBlocks > 1_000_000 && !/Too many to outline/.test(grassText), `${grassText} in ${Date.now() - started} ms`);
  await page.screenshot({ path: path.join(out, '6-wand-grass.png') });
  await press('Escape');

  // Stack a box twice upwards.
  await press('b');
  await page.mouse.click(...at(0.48, 0.52));
  await page.mouse.click(...at(0.52, 0.56));
  await page.waitForFunction(() => !(document.querySelector('.edit-meta')?.textContent ?? 'second corner').includes('second corner'), null, { timeout: 5000 }).catch(() => {});
  await press('k');
  await page.getByRole('textbox', { name: 'Copies', exact: true }).fill('2');
  await page.getByRole('textbox', { name: 'Copies', exact: true }).press('Enter');
  await page.getByRole('radio', { name: 'Up', exact: true }).click();
  const stackPreview = await previewText(page);
  check('A stack previews what it changes', count(stackPreview) > 0, stackPreview);
  await page.screenshot({ path: path.join(out, '7-stack.png') });
  await press('Control+Enter');
  await waitChanges(page, 3).catch(() => {});
  const stackRow = await firstRow(page);
  check('Apply stages the stack as one operation, with the blocks previewed', /^3 Stack 2 copies up /.test(stackRow) && rowBlocks(stackRow) === count(stackPreview), stackRow);

  // Smooth the box.
  await press('g');
  const smoothPreview = await previewText(page);
  check('Smoothing a selection previews', /Would change [\d.,]+ blocks/.test(smoothPreview), smoothPreview);

  // Undo the stack and the smoothing stroke; save the brushed glass.
  await press('Control+z');
  await waitChanges(page, 2);
  await press('Control+z');
  await waitChanges(page, 1);
  await page.waitForTimeout(500);
  const afterUndo = await blockAt(page, 0.5, 0.5);
  check('Undoing leaves the brushed glass', afterUndo === brushed, `${afterUndo || 'nothing under the cursor'}; brushed ${brushed}`);

  // The smallest window, with the brush's inspector and with the selection's.
  await resize(page, 1080, 660);
  const fit = () =>
    page.evaluate(() => {
      const over = (sel) => {
        const el = document.querySelector(sel);
        return el ? el.scrollWidth - el.clientWidth : -1;
      };
      return { toolbar: over('.world-view-toolbar'), tools: over('.world-view-tools'), panel: over('.edit-panel') };
    });
  await press('u');
  const brushFit = await fit();
  await page.screenshot({ path: path.join(out, '8-minimum-brush.png') });
  await press('b');
  await press('k');
  const stackFit = await fit();
  await page.screenshot({ path: path.join(out, '8-minimum-stack.png') });
  check('At 1080 x 660 the tool row and the inspector fit', [brushFit, stackFit].every((f) => f.toolbar <= 0 && f.tools <= 0 && f.panel <= 0), JSON.stringify([brushFit, stackFit]));
  await resize(page, 1440, 900);

  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 });
  check('Save writes the brush stroke', /Saved 1 operation/.test(await page.locator('.history-notice').innerText()));
  check('The page logged no errors', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
  check('Nothing was left of the first block where the brush painted', beforeName !== 'minecraft:glass', beforeName);
} catch (error) {
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
} finally {
  await harness.close();
}

harness = await launchApp({ saves: copy });
try {
  const { page } = harness;
  await openWorld(page);
  const reopened = await blockAt(page, 0.5, 0.5);
  check('The brushed block is in the world after a restart', reopened === brushed && brushed !== '', reopened);
} catch (error) {
  check('Second run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
} finally {
  await harness.close();
  rmSync(copy, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}

const failed = results.filter((r) => !r.ok).length;
console.log(`\n${results.length - failed} passed, ${failed} failed. Screenshots in ${out}`);
process.exit(failed ? 1 : 0);

/** A grey PNG, every pixel `value`: the heightmap brush's picture. */
function png(width, height, value) {
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type, 'ascii'), data]);
    const length = Buffer.alloc(4);
    length.writeUInt32BE(data.length);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(zlib.crc32(body));
    return Buffer.concat([length, body, crc]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = 8; // bits per sample
  header[9] = 0; // grey
  const rows = Buffer.concat(Array.from({ length: height }, () => Buffer.concat([Buffer.from([0]), Buffer.alloc(width, value)])));
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', header), chunk('IDAT', zlib.deflateSync(rows)), chunk('IEND', Buffer.alloc(0))]);
}
