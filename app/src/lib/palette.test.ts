import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { PaletteEntry } from '../shared/api';
import { ALL, categories, OTHER, search } from './palette.ts';

const block = (id: string, tags: string[] = []): PaletteEntry => ({ id: `minecraft:${id}`, state: `minecraft:${id}`, kind: 'none', top: [], south: [], east: [], flat: [], tags });
// Sorted by id, as the core gives them.
const blocks = [block('dirt', ['minecraft:mineable/shovel']), block('fire'), block('oak_log', ['minecraft:logs', 'minecraft:oak_logs']), block('oak_planks', ['minecraft:planks']), block('stone'), block('water')];
const tabs = [
  { id: 'minecraft:building_blocks', name: 'Building Blocks', blocks: [2, 3, 4] },
  { id: 'minecraft:natural_blocks', name: 'Natural Blocks', blocks: [0, 4, 2] },
];

test('every block comes in the inventory order, then the blocks no tab holds', () => {
  const [all, building, natural, other] = categories(blocks, tabs);
  assert.equal(all?.id, ALL);
  assert.deepEqual(all?.blocks, [2, 3, 4, 0, 1, 5]);
  assert.deepEqual(building?.blocks, [2, 3, 4]);
  assert.deepEqual(natural?.blocks, [0, 4, 2]);
  assert.equal(other?.id, OTHER);
  assert.deepEqual(other?.blocks, [1, 5]);
});

test('without blocks outside the tabs there is no such category', () => {
  const ids = categories(blocks.slice(2, 5), [{ id: 't', name: 'T', blocks: [0, 1, 2] }]).map((c) => c.id);
  assert.deepEqual(ids, [ALL, 't']);
});

test('search finds by part of the name, and by tag with #, within the category', () => {
  const [all, building] = categories(blocks, tabs);
  assert.deepEqual(search(blocks, all!, 'oak'), [2, 3]);
  assert.deepEqual(search(blocks, all!, 'Oak Pl'), [3]);
  assert.deepEqual(search(blocks, all!, 'minecraft:stone'), [4]);
  assert.deepEqual(search(blocks, all!, '#logs'), [2]);
  assert.deepEqual(search(blocks, all!, '#mineable/shovel'), [0]);
  assert.deepEqual(search(blocks, building!, 'dirt'), []);
  assert.deepEqual(search(blocks, all!, '#'), all!.blocks);
  assert.deepEqual(search(blocks, all!, '  '), all!.blocks);
});
