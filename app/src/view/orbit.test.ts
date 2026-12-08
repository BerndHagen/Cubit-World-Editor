import assert from 'node:assert/strict';
import { test } from 'node:test';

import { cameraAt, type Cutout, distanceFor, extent, fit } from './orbit.ts';

const cut: Cutout = { center: [8, -40], floor: 48, top: 112, reach: 40 };
const fov = (50 * Math.PI) / 180;

test('the camera looks at the middle of the cut-out', () => {
  const c = cameraAt(cut, { lookY: 80, distance: 100 }, 0, -0.5);
  // Yaw 0 looks north, so the camera stands south of the middle and above it.
  assert.ok(Math.abs(c.x - 8) < 1e-9);
  assert.ok(c.z > -40);
  assert.ok(c.y > (48 + 112) / 2);
  assert.ok(Math.abs(Math.hypot(c.x - 8, c.y - 80, c.z + 40) - 100) < 1e-9);
});

test('at the fitted distance the cut-out fills the view at every turn without leaving it', () => {
  for (const aspect of [328 / 200, 1, 0.6]) {
    const f = fit(cut, -0.5, fov, aspect);
    let widest = 0;
    for (let i = 0; i < 360; i += 5) {
      const e = extent(cut, cameraAt(cut, f, (i * Math.PI) / 180, -0.5), fov, aspect);
      assert.ok(e <= 0.93, `${aspect} at ${i} degrees: ${e}`);
      widest = Math.max(widest, e);
    }
    assert.ok(widest > 0.88, `the fit is tight: ${widest}`);
  }
});

test('the height looked at is fitted: never worse than the middle', () => {
  // Perspective draws the near top corners largest, so looking a little off the middle fits better.
  const f = fit(cut, -0.5, fov, 1.6);
  assert.ok(f.lookY >= cut.floor && f.lookY <= cut.top);
  assert.ok(f.distance <= distanceFor(cut, (cut.floor + cut.top) / 2, -0.5, fov, 1.6));
  for (let i = 0; i < 360; i += 10) assert.ok(extent(cut, cameraAt(cut, f, (i * Math.PI) / 180, -0.5), fov, 1.6) <= 0.93);
});

test('a taller cut-out needs more distance', () => {
  const tall = { ...cut, floor: 0 };
  assert.ok(fit(tall, -0.5, fov, 1.6).distance > fit(cut, -0.5, fov, 1.6).distance);
});
