import assert from 'node:assert/strict';
import { test } from 'node:test';

import {
  boxChunks,
  boxOf,
  boxVolume,
  columnsToRedraw,
  isBlock,
  blocksProblem,
  maskItems,
  maskLabel,
  maskList,
  operation,
  operationName,
  patternProblem,
  removedText,
  shares,
} from './edit.ts';

test('corners make a box in any order; one corner is a single block', () => {
  const box = boxOf({ a: [5, 70, -3], b: [-2, 64, 4] });
  assert.deepEqual(box, { min: [-2, 64, -3], max: [5, 70, 4] });
  assert.equal(boxVolume(box), 8 * 7 * 8);
  assert.deepEqual(boxOf({ a: [1, 2, 3], b: null }), { min: [1, 2, 3], max: [1, 2, 3] });
  // -2..5 spans chunks -1 and 0 in x, -3..4 the same in z.
  assert.equal(boxChunks(box), 4);
});

test('blocks are checked as the game writes them', () => {
  for (const ok of ['stone', 'minecraft:stone', 'oak_log[axis=x]', ' oak_stairs [facing=east, half=top] ', 'mymod:crate']) {
    assert.ok(isBlock(ok), ok);
  }
  for (const bad of ['', 'stone[', 'oak_log[axis]', 'Stone Bricks!', 'a:b:c']) assert.ok(!isBlock(bad), bad);
});

test('patterns need a block and whole-number weights, not all zero', () => {
  assert.equal(patternProblem([{ block: 'stone', weight: '1' }]), null);
  assert.match(patternProblem([{ block: '', weight: '1' }])!, /Add a block/);
  assert.match(patternProblem([{ block: 'stone', weight: '1.5' }])!, /whole number/);
  assert.match(patternProblem([{ block: 'stone', weight: '0' }])!, /above zero/);
  assert.match(patternProblem([{ block: 'stone!', weight: '1' }])!, /not a block/);
  assert.deepEqual(shares([{ block: 'a', weight: '6' }, { block: 'b', weight: '3' }, { block: 'c', weight: '1' }, { block: '', weight: '9' }]), [60, 30, 10, 0]);
});

test('block lists split on commas outside brackets', () => {
  assert.deepEqual(maskItems('stone, oak_log[axis=y,foo=bar] ,andesite,'), ['stone', 'oak_log[axis=y,foo=bar]', 'andesite']);
  assert.match(blocksProblem(' , ')!, /Name the blocks/);
  assert.equal(blocksProblem('stone, andesite'), null);
  assert.match(blocksProblem('##logs')!, /not a block/);
});

test('masks go to the core as typed, whole', () => {
  assert.equal(maskList('  '), null);
  assert.deepEqual(maskList(' ##logs !birch_log,stone '), ['##logs !birch_log,stone']);
  assert.equal(maskLabel(' minecraft:stone,  minecraft:dirt =y < 64 '), 'stone, dirt =y < 64');
});

test('operations carry a short name, the box and only what their mode needs', () => {
  const rows = [
    { block: 'stone_bricks', weight: '6' },
    { block: 'minecraft:cracked_stone_bricks', weight: '4' },
  ];
  assert.equal(operationName('fill', [{ block: 'glass', weight: '1' }], ''), 'Fill with glass');
  assert.equal(operationName('replace', rows, 'stone, andesite'), 'Replace stone, andesite with 60% stone_bricks, 40% cracked_stone_bricks');
  const op = operation('fill', 'nether', boxOf({ a: [0, 0, 0], b: [1, 1, 1] }), rows, 'ignored');
  assert.equal(op.mask, null);
  assert.deepEqual(op.pattern, [
    { block: 'stone_bricks', weight: 6 },
    { block: 'minecraft:cracked_stone_bricks', weight: 4 },
  ]);
  assert.deepEqual(operation('replace', 'overworld', boxOf({ a: [0, 0, 0], b: null }), rows, 'stone').mask, ['stone']);
});

test('a changed chunk redraws itself and its eight neighbours, each once', () => {
  const cols = columnsToRedraw([
    { x: 0, z: 0 },
    { x: 1, z: 0 },
  ]);
  assert.equal(cols.length, 12);
  assert.ok(cols.some(([x, z]) => x === 2 && z === 1));
});

test('removed block data reads as a list, most first, with plurals', () => {
  assert.equal(removedText([]), '');
  assert.equal(removedText([{ id: 'minecraft:chest', count: 1 }]), '1 chest');
  assert.equal(
    removedText([
      { id: 'minecraft:sign', count: 1 },
      { id: 'minecraft:chest', count: 3 },
      { id: 'minecraft:chiseled_bookshelf', count: 2 },
      { id: 'minecraft:shulker_box', count: 2 },
    ]),
    '3 chests, 2 chiseled bookshelves, 2 shulker boxes and 1 sign',
  );
});
