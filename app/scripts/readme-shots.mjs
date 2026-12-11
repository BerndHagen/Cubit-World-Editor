// Takes the README's screenshots from the built app, on copies of worlds:
// the library, the 3D view, a fill staged, the world data page
// and a player's inventory. Nothing is saved into the worlds.
//
//   CUBIT_SAVES=<folder with BuildMuseum, New World (a host with items) and 26.3> node scripts/readme-shots.mjs [output folder]
//
// The output folder defaults to the repository's images/ folder.
import { cpSync, mkdirSync, mkdtempSync, readdirSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize } from './harness.mjs';

const source = process.env.CUBIT_SAVES;
if (!source) throw new Error('Set CUBIT_SAVES to a folder with copies of worlds');
const out = path.resolve(process.argv[2] ?? path.join(repoDir, 'images'));
mkdirSync(out, { recursive: true });
const WIDTH = 1600;
const HEIGHT = 900;

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-shots-'));
for (const w of readdirSync(source, { withFileTypes: true }).filter((d) => d.isDirectory())) {
  cpSync(path.join(source, w.name), path.join(saves, w.name), { recursive: true });
  rmSync(path.join(saves, w.name, 'session.lock'), { force: true });
}

const harness = await launchApp({ saves, stallSeconds: 240 });
try {
  const { page } = harness;
  const shot = async (name) => {
    await page.mouse.move(WIDTH - 2, HEIGHT - 2);
    await page.waitForTimeout(400);
    await page.screenshot({ path: path.join(out, `cubit-${name}.png`) });
    console.log(`cubit-${name}.png`);
  };
  const press = async (key) => {
    await page.evaluate(() => (document.activeElement instanceof HTMLElement ? document.activeElement.blur() : undefined));
    await page.keyboard.press(key);
  };

  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, WIDTH, HEIGHT);
  await page.waitForSelector('[data-world]', { timeout: 60000 });
  // The world pictures are drawn after the scan: wait until each card has one.
  await page.waitForFunction(() => [...document.querySelectorAll('.world-card img, .world-card canvas')].length >= 3, null, { timeout: 120000 }).catch(() => {});
  await page.locator('[data-world$="BuildMuseum"]').first().click();
  await page.waitForTimeout(2500);
  await shot('library');

  // ----- The 3D view of BuildMuseum, filled in.
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await page.waitForTimeout(8000);
  await shot('view');

  // ----- A box selected and a fill previewed, with the palette open.
  await press('b');
  const canvas = await page.locator('.world-view-canvas').boundingBox();
  for (const [fx, fy] of [[0.44, 0.62], [0.56, 0.7]]) {
    await page.mouse.move(canvas.x + canvas.width * fx, canvas.y + canvas.height * fy);
    await page.waitForFunction(() => !!document.querySelector('.world-view-hover'), null, { timeout: 5000 }).catch(() => {});
    await page.mouse.click(canvas.x + canvas.width * fx, canvas.y + canvas.height * fy);
  }
  // Raised into a box of 7 layers, so the preview stands above the floor.
  const toY = page.getByRole('textbox', { name: 'To Y', exact: true });
  await toY.fill(String(Number(await toY.inputValue()) + 6));
  await toY.press('Enter');
  await press('Shift+F');
  await page.getByRole('textbox', { name: 'Search blocks' }).fill('glass');
  await page.getByRole('option', { name: 'light_blue_stained_glass', exact: true }).click().catch(() => page.getByRole('option', { name: 'glass', exact: true }).click());
  await page.getByRole('textbox', { name: 'Search blocks' }).fill('');
  await page.getByRole('button', { name: 'Preview' }).click();
  await page.waitForFunction(() => /Would change/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
  // Applied, so the glass stands in the view and the history lists it: staged only, never saved.
  await press('Control+Enter');
  await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 });
  await page.waitForTimeout(2500);
  await shot('fill');
  await press('Escape');

  // ----- World data: settings and game rules.
  await page.getByRole('button', { name: /^World data/ }).first().click();
  const data = page.locator('.world-data:not([hidden])');
  await data.locator('.world-data-card').first().waitFor({ timeout: 20000 });
  await page.waitForTimeout(800);
  await shot('world-data');
  await data.locator('.world-data-link', { hasText: 'Game rules' }).click();
  await page.waitForTimeout(800);
  await shot('game-rules');

  // ----- A player's inventory, from the library.
  await data.locator('.world-data-back').click();
  await page.waitForTimeout(500);
  const library = page.getByRole('button', { name: 'Library' });
  if (await library.count()) await library.first().click();
  await page.locator('[data-world$="New World"]').first().click();
  await page.getByRole('button', { name: 'World data', exact: true }).click();
  await data.locator('.world-data-link', { hasText: 'Host player' }).click();
  await data.locator('.world-data-slot .block-icon').first().waitFor({ timeout: 60000 }).catch(() => {});
  await data.getByRole('button', { name: /^Hotbar slot 5:/ }).click();
  await page.waitForTimeout(1500);
  await shot('player');
} finally {
  await harness.close();
  rmSync(saves, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
