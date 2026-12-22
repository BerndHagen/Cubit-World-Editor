// Drives the editor in the built app end to end on a fresh copy of a world:
// select a box with the mouse, preview, apply, undo, redo, cancel a discard,
// save, then start the app again and find the saved block in the world.
//
//   CUBIT_SAVES=<folder with world copies> node scripts/edit-check.mjs [world folder name] [output folder]
//
// The world (BuildMuseum by default) is copied to a temporary saves folder
// first; the original is never written.
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { differingPixels, launchApp, resize } from './harness.mjs';

const saves = process.env.CUBIT_SAVES;
if (!saves) throw new Error('Set CUBIT_SAVES to a folder with copies of worlds');
const worldFolder = process.argv[2] ?? 'BuildMuseum';
/** What the palette's count ends in: the world's version, which a corpus world's folder is named after; BuildMuseum is of 1.21.11. */
const inVersion = new RegExp(` in ${(/^[\d.]+$/.test(worldFolder) ? worldFolder : '1.21.11').replaceAll('.', '\\.')}$`);
const out = path.resolve(process.argv[3] ?? path.join(os.tmpdir(), 'cubit-edit-check'));
mkdirSync(out, { recursive: true });
const copy = mkdtempSync(path.join(os.tmpdir(), 'cubit-edit-saves-'));
cpSync(path.join(saves, worldFolder), path.join(copy, worldFolder), { recursive: true });
rmSync(path.join(copy, worldFolder, 'session.lock'), { force: true });

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

/** Opens the copied world's 3D view and waits until it has drawn. */
async function openWorld(page) {
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  const rows = page.locator('[data-world]');
  await rows.first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await page.waitForFunction(() => document.querySelector('.world-view-canvas')?.dataset.pending === '0', null, { timeout: 180000, polling: 'raf' });
}

/** The block named under the cursor at a point of the canvas, once picking settles. */
async function blockAt(page, fx, fy) {
  const box = await page.locator('.world-view-canvas').boundingBox();
  // Leave and come back, so the pick is made anew against what is drawn now.
  await page.mouse.move(5, 5);
  await page.waitForFunction(() => !document.querySelector('.world-view-hover'), null, { timeout: 5000 }).catch(() => {});
  await page.mouse.move(box.x + box.width * fx, box.y + box.height * fy);
  const handle = await page.waitForFunction(() => document.querySelector('.world-view-hover')?.innerText ?? null, null, { timeout: 5000 }).catch(() => null);
  return handle ? String(await handle.jsonValue()) : '';
}

const blurInputs = (page) => page.evaluate(() => (document.activeElement instanceof HTMLElement ? document.activeElement.blur() : undefined));
const badge = (page) => page.locator('.world-view-edit-state .badge').innerText();
const historyRows = (page) => page.locator('.history-body .history-row');

let harness = await launchApp({ saves: copy });
let saved = '';
try {
  const { page, consoleErrors } = harness;
  await openWorld(page);
  const before = await blockAt(page, 0.5, 0.5);
  check('The block under the cursor is named', /^minecraft:\S+ at /.test(before), before);

  // Box select: a click for each corner.
  await blurInputs(page);
  await page.keyboard.press('b');
  check('B chooses Box select', (await page.getByRole('button', { name: 'Box select' }).getAttribute('aria-pressed')) === 'true');
  const canvas = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(canvas.x + canvas.width * 0.5, canvas.y + canvas.height * 0.5);
  await page.mouse.move(canvas.x + canvas.width * 0.56, canvas.y + canvas.height * 0.56);
  await page.mouse.click(canvas.x + canvas.width * 0.56, canvas.y + canvas.height * 0.56);
  // Each click picks along its own ray, which takes a moment to answer.
  await page.waitForFunction(() => !(document.querySelector('.edit-meta')?.textContent ?? 'second corner').includes('second corner'), null, { timeout: 5000 }).catch(() => {});
  const meta = await page.locator('.edit-meta').innerText().catch(() => '');
  check('Two clicks select a box, with its size and blocks', /\d+ x \d+ x \d+ = [\d.,]+ blocks/.test(meta) && !meta.includes('second corner'), meta);
  await page.screenshot({ path: path.join(out, '1-selection.png') });

  // The box's faces are handles: hovering one marks it; dragging it moves that face, with Ctrl the whole box.
  const corner = async () => Promise.all(['From X', 'From Y', 'From Z', 'To X', 'To Y', 'To Z'].map(async (n) => Number(await page.getByRole('textbox', { name: n, exact: true }).inputValue())));
  const startBox = await corner();
  let grabAt = null;
  for (const [fx, fy] of [[0.53, 0.53], [0.52, 0.52], [0.54, 0.54], [0.55, 0.55], [0.51, 0.51]]) {
    await page.mouse.move(canvas.x + canvas.width * fx, canvas.y + canvas.height * fy);
    const g = await page.waitForFunction(() => document.querySelector('.world-view-canvas')?.dataset.grab ?? null, null, { timeout: 500 }).then((h) => h.jsonValue(), () => null);
    if (g) {
      grabAt = { x: canvas.x + canvas.width * fx, y: canvas.y + canvas.height * fy, face: g };
      break;
    }
  }
  check('Hovering the selection marks the face under the pointer', grabAt !== null, grabAt?.face ?? 'no face found');
  if (grabAt) {
    await page.mouse.down();
    await page.mouse.move(grabAt.x, grabAt.y - 90, { steps: 8 });
    await page.mouse.up();
    const dragged = await corner();
    const changed = dragged.map((v, i) => v !== startBox[i]);
    const sizeOf = (b) => [b[3] - b[0], b[4] - b[1], b[5] - b[2]];
    check('Dragging a face resizes the box on that face only', changed.filter(Boolean).length === 1 && JSON.stringify(sizeOf(dragged)) !== JSON.stringify(sizeOf(startBox)), `${startBox.join(' ')} -> ${dragged.join(' ')} (${grabAt.face})`);
    const metaAfter = await page.locator('.edit-meta').innerText().catch(() => '');
    check('A drag is not a click: the box keeps both corners', /\d+ x \d+ x \d+ = /.test(metaAfter), metaAfter);
    // Put the box back for the steps that follow, through the inspector's fields.
    const names = ['From X', 'From Y', 'From Z', 'To X', 'To Y', 'To Z'];
    for (let i = 0; i < 6; i++) {
      const field = page.getByRole('textbox', { name: names[i], exact: true });
      await field.fill(String(startBox[i]));
      await field.press('Enter');
    }
    check('The fields put the box back', JSON.stringify(await corner()) === JSON.stringify(startBox), (await corner()).join(' '));
  }
  // Arrow keys: move a block, Ctrl grows, Alt shrinks; the inspector's corners follow.
  await page.locator('.world-view-canvas').focus();
  // All six fields read at once, after the key's change has rendered: read
  // one by one, a render between them gives a box that never was.
  const FIELDS = ['From X', 'From Y', 'From Z', 'To X', 'To Y', 'To Z'];
  const cornerAfter = async (key, before) => {
    await page.keyboard.press(key);
    const changed = await page
      .waitForFunction(
        ({ names, was }) => {
          const now = names.map((n) => Number(document.querySelector(`input[aria-label="${n}"]`)?.value));
          return JSON.stringify(now) !== was ? now : null;
        },
        { names: FIELDS, was: JSON.stringify(before) },
        { timeout: 5000 },
      )
      .then((h) => h.jsonValue(), () => null);
    return changed ?? before;
  };
  const beforeKeys = await corner();
  const movedUp = await cornerAfter('PageUp', beforeKeys);
  const grown = await cornerAfter('Control+PageUp', movedUp);
  const shrunk = await cornerAfter('Alt+PageUp', grown);
  const back = await cornerAfter('PageDown', shrunk);
  check(
    'Page Up moves the box a block, Ctrl grows it and Alt shrinks it back',
    movedUp[1] === beforeKeys[1] + 1 && movedUp[4] === beforeKeys[4] + 1 && grown[4] === movedUp[4] + 1 && grown[1] === movedUp[1] && shrunk[4] === movedUp[4] && JSON.stringify(back) === JSON.stringify(beforeKeys),
    [beforeKeys, movedUp, grown, shrunk, back].map((b) => `${b[1]}..${b[4]}`).join(' -> '),
  );


  // The palette: the world's blocks with icons drawn from the game's textures.
  await page.waitForFunction(() => !!document.querySelector('.palette-grid .block-icon:not(.empty)'), null, { timeout: 30000 });
  const count = await page.locator('.palette-count').innerText();
  check("The palette lists the blocks of the world's version", inVersion.test(count) && /^1[.,]\d{3} in /.test(count), count);
  const sheet = await page.evaluate(async () => {
    const icon = document.querySelector('.palette-grid .block-icon:not(.empty)');
    const url = /url\("?([^")]+)"?\)/.exec(icon?.style.backgroundImage ?? '')?.[1];
    if (!url) return null;
    // As the page shows it: an image (fetch is not allowed, connect-src is 'none').
    const image = new Image();
    image.src = url;
    await image.decode();
    const bitmap = await createImageBitmap(image);
    const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
    const ctx = canvas.getContext('2d');
    ctx.drawImage(bitmap, 0, 0);
    const data = ctx.getImageData(0, 0, bitmap.width, Math.min(bitmap.height, 256)).data;
    const colours = new Set();
    let opaque = 0;
    for (let i = 0; i < data.length; i += 4) {
      if (data[i + 3] > 200) {
        opaque++;
        colours.add((data[i] >> 3) * 1024 + (data[i + 1] >> 3) * 32 + (data[i + 2] >> 3));
      }
    }
    return { width: bitmap.width, height: bitmap.height, colours: colours.size, opaque };
  });
  check('The icons are drawn from the textures', sheet !== null && sheet.colours > 500 && sheet.opaque > 50000, JSON.stringify(sheet));
  await page.screenshot({ path: path.join(out, '1b-palette.png') });

  // Middle-click picks the block under the cursor into the active row.
  await page.mouse.click(canvas.x + canvas.width * 0.5, canvas.y + canvas.height * 0.5, { button: 'middle' });
  const expected = before.split(' at ')[0].replace(/^minecraft:/, '');
  await page
    .waitForFunction((v) => (document.querySelector('input[aria-label="Block 1"]')?.value ?? '') === v, expected, { timeout: 5000 })
    .catch(() => {});
  const picked = await page.getByRole('textbox', { name: 'Block 1', exact: true }).inputValue();
  check('Middle-click picks the block under the cursor', picked === expected, picked);
  // The grid from the keyboard: one tab stop, arrows move, Enter picks.
  await page.getByRole('listbox', { name: 'Blocks' }).focus();
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('Enter');
  const second = await page.locator('.palette-footer').innerText();
  check('Arrow keys and Enter pick from the grid', (await page.getByRole('textbox', { name: 'Block 1', exact: true }).inputValue()) === second, second);

  // The game's creative inventory orders the blocks, and its tabs are the categories.
  const options = (n) => page.locator('.palette-grid [role="option"]').evaluateAll((o, n) => o.slice(0, n).map((x) => x.getAttribute('title')), n);
  const firstAll = await options(3);
  check('Every block comes in the inventory order', firstAll.join(' ') === 'oak_log oak_wood stripped_oak_log', firstAll.join(' '));
  const category = page.getByRole('combobox', { name: 'Category' });
  const categoryNames = await category.locator('option').allInnerTexts();
  check(
    "The categories are the game's tabs, and blocks outside them",
    categoryNames[0] === 'All blocks' && categoryNames.includes('Building Blocks') && categoryNames.includes('Natural Blocks') && categoryNames.includes('Operator Utilities') && categoryNames.at(-1) === 'Not in the inventory',
    categoryNames.join(', '),
  );
  await category.selectOption({ label: 'Natural Blocks' });
  const natural = await options(2);
  const naturalCount = await page.locator('.palette-count').innerText();
  check('A category shows its blocks, counted', natural.join(' ') === 'grass_block podzol' && inVersion.test(naturalCount) && /^[\d.,]+ of 1[.,]\d{3} in /.test(naturalCount), `${natural.join(' ')}; ${naturalCount}`);
  await category.selectOption({ label: 'Not in the inventory' });
  const outside = await page.locator('.palette-grid [role="option"]').evaluateAll((o) => o.map((x) => x.getAttribute('title')));
  check('Water, fire and wall torches are among the blocks outside the tabs', ['water', 'fire', 'wall_torch'].every((b) => outside.includes(b)) && !outside.includes('stone'), `${outside.length} blocks`);
  await category.selectOption({ label: 'All blocks' });
  await page.getByRole('textbox', { name: 'Search blocks' }).fill('#logs');
  const logs = await page.locator('.palette-grid [role="option"]').evaluateAll((o) => o.map((x) => x.getAttribute('title')));
  check('#logs finds the blocks the game tags as logs', logs.includes('oak_log') && logs.includes('crimson_stem') && logs.includes('stripped_birch_wood') && !logs.includes('oak_planks'), `${logs.length}: ${logs.slice(0, 4).join(', ')}`);
  await category.selectOption({ label: 'Building Blocks' });
  await page.getByRole('textbox', { name: 'Search blocks' }).fill('water');
  const hint = await page.locator('.palette-empty').innerText().catch(() => '');
  check('A search with no hit in the category offers the hits elsewhere', /in All blocks/.test(hint), hint);
  await page.locator('.palette-empty').getByRole('button').click();
  check('That goes to All blocks', (await category.inputValue()) === 'all');
  await page.getByRole('textbox', { name: 'Search blocks' }).fill('');

  // Search, then pick glass with the mouse.
  await page.getByRole('textbox', { name: 'Search blocks' }).fill('glass');
  await page.getByRole('option', { name: 'glass', exact: true }).click();
  check('Search and a click put a block into the active row', (await page.getByRole('textbox', { name: 'Block 1', exact: true }).inputValue()) === 'glass');
  await page.getByRole('textbox', { name: 'Search blocks' }).fill('');
  const recent = await page.locator('.palette-recent button').evaluateAll((b) => b.map((x) => x.getAttribute('aria-label')));
  check('Recent blocks lead with the last one picked', recent[0] === 'glass', recent.join(', '));

  // The hotbar: picked blocks keep their slots; keys 1 to 9 put a slot's block into the active row.
  const slots = () => page.locator('.hotbar-slot').evaluateAll((b) => b.map((x) => ({ label: x.getAttribute('aria-label'), on: x.getAttribute('aria-pressed') === 'true' })));
  const block1 = () => page.getByRole('textbox', { name: 'Block 1', exact: true }).inputValue();
  const bar = await slots();
  check('Fill shows the hotbar, with the picked block selected in it', bar.length === 9 && bar.some((s) => s.on && s.label.startsWith('glass,')), bar.map((s) => `${s.on ? '*' : ''}${s.label}`).join(' | '));
  check('The hotbar draws its blocks with their icons', (await page.locator('.hotbar .block-icon:not(.empty)').count()) >= 2);
  const glassSlot = bar.findIndex((s) => s.label.startsWith('glass,'));
  const otherSlot = bar.findIndex((s, i) => i !== glassSlot && !s.label.startsWith('Empty'));
  const otherBlock = bar[otherSlot]?.label.replace(/, key \d$/, '').replace(/ \((.*)\)$/, '[$1]').replace(/ /g, '_');
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press(String(otherSlot + 1));
  const afterKey = await block1();
  const barAfterKey = await slots();
  check("A number key puts its slot's block into the active row", afterKey === otherBlock && barAfterKey[otherSlot].on && barAfterKey.map((s) => s.label).join() === bar.map((s) => s.label).join(), `${otherSlot + 1}: ${afterKey}`);
  const emptySlot = bar.findIndex((s) => s.label.startsWith('Empty'));
  if (emptySlot >= 0) {
    await page.keyboard.press(String(emptySlot + 1));
    check('An empty slot leaves the active row as it is', (await block1()) === afterKey, await block1());
  }
  await page.getByRole('button', { name: `glass, key ${glassSlot + 1}` }).click();
  check('A click on a slot picks it too', (await block1()) === 'glass');
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('g');
  check('Smoothing places no blocks, so the hotbar goes', (await page.locator('.hotbar').count()) === 0);
  await page.keyboard.press('Shift+F');
  check('Back in Fill the hotbar returns', (await page.locator('.hotbar').count()) === 1);
  // While flying, as in the game.
  await page.keyboard.press('l');
  const flyBox = await page.locator('.world-view-canvas').boundingBox();
  await page.locator('.world-view-canvas').click({ position: { x: flyBox.width / 2, y: flyBox.height / 2 } });
  await page.waitForFunction(() => document.pointerLockElement !== null, null, { timeout: 3000 }).catch(() => {});
  const flying = await page.evaluate(() => document.pointerLockElement !== null);
  await page.keyboard.press(String(otherSlot + 1));
  const whileFlying = await block1();
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => document.pointerLockElement === null, null, { timeout: 3000 }).catch(() => {});
  check('Number keys pick from the hotbar while flying', flying && whileFlying === otherBlock, `${flying ? 'flying' : 'not flying'}: ${whileFlying}`);
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press(String(glassSlot + 1));
  await page.keyboard.press('b');
  check('The hotbar gives glass back for the steps that follow', (await block1()) === 'glass');

  // Fill it with glass: preview, then apply.
  await page.getByRole('button', { name: 'Preview' }).click();
  // A result or an error, whichever comes: the check reports what the inspector says.
  await page
    .waitForFunction(() => /Would change|\S/.test(document.querySelector('.edit-error')?.textContent ?? '') || /Would change/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 30000 })
    .catch(() => {});
  const previewText = await page.locator('.edit-status').innerText();
  check('Preview counts what would change', /Would change [\d.,]+ blocks/.test(previewText), previewText);
  await page.keyboard.press('Control+Enter');
  await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 30000 });
  check('Apply stages it: one unsaved change', true, await badge(page));
  const row = (await historyRows(page).first().innerText()).replace(/\s+/g, ' ');
  check('The history lists it with its counts', /Fill with glass/.test(row) && /[\d.,]+ ms/.test(row), row);
  const previewBlocks = /Would change ([\d.,]+) blocks/.exec(previewText)?.[1];
  check('Applied blocks equal the preview', row.includes(` ${previewBlocks} `), `${previewBlocks} in "${row}"`);
  await page.waitForTimeout(500);
  const afterApply = await blockAt(page, 0.5, 0.5);
  check('The view shows the staged block', afterApply.startsWith('minecraft:glass at'), afterApply);
  await page.screenshot({ path: path.join(out, '2-applied.png') });

  // Undo and redo, from the keyboard.
  await blurInputs(page);
  await page.keyboard.press('Control+z');
  await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 30000 });
  await page.waitForTimeout(500);
  const afterUndo = await blockAt(page, 0.5, 0.5);
  check('Ctrl+Z undoes it in the view', afterUndo === before, afterUndo);
  check('The undone operation stays in the history, marked', (await historyRows(page).first().getAttribute('class')).includes('undone'));
  await blurInputs(page);
  await page.keyboard.press('Control+y');
  await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 30000 });
  await page.waitForTimeout(500);
  check('Ctrl+Y redoes it', (await blockAt(page, 0.5, 0.5)).startsWith('minecraft:glass at'));

  // A large operation runs as a job: progress while it runs, and Cancel stops it with nothing changed.
  const setField = async (label, value) => {
    const field = page.getByRole('textbox', { name: label, exact: true });
    await field.fill(String(value));
    await field.press('Enter');
  };
  for (const [label, value] of [['To X', 127], ['To Y', 200], ['To Z', 127], ['From X', -128], ['From Y', -64], ['From Z', -128]]) await setField(label, value);
  const bigMeta = await page.locator('.edit-meta').innerText();
  check('The fields set a large box', /256 x 265 x 256/.test(bigMeta), bigMeta);
  await blurInputs(page);
  await page.keyboard.press('Control+Enter');
  const started = await page
    .waitForFunction(() => Number(document.querySelector('.edit-job .progress-bar')?.getAttribute('aria-valuenow') ?? 0) > 0, null, { timeout: 30000, polling: 50 })
    .then(() => true, () => false);
  // Everything is read at once and Cancel clicked right after: the job takes a few seconds only.
  const running = await page.evaluate(() => ({
    text: document.querySelector('.edit-status')?.innerText ?? '',
    count: document.querySelector('.history-tab-count')?.innerText ?? '',
    undo: document.querySelector('button[aria-label="Undo"]')?.disabled,
  }));
  await page.locator('.edit-job').getByRole('button', { name: 'Cancel' }).click();
  check('A running operation shows its progress in chunks', started && /Applying[\s\S]*\d+ of 256 chunks/.test(running.text), running.text.replace(/\s+/g, ' '));
  check('The Jobs tab counts the running job', running.count === '1', running.count);
  check('Undo waits while a job runs', running.undo === true);
  await page.waitForFunction(() => /Cancelled; nothing changed/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 30000 }).then(
    () => check('Cancel stops it and says nothing changed', true),
    async () => check('Cancel stops it and says nothing changed', false, await page.locator('.edit-status').innerText()),
  );
  check('After the cancel the stage is as before: one change, one history row', /1 unsaved change/.test(await badge(page)) && (await historyRows(page).count()) === 1, await badge(page));
  await page.waitForTimeout(500);
  check('The view still shows the staged block', (await blockAt(page, 0.5, 0.5)).startsWith('minecraft:glass at'));

  // The same box previewed to the end, then the Jobs tab tells what each job came to.
  await page.getByRole('button', { name: 'Preview' }).click();
  await page.waitForFunction(() => /Would change [\d.,]+ blocks/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 120000 });
  check('A large preview runs to the end', true, (await page.locator('.edit-status').innerText()).replace(/\s+/g, ' '));
  await page.getByRole('tab', { name: /Jobs/ }).click();
  const jobRows = await page.locator('.jobs-body .jobs-row').evaluateAll((rows) => rows.map((r) => r.textContent.replace(/\s+/g, ' ')));
  check(
    'The Jobs tab lists each job and what it came to, newest first',
    /Preview.*Done/.test(jobRows[0] ?? '') && /Apply.*Cancelled; nothing changed/.test(jobRows[1] ?? '') && /Redo.*Done/.test(jobRows[2] ?? '') && /Undo.*Done/.test(jobRows[3] ?? ''),
    jobRows.slice(0, 4).join(' | '),
  );
  await page.screenshot({ path: path.join(out, '2b-jobs.png') });
  await page.keyboard.press('ArrowLeft');
  check('Arrow keys move between the tabs', (await page.getByRole('tab', { name: 'History' }).getAttribute('aria-selected')) === 'true');
  await page.getByRole('button', { name: 'Clear' }).click();
  // Copy, paste turned, cut, as jobs; then both undone so that one change is left to save.
  await page.mouse.click(canvas.x + canvas.width * 0.5, canvas.y + canvas.height * 0.5);
  await page.mouse.click(canvas.x + canvas.width * 0.56, canvas.y + canvas.height * 0.56);
  await page.waitForFunction(() => !(document.querySelector('.edit-meta')?.textContent ?? 'second corner').includes('second corner'), null, { timeout: 5000 }).catch(() => {});
  // Down into the solid floor, so that the copy is not only the glass staged above.
  const fromY = page.getByRole('textbox', { name: 'From Y', exact: true });
  await fromY.fill(String(Number(await fromY.inputValue()) - 4));
  await fromY.press('Enter');
  const copyMeta = await page.locator('.edit-meta').first().innerText();
  const copySize = /(\d+ x \d+ x \d+)/.exec(copyMeta)?.[1] ?? '';
  await blurInputs(page);
  await page.keyboard.press('Control+c');
  await page.waitForFunction(() => /Copied/.test(document.querySelector('.history-notice')?.textContent ?? ''), null, { timeout: 30000 }).then(
    async () => check('Ctrl+C copies the selection', true, await page.locator('.history-notice').innerText()),
    async () => check('Ctrl+C copies the selection', false, await page.locator('.edit-status').innerText()),
  );
  await page.keyboard.press('Control+v');
  const clipText = await page.locator('.edit-panel').innerText();
  check('Ctrl+V shows the clipboard and where it pastes', clipText.includes(`${copySize} from`) && (await page.getByRole('textbox', { name: 'Paste X' }).count()) === 1, clipText.split(/\r?\n/).slice(0, 6).join(' | '));
  const xBefore = Number(await page.getByRole('textbox', { name: 'Paste X' }).inputValue());
  await page.keyboard.press(']');
  const turned = await page.locator('.edit-turn-value').innerText();
  const xAfter = Number(await page.getByRole('textbox', { name: 'Paste X' }).inputValue());
  check('] turns the paste a quarter, about its centre', turned === '90°' && Number.isInteger(xAfter), `${turned}, x ${xBefore} -> ${xAfter}`);
  // The see-through preview: drawn once meshed, and gone when switched off.
  await page.waitForFunction(() => document.querySelector('.world-view-canvas')?.dataset.ghost === 'shown', null, { timeout: 30000 }).then(
    () => check('The paste shows its blocks see-through', true),
    async () => check('The paste shows its blocks see-through', false, await page.locator('.world-view-canvas').getAttribute('data-ghost')),
  );
  // The cursor off the view, so that no hover outline comes and goes between the shots.
  await page.mouse.move(5, 5);
  await page.waitForFunction(() => !document.querySelector('.world-view-hover'), null, { timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(400);
  const stageBox = await page.locator('.world-view-canvas').boundingBox();
  const shot = async () => (await page.screenshot({ clip: stageBox })).toString('base64');
  const withGhost = await shot();
  const ghostBox = page.getByRole('checkbox', { name: /see-through/ });
  await ghostBox.uncheck();
  await page.waitForFunction(() => document.querySelector('.world-view-canvas')?.dataset.ghost === 'none', null, { timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(400);
  const withoutGhost = await shot();
  await ghostBox.check();
  await page.waitForFunction(() => document.querySelector('.world-view-canvas')?.dataset.ghost === 'shown', null, { timeout: 30000 }).catch(() => {});
  await page.waitForTimeout(400);
  const again = await shot();
  const differing = (a, b) => differingPixels(page, a, b);
  const shown = await differing(withGhost, withoutGhost);
  const steady = await differing(withGhost, again);
  // The copy is a thin sheet of glass, seen nearly edge-on from some spots: few pixels, but none of them noise.
  check('The preview draws in the view, and switching it off removes it', shown > 30 && steady < shown / 10, `${shown} pixels differ with and without, ${steady} between two shots with`);
  await page.screenshot({ path: path.join(out, '2c-paste.png') });
  await page.getByRole('button', { name: 'Preview' }).click();
  await page.waitForFunction(() => /Would change|\S/.test(document.querySelector('.edit-error')?.textContent ?? '') || /Would change/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 30000 }).catch(() => {});
  const pastePreview = await page.locator('.edit-status').innerText();
  check('A paste previews what it would change', /Would change [\d.,]+ blocks/.test(pastePreview), pastePreview);
  await page.keyboard.press('Control+Enter');
  await page.waitForFunction(() => /2 unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 30000 }).catch(() => {});
  const pasteRow = (await historyRows(page).first().innerText()).replace(/\s+/g, ' ');
  check('Apply stages the paste, named with its turn', /Paste \d+ x \d+ x \d+, turned 90°/.test(pasteRow) && /2 unsaved changes/.test(await badge(page)), pasteRow);
  await page.keyboard.press('Shift+F');
  await blurInputs(page);
  await page.keyboard.press('Control+x');
  await page.waitForFunction(() => /3 unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 30000 }).catch(() => {});
  const cutRow = (await historyRows(page).first().innerText()).replace(/\s+/g, ' ');
  check('Ctrl+X copies and clears the box as one operation', /^3 Cut /.test(cutRow) && /Cut/.test(await page.locator('.history-notice').innerText()), cutRow);
  await page.getByRole('tab', { name: /Jobs/ }).click();
  const copyJobs = await page.locator('.jobs-body .jobs-row').evaluateAll((rows) => rows.slice(0, 4).map((r) => r.textContent.replace(/\s+/g, ' ')));
  check('The Jobs tab lists the copy, the paste and the cut', /Cut/.test(copyJobs[0] ?? '') && /Apply.*Paste/.test(copyJobs[1] ?? '') && copyJobs.some((r) => /Copy/.test(r)), copyJobs.join(' | '));
  await page.getByRole('tab', { name: 'History' }).click();
  await blurInputs(page);
  await page.keyboard.press('Control+z');
  await page.waitForFunction(() => /2 unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 30000 });
  await page.keyboard.press('Control+z');
  await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 30000 });
  await page.waitForTimeout(500);
  check('Undoing the cut and the paste leaves the view as before', (await blockAt(page, 0.5, 0.5)).startsWith('minecraft:glass at'));
  await page.getByRole('button', { name: 'Clear' }).click();

  // Discard asks first; cancelling keeps the change.
  await page.getByRole('button', { name: 'Discard' }).click();
  const dialog = page.getByRole('alertdialog');
  check('Discard asks first, with Cancel focused', (await dialog.count()) === 1 && (await page.evaluate(() => document.activeElement?.textContent)) === 'Cancel');
  await page.keyboard.press('Escape');
  check('Esc cancels and keeps the staged change', (await dialog.count()) === 0 && /1 unsaved change/.test(await badge(page)));

  // Save writes it into the world.
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 });
  const notice = await page.locator('.history-notice').innerText();
  check('Save writes it and says a backup was taken', /Saved 1 operation/.test(notice) && /backup/.test(notice), notice);
  saved = await blockAt(page, 0.5, 0.5);
  check('After saving the view still shows it', saved.startsWith('minecraft:glass at'), saved);

  // The smallest window: every row fits, the view keeps a usable height.
  await resize(page, 1080, 660);
  const fit = await page.evaluate(() => {
    const over = (sel) => {
      const el = document.querySelector(sel);
      return el ? el.scrollWidth - el.clientWidth : -1;
    };
    const stage = document.querySelector('.world-view-stage')?.getBoundingClientRect();
    return { toolbar: over('.world-view-toolbar'), tools: over('.world-view-tools'), panel: over('.edit-panel'), height: Math.round(stage?.height ?? 0), width: Math.round(stage?.width ?? 0) };
  });
  check('At 1080 x 660 nothing overflows and the view stays usable', fit.toolbar <= 0 && fit.tools <= 0 && fit.panel <= 0 && fit.height >= 300 && fit.width >= 700, JSON.stringify(fit));
  await page.screenshot({ path: path.join(out, '3-minimum-size.png') });
  await resize(page, 1440, 900);
  check('The page logged no errors', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
} finally {
  await harness.close();
}

// A new start, with a new, empty stage: the block comes from the world itself.
harness = await launchApp({ saves: copy });
try {
  const { page } = harness;
  await openWorld(page);
  const reopened = await blockAt(page, 0.5, 0.5);
  check('The saved block is in the world after a restart', reopened === saved && saved !== '', reopened);
  check('A new session starts with nothing staged', /No unsaved changes/.test(await badge(page)) && (await historyRows(page).count()) === 0);
} catch (error) {
  check('Second run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
} finally {
  await harness.close();
  rmSync(copy, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}

const failed = results.filter((r) => !r.ok).length;
console.log(`\n${results.length - failed} passed, ${failed} failed. Screenshots in ${out}`);
process.exit(failed ? 1 : 0);
