// The entities of a Bedrock world, read by Cubit and judged by the game: the
// gate for crates/cubit-bedrock/src/actors.rs.
//
// The Bedrock Dedicated Server makes a world with a behavior pack whose
// script lists every entity the game has loaded (gameEntities in
// bedrock.mjs: kind, unique id, position, rotation, name tag), and in three
// loads of the world puts entities into it: armor stands turned each their
// own way, minecarts on rails, boats, end crystals, and mobs each in a
// glass cell of its own so it cannot walk off, some with name tags (spaces
// and letters beyond ASCII among them); in the Overworld, the Nether and the
// End. After each load the server stops, and Cubit reads the world from
// disk (`cubit entities`):
//
// - every entity the game listed, and no other, in its dimension, its kind,
//   unique id and name tag the game's, standing where the game says (each
//   coordinate the same float; a mob within its cell): its stored position
//   less the height the game stores its kind above its feet (minecarts
//   0.35, boats 0.375; tools/registry/bedrock-entity-offsets.mjs);
// - each entity's storage key is its unique id's two halves, the high one
//   negated, and the high half is the load's: -1 for the entities of the
//   first load, -2 of the second, -3 of the third;
// - the entities of earlier loads keep their ids in later ones;
// - `cubit verify` writes every record back byte for byte, every chunk's
//   list names entities that have records, each once, and none is in no
//   list.
//
// With --negative Cubit reads the world as the first load left it while
// the checks look for what the third made: they fail.
//
//   cargo build --release -p cubit-cli
//   node tools/gate/bedrock-entities.mjs [--negative] [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { cpSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { gameEntities, loaded, prepare, scriptProbe, server, serverVersion } from './bedrock.mjs';
import { repo } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const { dir, world } = prepare(out, 'bedrock-entities', version);

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// What does not walk: it stays where it was put, to the float.
const STILL = new Set(['minecraft:armor_stand', 'minecraft:minecart', 'minecraft:chest_minecart', 'minecraft:hopper_minecart', 'minecraft:tnt_minecart', 'minecraft:boat', 'minecraft:chest_boat', 'minecraft:ender_crystal']);
const MOBS = ['cow', 'pig', 'sheep', 'villager', 'zombie', 'skeleton', 'creeper', 'wolf', 'fox', 'rabbit', 'goat', 'cat', 'armadillo', 'zombie_villager', 'husk', 'stray', 'witch', 'pillager'];
const NAMES = ['Daisy', 'Old Tom', 'Größe Grün', 'Ünïcødé ★', ''];
const DIMENSIONS = { overworld: 'Overworld', nether: 'Nether', the_end: 'End' };

/** Commands for a platform of glass at y 150 of a box, run in `dimension`. */
const inDimension = (dimension, command) => (dimension === 'overworld' ? command : `execute in ${dimension} run ${command}`);

/** Commands that put load `load`'s entities in, each at a place of its own. */
function placements(load) {
  const commands = [];
  const z0 = 4 + load * 16;
  // Overworld: still things on the platform, mobs in cells.
  for (let i = 0; i < 8; i++) commands.push(`summon armor_stand ${2 + i * 3}.5 151 ${z0}.5 ${i * 45 - 180 + load * 7} 0 minecraft:entity_spawned "${NAMES[(i + load) % NAMES.length]}"`.replace(' ""', ''));
  for (let i = 0; i < 3; i++) {
    commands.push(`setblock ${2 + i * 3} 151 ${z0 + 3} rail`);
    commands.push(`summon ${['minecart', 'chest_minecart', 'hopper_minecart'][i]} ${2 + i * 3}.5 151 ${z0 + 3}.5`);
  }
  commands.push(`summon boat 14.5 151 ${z0 + 3}.5 ${load * 30} 0`);
  commands.push(`summon ender_crystal 18.5 151 ${z0 + 3}.5`);
  if (load === 1) {
    MOBS.forEach((mob, i) => {
      const x = 2 + (i % 9) * 3;
      const z = z0 + 6 + Math.floor(i / 9) * 3;
      commands.push(`fill ${x - 1} 151 ${z - 1} ${x + 1} 153 ${z + 1} glass`);
      commands.push(`fill ${x} 151 ${z} ${x} 152 ${z} air`);
      const name = NAMES[i % NAMES.length];
      commands.push(`summon ${mob} ${x}.5 151 ${z}.5 ${i * 20} 0 minecraft:entity_spawned${name ? ` "${name}"` : ''}`);
    });
  }
  // The Nether and the End: armor stands, named.
  for (const dimension of ['nether', 'the_end']) {
    for (let i = 0; i < 2; i++) commands.push(inDimension(dimension, `summon armor_stand ${2 + i * 3}.5 151 ${z0}.5 ${i * 90} 0 minecraft:entity_spawned "${dimension} ${load}.${i}"`));
  }
  return commands;
}

const floatSame = (a, b) => Math.fround(a) === Math.fround(b);
const hex8 = (id) => {
  // The storage key of a unique id: the high half negated, then the low half, each big-endian.
  const v = BigInt.asUintN(64, BigInt(id));
  const high = Number(v >> 32n) | 0;
  const low = Number(v & 0xffffffffn) >>> 0;
  return (((-high) >>> 0).toString(16).padStart(8, '0') + low.toString(16).padStart(8, '0'));
};
const highHalf = (id) => Number(BigInt.asIntN(64, BigInt(id)) >> 32n);

function cubitEntities(folder) {
  const r = spawnSync(cubitExe, ['entities', folder, 'all'], { encoding: 'utf8', maxBuffer: 1 << 26 });
  if (r.status !== 0 && r.status !== 1) throw new Error(`cubit entities failed: ${r.stderr}`);
  return r.stdout
    .split(/\r?\n/)
    .filter(Boolean)
    .map((l) => {
      const [dimension, type, at, id, key, stored, chunk, name] = l.split('\t');
      return { dimension, type, at: at.split(' ').map(Number), id, key, stored: stored.split(' ').map(Number), chunk, name: name ?? '' };
    });
}

/** Cubit's reading of `folder` against what the game told: one line of findings each. */
function compare(game, read) {
  const byId = new Map(read.map((e) => [e.id, e]));
  const wrong = [];
  for (const g of game) {
    const c = byId.get(g.id);
    if (!c) {
      wrong.push(`${g.type} ${g.id} not read`);
      continue;
    }
    byId.delete(g.id);
    const still = STILL.has(g.type);
    const near = c.at.every((v, i) => (still ? floatSame(v, g.at[i]) : Math.abs(v - g.at[i]) < 1));
    if (c.type !== g.type || c.dimension !== DIMENSIONS[g.dimension] || c.name !== g.name || !near) {
      wrong.push(`${g.type} ${g.id} "${g.name}" in ${g.dimension} at ${g.at.join(' ')}: read ${c.type} "${c.name}" in ${c.dimension} at ${c.at.join(' ')}`);
    }
  }
  for (const c of byId.values()) wrong.push(`${c.type} ${c.id} read, not in the game`);
  return wrong;
}

// ----- The three loads.
scriptProbe(dir, world);
const told = [];
const loadIds = [];
let afterFirst = null;
for (const load of [1, 2, 3]) {
  console.log(`- load ${load}`);
  const before = load === 1 ? new Set() : new Set(told[load - 2].map((e) => e.id));
  const s = server(dir);
  await s.until(/Server started/);
  if (load === 1) {
    for (const rule of ['randomtickspeed 0', 'domobspawning false', 'dodaylightcycle false', 'doweathercycle false', 'mobgriefing false', 'doinsomnia false', 'dofiretick false']) await s.command(`gamerule ${rule}`);
    await s.command('time set 18000');
    for (const dimension of ['overworld', 'nether', 'the_end']) {
      await s.command(inDimension(dimension, `tickingarea add 0 0 0 47 0 63 gate_${dimension} true`));
    }
    await loaded(s, [[0, 0, 47, 63]]);
    for (const dimension of ['overworld', 'nether', 'the_end']) {
      await s.command(inDimension(dimension, 'fill 0 150 0 47 150 63 glass'), 30000);
      await s.command(inDimension(dimension, 'fill 0 151 0 47 160 63 air'), 30000);
    }
  } else {
    await loaded(s, [[0, 0, 47, 63]]);
    // The game reads the entities of the earlier loads with the ids they were saved with.
    const again = await gameEntities(s);
    const kept = [...before].filter((id) => again.some((e) => e.id === id));
    check(`Load ${load}: the game reads every entity of the earlier loads with its id`, kept.length === before.size, `${kept.length} of ${before.size}`);
  }
  for (const c of placements(load)) {
    const answer = await s.command(c, 15000);
    if (/error|unknown|syntax|cannot|invalid/i.test(answer)) throw new Error(`the server refused ${c}: ${answer}`);
  }
  await sleep(4000);
  const game = await gameEntities(s);
  told.push(game);
  loadIds.push(game.filter((e) => !before.has(e.id)).map((e) => e.id));
  await s.stop();
  if (load === 1) {
    afterFirst = path.join(dir, 'worlds', 'gate-after-load-1');
    rmSync(afterFirst, { recursive: true, force: true });
    cpSync(world, afterFirst, { recursive: true });
  }
  const read = cubitEntities(negative && load === 3 ? afterFirst : world);
  const wrong = compare(game, read);
  const dims = [...new Set(game.map((e) => e.dimension))].sort().join(', ');
  check(`Load ${load}: Cubit reads every entity the game has, and no other, each its kind, id, name tag, dimension and place`, wrong.length === 0 && game.length > 0, wrong.length ? `${wrong.length} wrong, first ${wrong.slice(0, 3).join('; ')}` : `${game.length} entities in ${dims}`);
  const badKeys = read.filter((e) => e.key !== hex8(e.id));
  check(`Load ${load}: each storage key is its entity's unique id, the high half negated`, badKeys.length === 0 && read.length > 0, badKeys[0] ? `${badKeys.length}, first ${badKeys[0].id} keyed ${badKeys[0].key}` : `${read.length} keys`);
}

// ----- The ids of each load.
const highs = loadIds.map((ids) => [...new Set(ids.map(highHalf))]);
check('The entities made in load n have the high half -n: the world start count of the load', highs.every((h, i) => h.length === 1 && h[0] === -(i + 1)), highs.map((h, i) => `load ${i + 1}: ${h.join(' ')}`).join('; '));

const v = spawnSync(cubitExe, ['verify', negative ? afterFirst : world], { encoding: 'utf8' });
const entityLine = /(\d+)\s+Entities\b/.exec(v.stdout)?.[1];
check(
  "cubit verify: every record writes back byte for byte, every chunk's list names entities that have records, each once",
  v.status === 0 && !/Entities in no chunk's list/.test(v.stdout) && Number(entityLine) === told[2].length,
  `${entityLine} entities; ${v.stdout.trim().split(/\r?\n/).pop()}`,
);

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
if (negative) {
  console.log(failed > 0 ? 'Negative run: the checks failed, as they must.' : 'Negative run: nothing failed, so the checks prove nothing.');
  process.exit(failed > 0 ? 0 : 1);
}
process.exit(failed > 0 ? 1 : 0);
