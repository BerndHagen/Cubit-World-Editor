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

import { launchApp, resize } from './harness.mjs';

const saves = process.env.CUBIT_SAVES;
if (!saves) throw new Error('Set CUBIT_SAVES to a folder with copies of worlds');
const worldFolder = process.argv[2] ?? 'BuildMuseum';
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
  const rows = page.locator('.world-body .world-row');
  await rows.first().click();
  await page.getByRole('button', { name: 'Open', exact: true }).click();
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

  // Box select: a click for the first corner, Shift+click for the second.
  await blurInputs(page);
  await page.keyboard.press('b');
  check('B chooses Box select', (await page.getByRole('button', { name: 'Box select' }).getAttribute('aria-pressed')) === 'true');
  const canvas = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(canvas.x + canvas.width * 0.5, canvas.y + canvas.height * 0.5);
  await page.mouse.move(canvas.x + canvas.width * 0.56, canvas.y + canvas.height * 0.56);
  await page.waitForTimeout(200);
  // page.mouse.click takes no modifiers; Shift is held on the keyboard, as a person does.
  await page.keyboard.down('Shift');
  await page.mouse.click(canvas.x + canvas.width * 0.56, canvas.y + canvas.height * 0.56);
  await page.keyboard.up('Shift');
  const meta = await page.locator('.edit-meta').innerText().catch(() => '');
  check('Two clicks select a box, with its size and blocks', /\d+ x \d+ x \d+ = [\d.,]+ blocks/.test(meta) && !meta.includes('Shift+click'), meta);
  await page.screenshot({ path: path.join(out, '1-selection.png') });

  // Fill it with glass: preview, then apply.
  await page.getByRole('textbox', { name: 'Block 1', exact: true }).fill('glass');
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

  // Discard asks first; cancelling keeps the change.
  await page.getByRole('button', { name: 'Discard' }).click();
  const dialog = page.getByRole('alertdialog');
  check('Discard asks first, with Cancel focused', (await dialog.count()) === 1 && (await page.evaluate(() => document.activeElement?.textContent)) === 'Cancel');
  await page.keyboard.press('Escape');
  check('Esc cancels and keeps the staged change', (await dialog.count()) === 0 && /1 unsaved change/.test(await badge(page)));

  // Save writes it into the world.
  await page.getByRole('button', { name: 'Save' }).click();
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
