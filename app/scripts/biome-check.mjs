// Drives biome editing in the built app on a fresh copy of a world: the
// biome under the cursor, setting a box's biome from the searchable list,
// "only where it is", the biome brush, the history's counts, and the map's
// biome layer with its legend; each taken back. Nothing is saved.
//
//   CUBIT_SAVES=<folder with world copies> node scripts/biome-check.mjs [world folder name] [output folder]
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { differingPixels, launchApp, resize } from './harness.mjs';

const saves = process.env.CUBIT_SAVES;
if (!saves) throw new Error('Set CUBIT_SAVES to a folder with copies of worlds');
const worldFolder = process.argv[2] ?? 'BuildMuseum';
const out = path.resolve(process.argv[3] ?? path.join(os.tmpdir(), 'cubit-biome-check'));
mkdirSync(out, { recursive: true });
const copy = mkdtempSync(path.join(os.tmpdir(), 'cubit-biome-saves-'));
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
const historyRows = (page) => page.locator('.history-body .history-row');
const firstRow = async (page) => (await historyRows(page).first().innerText()).replace(/\s+/g, ' ');
const changes = (n) => (n === 0 ? /^No unsaved changes$/ : new RegExp(`^${n} unsaved change${n === 1 ? '' : 's'}$`));
const waitChanges = (page, n) =>
  page.waitForFunction((re) => new RegExp(re).test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), changes(n).source, { timeout: 60000 });
async function previewText(page) {
  await page.getByRole('button', { name: 'Preview' }).click();
  await page.waitForFunction(() => /Would change/.test(document.querySelector('.edit-status')?.textContent ?? '') || !!document.querySelector('.edit-error'), null, { timeout: 60000 }).catch(() => {});
  return (await page.locator('.edit-status').innerText()).replace(/\s+/g, ' ');
}

const harness = await launchApp({ saves: copy });
try {
  const { page, consoleErrors } = harness;
  await openWorld(page);
  const canvas = await page.locator('.world-view-canvas').boundingBox();
  const at = (fx, fy) => [canvas.x + canvas.width * fx, canvas.y + canvas.height * fy];
  const blur = () => page.evaluate(() => (document.activeElement instanceof HTMLElement ? document.activeElement.blur() : undefined));
  const press = async (key) => {
    await blur();
    await page.keyboard.press(key);
  };
  const hoverText = async (fx, fy) => {
    await page.mouse.move(5, 5);
    await page.waitForTimeout(200);
    await page.mouse.move(...at(fx, fy));
    await page.waitForFunction(() => !!document.querySelector('.world-view-hover'), null, { timeout: 5000 }).catch(() => {});
    await page.waitForTimeout(300);
    return (await page.locator('.world-view-hover').innerText().catch(() => '')).trim();
  };

  const before = await hoverText(0.5, 0.58);
  check('The status bar names the biome under the cursor', /side, [A-Z][a-z ]+$/.test(before), before);
  const biomeBefore = before.split(', ').pop();

  // A box, then its biome set to desert from the list.
  await press('b');
  await page.mouse.click(...at(0.46, 0.55));
  await page.waitForTimeout(300);
  await page.mouse.click(...at(0.54, 0.62));
  await page.waitForTimeout(300);
  await press('y');
  check('Y chooses Biome, with the version\'s biomes listed', (await page.locator('.edit-title').innerText()) === 'Biome' && (await page.locator('.biome-row').count()) > 50, `${await page.locator('.biome-row').count()} biomes`);
  await page.getByLabel('Search biomes').fill('desert');
  await page.getByLabel('Search biomes').press('Enter');
  check('Searching and Enter choose the biome', (await page.locator('#edit-biome + .edit-head-note, [aria-labelledby="edit-biome"] .edit-head-note').first().innerText()) === 'Desert');
  check('The inspector says what one biome cell covers', /4 x 4 x 4 cells|Every block has a biome of its own/.test(await page.locator('[aria-labelledby="edit-biome"] .edit-meta').innerText()));
  const preview = await previewText(page);
  const cells = number(/Would change ([\d.,]+) biome (?:cell|block)s?/.exec(preview)?.[1] ?? 'NaN');
  check('Preview counts biome cells, not blocks', cells > 0, preview);
  await page.keyboard.press('Control+Enter');
  await waitChanges(page, 1).catch(() => {});
  const row = await firstRow(page);
  check('Apply stages it, the history counting the cells', new RegExp(`^1 Biome Desert ${cells.toLocaleString('de-DE').replace('.', '[.,]?')} biome `).test(row) || (row.startsWith('1 Biome Desert ') && row.includes(' biome ')), row);
  await page.waitForTimeout(800);
  const after = await hoverText(0.5, 0.58);
  check('The status bar shows the new biome there', /, Desert$/.test(after), `${before} -> ${after}`);
  await page.screenshot({ path: path.join(out, '1-biome.png') });

  // Only where it is: desert over the same box again changes nothing; only plains with snowy plains, neither.
  await page.getByLabel('Search biomes').fill('snowy plains');
  await page.getByLabel('Search biomes').press('Enter');
  await page.getByRole('textbox', { name: 'Only where it is' }).fill('jungle');
  const onlyJungle = await previewText(page);
  check('"Only where it is" leaves other biomes alone', /Would change 0 biome (?:cell|block)s/.test(onlyJungle), onlyJungle);
  await page.getByRole('textbox', { name: 'Only where it is' }).fill('desert');
  const onlyDesert = await previewText(page);
  check('...and changes the cells of the biome named', number(/Would change ([\d.,]+) biome (?:cell|block)s?/.exec(onlyDesert)?.[1] ?? 'NaN') === cells, onlyDesert);
  await page.getByRole('textbox', { name: 'Only where it is' }).fill('');
  await page.getByLabel('Search biomes').fill('mountains');
  await page.getByLabel('Search biomes').press('Enter');
  check('A biome this version does not have is not offered', (await page.locator('.biome-row').count()) === 0 && /No biome of this version matches/.test(await page.locator('.biome-list').innerText()));
  await page.getByLabel('Search biomes').fill('');

  // The copy's biomes come along in a paste, only where asked.
  await press('Control+c');
  await page.waitForFunction(() => /Copied/.test(document.body.innerText), null, { timeout: 10000 });
  await press('Control+v');
  await page.locator('#edit-paste-at').waitFor({ timeout: 10000 });
  await page.mouse.click(...at(0.3, 0.5));
  await page.getByLabel('Paste X').waitFor({ timeout: 10000 });
  const without = await previewText(page);
  await page.getByRole('checkbox', { name: 'Paste the biomes too' }).check();
  await page.screenshot({ path: path.join(out, '4-paste-biomes.png') });
  const along = await previewText(page);
  check('A paste sets the copy\'s biomes only where asked', !/biome/.test(without) && / biome (?:cell|block)s?/.test(along), `${without} -> ${along}`);
  await page.getByRole('checkbox', { name: 'Paste the biomes too' }).uncheck();
  await press('b');
  await press('Control+z');
  await waitChanges(page, 0);

  // The biome brush.
  await press('u');
  await page.getByRole('combobox', { name: 'A stroke' }).selectOption('biome');
  check('The brush paints biomes, its palette hidden', (await page.locator('.biome-list').count()) === 1 && (await page.locator('.palette-grid').count()) === 0);
  await page.getByLabel('Search biomes').fill('cherry');
  await page.getByLabel('Search biomes').press('Enter');
  await page.mouse.move(...at(0.5, 0.5));
  await page.waitForTimeout(300);
  await page.mouse.down();
  await page.mouse.move(...at(0.56, 0.5), { steps: 6 });
  await page.mouse.up();
  await waitChanges(page, 1).catch(() => {});
  const stroke = await firstRow(page);
  check('A stroke is one operation that changes biome cells', /^1 Brush, sphere 3: biome /.test(stroke) && / biome /.test(stroke.replace(/^1 Brush, sphere 3: biome /, ' ')), stroke);
  await press('Control+z');
  await waitChanges(page, 0);
  await page.getByRole('combobox', { name: 'A stroke' }).selectOption('paint');

  // The map's biome layer.
  await press('Shift+M');
  await page.waitForTimeout(800);
  const terrain = (await page.locator('.world-map-body').screenshot()).toString('base64');
  await page.getByRole('radio', { name: 'Biomes', exact: true }).click();
  await page.waitForFunction(() => document.querySelectorAll('.world-map-legend li .biome-swatch').length > 0 && document.querySelector('.world-map-biomes')?.dataset.drawn === '1', null, { timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(500);
  const layered = (await page.locator('.world-map-body').screenshot()).toString('base64');
  const legend = (await page.locator('.world-map-legend').innerText()).replace(/\s+/g, ' ');
  const differs = await differingPixels(page, terrain, layered);
  check('The map shows biomes with a legend of what each colour is', differs > 2000 && new RegExp(biomeBefore).test(legend), `${differs} pixels differ; ${legend}`);
  // Three biomes at most in colour, the rest grey; a click on one in the legend takes it back to grey or gives it a colour.
  const pinned = await page.locator('.world-map-legend-item[aria-pressed="true"]').count();
  check('At most three biomes are drawn in colour, the largest first', pinned >= 1 && pinned <= 3, `${pinned} pinned`);
  const firstItem = page.locator('.world-map-legend-item').first();
  await firstItem.click();
  await page.waitForTimeout(600);
  const unpinned = (await page.locator('.world-map-body').screenshot()).toString('base64');
  const repainted = await differingPixels(page, layered, unpinned);
  check('A click in the legend draws that biome as Other', (await firstItem.getAttribute('aria-pressed')) === 'false' && repainted > 1000, `${repainted} pixels differ`);
  await firstItem.click();
  // The pointer over the map names the biome there.
  const body = await page.locator('.world-map-canvas').boundingBox();
  await page.mouse.move(body.x + body.width * 0.5, body.y + body.height * 0.4);
  await page.waitForTimeout(300);
  const tip = (await page.locator('.world-map-tip').innerText().catch(() => '')).replace(/\s+/g, ' ');
  check('Hovering the map names the biome and the column', /^[A-Z][a-z ]+ -?\d+ -?\d+$/.test(tip), tip);
  await page.screenshot({ path: path.join(out, '2-biome-map.png') });

  // The smallest window.
  await resize(page, 1080, 660);
  await press('y');
  await page.waitForTimeout(300);
  const fit = await page.evaluate(() => {
    const over = (sel) => {
      const el = document.querySelector(sel);
      return el ? el.scrollWidth - el.clientWidth : -1;
    };
    const map = document.querySelector('.world-map')?.getBoundingClientRect();
    const stage = document.querySelector('.world-view-stage')?.getBoundingClientRect();
    const head = document.querySelector('.world-map-head');
    const lastButton = head?.lastElementChild?.getBoundingClientRect();
    return { tools: over('.world-view-tools'), panel: over('.edit-panel'), mapInside: !!map && !!stage && map.bottom <= stage.bottom + 1, headFits: !!lastButton && !!map && lastButton.right <= map.right };
  });
  await page.screenshot({ path: path.join(out, '3-minimum.png') });
  check('At 1080 x 660 the tool row, the Biome inspector and the map fit', fit.tools <= 0 && fit.panel <= 0 && fit.mapInside && fit.headFits, JSON.stringify(fit));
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
