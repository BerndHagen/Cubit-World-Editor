import assert from 'node:assert/strict';
import { test } from 'node:test';

import { lassoAdd, lassoLines, lassoReach, lassoUndo, measure, outlinePoints, selectionBounds, selectionRegion, stackBox, stackOperation, type Shape } from './selection.ts';

test('a lasso grows corner by corner and its heights hold every block clicked', () => {
  let s = lassoAdd(null, [0, 64, 0]);
  s = lassoAdd(s, [5, 66, 0]);
  s = lassoAdd(s, [5, 66, 0]);
  s = lassoAdd(s, [0, 63, 5]);
  assert.deepEqual(s, { kind: 'lasso', points: [[0, 0], [5, 0], [0, 5]], minY: 63, maxY: 66 });
  assert.deepEqual(selectionBounds(null, s), { min: [0, 63, 0], max: [5, 66, 5] });
  assert.deepEqual(selectionRegion(null, s), { kind: 'prism', points: [[0, 0], [5, 0], [0, 5]], minY: 63, maxY: 66 });
  assert.deepEqual(lassoUndo(s), { ...s, points: [[0, 0], [5, 0]] });
  assert.equal(lassoUndo(lassoAdd(null, [1, 2, 3])), null);
});

test('a box or a wand selection gives its region', () => {
  assert.deepEqual(selectionRegion({ a: [3, 1, 2], b: [0, 4, 5] }, null), { kind: 'box', from: [0, 1, 2], to: [3, 4, 5] });
  assert.equal(selectionRegion({ a: [3, 1, 2], b: null }, null), null, 'one corner is no box yet');
  const wand: Shape = { kind: 'wand', blocks: 12, complete: true, bounds: { min: [0, 0, 0], max: [1, 1, 1] }, start: [0, 0, 0], state: 'minecraft:stone', exact: false, outline: null, outlineStep: 0 };
  assert.deepEqual(selectionRegion({ a: [0, 0, 0], b: [9, 9, 9] }, wand), { kind: 'wand' }, 'the shape wins over the box');
});

test("a triangle's outline has its edges at the bottom and top and an upright per corner", () => {
  const lines = lassoLines({ kind: 'lasso', points: [[0, 0], [4, 0], [0, 4]], minY: 1, maxY: 2 });
  assert.equal(lines.length, 3 * 6);
  assert.deepEqual(lines.slice(0, 2), [[0.5, 1, 0.5], [4.5, 1, 0.5]]);
});

test('while placing corners the lasso stays open and reaches to the block under the cursor', () => {
  const shape: Shape & { kind: 'lasso' } = { kind: 'lasso', points: [[0, 0], [4, 0], [0, 4]], minY: 1, maxY: 2 };
  const r = lassoReach(shape, [6, 5, 6])!;
  // Two edges, bottom and top, and three uprights: the edge back to the first corner is left out.
  assert.equal(r.outline.length, 2 * 4 + 3 * 2);
  assert.ok(!r.outline.some((p, i) => i % 2 === 0 && p[0] === 0.5 && p[2] === 4.5 && r.outline[i + 1]![2] === 0.5), 'no closing edge');
  // From the last corner to the cursor and on to the first, at the grown heights (up to y 5), and the cursor's upright.
  assert.deepEqual(r.reach, [
    [0.5, 1, 4.5], [6.5, 1, 6.5], [0.5, 6, 4.5], [6.5, 6, 6.5],
    [0.5, 1, 0.5], [6.5, 1, 6.5], [0.5, 6, 0.5], [6.5, 6, 6.5],
    [6.5, 1, 6.5], [6.5, 6, 6.5],
  ]);
  assert.ok(r.outline.every((p) => p[1] === 1 || p[1] === 6), 'the outline grows with it');
  assert.equal(lassoReach(shape, [0, 9, 4]), null, 'on the last corner a click adds nothing');
  const one = lassoReach({ ...shape, points: [[0, 0]] }, [3, 1, 0])!;
  assert.equal(one.reach.length, 4 + 2, 'from a single corner only the one edge');
});

test('a measure counts the blocks along its longest axis', () => {
  assert.deepEqual(measure([0, 0, 0], [3, 0, 4]), { distance: 5, dx: 3, dy: 0, dz: 4, blocks: 5 });
});

test("a stack's copies line up after the selection, in the direction chosen", () => {
  const bounds = { min: [0, 64, 0], max: [3, 65, 1] } as const;
  assert.deepEqual(stackBox({ min: [...bounds.min], max: [...bounds.max] }, 'east', 3), { min: [4, 64, 0], max: [15, 65, 1] });
  assert.deepEqual(stackBox({ min: [...bounds.min], max: [...bounds.max] }, 'down', 2), { min: [0, 60, 0], max: [3, 63, 1] });
  assert.deepEqual(stackBox({ min: [...bounds.min], max: [...bounds.max] }, 'north', 1), { min: [0, 64, -2], max: [3, 65, -1] });
  const op = stackOperation('overworld', { kind: 'box', from: [0, 64, 0], to: [3, 65, 1] }, 'north', 4, false);
  assert.equal(op.name, 'Stack 4 copies to the north');
  assert.deepEqual(op.direction, [0, 0, -1]);
  assert.equal(stackOperation('overworld', { kind: 'wand' }, 'up', 1, true).name, 'Stack 1 copy up');
});

test("a wand selection's outline comes as six numbers a segment", () => {
  assert.deepEqual(outlinePoints([0, 0, 0, 2, 0, 0, 2, 0, 0, 2, 3, 0]), [[0, 0, 0], [2, 0, 0], [2, 0, 0], [2, 3, 0]]);
  assert.equal(outlinePoints(null), null);
});
