// Terrain gate: hollowing and naturalizing through `cubit stage`, saved and
// checked by each version's server. A stone cube is hollowed (its inside
// air, its walls and roof kept) and another hollowed with glass inside two
// thick; a stone block with snow on one column and glass on another is
// naturalized (grass, snowy under the snow, three of dirt, stone; the glass
// stays). Thawed: snow on snowy grass melts (the grass no longer snowy), ice
// turns to water, snow under a slab stays. Greened: open dirt, dirt under a
// flower and dirt under snow (snowy) become grass; dirt under stone and coarse
// dirt stay, coarse dirt turning with `coarse`. Near x -240 z 0, high above
// the ground.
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
    // Thaw: x -238 to -236, z 4.
    ['fill', '-238', '100', '4', '-232', '100', '8', 'stone'],
    ['fill', '-238', '101', '4', '-238', '101', '4', 'grass_block[snowy=true]'],
    ['fill', '-238', '102', '4', '-238', '102', '4', 'snow'],
    ['fill', '-237', '101', '4', '-237', '101', '4', 'ice'],
    ['fill', '-236', '101', '4', '-236', '101', '4', 'snow'],
    ['fill', '-236', '103', '4', '-236', '103', '4', 'stone_slab'],
    ['thaw', '-238', '100', '4', '-236', '104', '4'],
    // Green: x -238 to -233, z 8.
    ['fill', '-238', '101', '8', '-234', '101', '8', 'dirt'],
    ['fill', '-237', '102', '8', '-237', '102', '8', 'dandelion'],
    ['fill', '-236', '102', '8', '-236', '102', '8', 'stone'],
    ['fill', '-235', '101', '8', '-235', '101', '8', 'coarse_dirt'],
    ['fill', '-234', '102', '8', '-234', '102', '8', 'snow'],
    ['green', '-238', '100', '8', '-234', '103', '8'],
    ['fill', '-233', '101', '8', '-233', '101', '8', 'coarse_dirt'],
    ['green', '-233', '100', '8', '-233', '103', '8', 'coarse'],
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
    blockIs('THAW-SNOW-GONE', [-238, 102, 4], 'snow', true),
    blockIs('THAW-GRASS-BARE', [-238, 101, 4], 'grass_block[snowy=false]'),
    blockIs('THAW-ICE-WATER', [-237, 101, 4], 'water'),
    blockIs('THAW-UNDER-SLAB', [-236, 101, 4], 'snow'),
    blockIs('GREEN-OPEN', [-238, 101, 8], 'grass_block[snowy=false]'),
    blockIs('GREEN-UNDER-FLOWER', [-237, 101, 8], 'grass_block'),
    blockIs('GREEN-FLOWER-STAYS', [-237, 102, 8], 'dandelion'),
    blockIs('GREEN-UNDER-STONE', [-236, 101, 8], 'dirt'),
    blockIs('GREEN-COARSE-STAYS', [-235, 101, 8], 'coarse_dirt'),
    blockIs('GREEN-SNOWY', [-234, 101, 8], 'grass_block[snowy=true]'),
    blockIs('GREEN-COARSE', [-233, 101, 8], 'grass_block'),
  ];
  const log = await runServer(dir, java, [...forceload(version, [-250, -12, -227, 11]), 'say LOADED', '', '', ...expected.map((e) => e[1])]);
  const ok = report({ expected, log, negative });
  console.log(`  verify after the game saved: ${verify(world)}`);
  return ok;
});
