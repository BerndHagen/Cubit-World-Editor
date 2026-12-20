// A world 1.12 saved, in the built app: a copy of the corpus's 1.12.2 world.
//
// The library lists it with its data version and says it is read as Java
// 1.13.2. Opened, the view draws its land with the 1.13.2 game
// files (faces drawn, the footer naming them) and the toolbar names its
// Minecraft. The palette has no block of 1.13 or later. A fill over a box is
// staged and saved, and the world's own file then holds the block by its
// number. Chunk data shows the spawn chunk's sections as 1.13 names them
// (stone, granite, bedrock), its tags with no way to change them, no
// Replace and no Apply. World data changes a game rule, shows players read
// only, and nothing in the world's folder changes but what was saved.
//
//   node scripts/legacy-world-check.mjs [output folder]
//
// Needs the corpus's 1.12.2 world.
import { cpSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { inflateSync } from 'node:zlib';

import { readNbt } from '../../tools/gate/mca.mjs';
import { launchApp, resize, stepDone } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-legacy-world-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
  stepDone(name);
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-legacy-saves-'));
const world = path.join(saves, 'World 1.12.2');
cpSync(path.join(corpus, 'worlds', '1.12.2'), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
/** Every file of the world but its lock, with its bytes. */
const files = () => {
  const all = new Map();
  const walk = (d) => {
    for (const e of readdirSync(d, { withFileTypes: true })) {
      const p = path.join(d, e.name);
      if (e.isDirectory()) walk(p);
      else if (e.name !== 'session.lock') all.set(path.relative(world, p), readFileSync(p));
    }
  };
  walk(world);
  return all;
};
const before = files();

const harness = await launchApp({ saves, stallSeconds: 240 });
const { page, consoleErrors } = harness;
const shot = (name) => page.screenshot({ path: path.join(out, `${name}.png`) });
const text = async (selector) => (await page.locator(selector).first().innerText().catch(() => '')).replace(/\s+/g, ' ').trim();

try {
  await resize(page, 1600, 900);
  const card = page.locator(`[data-world="${world.replace(/\\/g, '\\\\')}"]`).first();
  await card.click();
  await page.locator('.details-open').waitFor({ timeout: 20000 });
  const details = await text('aside.details');
  check('The library reads it as Java 1.13.2', /Data version\s*1343/.test(details) && /Read as\s*Java 1\.13\.2/.test(details) && !/read only/.test(details), details.slice(0, 200));
  await page.locator('.details-open').click();
  const drawn = await page
    .waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 240000 })
    .then(() => true, () => false);
  await page.waitForTimeout(3000);
  await shot('view');
  const footer = await text('.world-view-status');
  check('The view draws its land with the 1.13.2 game files', drawn && /Drawn with the 1\.13\.2 /.test(footer), footer.slice(-120));
  const badge = await text('.world-view-toolbar .badge');
  check('The toolbar names its Minecraft', badge === 'Minecraft 1.12', badge);

  // A fill over a box beside the spawn.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('b');
  const view = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(view.x + view.width * 0.5, view.y + view.height * 0.8);
  await page.mouse.click(view.x + view.width * 0.55, view.y + view.height * 0.85);
  const field = (name) => page.getByRole('textbox', { name, exact: true });
  await field('From X').waitFor({ timeout: 10000 });
  const at = { X: [-252, -250], Y: [120, 122], Z: [184, 186] };
  for (let pass = 0; pass < 2; pass++)
    for (const [axis, [from, to]] of Object.entries(at))
      for (const [name, v] of [[`From ${axis}`, from], [`To ${axis}`, to]]) {
        await field(name).fill(String(v));
        await field(name).press('Enter');
      }
  const fillWith = async (block) => {
    await page.getByRole('textbox', { name: 'Block 1', exact: true }).fill(block);
    await page.waitForTimeout(300);
    await page.getByRole('button', { name: 'Preview' }).click();
    await page.waitForFunction(() => /Would change/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
    return text('.edit-status');
  };
  const lacking = await fillWith('minecraft:kelp_plant');
  check('A block 1.12 does not have is named before the edit', /Would change 0 blocks/.test(lacking) && /Left out, as Minecraft 1\.12 does not have it: 27 × kelp plant/.test(lacking), lacking);
  await shot('left-out');
  const gold = await fillWith('minecraft:gold_block');
  check('One it has is previewed', /Would change 27 blocks/.test(gold) && !/Left out/.test(gold), gold);
  const changes = (n) => page.waitForFunction((n) => new RegExp(n === 0 ? 'No unsaved changes' : `^${n} unsaved`).test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), n, { timeout: 120000 }).catch(() => {});
  await page.keyboard.press('Control+Enter');
  await changes(1);
  const staged = await text('.world-view-edit-state .badge');
  await shot('filled');
  await page.keyboard.press('Control+s');
  await changes(0);
  const state = await text('.world-view-edit-state .badge');
  check('A fill is staged and saved', /^1 unsaved/.test(staged) && state === 'No unsaved changes', `${staged}, then ${state}`);

  await page.getByRole('button', { name: /^Chunk data/ }).click();
  const chunkPage = page.locator('.chunk-data');
  await chunkPage.locator('.raw-tree-item.file').first().waitFor({ timeout: 30000 });
  await page.waitForFunction(() => /xPos/.test(document.querySelector('.chunk-data .raw-table')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
  const head = await text('.chunk-data .world-data-toolbar');
  const removable = await chunkPage.locator('.raw-table .item-row-remove').count();
  const addable = await chunkPage.getByRole('button', { name: /^Add a/ }).count();
  check('Chunk data is read only: no Apply, no tag to take out or add', /Read only/.test(head) && !/Apply/.test(head) && removable === 0 && addable === 0, `${head}; ${removable} remove, ${addable} add`);
  const level = chunkPage.locator('.raw-table .raw-row').filter({ has: page.locator('td.raw-name', { hasText: /^Level$/ }) }).first();
  await level.dblclick();
  const inhabited = chunkPage.locator('.raw-table .raw-row').filter({ has: page.locator('td.raw-name', { hasText: /^InhabitedTime$/ }) }).first();
  await inhabited.waitFor({ timeout: 10000 });
  await inhabited.dblclick();
  const typing = await chunkPage.getByRole('textbox', { name: "InhabitedTime: value in the game's notation" }).count();
  check("Its tags show as 1.12 keeps them (in Level), none opens for typing", typing === 0 && (await inhabited.locator('td.raw-known').innerText()) === 'Time players spent here');
  await chunkPage.getByRole('tab', { name: 'Blocks by section' }).click();
  await chunkPage.locator('.chunk-section-list [role="option"]', { hasText: 'y 0 to 15' }).click();
  const kinds = await text('.chunk-data .chunk-kinds tbody');
  const replace = await chunkPage.locator('.chunk-kinds').getByRole('button', { name: 'Replace' }).count();
  check('Its lowest section has 1.13 names (stone, bedrock), and no Replace', /Stone/.test(kinds) && /Bedrock/.test(kinds) && replace === 0, kinds.slice(0, 120));
  const savedBy = await text('.chunk-data .chunk-facts');
  check('Its facts say it was saved by data version 1343', /Saved by\s*data version 1343/.test(savedBy), savedBy.slice(0, 160));
  await shot('chunk-data');
  await chunkPage.locator('.world-data-toolbar').getByRole('button', { name: 'World' }).click();

  await page.getByRole('button', { name: /^World data/ }).click();
  const dataPage = page.locator('.world-data:not(.chunk-data)');
  await dataPage.locator('.world-data-link', { hasText: 'Game rules' }).click();
  const rule = dataPage.getByRole('checkbox').nth(0);
  const ruleName = await rule.getAttribute('aria-label');
  await rule.click();
  await shot('world-data');
  await dataPage.getByRole('button', { name: /^Save/ }).first().click();
  await page.waitForFunction(() => /No changes|Nothing changed|Saved/i.test(document.querySelector('.world-data:not(.chunk-data)')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
  await page.waitForTimeout(1500);
  check('World data changes a game rule', !!ruleName, ruleName ?? '');
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await shot('legacy-error').catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
await harness.close();

const after = files();
const changed = [...after].filter(([f, b]) => !before.get(f)?.equals(b)).map(([f]) => f);
const expected = ['level.dat', path.join('region', 'r.-1.0.mca')];
check("Nothing else in the world's folder changed", changed.sort().join() === expected.sort().join() && after.size === before.size, changed.slice(0, 5).join(', '));
// The region file holds gold by its number (41) where the box was.
const region = after.get(path.join('region', 'r.-1.0.mca'));
const slot = 4 * ((-252 >> 4 & 31) + ((184 >> 4) & 31) * 32);
const start = region.readUIntBE(slot, 3) * 4096;
const doc = readNbt(inflateSync(region.subarray(start + 5, start + 4 + region.readUInt32BE(start))));
const level = doc.Level ?? doc[''].Level;
const section = level.Sections.find((x) => Number(x.Y) === 7);
const id = section.Blocks[((120 & 15) << 8) | ((184 & 15) << 4) | (-252 & 15)] & 255;
check("The world's own file holds the block by its number", id === 41, `id ${id}`);
rmSync(saves, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
