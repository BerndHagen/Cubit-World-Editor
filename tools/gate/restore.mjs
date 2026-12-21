// Restore gate: a selection put back from a backup (`cubit stage ...
// restore`), judged by the game.
//
// 1. The server builds the area (x -250 to -241, y 100 to 103, z -12 to -3,
//    on a stone floor Cubit lays): a chest with five diamonds at C, and
//    three armor stands without gravity, tagged cubit_keep, cubit_gone and
//    cubit_left. It prints cubit_keep's and cubit_left's UUIDs.
// 2. Cubit backs the world up: it stages and saves a gold marker outside
//    the area, and the save keeps a backup of the world as saved.
// 3. The server damages the area: stone where the chest was (no drops),
//    cubit_gone killed, cubit_left taken out of the area to x -230.5. With
//    a pair such as 1.20.6:26.3 the newer server does this, after
//    upgrading the world with --forceUpgrade: the backup is then of an
//    older version, which Cubit brings into the world's. Cubit paints over
//    the biome it gave the area before the backup.
// 4. Cubit restores the area from that backup and saves.
// 5. The server finds: the chest with its diamonds; one cubit_keep, with
//    the UUID it had; one cubit_gone, back where it stood; two cubit_left,
//    the one that left and the restored one, with different UUIDs (the
//    game warns when two entities share one); the marker outside the area;
//    the biome of before the backup, by its name in the newer version (the
//    game tells it by block from 26.4, before that Cubit reads it from what
//    the game saved);
//    and no warning or error.
//
// With --negative the restore is discarded: the chest and cubit_gone stay
// gone and their checks fail.
//
//   node tools/gate/restore.mjs <version>|<old>:<new>... [--negative] [--out <folder>]
import { cpSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import path from 'node:path';

import { blockIs, corpus, cubit, forceload, parseArgs, prepare, problemsIn, report, runGates, runServer, verify } from './lib.mjs';

const { versions: runs, negative, out } = parseArgs();

const AREA = ['-250', '100', '-12', '-241', '103', '-3'];
const C = [-248, 101, -10];
const STANDS = { cubit_keep: -246.5, cubit_gone: -244.5, cubit_left: -242.5 };

/** The Java a version's server runs on, from the corpus. */
function javaFor(version) {
  const meta = JSON.parse(readFileSync(path.join(corpus, 'worlds', version, 'corpus.json'), 'utf8'));
  const dir = path.join(corpus, 'java', String(meta.java));
  return path.join(dir, readdirSync(dir)[0], 'bin', process.platform === 'win32' ? 'java.exe' : 'java');
}

/**
 * Commands that print the UUIDs of the entities with a tag: a word saying
 * which tag, then the game's own answer to `data get` for each.
 */
const sayUuid = (tag) => `say UUIDS-${tag}\nexecute as @e[tag=${tag}] run data get entity @s UUID\nsay UUIDS-END`;
/** The UUIDs printed for a tag (the last time it was asked), in order. */
function uuids(log, tag) {
  const start = log.lastIndexOf(`[Server] UUIDS-${tag}`);
  if (start < 0) return [];
  const end = log.indexOf('[Server] UUIDS-END', start);
  return [...log.slice(start, end < 0 ? undefined : end).matchAll(/has the following entity data: (\[I; [-\d, ]+\])/g)].map((m) => m[1]);
}

await runGates(runs, async (run) => {
  const [from, to = from] = run.split(':');
  // `from`'s world and server; an upgraded run has a folder of its own.
  const { dir, world, java, env } = prepare(out, to === from ? 'restore' : `restore-to-${to}`, from, Number(process.env.CUBIT_GATE_PORT ?? 25619));
  const area = forceload(from, [-250, -12, -225, -3]);
  const step = (args) => {
    const r = cubit(['stage', world, ...args], env);
    console.log(`  ${args[0]}: ${r.out.split(/\r?\n/).filter(Boolean).pop() ?? ''}`);
    return r;
  };
  if (!step(['fill', '-250', '100', '-12', '-225', '100', '-3', 'stone']).ok || !step(['save']).ok) return false;

  // 1. The game builds the area. Items name their count both ways: Count before 1.20.5, count since; each ignores the other.
  const built = await runServer(dir, java, [
    ...area,
    'say LOADED',
    `setblock ${C.join(' ')} minecraft:chest{Items:[{Slot:0b,id:"minecraft:diamond",Count:5b,count:5}]}`,
    ...Object.entries(STANDS).map(([tag, x]) => `summon minecraft:armor_stand ${x} 101 -6.5 {NoGravity:1b,Tags:["${tag}"]}`),
    '',
    sayUuid('cubit_keep'),
    sayUuid('cubit_left'),
  ]);
  const made = (built.match(/Summoned new/g) ?? []).length;
  const keepBefore = uuids(built, 'cubit_keep');
  const leftBefore = uuids(built, 'cubit_left');
  console.log(`  built: ${made}/3 summoned, keep ${keepBefore[0] ?? '?'}; ${problemsIn(built).length} warnings or errors`);
  if (made !== 3 || keepBefore.length !== 1 || leftBefore.length !== 1 || problemsIn(built).length > 0) return false;
  rmSync(path.join(world, 'session.lock'), { force: true });

  // 2. A backup of the world as built, its area snowy: the biome 1.18 renamed.
  const snowy = Number(from.split('.')[1]) < 18 && from.startsWith('1.') ? 'snowy_tundra' : 'snowy_plains';
  if (!step(['biome', ...AREA, snowy]).ok) return false;
  if (!step(['fill', '-230', '101', '-4', '-230', '101', '-4', 'gold_block']).ok || !step(['save']).ok) return false;
  const backup = cubit(['backups', world], env).out.split(/\r?\n/).filter(Boolean).at(-1)?.split(/\s+/)[0];
  console.log(`  backup: ${backup}`);

  // 3. The game damages the area, upgrading the world first when it is newer.
  let damageJava = java;
  if (to !== from) {
    cpSync(path.join(corpus, 'servers', to, 'server.jar'), path.join(dir, 'server.jar'));
    damageJava = javaFor(to);
  }
  const damaged = await runServer(
    dir,
    damageJava,
    [
      ...forceload(to, [-250, -12, -225, -3]),
      'say LOADED',
      `setblock ${C.join(' ')} minecraft:stone`,
      'kill @e[tag=cubit_gone]',
      'tp @e[tag=cubit_left] -230.5 101 -6.5',
      sayUuid('cubit_keep'),
    ],
    to !== from ? ['--forceUpgrade'] : [],
  );
  rmSync(path.join(world, 'session.lock'), { force: true });
  const keepDamaged = uuids(damaged, 'cubit_keep');
  console.log(`  damaged${to !== from ? ` by ${to}, upgraded` : ''}: keep ${keepDamaged[0] ?? '?'}; ${problemsIn(damaged).length} warnings or errors`);
  if (keepDamaged[0] !== keepBefore[0]) return false;

  // 4. The biome painted over, Cubit restores the area.
  if (!step(['biome', ...AREA, 'desert']).ok || !step(['save']).ok) return false;
  const restored = step(['restore', backup, ...AREA]);
  for (const l of restored.out.split(/\r?\n/).slice(0, -1)) console.log(`    ${l}`);
  if (!restored.ok || !step([negative ? 'discard' : 'save']).ok) return false;
  console.log(`  verify: ${verify(world)}`);

  // 5. The game judges it.
  const count = (tag, n) => [
    `${tag.toUpperCase()}-${n}`,
    `execute store result storage cubit:gate ${tag} int 1 if entity @e[tag=${tag}]\nexecute if data storage cubit:gate {${tag}:${n}} run say ${tag.toUpperCase()}-${n}`,
  ];
  const expected = [
    blockIs('CHEST', C, 'chest'),
    ['DIAMONDS', `execute if data block ${C.join(' ')} Items[{id:"minecraft:diamond"}] run say DIAMONDS`],
    count('cubit_keep', 1),
    count('cubit_gone', 1),
    ['GONE-PLACE', `execute if entity @e[tag=cubit_gone,x=${STANDS.cubit_gone},y=101,z=-6.5,distance=..0.5] run say GONE-PLACE`],
    count('cubit_left', 2),
    ['LEFT-OUTSIDE', 'execute if entity @e[tag=cubit_left,x=-230.5,y=101,z=-6.5,distance=..0.5] run say LEFT-OUTSIDE'],
    blockIs('MARKER', [-230, 101, -4], 'gold_block'),
  ];
  const byBlock = !to.startsWith('1.') && Number(to.split('.')[1]) >= 4;
  if (byBlock) for (const [i, p] of [['LOW', '-250 100 -12'], ['HIGH', '-241 103 -3']]) expected.push([`BIOME-${i}`, `execute if biome ${p} minecraft:snowy_plains run say BIOME-${i}`]);
  const judged = await runServer(dir, damageJava, [...forceload(to, [-250, -12, -225, -3]), 'say LOADED', '', '', ...expected.map((e) => e[1]), sayUuid('cubit_keep'), sayUuid('cubit_left')]);
  const keepAfter = uuids(judged, 'cubit_keep');
  const leftAfter = uuids(judged, 'cubit_left');
  const sameKeep = keepAfter.length === 1 && keepAfter[0] === keepBefore[0];
  const leftApart = leftAfter.length === 2 && leftAfter[0] !== leftAfter[1] && leftAfter.includes(leftBefore[0]);
  console.log(`  keep ${sameKeep ? 'kept its UUID' : `UUID ${keepAfter.join(', ')}: FAIL`}; left ${leftApart ? 'twice, its own UUID outside and a new one inside' : `${leftAfter.join(', ')}: FAIL`}`);
  const biome = cubit(['biome-at', world, '-246', '101', '-8'], env).out.trim();
  const wanted = negative ? 'minecraft:desert' : `minecraft:${to.startsWith('1.') && Number(to.split('.')[1]) < 18 ? 'snowy_tundra' : 'snowy_plains'}`;
  console.log(`  biome after the game saved: ${biome}${biome === wanted ? '' : `, not ${wanted}: FAIL`}`);
  const ok = report({ expected, log: judged, negative, extraOk: sameKeep && leftApart && biome === wanted }) && biome === wanted;
  console.log(`  verify after the game saved: ${verify(world)}`);
  return ok;
});
