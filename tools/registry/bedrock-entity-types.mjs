// Writes the entity types of Bedrock as Java's, for converting entities
// between the editions:
//
//   crates/cubit-registry/data/bedrock-<bedrock version>.entity-types.txt
//     One line per type, tab-separated: the Java type (`-` for one Java has
//     not), the Bedrock identifier (`-` for one Bedrock has not), the
//     Bedrock `Variant` that tells it apart where several Java types are
//     one Bedrock type (the wood of a boat; `-` otherwise), the record the
//     game stored for a new one of the type (`-` where the game makes none
//     on its own, such as a projectile), and for a new young one (`-` for a
//     type without young), in Cubit's notation.
//
// The Java types are the Java 26.4.1 server's registry (its data reports in
// the corpus). Most have the same id in both editions; RENAMED names those
// that differ, and BOATS the boats, one Bedrock `boat` or `chest_boat` of
// a wood. The Bedrock types and their records are the game's: the server
// lists every type (EntityTypes), makes one of each (`summon`, else the
// Script API's spawnEntity; an item is a stack the script drops; the types
// the list leaves out but Java has are tried too), each in a stone box of
// its own (water in it for those that live in water), and when it has saved and stopped Cubit reads
// every entity record (`cubit entities <world> all records`). Young ones
// are each type made again with the events that make one young
// (`minecraft:entity_born`, `minecraft:as_baby`), kept where the game
// stored them young (`IsBaby`). A type the
// game makes none of on its own is kept, without a record: Cubit converts
// to it only what it carries already.
//
// The boats' variant numbers are the order of woods the Bedrock add-on
// documentation gives, poplar last; the game's boat definition sets none,
// so tools/gate/bedrock-entity-convert.mjs has the game break each converted
// boat and drop its wood. A painting, a leash knot and a falling block the
// game makes only where they belong (KNOWN): Bedrock has them, without a
// record here.
//
//   cargo build --release -p cubit-cli
//   node tools/registry/bedrock-entity-types.mjs [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { gameEntityTypes, loaded, prepare, scriptProbe, server, serverVersion, touch } from '../gate/bedrock.mjs';
import { corpus, repo } from '../gate/lib.mjs';

const BEDROCK = '1.26.70';
const JAVA = '26.4.1';
const argv = process.argv.slice(2);
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
if (!version.startsWith(BEDROCK)) throw new Error(`The table is for Bedrock ${BEDROCK}; the server is ${version}`);
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

/** Java types Bedrock names otherwise. */
const RENAMED = {
  'minecraft:villager': 'minecraft:villager_v2',
  'minecraft:zombie_villager': 'minecraft:zombie_villager_v2',
  'minecraft:zombified_piglin': 'minecraft:zombie_pigman',
  'minecraft:end_crystal': 'minecraft:ender_crystal',
  'minecraft:evoker': 'minecraft:evocation_illager',
  'minecraft:evoker_fangs': 'minecraft:evocation_fang',
  'minecraft:experience_orb': 'minecraft:xp_orb',
  'minecraft:experience_bottle': 'minecraft:xp_bottle',
  'minecraft:eye_of_ender': 'minecraft:eye_of_ender_signal',
  'minecraft:firework_rocket': 'minecraft:fireworks_rocket',
  'minecraft:fishing_bobber': 'minecraft:fishing_hook',
  'minecraft:trident': 'minecraft:thrown_trident',
  'minecraft:tropical_fish': 'minecraft:tropicalfish',
  'minecraft:breeze_wind_charge': 'minecraft:breeze_wind_charge_projectile',
  'minecraft:wind_charge': 'minecraft:wind_charge_projectile',
};
/** The woods of boats, in the order of Bedrock's boat variants. */
const WOODS = ['oak', 'spruce', 'birch', 'jungle', 'acacia', 'dark_oak', 'mangrove', 'bamboo', 'cherry', 'pale_oak', 'poplar'];
/** Bedrock types of Java's ids that the game makes only where they belong (a painting on a wall, a knot on a fence, a block falling). */
const KNOWN = ['minecraft:painting', 'minecraft:leash_knot', 'minecraft:falling_block'];
const BOATS = {};
for (const [n, wood] of WOODS.entries()) {
  BOATS[wood === 'bamboo' ? 'minecraft:bamboo_raft' : `minecraft:${wood}_boat`] = ['minecraft:boat', n];
  BOATS[wood === 'bamboo' ? 'minecraft:bamboo_chest_raft' : `minecraft:${wood}_chest_boat`] = ['minecraft:chest_boat', n];
}

const javaTypes = Object.keys(JSON.parse(readFileSync(path.join(corpus, 'reports', JAVA, 'reports', 'registries.json'), 'utf8'))['minecraft:entity_type'].entries).filter((t) => t !== 'minecraft:player');

// ----- The game makes one of each.
const { dir, world } = prepare(out, 'bedrock-entity-types', version);
scriptProbe(dir, world);
const s = server(dir);
await s.until(/Server started/);
for (const r of ['domobspawning false', 'dodaylightcycle false', 'doweathercycle false', 'mobgriefing false', 'doentitydrops false', 'domobloot false']) await s.command(`gamerule ${r}`);
await s.command('tickingarea add 0 0 0 159 0 159 work true');
const chunks = await loaded(s, [[0, 0, 159, 159]]);
const listed = (await gameEntityTypes(s)).filter((t) => t !== 'minecraft:player');
// Types the list leaves out that Java has under the same id or a rename: the game makes them on its own (an item, a painting).
const extra = [...new Set([...javaTypes.map((j) => RENAMED[j] ?? BOATS[j]?.[0] ?? j)])].filter((b) => !listed.includes(b));
// Those that change on their own in a few seconds last (piglins and hoglins turn into zombified ones in the
// Overworld, TNT explodes), so the save comes before they do.
const LAST = ['minecraft:hoglin', 'minecraft:piglin', 'minecraft:piglin_brute', 'minecraft:tnt'];
const WATER = ['minecraft:cod', 'minecraft:salmon', 'minecraft:pufferfish', 'minecraft:tropicalfish', 'minecraft:squid', 'minecraft:glow_squid', 'minecraft:tadpole', 'minecraft:dolphin', 'minecraft:axolotl', 'minecraft:guardian', 'minecraft:elder_guardian', 'minecraft:nautilus', 'minecraft:zombie_nautilus', 'minecraft:drowned', 'minecraft:turtle'];
const candidates = [...listed, ...extra].sort();
const types = [...candidates.filter((t) => !LAST.includes(t)), ...candidates.filter((t) => LAST.includes(t))];
await s.command('tickingarea add 160 0 0 319 0 159 babies true');
const babyChunks = await loaded(s, [[160, 0, 319, 159]]);
/** A stone box at x z (out of the sun: skeletons burn; water inside for those that live in it; none for a ghast, too big). */
const box = async (t, x, z) => {
  if (t !== 'minecraft:ghast') await s.command(`fill ${x - 3} 151 ${z - 3} ${x + 3} 155 ${z + 3} stone hollow`, 15000);
  if (WATER.includes(t)) await s.command(`fill ${x - 2} 152 ${z - 2} ${x + 2} 154 ${z + 2} water`, 15000);
};
const made = new Map();
/** One of type t, grown, in the first area's slot i: by `summon`, else the Script API. */
const grown = async (t, i) => {
  const [x, z] = [4 + (i % 16) * 9, 4 + Math.floor(i / 16) * 9];
  await box(t, x, z);
  const short = t.replace('minecraft:', '');
  let how = null;
  // Three: the game makes some kinds young at random (a donkey, a piglin), and a grown one is wanted.
  for (const name of [short, short.replace(/_v2$/, '')]) {
    if (/successfully/i.test(await s.command(`summon ${name} ${x} 152 ${z}`, 15000))) {
      how = `summon ${name}`;
      for (let more = 0; more < 2; more++) await s.command(`summon ${name} ${x} 152 ${z}`, 15000);
      break;
    }
  }
  if (!how) {
    const key = `CUBIT spawn ${t} `;
    const line = await s.command(`scriptevent cubit:spawn ${t} ${x} 152 ${z}`, 15000, new RegExp(key));
    const answer = JSON.parse(line.slice(line.indexOf(key) + key.length));
    if (!answer.error) how = 'spawnEntity';
  }
  made.set(t, how);
};
/** One of type t made young, in the second area's slot i, by the events that make one young
 * (`minecraft:entity_born`, and `minecraft:as_baby` for the zombies'); those the game made young are kept. */
const young = async (t, i) => {
  const [x, z] = [164 + (i % 16) * 9, 4 + Math.floor(i / 16) * 9];
  await box(t, x, z);
  const short = t.replace('minecraft:', '');
  for (const name of [short, short.replace(/_v2$/, '')]) {
    for (const event of ['minecraft:entity_born', 'minecraft:as_baby']) {
      if (/successfully/i.test(await s.command(`summon ${name} ${x} 152 ${z} 0 0 ${event}`, 15000))) return;
    }
  }
};
// The young first, then the grown, each with the kinds that change in seconds last, so the save comes before they do.
const steady = types.filter((t) => !LAST.includes(t));
const quick = types.filter((t) => LAST.includes(t));
for (const [n, t] of steady.entries()) await young(t, n);
for (const [n, t] of steady.entries()) await grown(t, n);
// Every chunk touched first, so the server saves it; then the quick kinds, and the save at once.
await touch(s, chunks);
await touch(s, babyChunks);
for (const [n, t] of quick.entries()) await young(t, steady.length + n);
for (const [n, t] of quick.entries()) await grown(t, steady.length + n);
await s.stop();

// ----- What it stored.
const dump = spawnSync(cubitExe, ['entities', world, 'all', 'records'], { encoding: 'utf8', maxBuffer: 1 << 28 }).stdout.split(/\r?\n/);
const records = new Map();
const babies = new Map();
for (let n = 1; n < dump.length; n++) {
  if (!dump[n].startsWith('record\t')) continue;
  const id = dump[n - 1].split('\t')[1];
  // The first of a type, made by Cubit's request: not one a mob dropped or a spawner made.
  const record = dump[n].slice('record\t'.length);
  const x = Number(dump[n - 1].split('\t')[2]?.split(' ')[0]);
  // A young one of the second area, made by the events.
  if (x >= 160) {
    if (/IsBaby: 1b/.test(record) && !babies.has(id)) babies.set(id, record);
    continue;
  }
  // A grown one: a zombie the game made young by chance is not the type's new one.
  if (!records.has(id) && !/IsBaby: 1b/.test(record)) records.set(id, record);
}

// A kind that is only ever young (a tadpole): its young one is its new one.
for (const [id, record] of babies) if (!records.has(id)) records.set(id, record);
const rows = [];
const problems = [];
for (const j of javaTypes.sort()) {
  const [b, variant] = BOATS[j] ?? [RENAMED[j] ?? j, null];
  // A rename names a Bedrock type even where the game lists none and keeps none for long (evoker fangs).
  if (!listed.includes(b) && !records.has(b) && !Object.values(RENAMED).includes(b) && !KNOWN.includes(b)) {
    rows.push([j, '-', '-', '-', '-']);
    continue;
  }
  rows.push([j, b, variant ?? '-', records.get(b) ?? '-', babies.get(b) ?? '-']);
}
for (const b of types.filter((t) => listed.includes(t) || records.has(t))) {
  if (!rows.some((r) => r[1] === b)) rows.push(['-', b, '-', records.get(b) ?? '-', babies.get(b) ?? '-']);
}
for (const [j, b] of Object.entries(RENAMED)) if (!listed.includes(b) && !records.has(b)) console.log(`      ${j} is ${b} in Bedrock, which the game neither lists nor keeps for long`);
if (problems.length) throw new Error(problems.join('\n'));
const file = path.join(repo, 'crates', 'cubit-registry', 'data', `bedrock-${BEDROCK}.entity-types.txt`);
writeFileSync(
  file,
  `${[
    `# Bedrock ${version} and Java ${JAVA}: each entity type, the Bedrock variant that tells Java's apart, and the record the game stored for a new one. Written by tools/registry/bedrock-entity-types.mjs.`,
    '# Java type (- none), Bedrock identifier (- none), variant (-), a new one as the game stored it (- none made), a new young one (- none)',
    ...rows.map((r) => r.join('\t')),
  ].join('\n')}\n`,
);
const both = rows.filter((r) => r[0] !== '-' && r[1] !== '-');
console.log(`${both.length} Java types with a Bedrock type (${both.filter((r) => r[3] !== '-').length} with a record), ${rows.filter((r) => r[1] === '-').length} Java has only, ${rows.filter((r) => r[0] === '-').length} Bedrock has only`);
console.log(`listed but not made: ${listed.filter((t) => !records.has(t)).join(' ')}`);
console.log(`young ones: ${[...babies.keys()].length}: ${[...babies.keys()].join(' ')}`);
console.log(path.relative(repo, file));
