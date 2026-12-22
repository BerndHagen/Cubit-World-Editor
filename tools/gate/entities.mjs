// Entity gate: the game puts an armor stand, an item frame and a two-wide
// painting on a small structure; Cubit copies it with them and pastes it
// turned and mirrored both ways through `cubit stage`; the server then
// finds each entity where it belongs, facing the right way, and keeps the
// paintings (one that does not hang on a wall drops in its first ticks).
//
//   node tools/gate/entities.mjs <version>... [--negative] [--out <folder>]
import { renameSync, rmSync } from 'node:fs';
import path from 'node:path';

import { blockIs, cubit, forceload, parseArgs, prepare, problemsIn, report, runGates, runServer, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepare(out, 'entities', version, Number(process.env.CUBIT_GATE_PORT ?? 25609));
  const stage = (steps) => {
    for (const s of steps) {
      const r = cubit(['stage', world, ...s], env);
      console.log(`  ${s[0]}: ${r.out.split(/\r?\n/).filter(Boolean).pop() ?? ''}`);
      if (!r.ok) return false;
    }
    return true;
  };
  const area = forceload(version, [-250, -12, -236, 10]);
  // The structure: a floor, a wall along its south edge, stairs at the north edge.
  const built = stage([
    ['fill', '-250', '100', '-12', '-246', '100', '-10', 'stone_bricks'],
    ['fill', '-250', '101', '-10', '-246', '102', '-10', 'stone_bricks'],
    ['fill', '-250', '101', '-12', '-250', '101', '-12', 'oak_stairs[facing=north]'],
    ['save'],
  ]);
  if (!built) return false;
  // The game puts entities on it: a stand facing north, a frame and the painting on the wall's north face.
  // Hanging entities name their block as TileX/Y/Z before 1.21.5 and block_pos since; each version reads its own.
  // Pos is there for loading only (summon moves the entity afterwards): the game refuses a block far from it.
  const first = await runServer(dir, java, [
    ...area,
    'say LOADED',
    'summon armor_stand -249.5 101 -11.5 {Rotation:[180f,0f],NoGravity:1b,Invisible:0b}',
    'summon item_frame -248 101 -11 {Pos:[-247.5d,101.5d,-10.97d],Facing:2b,facing:2b,TileX:-248,TileY:101,TileZ:-11,block_pos:[I;-248,101,-11]}',
    'summon painting -248 102 -11 {Pos:[-248.0d,102.5d,-10.97d],Facing:2b,facing:2b,TileX:-248,TileY:102,TileZ:-11,block_pos:[I;-248,102,-11],Motive:"minecraft:pool",variant:"minecraft:pool"}',
    '',
  ]);
  renameSync(path.join(dir, 'run.log'), path.join(dir, 'summon.log'));
  const made = (first.match(/Summoned new/g) ?? []).length;
  console.log(`  summoned ${made}/3; ${problemsIn(first).length} warnings or errors`);
  for (const l of problemsIn(first).slice(0, 5)) console.log(`    ${l.trim().slice(0, 220)}`);
  if (made !== 3 || problemsIn(first).length > 0) return false;
  rmSync(path.join(world, 'session.lock'), { force: true });
  // Copied with the entities: turned clockwise to x -240..-238, z 0..4; mirrored north to south
  // at z 6..8; mirrored east to west at x -240..-236, z 12..14, where the painting's width moves to its other side.
  const pasted = stage([
    ['paste', '-250', '100', '-12', '-246', '102', '-10', '-240', '100', '0', '1'],
    ['paste', '-250', '100', '-12', '-246', '102', '-10', '-240', '100', '6', '0', 'north_south'],
    ['paste', '-250', '100', '-12', '-246', '102', '-10', '-240', '100', '12', '0', 'east_west'],
    [negative ? 'discard' : 'save'],
  ]);
  if (!pasted) return false;
  console.log(`  verify: ${verify(world)}`);
  const near = (type, x, y, z, extra = '') => `@e[type=minecraft:${type},x=${x},y=${y},z=${z},distance=..0.7${extra}]`;
  const box = (type, x, y, z, dx, dy, dz, extra = '') => `@e[type=minecraft:${type},x=${x},y=${y},z=${z},dx=${dx},dy=${dy},dz=${dz}${extra}]`;
  const entity = (word, selector) => [word, `execute if entity ${selector} run say ${word}`];
  // Painting facing is `Facing` before 1.21 and `facing` since; either answers.
  const facing = (word, selector) => [word, ['Facing', 'facing'].map((k) => `execute if entity ${selector.replace('FACING', k)} run say ${word}`).join('\n')];
  const expected = [
    entity('SOURCE-STAND', near('armor_stand', -249.5, 101, -11.5)),
    entity('TURN-STAND', near('armor_stand', -237.5, 101, 0.5, ',y_rotation=-91..-89')),
    entity('MIRROR-STAND', near('armor_stand', -239.5, 101, 8.5, ',y_rotation=-1..1')),
    entity('TURN-FRAME', box('item_frame', -239, 101, 2, 0.99, 0.99, 0.99, ',nbt={Facing:5b}')),
    entity('MIRROR-FRAME', box('item_frame', -238, 101, 7, 0.99, 0.99, 0.99, ',nbt={Facing:3b}')),
    entity('TURN-PAINTING', '@e[type=minecraft:painting,x=-238.96875,y=102.5,z=2.0,distance=..0.3]'),
    entity('MIRROR-PAINTING', '@e[type=minecraft:painting,x=-238.0,y=102.5,z=7.03125,distance=..0.3]'),
    entity('SOURCE-PAINTING', '@e[type=minecraft:painting,x=-248.0,y=102.5,z=-10.03125,distance=..0.3]'),
    blockIs('TURN-STAIRS', [-238, 101, 0], 'oak_stairs[facing=east]'),
    entity('FLIP-STAND', near('armor_stand', -235.5, 101, 12.5)),
    entity('FLIP-FRAME', box('item_frame', -238, 101, 13, 0.99, 0.99, 0.99, ',nbt={Facing:2b}')),
    entity('FLIP-PAINTING', '@e[type=minecraft:painting,x=-237.0,y=102.5,z=13.96875,distance=..0.3]'),
    facing('TURN-PAINTING-FACING', box('painting', -240, 100, 0, 3, 3, 5, ',nbt={FACING:3b}')),
    facing('MIRROR-PAINTING-FACING', box('painting', -240, 100, 6, 5, 3, 3, ',nbt={FACING:0b}')),
  ];
  // The source's entities were summoned by the game, so they answer under --negative too.
  const fromGame = new Set(['SOURCE-STAND', 'SOURCE-PAINTING']);
  const checked = negative ? expected.filter(([w]) => !fromGame.has(w)) : expected;
  const log = await runServer(dir, java, [...area, 'say LOADED', '', '', ...checked.map((e) => e[1])]);
  const ok = report({ expected: checked, log, negative });
  console.log(`  verify after the game saved: ${verify(world)}`);
  return ok;
});
