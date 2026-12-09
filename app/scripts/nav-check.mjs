// Drives navigation in the built app on a fresh copy of a world: going to
// coordinates onto the ground, the camera's chunk facts, bookmarks (added,
// renamed, gone to, kept), the spawn, the chunk grid, the map (drawn, and a
// click on it going there) and the cut-away; and that the tool row and the
// Places tab fit the smallest window.
//
//   CUBIT_SAVES=<folder with world copies> node scripts/nav-check.mjs [world folder name] [output folder]
//
// The world (BuildMuseum by default) is copied first; nothing is written to it.
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { differingPixels, launchApp, resize } from './harness.mjs';

const saves = process.env.CUBIT_SAVES;
if (!saves) throw new Error('Set CUBIT_SAVES to a folder with copies of worlds');
const worldFolder = process.argv[2] ?? 'BuildMuseum';
const out = path.resolve(process.argv[3] ?? path.join(os.tmpdir(), 'cubit-nav-check'));
mkdirSync(out, { recursive: true });
const copy = mkdtempSync(path.join(os.tmpdir(), 'cubit-nav-saves-'));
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
  await page.locator('.world-body .world-row').first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await page.waitForFunction(() => document.querySelector('.world-view-canvas')?.dataset.pending === '0', null, { timeout: 180000, polling: 'raf' });
}

/** The camera's position as the status bar shows it (decimals in the system's format). */
async function cameraAt(page) {
  const text = await page.locator('.world-view-status span').first().innerText();
  return text.split(/\s+/).map((v) => Number(v.replace(',', '.')));
}
/** Waits until the status bar's camera satisfies `test`; returns it. */
async function cameraWhen(page, test, timeout = 5000) {
  const end = Date.now() + timeout;
  let at = await cameraAt(page);
  while (!test(at) && Date.now() < end) {
    await page.waitForTimeout(200);
    at = await cameraAt(page);
  }
  return at;
}
const near = (a, b, d = 0.6) => Math.abs(a - b) <= d;

const harness = await launchApp({ saves: copy });
try {
  const { page, consoleErrors } = harness;
  await openWorld(page);
  const blur = () => page.evaluate(() => (document.activeElement instanceof HTMLElement ? document.activeElement.blur() : undefined));
  const press = async (key) => {
    await blur();
    await page.keyboard.press(key);
  };
  const shot = async () => (await page.locator('.world-view-canvas').screenshot()).toString('base64');
  const offView = async () => {
    await page.mouse.move(5, 5);
    await page.waitForTimeout(400);
  };

  // Ctrl+G: the Places tab, the X field focused.
  await press('Control+g');
  await page.waitForTimeout(200);
  const focused = await page.evaluate(() => document.activeElement?.getAttribute('aria-label'));
  check('Ctrl+G opens Places with the X field focused', (await page.getByRole('tab', { name: 'Places' }).getAttribute('aria-selected')) === 'true' && focused === 'Go to X', String(focused));
  const start = await cameraAt(page);

  // Going to X and Z lands on the ground: eyes 1.62 above the column's top block.
  await page.getByLabel('Go to X', { exact: true }).fill('20');
  await page.getByLabel('Go to Z', { exact: true }).fill('-30');
  await page.getByLabel('Go to Z', { exact: true }).press('Enter');
  const landed = await cameraWhen(page, (c) => near(c[0], 20.5) && near(c[2], -29.5));
  check('Go to X Z puts the camera at the column centre', near(landed[0], 20.5) && near(landed[2], -29.5), landed.join(' '));
  const groundEyes = landed[1] - 1.62;
  check('...standing on the ground there', Number.isInteger(Math.round(groundEyes * 10) / 10) && near(groundEyes, Math.round(groundEyes), 0.15), `eyes at ${landed[1]}`);
  await page.waitForFunction(() => /Chunk\s*1 -2 in r\.0\.-1\.mca/.test(document.querySelector('[aria-label="Here"]')?.textContent ?? ''), null, { timeout: 5000 }).catch(() => {});
  const facts = (await page.locator('[aria-label="Here"]').innerText()).replace(/\s+/g, ' ');
  check('Here names the block, the chunk, its region file and what the file says', /Here 20 -?\d+ -30, facing \S+/.test(facts) && /Chunk 1 -2 in r\.0\.-1\.mca/.test(facts) && /Stored (full|\S+), [\d.,]+ (B|KB|kB)/.test(facts) && /Inhabited /.test(facts), facts);

  // A bookmark here, renamed; going away and back.
  await press('Control+d');
  const row = page.locator('.places-body .places-row').filter({ has: page.locator('input.places-name-input') }).first();
  await row.waitFor({ timeout: 3000 }).catch(() => {});
  check('Ctrl+D bookmarks the place as "Place 1"', (await row.locator('input').inputValue().catch(() => '')) === 'Place 1');
  await row.locator('input').fill('Gate');
  await row.locator('input').press('Enter');
  const stored = await page.evaluate(() => Object.entries(localStorage).filter(([k]) => k.startsWith('cubit.bookmarks:')).map(([, v]) => v).join(''));
  check('The renamed bookmark is kept for this world', /"name":"Gate"/.test(stored), stored.slice(0, 120));
  await page.getByLabel('Go to X', { exact: true }).fill('-40');
  await page.getByLabel('Go to Y', { exact: true }).fill('120');
  await page.getByLabel('Go to Z', { exact: true }).fill('40');
  await page.getByRole('button', { name: 'Go', exact: true }).click();
  const away = await cameraWhen(page, (c) => near(c[0], -39.5));
  check('Go to X Y Z uses the height typed', near(away[0], -39.5) && near(away[1], 120) && near(away[2], 40.5), away.join(' '));
  await page.getByRole('button', { name: 'Go to Gate' }).click();
  const back = await cameraWhen(page, (c) => near(c[0], 20.5));
  check('Going to the bookmark brings the camera back', near(back[0], landed[0]) && near(back[1], landed[1]) && near(back[2], landed[2]), back.join(' '));
  const spawnRow = page.getByRole('button', { name: 'Go to World spawn' });
  if (await spawnRow.count()) {
    await spawnRow.click();
    const atSpawn = await cameraWhen(page, (c) => !near(c[0], back[0]));
    check('Going to the spawn moves the camera there', !near(atSpawn[0], back[0]) || !near(atSpawn[2], back[2]), `${atSpawn.join(' ')} from ${start.join(' ')}`);
  }
  await page.screenshot({ path: path.join(out, '1-places.png') });

  // The chunk grid.
  await offView();
  const plain = await shot();
  await press('c');
  await offView();
  const withGrid = await shot();
  const gridDrawn = await differingPixels(page, plain, withGrid);
  check('C shows the chunk grid', (await page.getByRole('button', { name: 'Chunk grid' }).getAttribute('aria-pressed')) === 'true' && gridDrawn > 200, `${gridDrawn} pixels differ`);
  await page.screenshot({ path: path.join(out, '2-grid.png') });
  await press('c');

  // The map: drawn from the loaded land; a click right of centre goes east.
  await press('Shift+M');
  await page.waitForFunction(() => Number(document.querySelector('.world-map-canvas')?.dataset.columns ?? 0) > 0, null, { timeout: 5000 }).catch(() => {});
  const columns = Number(await page.locator('.world-map-canvas').getAttribute('data-columns').catch(() => '0'));
  await page.waitForTimeout(400);
  const mapPng = (await page.locator('.world-map-canvas').screenshot()).toString('base64');
  const colours = await page.evaluate(async (png) => {
    const img = new Image();
    img.src = `data:image/png;base64,${png}`;
    await img.decode();
    const c = new OffscreenCanvas(img.width, img.height);
    const g = c.getContext('2d');
    g.drawImage(img, 0, 0);
    const d = g.getImageData(0, 0, img.width, img.height).data;
    const seen = new Set();
    for (let i = 0; i < d.length; i += 16) seen.add((d[i] >> 3) * 1024 + (d[i + 1] >> 3) * 32 + (d[i + 2] >> 3));
    return seen.size;
  }, mapPng);
  check('Shift+M opens the map, drawn from the loaded land', columns > 0 && colours > 50, `${columns} columns, ${colours} colours`);
  await page.screenshot({ path: path.join(out, '3-map.png') });
  const before = await cameraAt(page);
  const map = await page.locator('.world-map-canvas').boundingBox();
  // A quarter of the map's width right of centre: 256 / 4 = 64 blocks east.
  await page.mouse.click(map.x + map.width * 0.75, map.y + map.height * 0.5);
  const clicked = await cameraWhen(page, (c) => c[0] > before[0] + 30);
  check('A click on the map goes there: right of centre is east', near(clicked[0], Math.floor(before[0] + 64) + 0.5, 1.5) && near(clicked[2], Math.floor(before[2]) + 0.5, 1.5), `${before.join(' ')} to ${clicked.join(' ')}`);
  await page.getByRole('button', { name: 'Zoom out' }).click();
  check('Zooming out shows more land', /512 blocks wide/.test(await page.locator('.world-map-scale').innerText()));
  await press('Shift+M');
  check('Shift+M closes the map', (await page.locator('.world-map').count()) === 0);

  // The cut-away at the camera's height.
  await page.getByLabel('Go to X', { exact: true }).fill(String(Math.floor(landed[0])));
  await page.getByLabel('Go to Y', { exact: true }).fill(String(Math.round(landed[1] + 25)));
  await page.getByLabel('Go to Z', { exact: true }).fill(String(Math.floor(landed[2])));
  await page.getByRole('button', { name: 'Go', exact: true }).click();
  await cameraWhen(page, (c) => near(c[1], Math.round(landed[1] + 25)));
  await offView();
  const uncut = await shot();
  await page.getByLabel('Cut height').fill(String(Math.round(groundEyes) - 4));
  await page.getByLabel('Cut height').press('Enter');
  await offView();
  const cutShot = await shot();
  const cutDrawn = await differingPixels(page, uncut, cutShot);
  check('Cutting away above a height changes the view', (await page.getByRole('button', { name: 'Cut away' }).getAttribute('aria-pressed')) === 'true' && cutDrawn > 1000, `${cutDrawn} pixels differ`);
  await page.screenshot({ path: path.join(out, '4-cut.png') });
  await press('x');
  await offView();
  const restored = await differingPixels(page, uncut, await shot());
  check('X turns the cut off again', restored < cutDrawn / 10, `${restored} pixels differ from before`);

  // In the Nether: the map looks under the bedrock roof, and a bookmark there is reached from the Overworld.
  const nether = page.getByRole('radio', { name: 'Nether' });
  if ((await nether.count()) && (await nether.getAttribute('aria-disabled')) !== 'true') {
    await nether.click();
    await page.waitForFunction(() => document.querySelector('.world-view-canvas')?.dataset.pending === '0' && /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000, polling: 'raf' });
    await press('Shift+M');
    await page.waitForTimeout(800);
    const scale = await page.locator('.world-map-scale').innerText();
    const netherMap = (await page.locator('.world-map-canvas').screenshot()).toString('base64');
    const netherColours = await page.evaluate(async (png) => {
      const img = new Image();
      img.src = `data:image/png;base64,${png}`;
      await img.decode();
      const c = new OffscreenCanvas(img.width, img.height);
      const g = c.getContext('2d');
      g.drawImage(img, 0, 0);
      const d = g.getImageData(0, 0, img.width, img.height).data;
      const seen = new Set();
      for (let i = 0; i < d.length; i += 16) seen.add((d[i] >> 3) * 1024 + (d[i + 1] >> 3) * 32 + (d[i + 2] >> 3));
      return seen.size;
    }, netherMap);
    await page.screenshot({ path: path.join(out, '6-nether-map.png') });
    check('The Nether map looks under the roof', /below Y 120/.test(scale) && netherColours > 30, `${scale}; ${netherColours} colours`);
    await press('Shift+M');
    // Somewhere the Nether view would not start by itself.
    await page.getByLabel('Go to X', { exact: true }).fill('37');
    await page.getByLabel('Go to Y', { exact: true }).fill('88');
    await page.getByLabel('Go to Z', { exact: true }).fill('-21');
    await page.getByRole('button', { name: 'Go', exact: true }).click();
    const inNether = await cameraWhen(page, (c) => near(c[0], 37.5));
    await press('Control+d');
    await page.getByRole('radio', { name: 'Overworld' }).click();
    await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
    const netherMark = page.locator('.places-body .places-row').filter({ hasText: 'Nether' }).last();
    await netherMark.getByRole('button', { name: /^Go to / }).click();
    await page.waitForFunction(() => document.querySelector('[role="radio"][aria-checked="true"]')?.textContent === 'Nether', null, { timeout: 30000 }).catch(() => {});
    const there = await cameraWhen(page, (c) => near(c[0], inNether[0], 0.2) && near(c[2], inNether[2], 0.2), 30000);
    check('A bookmark in the Nether, gone to from the Overworld, opens the Nether there', (await page.locator('[role="radio"][aria-checked="true"]').first().innerText()) !== 'Overworld' && near(there[0], inNether[0], 0.2) && near(there[1], inNether[1], 0.2), `${there.join(' ')}, bookmarked at ${inNether.join(' ')}`);
  }

  // The smallest window.
  await resize(page, 1080, 660);
  const fit = await page.evaluate(() => {
    const over = (sel) => {
      const el = document.querySelector(sel);
      return el ? el.scrollWidth - el.clientWidth : -1;
    };
    return { toolbar: over('.world-view-toolbar'), tools: over('.world-view-tools'), places: over('.places'), here: over('.places-goto') };
  });
  await press('Shift+M');
  await page.waitForTimeout(300);
  const mapFit = await page.evaluate(() => {
    const scale = document.querySelector('.world-map-scale');
    const map = document.querySelector('.world-map')?.getBoundingClientRect();
    const stage = document.querySelector('.world-view-stage')?.getBoundingClientRect();
    return { clipped: scale ? scale.scrollWidth - scale.clientWidth : -1, inside: !!map && !!stage && map.bottom <= stage.bottom && map.left >= stage.left };
  });
  await page.screenshot({ path: path.join(out, '5-minimum.png') });
  check('At 1080 x 660 the map fits in the view, its scale not cut off', mapFit.clipped <= 0 && mapFit.inside, JSON.stringify(mapFit));
  await press('Shift+M');
  check('At 1080 x 660 the tool row and the Places tab fit', Object.values(fit).every((v) => v <= 0), JSON.stringify(fit));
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
