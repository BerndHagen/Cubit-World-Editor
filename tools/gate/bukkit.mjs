// Server world gate: Paper makes a world as servers of the Bukkit family
// keep it, the Nether and the End in folders of their own beside the main
// world (world_nether/DIM-1, world_the_end/DIM1) before 26.1. Cubit stages a
// fill in each dimension of the main world and saves them together; Paper
// then says each fill is where it belongs, and no file of the Nether or End
// is written into the main world's own DIM-1 or DIM1. From 26.1 Paper keeps
// the game's layout, and the gate checks that Cubit reads it as one world.
//
//   node tools/gate/bukkit.mjs <version>... [--negative] [--out <folder>]
//
// Downloads each Paper build once from fill.papermc.io into the corpus
// (paper/<version>/server.jar, checked by SHA-256); Paper fetches the
// game's own server from Mojang on its first start. Uses the corpus's Java
// for the same version, so that version's corpus world must be built.
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { blockIs, corpus, cubit, parseArgs, report, runGates, runServer, verify } from './lib.mjs';
import { scratch } from './scratch.mjs';

const { versions, negative, out } = parseArgs();
const PORT = 25619;

/** The latest stable Paper build of a version, downloaded once and checked. */
async function paperJar(version) {
  const dir = path.join(corpus, 'paper', version);
  const jar = path.join(dir, 'server.jar');
  const sumFile = path.join(dir, 'server.jar.sha256');
  const sha256 = (file) => createHash('sha256').update(readFileSync(file)).digest('hex');
  if (existsSync(jar) && existsSync(sumFile) && sha256(jar) === readFileSync(sumFile, 'utf8').trim()) return jar;
  const res = await fetch(`https://fill.papermc.io/v3/projects/paper/versions/${version}/builds/latest`, { headers: { 'User-Agent': 'cubit-gate' } });
  if (!res.ok) throw new Error(`Paper has no build of ${version}: ${res.status}`);
  const build = await res.json();
  const download = build.downloads['server:default'];
  const bytes = Buffer.from(await (await fetch(download.url, { headers: { 'User-Agent': 'cubit-gate' } })).arrayBuffer());
  const got = createHash('sha256').update(bytes).digest('hex');
  if (got !== download.checksums.sha256) throw new Error(`${download.name}: SHA-256 ${got}, expected ${download.checksums.sha256}`);
  mkdirSync(dir, { recursive: true });
  writeFileSync(jar, bytes);
  writeFileSync(sumFile, `${got}\n`);
  console.log(`  downloaded ${download.name} (build ${build.id})`);
  return jar;
}

/** True when the folder holds a region file with chunks in it. */
const hasRegions = (dir) => existsSync(dir) && readdirSync(dir).some((f) => f.endsWith('.mca') && statSync(path.join(dir, f)).size > 0);

/** Where Paper put each dimension's regions, relative to the server folder. */
function layoutOf(dir) {
  const found = (...candidates) => candidates.find((c) => hasRegions(path.join(dir, c))) ?? 'nowhere';
  return {
    nether: found('world_nether/DIM-1/region', 'world/DIM-1/region', 'world/dimensions/minecraft/the_nether/region'),
    end: found('world_the_end/DIM1/region', 'world/DIM1/region', 'world/dimensions/minecraft/the_end/region'),
  };
}

const fillsAt = ([sx, sz]) => [
  ['overworld', [`${sx}`, '200', `${sz}`, `${sx + 3}`, '200', `${sz + 3}`, 'gold_block'], [sx + 1, 200, sz + 1], 'gold_block', ''],
  ['nether', ['0', '100', '0', '3', '100', '3', 'diamond_block', 'nether'], [1, 100, 1], 'diamond_block', 'minecraft:the_nether'],
  ['end', ['0', '80', '0', '3', '80', '3', 'emerald_block', 'end'], [1, 80, 1], 'emerald_block', 'minecraft:the_end'],
];
const forceloads = [
  'forceload add -16 -16 15 15',
  'execute in minecraft:the_nether run forceload add -16 -16 15 15',
  'execute in minecraft:the_end run forceload add -16 -16 15 15',
];

await runGates(versions, async (version) => {
  const meta = JSON.parse(readFileSync(path.join(corpus, 'worlds', version, 'corpus.json'), 'utf8'));
  const javaDir = path.join(corpus, 'java', String(meta.java));
  const java = path.join(javaDir, readdirSync(javaDir)[0], 'bin', process.platform === 'win32' ? 'java.exe' : 'java');
  const old113 = version.startsWith('1.13');
  const dir = scratch(path.join(out, `bukkit-${version}`));
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  cpSync(await paperJar(version), path.join(dir, 'server.jar'));
  writeFileSync(path.join(dir, 'eula.txt'), 'eula=true\n');
  writeFileSync(
    path.join(dir, 'server.properties'),
    `level-name=world\nlevel-seed=cubit-corpus\nonline-mode=false\nserver-ip=127.0.0.1\nserver-port=${PORT}\nview-distance=4\nmax-tick-time=-1\nspawn-protection=0\n`,
  );
  const env = { CUBIT_STAGES: path.join(dir, 'stages'), CUBIT_BACKUPS: path.join(dir, 'backups') };
  const world = path.join(dir, 'world');

  // Paper makes the world; 1.13 has no forceload and keeps each world's spawn loaded instead.
  await runServer(dir, java, old113 ? [] : forceloads);
  const made = layoutOf(dir);
  const split = made.nether.startsWith('world_nether/');
  console.log(`  Paper keeps the Nether in ${made.nether}, the End in ${made.end}`);
  const before26 = !/^2[6-9]\./.test(version);
  if (before26 !== split) {
    console.log(`  expected ${before26 ? 'folders of their own' : "the game's layout"}: FAIL`);
    return false;
  }

  // Cubit sees the three dimensions as one world, the Nether and End with chunks.
  const info = cubit(['info', world]).out;
  // 1.13 has no forceload: only chunks around each world's spawn exist and stay loaded. The Nether's and End's are at 0, 0.
  const spawn = /Spawn\s+(-?\d+) -?\d+ (-?\d+)/.exec(info);
  const fills = fillsAt(old113 && spawn ? [Math.floor(Number(spawn[1]) / 16) * 16, Math.floor(Number(spawn[2]) / 16) * 16] : [0, 0]);
  const dims = /Dimensions\s+Overworld (\d+) chunks, Nether (\d+), End (\d+)/.exec(info);
  const seen = dims !== null && Number(dims[1]) > 0 && Number(dims[2]) > 0 && Number(dims[3]) > 0;
  console.log(`  cubit info: ${info.split(/\r?\n/).filter((l) => /^(Dimensions|Kept beside)/.test(l)).join(' | ')}${seen ? '' : ': FAIL'}`);
  if (!seen || split !== /Kept beside\s+world_nether, world_the_end/.test(info)) return false;
  for (const [name, args] of fills) {
    const r = cubit(['stage', world, 'fill', ...args], env);
    console.log(`  fill ${name}: ${r.out.split(/\r?\n/).filter(Boolean).pop() ?? ''}`);
    if (!r.ok) return false;
  }
  const r = cubit(['stage', world, negative ? 'discard' : 'save'], env);
  console.log(`  ${negative ? 'discard' : 'save'}: ${r.out.split(/\r?\n/).filter(Boolean).pop() ?? ''}`);
  if (!r.ok) return false;
  const stray = split && (hasRegions(path.join(world, 'DIM-1', 'region')) || hasRegions(path.join(world, 'DIM1', 'region')));
  console.log(`  main world's own DIM-1 and DIM1: ${stray ? 'written to: FAIL' : 'untouched'}`);
  for (const folder of ['world', ...(split ? ['world_nether', 'world_the_end'] : [])]) {
    console.log(`  verify ${folder}: ${verify(path.join(dir, folder))}`);
  }
  const backups = cubit(['backups', world], env).out.split(/\r?\n/).filter(Boolean);
  console.log(`  backups: ${backups.map((l) => l.replace(/^\S+\s+\S+ \S+ UTC\s+/, '')).join(' | ')}`);

  const expected = fills.map(([name, , at, block, dimension]) => {
    const [word, cmd] = blockIs(name.toUpperCase(), at, block);
    return [word, dimension ? cmd.replace(/^execute /, `execute in ${dimension} `) : cmd];
  });
  const log = await runServer(dir, java, [...(old113 ? [] : forceloads), 'say MARKER', ...expected.map(([, c]) => c)]);
  return report({ expected, log, negative, extraOk: !stray });
});
