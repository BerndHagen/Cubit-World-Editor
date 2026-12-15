import { test } from 'node:test';
import assert from 'node:assert/strict';

import { draftSlots, editName, entityAt, objectBox, plainLine, rayHits, withEdit } from './objects.ts';
import type { ObjectEntry, ObjectView } from '../shared/api.ts';

const zombie: ObjectEntry = { key: { uuid: '00000001-0000-0000-0000-000000000001' }, id: 'minecraft:zombie', position: [10.5, 64, 10.5], name: null, summary: '', tamed: false, villager: false, riders: 0, group: 'mob' };

test("an entity's box is the game's size around its feet; an unknown kind a block", () => {
  assert.deepEqual(objectBox(zombie), { min: [10.2, 64, 10.2], max: [10.8, 65.95, 10.8] });
  const odd = objectBox({ ...zombie, id: 'mod:thing' });
  assert.deepEqual(odd.max.map((v, i) => v - odd.min[i]!), [1, 1, 1]);
  assert.deepEqual(objectBox({ ...zombie, key: { block: [1, 2, 3] }, position: [1, 2, 3] }), { min: [1, 2, 3], max: [2, 3, 4] });
});

test('a ray hits the nearest box in front of it', () => {
  assert.equal(rayHits([10.5, 65, 0], [0, 0, 1], objectBox(zombie)), 10.2);
  assert.equal(rayHits([10.5, 65, 20], [0, 0, 1], objectBox(zombie)), null, 'behind');
  assert.equal(rayHits([12, 65, 0], [0, 0, 1], objectBox(zombie)), null, 'beside');
  const far = { ...zombie, key: { uuid: '00000002-0000-0000-0000-000000000002' }, position: [10.5, 64, 15.5] as [number, number, number] };
  assert.equal(entityAt([10.5, 65, 0], [0, 0, 1], [far, zombie])?.entry, zombie);
});

test('changes to one place replace each other, and a new stack makes the slot\'s earlier ones moot', () => {
  let d = withEdit([], { kind: 'name', text: { text: 'A', color: null, bold: false, italic: true } });
  d = withEdit(d, { kind: 'name', text: { text: 'B', color: null, bold: false, italic: true } });
  assert.equal(d.length, 1);
  d = withEdit(d, { kind: 'item_count', slot: 3, count: 5 });
  d = withEdit(d, { kind: 'set_item', slot: 3, id: 'minecraft:stone', count: 1 });
  assert.deepEqual(d.map((e) => e.kind), ['name', 'set_item']);
  d = withEdit(d, { kind: 'item_count', slot: 3, count: 9 });
  assert.deepEqual(d[1], { kind: 'set_item', slot: 3, id: 'minecraft:stone', count: 9 }, 'the new stack takes the count');
  d = withEdit(d, { kind: 'raw_set', path: [], value: '{}' });
  assert.deepEqual(d.map((e) => e.kind), ['raw_set'], 'the whole notation replaces the rest');
});

test('the slots show what the draft makes of them', () => {
  const details = { name: null, nameRich: false, lore: [], loreRich: false, enchantments: [], damage: null, maxDamage: null, unbreakable: false, other: [] };
  const view = { items: [{ slot: 0, id: 'minecraft:dirt', count: 3, extra: [], details }, { slot: 1, id: 'minecraft:sand', count: 1, extra: [], details }] } as unknown as ObjectView;
  const { stacks, changed } = draftSlots(view, [
    { kind: 'remove_item', slot: 0 },
    { kind: 'item_count', slot: 1, count: 7 },
    { kind: 'set_item', slot: 5, id: 'minecraft:diamond', count: 2 },
  ]);
  assert.deepEqual([...stacks.keys()].sort(), [1, 5]);
  assert.equal(stacks.get(1)?.count, 7);
  assert.deepEqual([...changed.entries()].sort(), [[0, 'removed'], [1, 'count'], [5, 'set']]);
});

test('a step is named for the object as it leaves it, at the place it was picked', () => {
  const chest = { key: { block: [18, -1, 48] }, id: 'minecraft:chest', name: null } as unknown as ObjectView;
  assert.equal(editName(chest, [18, -1, 48]), 'Edit chest at 18 -1 48');
  assert.equal(editName(chest, [18, -1, 48], [{ kind: 'name', text: plainLine('Armory') }]), 'Edit chest Armory at 18 -1 48');
  const pig = { key: { uuid: 'x' }, id: 'minecraft:pig', name: plainLine('Porky') } as unknown as ObjectView;
  assert.equal(editName(pig, [-34.78, 78, -57.26], [{ kind: 'health', value: 5 }]), 'Edit pig Porky at -34.8 78 -57.3', 'kept');
  assert.equal(editName(pig, [-34.78, 78, -57.26], [{ kind: 'name', text: plainLine('Bacon') }]), 'Edit pig Bacon at -34.8 78 -57.3', 'renamed');
  assert.equal(editName(pig, [-34.78, 78, -57.26], [{ kind: 'name', text: null }]), 'Edit pig at -34.8 78 -57.3', 'name taken away');
  // Moved: the place it was picked, where the step was taken.
  assert.equal(editName(pig, [-34.78, 78, -57.26], [{ kind: 'position', numbers: [0, 64, 0] }]), 'Edit pig Porky at -34.8 78 -57.3');
});
