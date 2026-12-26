import assert from 'node:assert/strict';
import { test } from 'node:test';

import { dragWithin, dragAlong, faceLines, keyDirection, rayBox, resize } from './handles.ts';

const box = { min: [0, 0, 0] as [number, number, number], max: [3, 1, 4] as [number, number, number] };

test('a ray finds the face it enters through, and where', () => {
  // From the south (+z), looking north at the box's south face (z = 5).
  const hit = rayBox([1.5, 1, 20], [0, 0, -1], box)!;
  assert.deepEqual(hit.face, { axis: 2, side: 1 });
  assert.equal(hit.t, 15);
  assert.deepEqual(hit.point, [1.5, 1, 5]);
  // From below, looking up: the bottom face.
  assert.deepEqual(rayBox([1, -5, 1], [0, 1, 0], box)!.face, { axis: 1, side: -1 });
  // Past it, or from inside it, nothing.
  assert.equal(rayBox([10, 1, 20], [0, 0, -1], box), null);
  assert.equal(rayBox([1, 1, 1], [0, 0, -1], box), null);
});

test('a drag along the face axis is the closest pass of the pointer ray', () => {
  // The east face (x = 4) dragged 3 blocks east: a ray from above that passes x = 7.
  const s = dragAlong(0, [4, 1, 2], [7, 30, 2], [0, -1, 0]);
  assert.ok(Math.abs(s - 3) < 1e-9);
  // Looking straight along the axis gives no length.
  assert.equal(dragAlong(0, [4, 1, 2], [10, 1, 2], [-1, 0, 0]), 0);
});

test('faces move, and the box keeps a block', () => {
  assert.deepEqual(resize(box, { axis: 0, side: 1 }, 2), { min: [0, 0, 0], max: [5, 1, 4] });
  assert.deepEqual(resize(box, { axis: 1, side: -1 }, -3), { min: [0, -3, 0], max: [3, 1, 4] });
  assert.deepEqual(resize(box, { axis: 0, side: 1 }, -10), { min: [0, 0, 0], max: [0, 1, 4] });
});

test('a face outline is its rectangle and diagonals, on the face', () => {
  const lines = faceLines(box, { axis: 1, side: 1 }, 0);
  assert.equal(lines.length, 12);
  assert.ok(lines.every((p) => p[1] === 2));
});

test('arrow keys follow the camera on the ground; page keys go up and down', () => {
  assert.deepEqual(keyDirection('ArrowUp', 0), { axis: 2, sign: -1 });
  assert.deepEqual(keyDirection('ArrowRight', 0), { axis: 0, sign: 1 });
  // Turned to face west (yaw +90 degrees), up goes west.
  assert.deepEqual(keyDirection('ArrowUp', Math.PI / 2), { axis: 0, sign: -1 });
  assert.deepEqual(keyDirection('PageDown', 1), { axis: 1, sign: -1 });
  assert.equal(keyDirection('KeyW', 0), null);
});

test('a drag within a side keeps the point grabbed under the pointer', () => {
  // The top, from 10 above and 10 south, looking down along -z at 45 degrees, then further left.
  assert.deepEqual(dragWithin(1, [0, 0, 0], [0, 10, 10], [0, -1, -1]), [0, 0, 0]);
  assert.deepEqual(dragWithin(1, [0, 0, 0], [0, 10, 10], [-0.5, -1, -1]), [-5, 0, 0]);
  // The south wall, looked at straight on: sideways and up.
  assert.deepEqual(dragWithin(2, [0, 0, 0], [0, 0, 10], [0.3, 0.2, -1]), [3, 2, 0]);
  // Above the horizon, or too flat to tell: nowhere.
  assert.equal(dragWithin(1, [0, 0, 0], [0, 10, 10], [0, 1, -1]), null);
  assert.equal(dragWithin(1, [0, 0, 0], [0, 10, 10], [0, -0.001, -1]), null);
});
