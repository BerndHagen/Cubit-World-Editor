// Has the 26.3 server grow trees, for trees.mjs to compare Cubit's with:
// an empty flat world, seven decks of 256 x 256 blocks over one another and
// as many areas as needed; on each deck 64 trees of a kind, 32 blocks apart
// (`place feature`). Every tree is read back block by block (mca.mjs) and
// kept, relative to where it was placed, in <out>/trees-<kind>.json:
// a list of trees, each a list of [x, y, z, state], ground that changed
// included.
import { rmSync, writeFileSync, appendFileSync } from 'node:fs';
import path from 'node:path';

import { prepare, runServer } from './lib.mjs';
import { openWorld } from './mca.mjs';

const DECKS = 7;
const DECK = 52;
const GROUND = -61;
const SPACING = 32;
const SIDE = 256;
/** Blocks read around each tree; the cells touch, so nothing is missed. */
const HALF = SPACING / 2;

/** `kinds`: [name, feature, ground block]; `decks` of 64 trees each. */
export async function growSamples(out, kinds, decks = 3, port = 25641) {
  const { dir, world, java } = prepare(out, 'tree-samples', '26.3', port);
  rmSync(world, { recursive: true, force: true });
  appendFileSync(path.join(dir, 'server.properties'), 'level-type=minecraft:flat\ngenerate-structures=false\nspawn-monsters=false\n');
  const layers = kinds.flatMap(([name, feature, ground]) => Array.from({ length: decks }, () => ({ name, feature, ground })));
  const commands = ['gamerule random_tick_speed 0', 'gamerule spawn_mobs false', 'time set noon', 'tick freeze'];
  const spots = [];
  layers.forEach((l, i) => {
    const area = Math.floor(i / DECKS);
    const deck = i % DECKS;
    const x0 = area * SIDE;
    const y = GROUND + deck * DECK;
    if (deck === 0) {
      if (area > 0) commands.push('forceload remove all');
      commands.push(`forceload add ${x0} 0 ${x0 + SIDE - 1} ${SIDE - 1}`, 6000);
    }
    for (const [z1, z2] of [[0, 127], [128, 255]]) {
      commands.push(`fill ${x0} ${y} ${z1} ${x0 + SIDE - 1} ${y} ${z2} minecraft:${l.ground}`);
      if (deck > 0) commands.push(`fill ${x0} ${y - 2} ${z1} ${x0 + SIDE - 1} ${y - 2} ${z2} minecraft:dirt`, `fill ${x0} ${y - 1} ${z1} ${x0 + SIDE - 1} ${y - 1} ${z2} minecraft:dirt`);
    }
    commands.push(500);
    for (let gx = 0; gx < SIDE; gx += SPACING) {
      for (let gz = 0; gz < SIDE; gz += SPACING) {
        const at = [x0 + gx + HALF, y + 1, gz + HALF];
        commands.push(`place feature minecraft:${l.feature} ${at.join(' ')}`);
        spots.push({ ...l, at });
      }
    }
    commands.push(500);
    if (deck === DECKS - 1) commands.push('save-all flush', 3000);
  });
  const log = await runServer(dir, java, commands);
  const answers = [...log.matchAll(/Placed "minecraft:(\w+)"|Failed to place/g)];
  if (answers.length !== spots.length) throw new Error(`the server answered ${answers.length} of ${spots.length} placements; see ${dir}/run.log`);
  const blocks = openWorld(world);
  const grown = new Map(kinds.map(([name]) => [name, { trees: [], failed: 0 }]));
  // The decks over one another together, as they lie in the same chunks.
  const order = spots.map((s, i) => ({ ...s, i })).sort((a, b) => a.at[0] - b.at[0] || a.at[2] - b.at[2]);
  for (const { name, ground, at: [x, y, z], i } of order) {
    const kind = grown.get(name);
    if (answers[i][0].startsWith('Failed')) {
      kind.failed++;
      continue;
    }
    const tree = [];
    for (let dy = -3; dy < DECK - 4; dy++) {
      const usual = dy === -1 ? `minecraft:${ground}` : dy < -1 ? 'minecraft:dirt' : 'minecraft:air';
      for (let dz = -HALF; dz < HALF; dz++) {
        for (let dx = -HALF; dx < HALF; dx++) {
          const s = blocks.block(x + dx, y + dy, z + dz);
          if (s !== null && s.split('[')[0] !== usual) tree.push([dx, dy, dz, s.replace('minecraft:', '')]);
        }
      }
    }
    kind.trees.push(tree);
  }
  for (const [name, { trees, failed }] of grown) {
    writeFileSync(path.join(out, `trees-${name}.json`), JSON.stringify(trees));
    console.log(`${name}: ${trees.length} grown, ${failed} did not`);
  }
  rmSync(world, { recursive: true, force: true });
  return grown;
}

/** Cubit's kinds, the game's feature each is, and what it grows on. */
export const KINDS = [
  ['oak', 'oak', 'grass_block'],
  ['large_oak', 'fancy_oak', 'grass_block'],
  ['swamp_oak', 'swamp_oak', 'grass_block'],
  ['birch', 'birch', 'grass_block'],
  ['tall_birch', 'super_birch_bees', 'grass_block'],
  ['spruce', 'spruce', 'grass_block'],
  ['pine', 'pine', 'grass_block'],
  ['large_spruce', 'mega_spruce', 'grass_block'],
  ['large_pine', 'mega_pine', 'grass_block'],
  ['jungle', 'jungle_tree', 'grass_block'],
  ['jungle_bush', 'jungle_bush', 'grass_block'],
  ['large_jungle', 'mega_jungle_tree', 'grass_block'],
  ['acacia', 'acacia', 'grass_block'],
  ['dark_oak', 'dark_oak', 'grass_block'],
  ['pale_oak', 'pale_oak', 'grass_block'],
  ['cherry', 'cherry', 'grass_block'],
  ['azalea', 'azalea_tree', 'grass_block'],
  ['mangrove', 'mangrove', 'mud'],
  ['tall_mangrove', 'tall_mangrove', 'mud'],
  ['poplar', 'yellow_poplar', 'grass_block'],
  ['red_mushroom', 'huge_red_mushroom', 'mycelium'],
  ['brown_mushroom', 'huge_brown_mushroom', 'mycelium'],
  ['crimson_fungus', 'crimson_fungus_planted', 'crimson_nylium'],
  ['warped_fungus', 'warped_fungus_planted', 'warped_nylium'],
  ['chorus', 'chorus_plant', 'end_stone'],
];

if (process.argv[1]?.endsWith('tree-samples.mjs')) {
  const i = process.argv.indexOf('--out');
  const out = path.resolve(process.argv[i + 1]);
  const named = process.argv.slice(2).filter((a, n, all) => a !== '--out' && all[n - 1] !== '--out');
  await growSamples(out, KINDS.filter(([n]) => named.length === 0 || named.includes(n)));
}
