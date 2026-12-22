// Paste gate: a structure copied, pasted turned and mirrored across the
// border of regions -1/-1 and -1/0 (z 0) through `cubit stage`, saved and
// checked by each version's server, block entities included (1.14 on:
// 1.13 has no `execute if data`).
//
//   node tools/gate/paste.mjs <version>... [--negative] [--out <folder>]
import { blockIs, cubit, forceload, parseArgs, prepare, report, runGates, runServer, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();

await runGates(versions, async (version) => {
  const { dir, world, java, env, old113 } = prepare(out, 'paste', version, Number(process.env.CUBIT_GATE_PORT ?? 25608));
  // The structure, in region -1 -1: a floor 5 x 3 at y 100 and a row on it at z -12.
  const steps = [
    ['fill', '-250', '100', '-12', '-246', '100', '-10', 'stone_bricks'],
    ['fill', '-250', '101', '-12', '-250', '101', '-12', 'oak_stairs[facing=north]'],
    ['fill', '-249', '101', '-12', '-249', '101', '-12', 'chest[facing=east]'],
    ['fill', '-248', '101', '-12', '-248', '101', '-12', 'oak_log[axis=x]'],
    ['fill', '-247', '101', '-12', '-247', '101', '-12', 'white_banner[rotation=0]'],
    // Turned clockwise into region -1 0 (z 0 to 4); mirrored north to south at z 6 to 8.
    ['paste', '-250', '100', '-12', '-246', '101', '-10', '-240', '100', '0', '1'],
    ['paste', '-250', '100', '-12', '-246', '101', '-10', '-240', '100', '6', '0', 'north_south'],
    [negative ? 'discard' : 'save'],
  ];
  for (const s of steps) {
    const r = cubit(['stage', world, ...s], env);
    console.log(`  ${s[0]}: ${r.out.split(/\r?\n/).filter(Boolean).pop() ?? ''}`);
    if (!r.ok) return false;
  }
  console.log(`  verify: ${verify(world)}`);
  const expected = [
    // Turned: local (x, z) lands at (2 - z, x).
    blockIs('TURN-STAIRS', [-238, 101, 0], 'oak_stairs[facing=east]'),
    blockIs('TURN-CHEST', [-238, 101, 1], 'chest[facing=south]'),
    blockIs('TURN-LOG', [-238, 101, 2], 'oak_log[axis=z]'),
    blockIs('TURN-BANNER', [-238, 101, 3], 'white_banner[rotation=4]'),
    blockIs('TURN-FLOOR', [-240, 100, 4], 'stone_bricks'),
    // Mirrored north to south: z becomes 2 - z.
    blockIs('MIRROR-STAIRS', [-240, 101, 8], 'oak_stairs[facing=south]'),
    blockIs('MIRROR-CHEST', [-239, 101, 8], 'chest[facing=east]'),
    blockIs('MIRROR-LOG', [-238, 101, 8], 'oak_log[axis=x]'),
    blockIs('MIRROR-BANNER', [-237, 101, 8], 'white_banner[rotation=8]'),
    blockIs('SOURCE-STAIRS', [-250, 101, -12], 'oak_stairs[facing=north]'),
    ...(old113
      ? []
      : [
          ['TURN-CHEST-DATA', 'execute if data block -238 101 1 {} run say TURN-CHEST-DATA'],
          ['MIRROR-BANNER-DATA', 'execute if data block -237 101 8 {} run say MIRROR-BANNER-DATA'],
        ]),
  ];
  const log = await runServer(dir, java, [...forceload(version, [-250, -12, -236, 10]), 'say LOADED', '', '', ...expected.map((e) => e[1])]);
  const ok = report({ expected, log, negative });
  console.log(`  verify after the game saved: ${verify(world)}`);
  return ok;
});
