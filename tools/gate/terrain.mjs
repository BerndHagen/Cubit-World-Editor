// Terrain gate: hollowing and naturalizing through `cubit stage`, saved and
// checked by each version's server. A stone cube is hollowed (its inside
// air, its walls and roof kept) and another hollowed with glass inside two
// thick; a stone block with snow on one column and glass on another is
// naturalized (grass, snowy under the snow, three of dirt, stone; the glass
// stays). Near x -240 z 0, high above the ground.
//
//   node tools/gate/terrain.mjs <version>... [--negative] [--out <folder>]
import { blockIs, cubit, forceload, parseArgs, prepare, report, runGates, runServer, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepare(out, 'terrain', version, 25611);
  const steps = [
    ['fill', '-246', '100', '-6', '-242', '104', '-2', 'stone'],
    ['hollow', '-247', '99', '-7', '-241', '105', '-1'],
    ['fill', '-238', '100', '-6', '-232', '106', '0', 'stone'],
    ['hollow', '-239', '99', '-7', '-231', '107', '1', '2', 'glass'],
    ['fill', '-246', '100', '4', '-244', '108', '6', 'stone'],
    ['fill', '-245', '109', '5', '-245', '109', '5', 'glass'],
    ['fill', '-246', '109', '4', '-246', '109', '4', 'snow'],
    ['naturalize', '-246', '100', '4', '-244', '110', '6'],
    [negative ? 'discard' : 'save'],
  ];
  for (const s of steps) {
    const r = cubit(['stage', world, ...s], env);
    console.log(`  ${s[0]}: ${r.out.split(/\r?\n/).filter(Boolean).pop() ?? ''}`);
    if (!r.ok) return false;
  }
  console.log(`  verify: ${verify(world)}`);
  const expected = [
    blockIs('HOLLOW-INSIDE-NOT-STONE', [-244, 102, -4], 'stone', true),
    blockIs('HOLLOW-WALL', [-246, 102, -4], 'stone'),
    blockIs('HOLLOW-ROOF', [-244, 104, -4], 'stone'),
    blockIs('THICK-INSIDE-GLASS', [-235, 103, -3], 'glass'),
    blockIs('THICK-SECOND-LAYER', [-237, 103, -3], 'stone'),
    blockIs('GRASS', [-244, 108, 6], 'grass_block'),
    blockIs('SNOWY-GRASS', [-246, 108, 4], 'grass_block[snowy=true]'),
    blockIs('GLASS-STAYS', [-245, 109, 5], 'glass'),
    blockIs('DIRT-TOP', [-244, 107, 6], 'dirt'),
    blockIs('DIRT-BOTTOM', [-244, 105, 6], 'dirt'),
    blockIs('STONE-BELOW', [-244, 104, 6], 'stone'),
  ];
  const log = await runServer(dir, java, [...forceload(version, [-250, -12, -227, 11]), 'say LOADED', '', '', ...expected.map((e) => e[1])]);
  const ok = report({ expected, log, negative });
  console.log(`  verify after the game saved: ${verify(world)}`);
  return ok;
});
