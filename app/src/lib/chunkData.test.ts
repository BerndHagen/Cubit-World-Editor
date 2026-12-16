import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { ChunkSection, RawNode } from '../shared/api';
import { carriedState, chunkEdits, describeChunkTag, landPixels, projectSection, splitState, withReplacement, type Replacement } from './chunkData.ts';
import { withEdit, type PendingEdit } from './worldData.ts';

const leaf = (name: string, kind: string, value: string): RawNode => ({ name, kind, value, len: 0, children: [], known: null });
const compound = (name: string, children: RawNode[]): RawNode => ({ name, kind: 'Compound', value: null, len: children.length, children, known: null });

test('tags are told in plain words, list items by what they hold', () => {
  assert.equal(describeChunkTag('blocks', ['InhabitedTime'], leaf('InhabitedTime', 'Long', '72000L')), 'Time players spent here');
  assert.equal(describeChunkTag('blocks', ['Level', 'InhabitedTime'], null), 'Time players spent here', 'before 1.18 too');
  assert.equal(describeChunkTag('blocks', ['sections', '3'], compound('3', [leaf('Y', 'Byte', '4b')])), 'Blocks y 64 to 79');
  assert.equal(describeChunkTag('blocks', ['sections', '0'], compound('0', [leaf('Y', 'Byte', '-4b')])), 'Blocks y -64 to -49');
  const chest = compound('0', [leaf('id', 'Text', '"minecraft:chest"'), leaf('x', 'Int', '1'), leaf('y', 'Int', '64'), leaf('z', 'Int', '-3')]);
  assert.equal(describeChunkTag('blocks', ['block_entities', '0'], chest), 'Chest at 1 64 -3');
  assert.equal(describeChunkTag('blocks', ['block_entities', '0', 'x'], null), 'Block X');
  assert.equal(describeChunkTag('entities', ['Entities', '2'], compound('2', [leaf('id', 'Text', '"minecraft:iron_golem"')])), 'Iron Golem');
  assert.equal(describeChunkTag('poi', ['Sections'], null), 'Points of interest by section');
  assert.equal(describeChunkTag('poi', ['Sections', '4'], null), 'Blocks y 64 to 79');
  assert.equal(describeChunkTag('poi', ['Sections', '4', 'Records', '0'], compound('0', [leaf('type', 'Text', '"minecraft:home"')])), 'Home');
  assert.equal(describeChunkTag('blocks', ['SomeModTag'], null), null);
  assert.equal(describeChunkTag('blocks', [], null), null);
});

const section: ChunkSection = {
  y: 4,
  blocks: [
    { id: 'minecraft:air', count: 3900 },
    { id: 'minecraft:oak_planks', count: 34 },
    { id: 'minecraft:cobblestone', count: 150 },
    { id: 'minecraft:spruce_planks', count: 12 },
  ],
  biomes: [{ id: 'minecraft:plains', count: 64 }],
};
const r = (from: string, to: string, kind: Replacement['kind'] = 'block'): Replacement => ({ kind, section: 4, from, to, count: 0 });

test('replacements move counts in the order made, and say which waits on a kind no longer there', () => {
  let list = withReplacement([], r('minecraft:oak_planks', 'minecraft:spruce_planks'));
  let { rows, stale } = projectSection(section, 'block', list);
  assert.deepEqual(rows.map((x) => [x.id, x.count]), [['minecraft:air', 3900], ['minecraft:cobblestone', 150], ['minecraft:spruce_planks', 46]]);
  assert.deepEqual(rows[2]!.from, ['minecraft:oak_planks']);
  assert.equal(stale.length, 0);
  // Changing the same kind again is the same change; back to itself is none.
  list = withReplacement(list, r('minecraft:oak_planks', 'minecraft:birch_planks'));
  assert.equal(list.length, 1);
  assert.equal(withReplacement(list, r('minecraft:oak_planks', 'minecraft:oak_planks')).length, 0);
  // A chain: the second takes what the first made too.
  list = withReplacement(list, r('minecraft:birch_planks', 'minecraft:stone'));
  ({ rows } = projectSection(section, 'block', list));
  assert.deepEqual(rows.find((x) => x.id === 'minecraft:stone')?.count, 34);
  assert.deepEqual(rows.find((x) => x.id === 'minecraft:stone')?.from, ['minecraft:birch_planks', 'minecraft:oak_planks']);
  // Without the first, the second has nothing to replace.
  ({ stale } = projectSection(section, 'block', list.slice(1)));
  assert.equal(stale.length, 1);
  // Biomes and other sections are apart.
  ({ rows } = projectSection(section, 'biome', [...list, r('minecraft:plains', 'minecraft:desert', 'biome')]));
  assert.deepEqual(rows.map((x) => [x.id, x.count]), [['minecraft:desert', 64]]);
});

test('the changes go to the core as chunk edits, tags first', () => {
  const base = { section: 'tags', where: 'Chunk data', writtenTo: 'blocks', label: 'x' };
  const set: PendingEdit = { ...base, file: 'blocks', target: 'raw_set', key: '["InhabitedTime"]', path: ['InhabitedTime'], value: { kind: 'text', value: '0L' }, from: { kind: 'text', value: '5L' } };
  const add: PendingEdit = { ...base, file: 'entities', target: 'raw_add', key: '["Entities","#1"]', path: ['Entities'], value: { kind: 'text', value: '{id: "a:b"}' }, from: { kind: 'text', value: '' } };
  const named: PendingEdit = { ...base, file: 'poi', target: 'raw_add', key: '["Extra"]', path: [], rawKey: 'Extra', value: { kind: 'text', value: '1b' }, from: { kind: 'text', value: '' } };
  const pending = withEdit(withEdit(withEdit({}, set), add), named);
  assert.deepEqual(chunkEdits(pending, [r('minecraft:oak_planks', 'minecraft:stone')]), [
    { kind: 'raw_set', part: 'blocks', path: ['InhabitedTime'], value: '0L' },
    { kind: 'raw_add', part: 'entities', path: ['Entities'], value: '{id: "a:b"}' },
    { kind: 'raw_add', part: 'poi', path: [], rawKey: 'Extra', value: '1b' },
    { kind: 'block', section: 4, from: 'minecraft:oak_planks', to: 'minecraft:stone' },
  ]);
});

test("a replacement keeps the old block's properties the new one has", () => {
  assert.deepEqual(splitState('minecraft:oak_stairs[facing=east,half=top]'), { id: 'minecraft:oak_stairs', properties: 'facing=east,half=top' });
  assert.deepEqual(splitState('minecraft:stone'), { id: 'minecraft:stone', properties: '' });
  const stairs = 'minecraft:oak_stairs[facing=east,half=top,shape=straight,waterlogged=false]';
  assert.equal(carriedState(stairs, 'minecraft:spruce_stairs', 'minecraft:spruce_stairs[facing=north,half=bottom,shape=straight,waterlogged=false]'), 'minecraft:spruce_stairs[facing=east,half=top,shape=straight,waterlogged=false]');
  assert.equal(carriedState(stairs, 'minecraft:stone', 'minecraft:stone'), 'minecraft:stone');
  assert.equal(carriedState('minecraft:oak_log[axis=x]', 'minecraft:oak_planks', null), 'minecraft:oak_planks');
});

test('the map shades each column by the slope to its north-west', () => {
  const cells = new Uint16Array([0, 0, 0xffff, 0]);
  const heights = new Int16Array([64, 64, 0, 65]);
  const px = landPixels(['minecraft:grass_block'], cells, heights, 2, () => [100, 100, 100]);
  assert.deepEqual([...px.slice(0, 4)], [100, 100, 100, 255]);
  assert.deepEqual([...px.slice(8, 12)], [0, 0, 0, 0], 'none: clear');
  assert.equal(px[12], 114, 'higher than the one north-west: lighter');
});
