import assert from 'node:assert/strict';
import { test } from 'node:test';

import { BIOME_OTHER, BIOME_SLOTS, biomeCell, biomeColor, biomeId, biomeLabel, biomeOperation, biomeProblem, filterBiomes, pinsFor, togglePin } from './biomes.ts';

const known = ['minecraft:desert', 'minecraft:plains', 'minecraft:snowy_plains'];

test('biomes in words, ids and colours', () => {
  assert.equal(biomeId(' Desert '), 'minecraft:desert');
  assert.equal(biomeLabel('minecraft:snowy_plains'), 'Snowy plains');
  assert.equal(biomeLabel('mypack:glade'), 'Glade (mypack)');
  const pinned = ['minecraft:plains', 'minecraft:ocean'];
  assert.equal(biomeColor('minecraft:plains', pinned), BIOME_SLOTS[0]);
  assert.equal(biomeColor('minecraft:ocean', pinned), BIOME_SLOTS[1]);
  assert.equal(biomeColor('minecraft:desert', pinned), BIOME_OTHER, 'not pinned: Other');
  assert.deepEqual(filterBiomes(known, 'snowy pl'), ['minecraft:snowy_plains']);
  assert.deepEqual(filterBiomes(known, 'pla'), ['minecraft:plains', 'minecraft:snowy_plains']);
});

test('what a biome covers in each version', () => {
  assert.equal(biomeCell(1631, 'overworld'), 'column');
  assert.equal(biomeCell(2586, 'overworld'), 'column4');
  assert.equal(biomeCell(2586, 'nether'), 'cell');
  assert.equal(biomeCell(4671, 'overworld'), 'cell');
  assert.equal(biomeCell(5141, 'nether'), 'block');
});

test('which biomes can be set', () => {
  assert.equal(biomeProblem('', known, 4671, ''), 'Choose a biome.');
  assert.equal(biomeProblem('desert', known, 4671, ''), null);
  assert.equal(biomeProblem('mountains', known, 4671, ''), "Mountains is not a biome of this world's game version.");
  assert.equal(biomeProblem('mypack:glade', known, 4671, ''), null, "a data pack's biome since 1.18");
  assert.equal(biomeProblem('mypack:glade', known, 2586, ''), "Glade (mypack) is not a biome of this world's game version.", 'numbers before 1.18');
  assert.equal(biomeProblem('desert', known, 4671, 'plains, jungle'), 'Jungle in "Only where it is" is not a biome of this version.');
  const op = biomeOperation('overworld', { kind: 'box', from: [0, 0, 0], to: [1, 1, 1] }, 'desert', 'plains, snowy_plains');
  assert.equal(op.name, 'Biome Desert for Plains, Snowy plains');
  assert.deepEqual(op.only, ['minecraft:plains', 'minecraft:snowy_plains']);
  assert.equal(biomeOperation('overworld', { kind: 'wand' }, 'desert', '').only, null);
});

test('pins keep their slots, so colours follow the biome', () => {
  let p = pinsFor(['a', 'b', 'c', 'd']);
  assert.deepEqual(p.slots, ['a', 'b', 'c'], 'the three largest');
  p = togglePin(p, 'b');
  assert.deepEqual(p.slots, ['a', null, 'c'], 'let go: the others stay where they were');
  p = togglePin(p, 'd');
  assert.deepEqual(p.slots, ['a', 'd', 'c'], 'the free slot');
  p = togglePin(p, 'e');
  assert.deepEqual(p.slots, ['e', 'd', 'c'], 'all taken: the one pinned longest ago (a) gives up its slot; d and c keep theirs');
  assert.deepEqual(togglePin(p, 'f').slots, ['e', 'd', 'f'], 'then c, the oldest left');
  assert.deepEqual(pinsFor(['x']).slots, ['x', null, null]);
});
