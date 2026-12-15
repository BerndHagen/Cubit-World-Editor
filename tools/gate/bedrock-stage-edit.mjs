// The editing half of bedrock-stage.mjs: edits a Bedrock world through the
// app's native module, as the app does, and saves (or with --negative
// discards). In its own process, so the world is free when the server starts.
//
//   node tools/gate/bedrock-stage-edit.mjs <cubit_node.node> <world> [--negative]
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const n = require(process.argv[2]);
const world = process.argv[3];
const ed = await n.openEditor(world);
const dim = 'overworld';
const box = (from, to) => ({ kind: 'box', from, to });
const fill = (name, from, to, block, extra = {}) => ed.apply({ name, dimension: dim, from, to, pattern: [{ block, weight: 1 }], mask: undefined, region: undefined, ...extra });
const say = (label, r) => console.log(`  ${label}: ${r.summary ? `${r.summary.blocks} blocks in ${r.summary.chunks} chunks` : JSON.stringify(r)}`);

say('floor', await fill('Floor', [0, 200, 0], [17, 200, 17], 'stone_bricks'));
say('replace', await fill('Replace', [0, 200, 0], [17, 200, 8], 'glass', { mask: ['stone_bricks'] }));
say('brush', await fill('Brush', [7, 204, 7], [9, 206, 9], 'glass', { region: { kind: 'brush', points: [8, 205, 8], radius: 1, shape: 'sphere' } }));
say('lasso', await fill('Lasso', [12, 202, 12], [20, 202, 20], 'oak_planks', { region: { kind: 'prism', points: [12, 12, 20, 12, 12, 20], minY: 202, maxY: 202 } }));
say('tnt', await fill('TNT', [0, 210, 0], [3, 210, 3], 'tnt'));
say('undo', await ed.undo());
say('redo', await ed.redo());
say('undo again', await ed.undo());
// The server's chest at 40 201 40, with what is around it, moved 4 east.
say('move', await ed.moveRegion({ name: 'Move', dimension: dim, region: box([39, 200, 39], [41, 202, 41]), by: [4, 0, 0], includeAir: true, leave: [] }));
// A chest and stairs Cubit places, stacked twice to the south.
say('chest', await fill('Chest', [50, 201, 50], [50, 201, 50], 'chest[facing=east]'));
say('stairs', await fill('Stairs', [51, 201, 50], [51, 201, 50], 'oak_stairs[facing=north]'));
say('stack', await ed.stack({ name: 'Stack', dimension: dim, region: box([50, 201, 50], [51, 201, 50]), count: 2, direction: [0, 0, 1], includeAir: true }));
// Smoothing: a platform with a spike, evened out.
say('platform', await fill('Platform', [64, 200, 64], [80, 202, 80], 'stone'));
say('spike', await fill('Spike', [72, 203, 72], [72, 212, 72], 'stone'));
const smoothed = await ed.smooth({ name: 'Smooth', dimension: dim, region: box([64, 200, 64], [80, 215, 80]), iterations: 2, mask: undefined });
say('smooth', smoothed);
if (!smoothed.summary || smoothed.summary.blocks === 0) throw new Error('the smoothing changed nothing');
// Fluids: a row of walled-in cells at y 220, z 30. Settle makes the
// flowing water (x 30) and lava (32) sources; draining water, waterlogged
// blocks with it, empties the source (34) and the kelp (36), dries the slab
// (38) and leaves the lava (40).
say('walls', await fill('Walls', [28, 218, 28], [42, 222, 32], 'stone'));
for (const [x, block] of [[30, 'water[level=3]'], [32, 'lava[level=5]'], [34, 'water'], [36, 'kelp'], [38, 'oak_slab[type=bottom,waterlogged=true]'], [40, 'lava']]) {
  await fill('Cell', [x, 220, 30], [x, 220, 30], block);
}
const fluid = (kind, from, to, water, lava, waterlogged) =>
  ed.terrain({ name: kind, dimension: dim, region: box(from, to), kind, thickness: 1, pattern: [], fluids: { water, lava, waterlogged } });
say('settle', await fluid('settle', [30, 220, 30], [32, 220, 30], true, true, false));
say('drain', await fluid('drain', [34, 220, 30], [40, 220, 30], true, false, true));
// A biome Bedrock does not have: refused before it is done.
try {
  await ed.setBiome({ name: 'Biome', dimension: dim, region: box([0, 200, 0], [3, 203, 3]), biome: 'minecraft:the_void' });
  console.log('  biome: ACCEPTED');
} catch (e) {
  console.log(`  biome: refused: ${e.message}`);
}
const saved = process.argv.includes('--negative') ? await ed.discard() : await ed.save();
console.log(`  saved: ${JSON.stringify(saved)}`);
