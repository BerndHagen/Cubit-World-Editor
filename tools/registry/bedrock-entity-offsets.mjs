// Writes how far above its feet the game stores each kind of Bedrock entity:
//
//   crates/cubit-registry/data/bedrock-<bedrock version>.entity-offsets.txt
//     `<entity type> <offset>` per line, for each type whose stored `Pos`
//     is not where the game says the entity is: the stored y minus the y of
//     its location (`Entity.location` of the Script API, its feet); a type
//     not listed is stored where it is. Lines starting with # name the types
//     the game has that could not be measured, and why.
//
// The server makes a world with the behavior pack of the gates
// (scriptProbe in tools/gate/bedrock.mjs), lists every entity type the game
// has, and summons two of each, each in a glass cell of its own on a
// platform high above the ground (a type whose name /summon does not take
// is tried without its `_v2`), in water for those that live in it, and
// slows them all so much they cannot walk. It asks the game where each entity is, twice,
// a few seconds apart, then stops: it saves. Cubit reads each entity's
// stored `Pos` by its unique id. An entity that moved between the two
// answers, or is stored elsewhere across than the game said, is not
// measured; each type's offset must be the same for all of
// its entities measured, adding it to the location's y as a float must give
// the stored y exactly (or taking it from the stored y the location's), and
// nothing else than the height may differ.
//
//   cargo build --release -p cubit-cli
//   node tools/registry/bedrock-entity-offsets.mjs [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { gameEntities, gameEntityTypes, loaded, prepare, scriptProbe, server, serverVersion } from '../gate/bedrock.mjs';
import { repo } from '../gate/lib.mjs';

const BEDROCK = '1.26.70';
const argv = process.argv.slice(2);
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
if (!version.startsWith(BEDROCK)) throw new Error(`The table is for Bedrock ${BEDROCK}; the server is ${version}`);
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const { dir, world } = prepare(out, 'bedrock-entity-offsets', version);
scriptProbe(dir, world);
const s = server(dir);
await s.until(/Server started/);
for (const rule of ['randomtickspeed 0', 'domobspawning false', 'dodaylightcycle false', 'doweathercycle false', 'mobgriefing false', 'doinsomnia false', 'dofiretick false', 'tntexplodes false']) await s.command(`gamerule ${rule}`);
await s.command('time set 18000');
// Cells of 5 x 5 blocks, 13 to a row, over 4 x 6 chunks.
const area = [0, 0, 63, 95];
await s.command(`tickingarea add ${area[0]} 0 ${area[1]} ${area[2]} 0 ${area[3]} work true`);
await loaded(s, [area]);

const types = (await gameEntityTypes(s)).filter((t) => t !== 'minecraft:player');
// Those that live in water get a cell of water.
const WATER = /cod|salmon|pufferfish|tropicalfish|squid|tadpole|nautilus|dolphin|guardian|turtle|axolotl/;
const notTaken = new Map();
let cell = 0;
const cellAt = (n) => [2 + (n % 13) * 5, 2 + Math.floor(n / 13) * 5];
for (const type of types) {
  const names = [type, type.replace(/_v2$/, '')].filter((n, i, a) => a.indexOf(n) === i);
  let summoned = 0;
  for (let copy = 0; copy < 2; copy++) {
    const [x, z] = cellAt(cell);
    if (z + 3 > area[3]) throw new Error('more entity types than cells');
    await s.command(`fill ${x - 2} 150 ${z - 2} ${x + 2} 154 ${z + 2} glass`, 15000);
    await s.command(`fill ${x - 1} 151 ${z - 1} ${x + 1} 153 ${z + 1} ${WATER.test(type) ? 'water' : 'air'}`, 15000);
    let answer = '';
    for (const name of names) {
      answer = await s.command(`summon ${name} ${x}.5 151 ${z}.5`, 15000);
      if (/successfully/i.test(answer)) break;
    }
    if (/successfully/i.test(answer)) summoned++;
    else notTaken.set(type, answer);
    cell++;
  }
  if (!summoned) cell -= 2;
}
// Items, which /summon does not make: dropped by a loot table onto a dry floor, and into water.
for (const wet of [false, true, false, true]) {
  const [x, z] = cellAt(cell++);
  await s.command(`fill ${x - 2} 150 ${z - 2} ${x + 2} 154 ${z + 2} glass`, 15000);
  await s.command(`fill ${x - 1} 151 ${z - 1} ${x + 1} 153 ${z + 1} ${wet ? 'water' : 'air'}`, 15000);
  const answer = await s.command(`loot spawn ${x}.5 151 ${z}.5 loot "entities/sheep"`, 15000);
  if (/error|unknown|syntax/i.test(answer)) throw new Error(`loot spawn refused: ${answer}`);
}
// Slowed so much they cannot walk.
await s.command('effect @e slowness 100000 255 true');
await sleep(6000);
const first = await gameEntities(s);
await sleep(4000);
const second = await gameEntities(s);
await s.stop();

const r = spawnSync(cubitExe, ['entities', world, 'all'], { encoding: 'utf8', maxBuffer: 1 << 26 });
const stored = new Map(
  r.stdout
    .split(/\r?\n/)
    .filter(Boolean)
    .map((l) => l.split('\t'))
    .map(([, type, , id, , stored]) => [id, { type, at: stored.split(' ').map(Number) }]),
);

const f = Math.fround;
const offsets = new Map();
const unmeasured = new Map();
const bad = [];
const was = new Map(first.map((e) => [e.id, e]));
for (const e of second) {
  const before = was.get(e.id);
  const disk = stored.get(e.id);
  if (!disk) {
    bad.push(`${e.type} ${e.id} not read from the saved world`);
    continue;
  }
  if (!before || before.at.some((v, i) => f(v) !== f(e.at[i]))) {
    if (!offsets.has(e.type)) unmeasured.set(e.type, 'moved between the answers');
    continue;
  }
  // Stored elsewhere across: it moved after the game answered (a swimmer the slowness does not hold).
  if (f(disk.at[0]) !== f(e.at[0]) || f(disk.at[2]) !== f(e.at[2])) {
    if (!offsets.has(e.type)) unmeasured.set(e.type, 'moved before the world was saved');
    continue;
  }
  // The game keeps floats: the offset is the short decimal that, added to the location's y or taken from the stored y as a float, gives the other exactly.
  const dy = Number((disk.at[1] - e.at[1]).toFixed(4));
  const exact = f(f(e.at[1]) + f(dy)) === f(disk.at[1]) || f(f(disk.at[1]) - f(dy)) === f(e.at[1]);
  if (!exact) bad.push(`${e.type} ${e.id}: stored y ${disk.at[1]} and location y ${e.at[1]} are not ${dy} apart as floats`);
  if (e.type === 'minecraft:item') console.log(`      item at ${e.at.join(' ')}: stored ${dy} above`);
  const seen = offsets.get(e.type);
  if (seen !== undefined && seen !== dy) bad.push(`${e.type}: offsets ${seen} and ${dy}`);
  offsets.set(e.type, dy);
  unmeasured.delete(e.type);
}
for (const t of types) if (!offsets.has(t) && !unmeasured.has(t)) unmeasured.set(t, notTaken.has(t) ? `not summoned: ${notTaken.get(t)}` : 'not found in the world when asked');
if (bad.length) {
  console.log(bad.join('\n'));
  throw new Error(`${bad.length} findings contradict a fixed offset per type; nothing written`);
}

const lines = [
  `# Bedrock ${version}: entity types the game stores above their feet, and by how much (stored Pos y minus Entity.location y).`,
  '# Written by tools/registry/bedrock-entity-offsets.mjs; a type not listed is stored at its feet.',
  ...[...offsets].filter(([, dy]) => dy !== 0).sort().map(([t, dy]) => `${t} ${dy}`),
  ...[...unmeasured].sort().map(([t, why]) => `# not measured: ${t}: ${why}`),
];
const file = path.join(repo, 'crates', 'cubit-registry', 'data', `bedrock-${BEDROCK}.entity-offsets.txt`);
writeFileSync(file, `${lines.join('\n')}\n`);
const zero = [...offsets.values()].filter((v) => v === 0).length;
console.log(`${types.length} types: ${offsets.size} measured (${offsets.size - zero} stored above their feet, ${zero} at them), ${unmeasured.size} not; ${path.relative(repo, file)}`);
