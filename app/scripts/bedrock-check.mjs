// Bedrock worlds in the built app: the library names them Bedrock and leaves
// out what Cubit does not do for them (backups); World data shows their
// settings, game rules and players, and saves changes to them; Check
// world reads them byte for byte; the 3D view draws them with the Java game
// files their blocks are read as, offers the editing tools; a fill, a biome
// and Delete chunks made through the inspector are staged and saved into the
// world's database,
// where Cubit reads them from disk, and the biome list holds only the
// biomes Bedrock has. A Java world beside
// them keeps everything.
//
//   CUBIT_UI_SAVES=<folder with "BuildMuseum"> node scripts/bedrock-check.mjs
//
// The Bedrock world is the corpus's (corpus/bedrock/worlds/1.26.70, made by
// the Bedrock Dedicated Server; its chunks lie around x 0 to 800, z 0 to 300).
// Beside it, corpus/bedrock/worlds/game-1.26.70, made by the Bedrock game
// itself: 28 chunks generated, its spawn at their edge, and records (trial
// chamber chests and spawners, structures) filed under 60 more it has not
// generated yet. It is put where the game keeps its worlds, in a copy of
// that folder's layout (CUBIT_BEDROCK_USERS), as the game named its folder.
// CUBIT_BEDROCK_OUT keeps the screenshots (else the temp folder).
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize, stepDone } from './harness.mjs';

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
const bedrockUsers = mkdtempSync(path.join(os.tmpdir(), 'cubit-bedrock-users-'));
const gameWorlds = (account) => path.join(bedrockUsers, account, 'games', 'com.mojang', 'minecraftWorlds');
cpSync(path.join(corpus, 'bedrock', 'worlds', 'game-1.26.70'), path.join(gameWorlds('6429765600287847837'), 'gHIzdLz-X-4='), { recursive: true });
// The game also makes a folder for worlds of no one account, and one for each account signed in: here one with a world, one without.
cpSync(path.join(corpus, 'bedrock', 'worlds', '1.26.70'), path.join(gameWorlds('Shared'), 'AAAAAAAAAAA='), { recursive: true });
mkdirSync(gameWorlds('2535400000000001'), { recursive: true });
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

const harness = await launchApp({ saves, stallSeconds: 240, env: { CUBIT_BEDROCK_USERS: bedrockUsers } });
try {
  const { page, consoleErrors } = harness;
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1600, 900);
  await page.waitForSelector('[data-world]', { timeout: 60000 });

  // ----- The library.
  const card = page.locator('.world-card[data-world$="Bedrock world"]', { hasText: 'Bedrock 1.26.70' });
  check('The library lists the Bedrock world and names it Bedrock', (await card.count()) === 1, await card.first().innerText().then((t) => t.replace(/\s+/g, ' ')).catch(() => 'no card'));
  await page.locator('[data-world$="Bedrock world"]').first().click();
  const details = page.locator('.details');
  await details.locator('h2').waitFor();
  const facts = (await details.innerText()).replace(/\s+/g, ' ');
  check('The inspector says Bedrock Edition, the Java version its blocks are drawn as, and where its chunks are', /Bedrock Edition 1\.26\.70/.test(facts) && /Blocks drawn as Java \d/.test(facts) && /in the world's database/.test(facts), facts.slice(0, 160));
  const offered = await Promise.all([details.getByRole('button', { name: 'World data' }).count(), details.locator('.players').count(), details.getByText('Back up now').count()]);
  check('World data and the players are offered for Bedrock; backups are left out', offered.join() === '1,1,0', offered.join(', '));
  // Its picture: from the spawn where the game made its chunk, else over the land it made.
  const picture = await page
    .waitForFunction(
      () => {
        const img = document.querySelector('.world-card[data-world$="Bedrock world"] .world-card-picture > img');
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

  // ----- The view, editing.
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /faces/.test(document.querySelector('.world-view-status')?.textContent ?? '') || !!document.querySelector('.world-view-overlay.error'), null, { timeout: 180000 });
  const header = (await page.locator('.world-view-toolbar').innerText()).replace(/\s+/g, ' ');
  await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
  check(
    'The header says Bedrock, with Save, Discard and World data',
    /Bedrock 1\.26\.70/.test(header) && (await page.getByRole('button', { name: 'Save', exact: true }).count()) === 1 && (await page.getByRole('button', { name: 'Discard', exact: true }).count()) === 1 && (await page.getByRole('button', { name: 'World data' }).count()) === 1,
    header.slice(0, 160),
  );
  const tools = await page.locator('.world-view-tools button').evaluateAll((b) => b.map((x) => x.getAttribute('aria-label') ?? x.textContent?.trim()));
  check(
    'The editing tools are offered, Biome and Delete chunks too',
    ['Fill', 'Replace', 'Smooth', 'Move', 'Paste', 'Brush', 'Shape', 'Biome', 'Delete chunks', 'Look', 'Ruler', 'Map'].every((t) => tools.includes(t)),
    tools.join(', '),
  );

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

  // Y chooses Biome, with only the biomes Bedrock has.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('y');
  const pressed = await page.locator('.world-view-tools [aria-pressed="true"]').evaluateAll((b) => b.map((x) => x.getAttribute('aria-label')));
  const biomeRows = await page.locator('.biome-row').count();
  await page.getByLabel('Search biomes').fill('void');
  const voidRows = await page.locator('.biome-row').count();
  await page.getByLabel('Search biomes').fill('end');
  const endRows = (await page.locator('.biome-row').allInnerTexts()).map((t) => t.trim());
  await page.getByLabel('Search biomes').fill('');
  check(
    'Y chooses Biome, listing the biomes Bedrock has: not the void or the End\'s islands and highlands',
    pressed.includes('Biome') && biomeRows === 63 && voidRows === 0 && endRows.length === 1 && /The End/i.test(endRows[0] ?? ''),
    `${pressed.join(', ')}; ${biomeRows} biomes; ${voidRows} void; end: ${endRows.join(' | ')}`,
  );
  await page.getByRole('button', { name: 'Brush' }).click();
  const strokes = await page.getByRole('combobox', { name: 'A stroke' }).locator('option').allInnerTexts();
  check('The brush offers its biome stroke', strokes.some((t) => /biome/i.test(t)), strokes.join(', '));

  // A box of gold, filled through the inspector and saved into the world's database.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('b');
  const canvas = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(canvas.x + canvas.width * 0.5, canvas.y + canvas.height * 0.5);
  await page.mouse.move(canvas.x + canvas.width * 0.55, canvas.y + canvas.height * 0.55);
  await page.mouse.click(canvas.x + canvas.width * 0.55, canvas.y + canvas.height * 0.55);
  await page.getByRole('textbox', { name: 'From X', exact: true }).waitFor({ timeout: 10000 });
  // Twice: the box keeps From as its lower corner, so a From typed above the To of the clicked box swaps them.
  for (let pass = 0; pass < 2; pass++) {
    for (const [name, v] of [['From X', 300], ['From Y', 150], ['From Z', 100], ['To X', 302], ['To Y', 150], ['To Z', 102]]) {
      const field = page.getByRole('textbox', { name, exact: true });
      await field.fill(String(v));
      await field.press('Enter');
    }
  }
  const boxMeta = (await page.locator('.edit-meta').first().innerText()).replace(/\s+/g, ' ');
  check('The corners typed give a box of 3 x 1 x 3', /^3 x 1 x 3 = 9 blocks/.test(boxMeta), boxMeta);
  // From the view: in a field, the key is typed.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Shift+F');
  await page.getByRole('textbox', { name: 'Block 1', exact: true }).fill('gold_block');
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  const staged = await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 }).then(() => true).catch(() => false);
  await page.getByText('History', { exact: true }).click();
  const historyRow = (await page.locator('.history-body .history-row').first().innerText().catch(() => '')).replace(/\s+/g, ' ');
  check('A fill is staged: one unsaved change, in the history with its 9 blocks', staged && /Fill/.test(historyRow) && / 9 /.test(historyRow), historyRow);
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  const savedOk = await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 }).then(() => true).catch(() => false);
  const notice = await page.locator('.history-notice').innerText().catch(() => '');
  check('Save writes it into the world and says a backup was taken', savedOk && /Saved 1 operation/.test(notice) && /backup/.test(notice), notice);
  const cubitExe = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
  const golden = spawnSync(cubitExe, ['block-at', path.join(saves, 'Bedrock world'), '-'], { input: '300 150 100\n302 150 102\n301 150 101', encoding: 'utf8' }).stdout;
  check('The world now holds the gold, as Cubit reads it from disk', golden.trim().split(/\r?\n/).length === 3 && golden.trim().split(/\r?\n/).every((l) => l.split('\t')[1] === 'minecraft:gold_block'), golden.trim().replace(/\s+/g, ' '));
  const verified = spawnSync(cubitExe, ['verify', path.join(saves, 'Bedrock world')], { encoding: 'utf8' });
  check('cubit verify: every record of the saved world writes back byte for byte', verified.status === 0);

  // A second edit in the same session starts from the world as saved: the gold is there to fill over, and it saves.
  await page.getByRole('textbox', { name: 'Block 1', exact: true }).fill('diamond_block');
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  const again = await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 }).then(() => true).catch(() => false);
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  const savedAgain = await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 }).then(() => true).catch(() => false);
  const againNotice = await page.locator('.history-notice').innerText().catch(() => '');
  const diamond = spawnSync(cubitExe, ['block-at', path.join(saves, 'Bedrock world'), '-'], { input: '300 150 100\n302 150 102\n301 150 101', encoding: 'utf8' }).stdout;
  check(
    'A second fill in the same session saves too, and the world holds it',
    again && savedAgain && /Saved 1 operation/.test(againNotice) && diamond.trim().split(/\r?\n/).every((l) => l.split('\t')[1] === 'minecraft:diamond_block'),
    `${againNotice}; ${diamond.trim().replace(/\s+/g, ' ')}`,
  );

  // The box's biome set to desert from the list, saved: its nine blocks are desert (Bedrock 2), every block around them keeps its biome.
  const beyond = '310 150 110';
  const biomeOf = (input) => spawnSync(cubitExe, ['block-at', path.join(saves, 'Bedrock world'), '-'], { input, encoding: 'utf8' }).stdout.trim().split(/\r?\n/).map((l) => l.split('\t')[5]);
  // The box is 300..302 x 150 x 100..102; one block more on each side.
  const inBox = [];
  const around = [];
  for (let x = 299; x <= 303; x++) for (let y = 149; y <= 151; y++) for (let z = 99; z <= 103; z++) (x >= 300 && x <= 302 && y === 150 && z >= 100 && z <= 102 ? inBox : around).push(`${x} ${y} ${z}`);
  around.push(beyond);
  const aroundBefore = biomeOf(around.join('\n'));
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('y');
  await page.getByLabel('Search biomes').fill('desert');
  await page.getByLabel('Search biomes').press('Enter');
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  const biomeStaged = await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 }).then(() => true).catch(() => false);
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  const biomeSaved = await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 }).then(() => true).catch(() => false);
  const biomeNotice = await page.locator('.history-notice').innerText().catch(() => '');
  const desert = biomeOf(inBox.join('\n'));
  const aroundAfter = biomeOf(around.join('\n'));
  const strayed = aroundAfter.filter((b, i) => b !== aroundBefore[i] || b === '2').length;
  check(
    'A biome set from the list saves into the world: the blocks of the box are desert, and every block around it keeps its biome',
    biomeStaged && biomeSaved && /Saved 1 operation/.test(biomeNotice) && desert.length === 9 && desert.every((b) => b === '2') && aroundAfter.length === 67 && strayed === 0,
    `${biomeNotice}; ${desert.filter((b) => b === '2').length} of ${desert.length} desert; ${strayed} of ${aroundAfter.length} around it changed`,
  );
  check('cubit verify: every record writes back byte for byte after the biome', spawnSync(cubitExe, ['verify', path.join(saves, 'Bedrock world')], { encoding: 'utf8' }).status === 0);

  // Shift+Delete deletes the chunk the box is in (chunk 18 6), saved: Cubit finds it no more, and the chunk west of it stays.
  const chunkThere = (input) => spawnSync(cubitExe, ['block-at', path.join(saves, 'Bedrock world'), '-'], { input, encoding: 'utf8' }).stdout.trim().split(/\r?\n/).map((l) => l.split('\t')[1]);
  const [westBefore] = chunkThere('284 150 100');
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Shift+Delete');
  const deleteSaid = (await page.locator('.edit-panel').innerText()).replace(/\s+/g, ' ');
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  const deleteStaged = await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 }).then(() => true).catch(() => false);
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  const deleteSaved = await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 }).then(() => true).catch(() => false);
  const deleteNotice = await page.locator('.history-notice').innerText().catch(() => '');
  const [goneNow, westNow] = chunkThere('300 150 100\n284 150 100');
  check(
    'Shift+Delete deletes the chunk, and the save takes it out of the world: Cubit finds it no more, the chunk beside it stays',
    (await page.locator('.edit-title').innerText().catch(() => '')) === 'Delete chunks' && /1 chunk, from chunk 18 6 to 18 6, whole/.test(deleteSaid) && deleteStaged && deleteSaved && /Saved 1 operation/.test(deleteNotice) && goneNow === 'none' && westNow === westBefore && westNow !== 'none',
    `${deleteNotice}; at 300 150 100 ${goneNow}; west ${westBefore} -> ${westNow}`,
  );
  check('cubit verify: every record writes back byte for byte after the deletion', spawnSync(cubitExe, ['verify', path.join(saves, 'Bedrock world')], { encoding: 'utf8' }).status === 0);

  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Shift+I');
  check('Shift+I chooses the ruler, and its inspector shows', (await page.locator('.world-view-tools [aria-pressed="true"]').getAttribute('aria-label')) === 'Ruler' && (await page.locator('.edit-panel').count()) === 1);
  await page.keyboard.press('Shift+M');
  check('Shift+M opens the map', (await page.locator('.world-map').count()) === 1);
  await page.keyboard.press('Shift+M');

  // ----- A world the Bedrock game made, where the game keeps it.
  await page.getByRole('button', { name: 'Library' }).first().click();
  const sources = await page.locator('.world-card[data-world]').evaluateAll((c) => c.map((x) => x.getAttribute('data-world') ?? ''));
  const own = sources.filter((f) => f.startsWith(path.join(bedrockUsers))).sort();
  check(
    "The library finds the worlds in the Bedrock game's own folders, the account's and the shared one",
    own.join('|') === [path.join(gameWorlds('6429765600287847837'), 'gHIzdLz-X-4='), path.join(gameWorlds('Shared'), 'AAAAAAAAAAA=')].sort().join('|'),
    own.join(', ') || sources.join(', '),
  );
  const tabs = (await page.locator('.source-tab .source-label').allInnerTexts()).filter((t) => t.startsWith('Bedrock'));
  check(
    "Each Bedrock folder's tab says which it is, and an account's folder without worlds has none",
    tabs.join('|') === 'Bedrock, …7837|Bedrock, shared',
    tabs.join(', '),
  );
  const game = '.world-card[data-world$="gHIzdLz-X-4="]';
  await page.locator(game).click();
  await details.locator('h2', { hasText: 'Meine Welt' }).waitFor();
  const dims = await details.locator('.details-dims li').evaluateAll((l) => l.map((x) => `${x.className}: ${x.getAttribute('title')}`));
  check(
    'A world the game made counts only the chunks it generated, not those it filed structures under',
    dims.join('|') === 'has: 28 chunks in the Overworld|none: No chunks in the Nether yet|none: No chunks in the End yet',
    dims.join(', '),
  );
  // Its spawn lies at the edge of its land: its picture faces the land, not the sky beyond.
  const gamePicture = await page
    .waitForFunction((sel) => {
      const img = document.querySelector(`${sel} .world-card-picture > img`);
      return img && img.complete && img.naturalWidth > 0 ? img.src : null;
    }, game, { timeout: 120000 })
    .then((h) => h.jsonValue())
    .catch(() => null);
  const sky = gamePicture
    ? await page.evaluate(async (src) => {
        const img = new Image();
        img.src = src;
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
        return Math.max(...counts.values()) / (img.width * img.height);
      }, gamePicture)
    : 1;
  check("The game's world is pictured facing its land", sky < 0.5, `the commonest colour ${(sky * 100).toFixed(0)}% of the picture`);
  await page.screenshot({ path: path.join(out, 'bedrock-game-library.png') });
  // Its host, in the library's Players.
  const hostRow = (await details.locator('.players').innerText().catch(() => '')).replace(/\s+/g, ' ');
  check("The library lists the game's world's host, with Open here", /Host player/.test(hostRow) && (await details.locator('.players').getByRole('button', { name: /Open the 3D view where Host player stood/ }).isEnabled()), hostRow.slice(0, 120));
  // World data: what the game stored in level.dat and for its host, changed and saved into the world.
  await details.getByRole('button', { name: 'World data', exact: true }).click();
  const dataPage = page.locator('.world-data:not([hidden])');
  await dataPage.locator('.world-data-card').first().waitFor({ timeout: 20000 });
  const general = (await dataPage.locator('.world-data-content').innerText()).replace(/\s+/g, ' ');
  check(
    "World data shows the game's world to change: Save and Discard, no Raw data, the game's own settings, hardcore and the seed shown only",
    (await dataPage.locator('.world-data-toolbar .badge', { hasText: 'Read only' }).count()) === 0 &&
      (await dataPage.getByRole('button', { name: 'Save', exact: true }).count()) === 1 &&
      (await dataPage.locator('.world-data-link', { hasText: 'Raw data' }).count()) === 0 &&
      /Creative/.test(general) && /-7148389242537051542/.test(general) && /Minecraft Bedrock 1\.26\.70/.test(general) &&
      (await dataPage.locator('#wd-name').inputValue()) === 'Meine Welt' && (await dataPage.locator('#wd-name').getAttribute('readonly')) === null &&
      (await dataPage.getByRole('checkbox', { name: 'Players have one life' }).isDisabled()) &&
      (await dataPage.getByRole('radiogroup', { name: 'Game mode' }).getByRole('radio').allInnerTexts()).join() === 'Survival,Creative,Adventure,Spectator',
    general.slice(0, 200),
  );
  await dataPage.locator('#wd-name').fill('Cubit Welt');
  await dataPage.getByRole('radiogroup', { name: 'Difficulty' }).getByRole('radio', { name: 'Hard' }).click();
  await dataPage.getByRole('radiogroup', { name: 'Game mode' }).getByRole('radio', { name: 'Survival' }).click();
  await dataPage.locator('.world-data-link', { hasText: 'Game rules' }).click();
  await dataPage.locator('.world-data-table').waitFor();
  const ruleBoxes = dataPage.locator('.world-data-table input[type="checkbox"]');
  const rulesText = (await dataPage.locator('.world-data-content').innerText()).replace(/\s+/g, ' ');
  const lockedRules = await ruleBoxes.evaluateAll((b) => b.filter((x) => x.disabled).map((x) => x.getAttribute('aria-label')));
  check(
    'Its 40 game rules, as the game names them; only the one the game keeps nowhere is shown only',
    /The 40 rules of this version/.test(rulesText) && /Keep inventory/.test(rulesText) && /Player waypoints playerWaypoints everyone/.test(rulesText) && (await ruleBoxes.count()) > 30 && lockedRules.join() === 'Locatorbar',
    `${await ruleBoxes.count()} switches, shown only: ${lockedRules.join(', ')}`,
  );
  await dataPage.getByRole('checkbox', { name: 'Keep inventory' }).check();
  await dataPage.getByRole('textbox', { name: 'Tick Speed' }).fill('3');
  await dataPage.getByRole('textbox', { name: 'Tick Speed' }).press('Enter');
  await dataPage.locator('.world-data-link', { hasText: 'Host player' }).click();
  await dataPage.locator('.world-data-slot').first().waitFor({ timeout: 20000 });
  const host = (await dataPage.locator('.world-data-content').innerText()).replace(/\s+/g, ' ');
  const x = await dataPage.getByRole('textbox', { name: 'Position X' }).inputValue().catch(() => '');
  const modes = await dataPage.getByRole('radiogroup', { name: 'Player game mode' }).getByRole('radio').allInnerTexts();
  check(
    "The host as the game saved them, to change: where they stand, Bedrock's game modes, abilities shown only",
    /kept in its database as ~local_player/.test(host) && /Overworld/.test(host) && x === '-446.14' && modes.join() === 'Survival,Creative,Adventure,Default,Spectator' &&
      (await dataPage.getByRole('radiogroup', { name: 'Player game mode' }).getByRole('radio', { name: 'Default' }).getAttribute('aria-checked')) === 'true' &&
      (await dataPage.getByRole('checkbox', { name: 'May fly' }).isDisabled()) && !(await dataPage.getByRole('textbox', { name: 'Health' }).isDisabled()) &&
      (await dataPage.getByRole('button', { name: 'To the world spawn' }).count()) === 1,
    `x ${x}; modes ${modes.join(',')}; ${host.slice(0, 120)}`,
  );
  await dataPage.getByRole('textbox', { name: 'Health' }).fill('7.5');
  await dataPage.getByRole('textbox', { name: 'Health' }).press('Enter');
  await dataPage.getByRole('radiogroup', { name: 'Player game mode' }).getByRole('radio', { name: 'Adventure' }).click();
  // A blue bed into the first empty hotbar slot: Bedrock's bed of colour 11, chosen as Java's blue bed.
  const empty = dataPage.locator('.world-data-slot:not(.filled)[aria-label^="Hotbar slot"]').first();
  const emptyName = ((await empty.getAttribute('aria-label')) ?? '').split(':')[0];
  await empty.dblclick();
  await page.getByRole('textbox', { name: 'Find an item' }).fill('blue bed');
  await page.locator('.item-picker-row[data-item="minecraft:blue_bed"]').dblclick();
  const pickerNames = await page.locator('.item-picker').count();
  // Its picture, drawn with the Java game files the world is read as.
  const bedIcon = await dataPage.locator(`.world-data-slot[aria-label^="${emptyName}:"] .block-icon`).waitFor({ timeout: 60000 }).then(() => true, () => false);
  check('The bed shows its icon in the slot, drawn with the Java game files', bedIcon, emptyName);
  await dataPage.locator('.world-data-changes').getByText(/blue bed/i).first().waitFor({ timeout: 5000 });
  const listed = (await dataPage.locator('.world-data-changes').innerText()).replace(/\s+/g, ' ');
  check('Each change waits in the list until saved', /Cubit Welt/.test(listed) && /Hard/.test(listed) && /Keep inventory/.test(listed) && /7\.5/.test(listed) && /Adventure/.test(listed) && /blue bed/i.test(listed) && pickerNames === 0, listed.slice(0, 240));
  await page.screenshot({ path: path.join(out, 'bedrock-world-data.png') });
  await dataPage.getByRole('button', { name: 'Save', exact: true }).click();
  await dataPage.locator('.world-data-none', { hasText: 'Nothing changed yet.' }).waitFor({ timeout: 60000 });
  const saved = (await dataPage.innerText()).replace(/\s+/g, ' ');
  // Cubit reads what was written back from the world's files.
  const gameFolder = path.join(gameWorlds('6429765600287847837'), 'gHIzdLz-X-4=');
  const cli = (args) => spawnSync(path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit'), args, { encoding: 'utf8' }).stdout;
  const dataNow = cli(['data', gameFolder]);
  const hostNow = cli(['player', gameFolder, '~local_player']);
  const slotNumber = Number(/Hotbar slot (\d+)/.exec(emptyName)?.[1] ?? 0) - 1;
  const parts = {
    notice: /Saved 8 changes into the world\. A backup was taken first\./.test(saved),
    name: /name\s+Cubit Welt/.test(dataNow) && readFileSync(path.join(gameFolder, 'levelname.txt'), 'utf8') === 'Cubit Welt',
    difficulty: /difficulty\s+hard/.test(dataNow),
    'game mode': /game_mode\s+0\s/.test(dataNow),
    rules: /keepInventory\s+true/.test(dataNow) && /randomTickSpeed\s+3/.test(dataNow),
    health: /^health\t7\.5$/m.test(hostNow),
    'player game mode': /^game_mode\t2$/m.test(hostNow),
    bed: new RegExp(`^item\tinventory\t${slotNumber}\tminecraft:bed\t1`, 'm').test(hostNow) && /Damage: 11s, Name: "minecraft:bed"/.test(hostNow),
  };
  const missing = Object.entries(parts).filter(([, ok]) => !ok).map(([k]) => k);
  check('Saved into the world, after a backup: level.dat, levelname.txt and the host as changed', missing.length === 0, missing.length ? `not as changed: ${missing.join(', ')}` : `${/Saved[^.]*\./.exec(saved)?.[0]}; the bed in ${emptyName}`);
  await page.screenshot({ path: path.join(out, 'bedrock-world-data-saved.png') });
  await dataPage.locator('.world-data-back').click();
  await details.locator('h2', { hasText: 'Cubit Welt' }).waitFor();
  await details.getByRole('button', { name: 'Check world' }).click();
  await details.locator('.check-verdict').waitFor({ timeout: 120000 });
  const gameVerdict = (await details.locator('.check-verdict').innerText()).replace(/\s+/g, ' ');
  // 425 of its 571 keys: the 398 of chunks and NBT values, and the 27 chunks' lists of entities.
  check("Check world reads every record of the game's world back byte for byte", (await details.locator('.check-verdict').getAttribute('class'))?.includes('passed') && /425 records of the world's database checked\. Every one comes back exactly/.test(gameVerdict), gameVerdict);
  // Its view: every chunk the game generated is loaded (the status counts those in sight of all loaded).
  await page.locator('.details-open').click();
  let gameDrawn = '';
  for (let i = 0; i < 120; i++) {
    await page.waitForTimeout(500);
    gameDrawn = (await page.locator('.world-view-status').innerText().catch(() => '')).replace(/\s+/g, ' ');
    if (/[1-9]\d* of 28 columns drawn/.test(gameDrawn) || (await page.locator('.world-view-overlay.error').count()) > 0) break;
  }
  if (!/[1-9]\d* of 28 columns drawn/.test(gameDrawn)) await page.screenshot({ path: path.join(out, 'bedrock-game-view-not-loaded.png') });
  const gamePixels = await colours(page, await page.locator('.world-view-canvas').screenshot());
  check("The game's world is loaded whole and drawn with the game textures", /[1-9]\d* of 28 columns drawn/.test(gameDrawn) && gamePixels.distinct > 2000, `${gameDrawn}; ${gamePixels.distinct} colours`);
  // Its spawn lies at the land's east edge: the view opens facing west over the land, as its picture does, not out over the sky.
  // Below the horizon there is land, not the sky past the world's edge: facing north, 57% of the view's lower half was sky; facing the land, 20% (the gaps at its horizon).
  const viewSky = await page.evaluate(async (b64) => {
    const img = new Image();
    img.src = `data:image/png;base64,${b64}`;
    await img.decode();
    const ctx = new OffscreenCanvas(img.width, img.height).getContext('2d');
    ctx.drawImage(img, 0, 0);
    const d = ctx.getImageData(0, 0, img.width, img.height).data;
    const at = (i) => (d[i] << 16) | (d[i + 1] << 8) | d[i + 2];
    const colour = at(0); // The view's top left corner is sky.
    let n = 0;
    const from = Math.floor(img.height / 2) * img.width * 4;
    for (let i = from; i < d.length; i += 4) if (at(i) === colour) n++;
    return n / ((d.length - from) / 4);
  }, (await page.locator('.world-view-canvas').screenshot()).toString('base64'));
  await page.getByText('Places', { exact: true }).click();
  const facing = /facing ([a-z-]+)/.exec(await page.locator('.places-facts').innerText())?.[1] ?? '';
  check("The game's world view opens facing its land, not the sky beyond", viewSky < 0.3 && /west/.test(facing), `facing ${facing}; sky ${(viewSky * 100).toFixed(0)}% of the view's lower half`);
  await page.screenshot({ path: path.join(out, 'bedrock-game-view.png') });
  await page.getByRole('button', { name: 'Library' }).first().click();

  // ----- A Java world keeps everything.
  await page.locator('[data-world$="BuildMuseum"]').first().click();
  const javaDetails = (await page.locator('.details').innerText()).replace(/\s+/g, ' ');
  check('A Java world keeps World data, players and backups', /Java Edition/.test(javaDetails) && (await page.locator('.details').getByRole('button', { name: 'World data' }).count()) === 1 && /Backups/.test(javaDetails));
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await page.waitForFunction(() => /unsaved change/.test(document.querySelector('.world-view-edit-state')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
  const javaTools = await page.locator('.world-view-tools button').count();
  check('Its view has the editing tools and Save', javaTools > 20 && (await page.getByRole('button', { name: 'Save', exact: true }).count()) === 1, `${javaTools} tools`);

  check('No errors in the page', consoleErrors.length === 0, consoleErrors.slice(0, 2).join(' | '));
} catch (error) {
  // The window as it was when the check failed, before it is closed.
  const picture = path.join(out, `bedrock-check-error-${Date.now()}.png`);
  const taken = await harness.page.screenshot({ path: picture, timeout: 5000 }).then(() => true, () => false);
  console.error(taken ? `The window when it failed: ${picture}` : 'The window could not be pictured: the page did not answer in 5 s.');
  throw error;
} finally {
  await harness.close();
  rmSync(saves, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  rmSync(bedrockUsers, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exitCode = failed ? 1 : 0;
