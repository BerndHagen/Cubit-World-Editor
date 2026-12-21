import assert from 'node:assert/strict';
import { test } from 'node:test';

import { addPoint, DEFAULT_BRUSH, featureAt, floodAt, StrokeCover, surfaceLines, linesRelative, nextRadius, paintOperation, selectionTerrainOperation, smoothStroke, strokeBounds, strokeLines, terrainStroke, tipAt, tipLines, treeAt, type BrushSettings } from './brush.ts';

const brush: BrushSettings = { ...DEFAULT_BRUSH, radius: 2 };

test('the tip sits on the block hit, or against the face hit', () => {
  assert.deepEqual(tipAt([4, 64, 4], 'up', 'on'), [4, 64, 4]);
  assert.deepEqual(tipAt([4, 64, 4], 'up', 'against'), [4, 65, 4]);
  assert.deepEqual(tipAt([4, 64, 4], 'west', 'against'), [3, 64, 4]);
});

test("a stroke's cover is the core's brush region: blocks whose centres are within reach of a segment", () => {
  // The pencil from 0,0,0 to 3,0,0: the four blocks of the row and none beside them.
  const pencil = new StrokeCover(brush, true);
  pencil.add([0, 0, 0]);
  pencil.add([3, 0, 0]);
  assert.deepEqual([...pencil.keys].sort(), ['0,0,0', '1,0,0', '2,0,0', '3,0,0']);
  // A sphere of radius 2 at one point: 33 blocks (centres within 2 of the centre).
  const sphere = new StrokeCover({ ...brush, shape: 'sphere', radius: 2 }, false);
  sphere.add([10, 10, 10]);
  assert.equal(sphere.blocks.length, 33);
  // A cube of radius 1: 27 blocks; a cylinder of radius 1, height 3: 5 columns of 3.
  const cube = new StrokeCover({ ...brush, shape: 'cube', radius: 1 }, false);
  cube.add([0, 0, 0]);
  assert.equal(cube.blocks.length, 27);
  const cylinder = new StrokeCover({ ...brush, shape: 'cylinder', radius: 1, height: 3 }, false);
  cylinder.add([0, 0, 0]);
  assert.equal(cylinder.blocks.length, 15);
});

test('the outline of a cover is its outer faces, an edge two faces of one side share drawn once', () => {
  const one = new StrokeCover(brush, true);
  one.add([0, 0, 0]);
  assert.equal(surfaceLines(one).length / 2, 24, 'each face draws its own four, a hair outside it');
  const two = new StrokeCover(brush, true);
  two.add([0, 0, 0]);
  two.add([1, 0, 0]);
  // Ten faces outside, four edges each, less the one edge each of the four long sides shares.
  assert.equal(surfaceLines(two).length / 2, 36);
});

test('a stroke keeps each block once in a row', () => {
  let points = addPoint([], [0, 0, 0]);
  points = addPoint(points, [0, 0, 0]);
  points = addPoint(points, [1, 0, 0]);
  points = addPoint(points, [0, 0, 0]);
  assert.deepEqual(points, [[0, 0, 0], [1, 0, 0], [0, 0, 0]]);
});

test('[ and ] step the radius, one block at a time up to 8, then wider', () => {
  assert.equal(nextRadius(3, 1), 4);
  assert.equal(nextRadius(8, 1), 10);
  assert.equal(nextRadius(10, -1), 8);
  assert.equal(nextRadius(1, -1), 1);
  assert.equal(nextRadius(32, 1), 32);
  assert.equal(nextRadius(9, 1), 10, 'a radius between steps goes to the next one up');
  assert.equal(nextRadius(9, -1), 8);
});

test('a painting stroke is one fill over the brush region, its target the reach of the tip', () => {
  const points: [number, number, number][] = [[0, 64, 0], [5, 64, 0]];
  const op = paintOperation('overworld', points, brush, false, [{ block: 'stone', weight: '1' }], '');
  assert.equal(op.name, 'Brush, sphere 2: stone');
  assert.deepEqual([op.from, op.to], [[-2, 62, -2], [7, 66, 2]]);
  assert.deepEqual(op.region, { kind: 'brush', points, radius: 2, shape: 'sphere' });
  assert.equal(op.mask, null);
  const pencil = paintOperation('overworld', points, brush, true, [{ block: 'stone', weight: '1' }], 'grass_block');
  assert.equal(pencil.name, 'Pencil: Replace grass_block with stone');
  assert.deepEqual(pencil.region, { kind: 'brush', points, radius: 0.5, shape: 'sphere' });
  assert.deepEqual(pencil.mask, ['grass_block']);
});

test('a cylinder reaches half its height up and down', () => {
  const s: BrushSettings = { ...brush, shape: 'cylinder', height: 7 };
  assert.deepEqual(strokeBounds([[0, 64, 0]], s, false), { min: [-2, 61, -2], max: [2, 67, 2] });
  const op = smoothStroke('overworld', [[0, 64, 0]], { ...s, passes: 3 }, 'grass_block, dirt');
  assert.equal(op.name, 'Smooth, brush cylinder 2 x 7, 3 passes');
  assert.deepEqual(op.region, { kind: 'brush', points: [[0, 64, 0]], radius: 2, shape: 'cylinder', height: 7 });
  assert.deepEqual(op.mask, ['grass_block, dirt']);
});

test("the tip's outline encloses the blocks it covers", () => {
  const lines = tipLines([10, 64, 10], brush, false);
  const far = Math.max(...lines.map((p) => Math.hypot(p[0] - 10.5, p[1] - 64.5, p[2] - 10.5)));
  assert.ok(Math.abs(far - 2.5) < 1e-9, `rings at the radius and half a block: ${far}`);
  assert.equal(tipLines([0, 0, 0], brush, true).length, 24, "the pencil's block: 12 edges");
});

test('a stroke is drawn through its blocks, relative to a whole-block origin', () => {
  const lines = strokeLines([[100000, 64, 0], [100001, 64, 0]]);
  assert.deepEqual(lines, [[100000.5, 64.5, 0.5], [100001.5, 64.5, 0.5]]);
  const { origin, data } = linesRelative(lines);
  assert.deepEqual(origin, [100000, 64, 0]);
  assert.deepEqual([...data], [0.5, 0.5, 0.5, 1.5, 0.5, 0.5]);
});

test('flora takes its density along, as a stroke and over a selection', () => {
  const s: BrushSettings = { ...brush, action: 'flora', density: 12 };
  const stroke = terrainStroke('overworld', [[0, 64, 0]], s, [], 1);
  assert.equal(stroke.kind, 'flora');
  assert.equal(stroke.density, 12);
  assert.match(stroke.name, /^Flora, brush .*, 12%$/);
  const all = selectionTerrainOperation('overworld', { kind: 'box', from: [0, 60, 0], to: [9, 70, 9] }, 'flora', DEFAULT_BRUSH);
  assert.deepEqual([all.kind, all.density, all.name], ['flora', 5, 'Flora, the selection, 5%']);
});

test('a forest names its kinds and keeps its seed; one tree stands where it was clicked', () => {
  const s: BrushSettings = { ...brush, action: 'forest', trees: ['oak', 'large_spruce'], treeDensity: 8, treeSeed: 3 };
  const op = selectionTerrainOperation('overworld', { kind: 'box', from: [0, 60, 0], to: [9, 70, 9] }, 'forest', s);
  assert.deepEqual([op.kind, op.trees, op.density, op.seed], ['forest', ['oak', 'large_spruce'], 8, 3]);
  assert.equal(op.name, 'Forest, the selection of oak and large spruce, 8%');
  const one = treeAt('overworld', [1, 64, 2], { ...s, trees: ['oak', 'birch', 'pine'] }, 7);
  assert.equal(one.name, 'Tree: 3 kinds at 1 64 2');
  assert.deepEqual(one.region, { kind: 'box', from: [1, 64, 2], to: [1, 64, 2] });
});

test('features name their kinds and keep their seed; one goes where it was clicked', () => {
  const s: BrushSettings = { ...brush, action: 'features', features: ['boulder', 'coal_vein'], featureDensity: 2, featureSeed: 4 };
  const op = selectionTerrainOperation('overworld', { kind: 'box', from: [0, 60, 0], to: [9, 70, 9] }, 'features', s);
  assert.deepEqual([op.kind, op.features, op.density, op.seed], ['features', ['boulder', 'coal_vein'], 2, 4]);
  assert.equal(op.name, 'Features, the selection: boulder and coal vein, 2%');
  const one = featureAt('overworld', [1, 64, 2], s, 7);
  assert.deepEqual([one.kind, one.name, one.region], ['feature', 'Feature: boulder or coal vein at 1 64 2', { kind: 'box', from: [1, 64, 2], to: [1, 64, 2] }]);
});

test('a flood fill starts at the block clicked and goes as far as the radius', () => {
  const op = floodAt('nether', [1, 64, 2], { ...brush, action: 'flood', radius: 12 }, [{ block: 'gold_block', weight: '1' }]);
  assert.deepEqual([op.kind, op.radius, op.region], ['flood', 12, { kind: 'box', from: [1, 64, 2], to: [1, 64, 2] }]);
  assert.match(op.name, /^Flood fill at 1 64 2: .*gold/i);
});
