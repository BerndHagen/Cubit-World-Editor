// Bedrock worlds of before 1.18 (tools/corpus/bedrock-old.mjs), read and
// edited by Cubit and judged by today's Bedrock server, which upgrades a
// chunk as it loads it.
//
// 1. Reading: today's server loads every chunk of a copy, changes a block in
//    each so that it saves it, and stops. Cubit must read the old world as it
//    reads that one: every block from y 0 up (but the old bedrock floor, which
//    the game makes deepslate as it adds the land below), biomes, block
//    entities and entities (crates/cubit-bedrock/examples/compare.rs).
// 2. Writing: Cubit edits another copy (a fill, a chest copied with its
//    blocks, a whole column's biome, a mob removed and another copied) and
//    saves; `cubit
//    verify` reads every record back; the server finds each edit, the land
//    that was there, and makes the land below y 0, where Cubit must refuse to
//    set anything.
//
// With --negative the edits are staged and discarded: none may be found.
//
//   cargo build --release -p cubit-cli
//   cargo build --release -p cubit-bedrock --example compare
//   node tools/gate/bedrock-old.mjs [<version>...] [--negative] [--keep] [--out <folder>] [--server <version>]
//
// Running the server accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { cpSync, readdirSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { at3, loaded, prepare, server, serverVersion } from './bedrock.mjs';
import { corpus, cubit, repo } from './lib.mjs';

const argv = process.argv.slice(2);
const negative = argv.includes('--negative');
const opt = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
const version = serverVersion(opt('--server'));
const out = path.resolve(opt('--out', path.join(os.tmpdir(), 'cubit-gates')));
const worlds = path.join(corpus, 'bedrock', 'old-worlds');
const named = argv.filter((a, i) => !a.startsWith('--') && !['--out', '--server'].includes(argv[i - 1]));
const failed = [];

for (const old of named.length ? named : readdirSync(worlds)) {
  console.log(`== ${old}`);
  let ok = true;
  const check = (what, good, detail = '') => {
    ok &&= good;
    console.log(`  ${good ? 'ok  ' : 'FAIL'}  ${what}${detail ? `  (${detail})` : ''}`);
  };
  const from = path.join(worlds, old);
  const { dir, world } = prepare(out, 'bedrock-old', version);
  const env = { CUBIT_STAGES: path.join(dir, 'stages'), CUBIT_BACKUPS: path.join(dir, 'backups') };
  const fresh = () => (rmSync(world, { recursive: true, force: true }), cpSync(from, world, { recursive: true }));
  const area = [[0, 0, 95, 95]];
  // 1.18 has its depths and a biome for every block; a chunk of before 1.0 ends at y 127.
  const deep = old.startsWith('1.18');
  const top = old.endsWith('terrain') ? 127 : 255;
  const run = async (after) => {
    const s = server(dir);
    await s.until(/Server started/);
    for (const c of ['gamerule randomtickspeed 0', 'gamerule domobspawning false', 'gamerule dofiretick false', 'gamerule mobgriefing false', 'tickingarea add 0 0 0 95 0 95 all']) s.send(c);
    const chunks = await loaded(s, area);
    await after(s, chunks);
    await s.stop();
    return s.log;
  };

  const sound = cubit(['verify', from]).out;
  check('Every record reads and writes back byte for byte', /byte for byte/.test(sound), sound.split(/\r?\n/).slice(-2).join(' '));
  if (!negative) {
    fresh();
    await run(async (s, chunks) => {
      for (const c of chunks) {
        const [cx, cz] = c.split(' ').map(Number);
        for (const block of ['stone', top < 250 ? 'air' : 'gold_block']) await s.command(`setblock ${cx * 16 + 1} 250 ${cz * 16 + 1} ${block}`);
      }
    });
    const r = spawnSync(path.join(repo, 'target', 'release', 'examples', process.platform === 'win32' ? 'compare.exe' : 'compare'), [from, world], { encoding: 'utf8', maxBuffer: 1 << 28 });
    const lines = `${r.stdout}${r.stderr}`.trim().split(/\r?\n/);
    for (const l of lines.slice(0, 24)) console.log(`        ${l.slice(0, 260)}`);
    check("Cubit reads the old world as today's game upgrades it", / 0 differences/.test(lines.at(-1)));
  }

  fresh();
  const stage = (...args) => cubit(['stage', world, ...args.map(String)], env);
  // A mob of the world at its place, for one to go and another to be copied.
  const mobs = cubit(['entities', world]).out.split(/\r?\n/).map((l) => l.split('\t')).filter((l) => /cow|sheep|pig|rabbit|villager/.test(l[1] ?? ''));
  const at = (m) => m[2].split(' ').map((v) => Math.floor(Number(v)));
  const [gone, twin] = mobs;
  const boxed = ([x, y, z]) => [x, y - 1, z, x, y + 2, z];
  const steps = [
    ...(gone ? [stage('remove-entities', ...boxed(at(gone)))] : []),
    ...(twin ? [stage('paste', ...boxed(at(twin)), 70, 150, 40)] : []),
    stage('fill', 34, 120, 34, 45, 124, 45, 'red_wool'),
    stage('fill', 34, 270, 34, 36, 270, 36, 'oak_planks'),
    stage('paste', 6, 199, 6, 15, 201, 13, 54, 130, 54),
    stage('biome', 64, 64, 64, 79, deep ? 255 : 64, 79, 'desert'),
  ];
  check('Cubit stages the edits', steps.every((s) => s.ok), steps.filter((s) => !s.ok).map((s) => s.out.slice(-200)).join(' | '));
  const below = stage('preview', 'fill', 34, -20, 34, 40, -10, 40, 'stone').out;
  if (!deep) check('Nothing is set below y 0, where the game has the land still to make', / 0 blocks/.test(below) && /still to make/.test(below), below.slice(0, 160));
  const saved = negative ? stage('discard') : stage('save');
  check(negative ? 'Discarded' : 'Saved', saved.ok, saved.out.split(/\r?\n/).pop());
  const back = cubit(['verify', world]).out;
  check('Every record of the edited world reads and writes back', /byte for byte/.test(back), back.split(/\r?\n/).slice(-2).join(' '));
  const wanted = [
    [34, 120, 34, 'red_wool'], [45, 124, 45, 'red_wool'], [35, 270, 35, 'oak_planks'],
    // The copy of what the old server placed at 8 200 8.
    ...(top < 250 ? [] : [[56, 131, 56, 'red_wool'], [58, 131, 56, 'spruce_log'], [60, 131, 56, 'acacia_planks'], [62, 131, 56, 'diorite'], [56, 131, 60, 'chest'], [58, 131, 60, 'bookshelf']]),
  ];
  const kept = top < 250 ? [] : [[8, 200, 8, 'red_wool'], [10, 200, 8, 'spruce_log'], [1, 250, 1, 'gold_block']];
  const answers = new Map();
  const log = await run(async (s) => {
    for (const [x, y, z, block] of [...wanted, ...kept]) answers.set(`${x} ${y} ${z} ${block}`, /^Successfully found/.test(await s.command(`testforblock ${x} ${y} ${z} ${block}`, 15000, at3(x, y, z))));
    const floor = await s.command('testforblock 34 -64 34 bedrock', 15000, at3(34, -64, 34));
    if (!negative) check('The game makes the land below y 0', /^Successfully found/.test(floor), floor);
  });
  if (mobs.length > 1) {
    const now = cubit(['entities', world]).out.split(/\r?\n/).map((l) => l.split('\t'));
    const ids = now.map((l) => l[3]);
    const near = now.filter((l) => l[1] === twin[1].replace(/villager$/, 'villager_v2') || l[1] === twin[1]).filter((l) => Math.hypot(at(l)[0] - 70, at(l)[2] - 40) < 24);
    if (negative) check('The mob is still there', ids.includes(gone[3]));
    else check('The mob removed is gone, the other there twice', !ids.includes(gone[3]) && ids.includes(twin[3]) && near.length > 0, `${gone[1]} ${gone[3]}; ${twin[1]} ${twin[3]}, its copy ${near[0]?.[3]}`);
  }
  const missing = (list) => list.map(([x, y, z, b]) => `${x} ${y} ${z} ${b}`).filter((k) => !answers.get(k));
  if (negative) check('None of the edits is there', missing(wanted).length === wanted.length);
  else check(`The game finds all ${wanted.length} edits`, missing(wanted).length === 0, missing(wanted).join(', '));
  check('And what was there before', missing(kept).length === 0, missing(kept).join(', '));
  if (!negative) {
    const biome = /Biome\s+(.*)/.exec(cubit(['block-at', world, '70', '100', '70']).out)?.[1] ?? '';
    check('The whole column has the biome set', /^2 /.test(biome), biome);
  }
  const trouble = log.split(/\r?\n/).filter((l) => /ERROR\]|corrupt|repair/i.test(l) && !/outside of the world|\(expected: /.test(l));
  check('The server has nothing to complain of', trouble.length === 0, trouble.slice(0, 2).join(' | '));
  if (!ok) failed.push(old);
}
console.log(failed.length ? `Failed: ${failed.join(' ')}` : 'All passed.');
process.exit(failed.length ? 1 : 0);
