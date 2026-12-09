import assert from 'node:assert/strict';
import { test } from 'node:test';

import { cropFraming, drawnBounds } from './picture.ts';

const GROUND: [number, number, number] = [21, 23, 25];

function image(width: number, height: number, drawn: (x: number, y: number) => boolean): Uint8ClampedArray {
  const out = new Uint8ClampedArray(width * height * 4);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const i = (y * width + x) * 4;
      const c = drawn(x, y) ? [200, 160, 90] : GROUND;
      out.set([...c, 255], i);
    }
  }
  return out;
}

test('the drawn part is found to the pixel edge, y up', () => {
  // Pixels 10..29 across and 5..14 down in a 40 x 20 image.
  const b = drawnBounds(image(40, 20, (x, y) => x >= 10 && x < 30 && y >= 5 && y < 15), 40, 20, GROUND);
  assert.deepEqual(b, [-0.5, -0.5, 0.5, 0.5]);
});

test('ground with a little noise is still ground; an empty picture has no bounds', () => {
  const noisy = image(8, 8, () => false);
  noisy[0] = GROUND[0] + 3;
  noisy[1] = GROUND[1] + 3;
  assert.equal(drawnBounds(noisy, 8, 8, GROUND), null);
});

test('a crop is shown as large as the frame allows, around its own centre', () => {
  // The right half of a 16 x 10 framing, its middle 60 % tall.
  const f = cropFraming([0, -0.6, 1, 0.6], 16, 10, 1);
  assert.equal(f.right, 8);
  assert.equal(f.up, 0);
  // 8 blocks wide and 6 tall: at 1.6 to 1, the height limits it.
  assert.ok(Math.abs(f.halfWidth - 9.6) < 1e-9 && Math.abs(f.halfHeight - 6) < 1e-9, `${f.halfWidth} x ${f.halfHeight}`);
});
