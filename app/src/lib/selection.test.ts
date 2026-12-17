import assert from 'node:assert/strict';
import { test } from 'node:test';

import { boxHint, convexAdd, growingBox, joinedBounds, joinedRegion, lassoAdd, lassoAs, lassoLines, lassoReach, lassoUndo, measure, outlinePoints, selectionBounds, selectionRegion, stackBox, stackOperation, type SelectionPart, type Shape } from './selection.ts';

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

test("a lasso too large to outline is its corners' polygon, just outside its heights", () => {
  const lines = lassoLines({ kind: 'lasso', points: [[0, 0], [4, 0], [0, 4]], minY: 1, maxY: 2 }, 0.25);
  assert.equal(lines.length, 3 * 6);
  assert.deepEqual(lines.slice(0, 2), [[0.5, 0.75, 0.5], [4.5, 0.75, 0.5]]);
  assert.equal(lines[2]![1], 3.25);
});

test('while placing corners the lasso reaches to the block under the cursor', () => {
  const shape: Shape & { kind: 'lasso' } = { kind: 'lasso', points: [[0, 0], [4, 0], [0, 4]], minY: 1, maxY: 2 };
  // From the last corner to the cursor and on to the first, at the grown heights (up to y 5), and the cursor's upright.
  assert.deepEqual(lassoReach(shape, [6, 5, 6], 0), [
    [0.5, 1, 4.5], [6.5, 1, 6.5], [0.5, 6, 4.5], [6.5, 6, 6.5],
    [0.5, 1, 0.5], [6.5, 1, 6.5], [0.5, 6, 0.5], [6.5, 6, 6.5],
    [6.5, 1, 6.5], [6.5, 6, 6.5],
  ]);
  assert.ok(lassoReach(shape, [6, 5, 6], 0.5)!.every((p) => p[1] === 0.5 || p[1] === 6.5), 'moved out of the heights');
  assert.equal(lassoReach(shape, [0, 9, 4], 0), null, 'on the last corner a click adds nothing');
  assert.equal(lassoReach({ ...shape, points: [[0, 0]] }, [3, 1, 0], 0)!.length, 4 + 2, 'from a single corner only the one edge');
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

test("an outline comes as nine numbers an edge, each moved out of the blocks", () => {
  // The bottom front edge of a box, out towards -y and -z; its right upright, out towards +x and -z.
  assert.deepEqual(outlinePoints([0, 0, 0, 2, 0, 0, 0, -1, -1, 2, 0, 0, 2, 3, 0, 1, 0, -1], 0.5), [
    [0, -0.5, -0.5], [2, -0.5, -0.5],
    [2.5, 0, -0.5], [2.5, 3, -0.5],
  ]);
  assert.equal(outlinePoints(null, 0.5), null);
});

test('the first corner shows at once, and the box grows from it to the cursor', () => {
  assert.equal(growingBox(null, [1, 2, 3]), null);
  assert.deepEqual(growingBox({ a: [5, 64, 5], b: null }, null), { min: [5, 64, 5], max: [5, 64, 5] });
  assert.deepEqual(growingBox({ a: [5, 64, 5], b: null }, [2, 70, 9]), { min: [2, 64, 5], max: [5, 70, 9] });
  // A finished box is drawn as the selection, not grown.
  assert.equal(growingBox({ a: [5, 64, 5], b: [6, 64, 6] }, [0, 0, 0]), null);
});

test('the hint says what the box tool waits for next', () => {
  assert.match(boxHint(null), /^Drag from one block to another/);
  assert.match(boxHint({ a: [-6, -61, -62], b: null }), /^First corner at -6 -61 -62\. Now click the opposite corner/);
  assert.match(boxHint({ a: [-6, -61, -62], b: [6, -61, -48] }), /^Selected 13 x 1 x 15, 195 blocks\./);
});

test('a box selection is the box or what is inscribed in it', () => {
  const corners = { a: [4, 70, 4] as [number, number, number], b: [0, 60, 0] as [number, number, number] };
  assert.deepEqual(selectionRegion(corners, null, 'ellipsoid'), { kind: 'inscribed', from: [0, 60, 0], to: [4, 70, 4], shape: 'ellipsoid' });
  assert.equal(selectionRegion(corners, null)?.kind, 'box');
  assert.equal(selectionRegion({ ...corners, b: null }, null, 'cylinder'), null, 'one corner is no selection yet');
});

test('a convex selection takes each corner once, and its corners can be columns instead', () => {
  let s = convexAdd(null, [0, 60, 0]);
  s = convexAdd(s, [8, 60, 0]);
  s = convexAdd(s, [8, 60, 0]);
  s = convexAdd(s, [0, 72, 0]);
  assert.deepEqual(s, { kind: 'convex', points: [[0, 60, 0], [8, 60, 0], [0, 72, 0]] });
  assert.deepEqual(selectionBounds(null, s), { min: [0, 60, 0], max: [8, 72, 0] });
  assert.deepEqual(lassoUndo(s), { kind: 'convex', points: [[0, 60, 0], [8, 60, 0]] });
  const lasso = lassoAs('lasso', s);
  assert.deepEqual(lasso, { kind: 'lasso', points: [[0, 0], [8, 0]], minY: 60, maxY: 72 });
  assert.deepEqual(lassoAs('convex', lasso), { kind: 'convex', points: [[0, 60, 0], [0, 72, 0], [8, 60, 0], [8, 72, 0]] });
});

test('kept selections and the current one are worked on together', () => {
  const part = (x: number): SelectionPart => ({ region: { kind: 'box', from: [x, 0, 0], to: [x + 1, 1, 1] }, bounds: { min: [x, 0, 0], max: [x + 1, 1, 1] }, lines: [] });
  assert.equal(joinedRegion([], null), null);
  assert.deepEqual(joinedRegion([part(3)], null), part(3).region, 'one alone stays itself');
  assert.deepEqual(joinedRegion([part(3)], { kind: 'wand' }), { kind: 'union', parts: [part(3).region, { kind: 'wand' }] });
  assert.deepEqual(joinedBounds([part(3), part(-9)], { min: [0, -5, 0], max: [0, 0, 0] }), { min: [-9, -5, 0], max: [4, 1, 1] });
  assert.equal(joinedBounds([], null), null);
});
