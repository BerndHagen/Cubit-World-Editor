// Bedrock worlds in the built app, shown and not edited: the library names
// them Bedrock and leaves out what Cubit does not do for them (World data,
// players, backups); Check world reads them byte for byte; the 3D view draws
// them with the Java game files their blocks are read as, with only the tools
// that look and measure, and the editing keys do nothing. A Java world beside
// them keeps everything.
//
//   CUBIT_UI_SAVES=<folder with "BuildMuseum"> node scripts/bedrock-check.mjs
//
// The Bedrock world is the corpus's (corpus/bedrock/worlds/1.26.70, made by
// the Bedrock Dedicated Server; its chunks lie around x 0 to 800, z 0 to 300).
// CUBIT_BEDROCK_OUT keeps the screenshots (else the temp folder).
import { cpSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, resize, stepDone } from './harness.mjs';

const source = process.env.CUBIT_UI_SAVES;
if (!source) throw new Error('Set CUBIT_UI_SAVES to a folder with the world BuildMuseum');
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const out = process.env.CUBIT_BEDROCK_OUT ?? os.tmpdir();

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
  stepDone(name);
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-bedrock-'));
cpSync(path.join(corpus, 'bedrock', 'worlds', '1.26.70'), path.join(saves, 'Bedrock world'), { recursive: true });
cpSync(path.join(source, 'BuildMuseum'), path.join(saves, 'BuildMuseum'), { recursive: true });
rmSync(path.join(saves, 'BuildMuseum', 'session.lock'), { force: true });

/** How many colours a screenshot of the view has, and the share of the commonest: judged in the page. */
const colours = (page, png) =>
  page.evaluate(async (b64) => {
    const img = new Image();
    img.src = `data:image/png;base64,${b64}`;
    await img.decode();
    const c = new OffscreenCanvas(img.width, img.height);
    const ctx = c.getContext('2d');
    ctx.drawImage(img, 0, 0);
    const d = ctx.getImageData(0, 0, img.width, img.height).data;
    const counts = new Map();
    for (let i = 0; i < d.length; i += 4) {
      const k = (d[i] << 16) | (d[i + 1] << 8) | d[i + 2];
      counts.set(k, (counts.get(k) ?? 0) + 1);
    }
    return { distinct: counts.size, dominant: Math.max(...counts.values()) / (img.width * img.height) };
  }, png.toString('base64'));

const harness = await launchApp({ saves, stallSeconds: 240 });
try {
  const { page, consoleErrors } = harness;
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1600, 900);
  await page.waitForSelector('[data-world]', { timeout: 60000 });

  // ----- The library.
  const card = page.locator('.world-card', { hasText: 'Bedrock 1.26.70' });
  check('The library lists the Bedrock world and names it Bedrock', (await card.count()) === 1, await card.first().innerText().then((t) => t.replace(/\s+/g, ' ')).catch(() => 'no card'));
  await page.locator('[data-world$="Bedrock world"]').first().click();
  const details = page.locator('.details');
  await details.locator('h2').waitFor();
  const facts = (await details.innerText()).replace(/\s+/g, ' ');
  check('The inspector says Bedrock Edition, the Java version its blocks are drawn as, and where its chunks are', /Bedrock Edition 1\.26\.70/.test(facts) && /Blocks drawn as Java \d/.test(facts) && /in the world's database/.test(facts), facts.slice(0, 160));
  const absent = await Promise.all([details.getByRole('button', { name: 'World data' }).count(), details.locator('.details-section', { hasText: 'Players' }).count(), details.getByText('Back up now').count()]);
  check('World data, players and backups are left out for Bedrock', absent.every((n) => n === 0), absent.join(', '));
  // Its picture: from the spawn where the game made its chunk, else over the land it made.
  const picture = await page
    .waitForFunction(
      () => {
        const img = [...document.querySelectorAll('.world-card')].find((c) => c.textContent?.includes('Bedrock 1.26.70'))?.querySelector('.world-card-picture > img');
        return img && img.complete && img.naturalWidth > 0 ? img.src : null;
      },
      null,
      { timeout: 120000 },
    )
    .then((h) => h.jsonValue())
    .catch(() => null);
  const pictureColours = picture
    ? await page.evaluate(async (src) => {
        const img = new Image();
        img.src = src;
        await img.decode();
        const c = new OffscreenCanvas(img.width, img.height);
        const ctx = c.getContext('2d');
        ctx.drawImage(img, 0, 0);
        const d = ctx.getImageData(0, 0, img.width, img.height).data;
        const seen = new Set();
        for (let i = 0; i < d.length; i += 4) seen.add((d[i] << 16) | (d[i + 1] << 8) | d[i + 2]);
        return seen.size;
      }, picture)
    : 0;
  check('The library pictures the Bedrock world with its land', pictureColours > 1000, `${pictureColours} colours`);
  await page.screenshot({ path: path.join(out, 'bedrock-library.png') });

  await details.getByRole('button', { name: 'Check world' }).click();
  const verdict = details.locator('.check-verdict');
  await verdict.waitFor({ timeout: 120000 });
  const verdictText = (await verdict.innerText()).replace(/\s+/g, ' ');
  const kinds = await details.locator('.check-tallies tbody th').allInnerTexts();
  const columns = await details.locator('.check-tallies thead th').allInnerTexts();
  check(
    "Check world reads every record of the Bedrock world back byte for byte, counted as records",
    (await verdict.getAttribute('class'))?.includes('passed') && /records of the world's database checked\. Every one comes back exactly/.test(verdictText) && kinds.includes('Sub-chunks') && !kinds.some((k) => /second layer/.test(k)) && columns.join() === 'Kind,Records',
    `${verdictText}; ${kinds.join(', ')}`,
  );

  // ----- The view.
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /faces/.test(document.querySelector('.world-view-status')?.textContent ?? '') || !!document.querySelector('.world-view-overlay.error'), null, { timeout: 180000 });
  const header = (await page.locator('.world-view-edit-state').innerText()).trim();
  check('The header says Bedrock and view only, without Save or Discard', /Bedrock 1\.26\.70, view only/.test(header) && (await page.getByRole('button', { name: 'Save', exact: true }).count()) === 0 && (await page.getByRole('button', { name: 'Discard', exact: true }).count()) === 0, header);
  const tools = await page.locator('.world-view-tools button').evaluateAll((b) => b.map((x) => x.getAttribute('aria-label') ?? x.textContent?.trim()));
  check('Only the tools that look and measure are offered', tools.join('|') === 'Look|Ruler|Chunk grid|Map|Cut away', tools.join(', '));
  check('No block inspector or hotbar', (await page.locator('.edit-panel, .hotbar').count()) === 0);

  // Into the land the server made, then wait for it to be drawn.
  await page.getByText('Places', { exact: true }).click();
  await page.getByRole('textbox', { name: 'Go to X' }).fill('300');
  await page.getByRole('textbox', { name: 'Go to Y' }).fill('110');
  await page.getByRole('textbox', { name: 'Go to Z' }).fill('100');
  await page.getByRole('textbox', { name: 'Go to Z' }).press('Enter');
  let drawn = '';
  for (let i = 0; i < 60; i++) {
    await page.waitForTimeout(1000);
    const status = (await page.locator('.world-view-status').innerText()).replace(/\s+/g, ' ');
    const m = /(\d+) of (\d+) columns drawn/.exec(status);
    drawn = m?.[0] ?? status;
    if (i > 5 && m && Number(m[1]) > 100) break;
  }
  const pixels = await colours(page, await page.locator('.world-view-canvas').screenshot());
  check('The Bedrock land is drawn with the game textures', pixels.distinct > 2000 && pixels.dominant < 0.6, `${drawn}; ${pixels.distinct} colours, the commonest ${(pixels.dominant * 100).toFixed(0)}%`);
  const places = (await page.locator('.places-facts').innerText()).replace(/\s+/g, ' ');
  check('Places says where the chunk is stored, without a region file', /In the world's database, \d+ sub-chunks/.test(places) && !/\.mca/.test(places), places);
  const status = await page.locator('.world-view-status').innerText();
  check('The status line names no region file', !/\.mca/.test(status));
  await page.screenshot({ path: path.join(out, 'bedrock-view.png') });

  // Editing keys do nothing; the ruler and the map work.
  await page.locator('.world-view-canvas').focus();
  for (const key of ['b', 'Shift+F', 'p', 'Control+z', 'Control+Enter']) await page.keyboard.press(key);
  check('Editing keys do nothing', (await page.locator('.world-view-tools [aria-pressed="true"]').evaluateAll((b) => b.map((x) => x.getAttribute('aria-label')))).join() === 'Look');
  await page.keyboard.press('i');
  check('I chooses the ruler, and its inspector shows', (await page.locator('.world-view-tools [aria-pressed="true"]').getAttribute('aria-label')) === 'Ruler' && (await page.locator('.edit-panel').count()) === 1);
  await page.keyboard.press('Shift+M');
  check('Shift+M opens the map', (await page.locator('.world-map').count()) === 1);
  await page.keyboard.press('Shift+M');

  // ----- A Java world keeps everything.
  await page.getByRole('button', { name: 'Library' }).first().click();
  await page.locator('[data-world$="BuildMuseum"]').first().click();
  const javaDetails = (await page.locator('.details').innerText()).replace(/\s+/g, ' ');
  check('A Java world keeps World data, players and backups', /Java Edition/.test(javaDetails) && (await page.locator('.details').getByRole('button', { name: 'World data' }).count()) === 1 && /Backups/.test(javaDetails));
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await page.waitForFunction(() => /unsaved change/.test(document.querySelector('.world-view-edit-state')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
  const javaTools = await page.locator('.world-view-tools button').count();
  check('Its view has the editing tools and Save', javaTools > 20 && (await page.getByRole('button', { name: 'Save', exact: true }).count()) === 1, `${javaTools} tools`);

  check('No errors in the page', consoleErrors.length === 0, consoleErrors.slice(0, 2).join(' | '));
} finally {
  await harness.close();
  rmSync(saves, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exitCode = failed ? 1 : 0;
