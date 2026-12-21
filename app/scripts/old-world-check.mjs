// A world of Minecraft 1.8 or older in the built app: one this check writes
// as 1.7 stored it, with no data version anywhere, items by number and its
// player in players/<name>.dat.
//
// The library says which Minecraft it is of, and of the worlds of Beta and
// Alpha that they are read only.
// Opened, the view draws its land and starts in the open, though a block of
// leaves stands where the camera would be. World data lists the player by
// name, with what they carry by its names of today; the item picker offers
// what 1.7 has. Their health and an item are changed and saved, and the file
// read without Cubit has them as 1.7 keeps them, all else as it was. A world
// of Beta, its chunks in .mcr files, and one of Alpha, a file for each chunk,
// open as well and stay as they are.
//
//   node scripts/old-world-check.mjs [output folder]
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { gunzipSync, gzipSync } from 'node:zlib';

import { readNbt } from '../../tools/gate/mca.mjs';
import { byte, double, float, int, ints, list, long, nbt, region, short } from '../../tools/gate/nbt-write.mjs';
import { launchApp, resize, stepDone } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-old-world-check'));
mkdirSync(out, { recursive: true });
const results = [];
const check = (name, ok, detail = '') => {
  results.push(ok);
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
  stepDone(name);
};

// ----- The world: 8 by 8 chunks of grass on stone, leaves in the air above the spawn.
const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-old-saves-'));
const world = path.join(saves, 'Old World');
mkdirSync(path.join(world, 'region'), { recursive: true });
mkdirSync(path.join(world, 'players'));
const SPAWN = [64, 64, 64];
const section = (y, blockAt) => {
  const blocks = Buffer.alloc(4096);
  for (let i = 0; i < 4096; i++) blocks[i] = blockAt(i & 15, y * 16 + (i >> 8), (i >> 4) & 15);
  return { Y: byte(y), Blocks: blocks, Data: Buffer.alloc(2048), BlockLight: Buffer.alloc(2048), SkyLight: Buffer.alloc(2048, 255) };
};
const chunk = (cx, cz) => ({
  Level: {
    xPos: int(cx), zPos: int(cz), LastUpdate: long(1), TerrainPopulated: byte(1), LightPopulated: byte(1),
    HeightMap: ints(Array(256).fill(64)), Biomes: Buffer.alloc(256, 1),
    Sections: list(
      ...[0, 1, 2].map((y) => section(y, () => 1)),
      section(3, (_x, y) => (y === 63 ? 2 : 3)),
      // Leaves 20 blocks above the ground and 12 thick, where the camera starts.
      ...(cx === 4 && cz === 4 ? [section(5, (_x, y) => (y >= 84 ? 18 : 0))] : []),
    ),
    TileEntities: list(), Entities: list({ id: 'Pig', Pos: list(double(cx * 16 + 8), double(64), double(cz * 16 + 8)), Motion: list(double(0), double(0), double(0)), Rotation: list(float(0), float(0)), Health: short(10) }),
  },
});
writeFileSync(path.join(world, 'region', 'r.0.0.mca'), region(Array.from({ length: 64 }, (_, i) => [i % 8, i >> 3, chunk(i % 8, i >> 3)])));
const level = (version) => gzipSync(nbt({ Data: { LevelName: 'Old World', version: int(version), RandomSeed: long(5), SpawnX: int(SPAWN[0]), SpawnY: int(SPAWN[1]), SpawnZ: int(SPAWN[2]), Time: long(6000), DayTime: long(6000), GameType: int(0), LastPlayed: long(1_400_000_000_000) } }));
writeFileSync(path.join(world, 'level.dat'), level(19133));
writeFileSync(
  path.join(world, 'players', 'Steve.dat'),
  gzipSync(nbt({
    Pos: list(double(66.5), double(64), double(66.5)), Motion: list(double(0), double(0), double(0)), Rotation: list(float(0), float(0)), Dimension: int(0), Health: short(18), HealF: float(17.5), foodLevel: int(20),
    Inventory: list(...[[0, 276, 5], [1, 35, 14], [2, 373, 16389], [100, 301, 0]].map(([slot, id, damage]) => ({ Slot: byte(slot), id: short(id), Damage: short(damage), Count: byte(1) }))),
    EnderItems: list(),
  })),
);
/** A chunk as Minecraft before 1.2 kept it: 128 layers, column by column, of grass on stone. */
const layered = (cx, cz) => {
  const blocks = Buffer.alloc(32768);
  for (let i = 0; i < 32768; i++) blocks[i] = (i & 127) === 63 ? 2 : (i & 127) < 63 ? 1 : 0;
  return { Level: { xPos: int(cx), zPos: int(cz), LastUpdate: long(1), TerrainPopulated: byte(1), Blocks: blocks, Data: Buffer.alloc(16384), BlockLight: Buffer.alloc(16384), SkyLight: Buffer.alloc(16384, 255), HeightMap: Buffer.alloc(256, 64), TileEntities: list(), Entities: list() } };
};
const beta = path.join(saves, 'Beta World');
mkdirSync(path.join(beta, 'region'), { recursive: true });
writeFileSync(path.join(beta, 'level.dat'), level(19132));
writeFileSync(path.join(beta, 'region', 'r.0.0.mcr'), region(Array.from({ length: 64 }, (_, i) => [i % 8, i >> 3, layered(i % 8, i >> 3)])));
const alpha = path.join(saves, 'Alpha World');
for (let i = 0; i < 64; i++) {
  const [x, z] = [i % 8, i >> 3];
  mkdirSync(path.join(alpha, x.toString(36), z.toString(36)), { recursive: true });
  writeFileSync(path.join(alpha, x.toString(36), z.toString(36), `c.${x.toString(36)}.${z.toString(36)}.dat`), gzipSync(nbt(layered(x, z))));
}
writeFileSync(path.join(alpha, 'level.dat'), gzipSync(nbt({ Data: { RandomSeed: long(5), SpawnX: int(64), SpawnY: int(64), SpawnZ: int(64), Time: long(1), LastPlayed: long(1_280_000_000_000), SizeOnDisk: long(0) } })));
const files = () => {
  const all = new Map();
  const walk = (d) => {
    for (const e of readdirSync(d, { withFileTypes: true })) {
      const p = path.join(d, e.name);
      if (e.isDirectory()) walk(p);
      else if (e.name !== 'session.lock') all.set(path.relative(saves, p), readFileSync(p));
    }
  };
  walk(saves);
  return all;
};
const before = files();

const harness = await launchApp({ saves, stallSeconds: 240 });
const { page, consoleErrors } = harness;
const shot = (name) => page.screenshot({ path: path.join(out, `${name}.png`) });
const text = async (selector) => (await page.locator(selector).first().innerText().catch(() => '')).replace(/\s+/g, ' ').trim();
const pick = async (folder) => {
  await page.locator(`[data-world="${folder.replace(/\\/g, '\\\\')}"]`).first().click();
  await page.locator('.details-open').waitFor({ timeout: 20000 });
};

try {
  await resize(page, 1600, 900);
  await pick(world);
  const details = await text('aside.details');
  check('The library says what it is of', /1\.8 or older/.test(details) && /None, from before 1\.9/.test(details) && !/read only/.test(details), details.slice(0, 220));
  await page.locator('.details-open').click();
  const drawn = await page
    .waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 240000 })
    .then(() => true, () => false);
  await page.waitForTimeout(3000);
  await shot('view');
  const footer = await text('.world-view-status');
  check('The view draws its land', drawn && /Drawn with the 1\.13\.2 /.test(footer), footer.slice(0, 120));
  const height = Number(/^-?[\d.]+ (-?[\d.]+) /.exec(footer)?.[1] ?? NaN);
  check('It starts in the open, above the leaves at the spawn', height >= 99, `height ${height}`);

  await page.getByRole('button', { name: /^World data/ }).click();
  const steve = page.locator('.world-data:not(.chunk-data) button').filter({ hasText: /^Steve/ }).first();
  await steve.waitFor({ timeout: 20000 });
  await steve.click();
  await page.waitForTimeout(1500);
  const slots = await page.locator('.world-data:not(.chunk-data)').evaluate((e) => [...e.querySelectorAll('[title], [aria-label]')].map((x) => `${x.getAttribute('title') ?? ''} ${x.getAttribute('aria-label') ?? ''}`).join(' | '));
  const named = ['Diamond Sword', 'Red Wool', 'Splash Potion', 'Leather Boots'].filter((n) => !new RegExp(n, 'i').test(slots));
  check('The player is listed by name, with their items by the names of today', named.length === 0, named.length ? `missing ${named.join(', ')} in ${slots.slice(0, 300)}` : '');
  await shot('player');
  const data = page.locator('.world-data:not(.chunk-data)');
  const health = data.getByRole('textbox', { name: 'Health', exact: true });
  await health.fill('7.5');
  await health.press('Enter');
  await data.locator('[aria-label*="Red Wool"], [title*="Red Wool"]').first().dblclick();
  const picker = page.getByRole('dialog');
  await picker.waitFor({ timeout: 10000 });
  const search = picker.getByRole('textbox').first();
  const found = async (words) => {
    await search.fill(words);
    await page.waitForTimeout(400);
    return (await picker.innerText()).replace(/\s+/g, ' ');
  };
  const [trident, shield, clock] = [await found('trident'), await found('shield'), await found('clock')];
  check('The picker offers what 1.7 has, and nothing later', !/Trident/.test(trident) && !/Shield/.test(shield) && /Clock/.test(clock), `${trident.slice(0, 80)} / ${shield.slice(0, 80)} / ${clock.slice(0, 80)}`);
  await shot('picker');
  await picker.getByText('Clock', { exact: true }).first().dblclick();
  if (await picker.isVisible().catch(() => false)) await picker.getByRole('button', { name: /^(Put|Choose|Set)/ }).first().click().catch(() => {});
  await shot('player-changed');
  await data.getByRole('button', { name: /^Save/ }).first().click();
  const saved = await page.waitForFunction(() => /Saved|Written/.test(document.querySelector('.world-data:not(.chunk-data) .world-data-saved')?.textContent ?? ''), null, { timeout: 60000 }).then(() => true, () => false);
  await shot('player-saved');
  const kept = readNbt(gunzipSync(readFileSync(path.join(world, 'players', 'Steve.dat'))));
  const slot = (n) => kept.Inventory.find((i) => i.Slot === n);
  check('Saved as 1.7 keeps it: the health twice, the clock by its number', saved && kept.HealF === 7.5 && kept.Health === 8 && slot(1)?.id === 347, JSON.stringify({ saved, HealF: kept.HealF, Health: kept.Health, slot: slot(1) }));
  check('The rest of the player is as it was', kept.foodLevel === 20 && slot(0)?.id === 276 && slot(0)?.Damage === 5 && slot(2)?.id === 373 && slot(2)?.Damage === 16389 && slot(100)?.id === 301 && kept.Inventory.length === 4, JSON.stringify(kept.Inventory));
  await page.locator('.world-data:not(.chunk-data) .world-data-toolbar').getByRole('button', { name: 'World' }).click();
  await page.getByRole('button', { name: 'Library' }).first().click();

  for (const [name, folder] of [['Beta', beta], ['Alpha', alpha]]) {
    await pick(folder);
    check(`The library says that a world of ${name} is read only`, /read only/.test(await text('aside.details')));
    await page.locator('.details-open').click();
    const shown = await page
      .waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 120000 })
      .then(() => true, () => false);
    await page.waitForTimeout(1500);
    const status = await text('.world-view-status');
    check(`A world of ${name} opens and shows its 64 chunks`, shown && /of 64 columns/.test(status), status.slice(0, 120));
    await shot(name.toLowerCase());
    await page.getByRole('button', { name: 'Library' }).first().click();
  }
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await shot('error').catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
await harness.close();
const after = files();
const changed = [...after].filter(([f, b]) => !before.get(f)?.equals(b)).map(([f]) => f);
check("Nothing else in the worlds' folders changed", changed.length === 1 && /Steve\.dat$/.test(changed[0]) && after.size === before.size, changed.slice(0, 5).join(', '));
rmSync(saves, { recursive: true, force: true });
console.log(`${results.filter(Boolean).length} of ${results.length} passed`);
process.exit(results.every(Boolean) ? 0 : 1);
