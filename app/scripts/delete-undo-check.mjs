// Deleting a chunk and undoing it in the built app, on a copy of a world:
// the deleted chunk's column leaves the view, and undo draws it again, so
// the view shows as many faces as before and the same picture. The world's
// data is checked by the core's tests (crates/cubit-world/tests/delete.rs);
// this check is about what the user sees.
//
//   CUBIT_SAVES=<folder with BuildMuseum> node scripts/delete-undo-check.mjs [output folder]
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { differingPixels, launchApp, resize, stepDone } from './harness.mjs';

const source = process.env.CUBIT_SAVES;
if (!source) throw new Error('Set CUBIT_SAVES to a folder with a copy of BuildMuseum');
const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-delete-undo-check'));
mkdirSync(out, { recursive: true });

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-delete-undo-saves-'));
cpSync(path.join(source, 'BuildMuseum'), path.join(saves, 'BuildMuseum'), { recursive: true });
rmSync(path.join(saves, 'BuildMuseum', 'session.lock'), { force: true });

/** The faces the view draws, as the status bar says once the view stands still. */
const faces = async (page) => {
  let last = -1;
  for (let i = 0; i < 40; i++) {
    await page.waitForTimeout(500);
    const text = (await page.locator('.world-view-status').innerText()).replace(/[.,]/g, '');
    const n = Number(/(\d+) faces/.exec(text)?.[1] ?? -1);
    const pending = Number(await page.locator('.world-view-canvas').getAttribute('data-pending'));
    if (n === last && pending === 0) return n;
    last = n;
  }
  return last;
};
const picture = async (page) => (await page.locator('.world-view-canvas').screenshot()).toString('base64');

const harness = await launchApp({ saves, stallSeconds: 240 });
try {
  const { page, consoleErrors } = harness;
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator('[data-world]').first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  stepDone('the view drew');

  // A box over chunk 0, -2, in front of the camera at the spawn.
  const canvas = page.locator('.world-view-canvas');
  await canvas.focus();
  await page.keyboard.press('b');
  const view = await canvas.boundingBox();
  await page.mouse.click(view.x + view.width * 0.5, view.y + view.height * 0.6);
  await page.mouse.click(view.x + view.width * 0.52, view.y + view.height * 0.62);
  await page.getByRole('textbox', { name: 'From X', exact: true }).waitFor({ timeout: 10000 });
  for (let pass = 0; pass < 2; pass++) {
    for (const [name, v] of [['From X', 0], ['From Y', -60], ['From Z', -32], ['To X', 15], ['To Y', -40], ['To Z', -17]]) {
      const f = page.getByRole('textbox', { name, exact: true });
      await f.fill(String(v));
      await f.press('Enter');
    }
  }
  // The selection's outline would differ between the pictures: they are taken with the box cleared from view by Look.
  await canvas.focus();
  await page.keyboard.press('Shift+Delete');
  await page.getByRole('radio', { name: 'Inside it' }).click().catch(() => {});
  const before = await faces(page);
  const beforePicture = await picture(page);
  await page.screenshot({ path: path.join(out, 'before.png') });
  stepDone('pictured before');

  await canvas.focus();
  await page.keyboard.press('Control+Enter');
  await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 120000 });
  const deleted = await faces(page);
  const deletedPicture = await picture(page);
  await page.screenshot({ path: path.join(out, 'deleted.png') });
  check('Deleting the chunk takes it out of the view', deleted !== before, `${before} faces before, ${deleted} after`);
  stepDone('deleted');

  await canvas.focus();
  await page.keyboard.press('Control+z');
  await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 120000 });
  const undone = await faces(page);
  const undonePicture = await picture(page);
  await page.screenshot({ path: path.join(out, 'undone.png') });
  check('Undo draws the chunk again: as many faces as before', undone === before, `${before} before, ${undone} after undo`);
  const changedByDelete = await differingPixels(page, beforePicture, deletedPicture);
  const leftAfterUndo = await differingPixels(page, beforePicture, undonePicture);
  check('Undo leaves the same picture as before the delete', changedByDelete > 1000 && leftAfterUndo < changedByDelete / 50, `${changedByDelete} pixels changed by the delete, ${leftAfterUndo} still different after undo`);

  await canvas.focus();
  await page.keyboard.press('Control+y');
  await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 120000 });
  const redone = await faces(page);
  check('Redo takes it out again', redone === deleted, `${deleted} after the delete, ${redone} after redo`);
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} finally {
  await harness.close();
  rmSync(saves, { recursive: true, force: true });
}
const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed}/${results.length} passed`);
process.exit(failed === 0 ? 0 : 1);
