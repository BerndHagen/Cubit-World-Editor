import assert from 'node:assert/strict';
import { test } from 'node:test';

import { basis, STILL_PITCH, STILL_YAW, stillFraming } from './math.ts';

/** The box's corners in the picture's frame, as shares of its half extents. */
function cornersInFrame(size: [number, number, number], aspect: number): [number, number][] {
  const f = stillFraming([0, 0, 0], size, aspect);
  const { right, up } = basis(STILL_YAW, STILL_PITCH);
  const out: [number, number][] = [];
  for (let i = 0; i < 8; i++) {
    const c = [i & 1 ? size[0] : 0, i & 2 ? size[1] : 0, i & 4 ? size[2] : 0].map((v, k) => v - f.centre[k]!);
    const x = c[0]! * right[0] + c[1]! * right[1] + c[2]! * right[2];
    const y = c[0]! * up[0] + c[1]! * up[1] + c[2]! * up[2];
    out.push([x / f.halfWidth, y / f.halfHeight]);
  }
  return out;
}

test('a picture fits the whole box, filling the frame along its tighter side', () => {
  for (const size of [[16, 9, 19], [68, 48, 23], [1, 1, 1], [200, 3, 2], [3, 120, 3]] as [number, number, number][]) {
    for (const aspect of [1, 1.6, 0.75]) {
      const corners = cornersInFrame(size, aspect);
      const reach = Math.max(...corners.map(([x, y]) => Math.max(Math.abs(x), Math.abs(y))));
      assert.ok(reach <= 1, `${size} at ${aspect} reaches ${reach}`);
      // The margin is the only room left on the side that limits it.
      assert.ok(reach > 0.9, `${size} at ${aspect} only reaches ${reach}`);
    }
  }
});

test('a box away from the origin is framed the same, around its own centre', () => {
  const a = stillFraming([0, 0, 0], [12, 5, 9], 1.6);
  const b = stillFraming([4, 30, -7], [16, 35, 2], 1.6);
  assert.equal(b.halfWidth, a.halfWidth);
  assert.deepEqual(b.centre, [10, 32.5, -2.5]);
});

test('the isometric angle shows a cube as a regular hexagon', () => {
  const corners = cornersInFrame([10, 10, 10], 1);
  const half = Math.max(...corners.map(([x]) => Math.abs(x)));
  const tall = Math.max(...corners.map(([, y]) => Math.abs(y)));
  // A regular hexagon standing on a corner is 2/sqrt(3) as tall as it is wide.
  assert.ok(Math.abs(tall / half - 2 / Math.sqrt(3)) < 1e-9);
});
