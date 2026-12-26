// Has the game's server (26.3, 26.4.1 for what came with it) place its natural features, for features.mjs to
// compare Cubit's with: an empty flat world in which each kind gets areas of
// its own, 64 places to an area, 32 blocks apart, in the surroundings it is
// for (open ground, under water, inside rock, under a roof). Every one is
// read back block by block (mca.mjs, without Cubit) and kept, relative to
// where it was placed, in <out>/feature-<kind>.json: a list of features,
// each a list of [x, y, z, state] of what is not as it was before.
import { appendFileSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { prepare, runServer } from './lib.mjs';
import { openWorld } from './mca.mjs';

const SPACING = 32;
const SIDE = 256;
const HALF = SPACING / 2;
/** Where features are placed, and how far below and above it is filled and read. */
const Y = 0;
const BELOW = 24;
const ABOVE = 32;

/**
 * Cubit's kinds: the game's feature, the ground from the block below the
 * place down, what is at the place and above it, and a roof this many
 * blocks above it, if any: a layer of netherrack, or with `ceiling` that
 * block from there up. `kind` names Cubit's where the name here says more.
 * `near` is the share of places that may differ where how the game winds a
 * shape is only known from what it placed.
 */
export const FEATURES = [
  ['boulder', 'forest_rock', 'grass_block', 'air'],
  ['ice_spike', 'ice_spike', 'snow_block', 'air'],
  ['sand_disk', 'disk_sand', 'dirt', 'water'],
  ['gravel_disk', 'disk_gravel', 'dirt', 'water'],
  ['clay_disk', 'disk_clay', 'dirt', 'water'],
  ['ice_disk', 'ice_patch', 'snow_block', 'air'],
  ['iron_vein', 'ore_iron', 'stone', 'stone'],
  ['coal_vein', 'ore_coal', 'stone', 'stone'],
  ['dirt_vein', 'ore_dirt', 'stone', 'stone'],
  ['glowstone', 'glowstone_extra', 'air', 'air', 1],
  ['geode', 'amethyst_geode', 'stone', 'stone'],
  ['basalt_columns', 'small_basalt_columns', 'blackstone', 'air'],
  ['large_basalt_columns', 'large_basalt_columns', 'blackstone', 'air'],
  ['basalt_blob', 'basalt_blobs', 'netherrack', 'netherrack'],
  ['coral', 'warm_ocean_vegetation', 'sand', 'water'],
  ['lava_lake', 'lake_lava', 'stone', 'air'],
  ['hay_pile', 'pile_hay', 'grass_block', 'air'],
  ['fallen_oak', 'fallen_oak_tree', 'grass_block', 'air'],
  ['fallen_spruce', 'fallen_spruce_tree', 'grass_block', 'air'],
  ['end_island', 'end_island', 'air', 'air'],
  ['kelp', 'kelp', 'sand', 'water'],
  ['bamboo', 'bamboo_some_podzol', 'grass_block', 'air'],
  ['cactus', 'cactus', 'sand', 'air'],
  ['ice_crystal', 'ice_crystal', 'packed_ice', 'air', undefined, { version: '26.4.1' }],
  ['ice_crevasse', 'ice_crevasse', 'packed_ice', 'air', undefined, { version: '26.4.1', near: 0.08 }],
  ['icicle_cluster', 'icicle_cluster', 'packed_ice', 'air', 12, { version: '26.4.1', ceiling: 'packed_ice' }],
  ['large_icicle-12', 'large_icicle', 'stone', 'air', 12, { version: '26.4.1', ceiling: 'stone', kind: 'large_icicle' }],
  ['large_icicle-22', 'large_icicle', 'stone', 'air', 22, { version: '26.4.1', ceiling: 'stone', kind: 'large_icicle' }],
  ['dripstone_cluster', 'dripstone_cluster', 'stone', 'air', 10, { version: '26.4.1', ceiling: 'stone' }],
  ['large_dripstone', 'large_dripstone', 'stone', 'air', 16, { version: '26.4.1', ceiling: 'stone' }],
];

/** The version whose server places a kind. */
export const versionOf = (kind) => kind[5]?.version ?? '26.3';

/** Kinds of one version, as one run of its server. */
export async function featureSamples(out, kinds, areas = 3, port = 25651) {
  const { dir, world, java } = prepare(out, 'feature-samples', versionOf(kinds[0]), port);
  rmSync(world, { recursive: true, force: true });
  appendFileSync(path.join(dir, 'server.properties'), 'level-type=minecraft:flat\ngenerate-structures=false\nspawn-monsters=false\n');
  const commands = ['gamerule random_tick_speed 0', 'gamerule spawn_mobs false', 'gamerule max_block_modifications 8000000', 'tick freeze'];
  const spots = [];
  let area = 0;
  for (const [kind, feature, ground, medium, roof, { ceiling } = {}] of kinds) {
    for (let n = 0; n < areas; n++, area++) {
      const x0 = area * SIDE;
      if (area > 0) commands.push('forceload remove all');
      commands.push(`forceload add ${x0} 0 ${x0 + SIDE - 1} ${SIDE - 1}`, 5000);
      const fill = (y1, y2, block) => {
        if (block !== 'air' || y1 < -60) for (let z = 0; z < SIDE; z += 64) commands.push(`fill ${x0} ${y1} ${z} ${x0 + SIDE - 1} ${y2} ${z + 63} minecraft:${block} strict`);
      };
      fill(Y - BELOW, Y - 1, ground);
      fill(Y, Y + ABOVE, medium);
      if (roof) fill(Y + roof, ceiling ? Y + ABOVE : Y + roof, ceiling ?? 'netherrack');
      commands.push(1500);
      for (let gx = 0; gx < SIDE; gx += SPACING) {
        for (let gz = 0; gz < SIDE; gz += SPACING) {
          const at = [x0 + gx + HALF, Y, gz + HALF];
          commands.push(`place feature minecraft:${feature} ${at.join(' ')}`);
          spots.push({ kind, ground, medium, roof, ceiling, at });
        }
      }
      commands.push(700, 'save-all flush', 2500);
    }
  }
  const log = await runServer(dir, java, commands);
  const answers = [...log.matchAll(/Placed "minecraft:([\w/]+)"|Failed to place/g)];
  if (answers.length !== spots.length) throw new Error(`the server answered ${answers.length} of ${spots.length} placements; see ${dir}/run.log`);
  const blocks = openWorld(world);
  const made = new Map(kinds.map(([kind]) => [kind, { features: [], failed: 0 }]));
  spots.forEach(({ kind, ground, medium, roof, ceiling, at: [x, y, z] }, i) => {
    const m = made.get(kind);
    if (answers[i][0].startsWith('Failed')) {
      m.failed++;
      return;
    }
    const feature = [];
    for (let dy = -BELOW; dy < ABOVE; dy++) {
      const usual = `minecraft:${ceiling && dy >= roof ? ceiling : dy === roof ? 'netherrack' : dy < 0 ? ground : medium}`;
      for (let dz = -HALF; dz < HALF; dz++) {
        for (let dx = -HALF; dx < HALF; dx++) {
          const s = blocks.block(x + dx, y + dy, z + dz) ?? 'minecraft:air';
          if (s.split('[')[0] !== usual) feature.push([dx, dy, dz, s.replace('minecraft:', '')]);
        }
      }
    }
    m.features.push(feature);
  });
  for (const [kind, { features, failed }] of made) {
    writeFileSync(path.join(out, `feature-${kind}.json`), JSON.stringify(features));
    console.log(`${kind}: ${features.length} placed, ${failed} did not`);
  }
  rmSync(world, { recursive: true, force: true });
  return made;
}

if (process.argv[1]?.endsWith('feature-samples.mjs')) {
  const i = process.argv.indexOf('--out');
  const out = path.resolve(process.argv[i + 1]);
  const named = process.argv.slice(2).filter((a, n, all) => a !== '--out' && all[n - 1] !== '--out');
  await featureSamples(out, FEATURES.filter(([n]) => named.length === 0 || named.includes(n)), Number(process.env.AREAS ?? 3), Number(process.env.CUBIT_GATE_PORT ?? 25651));
}
