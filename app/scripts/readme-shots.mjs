// Takes the README's screenshots from the built app, on copies of worlds: the
// library, the places of a server's world (a town, its
// houses cut open, a dome over an arena, a mansion's blocks counted, the saved
// places, the map), a
// planted forest, the schematic library on some of the game's own structures
// and a player's page. Nothing is saved into the worlds given, and no real
// player is shown: the server's players are left out of its copy, and the
// host of New World gets an invented UUID, and items for the picture.
//
//   CUBIT_SAVES=<folder with BuildMuseum, New World (a host) and 26.3> CUBIT_SHOT_WORLD=<the server's world> node scripts/readme-shots.mjs [output folder]
//
// CUBIT_SHOT_ONLY takes only the pictures named, such as "dome,map".
// CUBIT_SHOT_SKIN, a 64 x 64 skin image, is the player's skin; without it the
// game's default face for the invented UUID is shown. Needs the command line
// (cargo build --release). The output folder defaults to images/.
import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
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
const ONLY = process.env.CUBIT_SHOT_ONLY?.split(',');
/** Whether one of these pictures is to be taken. */
const wants = (...names) => !ONLY || names.some((name) => ONLY.includes(name));
const OF_SERVER = wants('library', 'view', 'cutaway', 'dome', 'count', 'places', 'map');
const OF_OTHERS = wants('schematics', 'forest', 'player');
/** The server's places, saved in the picture of them: name, position, and the way faced as the game gives it. */
const SERVER = 'Server World';
const PLACES = [
  ['Japanese town', -800, 98, 560, -150, 20],
  ['Cliff village', -770, 95, 360, 160, 8],
  ['Jungle village', -950, 100, 95, 175, 20],
  ['Mansion', -465, 112, 312, -48, 22],
  ['Colosseum', -94, 125, -280, 179, 38],
  ['Western town', -685, 136, -136, 180, 33],
  ['Desert town', 19, 115, -200, -90, 33],
  ['Snow town', 1109.7, 142, -377.6, -166, 33],
];
/** The town again, from above, and the height its houses are cut at to look into them. */
const TOWN_ABOVE = ['Town from above', -775, 120, 470, -10, 55];
const TOWN_CUT = 74;
/** The box around the mansion whose blocks are counted. */
const MANSION = { 'From X': -458, 'From Y': 66, 'From Z': 322, 'To X': -388, 'To Y': 140, 'To Z': 388 };
/** The dome's middle and size: it rests on the arena's rim. */
const DOME_AT = { 'Placed at X': -96, 'Placed at Y': 70, 'Placed at Z': -367 };
const DOME = { 'Radius X': 50, 'Radius Y': 30, 'Radius Z': 50 };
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
const server = process.env.CUBIT_SHOT_WORLD;
if (OF_SERVER) {
  if (!server) throw new Error("Set CUBIT_SHOT_WORLD to the server's world");
  // Without its players: their names and places are theirs.
  const theirs = ['players', 'playerdata', 'stats', 'advancements', 'level.dat_old', 'session.lock'].map((name) => path.join(server, name));
  cpSync(server, path.join(saves, SERVER), { recursive: true, filter: (from) => !theirs.includes(path.normalize(from)) });
  // Its name, a string tag: written here, as the app would back up the whole copy first.
  const file = path.join(saves, SERVER, 'level.dat');
  const nbt = gunzipSync(readFileSync(file));
  const at = nbt.indexOf(Buffer.from('\x08\x00\x09LevelName', 'latin1')) + 12;
  if (at < 12) throw new Error('The level.dat names no world');
  const name = Buffer.from(SERVER);
  writeFileSync(file, gzipSync(Buffer.concat([nbt.subarray(0, at), Buffer.from([name.length >> 8, name.length & 255]), name, nbt.subarray(at + 2 + nbt.readUInt16BE(at))])));
}
for (const name of OF_OTHERS || wants('library') ? ['BuildMuseum', 'New World', '26.3'] : []) {
  cpSync(path.join(source, name), path.join(saves, name), { recursive: true });
  rmSync(path.join(saves, name, 'session.lock'), { force: true });
}

const PLAYER = '7c0b1e5a-2d3f-4a6b-8c9d-0e1f2a3b4c55';
if (existsSync(path.join(saves, 'New World'))) inventPlayer();

/** An invented player in place of the real one: every file named by a UUID, and the UUID in level.dat. */
function inventPlayer() {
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
  const run = { env: { ...process.env, CUBIT_BACKUPS: path.join(temp, 'backups') }, stdio: 'inherit' };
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
  ], run);
}

// Structures of the game itself, for the schematic library: from the test corpus (tools/structures/fetch.mjs).
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const structures = path.join(temp, 'Schematics');
mkdirSync(structures);
for (const file of STRUCTURES) cpSync(path.join(corpus, 'structures', 'vanilla', '26.3', 'data', 'minecraft', 'structure', `${file}.nbt`), path.join(structures, `${path.basename(file)}.nbt`));

const harness = await launchApp({ saves, stallSeconds: 600, settings: { structureFolder: structures } });
// The invented player's profile, as if looked up already, so the app asks Mojang nothing about it.
const skins = path.join(harness.userData, 'skins');
mkdirSync(skins, { recursive: true });
const skin = process.env.CUBIT_SHOT_SKIN ? '0'.repeat(64) : null;
if (skin) cpSync(process.env.CUBIT_SHOT_SKIN, path.join(skins, `${skin}.png`));
writeFileSync(path.join(skins, 'profiles.json'), JSON.stringify({ [PLAYER]: { name: null, skin, fetched: Date.now() } }));
try {
  const { page } = harness;
  const shot = async (name) => {
    if (!wants(name)) return;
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
  await page.waitForFunction(() => [...document.querySelectorAll('.world-card img, .world-card canvas')].length >= document.querySelectorAll('[data-world]').length, null, { timeout: 120000 }).catch(() => {});
  const drawn = async () => {
    await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? '') && !/to load/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
    await page.waitForTimeout(1500);
  };
  const field = async (name, value) => {
    const box = page.getByRole('textbox', { name, exact: true });
    await box.fill(String(value));
    await box.press('Enter');
  };
  const changes = (n) => page.waitForFunction((n) => (n ? new RegExp(`^${n} unsaved change`) : /^No unsaved/).test(document.querySelector('.world-view-edit-state .badge')?.textContent?.trim() ?? ''), n, { timeout: 40000 });
  /** Puts every list and the inspector back to their top: choosing in them scrolled them. */
  const toTop = () => page.evaluate(() => document.querySelectorAll('*').forEach((e) => { if (e.scrollTop > 0) e.scrollTop = 0; }));
  const canvasBox = () => page.locator('.world-view-canvas').boundingBox();

  if (OF_SERVER) {
    const card = page.locator(`[data-world$="${SERVER}"]`).first();
    await card.click();
    await page.waitForTimeout(2500);
    await shot('library');
    await page.evaluate(([key, value]) => localStorage.setItem(key, value), [
      `cubit.bookmarks:${await card.getAttribute('data-world')}`,
      JSON.stringify([...PLACES, TOWN_ABOVE].map(([name, x, y, z, yaw, pitch], n) => ({ id: `place${n}`, name, dimension: 'overworld', position: [x, y, z], yaw: ((180 - yaw) * Math.PI) / 180, pitch: (-pitch * Math.PI) / 180 }))),
    ]);
    await page.locator('.details-open').click();
    await drawn();
    await page.getByRole('combobox', { name: 'View distance' }).selectOption('24');
    const goTo = async (name, tab = 'History') => {
      await page.getByRole('tab', { name: 'Places' }).click();
      await page.getByRole('button', { name: `Go to ${name}`, exact: true }).click();
      await page.getByRole('tab', { name: tab }).click();
      await page.waitForTimeout(1200);
      await drawn();
    };

    // ----- The town: the README's first picture.
    const view = await canvasBox();
    await goTo('Japanese town');
    await shot('view');

    // ----- The town's houses without what is above one height.
    if (wants('cutaway')) {
      await goTo(TOWN_ABOVE[0], 'Places');
      await field('Cut height', TOWN_CUT);
      await page.waitForTimeout(1500);
      await drawn();
      await toTop();
      await shot('cutaway');
      await press('x');
    }

    // ----- The blocks of the mansion, counted.
    if (wants('count')) {
      await goTo('Mansion', 'Count');
      await press('b');
      for (const at of [[0.45, 0.6], [0.55, 0.65]]) {
        await page.mouse.move(view.x + view.width * at[0], view.y + view.height * at[1]);
        await page.waitForTimeout(400);
        await page.mouse.click(view.x + view.width * at[0], view.y + view.height * at[1]);
      }
      for (let pass = 0; pass < 2; pass += 1) for (const [name, v] of Object.entries(MANSION)) await field(name, v);
      await page.locator('.history-content').getByRole('button', { name: 'Count', exact: true }).click();
      await page.getByRole('table', { name: 'Block counts' }).waitFor({ timeout: 60000 });
      await toTop();
      await shot('count');
      await press('Escape');
      await press('l');
    }

    // ----- The saved places, at one of them.
    if (wants('places')) {
      await goTo('Cliff village', 'Places');
      await toTop();
      await shot('places');
    }

    // ----- The map over the jungle village.
    if (wants('map')) {
      await goTo('Jungle village');
      await press('Shift+M');
      await page.waitForTimeout(3000);
      await shot('map');
      await press('Shift+M');
    }

    // ----- Last, as its undone step would show in the others: a hollow dome of glass over the arena, only where there was air.
    if (wants('dome')) {
      await goTo('Colosseum');
      await press('h');
      for (const [name, v] of Object.entries(DOME)) await field(name, v);
      await page.getByRole('checkbox', { name: /^Hollow/ }).check();
      await field('Block 1', 'light_blue_stained_glass');
      await field('Global mask', 'air');
      await page.mouse.move(view.x + view.width * 0.5, view.y + view.height * 0.5);
      await page.waitForTimeout(1000);
      await page.mouse.click(view.x + view.width * 0.5, view.y + view.height * 0.5);
      await page.waitForFunction(() => /blocks/.test(document.querySelector('[aria-labelledby="edit-placed"] .edit-meta')?.textContent ?? ''), null, { timeout: 20000 });
      for (let pass = 0; pass < 2; pass += 1) for (const [name, v] of Object.entries(DOME_AT)) await field(name, v);
      await press('Control+Enter');
      await changes(1);
      // Its outline cleared, the glass itself shows.
      await page.locator('[aria-labelledby="edit-placed"]').getByRole('button', { name: 'Clear' }).click();
      await drawn();
      await toTop();
      await shot('dome');
      await press('Control+z');
      await changes(0);
      await field('Global mask', '');
      await press('l');
    }
  }

  if (OF_OTHERS) {
    if (!OF_SERVER) {
      await page.locator('[data-world$="BuildMuseum"]').first().click();
      await page.locator('.details-open').click();
      await drawn();
    }
    const canvas = await canvasBox();
    const middle = [canvas.x + canvas.width / 2, canvas.y + canvas.height / 2];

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
  }
} catch (error) {
  await harness.page.screenshot({ path: path.join(out, 'failed.png') }).catch(() => {});
  throw error;
} finally {
  await harness.close();
  rmSync(temp, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
