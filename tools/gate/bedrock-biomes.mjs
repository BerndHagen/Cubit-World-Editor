// Biomes set in a Bedrock world through a stage, as the app sets them,
// saved, and judged by the game: the gate for writing Bedrock biomes.
//
// The Bedrock Dedicated Server makes a world with a behavior pack whose
// script tells the game's own biome of any block (scriptProbe in
// bedrock.mjs, the Script API's Dimension.getBiome), loads and changes each
// chunk of a ticking area, and tells the biomes of every box the gate looks
// at. Then, through the app's native module (bedrock-biomes-edit.mjs): each
// of the 62 Java biomes Bedrock has set in a cell of its own, a box that
// does not lie on cell borders, a cell high above the land (the sub-chunks
// above it stored as 'the same as below'), stone and a biome in one chunk
// (heights and biomes share its Data3D record), the void refused, and Save.
//
// Judged: `cubit verify` reads every record back byte for byte; Cubit reads
// each cell's biome number. The server opens the world without repairing
// its database and tells, for every block of each cell, one biome; a
// different one for each Bedrock number; and the Java biome's own name
// wherever the game has a biome of that name. Around the cells and above the
// high one, every block keeps the biome number stored before the edits, and
// the game tells the biomes stored there. (Not the biomes the game told
// before: it still changes a few while it finishes generating, after it
// answered, as at 91 64 0 of this seed.) Then it saves each changed chunk
// again: Cubit reads the same biomes, so the game kept what it read.
//
// With --negative the edits are discarded: the checks of what they did fail.
//
//   cargo build --release -p cubit-cli; (cd app; npm run native)
//   node tools/gate/bedrock-biomes.mjs [--negative] [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { at3, scriptProbe, biomesIn, gameBiomes, loaded, prepare, server, serverVersion, touch } from './bedrock.mjs';
import { nativeModule, repo } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
if (!existsSync(nativeModule)) throw new Error(`${nativeModule} is missing; run npm run native in app/`);
const { dir, world } = prepare(out, 'bedrock-biomes', version);
const env = { ...process.env, CUBIT_BACKUPS: path.join(dir, 'backups'), CUBIT_STAGES: path.join(dir, 'stages') };

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

// ----- The plan. Bedrock numbers as Cubit writes them: the table it reads Bedrock biomes with.
const numberOf = new Map(
  readFileSync(path.join(repo, 'crates', 'cubit-registry', 'data', 'bedrock-1.26.70.biome-map.txt'), 'utf8')
    .split(/\r?\n/)
    .filter(Boolean)
    .map((l) => [l.split(' ')[1], Number(l.split(' ')[0])]),
);
const box = (from, size = [4, 4, 4]) => ({ from, to: from.map((v, i) => v + size[i] - 1) });
/** Each cell the gate writes: the box of its blocks and its Java biome. */
const cells = [...numberOf.keys()].map((biome, i) => ({ ...box([(i % 8) * 12, 64, Math.floor(i / 8) * 12]), biome }));
// Off the 4 x 4 x 4 grid Java kept biomes in before 26.4: these blocks change and none beside them.
cells.push({ ...box([101, 201, 101], [2, 3, 5]), biome: 'minecraft:desert' });
// High above the land, where the sub-chunks above are stored as 'the same as below'.
cells.push({ ...box([0, 200, 100]), biome: 'minecraft:jungle' });
// Stone and a biome in one chunk.
cells.push({ ...box([104, 68, 104]), biome: 'minecraft:cherry_grove' });
const fills = [{ from: [104, 70, 104], to: [107, 70, 107], block: 'stone' }];
/** Boxes the edits must leave as they were: beside and below each grid cell, and the high cell's sub-chunks above. */
const untouched = [
  ...cells.slice(0, numberOf.size).flatMap((c) => [box([c.from[0] + 4, 64, c.from[2]]), box([c.from[0], 60, c.from[2]])]),
  box([0, 208, 100], [4, 32, 4]),
  ...[[100, 201, 101], [103, 201, 101]].map((at) => box(at, [1, 3, 5])),
  ...[[101, 200, 101], [101, 204, 101]].map((at) => box(at, [2, 1, 5])),
  ...[[101, 201, 100], [101, 201, 106]].map((at) => box(at, [2, 3, 1])),
];
const planFile = path.join(dir, 'plan.json');
writeFileSync(
  planFile,
  JSON.stringify({ fills, biomes: cells, refused: ['minecraft:the_void'] }),
);
const area = [0, 0, 111, 111];

// ----- 1. The server makes the world, and tells the biomes the gate looks at.
scriptProbe(dir, world);
let s = server(dir);
await s.until(/Server started/);
for (const rule of ['randomtickspeed 0', 'dofiretick false', 'domobspawning false', 'dodaylightcycle false', 'doweathercycle false']) await s.command(`gamerule ${rule}`);
s.send(`tickingarea add ${area[0]} 0 ${area[1]} ${area[2]} 0 ${area[3]} work true`);
await s.until(/1\/10 ticking areas in use/);
const chunks = await loaded(s, [area]);
await touch(s, chunks);
const names = await gameBiomes(s);
const baseline = [];
for (const b of cells) baseline.push(await biomesIn(s, b.from, b.to));
await s.stop();
/** The biome number Cubit reads at every block of `boxes`, box after box. */
const numbersIn = (boxes) => {
  const positions = boxes.flatMap((b) => {
    const out = [];
    for (let x = b.from[0]; x <= b.to[0]; x++) for (let y = b.from[1]; y <= b.to[1]; y++) for (let z = b.from[2]; z <= b.to[2]; z++) out.push(`${x} ${y} ${z}`);
    return out;
  });
  const numbers = spawnSync(cubitExe, ['block-at', world, '-'], { input: positions.join('\n'), encoding: 'utf8', maxBuffer: 1 << 26 }).stdout.trim().split(/\r?\n/).map((l) => l.split('\t')[5]);
  return positions.map((p, i) => [p, numbers[i]]);
};
const storedBefore = numbersIn(untouched);
check('The server made the world, and its script tells the game\'s biomes', names.length > 50 && baseline.every((m) => m.size > 0), `${names.length} biomes in the game`);

// ----- 2. The edits, through the app's native module.
const edit = spawnSync(process.execPath, [path.join(path.dirname(fileURLToPath(import.meta.url)), 'bedrock-biomes-edit.mjs'), nativeModule, world, planFile, ...(negative ? ['--negative'] : [])], { encoding: 'utf8', env });
console.log(edit.stdout.trimEnd());
check('Every biome is staged and saved as the app does', edit.status === 0 && /saved: \{"operations":\d+/.test(edit.stdout), edit.status === 0 ? '' : edit.stderr.split(/\r?\n/).slice(-4).join(' | '));
check('The void, which Bedrock does not have, is refused before it is done', /minecraft:the_void: refused: Bedrock has no biome/.test(edit.stdout));
check('cubit verify: every record writes back byte for byte after the save', spawnSync(cubitExe, ['verify', world], { encoding: 'utf8' }).status === 0);

// ----- 3. What Cubit reads: each cell's eight corners.
const corners = (c) => [0, 1, 2, 3, 4, 5, 6, 7].map((k) => [k & 1 ? c.to[0] : c.from[0], k & 2 ? c.to[1] : c.from[1], k & 4 ? c.to[2] : c.from[2]]);
const cubitReads = () => {
  const positions = cells.flatMap(corners);
  const lines = spawnSync(cubitExe, ['block-at', world, '-'], { input: positions.map((p) => p.join(' ')).join('\n'), encoding: 'utf8', maxBuffer: 1 << 26 }).stdout.trim().split(/\r?\n/);
  return cells.filter((c, i) => lines.slice(i * 8, i * 8 + 8).some((l) => Number(l.split('\t')[5]) !== numberOf.get(c.biome)));
};
const misread = cubitReads();
check('Cubit reads each cell\'s Bedrock number at its corners', misread.length === 0, misread.length ? `${misread.length} cells, first ${misread[0].biome} at ${misread[0].from}` : `${cells.length} cells`);

// ----- 4. The game judges.
s = server(dir);
await s.until(/Server started/);
await loaded(s, [area]);
const repaired = /repair|corrupt/i.test(s.log) || existsSync(path.join(world, 'db', 'lost'));
const told = [];
for (const c of cells) told.push(await biomesIn(s, c.from, c.to));
const after = [];
for (const b of untouched) after.push(await biomesIn(s, b.from, b.to));
const storedAfter = numbersIn(untouched);
const stone = await s.command(`testforblock 105 70 105 stone`, 15000, at3(105, 70, 105));
check('The server opens the world without repairing its database', !repaired);
const mixed = cells.filter((_, i) => told[i].size !== 1);
check('The game has one biome for every block of each cell', mixed.length === 0, mixed.length ? `${mixed.length} cells, first ${mixed[0].biome}: ${[...told[cells.indexOf(mixed[0])]].join(' ')}` : '');
const gameName = (i) => [...told[i].keys()][0];
const byNumber = new Map();
cells.forEach((c, i) => byNumber.set(numberOf.get(c.biome), [...(byNumber.get(numberOf.get(c.biome)) ?? []), gameName(i)]));
const sameNumberSplit = [...byNumber].filter(([, g]) => new Set(g).size !== 1);
const gameNames = [...byNumber.values()].map((g) => g[0]);
const distinct = new Set(gameNames).size === gameNames.length;
const wrongName = cells.filter((c, i) => names.includes(c.biome) && gameName(i) !== c.biome);
const renamed = cells.slice(0, numberOf.size).filter((c, i) => !names.includes(c.biome)).map((c) => `${c.biome.replace('minecraft:', '')}=${gameName(cells.indexOf(c))?.replace('minecraft:', '')}`);
check(
  'The game tells a different biome for each Bedrock number, and the Java biome\'s own name wherever the game has a biome of that name',
  sameNumberSplit.length === 0 && distinct && wrongName.length === 0,
  `${byNumber.size} numbers, ${new Set(gameNames).size} biomes told; ${wrongName.length ? `wrong: ${wrongName.map((c) => `${c.biome} told ${gameName(cells.indexOf(c))}`).slice(0, 4).join(', ')}; ` : ''}named otherwise in Bedrock: ${renamed.join(', ')}`,
);
const changedFromBaseline = cells.filter((c, i) => gameName(i) !== [...baseline[i].keys()][0] || baseline[i].size > 1).length;
check('The cells\' biomes changed from those the game made', changedFromBaseline >= cells.length - 4, `${changedFromBaseline} of ${cells.length}`);
const kept = storedAfter.filter(([, n], i) => n !== storedBefore[i][1]);
check('Beside, below and above the cells every block keeps the biome number stored before', kept.length === 0 && storedAfter.length === storedBefore.length && storedAfter.every(([, n]) => n !== undefined && n !== ''), kept.length ? `${kept.length} blocks, first ${kept[0][0]}: ${storedBefore[storedAfter.indexOf(kept[0])][1]} -> ${kept[0][1]}` : `${storedAfter.length} blocks`);
// Named by the game as each number's cell is: boxes holding numbers no cell has are left out.
const nameOf = new Map([...byNumber].map(([n, g]) => [String(n), g[0]]));
let offset = 0;
let compared = 0;
const misnamed = [];
untouched.forEach((b, i) => {
  const size = (b.to[0] - b.from[0] + 1) * (b.to[1] - b.from[1] + 1) * (b.to[2] - b.from[2] + 1);
  const numbers = storedAfter.slice(offset, offset + size).map(([, n]) => n);
  offset += size;
  if (!numbers.every((n) => nameOf.has(n))) return;
  const expected = new Map();
  for (const n of numbers) expected.set(nameOf.get(n), (expected.get(nameOf.get(n)) ?? 0) + 1);
  compared++;
  if (expected.size !== after[i].size || [...expected].some(([k, v]) => after[i].get(k) !== v)) misnamed.push(`${b.from}: stored ${[...expected].join(' ')}, told ${[...after[i]].join(' ')}`);
});
check('There the game tells the biomes stored', misnamed.length === 0 && compared >= untouched.length / 2, misnamed.length ? misnamed.slice(0, 3).join('; ') : `${compared} of ${untouched.length} boxes${compared < untouched.length ? ', the rest holding numbers no cell has' : ''}`);
check('Stone and a biome set in one chunk: the game finds both', stone === 'Successfully found the block at 105,70,105.' && gameName(cells.length - 1) === 'minecraft:cherry_grove', stone);

// ----- 5. The game saves the chunks again: Cubit reads what it kept.
await touch(s, chunks);
await s.stop();
const misreadAgain = cubitReads();
check('After the game saved each chunk again, Cubit reads the same biomes: the game kept what it read', misreadAgain.length === 0, misreadAgain.length ? `${misreadAgain.length} cells` : '');
check('cubit verify: every record writes back byte for byte after the server saved', spawnSync(cubitExe, ['verify', world], { encoding: 'utf8' }).status === 0);

const failed = results.filter((r) => !r.ok);
if (negative) {
  const mustFail = [
    "Cubit reads each cell's Bedrock number at its corners",
    "The game tells a different biome for each Bedrock number, and the Java biome's own name wherever the game has a biome of that name",
    "The cells' biomes changed from those the game made",
    'Stone and a biome set in one chunk: the game finds both',
    'After the game saved each chunk again, Cubit reads the same biomes: the game kept what it read',
  ];
  const off = results.filter((r) => mustFail.includes(r.name) === r.ok);
  console.log(off.length === 0 ? `NEGATIVE OK: the ${mustFail.length} checks of what the edits did failed, the others passed` : `NEGATIVE WRONG: ${off.map((r) => r.name).join('; ')}`);
  process.exitCode = off.length === 0 ? 0 : 1;
} else {
  console.log(`${results.length - failed.length} of ${results.length} passed`);
  process.exitCode = failed.length === 0 ? 0 : 1;
}
if (!process.exitCode && !argv.includes('--keep')) rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
