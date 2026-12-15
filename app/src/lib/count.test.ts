import { test } from 'node:test';
import assert from 'node:assert/strict';

import { blockOf, byBlock, share } from './count.ts';

test('states sum to their block, the most first, then by name', () => {
  const counts = [
    { block: 'minecraft:stone', count: 6 },
    { block: 'minecraft:oak_log[axis=x]', count: 4 },
    { block: 'minecraft:oak_log[axis=y]', count: 3 },
    { block: 'minecraft:dirt', count: 7 },
  ];
  assert.deepEqual(byBlock(counts), [
    { block: 'minecraft:dirt', count: 7 },
    { block: 'minecraft:oak_log', count: 7 },
    { block: 'minecraft:stone', count: 6 },
  ]);
  assert.equal(blockOf('minecraft:chest[facing=north,type=left]'), 'minecraft:chest');
});

test('a share is a percent with one decimal, a tiny one below a tenth', () => {
  assert.equal(share(16250, 30752), '52.8%');
  assert.equal(share(1, 30752), '<0.1%');
  assert.equal(share(0, 0), '');
});
