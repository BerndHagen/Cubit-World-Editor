import assert from 'node:assert/strict';
import { test } from 'node:test';

import { loadHotbar, placeInHotbar, saveHotbar, slotForKey, startingHotbar } from './hotbar.ts';

test('a new hotbar starts from the recent blocks', () => {
  const h = startingHotbar(['minecraft:stone', 'minecraft:glass']);
  assert.deepEqual(h.slots, ['stone', 'glass', null, null, null, null, null, null, null]);
  assert.equal(h.selected, 0);
});

test('slots stay put: a block in the hotbar is selected where it is', () => {
  const h = startingHotbar(['stone', 'glass', 'sand']);
  const picked = placeInHotbar(h, 'minecraft:sand');
  assert.deepEqual(picked.slots, h.slots);
  assert.equal(picked.selected, 2);
});

test('a new block takes the first empty slot from the selected one on', () => {
  let h = startingHotbar(['stone', 'glass']);
  h = { ...h, selected: 1 };
  h = placeInHotbar(h, 'oak_log[axis=x]');
  assert.equal(h.slots[2], 'oak_log[axis=x]');
  assert.equal(h.selected, 2);
  // States count: another axis is another block.
  h = placeInHotbar(h, 'oak_log[axis=y]');
  assert.equal(h.slots[3], 'oak_log[axis=y]');
});

test('in a full hotbar a new block replaces the selected slot', () => {
  let h = startingHotbar(['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i']);
  h = { ...h, selected: 4 };
  h = placeInHotbar(h, 'z');
  assert.equal(h.slots[4], 'z');
  assert.equal(h.selected, 4);
  assert.equal(h.slots.filter((s) => s !== null).length, 9);
});

test('keys 1 to 9 name the slots', () => {
  assert.equal(slotForKey('1'), 0);
  assert.equal(slotForKey('9'), 8);
  assert.equal(slotForKey('0'), null);
  assert.equal(slotForKey('a'), null);
});

test('a saved hotbar loads; a damaged one starts again', () => {
  const store = new Map<string, string>();
  const storage = { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v) };
  const h = placeInHotbar(startingHotbar(['stone']), 'glass');
  saveHotbar(h, storage);
  assert.deepEqual(loadHotbar([], storage), h);
  store.set('cubit.hotbar', '{"slots":[1],"selected":0}');
  assert.deepEqual(loadHotbar(['sand'], storage).slots[0], 'sand');
  store.set('cubit.hotbar', 'not json');
  assert.equal(loadHotbar([], storage).slots.length, 9);
});
