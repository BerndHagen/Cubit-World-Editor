import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { RegionSpec } from '../shared/api.ts';
import type { Box } from './edit.ts';
import {
  boxBy,
  chunkCount,
  chunksBox,
  DEFAULT_SHAPE,
  fluidsOperation,
  fullHeight,
  wholeChunks,
  lineAdd,
  lineOperation,
  movedBox,
  movedRegion,
  moveOperation,
  moveProblem,
  overlayOperation,
  partRegion,
  partVolume,
  shapeName,
  shapeOperation,
  shapeProblem,
  shapeSpec,
} from './regions.ts';

const box = { min: [0, 64, 0] as [number, number, number], max: [9, 69, 4] as [number, number, number] };
const stone = [{ block: 'stone', weight: '1' }];

test('a box grows, shrinks and shifts by amounts on the sides named', () => {
  assert.deepEqual(boxBy(box, 'expand', 'up', 3), { min: [0, 64, 0], max: [9, 72, 4] });
  assert.deepEqual(boxBy(box, 'expand', 'all', 1), { min: [-1, 63, -1], max: [10, 70, 5] });
  assert.deepEqual(boxBy(box, 'expand', 'around', 2), { min: [-2, 64, -2], max: [11, 69, 6] });
  assert.deepEqual(boxBy(box, 'contract', 'west', 4), { min: [4, 64, 0], max: [9, 69, 4] });
  assert.deepEqual(boxBy(box, 'contract', 'all', 50), { min: [4, 66, 2], max: [4, 66, 2] }, 'closes in on its middle, never inside out');
  assert.deepEqual(boxBy(box, 'contract', 'east', 50), { min: [0, 64, 0], max: [0, 69, 4] }, 'one side closes in on the other');
  assert.deepEqual(boxBy(box, 'contract', 'all', 2), { min: [2, 66, 2], max: [7, 67, 2] });
  assert.deepEqual(boxBy(box, 'shift', 'north', 5), { min: [0, 64, -5], max: [9, 69, -1] });
  assert.deepEqual(fullHeight(box, [-64, 319]), { min: [0, -64, 0], max: [9, 319, 4] });
});

test('walls and faces are shell regions with their volumes', () => {
  assert.deepEqual(partRegion(box, 'all', 1), { kind: 'box', from: box.min, to: box.max });
  assert.deepEqual(partRegion(box, 'faces', 2), { kind: 'shell', from: box.min, to: box.max, faces: true, thickness: 2 });
  // 10 x 6 x 5: walls take all but the 8 x 6 x 3 inside; faces also the floor and roof.
  assert.equal(partVolume(box, 'walls', 1), 300 - 8 * 6 * 3);
  assert.equal(partVolume(box, 'faces', 1), 300 - 8 * 4 * 3);
  assert.equal(partVolume(box, 'walls', 3), 300, 'thicker than half the box: every block');
});

test('shapes go to the core with the radii their kind uses', () => {
  assert.deepEqual(shapeSpec(DEFAULT_SHAPE, [1, 2, 3]), { shape: 'ellipsoid', from: [1, 2, 3], radii: [4, 4, 4], levels: 1, hollow: false });
  const cyl = { kind: 'cylinder' as const, radius: [3, 9, 5] as [number, number, number], levels: -4, hollow: true };
  assert.deepEqual(shapeSpec(cyl, [0, 0, 0]).radii, [3, 5], 'x and z');
  assert.deepEqual(shapeSpec({ ...cyl, kind: 'pyramid' }, [0, 0, 0]).radii, []);
  assert.equal(shapeName(cyl, stone), 'Hollow cylinder of stone, radii 3 5, height -4');
  assert.equal(shapeName(DEFAULT_SHAPE, stone), 'Sphere of stone, radius 4');
  assert.equal(shapeProblem({ ...cyl, levels: 0 }), 'The height is 1 to 512, or negative to go down.');
  assert.equal(shapeProblem({ ...DEFAULT_SHAPE, radius: [600, 1, 1] }), 'A radius is 0 to 512.');
  assert.equal(shapeProblem({ ...DEFAULT_SHAPE, levels: 0 }), null, 'a sphere has no height');
  const op = shapeOperation('overworld', [5, 70, 5], DEFAULT_SHAPE, stone, '');
  assert.equal(op.region?.kind, 'shape');
  assert.equal(op.mask, null);
});

test('lines gain points by clicks and become operations', () => {
  let points = lineAdd([], [0, 64, 0]);
  points = lineAdd(points, [0, 64, 0]);
  assert.equal(points.length, 1, 'the same block twice is one point');
  points = lineAdd(points, [10, 70, 3]);
  const op = lineOperation('overworld', points, 1.5, stone, '');
  assert.deepEqual(op.region, { kind: 'line', points: [[0, 64, 0], [10, 70, 3]], radius: 1.5 });
  assert.equal(op.name, 'Line of stone, 1.5 thick');
});

test('overlays and moves name what they do', () => {
  const region = { kind: 'box' as const, from: box.min, to: box.max };
  const o = overlayOperation('overworld', region, [{ block: 'snow_block', weight: '1' }], 2, 'grass_block, dirt');
  assert.equal(o.name, 'Overlay 2 layers of snow_block on grass_block, dirt');
  assert.deepEqual(o.mask, ['grass_block', 'dirt']);
  const m = moveOperation('overworld', region, [0, 0, 12], true, '');
  assert.equal(m.name, 'Move by 0 0 12');
  assert.deepEqual(m.leave, []);
  assert.equal(moveOperation('overworld', region, [1, 0, 0], false, 'water').leave[0]?.block, 'water');
  assert.equal(moveProblem([0, 0, 0]), 'Say how far to move: X, Y or Z.');
  assert.deepEqual(movedBox(box, [1, -2, 3]), { min: [1, 62, 3], max: [10, 67, 7] });
  assert.deepEqual(movedRegion({ kind: 'prism', points: [[0, 0], [4, 4]], minY: 60, maxY: 62 }, [1, 2, 3]), { kind: 'prism', points: [[1, 3], [5, 7]], minY: 62, maxY: 64 });
  assert.equal(movedRegion({ kind: 'wand' }, [1, 0, 0]), null);
});

test('deleting chunks takes the whole chunks a box reaches, top to bottom', () => {
  const box = { min: [-3, 70, 5], max: [17, 80, 15] } as Box;
  assert.deepEqual(chunksBox(box, -64, 319), { min: [-16, -64, 0], max: [31, 319, 15] });
  assert.equal(chunkCount(box), 3 * 1);
  assert.equal(chunkCount({ min: [0, 0, 0], max: [15, 0, 15] } as Box), 1);
  assert.equal(chunkCount({ min: [-1, 0, -1], max: [0, 0, 0] } as Box), 4, 'across the corner of four chunks');
});

test('whole chunks reach the chunk borders the box touches, top to bottom', () => {
  assert.deepEqual(wholeChunks({ min: [-3, 60, 5], max: [17, 70, 15] }, [-64, 319]), { min: [-16, -64, 0], max: [31, 319, 15] });
  assert.deepEqual(wholeChunks({ min: [0, 0, -16], max: [15, 0, -1] }, [0, 255]), { min: [0, 0, -16], max: [15, 255, -1] });
});

test('draining and settling name the fluids they take', () => {
  const region: RegionSpec = { kind: 'box', from: [0, 0, 0], to: [3, 3, 3] };
  const drain = fluidsOperation('overworld', region, 'drain', { water: true, lava: false, waterlogged: true });
  assert.equal(drain.name, 'Drain water and waterlogged blocks');
  assert.deepEqual(drain.fluids, { water: true, lava: false, waterlogged: true });
  assert.equal(fluidsOperation('overworld', region, 'drain', { water: true, lava: true, waterlogged: true }).name, 'Drain water, lava and waterlogged blocks');
  // Drying waterlogged blocks goes with draining water only.
  const lava = fluidsOperation('overworld', region, 'drain', { water: false, lava: true, waterlogged: true });
  assert.equal(lava.name, 'Drain lava');
  assert.equal(lava.fluids?.waterlogged, false);
  const settle = fluidsOperation('overworld', region, 'settle', { water: true, lava: true, waterlogged: true });
  assert.equal(settle.name, 'Settle water and lava');
  assert.equal(settle.kind, 'settle');
  assert.equal(settle.fluids?.waterlogged, false);
});
