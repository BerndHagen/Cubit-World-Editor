// Regenerate gate: land put back as the game generates it, by the world's
// own version's server (crates/cubit-world/src/game_world.rs,
// Stage::copy_from_world, Edit::Restore with biomes).
//
// On a copy of the corpus world, a box of 2 by 2 chunks the game generated
// (from y -64, or 0 before 1.18, to 255) is exported as it is, then filled
// with stone and given the desert biome, and saved. `cubit game-world`
// makes a world for the server beside it, the version's server generates
// the box there (forceload, saved whole: polled with `save-all flush` and
// `cubit game-world-waiting`), and `cubit stage regenerate` puts the box
// back from it, saved. The box is then exported again: every block and
// block entity must be what the server generated there
// (examples/structure_check --same), the biomes of its sections what they
// first were, and the world's server must load it without a warning.
// Against the land the game first generated, blocks may differ only where
// the game itself is not the same twice: it decorates chunks in the order it
// makes them, and where ore blobs, stone patches and plants of neighbouring
// chunks meet, the order decides; and water and lava flow, turn lava to
// obsidian and raise bubble columns in the ticks after generation (fewer
// than 0.5 % of the box, all such blocks); a tree grown in one generation
// and not the other, its logs and leaves and the dirt its trunk leaves under
// it, a dungeon placed in one and not the other (it needs openings a
// mineshaft corridor carved first gives or takes) and the mineshaft pieces
// it clears count as such; the rest of the land, caves included, must be
// the same, and what Cubit puts back exactly what the server generated. Biomes are compared by section
// from 1.18, by the chunk's own list before. Before 1.14
// the server has no forceload: the box is the spawn's chunks there.
//
// With --negative the regeneration is discarded: the comparison must fail.
//
//   cargo build --release -p cubit-cli
//   cargo build --release -p cubit-world --example structure_check
//   node tools/gate/regenerate.mjs <version>... [--negative] [--out <folder>]
//
// Versions from 1.2.5 on. Before 1.13 the box lies at the world's spawn, and
// what a Minecraft before 1.8 cannot be told (a command for a chunk) its
// spawn area does as in 1.13.
import { spawn, spawnSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { cubit, forceload, parseArgs, prepare, problemsIn, repo, runGates, runServer, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();
const check = path.join(repo, 'target', 'release', 'examples', process.platform === 'win32' ? 'structure_check.exe' : 'structure_check');

/** The box: chunks -16 to -15, -1 to 0, near the corpus worlds' spawns; before 1.13 at the spawn itself. */
let [X1, Z1, X2, Z2] = [-256, -16, -225, 15];
const flattened = (version) => /^1\.([2-9]|1[0-2])(\.|$)/.test(version);

/** Runs the server on `dir`'s world until every chunk of the box is saved whole, then stops it. */
function generate(dir, java, version, env) {
  return new Promise((resolve, reject) => {
    const server = spawn(java, ['-Xmx3G', '-jar', 'server.jar', 'nogui'], { cwd: dir, stdio: ['pipe', 'pipe', 'pipe'] });
    let log = '';
    let polling = null;
    const say = (c) => server.stdin.write(`${c}\n`);
    const onData = (d) => {
      log += d;
      if (!polling && /Done \(/.test(log)) {
        if (!flattened(version)) for (const c of forceload(version, [X1, Z1, X2, Z2])) say(c);
        polling = setInterval(() => say(flattened(version) ? 'save-all' : 'save-all flush'), 2500);
      }
      if (polling && polling !== 'done' && /Saved the game|Saved the world|Save complete/.test(String(d))) {
        const r = cubit(['game-world-waiting', path.join(dir, 'world'), `${X1}`, `${Z1}`, `${X2}`, `${Z2}`], env);
        if (/^0 of/.test(r.out)) {
          clearInterval(polling);
          polling = 'done';
          say('stop');
        }
      }
    };
    server.stdout.on('data', onData);
    server.stderr.on('data', onData);
    const timer = setTimeout(() => server.kill(), 300000);
    server.on('exit', () => {
      clearTimeout(timer);
      if (polling && polling !== 'done') clearInterval(polling);
      writeFileSync(path.join(dir, 'generate.log'), log);
      polling === 'done' ? resolve(log) : reject(new Error(`the server did not generate the box; see ${path.join(dir, 'generate.log')}`));
    });
  });
}

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepare(out, 'regenerate', version, Number(process.env.CUBIT_GATE_PORT ?? 25621));
  const old = flattened(version) || !version.match(/^(1\.1[4-9]|1\.2|2\d)/);
  const bottom = flattened(version) || /^1\.1[3-7]/.test(version) ? 0 : -64;
  if (flattened(version)) {
    // 1.2.5 looks for a spawn of its own as it opens the corpus world, and makes the land there.
    if (version === '1.2.5') await runServer(dir, java, ['say LOADED']);
    const [sx, , sz] = /Spawn\s+(-?\d+) (-?\d+) (-?\d+)/.exec(cubit(['info', world], env).out).slice(1).map(Number);
    [X1, Z1] = [(sx >> 4) * 16, (sz >> 4) * 16];
    [X2, Z2] = [X1 + 31, Z1 + 31];
  } else [X1, Z1, X2, Z2] = [-256, -16, -225, 15];
  const box = [`${X1}`, `${bottom}`, `${Z1}`, `${X2}`, '255', `${Z2}`];
  const step = (args) => {
    const r = cubit(['stage', world, ...args], env);
    console.log(`  ${args[0]}: ${r.out.split(/\r?\n/).filter(Boolean).pop() ?? ''}`);
    return r.ok;
  };
  const exported = (name) => {
    const file = path.join(dir, `${name}.schem`);
    return cubit(['stage', world, 'export', ...box, file], env).ok ? file : null;
  };
  const biomes = () =>
    [X1 >> 4, X2 >> 4].flatMap((cx) => [Z1 >> 4, Z2 >> 4].flatMap((cz) => cubit(['chunk', world, `${cx}`, `${cz}`], env).out.split(/\r?\n/).filter((l) => /^section -?\d+ biome\t/.test(l) || /^blocks\/Level\/Biomes\t/.test(l)).map((l) => `${cx},${cz} ${l}`)));
  // 1.13 has no forceload: the world made for the server has its spawn in the box, whose chunks the spawn area makes.
  if (old) console.log('  Before 1.14 there is no forceload: the box is generated as the spawn area');

  const before = exported('before');
  const biomesBefore = biomes();
  if (!before || !step(['fill', ...box, 'stone']) || !step(['biome', ...box, 'minecraft:desert']) || !step(['save'])) return false;
  const gen = path.join(dir, 'gen');
  mkdirSync(gen, { recursive: true });
  for (const f of ['server.jar', 'eula.txt', 'server.properties']) spawnSync(process.platform === 'win32' ? 'cmd' : 'cp', process.platform === 'win32' ? ['/c', 'copy', '/y', path.join(dir, f), path.join(gen, f)] : [path.join(dir, f), path.join(gen, f)]);
  const made = cubit(['game-world', world, path.join(gen, 'world'), `${X1}`, `${Z1}`, `${X2}`, `${Z2}`], env);
  console.log(`  game-world: ${made.out}`);
  if (!made.ok) return false;
  const started = Date.now();
  await generate(gen, java, version, env);
  console.log(`  generated by the ${version} server in ${((Date.now() - started) / 1000).toFixed(1)} s`);
  if (!step(['regenerate', path.join(gen, 'world'), ...box]) || !step([negative ? 'discard' : 'save'])) return false;
  console.log(`  verify: ${verify(world)}`);

  const after = exported('after');
  // Exact: what Cubit put back is what the server generated.
  const generatedBox = path.join(dir, 'generated.schem');
  cubit(['stage', path.join(gen, 'world'), 'export', ...box, generatedBox], { ...env, CUBIT_STAGES: path.join(gen, 'stages') });
  const exact = spawnSync(check, ['--same', generatedBox, after], { encoding: 'utf8' });
  const blocksSame = exact.status === 0;
  console.log(`  against the server's generation: ${(exact.stdout + exact.stderr).trim().split(/\r?\n/)[0].replace(/^.*: /, '')}`);
  // Against the land the game first generated: the game decorates chunks in the order it makes them, and
  // where ore blobs and plants of neighbouring chunks meet, that order decides; the rest must be the same.
  const first = spawnSync(check, ['--same', before, after], { encoding: 'utf8', env: { ...process.env, CUBIT_SHOW_ALL: '1' } });
  const lines = (first.stdout + first.stderr).trim().split(/\r?\n/).slice(1);
  const name = (s) => /minecraft:([a-z_]+)/.exec(s)?.[1] ?? 'air';
  // Also what such an order decides whether it is made at all: a tree (logs and leaves); a dungeon,
  // placed only where its walls have the right number of openings, which a mineshaft carved first or
  // not changes, and which clears what it holds to cave air (mossy cobblestone, spawner, chest); the
  // mineshaft's pieces it clears (planks, fences, rails, cobwebs). Short grass was "grass" before 1.20.3.
  const decoration = /^(stone|granite|diorite|andesite|tuff|deepslate|gravel|dirt|clay|sand|air|cave_air|water|lava|bubble_column|obsidian|cobblestone|grass|short_grass|tall_grass|fern|large_fern|.*_ore|.*flower.*|dandelion|poppy|seagrass|tall_seagrass|kelp|kelp_plant|glow_lichen|moss_carpet|.*_leaves|.*_log|vine|mossy_cobblestone|spawner|chest|.*_planks|.*_fence|rail|cobweb)$/;
  const blockLines = lines.filter((l) => /^\s*-?\d+ -?\d+ -?\d+: /.test(l));
  const differing = new Map(blockLines.map((l) => [/^\s*(-?\d+ -?\d+ -?\d+):/.exec(l)[1], l]));
  // A trunk turns the grass block under it to dirt: grass and dirt swapped where a log above differs too.
  const underTrunk = (l) => {
    const [x, y, z] = /^\s*(-?\d+) (-?\d+) (-?\d+):/.exec(l).slice(1).map(Number);
    return /_log/.test(differing.get(`${x} ${y + 1} ${z}`) ?? '');
  };
  const other = blockLines.filter((l) => {
    const m = /: Some\("([^"]+)"\), expected (\S+)/.exec(l) ?? /: None, expected (\S+)/.exec(l);
    if (!m) return true;
    const [a, b] = [name(m[1] ?? ''), name(m[2] ?? m[1])];
    if (new Set([a, b]).has('grass_block') && new Set([a, b]).has('dirt')) return !underTrunk(l);
    return !decoration.test(a) || !decoration.test(b);
  });
  // Trees and vines stand in the thousands in a jungle (1.2.5's box is one), their order deciding each: counted apart.
  const plant = /^(air|.*_leaves|.*_log|vine|grass|fern|cocoa)$/;
  const plants = blockLines.filter((l) => {
    const m = /: Some\("([^"]+)"\), expected (\S+)/.exec(l);
    return m && plant.test(name(m[1])) && plant.test(name(m[2]));
  }).length;
  const volume = (X2 - X1 + 1) * (Z2 - Z1 + 1) * (256 - bottom);
  const share = (blockLines.length - plants) / volume;
  // Block entities may differ only with their blocks: a dungeon's spawner and chest where the blocks differ too.
  const entityLines = lines.filter((l) => !blockLines.includes(l));
  const entityPositions = entityLines.flatMap((l) => [...l.matchAll(/\(\[(-?\d+), (-?\d+), (-?\d+)\]/g)].map((m) => `${m[1]} ${m[2]} ${m[3]}`));
  const entitiesOk = entityLines.every((l) => /^\s*(block entities differ:|expected \[|found +\[|\d+ entities, expected \d+)/.test(l)) && entityPositions.every((p) => differing.has(p));
  const firstOk = share < 0.005 && other.length === 0 && entitiesOk;
  console.log(`  against the land first generated: ${blockLines.length} blocks differ (${plants} of plants, ${(share * 100).toFixed(3)} % else), ${other.length} not decoration${other.length ? `: ${other.slice(0, 3).join(' | ')}` : ''}; block entities ${entityPositions.length ? `differ at ${entityPositions.length} of those blocks` : 'the same'}${entitiesOk ? '' : ', some elsewhere'}`);
  const biomesAfter = biomes();
  const biomesSame = biomesBefore.length > 0 && biomesBefore.join('\n') === biomesAfter.join('\n');
  console.log(`  biomes: ${biomesSame ? 'as they were' : `differ (${biomesBefore.length} sections before, ${biomesAfter.length} after)`}`);
  const log = await runServer(dir, java, [...(flattened(version) ? [] : forceload(version, [X1, Z1, X2, Z2])), 'say LOADED']);
  // Before 1.13 a server says of each list of players it lacks that it does not load.
  const problems = problemsIn(log).filter((l) => !(flattened(version) && /Failed to (load|save) (user banlist|ip banlist|operators list|white-?list|banned|ops)|banned-(ips|players)|ops\.txt|white-list\.txt|FileNotFoundException/i.test(l)));
  console.log(`  server: ${problems.length} warnings or errors`);
  for (const l of problems.slice(0, 3)) console.log(`    ${l.trim().slice(0, 200)}`);
  const ok = negative ? !blocksSame && !biomesSame : blocksSame && biomesSame && firstOk && problems.length === 0;
  console.log(`  ${negative ? 'negative control' : 'gate'}: ${ok ? 'PASS' : 'FAIL'}`);
  return ok;
});
