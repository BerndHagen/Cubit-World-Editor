// Takes the README's screenshots from the built app, on copies of worlds: the
// library, the 3D view, a fill staged, a planted forest, the schematic library
// on some of the game's own structures and a player's page. Nothing is saved
// into the worlds given, and no real player is shown: the host of New World
// gets an invented UUID, and items for the picture, in its copy.
//
//   CUBIT_SAVES=<folder with BuildMuseum, New World (a host) and 26.3> node scripts/readme-shots.mjs [output folder]
//
// CUBIT_SHOT_SKIN, a 64 x 64 skin image, is the player's skin; without it the
// game's default face for the invented UUID is shown. Needs the command line
// (cargo build --release). The output folder defaults to images/.
import { execFileSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { gunzipSync, gzipSync } from 'node:zlib';

import { launchApp, repoDir, resize } from './harness.mjs';

const source = process.env.CUBIT_SAVES;
if (!source) throw new Error('Set CUBIT_SAVES to a folder with copies of worlds');
const out = path.resolve(process.argv[2] ?? path.join(repoDir, 'images'));
mkdirSync(out, { recursive: true });
const WIDTH = 1600;
const HEIGHT = 900;
/** The first picture's camera: how far the mouse turns it, in pixels, and how long it rises. */
const TURN = [330, 130];
const RISE_MS = 900;
/** Where the forest is planted, and how the camera turns and rises to show it. */
const FOREST = { 'From X': -130, 'From Y': 60, 'From Z': -110, 'To X': 40, 'To Y': 130, 'To Z': 60 };
const FOREST_TURN = [0, 60];
const FOREST_RISE_MS = 700;
const STRUCTURES = [
  'igloo/top', 'pillager_outpost/watchtower', 'shipwreck/with_mast', 'end_city/ship',
  ...['big_house_1', 'library_1', 'temple_3', 'stable_1', 'weaponsmith_1', 'butcher_shop_2'].map((h) => `village/plains/houses/plains_${h}`),
  ...['armorer_1', 'temple_1', 'medium_house_1', 'library_1'].map((h) => `village/savanna/houses/savanna_${h}`),
  ...['temple_1', 'weaponsmith_1', 'library_1'].map((h) => `village/desert/houses/desert_${h}`),
  ...['library_1', 'medium_house_1'].map((h) => `village/snowy/houses/snowy_${h}`),
];

// In the folder of no one: the pictures show paths, and one's own name is none of theirs.
const temp = mkdtempSync(path.join(process.env.PUBLIC ?? os.tmpdir(), 'Cubit-'));
const saves = path.join(temp, 'saves');
mkdirSync(saves);
for (const name of ['BuildMuseum', 'New World', '26.3']) {
  cpSync(path.join(source, name), path.join(saves, name), { recursive: true });
  rmSync(path.join(saves, name, 'session.lock'), { force: true });
}

// An invented player in place of the real one: every file named by a UUID, and the UUID in level.dat.
const PLAYER = '7c0b1e5a-2d3f-4a6b-8c9d-0e1f2a3b4c55';
const hosted = path.join(saves, 'New World');
const bytesOf = (uuid) => Buffer.from(uuid.replace(/-/g, ''), 'hex');
rmSync(path.join(hosted, 'level.dat_old'), { force: true });
const real = new Set();
for (const folder of ['playerdata', 'stats', 'advancements']) {
  for (const name of readdirSync(path.join(hosted, folder))) {
    const uuid = /^[0-9a-f-]{36}(?=\.)/.exec(name)?.[0];
    if (!uuid || !name.endsWith(folder === 'playerdata' ? '.dat' : '.json')) {
      rmSync(path.join(hosted, folder, name), { recursive: true });
      continue;
    }
    real.add(uuid);
    renameSync(path.join(hosted, folder, name), path.join(hosted, folder, name.replace(uuid, PLAYER)));
  }
}
if (real.size !== 1) throw new Error(`New World should have one player, not ${real.size}`);
for (const file of ['level.dat', `playerdata/${PLAYER}.dat`]) {
  const nbt = gunzipSync(readFileSync(path.join(hosted, file)));
  for (const uuid of real) {
    for (let at = nbt.indexOf(bytesOf(uuid)); at >= 0; at = nbt.indexOf(bytesOf(uuid))) bytesOf(PLAYER).copy(nbt, at);
  }
  writeFileSync(path.join(hosted, file), gzipSync(nbt));
}
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const items = [
  ['head', 'netherite_helmet', 1], ['chest', 'elytra', 1], ['legs', 'netherite_leggings', 1], ['feet', 'netherite_boots', 1], ['offhand', 'shield', 1],
  [0, 'netherite_sword', 1], [1, 'netherite_pickaxe', 1], [2, 'bow', 1], [3, 'oak_log', 64], [4, 'stone_bricks', 64],
  [5, 'lantern', 32], [6, 'cooked_beef', 48], [7, 'firework_rocket', 64], [8, 'water_bucket', 1],
  [9, 'diamond', 23], [10, 'emerald', 41], [11, 'iron_ingot', 64], [12, 'gold_ingot', 18], [13, 'redstone', 64], [14, 'lapis_lazuli', 37],
  [18, 'glass', 64], [19, 'copper_block', 64], [20, 'quartz_block', 64], [21, 'oak_planks', 64], [22, 'spruce_planks', 64],
  [27, 'ender_pearl', 12], [28, 'golden_apple', 5], [29, 'arrow', 64], [30, 'torch', 64],
];
execFileSync(cubit, [
  'player', hosted, 'host', 'set', 'game_mode', '0', ...['may_fly', 'flying', 'instabuild', 'invulnerable'].flatMap((key) => ['set', key, 'false']), 'set', 'health', '17', 'set', 'food', '18', 'set', 'xp_level', '34',
  ...items.flatMap(([slot, id, n]) => ['item', 'inventory', String(slot), `minecraft:${id}`, String(n)]),
  'name', 'inventory', '1', 'Deep Digger', 'style=gold,bold',
  'lore', 'inventory', '1', '1', 'Found below the museum',
  'enchantments', 'inventory', '1', 'minecraft:efficiency=5,minecraft:fortune=3,minecraft:unbreaking=3,minecraft:mending=1',
  'damage', 'inventory', '1', '412',
], { env: { ...process.env, CUBIT_BACKUPS: path.join(temp, 'backups') }, stdio: 'inherit' });

// Structures of the game itself, for the schematic library: from the test corpus (tools/structures/fetch.mjs).
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const structures = path.join(temp, 'Schematics');
mkdirSync(structures);
for (const file of STRUCTURES) cpSync(path.join(corpus, 'structures', 'vanilla', '26.3', 'data', 'minecraft', 'structure', `${file}.nbt`), path.join(structures, `${path.basename(file)}.nbt`));

const harness = await launchApp({ saves, stallSeconds: 240, settings: { structureFolder: structures } });
// The invented player's profile, as if looked up already, so the app asks Mojang nothing about it.
const skins = path.join(harness.userData, 'skins');
mkdirSync(skins, { recursive: true });
const skin = process.env.CUBIT_SHOT_SKIN ? '0'.repeat(64) : null;
if (skin) cpSync(process.env.CUBIT_SHOT_SKIN, path.join(skins, `${skin}.png`));
writeFileSync(path.join(skins, 'profiles.json'), JSON.stringify({ [PLAYER]: { name: null, skin, fetched: Date.now() } }));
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
  // The inspector from its top: choosing the block scrolled it down.
  await page.evaluate(() => document.querySelectorAll('*').forEach((e) => { if (e.scrollTop > 0) e.scrollTop = 0; }));
  await shot('fill');
  await press('Escape');

  // ----- The same world from above, turned: the README's first picture.
  await press('Control+z');
  await press('l');
  const middle = [canvas.x + canvas.width / 2, canvas.y + canvas.height / 2];
  await page.mouse.move(...middle);
  await page.mouse.down({ button: 'right' });
  await page.mouse.move(middle[0] + TURN[0], middle[1] + TURN[1], { steps: 20 });
  await page.keyboard.down('Space');
  await page.waitForTimeout(RISE_MS);
  await page.keyboard.up('Space');
  await page.mouse.up({ button: 'right' });
  await page.waitForTimeout(8000);
  await shot('view');

  // ----- The schematic library, each file as a picture.
  await press('Control+o');
  await page.locator('.structure-card').first().waitFor({ timeout: 30000 });
  await page.waitForFunction(() => [...document.querySelectorAll('.structure-card')].slice(0, 12).every((c) => c.querySelector('.structure-art img') || c.querySelector('.structure-note')?.textContent), null, { timeout: 120000 }).catch(() => {});
  await page.waitForTimeout(1500);
  await shot('schematics');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(500);

  // ----- A forest planted on a selection of a world as the game made it.
  await page.getByRole('button', { name: 'Library' }).first().click();
  await page.locator('[data-world$="26.3"]').first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? '') && !/to load/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await press('b');
  for (const at of [[0.5, 0.75], [0.55, 0.8]]) {
    await page.mouse.move(canvas.x + canvas.width * at[0], canvas.y + canvas.height * at[1]);
    await page.waitForTimeout(400);
    await page.mouse.click(canvas.x + canvas.width * at[0], canvas.y + canvas.height * at[1]);
  }
  for (let pass = 0; pass < 2; pass++) {
    for (const [name, v] of Object.entries(FOREST)) {
      const field = page.getByRole('textbox', { name, exact: true });
      await field.fill(String(v));
      await field.press('Enter');
    }
  }
  await press('Shift+G');
  await page.getByRole('combobox', { name: 'Terrain action' }).selectOption('forest');
  const add = page.getByRole('combobox', { name: 'Add a kind of tree' });
  await page.waitForFunction(() => document.querySelectorAll('select[aria-label="Add a kind of tree"] option').length > 10, null, { timeout: 10000 });
  for (const kind of ['birch', 'cherry', 'large_oak']) await add.selectOption(kind);
  await press('Control+Enter');
  await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 120000 });
  await page.mouse.move(...middle);
  await page.mouse.down({ button: 'right' });
  await page.keyboard.down('Space');
  await page.waitForTimeout(FOREST_RISE_MS);
  await page.keyboard.up('Space');
  await page.mouse.move(middle[0] + FOREST_TURN[0], middle[1] + FOREST_TURN[1], { steps: 20 });
  await page.mouse.up({ button: 'right' });
  await page.waitForTimeout(9000);
  await shot('forest');

  // ----- A player's inventory, from the library.
  const library = page.getByRole('button', { name: 'Library' });
  if (await library.count()) await library.first().click();
  await page.locator('[data-world$="New World"]').first().click();
  await page.getByRole('button', { name: 'World data', exact: true }).click();
  const data = page.locator('.world-data:not([hidden])');
  await data.locator('.world-data-link', { hasText: 'Host player' }).click();
  await data.locator('.world-data-slot .block-icon').first().waitFor({ timeout: 60000 }).catch(() => {});
  await data.getByRole('button', { name: /^Hotbar slot 2:/ }).click();
  await page.waitForTimeout(1500);
  await shot('player');
} finally {
  await harness.close();
  rmSync(temp, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
