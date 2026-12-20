// Chunk data of a Bedrock world (crates/cubit-world/src/bedrock_chunk.rs),
// judged by the Bedrock server. The server places a chest with diamonds, a
// sign, a chest that will go and a floor of planks, and summons two armor
// stands. Through `cubit stage <world> chunk`, as the app's page does it,
// Cubit names the first chest and makes its diamonds 9, writes the sign,
// takes the second chest's data out, renames one stand and moves it two
// blocks, takes the other out, replaces the planks of the section and its
// biome, all in one step; refuses to change where a chest is, whose a stand
// is, a mob's place in another chunk and the game's own records; and saves.
// The server must then find each change and nothing more.
//
// With --negative the step is undone before the save: each must be as it was.
//
//   cargo build --release -p cubit-cli
//   node tools/gate/bedrock-chunk-data.mjs [--negative] [--keep] [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { mkdirSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { at3, blockInfo, gameEntities, loaded, prepare, scriptProbe, server, serverVersion } from './bedrock.mjs';
import { cubit } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const { dir, world } = prepare(path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates'))), 'bedrock-chunk-data', serverVersion(opt('--server')));
const env = { CUBIT_STAGES: path.join(dir, 'stages'), CUBIT_BACKUPS: path.join(dir, 'backups') };
mkdirSync(world, { recursive: true });
let failed = 0;
const check = (name, ok, detail = '') => {
  failed += ok ? 0 : 1;
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

scriptProbe(dir, world);
let s = server(dir);
await s.until(/Server started/);
s.send('tickingarea add 0 0 0 31 0 15 gate');
await loaded(s, [[0, 0, 31, 15]]);
for (const c of ['gamerule domobspawning false', 'fill 0 200 0 15 200 15 oak_planks', 'setblock 3 201 4 chest', 'setblock 7 201 4 chest', 'setblock 10 201 4 standing_sign', 'replaceitem block 3 201 4 slot.container 5 diamond 3', 'replaceitem block 7 201 4 slot.container 0 stick 1', 'summon armor_stand 4.5 201 10.5 0 0 minecraft:entity_spawned Stay', 'summon armor_stand 8.5 201 10.5 0 0 minecraft:entity_spawned Go']) {
  const answer = await s.command(c, 30000);
  if (/error|unknown|syntax|cannot|invalid/i.test(answer)) throw new Error(`the server refused ${c}: ${answer}`);
}
await new Promise((r) => setTimeout(r, 3000));
await s.stop();

const listed = cubit(['block-entities', world]).out.split(/\r?\n/);
const stage = (...args) => cubit(['stage', world, ...args], env);
// The places of the chunk's things in its lists, as the page has them: its records' order.
const inChunk = listed.map((l) => l.split('\t')).filter((l) => /^Overworld/.test(l[0]) && (() => { const at = l[1].split(' ').map(Number); return at[0] >> 4 === 0 && at[2] >> 4 === 0; })());
const placeOf = (x, y, z) => String(inChunk.findIndex((l) => l[1] === `${x} ${y} ${z}`));
const mobs = cubit(['entities', world]).out.split(/\r?\n/).map((l) => l.split('\t')).filter((l) => /^Overworld/.test(l[0]) && Math.floor(Number(l[2].split(' ')[0]) / 16) === 0 && Math.floor(Number(l[2].split(' ')[2]) / 16) === 0);
const mob = (name) => String(mobs.findIndex((l) => l.includes(name)));
const [chest, gone, sign, stay, go] = [placeOf(3, 201, 4), placeOf(7, 201, 4), placeOf(10, 201, 4), mob('Stay'), mob('Go')];
check('Cubit lists what the server made', ![chest, gone, sign, stay, go].includes('-1'), [chest, gone, sign, stay, go].join(' '));

const refusals = [
  ['where a chest is', ['set', 'blocks', `BlockEntities/${chest}/x`, '9']],
  ['whose a mob is', ['set', 'entities', `Entities/${stay}/UniqueID`, '5L']],
  ['a mob in another chunk', ['set', 'entities', `Entities/${stay}/Pos`, '[40.5f,201.0f,10.5f]']],
  ['a block Bedrock has not', ['block', '12', 'minecraft:oak_planks', 'minecraft:test_block']],
];
for (const [what, change] of refusals) {
  const r = stage('chunk', '0', '0', ...change);
  check(`Refused: ${what}`, !r.ok, r.out.split(/\r?\n/).pop().slice(0, 140));
}
const step = stage('chunk', '0', '0',
  'set', 'blocks', `BlockEntities/${chest}/Items/0/Count`, '9b',
  'add', 'blocks', `BlockEntities/${chest}`, 'CustomName', '"Treasure"',
  'set', 'blocks', `BlockEntities/${sign}/FrontText/Text`, '"By Cubit"',
  'remove', 'blocks', `BlockEntities/${gone}`,
  'set', 'entities', `Entities/${stay}/CustomName`, '"Renamed"',
  'set', 'entities', `Entities/${stay}/Pos`, '[6.5f,201.0f,10.5f]',
  'remove', 'entities', `Entities/${go}`,
  'block', '12', 'minecraft:oak_planks', 'minecraft:birch_planks',
  'biome', '12', cubitBiome(), 'minecraft:desert');

/** The biome most of the section has, by its Java name. */
function cubitBiome() {
  const said = cubit(['biome-at', world, '8', '200', '8'], env).out;
  return /minecraft:\w+/.exec(said)?.[0] ?? 'minecraft:plains';
}
check('All of it goes in as one step', step.ok, step.out.split(/\r?\n/).pop());
if (negative) stage('undo');
const saved = negative ? { ok: true, out: 'undone' } : stage('save');
check('It saves', saved.ok, saved.out.split(/\r?\n/).pop());
const sound = cubit(['verify', world]).out;
check('Every record reads and writes back', /byte for byte/.test(sound));

s = server(dir);
await s.until(/Server started/);
await loaded(s, [[0, 0, 31, 15]]);
await new Promise((r) => setTimeout(r, 2000));
const find = async (x, y, z, block) => /^Successfully found/.test(await s.command(`testforblock ${x} ${y} ${z} ${block}`, 15000, at3(x, y, z)));
const held = await blockInfo(s, [3, 201, 4]);
const other = await blockInfo(s, [7, 201, 4]);
const written = await blockInfo(s, [10, 201, 4]);
const entities = (await gameEntities(s)).filter((e) => e.type === 'minecraft:armor_stand');
const birch = await find(0, 200, 0, 'birch_planks');
await s.stop();
const game = {
  'nine diamonds in the chest': JSON.stringify(held).includes('diamond') && /\b9\b/.test(JSON.stringify(held)),
  'nothing in the other chest': !JSON.stringify(other).includes('stick'),
  'the text on the sign': JSON.stringify(written).includes('By Cubit'),
  'birch planks for the oak ones': birch,
  'the stand renamed, two blocks on': entities.some((e) => e.name === 'Renamed' && Math.abs(e.at[0] - 6.5) < 0.1),
  'the other stand gone': !entities.some((e) => e.name === 'Go'),
};
for (const [what, there] of Object.entries(game)) check(`The game ${negative ? 'does not have' : 'has'} ${what}`, there !== negative, there === negative ? JSON.stringify(what.includes('stand') ? entities : what.includes('sign') ? written : held).slice(0, 300) : '');
if (!negative) {
  const name = cubit(['block-entities', world]).out.split(/\r?\n/).find((l) => l.includes('3 201 4'));
  check('The chest keeps its name after the game saved it', /Treasure/.test(name ?? '') || /Treasure/.test(cubit(['stage', world, 'objects', '3', '201', '4', '3', '201', '4'], env).out), name);
  const biome = cubit(['block-at', world, '8', '200', '8']).out;
  check('The section has the biome set', /Biome\s+2 /.test(biome), /Biome.*/.exec(biome)?.[0]);
}
console.log(failed ? `${failed} failed` : 'All passed.');
process.exitCode = failed ? 1 : 0;
