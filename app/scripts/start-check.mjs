// Drives the library's start page in the built app: the worlds as pictures
// of themselves from their spawn, kept on disk; edits staged in Cubit shown
// on the world and in the inspector, and discarded from there; the folders
// as tabs; the grid by keyboard; the smallest window; and the first run
// with no worlds.
//
//   CUBIT_SAVES=<folder with world copies> node scripts/start-check.mjs
//
// Needs the release command line: cargo build --release -p cubit-cli
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize } from './harness.mjs';

const saves = process.env.CUBIT_SAVES;
if (!saves) throw new Error('Set CUBIT_SAVES to a folder with copies of worlds');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const out = path.join(os.tmpdir(), 'cubit-start-check');
mkdirSync(out, { recursive: true });

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

/** Each card's picture judged in the page: its size and how many colours it has. */
const judgePictures = (page) =>
  page.evaluate(async () =>
    Promise.all(
      [...document.querySelectorAll('.world-card')].map(async (card) => {
        const img = card.querySelector('.world-card-picture > img');
        const name = card.querySelector('.world-card-name')?.textContent ?? '';
        if (!img) return { name, drawn: false };
        await img.decode();
        const c = new OffscreenCanvas(img.naturalWidth, img.naturalHeight);
        const ctx = c.getContext('2d');
        ctx.drawImage(img, 0, 0);
        const { data } = ctx.getImageData(0, 0, c.width, c.height);
        const colours = new Set();
        for (let i = 0; i < data.length; i += 4 * 7) colours.add((data[i] >> 3) * 1024 + (data[i + 1] >> 3) * 32 + (data[i + 2] >> 3));
        return { name, drawn: true, width: img.naturalWidth, height: img.naturalHeight, colours: colours.size };
      }),
    ),
  );

const copy = mkdtempSync(path.join(os.tmpdir(), 'cubit-start-saves-'));
cpSync(saves, copy, { recursive: true });
for (const w of readdirSync(copy)) rmSync(path.join(copy, w, 'session.lock'), { force: true });
const newWorld = path.join(copy, 'New World');

let harness = await launchApp({ saves: copy });
try {
  const { page, consoleErrors, userData, stages } = harness;
  // An edit staged in Cubit and not saved, in the app's own stage folder.
  const staged = spawnSync(cubit, ['stage', newWorld, 'fill', '0', '70', '0', '3', '72', '3', 'oak_log'], { encoding: 'utf8', env: { ...process.env, CUBIT_STAGES: stages } });
  check('A fill is staged for New World', staged.status === 0, staged.stdout.trim() || staged.stderr.trim());
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.keyboard.press('F5');
  await page.waitForTimeout(500);

  check('The worlds show as pictures by default', await page.locator('.world-grid').isVisible());
  const cards = await page.locator('.world-card').count();
  check('Every world has a card, and the grid ends with Add a world', cards === 4 && (await page.locator('.world-add-tile').isVisible()), `${cards} cards`);

  const started = Date.now();
  await page.waitForFunction(() => [...document.querySelectorAll('.world-card')].every((c) => c.querySelector('.world-card-picture > img')), null, { timeout: 180000 }).catch(() => {});
  const firstTime = Date.now() - started;
  const judged = await judgePictures(page);
  check('Each world gets a picture of itself from its spawn', judged.every((j) => j.drawn), `${judged.filter((j) => j.drawn).length} of ${judged.length} in ${firstTime} ms`);
  check('The pictures show the worlds, not one colour', judged.every((j) => j.colours > 300), judged.map((j) => `${j.name} ${j.colours}`).join(', '));
  check('Pictures are 640 x 400', judged.every((j) => j.width === 640 && j.height === 400));
  const kept = () => (existsSync(path.join(userData, 'world-pictures')) ? readdirSync(path.join(userData, 'world-pictures')).filter((f) => f.endsWith('.png')).length : 0);
  check('The pictures are kept for the next time', kept() === 4, `${kept()} kept`);
  await page.screenshot({ path: path.join(out, '1-grid.png') });

  // Edits not saved: on the card, and in the inspector with what they are.
  const card = page.locator('.world-card', { has: page.locator('.world-card-name', { hasText: /^New World$/ }) });
  check('The world with unsaved edits says so on its card', /1 not saved/.test(await card.locator('.world-card-badges').innerText()));
  await card.click();
  const panel = page.locator('.details-staged');
  await panel.waitFor({ timeout: 5000 }).catch(() => {});
  const said = (await panel.innerText().catch(() => '')).replace(/\s+/g, ' ');
  check('The inspector names the change and offers to go on or discard', /1 change not saved yet/.test(said) && /Fill oak_log/.test(said) && /Continue editing/.test(said) && /Discard/.test(said), said);
  check('The inspector shows the world turning, with its name', (await page.locator('.details-name h2').innerText()) === 'New World' && (await page.locator('.details-preview .world-preview').count()) === 1);
  await page.screenshot({ path: path.join(out, '2-staged.png') });
  await panel.getByRole('button', { name: 'Discard' }).click();
  const dialog = page.getByRole('alertdialog');
  check('Discard asks first', /Discard the unsaved changes in New World\?/.test(await dialog.innerText().catch(() => '')));
  await dialog.getByRole('button', { name: 'Discard' }).click();
  await page.waitForFunction(() => /discarded/.test(document.querySelector('.app-note')?.textContent ?? ''), null, { timeout: 10000 }).catch(() => {});
  check('It says the changes are gone and the badge goes', /are discarded/.test(await page.locator('.app-note').innerText().catch(() => '')) && (await card.locator('.badge', { hasText: 'not saved' }).count()) === 0 && (await panel.count()) === 0);
  const history = spawnSync(cubit, ['stage', newWorld, 'history'], { encoding: 'utf8', env: { ...process.env, CUBIT_STAGES: stages } });
  check('The stage is empty on disk', /Nothing staged/.test(history.stdout), history.stdout.trim());

  // A second time: the pictures come from what was kept, nothing drawn again.
  await page.keyboard.press('F5');
  const again = Date.now();
  await page.waitForFunction(() => [...document.querySelectorAll('.world-card')].every((c) => c.querySelector('.world-card-picture > img')), null, { timeout: 30000 }).catch(() => {});
  check('A reload keeps the pictures; none is drawn again', kept() === 4 && Date.now() - again < 1500, `${Date.now() - again} ms`);
  // The next start asks the main process, which answers from disk.
  const fromDisk = await page.evaluate(async (folders) => (await Promise.all(folders.map((f) => window.cubit.world.picture(f)))).map((r) => ('picture' in r ? 'kept' : Object.keys(r)[0])), await page.locator('[data-world]').evaluateAll((els) => els.map((e) => e.getAttribute('data-world'))));
  check('Each world\'s picture is served from disk the next time', fromDisk.every((r) => r === 'kept'), fromDisk.join(', '));

  // The grid by keyboard.
  const selectedName = () => page.locator('.world-card[aria-selected="true"] .world-card-name').innerText();
  const names = await page.locator('.world-card-name').allInnerTexts();
  await page.locator('.world-grid').focus();
  await page.keyboard.press('Home');
  check('Home selects the first world', (await selectedName()) === names[0]);
  await page.keyboard.press('ArrowRight');
  check('An arrow key selects the next', (await selectedName()) === names[1], await selectedName());
  check('The inspector follows the selection', (await page.locator('.details-name h2').innerText()) === names[1]);
  await page.keyboard.press('End');
  check('End selects the last', (await selectedName()) === names[names.length - 1]);

  // Folders as tabs; the order in words.
  check('All worlds is the tab shown, with its count', /All worlds\s*4/.test(await page.locator('.source-tab[aria-pressed="true"]').innerText()));
  await page.locator('.source-tab', { hasText: 'Minecraft saves' }).click();
  check('A folder tab shows its worlds', (await page.locator('.source-tab[aria-pressed="true"]').innerText()).includes('Minecraft saves') && (await page.locator('.world-card').count()) === 4);
  await page.locator('.app-sort select').selectOption({ label: 'Name, A to Z' });
  const sorted = await page.locator('.world-card-name').allInnerTexts();
  const expected = [...sorted].sort((a, b) => a.localeCompare(b, undefined, { numeric: true, sensitivity: 'base' }));
  check('The order list sorts the cards', sorted.join() === expected.join(), sorted.join(', '));

  // Enter opens the selected world; Library comes back to the grid.
  await page.locator('.world-grid').focus();
  await page.keyboard.press('Enter');
  const opened = await page.waitForSelector('.world-view-status', { timeout: 30000 }).then(() => true, () => false);
  check('Enter opens the selected world', opened);
  await page.getByRole('button', { name: 'Library', exact: true }).click();
  check('Library comes back to the pictures', await page.locator('.world-grid').waitFor({ timeout: 10000 }).then(() => true, () => false));

  // The smallest window: no overflow, folders on a row of their own, cards whole.
  await resize(page, 1080, 660);
  await page.waitForTimeout(400);
  const narrow = await page.evaluate(() => ({
    overflow: [...document.querySelectorAll('.app-main, .details, .world-grid, .app-toolbar')].filter((el) => el.scrollWidth > el.clientWidth + 1).map((el) => el.className),
    tabsCut: (() => {
      const t = document.querySelector('.source-tabs');
      return t ? t.scrollWidth > t.clientWidth + 1 : true;
    })(),
    cardsWhole: [...document.querySelectorAll('.world-card')].every((c) => {
      const pic = c.querySelector('.world-card-picture').getBoundingClientRect().height;
      return c.getBoundingClientRect().height > pic + 40;
    }),
  }));
  check('At the smallest window nothing overflows', narrow.overflow.length === 0, narrow.overflow.join(', '));
  check('The folder tabs fit on their own row', !narrow.tabsCut);
  check('Cards keep their names and facts', narrow.cardsWhole);
  await page.screenshot({ path: path.join(out, '3-smallest.png') });
  check('No console errors', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} finally {
  await harness.close();
  rmSync(copy, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}

// The first run: no worlds at all.
const empty = mkdtempSync(path.join(os.tmpdir(), 'cubit-start-empty-'));
harness = await launchApp({ saves: empty });
try {
  const { page, consoleErrors } = harness;
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  const welcome = (await page.locator('.welcome').innerText().catch(() => '')).replace(/\s+/g, ' ');
  check('Without worlds the page says how to bring one in', /Add your first world/.test(welcome) && /Drop a world folder anywhere on this window/.test(welcome), welcome.slice(0, 120));
  check('It names where it looked for the game\'s saves', welcome.includes(empty));
  check('It offers Browse, and the toolbar only Add world', (await page.getByRole('button', { name: 'Browse for a folder' }).isVisible()) && (await page.locator('.app-filter').count()) === 0 && (await page.locator('.app-toolbar .app-add').isVisible()));
  check('No inspector stands empty beside it', (await page.locator('.details').count()) === 0);
  await page.screenshot({ path: path.join(out, '4-first-run.png') });
  check('No console errors on the first run', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} finally {
  await harness.close();
  rmSync(empty, { recursive: true, force: true });
}

const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length} of ${results.length} passed. Screenshots in ${out}`);
process.exit(failed.length === 0 ? 0 : 1);
