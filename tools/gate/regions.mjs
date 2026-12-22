// Region gate: shapes, box walls and faces, a line, a curve, a hollow thick
// line, an overlay and a move,
// staged through `cubit stage` and saved; the game's own server then counts
// each shape's blocks and finds the moved chest, its contents and the moved
// armor stand where they belong.
//
//   node tools/gate/regions.mjs <version>... [--negative] [--out <folder>]
//
// Each shape is of its own wool in the open sky, so the number of blocks
// Cubit says it changed is the number of that wool there. The server counts
// a wool by replacing it within the shape's box (`fill ... replace`), whose
// answer names how many blocks it changed.
import { renameSync, rmSync } from 'node:fs';
import path from 'node:path';

import { blockIs, cubit, forceload, parseArgs, prepare, problemsIn, report, runGates, runServer, saidIn, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();

const atLeast = (version, than) => {
  const a = version.split('.').map(Number);
  const b = than.split('.').map(Number);
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    if ((a[i] ?? 0) !== (b[i] ?? 0)) return (a[i] ?? 0) > (b[i] ?? 0);
  }
  return true;
};

// What Cubit stages: [wool, the box that holds it, the stage command]. The
// boxes lie apart, each under the game's fill limit of 32,768 blocks.
const SHAPES = [
  ['red_wool', [-242, 156, -10, -234, 164, -2], ['sphere', '-238', '160', '-6', '3', 'red_wool']],
  ['orange_wool', [-242, 156, 2, -234, 164, 10], ['sphere', '-238', '160', '6', '3', 'orange_wool', 'hollow']],
  ['yellow_wool', [-233, 150, -9, -227, 153, -3], ['cyl', '-230', '150', '-6', '2', '4', 'yellow_wool']],
  ['lime_wool', [-235, 150, 1, -225, 154, 11], ['cone', '-230', '150', '6', '4', '5', 'lime_wool']],
  ['cyan_wool', [-250, 150, 2, -242, 154, 10], ['pyramid', '-246', '150', '6', '4', 'cyan_wool', 'hollow']],
  ['blue_wool', [-250, 170, -12, -244, 173, -6], ['walls', '-250', '170', '-12', '-244', '173', '-6', 'blue_wool']],
  ['purple_wool', [-242, 170, -12, -236, 173, -6], ['faces', '-242', '170', '-12', '-236', '173', '-6', 'purple_wool', '2']],
  ['magenta_wool', [-251, 179, -1, -229, 187, 9], ['line', 'magenta_wool', '1', '-250', '180', '0', '-230', '186', '8']],
  ['pink_wool', [-251, 188, -3, -229, 199, 11], ['curve', 'pink_wool', '0', '-250', '190', '0', '-240', '196', '8', '-230', '190', '0']],
  ['light_blue_wool', [-252, 202, 0, -228, 210, 8], ['line', 'light_blue_wool', '3', '-248', '206', '4', '-232', '206', '4', 'hollow']],
  ['snow_block', [-250, 141, 0, -240, 141, 8], ['overlay', '-250', '135', '0', '-240', '145', '8', 'snow_block', '1', 'grass_block']],
];

/** How many blocks a `cubit stage` command says it changed. */
const changed = (text) => Number(/ - (\d+) blocks/.exec(text)?.[1] ?? NaN);

await runGates(versions, async (version) => {
  const { dir, world, java, env, old113 } = prepare(out, 'regions', version, Number(process.env.CUBIT_GATE_PORT ?? 25612));
  const stage = (steps) => {
    const counts = [];
    for (const s of steps) {
      const r = cubit(['stage', world, ...s], env);
      console.log(`  ${s[0]}: ${r.out.split(/\r?\n/).filter(Boolean).pop() ?? ''}`);
      if (!r.ok) return null;
      counts.push(changed(r.out));
    }
    return counts;
  };
  const area = forceload(version, [-251, -12, -225, 12]);
  // Ground for the move and the overlay: a floor under the move's box, a
  // grass platform with a log standing on it.
  const built = stage([
    ['fill', '-247', '100', '-10', '-242', '100', '4', 'stone'],
    ['fill', '-250', '140', '0', '-240', '140', '8', 'grass_block'],
    ['fill', '-245', '141', '4', '-245', '143', '4', 'oak_log'],
    ['save'],
  ]);
  if (!built) return false;
  // The game puts a chest with diamonds and an armor stand in the box to move.
  const items = atLeast(version, '1.20.5') ? '{Slot:0b,id:"minecraft:diamond",count:3}' : '{Slot:0b,id:"minecraft:diamond",Count:3b}';
  const first = await runServer(dir, java, [
    ...area,
    'say LOADED',
    `setblock -245 101 -8 minecraft:chest{Items:[${items}]}`,
    'summon armor_stand -243.5 101 -7.5 {NoGravity:1b}',
  ]);
  renameSync(path.join(dir, 'run.log'), path.join(dir, 'build.log'));
  if (problemsIn(first).length > 0 || !/Summoned new/.test(first)) {
    console.log('  the game did not build the chest and stand');
    return false;
  }
  rmSync(path.join(world, 'session.lock'), { force: true });
  const counts = stage([...SHAPES.map((s) => s[2]), ['move', '-246', '101', '-9', '-243', '102', '-6', '0', '0', '10'], [negative ? 'discard' : 'save']]);
  if (!counts) return false;
  console.log(`  verify: ${verify(world)}`);
  // The game counts each wool, then the move is checked block by block.
  const countCommands = SHAPES.flatMap(([wool, b]) => [`say COUNT ${wool}`, `fill ${b.join(' ')} minecraft:white_concrete replace minecraft:${wool}`]);
  const expected = [
    blockIs('CHEST-MOVED', [-245, 101, 2], 'chest'),
    blockIs('CHEST-GONE', [-245, 101, -8], 'air'),
    ...(old113 ? [] : [['CHEST-HOLDS', 'execute if data block -245 101 2 Items[0] run say CHEST-HOLDS']]),
    ['STAND-MOVED', 'execute if entity @e[type=minecraft:armor_stand,x=-244,y=101,z=2,dx=1,dy=1,dz=1] run say STAND-MOVED'],
    ['STAND-GONE', 'execute unless entity @e[type=minecraft:armor_stand,x=-244,y=101,z=-8,dx=1,dy=1,dz=1] run say STAND-GONE'],
    // Below the moved box: holds whether or not the move was saved.
    blockIs('FLOOR-STAYS', [-245, 100, -8], 'air', true),
    blockIs('SNOW-ON-GRASS', [-250, 141, 0], 'snow_block'),
    blockIs('NO-SNOW-ON-LOG', [-245, 144, 4], 'snow_block', true),
    blockIs('SPHERE-CENTRE', [-238, 160, -6], 'red_wool'),
    blockIs('CURVE-THROUGH-MIDDLE', [-240, 196, 8], 'pink_wool'),
    blockIs('CURVE-THROUGH-END', [-230, 190, 0], 'pink_wool'),
    blockIs('TUBE-WALL', [-240, 209, 4], 'light_blue_wool'),
    blockIs('TUBE-EMPTY', [-240, 206, 4], 'light_blue_wool', true),
    blockIs('HOLLOW-CENTRE', [-238, 160, 6], 'orange_wool', true),
  ];
  const log = await runServer(dir, java, [...area, 'say LOADED', '', '', ...expected.map((e) => e[1]), ...countCommands]);
  // Each count follows its marker: "Successfully filled N blocks", or none filled.
  const found = new Map();
  let current = null;
  for (const line of log.split(/\r?\n/)) {
    const marker = /\[Server\] COUNT (\S+)/.exec(line);
    if (marker) current = marker[1];
    else if (current && /filled (\d+) block/i.test(line)) {
      found.set(current, Number(/filled (\d+) block/i.exec(line)[1]));
      current = null;
    } else if (current && /No blocks were filled/i.test(line)) {
      found.set(current, 0);
      current = null;
    }
  }
  let countsOk = true;
  for (const [i, [wool]] of SHAPES.entries()) {
    const want = counts[i];
    const got = found.get(wool);
    const same = got === want;
    console.log(`  ${wool}: Cubit ${want}, game ${got ?? 'no answer'}${same ? '' : '  <- differs'}`);
    countsOk &&= negative ? got !== want : same;
  }
  const said = saidIn(log);
  console.log(`  said: ${[...said].filter((w) => expected.some((e) => e[0] === w)).join(' ')}`);
  const ok = report({ expected, log, negative, extraOk: countsOk });
  console.log(`  verify after the game saved: ${verify(world)}`);
  return negative ? ok && countsOk : ok;
});
