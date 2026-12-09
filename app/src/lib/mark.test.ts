import assert from 'node:assert/strict';
import { test } from 'node:test';

import { ICON_PROJECTION, markFaces } from './mark.ts';

const corners = (points: string) => points.split(' ').map((p) => p.split(',').map(Number) as [number, number]);

test('the mark fills the icon box exactly as the old block did', () => {
  const all = markFaces(ICON_PROJECTION).flatMap((f) => corners(f.points));
  const xs = all.map(([x]) => x);
  const ys = all.map(([, y]) => y);
  // Top corner (10, 2), sides at x 3 and 17, bottom corner (10, 18).
  assert.deepEqual([Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)], [3, 17, 2, 18]);
});

test('the cut shows stone at its floor and dirt walls under the grass edge', () => {
  const faces = markFaces(ICON_PROJECTION);
  const floor = faces[0]!;
  // The stone top is drawn first, so the dirt and grass cover all of it but the cut's floor.
  assert.equal(floor.fill, '#9a9e9f');
  // The grass top is an L of six corners, not a full diamond: the corner is cut out.
  assert.equal(corners(faces[3]!.points).length, 6);
  assert.equal(faces.length, 12);
});
