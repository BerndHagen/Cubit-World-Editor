// Writes which Bedrock blocks the game leaves out of a chunk's height map,
// asked of the game itself, so Cubit keeps the height map as the game would
// when it writes blocks:
//
//   crates/cubit-registry/data/bedrock-<bedrock version>.height-skip.txt
//     A Bedrock block per line that the height map passes over, as light
//     passes through it: `minecraft:short_grass`. Water in a position's
//     second layer counts; Cubit's writer counts it too.
//
// The Bedrock Dedicated Server of the corpus makes a world and lays a stone
// floor at y 299, high above its terrain; on it, every other column, it
// places each Bedrock state of the block map at y 300 (water and lava held
// in by four stones). Once it has saved and stopped, Cubit reads each
// column's height from the chunk's Data3D record: above 300, the state
// counts; 300, the game passed over it. A state that is not there as
// placed is judged while the same block is there: the game works the
// height out as it places a block and keeps it when it fits the block's
// state to its place, such as a fence's connections; a column where it
// broke or became another block is not judged. A block takes the verdict of most of its judged
// states; one with none is named at the end of the output and counted.
// The world is kept: --world judges it again without the server.
//
//   cargo build --release -p cubit-cli
//   node tools/registry/bedrock-heights.mjs [--out <folder>] [--server <version>] [--world <folder>] [--only <block>,<block>...]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { prepare, server, serverVersion } from '../gate/bedrock.mjs';
import { repo } from '../gate/lib.mjs';

const BEDROCK = '1.26.70';
const argv = process.argv.slice(2);
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
if (!version.startsWith(BEDROCK)) throw new Error(`The tables are for Bedrock ${BEDROCK}; the server is ${version}`);
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const data = path.join(repo, 'crates', 'cubit-registry', 'data');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ----- The states: every Bedrock state of the block map, as commands write them.
const types = new Map(
  readFileSync(path.join(data, `bedrock-${BEDROCK}.state-types.txt`), 'utf8')
    .split(/\r?\n/)
    .filter(Boolean)
    .map((l) => l.split(' ')),
);
const all = readFileSync(path.join(data, `bedrock-${BEDROCK}.block-map.txt`), 'utf8')
  .split(/\r?\n/)
  .filter(Boolean)
  .map((l) => l.split('\t')[0]);
// With --only, the blocks named; what the file says of the others stays.
const only = opt('--only')?.split(',').map((n) => `minecraft:${n}`);
const states = only ? all.filter((k) => only.includes(k.split('[')[0])) : all;
const command = (key) => {
  const m = /^([^[]+)(?:\[(.*)\])?$/.exec(key);
  if (!m[2]) return m[1];
  const props = m[2].split(',').map((p) => {
    const [k, v] = p.split('=');
    const kind = types.get(k);
    if (!kind) throw new Error(`${key}: no kind for ${k}`);
    const value = kind === 'string' ? `"${v}"` : kind === 'byte' ? (v === '1' ? 'true' : 'false') : v;
    return `"${k}"=${value}`;
  });
  return `${m[1]} [${props.join(',')}]`;
};
/** A state as Cubit's block-at writes it, as the tables key it: `name[k=v,...]`, sorted, bytes as 0 and 1. */
const tableKey = (text) => {
  const m = /^(\S+)(?: \[(.*)\])?$/.exec(text ?? '');
  if (!m || m[1] === 'none' || m[1].startsWith('error')) return null;
  if (!m[2]) return m[1];
  const props = [...m[2].matchAll(/"([^"]+)"=("([^"]*)"|[^,]+)/g)].map((p) => `${p[1]}=${p[3] ?? (p[2] === 'true' ? '1' : p[2] === 'false' ? '0' : p[2])}`);
  return `${m[1]}[${props.sort().join(',')}]`;
};
const liquid = (key) => /^minecraft:(flowing_)?(water|lava)\b/.test(key);

// Every other column of a square: neighbours never touch.
const SIDE = Math.ceil(Math.sqrt(states.length));
const at = (i) => [(i % SIDE) * 2, 300, Math.floor(i / SIDE) * 2];
const extent = SIDE * 2;
const BAND = 64;

// The second pass: what broke on the stone, again on grass, with stone on its four sides to hang on.
const SECOND_X = extent + 32;

// With --world, a world this script left before is judged again; its second pass is placed if it is not there yet.
const given = opt('--world');
const { dir, world } = given ? { dir: path.dirname(path.dirname(path.resolve(given))), world: path.resolve(given) } : prepare(out, 'bedrock-heights', version);
if (!given) await placeFirst();

async function start() {
  const s = server(dir);
  await s.until(/Server started/);
  for (const rule of ['randomtickspeed 0', 'dofiretick false', 'domobspawning false', 'dodaylightcycle false', 'doweathercycle false']) {
    await s.command(`gamerule ${rule}`);
  }
  return s;
}

async function placeFirst() {
  const s = await start();
  const bands = Math.ceil(extent / BAND);
  for (let b = 0; b < bands; b++) s.send(`tickingarea add 0 0 ${b * BAND} ${extent} 0 ${Math.min(extent, (b + 1) * BAND - 1)} h${b} true`);
  await s.until(new RegExp(`${bands}/10 ticking areas in use`));
  await sleep(30000);
  for (let b = 0; b < bands; b++) {
    const answer = await s.command(`fill 0 299 ${b * BAND} ${extent} 299 ${Math.min(extent, (b + 1) * BAND - 1)} stone`);
    if (!/blocks filled/.test(answer)) throw new Error(`The floor: ${answer}`);
  }
  const refused = [];
  for (let i = 0; i < states.length; i++) {
    const [x, y, z] = at(i);
    if (liquid(states[i])) for (const [dx, dz] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) await s.command(`setblock ${x + dx} ${y} ${z + dz} stone`);
    const answer = await s.command(`setblock ${x} ${y} ${z} ${command(states[i])}`);
    if (answer !== 'Block placed') refused.push(`${states[i]}: ${answer}`);
    if (i % 2000 === 0) console.log(`  ${i} of ${states.length} placed`);
  }
  await sleep(5000);
  await s.stop();
  console.log(`First pass: ${states.length - refused.length} of ${states.length} placed${refused.length ? `; refused, first: ${refused.slice(0, 3).join(' | ')}` : ''}`);
}

async function placeSecond(list, where) {
  const s = await start();
  const last = where(list.length - 1);
  s.send(`tickingarea add ${SECOND_X - 2} 0 -2 ${SECOND_X + 120} 0 ${last[2] + 2} h2nd true`);
  await s.until(/ticking areas in use/);
  await sleep(20000);
  for (let i = 0; i < list.length; i++) {
    const [x, y, z] = where(i);
    await s.command(`setblock ${x} ${y - 1} ${z} grass_block`);
    for (const [dx, dz] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) await s.command(`setblock ${x + dx} ${y} ${z + dz} stone`);
    await s.command(`setblock ${x} ${y} ${z} ${command(list[i])}`);
  }
  await sleep(5000);
  await s.stop();
}

/** Each column judged by the state placed there, while that block is still there. */
function judge(list, where, verdict) {
  const r = spawnSync(cubitExe, ['block-at', world, '-'], { input: list.map((_, i) => where(i).join(' ')).join('\n'), encoding: 'utf8', maxBuffer: 1 << 28 });
  const lines = r.stdout.trim().split(/\r?\n/);
  if (lines.length !== list.length) throw new Error(`cubit block-at answered ${lines.length} of ${list.length}: ${r.stderr}`);
  const left = [];
  const why = new Map();
  lines.forEach((l, i) => {
    const [, block, , , height] = l.split('\t');
    const there = tableKey(block);
    if (!there || there.split('[')[0] !== list[i].split('[')[0]) {
      left.push(list[i]);
      const kind = block === 'minecraft:air' ? 'air' : block === 'none' ? 'no chunk' : 'another block';
      const seen = why.get(kind) ?? { n: 0, examples: [] };
      seen.n += 1;
      if (seen.examples.length < 4) seen.examples.push(`${list[i]} -> ${block}`);
      why.set(kind, seen);
      return;
    }
    verdict.set(list[i], Number(height) > where(i)[1]);
  });
  for (const [kind, { n, examples }] of why) console.log(`  ${n} ${kind}: ${examples.join(' | ')}`);
  return left;
}

// ----- Cubit reads what the game saved.
// Each column is judged by the state placed there, while that block is still there: the game works the height out
// as it places a block, and keeps it when it then fits the block's state to its place (a fence's or a tripwire's
// connections); a tripwire placed with some connections counts, and stays counted with the connections it is given.
// Where another block or air is there, the placed one broke or became something else: the column is not judged.
const verdict = new Map();
const left = judge(states, at, verdict);
console.log(`First pass: ${verdict.size} judged, ${left.length} not there as placed`);
const SECOND_SIDE = 40;
const secondAt = (i) => [SECOND_X + (i % SECOND_SIDE) * 3, 300, Math.floor(i / SECOND_SIDE) * 3];
if (left.length) {
  const probe = spawnSync(cubitExe, ['block-at', world, secondAt(0).join(' ').split(' ')[0], '299', '0'], { encoding: 'utf8' }).stdout;
  if (!/grass_block/.test(probe)) await placeSecond(left, secondAt);
  const before = verdict.size;
  const still = judge(left, secondAt, verdict);
  console.log(`Second pass, on grass with stone around: ${verdict.size - before} judged, ${still.length} not there as placed`);
}
const unjudged = states.length - verdict.size;

// ----- Blocks the game does not keep where they are placed (they need what they belong to: a banner its block
// entity, a lit torch or repeater its power, a live coral its water) take the verdict of the block they are a form of.
// The worlds the game made agree: their wall banners are passed over, as standing banners are.
const COUNTERPART = {
  'minecraft:wall_banner': 'minecraft:standing_banner',
  'minecraft:unlit_redstone_torch': 'minecraft:redstone_torch',
  'minecraft:powered_repeater': 'minecraft:unpowered_repeater',
  'minecraft:soul_fire': 'minecraft:fire',
  'minecraft:tube_coral': 'minecraft:brain_coral',
  'minecraft:tube_coral_wall_fan': 'minecraft:dead_tube_coral_wall_fan',
  'minecraft:lit_furnace': 'minecraft:furnace',
  'minecraft:lit_blast_furnace': 'minecraft:blast_furnace',
  'minecraft:lit_smoker': 'minecraft:smoker',
  'minecraft:lit_redstone_lamp': 'minecraft:redstone_lamp',
  'minecraft:flowing_water': 'minecraft:water',
  'minecraft:flowing_lava': 'minecraft:lava',
};

// ----- By block: a block whose judged states agree is named once.
const nameOf = (key) => key.split('[')[0];
const byName = new Map();
for (const key of states) byName.set(nameOf(key), [...(byName.get(nameOf(key)) ?? []), key]);
const skip = [];
const notJudged = [];
for (const [name, keys] of byName) {
  const judged = keys.filter((k) => verdict.has(k));
  if (judged.length === 0) {
    const of = COUNTERPART[name];
    const theirs = of && states.filter((k) => nameOf(k) === of && verdict.has(k));
    if (theirs?.length) {
      if (theirs.every((k) => !verdict.get(k))) skip.push(name);
      else if (theirs.some((k) => !verdict.get(k))) throw new Error(`${of}, the counterpart of ${name}, is judged both ways`);
    } else notJudged.push(name);
    continue;
  }
  // Where a block's states disagree, the majority stands: the splits seen (a few lever and tripwire states) follow
  // no pattern and do not come out the same when the game places the state again, as tools/gate/bedrock-write.mjs
  // found for a lever, so they are the order the game updates its height map in, not the state's.
  const passed = judged.filter((k) => !verdict.get(k));
  if (passed.length * 2 > judged.length) skip.push(name);
  if (passed.length > 0 && passed.length < judged.length) {
    const minority = passed.length * 2 > judged.length ? judged.length - passed.length : passed.length;
    console.log(`  ${name}: ${minority} of ${judged.length} states judged the other way, the majority stands`);
  }
}
const file = path.join(data, `bedrock-${BEDROCK}.height-skip.txt`);
if (only) skip.push(...readFileSync(file, 'utf8').split(/\r?\n/).filter((n) => n && !only.includes(n)));
skip.sort();
writeFileSync(file, `${skip.join('\n')}\n`);
console.log(`${path.relative(repo, file)}: ${skip.length} lines`);
if (notJudged.length) console.log(`Not judged, counted (full blocks, or blocks no world keeps): ${notJudged.join(', ')}`);
if (!given) console.log(`The world is kept, to judge again with --world: ${world}`);
