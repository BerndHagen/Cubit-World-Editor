// Chunk data of Bedrock worlds in the built app: the corpus's world of
// 1.16.40 (tools/corpus/bedrock-old.mjs), chunk 0, 0, where the old server
// placed a chest.
//
// The page shows the chunk's block data, its mobs and items and the game's
// own records, told in plain words; the chest is named by a new tag, where
// it is stays, the records offer no change. Blocks by section: the
// bookshelf's section has glowstone for it. Apply makes one step; saved, the
// command line reads both from disk.
//
//   node scripts/bedrock-chunk-check.mjs [output folder]
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize, stepDone } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-bedrock-chunk-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const results = [];
const check = (name, ok, detail = '') => {
  results.push(ok);
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
  stepDone(name);
};
const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-bedrock-chunk-'));
const world = path.join(saves, 'World 1.16.40');
cpSync(path.join(corpus, 'bedrock', 'old-worlds', '1.16.40.02'), world, { recursive: true });

const harness = await launchApp({ saves, stallSeconds: 240 });
const { page, consoleErrors } = harness;
const shot = (name) => page.screenshot({ path: path.join(out, `${name}.png`) });
const chunkPage = page.locator('.chunk-data');
const badge = (re) => page.waitForFunction((src) => new RegExp(src).test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), re.source, { timeout: 120000 }).then(() => true, () => false);
const tagRow = (name) => chunkPage.locator('.raw-table .raw-row').filter({ has: page.locator('td.raw-name', { hasText: new RegExp(`^${name}$`) }) });
const treeItem = (label) => chunkPage.locator('.raw-tree-item', { hasText: label }).first();
const textOf = async (locator) => (await locator.innerText().catch(() => '')).replace(/\s+/g, ' ').trim();
try {
  await resize(page, 1600, 900);
  await page.locator(`[data-world="${world.replace(/\\/g, '\\\\')}"]`).first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 240000 });
  await page.getByRole('button', { name: /^Chunk data/ }).click();
  await chunkPage.locator('.raw-tree-item.file').first().waitFor({ timeout: 30000 });
  for (const [name, v] of [['Chunk X', 0], ['Chunk Z', 0]]) {
    const f = chunkPage.getByRole('textbox', { name, exact: true });
    await f.fill(String(v));
    await f.press('Enter');
  }
  await page.waitForFunction(() => document.querySelector('.chunk-data .chunk-data-title')?.textContent === 'Chunk 0, 0', null, { timeout: 20000 });
  await chunkPage.locator('.raw-tree-item.file').first().waitFor({ timeout: 30000 });
  const parts = (await chunkPage.locator('.raw-tree-item.file').allInnerTexts()).map((t) => t.replace(/\s+/g, ' ').trim());
  check("It shows the block data and the game's own records", parts.some((p) => /Block data/.test(p)) && parts.some((p) => /The game's own records/.test(p)), parts.join(' | '));
  const facts = await textOf(chunkPage.locator('.chunk-facts'));
  check('Its facts are those of a Bedrock chunk', /Chunk form 19/.test(facts) && !/Region file/.test(facts), facts);

  await treeItem('Block data').click();
  await tagRow('BlockEntities').first().dblclick();
  const rows = chunkPage.locator('.raw-table .raw-row');
  const chest = rows.filter({ hasText: /Chest at 8 200 12/ }).first();
  await chest.waitFor({ timeout: 10000 });
  check('A chest is told by its kind and place', true, await textOf(chest));
  await chest.dblclick();
  await tagRow('x').first().dblclick();
  check('Where it is stays', (await chunkPage.getByRole('textbox', { name: "x: value in the game's notation" }).count()) === 0);
  await shot('chest');
  await chunkPage.getByRole('button', { name: /^Add a/ }).first().click();
  await chunkPage.getByRole('textbox', { name: /name/i }).last().fill('CustomName');
  await chunkPage.getByRole('textbox', { name: /value/i }).last().fill('"Old chest"');
  await chunkPage.getByRole('textbox', { name: /value/i }).last().press('Enter');
  // The toolbar counts the change a frame after Enter.
  const waits = await chunkPage.locator('.world-data-toolbar', { hasText: /1 change waiting/ }).waitFor({ timeout: 5000 }).then(() => true, () => false);
  check('A new tag waits', waits, await textOf(chunkPage.locator('.world-data-toolbar')));

  await treeItem("The game's own records").click();
  await tagRow('Version').first().waitFor({ timeout: 10000 });
  await tagRow('Version').first().dblclick();
  const offered = (await chunkPage.locator('.raw-table .item-row-remove').count()) + (await chunkPage.locator('.raw-table input').count());
  check('The records offer no change', offered === 0, `${offered} offered; ${await textOf(tagRow('Version').first())}`);
  check('Nor to add to them', await chunkPage.getByRole('button', { name: 'Add a tag' }).isDisabled());
  await shot('records');

  await chunkPage.getByRole('tab', { name: 'Blocks by section' }).click();
  await chunkPage.locator('.chunk-section-list [role="option"]', { hasText: 'y 192 to 207' }).click();
  const shelf = chunkPage.locator('.chunk-kinds tr', { hasText: 'Bookshelf' }).first();
  await shelf.getByRole('button', { name: 'Replace' }).click();
  const search = chunkPage.locator('.palette-search').first();
  await search.fill('diamond_block');
  await chunkPage.locator('.palette-cell').first().click();
  await chunkPage.locator('.chunk-replace-head').getByRole('button', { name: 'Replace' }).click();
  await shot('replace');
  await chunkPage.getByRole('button', { name: 'Apply' }).click();
  await chunkPage.getByText('Applied as one step').waitFor({ timeout: 30000 });
  check('Apply makes one step', await badge(/^1 unsaved change/));
  await chunkPage.locator('.world-data-toolbar').getByRole('button', { name: 'World' }).click();
  await page.keyboard.press('Control+s');
  check('It saves', await badge(/No unsaved changes/));
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await shot('error').catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
await harness.close();
const cli = (...args) => spawnSync(cubit, args, { encoding: 'utf8' }).stdout;
const chest = cli('block-entities', world).split(/\r?\n/).find((l) => l.includes('8 200 12')) ?? '';
check('On disk the chest has its name', /CustomName: "Old chest"/.test(chest), chest.slice(0, 160));
const block = /Block\s+(\S+)/.exec(cli('block-at', world, '10', '200', '12'))?.[1];
check('And the bookshelf is a diamond block', block === 'minecraft:diamond_block', block);
rmSync(saves, { recursive: true, force: true });
console.log(`${results.filter(Boolean).length} of ${results.length} passed`);
process.exit(results.every(Boolean) ? 0 : 1);
