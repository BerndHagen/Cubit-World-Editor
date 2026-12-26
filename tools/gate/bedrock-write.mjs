// Blocks written into a Bedrock world by Cubit and judged by the game: the
// gate for crates/cubit-bedrock's writing (`cubit set-block` on a Bedrock
// world).
//
// The Bedrock Dedicated Server makes a world, loads the chunks of its ticking
// areas and changes each (it saves a chunk it generated only once something
// in it changed), and stops. Cubit then writes,
// in two writes (two logs of its own), into chunks the server generated:
//
// - every Java 26.3 state that is not waterlogged, each on a stone Cubit
//   writes below it, at y 200 every other column;
// - each block that can be waterlogged, waterlogged, and still and flowing
//   water and lava, floating every fourth column (their water falls and
//   spreads nowhere near the others);
// - 400 blocks into the terrain, over what the game generated there;
// - stone over a chest the server placed and filled;
// - 500 states on a stone floor at y 300, whose heights are compared with
//   the same states the server itself places beside them.
//
// The few states whose Bedrock block the game does not have are refused
// (tools/registry/bedrock-known.mjs), and nothing is written. Then: `cubit
// verify` reads every record back byte for byte; Cubit reads
// each written block as the Bedrock state the game has for its Java state,
// with water in the second layer where it was waterlogged. The server is
// started again: it must open the world without repairing its database, and
// find each written block (`testforblock`, every state; a script tells the few
// commands keep back, such as the double slabs of wool), but a state it does
// not keep when it places it itself (it fits it to what is around, or to its
// block entity): the control is the server placing each missed state in the
// same place itself, over what was there before, saving, and loading the
// world again. It places the 500
// states itself beside Cubit's and saves: each column's height must come out
// the same as the one Cubit wrote. The chest's block entity must be gone.
//
// With --negative the server and Cubit's reading are asked about the block
// above each written one, and the server places its 500 states one higher:
// every check of what was written must fail. (The heights then differ only
// for states the height map counts; most of the 500 it passes over.)
//
//   cargo build --release -p cubit-cli
//   node tools/gate/bedrock-write.mjs [--negative] [--every <n>] [--keep] [--out <folder>] [--server <version>]
//
// --every n writes and judges only every nth Java state, for a quick run.
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { blockInfo, loaded, prepare, scriptProbe, server, serverVersion, touch } from './bedrock.mjs';
import { repo } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const every = Number(opt('--every', '1'));
const version = serverVersion(opt('--server'));
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const data = path.join(repo, 'crates', 'cubit-registry', 'data');
const BEDROCK = '1.26.70';
const { dir, world } = prepare(out, 'bedrock-write', version);
scriptProbe(dir, world);
const backups = mkdtempSync(path.join(os.tmpdir(), 'cubit-gate-backups-'));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

// ----- The tables, read here on their own: every Java state, and the Bedrock state the game has for it.
const lines = (file) => readFileSync(path.join(data, file), 'utf8').split(/\r?\n/).filter((l) => l && !l.startsWith('#'));
const sortProps = (text) => {
  const m = /^([^[]+)(?:\[(.*)\])?$/.exec(text);
  return m[2] ? `${m[1]}[${m[2].split(',').sort().join(',')}]` : m[1];
};
const toBedrock = new Map();
for (const l of lines(`bedrock-${BEDROCK}.block-map.txt`)) {
  const [b, j] = l.split('\t');
  toBedrock.set(sortProps(j), b);
}
for (const l of lines(`bedrock-${BEDROCK}.java-map.txt`)) {
  const [j, b] = l.split('\t');
  toBedrock.set(sortProps(j), b);
}
const types = new Map(lines(`bedrock-${BEDROCK}.state-types.txt`).map((l) => l.split(' ')));
/** A Bedrock table key as commands write it, properties sorted. */
const command = (key) => {
  const m = /^([^[]+)(?:\[(.*)\])?$/.exec(key);
  if (!m[2]) return m[1];
  const props = m[2].split(',').map((p) => {
    const [k, v] = p.split('=');
    const kind = types.get(k);
    return `"${k}"=${kind === 'string' ? `"${v}"` : kind === 'byte' ? (v === '1' ? 'true' : 'false') : v}`;
  });
  return `${m[1]} [${props.sort().join(',')}]`;
};
/** A state as Cubit's block-at gives it, properties sorted. */
const sorted = (text) => {
  const m = /^(\S+)(?: \[(.*)\])?$/.exec(text ?? '');
  return m ? (m[2] ? `${m[1]} [${[...m[2].matchAll(/"[^"]+"=(?:"[^"]*"|[^,]+)/g)].map((p) => p[0]).sort().join(',')}]` : m[1]) : '';
};
const javaStates = [];
for (const l of lines('5141.blocks.txt')) {
  const [name, ...props] = l.split(' ');
  let states = [[]];
  for (const p of props) {
    const [k, values] = p.split('=');
    states = states.flatMap((s) => values.split('|').map((v) => [...s, `${k}=${v}`]));
  }
  for (const s of states) javaStates.push(s.length ? `${name}[${s.sort().join(',')}]` : name);
}
// The few the game does not have (tools/registry/bedrock-known.mjs): Cubit refuses them, checked below.
const notInGame = new Set(lines(`bedrock-${BEDROCK}.not-in-game.txt`));
const refusedState = javaStates.find((j) => notInGame.has(toBedrock.get(j)?.split('[')[0]));
const missing = javaStates.filter((j) => !toBedrock.has(j));
if (missing.length) throw new Error(`${missing.length} Java states without a Bedrock state, first ${missing[0]}`);
// In water: waterlogged, or a block Java keeps in water without saying so; and water and lava themselves.
const alwaysWet = (j) => /^minecraft:(kelp|kelp_plant|seagrass|tall_seagrass|bubble_column)\b/.test(j);
const wet = (j) => /waterlogged=true/.test(j) || alwaysWet(j) || /^minecraft:(water|lava)\[/.test(j);
const isAir = (j) => /^minecraft:(air|cave_air|void_air)$/.test(j);
const writable = (j) => !notInGame.has(toBedrock.get(j).split('[')[0]);
const dry = javaStates.filter((j, i) => i % every === 0 && !wet(j) && !isAir(j) && writable(j));
// Each block that can be waterlogged, once, waterlogged; every state of the blocks always in water; water and lava at each level.
const wetOnes = [...new Map(javaStates.filter((j) => /waterlogged=true/.test(j)).map((j) => [j.split('[')[0], j])).values()]
  .concat(javaStates.filter(alwaysWet))
  .concat(javaStates.filter((j) => /^minecraft:(water|lava)\[/.test(j)))
  .filter((j, i) => i % every === 0 && writable(j));

// ----- Where: every other column for the dry states, every fourth for the wet ones.
const SIDE = Math.ceil(Math.sqrt(dry.length));
const dryAt = (i) => [(i % SIDE) * 2, 200, Math.floor(i / SIDE) * 2];
const dryExtent = SIDE * 2;
const WET_X = dryExtent + 16;
const WSIDE = Math.ceil(Math.sqrt(wetOnes.length));
const wetAt = (i) => [WET_X + (i % WSIDE) * 4, 200, Math.floor(i / WSIDE) * 4];
// Heights: Cubit's 500 states at A, the server's at B, on stone floors at y 299.
const HX = WET_X + WSIDE * 4 + 16;
const heightStates = dry.filter((_, i) => i % Math.max(1, Math.floor(dry.length / 500)) === 0).slice(0, 500);
const HSIDE = Math.ceil(Math.sqrt(heightStates.length));
const aAt = (i) => [HX + (i % HSIDE) * 2, 300, Math.floor(i / HSIDE) * 2];
const bAt = (i) => [HX + (i % HSIDE) * 2, 300, HSIDE * 2 + 16 + Math.floor(i / HSIDE) * 2];
const chest = [HX, 250, HSIDE * 4 + 40];
const areas = [
  // [x1, z1, x2, z2], each at most 100 chunks.
  ...[0, 1].flatMap((i) => [0, 1].map((j) => [i * 160, j * 160, Math.min(dryExtent, i * 160 + 159), Math.min(dryExtent, j * 160 + 159)])).filter(([x1, z1]) => x1 <= dryExtent && z1 <= dryExtent),
  [WET_X, 0, WET_X + WSIDE * 4, WSIDE * 4],
  [HX, 0, HX + HSIDE * 2, HSIDE * 4 + 48],
];
if (dryExtent > 320) throw new Error(`The dry states need ${dryExtent} blocks a side; the ticking areas cover 320`);


// ----- 1. The server makes the world, and a chest with something in it.
let s = server(dir);
await s.until(/Server started/);
// Nothing grows, burns, spawns or changes with the time of day (a daylight detector's power does).
for (const rule of ['randomtickspeed 0', 'dofiretick false', 'domobspawning false', 'dodaylightcycle false', 'doweathercycle false']) await s.command(`gamerule ${rule}`);
areas.forEach(([x1, z1, x2, z2], i) => s.send(`tickingarea add ${x1} 0 ${z1} ${x2} 0 ${z2} w${i} true`));
await s.until(new RegExp(`${areas.length}/10 ticking areas in use`));
await touch(s, await loaded(s, areas));
const chestPlaced = await s.command(`setblock ${chest.join(' ')} chest`);
const chestFilled = await s.command(`replaceitem block ${chest.join(' ')} slot.container 0 diamond 5`);
await s.stop();
check('The server made the world and filled a chest', chestPlaced === 'Block placed' && /diamond|Replaced/i.test(chestFilled), `${chestPlaced}; ${chestFilled}`);

// ----- 2. Cubit writes.
const cubit = (args, input) => spawnSync(cubitExe, args, { input, encoding: 'utf8', maxBuffer: 1 << 28, env: { ...process.env, CUBIT_BACKUPS: backups } });
const read = (positions) =>
  cubit(['block-at', world, '-'], positions.map((p) => p.join(' ')).join('\n'))
    .stdout.trim()
    .split(/\r?\n/)
    .map((l) => {
      const [pos, block, bits, second, height] = l.split('\t');
      return { at: pos.split(' ').map(Number), block, bits, second, height: height === '' || height === undefined ? null : Number(height) };
    });
// Terrain positions: random, in generated chunks of the dry area, below its floor.
let seed = 4242;
const random = (lo, hi) => {
  seed = (Math.imul(seed, 1103515245) + 12345) >>> 0;
  return lo + (seed % (hi - lo + 1));
};
const drawn = Array.from({ length: 1500 }, () => [random(1, dryExtent - 1) | 1, random(-60, 120), random(1, dryExtent - 1) | 1]);
// Each place once: a second block there would be read for the first.
const terrainCandidates = [...new Map(drawn.map((at) => [at.join(' '), at])).values()];
const terrainStates = dry.filter((j) => !/door|bed\[|tall|_head|banner|sign|chest|shulker|piston/.test(j));
const terrain = read(terrainCandidates)
  .filter((r) => r.block && r.block !== 'none' && !r.block.startsWith('error') && r.block !== 'minecraft:air')
  .slice(0, 400)
  .map((r, i) => ({ at: r.at, java: terrainStates[(i * 97) % terrainStates.length], was: r.block }));
check('400 positions in the terrain to write over', terrain.length === 400, `${terrain.length}`);

const first = [...dry.flatMap((j, i) => [{ at: [dryAt(i)[0], 199, dryAt(i)[2]], java: 'minecraft:stone' }, { at: dryAt(i), java: j }])];
const second = [
  ...wetOnes.map((j, i) => ({ at: wetAt(i), java: j })),
  ...terrain,
  { at: chest, java: 'minecraft:stone' },
  ...heightStates.flatMap((j, i) => [{ at: [aAt(i)[0], 299, aAt(i)[2]], java: 'minecraft:stone' }, { at: aAt(i), java: j }]),
];
const write = (list) => cubit(['set-block', world, '-'], list.map((b) => `${b.at.join(' ')} ${b.java}`).join('\n'));
// A block the game does not have is refused, and nothing is written.
const filesBefore = readdirSync(path.join(world, 'db')).join(' ');
const refusal = write([first[0] ?? { at: dryAt(0), java: 'minecraft:stone' }, { at: dryAt(1), java: refusedState }]);
check(
  'A block the game does not have is refused, and nothing is written',
  refusal.status !== 0 && /does not have/.test(refusal.stderr + refusal.stdout) && readdirSync(path.join(world, 'db')).join(' ') === filesBefore,
  `${refusedState}: ${(refusal.stderr + refusal.stdout).trim()}`,
);
const w1 = write(first);
const w2 = write(second);
check('Cubit writes them in two writes, each backed up first', w1.status === 0 && w2.status === 0, `${w1.stdout.trim()} ${w1.stderr.trim()} | ${w2.stdout.trim()} ${w2.stderr.trim()}`);
console.log(`      db: ${readdirSync(path.join(world, 'db')).join(' ')}`);

const verify = cubit(['verify', world]);
check('cubit verify: every record writes back byte for byte after Cubit wrote', verify.status === 0, verify.status === 0 ? '' : verify.stdout.split(/\r?\n/).slice(-8).join(' | '));

// ----- 3. Cubit reads what it wrote.
const up = negative ? 1 : 0;
const written = [...first.filter((b) => b.at[1] !== 199), ...second.filter((b) => b.java !== 'minecraft:stone' || b.at === chest)];
const reads = read(written.map((b) => [b.at[0], b.at[1] + up, b.at[2]]));
const expect = (b) => command(toBedrock.get(b.java));
const misread = written.filter((b, i) => sorted(reads[i]?.block) !== sorted(expect(b)));
check(
  'Cubit reads each written block as the Bedrock state the game has for its Java state',
  misread.length === 0,
  misread.length ? `${misread.length} of ${written.length}; first ${misread[0].java} at ${misread[0].at.join(' ')}: ${reads[written.indexOf(misread[0])]?.block}, wanted ${expect(misread[0])}` : `${written.length} blocks`,
);
const wetRead = wetOnes.map((j, i) => reads[first.length / 2 + i]).filter((r, i) => /waterlogged=true/.test(wetOnes[i]) || alwaysWet(wetOnes[i]));
const dryWater = wetRead.filter((r) => !/^minecraft:water/.test(r?.second ?? ''));
check('Each waterlogged block, and each block always in water, has water in its second layer', wetRead.length > 0 && dryWater.length === 0, `${wetRead.length - dryWater.length} of ${wetRead.length}${dryWater[0] ? `; first without: ${dryWater[0].at.join(' ')} ${dryWater[0].block} / ${dryWater[0].second}` : ''}`);

// ----- 4. The server opens the world, finds every block, and places its own 500.
s = server(dir);
await s.until(/Server started/);
await loaded(s, areas);
const repaired = /repair|corrupt/i.test(s.log) || existsSync(path.join(world, 'db', 'lost'));
const answers = [];
/**
 * Whether the block `state` stands at `at`: the game's answer to
 * `testforblock`. A block commands do not know, a script looks at; one it
 * does not find either stays a syntax error, which counts against Cubit.
 */
const hidden = new Set();
const ask = async ([x, y, z], state) => {
  // A syntax error quotes only the end of the position.
  const answer = await s.command(`testforblock ${x} ${y} ${z} ${state}`, 15000, new RegExp(`(?<![\\d-])${x},${y},${z}\\b|Syntax error`));
  if (!/Syntax error/i.test(answer)) return answer;
  const there = await blockInfo(s, [x, y, z]);
  const [name, list] = state.split(/ ?\[/);
  const wanted = [...(list ?? '').matchAll(/"([^"]+)"=(?:"([^"]*)"|([\w-]+))/g)].map((m) => [m[1], m[2] ?? m[3]]);
  if (there.type !== name || wanted.some(([k, v]) => String(there.states[k]) !== v)) return `${answer} (a script finds ${there.type} ${JSON.stringify(there.states)})`;
  hidden.add(name);
  return `Successfully found the block at ${x},${y},${z}.`;
};
for (let i = 0; i < written.length; i++) {
  const b = written[i];
  answers.push(await ask([b.at[0], b.at[1] + up, b.at[2]], expect(b)));
  if (i % 5000 === 4999) console.log(`      ${i + 1} of ${written.length} asked`);
}
// The control for a block not found as written: the server places the same state itself, in the same place, among
// the same neighbours, over what was there before Cubit wrote (a skull over stone beside the sea is washed away, as
// the server's own is), and is asked about it once it has saved and loaded the world again, as Cubit's blocks were. A
// state it does not keep that way either is the game's to change: it fits it to what is around, or to its block entity.
// In the columns whose heights are compared below, which must stay Cubit's, the control is the server's own block of
// the same state beside it, placed for that comparison.
const heightIndex = new Map(heightStates.map((_, i) => [`${aAt(i)[0]} ${aAt(i)[2]}`, i]));
const controlAt = (i) => {
  const k = heightIndex.get(`${written[i].at[0]} ${written[i].at[2]}`);
  const [x, y, z] = k === undefined ? written[i].at : bAt(k);
  return [x, y + up, z];
};
const controlled = written.map((_, i) => i).filter((i) => answers[i] !== `Successfully found the block at ${written[i].at[0]},${written[i].at[1] + up},${written[i].at[2]}.`);
// As Cubit did, the server places it over what was there before: the terrain's block, else air.
for (const i of controlled) {
  if (heightIndex.has(`${written[i].at[0]} ${written[i].at[2]}`)) continue;
  await s.command(`setblock ${controlAt(i).join(' ')} ${written[i].was ?? 'air'}`);
  await s.command(`setblock ${controlAt(i).join(' ')} ${expect(written[i])}`);
}
const floor = await s.command(`fill ${HX} 299 ${HSIDE * 2 + 16} ${HX + HSIDE * 2} 299 ${HSIDE * 4 + 16} stone`);
const placedB = [];
for (let i = 0; i < heightStates.length; i++) {
  const [x, y, z] = bAt(i);
  placedB.push(await s.command(`setblock ${x} ${y + up} ${z} ${expect({ java: heightStates[i] })}`));
}
await sleep(3000);
await s.stop();
const controls = new Map();
if (controlled.length) {
  s = server(dir);
  await s.until(/Server started/);
  await loaded(s, areas);
  for (const i of controlled) {
    const [x, y, z] = controlAt(i);
    controls.set(i, (await ask([x, y, z], expect(written[i]))) === `Successfully found the block at ${x},${y},${z}.`);
  }
  await s.stop();
}
check('The server opens the world without repairing its database', !repaired, repaired ? 'it repaired it' : '');
const found = (i) => answers[i] === `Successfully found the block at ${written[i].at[0]},${written[i].at[1] + up},${written[i].at[2]}.`;
const notFound = written.map((_, i) => i).filter((i) => !found(i));
// A block not found as written counts against Cubit unless the server does not keep the state when it places it itself.
// An answer that is a syntax error means the game does not know the state Cubit wrote: always Cubit's.
const ours = notFound.filter((i) => controls.get(i) !== false || /Syntax error/i.test(answers[i]));
const theirs = notFound.filter((i) => controls.get(i) === false);
const names = [...new Set(theirs.map((i) => written[i].java.split('[')[0].replace('minecraft:', '')))];
check(
  'The server finds each written block, every state, but those it does not keep when it places them itself',
  notFound.length < written.length && ours.length === 0,
  `${written.length - notFound.length} of ${written.length} found, ${hidden.size} kinds by a script; ${theirs.length} not kept by the server either (${names.slice(0, 12).join(', ')}${names.length > 12 ? ', ...' : ''})${ours.length ? `; ${ours.length} the server keeps when it places them, first ${written[ours[0]].java} at ${written[ours[0]].at.join(' ')}: ${answers[ours[0]]}` : ''}`,
);
if (ours.length) {
  const now = read(ours.slice(0, 20).map((i) => [written[i].at[0], written[i].at[1] + up, written[i].at[2]]));
  ours.slice(0, 20).forEach((i, k) => console.log(`      missed, kept by the server: ${written[i].java} at ${written[i].at.join(' ')}: ${answers[i]}; there now: ${now[k]?.block} / ${now[k]?.second}`));
}

// ----- 5. After the server saved: the heights, the chest, the database.
const placedOk = placedB.filter((a) => a === 'Block placed').length;
// Cubit's as it wrote them: the server, loading a chunk, works some out anew (live coral's out of water).
const wrote = new Map(written.map((b, i) => [b.at.join(' '), reads[i]]));
const aRead = heightStates.map((_, i) => wrote.get(aAt(i).join(' ')));
const bRead = read(heightStates.map((_, i) => bAt(i)));
// Where the server's block is gone, its height says nothing of it: coral it
// places with nothing to hold on to breaks into water, which washes signs and
// fire beside it away.
const kept = (i) => !/^minecraft:(flowing_)?water\b/.test(bRead[i]?.block ?? '');
const washed = heightStates.filter((_, i) => placedB[i] === 'Block placed' && !kept(i)).length;
// Nor where it is a tripwire the server changed after it stored the height (it takes connections and hangs or lies):
// asked of each state alone (tools/registry/bedrock-heights.mjs), the game passes over 127 of its 128.
const rewired = (i) => /^minecraft:trip_wire\b/.test(bRead[i]?.block ?? '') && sorted(bRead[i].block) !== sorted(expect({ java: heightStates[i] }));
const wires = heightStates.filter((_, i) => placedB[i] === 'Block placed' && rewired(i)).length;
const compared = heightStates.map((j, i) => ({ j, a: aRead[i]?.height, b: bRead[i]?.height, placed: placedB[i] === 'Block placed' && kept(i) && !rewired(i) })).filter((c) => c.placed);
const differ = compared.filter((c) => c.a !== c.b);
for (const c of differ.slice(0, 10)) console.log(`      height differs: ${c.j}: Cubit ${c.a}, the game ${c.b}; there now: ${bRead[heightStates.indexOf(c.j)]?.block}`);
check(
  "Each column's height is the one the game stores for the same block",
  floor.includes('blocks filled') && compared.length >= 450 && differ.length === 0,
  `${compared.length - differ.length} of ${compared.length} (${placedOk} placed by the server, ${washed} of them washed away, ${wires} tripwires changed)${differ[0] ? `; first ${differ[0].j}: Cubit ${differ[0].a}, the game ${differ[0].b}` : ''}`,
);
const verifyAfter = cubit(['verify', world]);
check('cubit verify: every record writes back byte for byte after the server saved', verifyAfter.status === 0);
const chestNow = cubit(['block-at', world, ...chest.map((v, i) => String(i === 1 ? v + up : v))]).stdout;
check(
  'The chest the stone replaced is gone, with its block entity',
  /^Block\s+minecraft:stone\b/m.test(chestNow) && !/^Block entity/m.test(chestNow),
  chestNow.split(/\r?\n/).filter((l) => /^Block/.test(l)).join('; '),
);

const failed = results.filter((r) => !r.ok);
if (negative) {
  const mustFail = [
    'Cubit reads each written block as the Bedrock state the game has for its Java state',
    'The server finds each written block, every state, but those it does not keep when it places them itself',
    "Each column's height is the one the game stores for the same block",
  ];
  const off = results.filter((r) => mustFail.includes(r.name) === r.ok && !r.name.startsWith('Each waterlogged block') && !r.name.startsWith('The chest'));
  console.log(off.length === 0 ? `NEGATIVE OK: the ${mustFail.length} checks of what was written failed, the others passed` : `NEGATIVE WRONG: ${off.map((r) => r.name).join('; ')}`);
  process.exitCode = off.length === 0 ? 0 : 1;
} else {
  console.log(`${results.length - failed.length} of ${results.length} passed`);
  process.exitCode = failed.length === 0 ? 0 : 1;
}
rmSync(backups, { recursive: true, force: true });
if (!process.exitCode && !argv.includes("--keep")) rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
