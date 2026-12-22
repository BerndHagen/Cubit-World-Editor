// Convert gate between the editions: the 26.3 world of the convert gate made
// a Bedrock world and loaded by the Bedrock server, and a Bedrock world the
// game made turned into Java worlds and loaded by each version's server.
//
// To Bedrock: for blocks both editions name alike, the server's
// `clone ... filtered` must count as many in two boxes as the source holds;
// a chest's diamonds, a sign's text, the named animal, a double chest across
// a chunk border still one; the world's name, seed, spawn and rule.
// To Java: the same counts the other way, and the settings.
//
// With --negative the source is counted one block aside.
//
//   node tools/gate/convert-editions.mjs [java version]... [--negative] [--out <folder>]
import { cpSync, mkdirSync, rmSync } from 'node:fs';
import path from 'node:path';

import { blockInfo, gameEntities, gameRules, prepare as prepareBedrock, scriptProbe, server, serverVersion } from './bedrock.mjs';
import { before, makeSource } from './convert-source.mjs';
import { corpus, cubit, forceload, parseArgs, prepare, problemsIn, runServer, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs(process.argv.slice(2).some((a) => /^\d/.test(a)) ? undefined : [...process.argv.slice(2), '26.3', '1.20.6', '1.16.5']);
const failed = [];
const check = (name, ok, detail = '') => {
  if (!ok) failed.push(name);
  console.log(`  ${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
/** Blocks both editions name alike and that hold still. */
const ALIKE = ['stone', 'granite', 'diorite', 'andesite', 'deepslate', 'tuff', 'dirt', 'gravel', 'grass_block', 'coal_ore', 'iron_ore', 'copper_ore', 'sandstone', 'bedrock', 'oak_log', 'spruce_log', 'oak_leaves', 'spruce_leaves', 'sand', 'clay', 'calcite', 'smooth_basalt'];
const counts = (world, env, from, to, shift = 0) => {
  const r = cubit(['stage', world, 'count', ...[from[0] + shift, from[1], from[2], to[0] + shift, to[1], to[2]].map(String), 'blocks'], env);
  return new Map(r.out.split(/\r?\n/).filter((l) => /^\d+\t/.test(l)).map((l) => l.split('\t')).map(([n, b]) => [b.replace('minecraft:', ''), Number(n)]));
};
const shift = negative ? 1 : 0;
const wrongIn = (wanted, got) => ALIKE.filter((b) => (wanted.get(b) ?? 0) !== (got.get(b) ?? 0)).map((b) => `${b} ${wanted.get(b) ?? 0}, the game ${got.get(b) ?? 0}`);

// ----- Java to Bedrock
console.log('== 26.3 to Bedrock');
const { source, env, stage, animalAt, settings } = makeSource(out);
// A double chest over the border between two chunks (x -225 and -224).
stage('fill', -225, 157, 5, -225, 157, 5, 'chest[facing=north,type=left]');
stage('fill', -224, 157, 5, -224, 157, 5, 'chest[facing=north,type=right]');
stage('save');
const B = prepareBedrock(out, 'convert-bedrock', serverVersion());
rmSync(B.world, { recursive: true, force: true });
mkdirSync(path.dirname(B.world), { recursive: true });
const made = cubit(['convert', source, B.world, 'bedrock'], env);
console.log(`  ${made.out.split(/\r?\n/)[0]}`);
if (!made.ok) process.exit(1);
check('Cubit reads every record of it back', /back byte for byte/.test(verify(B.world)), verify(B.world));
const was = settings(source);
const info = (world) => Object.fromEntries(cubit(['data', world], env).out.split(/\r?\n/).map((l) => l.trim().split(/\s{2,}/)).filter((c) => c.length >= 2));
const now = info(B.world);
check("Its name, seed, spawn, difficulty and keepInventory are the source's", now.name === was.name && now.seed === was.seed && now.spawn_x === was.spawn_x && now.spawn_z === was.spawn_z && now.difficulty === was.difficulty && now.keepInventory === 'true', JSON.stringify({ name: now.name, seed: now.seed, x: now.spawn_x, z: now.spawn_z, difficulty: now.difficulty, keep: now.keepInventory }));
scriptProbe(B.dir, B.world);
const s = server(B.dir);
await s.until(/Server started/, 600000);
for (const r of ['domobspawning false', 'dodaylightcycle false', 'randomtickspeed 0']) await s.command(`gamerule ${r}`);
const BOXES = [
  ['the surface', [-250, 60, -16], [-220, 91, 14]],
  ['caves', [-250, -40, -16], [-220, -9, 14]],
];
const SHIFT = 40;
await s.command('tickingarea add -256 0 -32 -176 0 15 work true');
if (animalAt) await s.command(`tickingarea add ${animalAt[0] - 16} 0 ${animalAt[2] - 16} ${animalAt[0] + 16} 0 ${animalAt[2] + 16} animal true`);
await new Promise((r) => setTimeout(r, 8000));
for (const [name, from, to] of BOXES) {
  const got = new Map();
  for (const b of ALIKE) {
    const said = await s.command(`clone ${from.join(' ')} ${to.join(' ')} ${from[0] + SHIFT} ${from[1]} ${from[2]} filtered force ${b}`, 30000, /cloned/i);
    got.set(b, Number(/(\d+) blocks? cloned/.exec(said)?.[1] ?? 0));
  }
  // The server's filter takes granite, diorite and andesite for stone too, as Bedrock once stored them.
  const held = counts(source, env, from, to, shift);
  held.set('stone', ['stone', 'granite', 'diorite', 'andesite'].reduce((n, b) => n + (held.get(b) ?? 0), 0));
  const wrong = wrongIn(held, got);
  const kinds = ALIKE.filter((b) => got.get(b) > 0).length;
  check(`In Bedrock: ${name} holds each of ${kinds} kinds of block as often as the source`, wrong.length === 0 && kinds >= 3, wrong.slice(0, 6).join('; '));
}
const chest = await blockInfo(s, [-240, 150, 0]);
check("The chest's seven diamonds", chest?.at?.[4] === 'minecraft:diamond*7', JSON.stringify(chest?.at));
const sign = (await blockInfo(s, [-238, 150, 0]))?.sign;
check("The sign's text", /^Cubit\nwas\nhere/.test(sign?.front ?? ''), JSON.stringify(sign?.front));
const entities = await gameEntities(s);
check('Bertha, by her name', entities.some((e) => e.name === 'Bertha'), `${entities.length} entities loaded`);
check('keepInventory is on', (await gameRules(s)).get('keepinventory') === 'true' || (await gameRules(s)).get('keepInventory') === 'true');
const complaints = s.log.split(/\r?\n/).filter((l) => /\b(WARN|ERROR)\]/.test(l) && !/allow ?list|Xbox|authentication|telemetry|content log|No blocks cloned|=====|WARN\]\s*$|CUBIT/i.test(l));
check('The server has nothing to complain of', complaints.length === 0, complaints.slice(0, 3).join(' | '));
await s.stop();
const pair = cubit(['block-entities', B.world], env).out.split(/\r?\n/).filter((l) => /-22[45] 157 5\b/.test(l));
check('The double chest over the chunk border is one', pair.length === 2 && pair.every((l) => /pairx/.test(l)), pair.join(' | ').slice(0, 300));
check('Cubit reads the world the game saved', /back byte for byte/.test(verify(B.world)), verify(B.world));

// ----- Bedrock to Java
const bedrock = path.join(out, 'convert-source', 'Bedrock');
cpSync(path.join(corpus, 'bedrock', 'worlds', 'game-1.26.70'), bedrock, { recursive: true });
const of = info(bedrock);
// Off the edges of two converted chunks: since 1.18 the ore veins of land the game makes anew reach a few blocks into a
// saved chunk beside it, corner to corner too, the game's own doing at the edge of any land.
const FROM = [-444, 40, -124];
const TO = [-437, 71, -102];
for (const version of versions) {
  console.log(`== Bedrock to ${version}`);
  const J = prepare(out, 'convert-java', version, Number(process.env.CUBIT_GATE_PORT ?? 25637));
  rmSync(J.world, { recursive: true, force: true });
  const r = cubit(['convert', bedrock, J.world, version], env);
  console.log(`  ${r.out.split(/\r?\n/)[0]}`);
  if (!r.ok) {
    failed.push(version);
    continue;
  }
  const to = info(J.world);
  check("Its name, seed, spawn and difficulty are the source's", to.name === of.name && to.seed === of.seed && to.spawn_x === of.spawn_x && to.difficulty === of.difficulty, JSON.stringify({ name: to.name, seed: to.seed, x: to.spawn_x }));
  const had = counts(bedrock, env, FROM, TO, shift);
  const renamed = new Map(r.out.split(/\r?\n/).filter((l) => l.startsWith('block\t')).map((l) => l.split('\t').slice(1, 3).map((b) => b.replace('minecraft:', ''))));
  const wanted = new Map();
  for (const [b, n] of had) wanted.set(renamed.get(b) ?? b, (wanted.get(renamed.get(b) ?? b) ?? 0) + n);
  const known = ALIKE.filter((b) => !renamed.has(b) && !(before(version, '1.17') && ['deepslate', 'tuff', 'copper_ore', 'calcite', 'smooth_basalt'].includes(b)));
  const tick = before(version, '1.21.11') ? 'randomTickSpeed' : 'random_tick_speed';
  const log = await runServer(J.dir, J.java, [`gamerule ${tick} 0`, ...forceload(version, [FROM[0], FROM[2], TO[0] + SHIFT, TO[2]]), 'say LOADED', '', ...known.map((b) => `clone ${FROM.join(' ')} ${TO.join(' ')} ${FROM[0] + SHIFT} ${FROM[1]} ${FROM[2]} filtered minecraft:${b} force`)]);
  const answers = [...log.matchAll(/Successfully cloned (\d+) block|No blocks were cloned|(\d+) blocks? cloned/g)].map((m) => Number(m[1] ?? m[2] ?? 0));
  const wrong = known.filter((b, i) => answers[i] !== (wanted.get(b) ?? 0)).map((b) => `${b} ${wanted.get(b) ?? 0}, the game ${answers[known.indexOf(b)]}`);
  check(`In Java ${version}: ${answers.filter((n) => n > 0).length} kinds of block as often as the source`, wrong.length === 0 && answers.filter((n) => n > 0).length >= 3, wrong.slice(0, 6).join('; '));
  const problems = problemsIn(log);
  check('The server has nothing to complain of', problems.length === 0, problems.slice(0, 3).join(' | ').slice(0, 400));
  check('Cubit reads the world the game saved', /back byte for byte/.test(verify(J.world)), verify(J.world));
}
if (negative) {
  const ok = failed.filter((f) => /kinds of block/.test(f)).length === 2 + versions.length;
  console.log(`negative control: ${ok ? 'PASS' : 'FAIL'}`);
  process.exit(ok ? 0 : 1);
}
console.log(failed.length ? `Failed: ${failed.join(', ')}` : 'All passed.');
process.exit(failed.length ? 1 : 0);
