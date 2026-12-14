// Writes what a Bedrock entity is like in the states Cubit converts into,
// as the game makes them:
//
//   crates/cubit-registry/data/bedrock-<bedrock version>.entity-states.txt
//     Tab-separated lines of two kinds.
//
//     `record`, the identifier, the state and the record the game stored
//     for a new grown one in that state, in Cubit's notation: a villager of
//     each profession (`profession:farmer`, made by the event that makes
//     it one, `minecraft:become_farmer`; a nitwit, which no event makes,
//     the first grown one of 48 villagers the game made as it makes them
//     where they spawn), a slime and a magma cube of each
//     size (`size:1`, `size:2`, `size:4`, made by `spawn_small` and so on).
//
//     `event`, the identifier, the state (`tamed`, `saddled`, `chested`),
//     the event that puts an entity in it, the component groups the event
//     adds and removes (comma-separated, from the game's definition of the
//     entity, layered as bedrock-entity-groups.mjs layers them), and the
//     values the game stored differently for one it was given (`{}` for
//     none): for each such type the server makes three, gives the third the
//     event (`event entity`), and the values are those in which the third
//     differs from both others while those two agree, all but where it
//     stands and its id.
//
// An event whose definition is more than groups added and removed (chosen
// at random, or only where a filter holds) is not taken, and is named.
//
//   cargo build --release -p cubit-cli
//   node tools/registry/bedrock-entity-states.mjs [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { existsSync, readdirSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { loaded, prepare, server, serverVersion, touch } from '../gate/bedrock.mjs';
import { corpus, repo } from '../gate/lib.mjs';
import { brarchive } from './brarchive.mjs';

const BEDROCK = '1.26.70';
const argv = process.argv.slice(2);
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
if (!version.startsWith(BEDROCK)) throw new Error(`The table is for Bedrock ${BEDROCK}; the server is ${version}`);
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

// ----- The game's definitions, layered (as bedrock-entity-groups.mjs).
const packs = path.join(corpus, 'bedrock', 'servers', version, 'behavior_packs');
const versionOf = (name) => (name === 'vanilla' ? [0] : name.slice('vanilla_'.length).split('.').map(Number));
const older = (a, b) => {
  const [x, y] = [versionOf(a), versionOf(b)];
  for (let i = 0; i < Math.max(x.length, y.length); i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) - (y[i] ?? 0);
  return 0;
};
const definitions = new Map();
for (const layer of readdirSync(packs).filter((d) => /^vanilla(_\d+(\.\d+)*)?$/.test(d)).sort(older)) {
  const archive = path.join(packs, layer, '__brarchive', 'entities.brarchive');
  if (!existsSync(archive)) continue;
  for (const [, text] of brarchive(archive)) {
    const e = JSON.parse(text)['minecraft:entity'];
    if (e?.description?.identifier) definitions.set(e.description.identifier, e);
  }
}

/** The groups an event adds and removes, where it does only that (steps of a sequence included); else null. */
function plainEvent(event) {
  const steps = event.sequence ?? [event];
  const add = [];
  const remove = [];
  for (const step of steps) {
    const keys = Object.keys(step).filter((k) => k !== 'play_sound' && k !== 'emit_vibration');
    if (keys.some((k) => k !== 'add' && k !== 'remove')) return null;
    add.push(...(step.add?.component_groups ?? []));
    remove.push(...(step.remove?.component_groups ?? []));
  }
  return { add, remove };
}

const STATES = [
  ['tamed', (events) => (events['minecraft:on_tame'] ? 'minecraft:on_tame' : null)],
  ['saddled', (events, id) => ['minecraft:on_saddled', `minecraft:${id.slice(10)}_saddled`].find((e) => events[e]) ?? null],
  ['chested', (events) => (events['minecraft:on_chest'] ? 'minecraft:on_chest' : null)],
];
const events = [];
const skipped = [];
for (const [id, e] of definitions) {
  for (const [state, which] of STATES) {
    const name = which(e.events ?? {}, id);
    if (!name) continue;
    const plain = plainEvent(e.events[name]);
    if (plain) events.push({ id, state, name, ...plain });
    else skipped.push(`${id} ${name}`);
  }
}
const PROFESSIONS = ['farmer', 'fisherman', 'shepherd', 'fletcher', 'librarian', 'cartographer', 'cleric', 'armorer', 'weaponsmith', 'toolsmith', 'butcher', 'leatherworker', 'mason', 'unskilled'];
// The game's own spelling of the shepherd's event.
const becomes = (p) => `minecraft:become_${p === 'shepherd' ? 'sheperd' : p}`;
const SIZES = [['spawn_small', 1], ['spawn_medium', 2], ['spawn_large', 4]];
const records = [
  ...PROFESSIONS.map((p) => ({ id: 'minecraft:villager_v2', summon: 'villager', state: `profession:${p}`, event: becomes(p) })),
  ...['slime', 'magma_cube'].flatMap((t) => SIZES.map(([event, size]) => ({ id: `minecraft:${t}`, summon: t, state: `size:${size}`, event }))),
];
for (const r of records) if (!definitions.get(r.id)?.events?.[r.event]) throw new Error(`${r.id} has no event ${r.event}`);

// ----- The game makes them.
const { dir, world } = prepare(out, 'bedrock-entity-states', version);
const s = server(dir);
await s.until(/Server started/);
for (const r of ['domobspawning false', 'dodaylightcycle false', 'doweathercycle false', 'mobgriefing false']) await s.command(`gamerule ${r}`);
await s.command('tickingarea add 0 0 0 159 0 159 work true');
const chunks = await loaded(s, [[0, 0, 159, 159]]);
let cell = 0;
/** A stone box of its own, and its middle. */
const box = async () => {
  const [x, z] = [4 + (cell % 16) * 9, 4 + Math.floor(cell / 16) * 9];
  cell++;
  await s.command(`fill ${x - 3} 151 ${z - 3} ${x + 3} 155 ${z + 3} stone hollow`, 15000);
  return [x, z];
};
const run = async (c) => {
  const a = await s.command(c, 15000);
  if (/error|unknown|syntax|cannot|invalid|unable|no targets/i.test(a)) throw new Error(`the server refused ${c}: ${a}`);
};
const summonOf = (id) => ({ 'minecraft:villager_v2': 'villager', 'minecraft:zombie_villager_v2': 'zombie_villager' })[id] ?? id.slice(10);
// A grown one where the type has an event for it.
const grown = (id) => ['minecraft:spawn_adult', 'minecraft:spawn_wild_adult'].find((e) => definitions.get(id)?.events?.[e]) ?? 'minecraft:entity_spawned';
for (const [n, r] of records.entries()) {
  const [x, z] = await box();
  await run(`summon ${r.summon} ${x} 152 ${z} 0 0 ${r.event} R${n}`);
}
const NITWITS = 48;
for (let n = 0; n < NITWITS; n++) {
  const [x, z] = await box();
  await run(`summon villager ${x} 152 ${z} 0 0 minecraft:entity_spawned N${n}`);
}
for (const [n, e] of events.entries()) {
  for (const k of ['A', 'B', 'C']) {
    const [x, z] = await box();
    await run(`summon ${summonOf(e.id)} ${x} 152 ${z} 0 0 ${grown(e.id)} E${n}${k}`);
  }
  await run(`event entity @e[name=E${n}C] ${e.name}`);
}
await new Promise((r) => setTimeout(r, 3000));
await touch(s, chunks);
await s.stop();

// ----- What it stored.
const dump = spawnSync(cubitExe, ['entities', world, 'all', 'records'], { encoding: 'utf8', maxBuffer: 1 << 28 }).stdout.split(/\r?\n/);
const byName = new Map();
for (let n = 1; n < dump.length; n++) {
  if (!dump[n].startsWith('record\t')) continue;
  const name = dump[n - 1].split('\t').at(-1);
  if (name) byName.set(name, dump[n].slice('record\t'.length));
}
/** The top-level values of a record in Cubit's notation, by key: split at the top level's commas. */
function fields(record) {
  const body = record.slice(1, -1);
  const out = new Map();
  let depth = 0;
  let quoted = false;
  let start = 0;
  for (let i = 0; i <= body.length; i++) {
    const c = body[i];
    if (quoted) {
      if (c === '\\') i++;
      else if (c === '"') quoted = false;
      continue;
    }
    if (c === '"') quoted = true;
    else if (c === '{' || c === '[') depth++;
    else if (c === '}' || c === ']') depth--;
    else if ((c === ',' || i === body.length) && depth === 0) {
      const part = body.slice(start, i).trim();
      const colon = part.indexOf(': ');
      if (colon > 0) out.set(part.slice(0, colon), part.slice(colon + 2));
      start = i + 1;
    }
  }
  return out;
}
// Where it stands, its id and what the game's own bookkeeping keeps; the name Cubit gave it.
const VOLATILE = new Set(['Pos', 'Rotation', 'Motion', 'UniqueID', 'internalComponents', 'OnGround', 'FallDistance', 'CustomName', 'CustomNameVisible', 'definitions', 'TimeStamp', 'LastDimensionId']);
const rows = [];
const problems = [];
for (const [n, r] of records.entries()) {
  const record = byName.get(`R${n}`);
  if (!record) problems.push(`${r.id} ${r.state}: the game stored none`);
  else rows.push(['record', r.id, r.state, record.replace(/, CustomName: "R\d+"/, '').replace(/CustomName: "R\d+", /, '')]);
}
const nitwit = Array.from({ length: NITWITS }, (_, n) => byName.get(`N${n}`)).find((r) => r && r.includes('"+nitwit"') && r.includes('"+adult"'));
if (nitwit) rows.push(['record', 'minecraft:villager_v2', 'profession:nitwit', nitwit.replace(/, CustomName: "N\d+"/, '').replace(/CustomName: "N\d+", /, '')]);
else problems.push(`none of ${NITWITS} villagers was a grown nitwit`);
for (const [n, e] of events.entries()) {
  const [a, b, c] = ['A', 'B', 'C'].map((k) => byName.get(`E${n}${k}`));
  if (!a || !b || !c) {
    problems.push(`${e.id} ${e.state}: the game stored ${[a, b, c].filter(Boolean).length} of 3`);
    continue;
  }
  const [fa, fb, fc] = [a, b, c].map(fields);
  const set = [...fc].filter(([k, v]) => !VOLATILE.has(k) && fa.get(k) === fb.get(k) && fa.get(k) !== v).map(([k, v]) => `${k}: ${v}`);
  rows.push(['event', e.id, e.state, e.name, e.add.join(','), e.remove.join(','), `{${set.join(', ')}}`]);
}
rows.sort((x, y) => x.slice(0, 3).join('\t').localeCompare(y.slice(0, 3).join('\t')));
const file = path.join(repo, 'crates', 'cubit-registry', 'data', `bedrock-${BEDROCK}.entity-states.txt`);
writeFileSync(
  file,
  `${[
    `# Bedrock ${version}: entities in the states Cubit converts into, as the game makes them. Written by tools/registry/bedrock-entity-states.mjs.`,
    '# record, identifier, state, record; event, identifier, state, event, groups added, groups removed, values set',
    ...rows.map((r) => r.join('\t')),
  ].join('\n')}\n`,
);
console.log(`${rows.length} rows; ${path.relative(repo, file)}`);
if (skipped.length) console.log(`Not taken (more than groups added and removed): ${skipped.join('; ')}`);
if (problems.length) {
  console.log(problems.join('\n'));
  process.exit(1);
}
