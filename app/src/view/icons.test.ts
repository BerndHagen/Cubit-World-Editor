import assert from 'node:assert/strict';
import { test } from 'node:test';

import { composeFace } from './icons.ts';

/** Two 2 x 2 layers: an opaque grey one, and one with a single half-clear white texel. */
function level0(): Uint8Array {
  const grey = [128, 128, 128, 255];
  const overlay = [
    [255, 255, 255, 128],
    [0, 0, 0, 0],
    [0, 0, 0, 0],
    [0, 0, 0, 0],
  ];
  return new Uint8Array([...grey, ...grey, ...grey, ...grey, ...overlay.flat()]);
}

test('a tint multiplies a layer, as the game colours grass', () => {
  const face = composeFace(level0(), 2, [{ texture: 0, tint: 0x80ff00 }]);
  assert.deepEqual([...face.slice(0, 4)], [64, 128, 0, 255]);
});

test('layers lie over each other by their alpha', () => {
  const face = composeFace(level0(), 2, [
    { texture: 0, tint: null },
    { texture: 1, tint: null },
  ]);
  // Half white over grey; the clear texels leave the grey as it was.
  assert.deepEqual([...face.slice(0, 4)], [192, 192, 192, 255]);
  assert.deepEqual([...face.slice(4, 8)], [128, 128, 128, 255]);
});

test('shading darkens colour, not alpha; a missing layer is skipped', () => {
  const face = composeFace(level0(), 2, [{ texture: 0, tint: null }, { texture: 9, tint: null }], 0.5);
  assert.deepEqual([...face.slice(0, 4)], [64, 64, 64, 255]);
  // An overlay alone keeps its own alpha.
  assert.equal(composeFace(level0(), 2, [{ texture: 1, tint: null }])[3], 128);
});
