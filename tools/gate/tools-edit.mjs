// The editing half of tools.mjs: stages the tools' operations through the
// app's native module, as the app does, and saves them (or with --negative
// discards them). It runs in its own process so the world is free when the
// server starts.
//
//   node tools/gate/tools-edit.mjs <cubit_node.node> <world> [--negative]
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const n = require(process.argv[2]);
const world = process.argv[3];
const ed = await n.openEditor(world);
const dim = 'overworld';
const box = (from, to) => ({ kind: 'box', from, to });
const fill = (name, from, to, block, region) => ed.apply({ name, dimension: dim, from, to, pattern: [{ block, weight: 1 }], mask: undefined, region });
const say = (label, r) => {
  if (!r.summary) throw new Error(`${label}: no summary`);
  const removed = r.summary.removed.map((x) => `${x.count} ${x.id}`).join(', ');
  console.log(`  ${label}: ${r.summary.blocks} blocks in ${r.summary.chunks} chunks${removed ? `; removes ${removed}` : ''}`);
};
// The floor the wand selects, in region -1 -1.
say('floor', await fill('Floor', [-250, 100, -12], [-240, 100, -4], 'stone_bricks'));
// A brush stroke: a sphere of radius 1 is the block and its six neighbours.
say('brush', await fill('Brush', [-245, 104, -9], [-245, 106, -7], 'glass', { kind: 'brush', points: [-245, 105, -8], radius: 1, shape: 'sphere' }));
// A lasso triangle across the region border at z 0.
say('lasso', await fill('Lasso', [-250, 101, -2], [-246, 101, 2], 'oak_planks', { kind: 'prism', points: [-250, -2, -246, -2, -250, 2], minY: 101, maxY: 101 }));
// The wand: the floor's joined stone bricks, filled with polished andesite.
const w = await ed.selectWand(dim, [-250, 100, -12], false);
console.log(`  wand: ${w.blocks} blocks, complete ${w.complete}, outline ${w.outline ? w.outline.length / 9 : "none"} edges, step ${w.outlineStep}`);
if (w.blocks !== 99) throw new Error(`the wand should take the 11 x 9 floor, took ${w.blocks}`);
say('wand fill', await fill('Wand', w.from, w.to, 'polished_andesite', { kind: 'wand' }));
// A stack: a chest and stairs on a slab of stone, two copies south across z 0.
say('stack source', await fill('Base', [-240, 100, -2], [-239, 100, -1], 'stone'));
say('stack chest', await fill('Chest', [-240, 101, -2], [-240, 101, -2], 'chest[facing=east]'));
say('stack stairs', await fill('Stairs', [-239, 101, -2], [-239, 101, -2], 'oak_stairs[facing=north]'));
say('stack', await ed.stack({ name: 'Stack', dimension: dim, region: box([-240, 100, -2], [-239, 101, -1]), count: 2, direction: [0, 0, 1], includeAir: true }));
// Smoothing: a platform with a spike, a chest buried in the spike at y 106.
say('platform', await fill('Platform', [-235, 100, -12], [-225, 102, -2], 'stone'));
say('spike', await fill('Spike', [-230, 103, -7], [-230, 110, -7], 'stone'));
say('buried chest', await fill('Buried', [-230, 106, -7], [-230, 106, -7], 'chest[facing=north]'));
const smooth = { name: 'Smooth', dimension: dim, region: box([-235, 100, -12], [-225, 115, -2]), iterations: 2, mask: undefined };
const preview = await ed.previewSmooth(smooth);
say('smooth preview', preview);
say('smooth', await ed.smooth(smooth));
const saved = process.argv.includes('--negative') ? await ed.discard() : await ed.save();
console.log(`  saved: ${JSON.stringify(saved)}`);
