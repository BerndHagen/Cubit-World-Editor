// A world 1.12 saved, in the built app: a copy of the corpus's 1.12.2 world.
//
// The library lists it with its data version and says it is read as Java
// 1.13.2, read only. Opened, the view draws its land with the 1.13.2 game
// files (faces drawn, the footer naming them) and the toolbar says it is
// read only. A fill over a box is refused with the reason, and nothing is
// staged. Chunk data shows the spawn chunk's sections as 1.13 names them
// (stone, granite, bedrock), its tags with no way to change them, no
// Replace and no Apply. World data is read only. Nothing in the world's
// folder changes.
//
//   node scripts/legacy-world-check.mjs [output folder]
//
// Needs the corpus's 1.12.2 world.
import { cpSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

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
  check('The library reads it as Java 1.13.2, read only', /Data version\s*1343/.test(details) && /Read as\s*Java 1\.13\.2, read only/.test(details), details.slice(0, 200));
  await page.locator('.details-open').click();
  const drawn = await page
    .waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 240000 })
    .then(() => true, () => false);
  await page.waitForTimeout(3000);
  await shot('view');
  const footer = await text('.world-view-status');
  check('The view draws its land with the 1.13.2 game files', drawn && /Drawn with the 1\.13\.2 /.test(footer), footer.slice(-120));
  const badge = await text('.world-view-toolbar .badge');
  check('The toolbar says it is read only', /1\.12\.2 read only/.test(badge), badge);

  // A fill over a box near the camera: refused, nothing staged.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('b');
  const view = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(view.x + view.width * 0.5, view.y + view.height * 0.8);
  await page.mouse.click(view.x + view.width * 0.55, view.y + view.height * 0.85);
  await page.getByRole('button', { name: /^Apply/ }).first().click();
  const refused = await page
    .waitForFunction(() => /does not change them yet/.test(document.querySelector('.edit-error')?.textContent ?? ''), null, { timeout: 30000 })
    .then(() => true, () => false);
  const staged = await text('.world-view-edit-state .badge');
  check('A fill is refused with the reason, and nothing is staged', refused && staged === 'No unsaved changes', `${await text('.edit-error')} / ${staged}`);
  await shot('refused');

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
  await page.waitForFunction(() => /Read only/.test(document.querySelector('.world-data:not(.chunk-data) .world-data-toolbar')?.textContent ?? ''), null, { timeout: 30000 }).catch(() => {});
  check('World data is read only', /Read only/.test(await text('.world-data:not(.chunk-data) .world-data-toolbar')));
  await shot('world-data');
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await shot('legacy-error').catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
await harness.close();

const after = files();
const changed = [...after].filter(([f, b]) => !before.get(f)?.equals(b)).map(([f]) => f);
check("Nothing in the world's folder changed", changed.length === 0 && after.size === before.size, changed.slice(0, 5).join(', '));
rmSync(saves, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
