// Brush gate: the terrain brushes through `cubit stage brush`, saved and
// checked by each version's server. On stone ground six blocks thick, high
// above the world near z 22, one scene per brush:
//
// - erode takes a one-block spike off the ground, and the ground stays;
// - dilate fills a one-block pit in it;
// - raise puts stone one block above the ground's top, lower takes the
//   ground's top block away;
// - gravity drops a floating gold block onto the ground;
// - snow lays a layer on the ground and freezes still water to ice;
// - splatter with decay 0 fills the whole sphere, and with decay 10 still
//   sets its centre;
// - a white 3 x 3 heightmap of intensity 3 raises 9 columns by two blocks.
//
//   node tools/gate/brushes.mjs <version>... [--negative] [--out <folder>]
import { writeFileSync } from 'node:fs';
import path from 'node:path';

import { blockIs, cubit, forceload, parseArgs, prepare, report, runGates, runServer, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();

/** Ground six blocks thick, 11 x 11 around (x, z), its top at y 100. */
const ground = (x, z, r = 5) => ['fill', String(x - r), '95', String(z - r), String(x + r), '100', String(z + r), 'stone'];

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepare(out, 'brushes', version, Number(process.env.CUBIT_GATE_PORT ?? 25613));
  const picture = path.join(dir, 'white.pgm');
  writeFileSync(picture, Buffer.concat([Buffer.from('P5\n3 3\n255\n'), Buffer.alloc(9, 255)]));
  const z = 22;
  const steps = [
    // Erode: a spike on the ground.
    ground(-189, z),
    ['fill', '-189', '101', String(z), '-189', '101', String(z), 'stone'],
    ['brush', 'erode', '-189', '101', String(z), '3'],
    // Dilate: a pit in the ground.
    ground(-277, z),
    ['fill', '-277', '100', String(z), '-277', '100', String(z), 'air'],
    ['brush', 'dilate', '-277', '100', String(z), '3'],
    // Raise and lower.
    ground(-260, z, 3),
    ['brush', 'raise', '-260', '100', String(z), '2'],
    ground(-250, z, 3),
    ['brush', 'lower', '-250', '100', String(z), '2'],
    // Gravity: a gold block floating three above the ground.
    ground(-240, z, 3),
    ['fill', '-240', '104', String(z), '-240', '104', String(z), 'gold_block'],
    ['brush', 'gravity', '-240', '102', String(z), '3'],
    // Snow: ground with still water in it.
    ground(-229, z, 4),
    ['fill', '-229', '100', String(z), '-229', '100', String(z), 'water'],
    ['brush', 'snow', '-229', '101', String(z), '3'],
    // Splatter in the air: decay 0 everywhere, decay 10 at least at the centre.
    ['brush', 'splatter', '-215', '104', String(z), '2', '0', '7', 'gold_block'],
    ['brush', 'splatter', '-208', '104', String(z), '3', '10', '7', 'gold_block'],
    // A heightmap on ground.
    ground(-200, z, 3),
    ['brush', 'heightmap', '-200', '100', String(z), '1', '3', picture],
    [negative ? 'discard' : 'save'],
  ];
  for (const s of steps) {
    const r = cubit(['stage', world, ...s], env);
    console.log(`  ${s.slice(0, 2).join(' ')}: ${r.out.split(/\r?\n/).filter(Boolean).pop() ?? ''}`);
    if (!r.ok) return false;
  }
  console.log(`  verify: ${verify(world)}`);
  const expected = [
    blockIs('ERODE-SPIKE-GONE', [-189, 101, z], 'stone', true),
    blockIs('ERODE-GROUND-STAYS', [-189, 100, z], 'stone'),
    blockIs('ERODE-GROUND-EDGE-STAYS', [-192, 100, z], 'stone'),
    blockIs('DILATE-PIT-FILLED', [-277, 100, z], 'stone'),
    blockIs('DILATE-NOTHING-ABOVE', [-277, 101, z], 'stone', true),
    blockIs('RAISE-ONE-UP', [-260, 101, z], 'stone'),
    blockIs('RAISE-NOT-TWO', [-260, 102, z], 'stone', true),
    blockIs('LOWER-TOP-GONE', [-250, 100, z], 'stone', true),
    blockIs('LOWER-BELOW-STAYS', [-250, 99, z], 'stone'),
    blockIs('GRAVITY-LANDED', [-240, 101, z], 'gold_block'),
    blockIs('GRAVITY-LEFT', [-240, 104, z], 'gold_block', true),
    blockIs('SNOW-LAYER', [-228, 101, z], 'snow[layers=1]'),
    blockIs('SNOW-ICE', [-229, 100, z], 'ice'),
    blockIs('SPLATTER-CENTRE', [-215, 104, z], 'gold_block'),
    blockIs('SPLATTER-EDGE', [-213, 104, z], 'gold_block'),
    blockIs('SPLATTER-DECAY-CENTRE', [-208, 104, z], 'gold_block'),
    blockIs('HEIGHTMAP-RAISED', [-200, 102, z], 'stone'),
    blockIs('HEIGHTMAP-CORNER', [-199, 102, z + 1], 'stone'),
    blockIs('HEIGHTMAP-NOT-HIGHER', [-200, 103, z], 'stone', true),
  ];
  const log = await runServer(dir, java, [...forceload(version, [-290, 10, -180, 34]), 'say LOADED', '', '', ...expected.map((e) => e[1])]);
  const ok = report({ expected, log, negative });
  console.log(`  verify after the game saved: ${verify(world)}`);
  return ok;
});
