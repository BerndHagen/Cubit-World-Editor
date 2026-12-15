// A Bedrock world edited through a stage, as the app edits it, saved, and
// judged by the game: the gate for Bedrock editing in the app.
//
// The Bedrock Dedicated Server makes a world, loads and changes each chunk
// of its ticking areas (it saves a chunk it generated only once something
// in it changed), and puts diamonds into a chest. Then, through the app's
// native module (bedrock-stage-edit.mjs): a floor, a replace in half of it,
// a brush stroke, a lasso across a chunk border, a fill undone, redone and
// undone again, the chest moved 4 east with what is around it, a chest and
// stairs stacked twice, a platform with a spike smoothed, flowing water and
// lava settled, water drained (a source, kelp, and the water layer of a
// waterlogged slab) beside lava that stays, the void refused, and Save. `cubit verify` reads every record back byte for byte; Cubit reads
// the blocks the edits leave. The server opens the world without repairing
// its database and finds those blocks, and 600 positions of the edited area
// and the smoothed platform as Cubit reads them, every state. It puts a stick
// into the moved chest and saves: the chest must hold the diamonds and the
// stick, so the game took Cubit's block entity, items and all.
//
// With --negative the edits are discarded: the checks of what they did fail.
//
//   cargo build --release -p cubit-cli; (cd app; npm run native)
//   node tools/gate/bedrock-stage.mjs [--negative] [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { existsSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { at3, loaded, prepare, server, serverVersion, touch } from './bedrock.mjs';
import { nativeModule, repo } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const cubitExe = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
if (!existsSync(nativeModule)) throw new Error(`${nativeModule} is missing; run npm run native in app/`);
const { dir, world } = prepare(out, 'bedrock-stage', version);
const backups = path.join(dir, 'backups');
const stages = path.join(dir, 'stages');
const env = { ...process.env, CUBIT_BACKUPS: backups, CUBIT_STAGES: stages };

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
const areas = [[0, 0, 95, 95]];
const chest = [40, 201, 40];

// ----- 1. The server makes the world and a chest with diamonds.
let s = server(dir);
await s.until(/Server started/);
for (const rule of ['randomtickspeed 0', 'dofiretick false', 'domobspawning false', 'dodaylightcycle false', 'doweathercycle false']) await s.command(`gamerule ${rule}`);
s.send('tickingarea add 0 0 0 95 0 95 work true');
await s.until(/1\/10 ticking areas in use/);
await touch(s, await loaded(s, areas));
const placed = await s.command(`setblock ${chest.join(' ')} chest`);
const filled = await s.command(`replaceitem block ${chest.join(' ')} slot.container 0 diamond 5`);
await s.stop();
check('The server made the world and put diamonds into a chest', placed === 'Block placed' && /Diamond/.test(filled), `${placed}; ${filled}`);

// ----- 2. The edits, through the app's native module.
const edit = spawnSync(process.execPath, [path.join(path.dirname(fileURLToPath(import.meta.url)), 'bedrock-stage-edit.mjs'), nativeModule, world, ...(negative ? ['--negative'] : [])], { encoding: 'utf8', env });
console.log(edit.stdout.trimEnd());
check('Every edit is staged and saved as the app does', edit.status === 0 && /saved: \{"operations":\d+/.test(edit.stdout), edit.status === 0 ? '' : edit.stderr.split(/\r?\n/).slice(-4).join(' | '));
check('The void, which Bedrock does not have, is refused before it is done', /biome: refused: Bedrock has no biome minecraft:the_void/.test(edit.stdout));
const verify = spawnSync(cubitExe, ['verify', world], { encoding: 'utf8' });
check('cubit verify: every record writes back byte for byte after the save', verify.status === 0);

// ----- 3. What the edits leave, as Cubit reads it.
const expected = [
  ['the floor', [12, 200, 14], 'minecraft:stone_bricks'],
  ['the replaced half of the floor', [12, 200, 4], 'minecraft:glass'],
  ['the brush stroke', [8, 205, 8], 'minecraft:glass'],
  ['the lasso across the chunk border', [16, 202, 13], 'minecraft:oak_planks'],
  ['the fill undone', [1, 210, 1], 'minecraft:air'],
  ['the chest moved', [chest[0] + 4, chest[1], chest[2]], 'minecraft:chest'],
  ['where the chest was', chest, 'minecraft:air'],
  ['the first stacked chest', [50, 201, 51], 'minecraft:chest'],
  ['the second stacked stairs', [51, 201, 52], 'minecraft:oak_stairs'],
  ['the flowing water settled', [30, 220, 30], 'minecraft:water'],
  ['the flowing lava settled', [32, 220, 30], 'minecraft:lava'],
  ['the water source drained', [34, 220, 30], 'minecraft:air'],
  ['the kelp drained', [36, 220, 30], 'minecraft:air'],
  ['the waterlogged slab dried', [38, 220, 30], 'minecraft:oak_slab'],
  ['the lava kept', [40, 220, 30], 'minecraft:lava'],
];
const read = (positions) =>
  spawnSync(cubitExe, ['block-at', world, '-'], { input: positions.map((p) => p.join(' ')).join('\n'), encoding: 'utf8', maxBuffer: 1 << 26 })
    .stdout.trim()
    .split(/\r?\n/)
    .map((l) => l.split('\t')[1]);
const named = read(expected.map((e) => e[1]));
// Bedrock keeps a waterlogged block's water as a second layer: the dried slab's must be empty, or
// air where the section keeps a second layer for other blocks.
const slabLayer = spawnSync(cubitExe, ['block-at', world, '-'], { input: '38 220 30', encoding: 'utf8' }).stdout.trim().split('\t')[3];
const slabWet = slabLayer !== '' && slabLayer !== 'minecraft:air';
const misread = expected.filter((e, i) => (named[i] ?? '').split(' ')[0] !== e[2] || (e[1].join(' ') === '38 220 30' && slabWet));
check("Cubit reads what each edit left", misread.length === 0, misread.length ? misread.map((e) => `${e[0]}: ${named[expected.indexOf(e)]}`).join('; ') + (slabWet ? `; the slab's second layer: ${slabLayer}` : '') : `${expected.length} places`);

// ----- 4. The game judges.
let seed = 777;
const random = (lo, hi) => {
  seed = (Math.imul(seed, 1103515245) + 12345) >>> 0;
  return lo + (seed % (hi - lo + 1));
};
const samples = [
  ...Array.from({ length: 300 }, () => [random(0, 60), random(198, 212), random(0, 60)]),
  ...Array.from({ length: 300 }, () => [random(64, 80), random(199, 215), random(64, 80)]),
];
const sampled = read(samples);
s = server(dir);
await s.until(/Server started/);
await loaded(s, areas);
const repaired = /repair|corrupt/i.test(s.log) || existsSync(path.join(world, 'db', 'lost'));
const ask = async ([x, y, z], block) => (await s.command(`testforblock ${x} ${y} ${z} ${block}`, 15000, at3(x, y, z))) === `Successfully found the block at ${x},${y},${z}.`;
const found = [];
for (let i = 0; i < expected.length; i++) found.push(await ask(expected[i][1], named[i]));
const sampleFound = [];
for (let i = 0; i < samples.length; i++) sampleFound.push(await ask(samples[i], sampled[i]));
const moved = [chest[0] + 4, chest[1], chest[2]];
const stick = await s.command(`replaceitem block ${moved.join(' ')} slot.container 1 stick 1`);
await s.stop();
check('The server opens the world without repairing its database', !repaired);
const missed = expected.filter((_, i) => !found[i]);
check('The server finds what each edit left, as Cubit read it', missed.length === 0 && misread.length === 0, missed.map((e) => e[0]).join('; '));
const sampleMissed = samples.filter((_, i) => !sampleFound[i]);
check('The server finds the block Cubit reads at 600 positions of the edited area and the smoothed platform', sampleMissed.length === 0, sampleMissed.length ? `${sampleMissed.length} missed, first ${sampleMissed[0].join(' ')}: ${sampled[samples.indexOf(sampleMissed[0])]}` : '');
const data = spawnSync(cubitExe, ['block-at', world, ...moved.map(String)], { encoding: 'utf8' }).stdout;
const items = /^Its data\s+(.*)$/m.exec(data)?.[1] ?? '';
check("The moved chest holds its diamonds and the stick the server put in: the game took Cubit's block entity", /Stick|stick/.test(stick) && /diamond/.test(items) && /stick/.test(items), `${stick}; ${items.slice(0, 200)}`);
check('cubit verify: every record writes back byte for byte after the server saved', spawnSync(cubitExe, ['verify', world], { encoding: 'utf8' }).status === 0);

const failed = results.filter((r) => !r.ok);
if (negative) {
  const mustFail = ["Cubit reads what each edit left", 'The server finds what each edit left, as Cubit read it', "The moved chest holds its diamonds and the stick the server put in: the game took Cubit's block entity"];
  const off = results.filter((r) => mustFail.includes(r.name) === r.ok);
  console.log(off.length === 0 ? `NEGATIVE OK: the ${mustFail.length} checks of what the edits did failed, the others passed` : `NEGATIVE WRONG: ${off.map((r) => r.name).join('; ')}`);
  process.exitCode = off.length === 0 ? 0 : 1;
} else {
  console.log(`${results.length - failed.length} of ${results.length} passed`);
  process.exitCode = failed.length === 0 ? 0 : 1;
}
if (!process.exitCode && !argv.includes('--keep')) rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
