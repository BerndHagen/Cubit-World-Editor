import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { ClipboardInfo } from '../shared/api';
import { pasteAtClick, pasteBox, pasteName, pasteProblem, pastedSize, turnedAt } from './paste.ts';

const clip: ClipboardInfo = { size: [5, 2, 3], blocks: 3, positions: 30, blockEntities: 3, entities: 1, dataVersion: 4671, biomes: true, source: 'BuildMuseum', fromFile: false };

test('a quarter turn swaps the footprint', () => {
  assert.deepEqual(pastedSize([5, 2, 3], 1), [3, 2, 5]);
  assert.deepEqual(pastedSize([5, 2, 3], 2), [5, 2, 3]);
  assert.deepEqual(pasteBox([10, 64, -4], [5, 2, 3], 3), { min: [10, 64, -4], max: [12, 65, 0] });
});

test('a click pastes onto the face, centred', () => {
  // On top of block 0 63 0: the box stands at y 64, centred on x 0, z 0.
  assert.deepEqual(pasteAtClick([0, 63, 0], 'up', [5, 2, 3], 0), [-2, 64, -1]);
  // Against the east face of 0 64 0: centred on x 1.
  assert.deepEqual(pasteAtClick([0, 64, 0], 'east', [5, 2, 3], 0), [-1, 64, -1]);
  // Below a ceiling: the box hangs from it.
  assert.deepEqual(pasteAtClick([0, 70, 0], 'down', [5, 2, 3], 0), [-2, 68, -1]);
});

test('turning keeps the centre', () => {
  assert.deepEqual(turnedAt([0, 64, 0], [5, 2, 3], 0, 1), [1, 64, -1]);
  assert.deepEqual(turnedAt([1, 64, -1], [5, 2, 3], 1, 0), [0, 64, 0]);
});

test('names and problems', () => {
  assert.equal(pasteName(clip, 0, 'none'), 'Paste 5 x 2 x 3');
  assert.equal(pasteName(clip, 1, 'north_south'), 'Paste 5 x 2 x 3, turned 90°, mirrored north to south');
  assert.match(pasteProblem(null, null) ?? '', /Copy a box first.*open a structure file/);
  assert.match(pasteProblem(clip, null) ?? '', /Click a block/);
  // A copy from a world of another game version is translated, not refused.
  assert.equal(pasteProblem({ ...clip, dataVersion: 2586 }, [0, 0, 0]), null);
  assert.equal(pasteProblem(clip, [0, 0, 0]), null);
});
