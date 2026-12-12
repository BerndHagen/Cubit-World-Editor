// Drives the schematic library in the built app. A game folder of the run's
// own holds a "schematics" folder, as Litematica keeps it, with the game's
// own village houses, an outpost and a shipwreck (1.21.11), the 1.16.5
// igloo, Litematica and Sponge files, desert houses one folder down, and
// one file Cubit refuses. The check opens a world, opens the library with
// Ctrl+O, and judges the pictures on their pixels: drawn, framed to fill
// the picture, kept for the next time. Then it searches, moves with the
// keys and pastes one.
//
//   CUBIT_SAVES=<folder with world copies> node scripts/library-check.mjs [world folder name]
//
// Needs the vanilla structures (tools/structures/fetch.mjs) and the
// Litematica and Sponge test files the same tool fetches.
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, symlinkSync, unlinkSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, resize } from './harness.mjs';

const saves = process.env.CUBIT_SAVES;
if (!saves) throw new Error('Set CUBIT_SAVES to a folder with copies of worlds');
const worldFolder = process.argv[2] ?? 'BuildMuseum';
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const vanilla = (version, ...parts) => path.join(corpus, 'structures', 'vanilla', version, 'data', 'minecraft', version === '1.16.5' ? 'structures' : 'structure', ...parts);

// The run's own game folder: the real versions (for the game files), its own schematics.
const game = mkdtempSync(path.join(os.tmpdir(), 'cubit-library-game-'));
const realGame = process.platform === 'win32' ? path.join(process.env.APPDATA ?? '', '.minecraft') : process.platform === 'darwin' ? path.join(os.homedir(), 'Library', 'Application Support', 'minecraft') : path.join(os.homedir(), '.minecraft');
const realVersions = path.join(realGame, 'versions');
if (existsSync(realVersions)) symlinkSync(realVersions, path.join(game, 'versions'), 'junction');
const schematics = path.join(game, 'schematics');
const desert = path.join(schematics, 'village', 'desert');
mkdirSync(desert, { recursive: true });
const put = (from, to = schematics, name = path.basename(from)) => {
  if (!existsSync(from)) throw new Error(`${from} is missing; run node tools/structures/fetch.mjs`);
  cpSync(from, path.join(to, name));
};
const houses = ['plains_armorer_house_1', 'plains_big_house_1', 'plains_butcher_shop_1', 'plains_cartographer_1', 'plains_fisher_cottage_1', 'plains_library_1', 'plains_masons_house_1', 'plains_medium_house_1'];
for (const h of houses) put(vanilla('1.21.11', 'village', 'plains', 'houses', `${h}.nbt`));
put(vanilla('1.21.11', 'pillager_outpost', 'watchtower.nbt'));
put(vanilla('1.21.11', 'shipwreck', 'rightsideup_backhalf.nbt'));
put(vanilla('1.16.5', 'igloo', 'top.nbt'), schematics, 'igloo_top.nbt');
for (const f of ['SimpleHouse.litematic', 'tree.litematic', 'tree-glass.litematic']) put(path.join(corpus, 'structures', 'litemapy', f));
put(path.join(corpus, 'structures', 'fawe', 'sponge2.schem'));
// Sponge version 1 without a palette length: Cubit refuses it, and says why.
put(path.join(corpus, 'structures', 'fawe', 'sponge1.schem'));
for (const h of ['desert_armorer_1', 'desert_butcher_shop_1', 'desert_cartographer_house_1']) put(vanilla('1.21.11', 'village', 'desert', 'houses', `${h}.nbt`), desert);
const fileCount = houses.length + 2 + 1 + 3 + 2 + 3;

const copy = mkdtempSync(path.join(os.tmpdir(), 'cubit-library-saves-'));
cpSync(path.join(saves, worldFolder), path.join(copy, worldFolder), { recursive: true });
rmSync(path.join(copy, worldFolder, 'session.lock'), { force: true });

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

/** A card's picture judged in the page: how much differs from the ground, and the box of what does. */
const judge = (page, name) =>
  page.evaluate(async (name) => {
    const card = [...document.querySelectorAll('.structure-card')].find((c) => c.querySelector('.structure-name')?.textContent === name);
    const img = card?.querySelector('img');
    if (!img) return null;
    await img.decode();
    const c = new OffscreenCanvas(img.naturalWidth, img.naturalHeight);
    const ctx = c.getContext('2d');
    ctx.drawImage(img, 0, 0);
    const { data, width, height } = ctx.getImageData(0, 0, c.width, c.height);
    const ground = [0x15, 0x17, 0x19];
    let n = 0;
    let [x0, y0, x1, y1] = [width, height, -1, -1];
    for (let y = 0; y < height; y++) {
      for (let x = 0; x < width; x++) {
        const i = (y * width + x) * 4;
        if (Math.abs(data[i] - ground[0]) + Math.abs(data[i + 1] - ground[1]) + Math.abs(data[i + 2] - ground[2]) > 24) {
          n++;
          x0 = Math.min(x0, x);
          y0 = Math.min(y0, y);
          x1 = Math.max(x1, x);
          y1 = Math.max(y1, y);
        }
      }
    }
    return { width, height, share: n / (width * height), box: [x0, y0, x1, y1] };
  }, name);
const facts = (page, name) =>
  page.evaluate((name) => [...document.querySelectorAll('.structure-card')].find((c) => c.querySelector('.structure-name')?.textContent === name)?.querySelector('.structure-facts')?.textContent ?? null, name);
const pictureCount = (page) => page.locator('.structure-card img').count();

let harness = await launchApp({ saves: copy, env: { CUBIT_MINECRAFT: game } });
let cacheFiles = 0;
try {
  const { page, consoleErrors, userData } = harness;
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator('[data-world]').first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });

  check('The tool row offers the library', await page.getByRole('button', { name: /Schematic library/ }).isEnabled());
  // The view must have focus for its shortcuts, as after a click on it.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+o');
  const dialog = page.getByRole('dialog', { name: 'Schematic library' });
  await dialog.waitFor({ timeout: 5000 });
  check('Ctrl+O opens the schematic library', await dialog.isVisible());
  check('Focus starts in its search field', await page.evaluate(() => document.activeElement?.getAttribute('type') === 'search'));
  // Once the folder is read: until then the bar names none.
  await dialog.locator('.structures-empty[aria-busy="true"]').waitFor({ state: 'detached', timeout: 30000 });
  const folder = await page.locator('.structures-folder').innerText();
  check('It opens on the game folder\'s schematics folder, where Litematica keeps them', path.resolve(folder) === path.resolve(schematics), folder);
  const cards = await page.locator('.structure-card').count();
  check('It lists every structure file, one folder down too', cards === fileCount, `${cards} of ${fileCount}`);
  const names = await page.locator('.structure-name').allInnerTexts();
  check('Files are listed by name', names.slice(0, 3).join(',') === 'igloo_top,plains_armorer_house_1,plains_big_house_1', names.slice(0, 3).join(','));

  // Pictures for what shows; the refused file says why instead.
  const started = Date.now();
  await page.waitForFunction(() => {
    const visible = [...document.querySelectorAll('.structure-card')].filter((c) => c.getBoundingClientRect().top < window.innerHeight);
    return visible.length > 0 && visible.every((c) => c.querySelector('img, .structure-note.error') || /Too large|No blocks/.test(c.textContent ?? ''));
  }, null, { timeout: 60000 });
  const firstScreen = Date.now() - started;
  check('The cards in view get their pictures', true, `${firstScreen} ms for the first screen`);

  const house = await judge(page, 'plains_big_house_1');
  check('A picture is drawn at 480 x 300', house?.width === 480 && house?.height === 300, house ? `${house.width} x ${house.height}` : 'no picture');
  check('The house covers a good part of its picture', (house?.share ?? 0) > 0.2, house ? `${(house.share * 100).toFixed(1)} %` : '');
  if (house) {
    const [x0, y0, x1, y1] = house.box;
    const w = (x1 - x0 + 1) / house.width;
    const h = (y1 - y0 + 1) / house.height;
    check('The whole box is fitted: it fills the picture along one side', Math.max(w, h) > 0.85 && x0 > 0 && y0 > 0 && x1 < house.width - 1 && y1 < house.height - 1, `${(w * 100).toFixed(0)} % wide, ${(h * 100).toFixed(0)} % tall`);
    const cx = (x0 + x1) / 2 / house.width;
    const cy = (y0 + y1) / 2 / house.height;
    check('And it is centred', Math.abs(cx - 0.5) < 0.06 && Math.abs(cy - 0.5) < 0.06, `${cx.toFixed(2)}, ${cy.toFixed(2)}`);
  }
  const igloo = await facts(page, 'igloo_top');
  check('The cards give the size from the file and its bytes', /^7 × 5 × 8 · [\d.,]+ (B|KB|bytes)/.test(igloo ?? ''), igloo ?? '');
  const iglooPicture = await judge(page, 'igloo_top');
  check('A file of another game version is drawn in this world\'s', (iglooPicture?.share ?? 0) > 0.1, iglooPicture ? `${(iglooPicture.share * 100).toFixed(1)} %` : 'no picture');
  const refused = page.locator('.structure-card', { hasText: 'sponge1' });
  await refused.scrollIntoViewIfNeeded();
  await refused.locator('.structure-note.error').waitFor({ timeout: 20000 });
  const reason = await refused.locator('.structure-note.error').innerText();
  check('A file Cubit refuses says why, without a picture', reason.length > 10 && (await refused.locator('img').count()) === 0, reason);

  // Every card scrolled into view gets its picture, one folder down too.
  await page.locator('.structure-card').last().scrollIntoViewIfNeeded();
  await page.waitForFunction((n) => document.querySelectorAll('.structure-card img').length >= n - 1, fileCount, { timeout: 60000 }).catch(() => {});
  const drawn = await pictureCount(page);
  check('Every readable file has a picture after scrolling', drawn === fileCount - 1, `${drawn} of ${fileCount - 1}`);
  const deep = await facts(page, 'desert_armorer_1');
  check('Files in folders inside it name their folder', /^village[\\/]desert · \d+ × \d+ × \d+ · /.test(deep ?? ''), deep ?? '');
  const cache = path.join(userData, 'structure-pictures');
  cacheFiles = existsSync(cache) ? readdirSync(cache).filter((f) => f.endsWith('.png')).length : 0;
  check('The pictures are kept for the next time', cacheFiles === fileCount - 1, `${cacheFiles} pictures`);
  // CUBIT_LIBRARY_OUT keeps a screenshot of the library and the pictures, to look at.
  const keep = process.env.CUBIT_LIBRARY_OUT;
  if (keep) {
    mkdirSync(keep, { recursive: true });
    cpSync(cache, path.join(keep, 'pictures'), { recursive: true });
    await page.locator('.structure-card').first().scrollIntoViewIfNeeded();
    await page.waitForTimeout(300);
    await page.screenshot({ path: path.join(keep, 'library.png') });
  }

  // Search, then the keys.
  await page.locator('.structures-search input').fill('desert');
  const found = await page.locator('.structure-name').allInnerTexts();
  check('Search narrows to names with the words, and folders', found.length === 3 && found.every((n) => n.startsWith('desert_')), found.join(', '));
  check('The count says how many of all show', /^3 of \d+ files/.test(await page.locator('.structures-count').innerText()));
  await page.locator('.structures-search input').fill('');
  await page.locator('.structures-search input').press('ArrowDown');
  const focused = () => page.evaluate(() => document.activeElement?.querySelector('.structure-name')?.textContent ?? null);
  // Clearing the search keeps the file chosen while searching.
  check('Down from the search field goes to the selected card, kept through the search', (await focused()) === 'desert_armorer_1', String(await focused()));
  const at = names.indexOf('desert_armorer_1');
  await page.keyboard.press('ArrowRight');
  check('Arrow keys move the selection', (await focused()) === names[at + 1] && (await page.locator('[aria-selected="true"] .structure-name').innerText()) === names[at + 1], String(await focused()));
  const columns = await page.evaluate(() => getComputedStyle(document.querySelector('.structures-grid')).gridTemplateColumns.split(' ').length);
  await page.keyboard.press('ArrowUp');
  const above = names[Math.max(0, at + 1 - columns)];
  check('Up moves a row', (await focused()) === above, `${await focused()} (expected ${above}, ${columns} columns)`);
  await page.keyboard.press('Home');
  check('Home goes to the first', (await focused()) === names[0], String(await focused()));
  await page.keyboard.press('Escape');
  check('Esc closes it', (await dialog.count()) === 0);

  // A second time: the pictures come from what was kept.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+o');
  await dialog.waitFor({ timeout: 5000 });
  const again = Date.now();
  await page.waitForFunction(() => {
    const visible = [...document.querySelectorAll('.structure-card')].filter((c) => c.getBoundingClientRect().top < window.innerHeight);
    return visible.length > 0 && visible.every((c) => c.querySelector('img, .structure-note.error'));
  }, null, { timeout: 30000 });
  check('The second time the first screen shows at once', Date.now() - again < Math.max(1500, firstScreen / 2), `${Date.now() - again} ms`);
  const stillKept = readdirSync(cache).filter((f) => f.endsWith('.png')).length;
  check('Nothing was drawn twice', stillKept === cacheFiles, `${stillKept} pictures`);

  // Double-click pastes.
  await page.locator('.structure-card', { hasText: 'plains_library_1' }).dblclick();
  await page.waitForFunction(() => /Opened plains_library_1\.nbt/.test(document.querySelector('.history-notice')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
  const notice = await page.locator('.history-notice').innerText().catch(() => '');
  check('Double-click opens the file to paste and closes the library', (await dialog.count()) === 0 && /Opened plains_library_1\.nbt: \d+ x \d+ x \d+/.test(notice), notice);
  check('It starts pasting', (await page.getByRole('button', { name: 'Paste' }).getAttribute('aria-pressed')) === 'true');

  // The page cannot name a file outside the library's folder.
  const outside = await page.evaluate((file) => window.cubit.editor.importStructure(file).then(() => 'opened', (e) => String(e.message ?? e)), path.join(corpus, 'structures', 'fawe', 'sponge2.schem'));
  check('A file outside the library\'s folder is refused', /not in the schematic folder/.test(outside), outside);

  check('No console errors', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} finally {
  await harness.close();
  rmSync(copy, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  // The junction first, so removing the folder never reaches the real versions;
  // if it cannot go, the folder stays.
  let linkGone = !existsSync(path.join(game, 'versions'));
  try {
    unlinkSync(path.join(game, 'versions'));
    linkGone = true;
  } catch {}
  if (linkGone) rmSync(game, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  else console.log(`left ${game} in place: its link to the game's versions could not be removed`);
}

const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length} of ${results.length} passed`);
process.exit(failed.length === 0 ? 0 : 1);
