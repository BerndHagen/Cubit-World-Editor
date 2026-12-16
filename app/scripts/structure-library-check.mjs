// The schematic library on a whole folder of structure files: scrolled from
// top to bottom, every card ends with a picture, or says why it has none,
// within a time limit, and no file holds up the ones after it. A file too
// large to draw block for block is drawn smaller and says so.
//
//   CUBIT_SAVES=<folder with BuildMuseum> CUBIT_STRUCTURES=<folder of structure files> node scripts/structure-library-check.mjs [output folder]
//
// Both folders are copied first; the originals are never written.
import { cpSync, mkdirSync, mkdtempSync, readdirSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, resize, stepDone } from './harness.mjs';

const source = process.env.CUBIT_SAVES;
const structures = process.env.CUBIT_STRUCTURES;
if (!source || !structures) throw new Error('Set CUBIT_SAVES to a folder with BuildMuseum and CUBIT_STRUCTURES to a folder of structure files');
const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-structure-library-check'));
mkdirSync(out, { recursive: true });
const LIMIT_MS = 10 * 60 * 1000;

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-structure-library-saves-'));
cpSync(path.join(source, 'BuildMuseum'), path.join(saves, 'BuildMuseum'), { recursive: true });
rmSync(path.join(saves, 'BuildMuseum', 'session.lock'), { force: true });
const folder = mkdtempSync(path.join(os.tmpdir(), 'cubit-structure-library-files-'));
cpSync(structures, folder, { recursive: true });
const files = readdirSync(folder, { recursive: true }).filter((f) => /\.(schem|schematic|nbt|litematic|mcstructure)$/i.test(String(f))).length;

const harness = await launchApp({ saves, stallSeconds: 300, settings: { structureFolder: folder } });
try {
  const { page, consoleErrors } = harness;
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator('[data-world]').first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+o');
  await page.locator('.structure-card').first().waitFor({ timeout: 30000 });
  const cards = await page.locator('.structure-card').count();
  check('The library lists every structure file of the folder', cards === files, `${cards} cards, ${files} files`);
  stepDone('the library listed its files');

  /** Each card's state: a picture, a note, a failure, or still nothing. */
  const states = () =>
    page.evaluate(() =>
      [...document.querySelectorAll('.structure-card')].map((c) => {
        const name = c.querySelector('.structure-name')?.textContent ?? '';
        if (c.querySelector('.structure-art img')) return { name, kind: 'picture', scaled: !!c.querySelector('.structure-scale') };
        const note = c.querySelector('.structure-note');
        if (note?.classList.contains('error')) return { name, kind: 'failed', text: note.textContent };
        if (note && note.textContent && note.textContent !== 'Drawing…') return { name, kind: 'note', text: note.textContent };
        return { name, kind: 'pending' };
      }),
    );
  // Scrolled step by step, waiting at each step until the cards in view are done.
  const started = Date.now();
  const grid = page.locator('.structures-grid');
  let last = '';
  while (Date.now() - started < LIMIT_MS) {
    const s = await states();
    const pending = s.filter((c) => c.kind === 'pending').length;
    const summary = `${s.length - pending} done, ${pending} to go`;
    if (summary !== last) {
      stepDone(summary);
      last = summary;
    }
    if (pending === 0) break;
    await grid.evaluate((el) => {
      const firstPending = [...el.querySelectorAll('.structure-card')].find((c) => !c.querySelector('img') && !(c.querySelector('.structure-note')?.textContent ?? '').replace('Drawing…', ''));
      firstPending?.scrollIntoView({ block: 'center' });
    });
    await page.waitForTimeout(500);
  }
  const final = await states();
  const seconds = Math.round((Date.now() - started) / 1000);
  const pending = final.filter((c) => c.kind === 'pending');
  const failed = final.filter((c) => c.kind === 'failed');
  const notes = final.filter((c) => c.kind === 'note');
  const pictures = final.filter((c) => c.kind === 'picture');
  check('Every card ends with a picture or says why not', pending.length === 0, `${seconds} s; still waiting: ${pending.slice(0, 5).map((c) => c.name).join(', ')}`);
  check('Every file the library reads gets a picture', notes.every((c) => /No blocks/.test(c.text)) && failed.length === 0, `${pictures.length} pictures, ${notes.length} notes (${notes.map((c) => `${c.name}: ${c.text}`).slice(0, 4).join('; ')}), ${failed.length} failed (${failed.map((c) => `${c.name}: ${c.text}`).slice(0, 4).join('; ')})`);
  const big = final.find((c) => c.name === 'BigMine');
  if (big) check('BigMine, 28 million positions, is drawn smaller and says so', big.kind === 'picture' && big.scaled, JSON.stringify(big));
  await grid.evaluate((el) => el.querySelector('.structure-card')?.scrollIntoView());
  await page.waitForTimeout(500);
  await page.screenshot({ path: path.join(out, 'library-top.png') });
  if (big) {
    await page.locator('.structure-card', { hasText: 'BigMine' }).first().scrollIntoViewIfNeeded();
    await page.waitForTimeout(500);
    await page.screenshot({ path: path.join(out, 'library-bigmine.png') });
  }
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} finally {
  await harness.close();
  rmSync(saves, { recursive: true, force: true });
  rmSync(folder, { recursive: true, force: true });
}
const failedCount = results.filter((r) => !r.ok).length;
console.log(`${results.length - failedCount}/${results.length} passed`);
process.exit(failedCount === 0 ? 0 : 1);
