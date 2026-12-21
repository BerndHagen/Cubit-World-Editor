import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { DataRule, ItemStack, PlayerData, WorldData } from '../shared/api';
import {
  clockOf,
  detailsChange,
  detailsKey,
  detailsWords,
  editKey,
  enchantmentText,
  NO_DETAILS,
  saveOrder,
  facingOf,
  itemIn,
  itemName,
  lookoutFor,
  markerLines,
  MARKER_RISE,
  offDefault,
  playerBlock,
  playerLabel,
  gameModeName,
  playerValue,
  removing,
  ruleGroups,
  slotState,
  stackText,
  settingValue,
  slotName,
  spawnOf,
  ticksText,
  withEdit,
  withoutEdit,
  respawnKey,
  respawnOf,
  respawnWords,
  type Pending,
  type PendingEdit, onlyAroundSpawn, seedVersions } from './worldData.ts';

const rule = (id: string, group: string, value: string, dflt: string | null, name = id): DataRule => ({
  id,
  value: { kind: value === 'true' || value === 'false' ? 'bool' : 'int', value },
  stored: true,
  group,
  name,
  description: '',
  defaultValue: dflt,
  editable: true,
});

const data: WorldData = {
  dataVersion: 4671,
  settings: [{ key: 'game_mode', value: { kind: 'int', value: '1' }, file: 'level.dat', editable: true }],
  rules: [
    rule('minecraft:keep_inventory', 'player', 'false', 'false', 'Keep inventory after death'),
    rule('minecraft:random_tick_speed', 'updates', '5', '3', 'Random tick speed rate'),
    rule('minecraft:mob_griefing', 'mobs', 'true', 'true', 'Allow destructive mob actions'),
    rule('mypack:rule', '', 'true', null),
  ],
  rulesFile: 'level.dat',
  editable: true,
  groups: [
    { key: 'player', name: 'Player' },
    { key: 'mobs', name: 'Mobs' },
    { key: 'updates', name: 'World Updates' },
  ],
};

const edit = (key: string, value: string, from: string): PendingEdit => ({
  target: 'setting',
  key,
  value: { kind: 'int', value },
  from: { kind: 'int', value: from },
  label: key,
  section: 'general',
  where: 'General',
  writtenTo: 'level.dat',
});

test('the clock: tick 0 is six in the morning of day 1', () => {
  assert.deepEqual(clockOf(0), { day: 1, text: '06:00' });
  assert.deepEqual(clockOf(6000), { day: 1, text: '12:00' });
  assert.deepEqual(clockOf(6414), { day: 1, text: '12:24' });
  assert.deepEqual(clockOf(18000), { day: 1, text: '00:00' });
  assert.deepEqual(clockOf(24000 * 3 + 1000), { day: 4, text: '07:00' });
});

test('ticks read as time of play', () => {
  assert.equal(ticksText(800), '40 s');
  assert.equal(ticksText(6414), '5 min 21 s');
  assert.equal(ticksText(18000), '15 min');
  assert.equal(ticksText(125916), '1 h 45 min');
  assert.equal(ticksText(72000), '1 h');
});

test('a yaw faces as the game counts', () => {
  assert.equal(facingOf(0), 'south');
  assert.equal(facingOf(93), 'west');
  assert.equal(facingOf(-90), 'east');
  assert.equal(facingOf(180), 'north');
});

test('an edit back to what the world has leaves the list', () => {
  let pending = withEdit({}, edit('game_mode', '0', '1'));
  assert.equal(settingValue(data, pending, 'game_mode')?.value, '0');
  pending = withEdit(pending, edit('game_mode', '1', '1'));
  assert.deepEqual(pending, {});
  assert.equal(settingValue(data, pending, 'game_mode')?.value, '1');
  assert.deepEqual(withoutEdit(withEdit({}, edit('game_mode', '2', '1')), edit('game_mode', '2', '1')), {});
});

test('rules come in the game groups, in its order, filtered and changed only', () => {
  const groups = ruleGroups(data, {}, '', false);
  assert.deepEqual(groups.map((g) => g.name), ['Player', 'Mobs', 'World Updates', 'Other']);
  assert.deepEqual(ruleGroups(data, {}, 'tick', false).map((g) => g.rules.map((r) => r.id)), [['minecraft:random_tick_speed']]);
  // Changed from default: random tick speed is 5, its default 3.
  assert.deepEqual(ruleGroups(data, {}, '', true).flatMap((g) => g.rules.map((r) => r.id)), ['minecraft:random_tick_speed']);
  assert.equal(offDefault(data.rules[0]!, { kind: 'bool', value: 'true' }), true);
  assert.equal(offDefault(data.rules[3]!, { kind: 'bool', value: 'false' }), false, 'a rule with no default is never off it');
});

test('a marker outlines its block and rises above it', () => {
  const lines = markerLines([-96, 42, -64]);
  assert.equal(lines.length, 26, 'twelve edges and the rising line, as pairs');
  assert.deepEqual(lines.slice(-2), [[-95.5, 43, -63.5], [-95.5, 43 + MARKER_RISE, -63.5]]);
  assert.ok(lines.slice(0, 24).every(([x, y, z]) => x >= -96 && x <= -95 && y >= 42 && y <= 43 && z >= -64 && z <= -63));
});

test('the spawn: its block and dimension, with the edits waiting', () => {
  const s = (k: string, v: string, kind: 'int' | 'text' = 'int') => ({ key: k, value: { kind, value: v }, file: 'level.dat', editable: true });
  const d: WorldData = { ...data, settings: [s('spawn_x', '-96'), s('spawn_y', '42'), s('spawn_z', '-64')] };
  assert.deepEqual(spawnOf(d), { block: [-96, 42, -64], dimension: 'overworld' });
  assert.deepEqual(spawnOf(d, withEdit({}, { ...edit('spawn_y', '70', '42') })), { block: [-96, 70, -64], dimension: 'overworld' });
  const nether: WorldData = { ...d, settings: [...d.settings, s('spawn_dimension', 'minecraft:the_nether', 'text')] };
  assert.equal(spawnOf(nether)?.dimension, 'nether');
  assert.equal(spawnOf(data), null, 'a world without spawn values has none');
});

test('the lookout stands north and above, looking south and down at the block', () => {
  const at = lookoutFor([0, 64, 0]);
  const target = [0.5, 64.5, 0.5];
  const d = target.map((t, i) => t - at.position[i]!);
  // The view: yaw 0 looks north (-z), so yaw pi looks south (+z); pitch up is positive.
  const f = [-Math.sin(at.yaw) * Math.cos(at.pitch), Math.sin(at.pitch), -Math.cos(at.yaw) * Math.cos(at.pitch)];
  const len = Math.hypot(...d);
  d.forEach((v, i) => assert.ok(Math.abs(v / len - f[i]!) < 1e-9, `looks at the block (${i})`));
});

const player: PlayerData = {
  file: 'playerdata/7c0b1e5a-2d3f-4a6b-8c9d-0e1f2a3b4c55.dat',
  values: [
    { key: 'pos_x', value: { kind: 'float', value: '-41.12' }, editable: true },
    { key: 'pos_y', value: { kind: 'float', value: '53.84' }, editable: true },
    { key: 'pos_z', value: { kind: 'float', value: '-72.65' }, editable: true },
    { key: 'dimension', value: { kind: 'text', value: 'minecraft:the_nether' }, editable: false },
    { key: 'health', value: { kind: 'float', value: '20' }, editable: true },
  ],
  items: [{ container: 'inventory', slot: '4', id: 'minecraft:iron_nautilus_armor', count: 1, extra: [], details: NO_DETAILS }],
  equipmentCompound: true,
  respawn: { pos: [10, 70, -20], dimension: 'minecraft:overworld', yaw: 90, pitch: 0, forced: true },
  editable: true,
};

test("a player's edits are their own: another player's same value or slot is apart", () => {
  const other = 'playerdata/00000000-0000-0000-0000-000000000001.dat';
  const health = (file: string, v: string): PendingEdit => ({
    target: 'player', key: 'health', file, value: { kind: 'float', value: v }, from: { kind: 'float', value: '20' }, label: 'Health', section: `player:${file}`, where: 'P', writtenTo: file,
  });
  let pending = withEdit(withEdit({}, health(player.file, '7')), health(other, '3'));
  assert.equal(Object.keys(pending).length, 2);
  assert.equal(playerValue(player, pending, 'health')?.value, '7');
  const take = (file: string): PendingEdit => ({
    target: 'remove_item', key: '4', container: 'inventory', file, value: { kind: 'text', value: '' }, from: { kind: 'text', value: 'minecraft:iron_nautilus_armor' }, label: 'x', section: `player:${file}`, where: 'P', writtenTo: file,
  });
  pending = withEdit(pending, take(player.file));
  assert.equal(removing(pending, player.file, 'inventory', '4'), true);
  assert.equal(removing(pending, other, 'inventory', '4'), false);
  assert.equal(removing(pending, player.file, 'ender_chest', '4'), false, 'the ender chest is a container of its own');
  pending = withoutEdit(pending, take(player.file));
  assert.equal(removing(pending, player.file, 'inventory', '4'), false);
  // Putting an item in the same slot replaces taking it out: one change per slot.
  pending = withEdit(pending, take(player.file));
  const put: PendingEdit = {
    target: 'set_item', key: '4', container: 'inventory', file: player.file, count: 16,
    value: { kind: 'text', value: 'minecraft:ender_pearl' }, from: { kind: 'text', value: 'minecraft:iron_nautilus_armor 1' }, label: 'x', section: '', where: '', writtenTo: '',
  };
  pending = withEdit(pending, put);
  assert.equal(removing(pending, player.file, 'inventory', '4'), false);
  assert.deepEqual(slotState(player, pending, 'inventory', '4').stack, { container: 'inventory', slot: '4', id: 'minecraft:ender_pearl', count: 16, extra: [], details: NO_DETAILS });
  assert.equal(slotState(player, pending, 'inventory', '4').change, 'set');
  const count: PendingEdit = { ...put, target: 'item_count', count: 1, value: { kind: 'int', value: '1' }, from: { kind: 'int', value: '1' } };
  // A count back to what the world has is no change: the slot is as it was.
  pending = withEdit(pending, count);
  assert.equal(slotState(player, pending, 'inventory', '4').change, null);
  assert.equal(stackText('minecraft:ender_pearl', 16), '16 Ender Pearl');
  // A setting's key stays as it was, so the settings' lookups still find their edits.
  assert.equal(editKey('setting', 'game_mode'), 'setting:game_mode');
});

test('a player stands in the block under their feet, in their dimension, with the edits waiting', () => {
  assert.deepEqual(playerBlock(player, {}), { block: [-42, 53, -73], dimension: 'nether' });
  const moved: PendingEdit = { target: 'player', key: 'pos_y', file: player.file, value: { kind: 'float', value: '80.5' }, from: { kind: 'float', value: '53.84' }, label: 'Y', section: '', where: '', writtenTo: '' };
  assert.deepEqual(playerBlock(player, withEdit({}, moved))?.block, [-42, 80, -73]);
  assert.equal(itemIn(player, 'inventory', '4')?.id, 'minecraft:iron_nautilus_armor');
  assert.equal(itemIn(player, 'inventory', '5'), null);
});

test('slots and items read as the game names them', () => {
  assert.equal(itemName('minecraft:iron_nautilus_armor'), 'Iron Nautilus Armor');
  assert.equal(slotName('inventory', '4'), 'Hotbar slot 5');
  assert.equal(slotName('inventory', '9'), 'Inventory slot 1');
  assert.equal(slotName('inventory', 'offhand'), 'Off hand');
  assert.equal(slotName('ender_chest', '0'), 'Ender chest slot 1');
  assert.equal(playerLabel({ name: null, host: true, uuid: 'x' }), 'Host player');
  assert.equal(playerLabel({ name: null, host: false, uuid: '7c0b1e5a-2d3f-4a6b-8c9d-0e1f2a3b4c55' }), '7c0b1e5a...');
  // A Bedrock server's player: the world keeps no name, so the start of their record's id.
  assert.equal(playerLabel({ name: null, host: false, uuid: null, file: 'player_server_c2a088c0-3375-4e75-ab1d-4f6bec26491d' }), 'Player c2a088c0');
  assert.equal(playerLabel({ name: null, host: true, uuid: null, file: '~local_player' }), 'Host player');
});

test("a stack's extra data changes as one change per slot, only what differs", () => {
  const sword: ItemStack = {
    container: 'inventory', slot: '2', id: 'minecraft:diamond_sword', count: 1, extra: ['minecraft:enchantments'],
    details: { ...NO_DETAILS, enchantments: [{ id: 'minecraft:sharpness', level: 2 }], other: ['minecraft:repair_cost'] },
  };
  const p: PlayerData = { ...player, items: [...player.items, sword] };
  const named = { ...sword.details, name: { text: 'Blade', color: 'gold', bold: true, italic: false } };
  assert.deepEqual(detailsChange(sword.details, named), { name: named.name });
  assert.equal(detailsChange(sword.details, { ...sword.details }), null, 'nothing differs');
  assert.deepEqual(detailsChange(sword.details, { ...sword.details, name: { text: '', color: null, bold: false, italic: true } }), null, 'an empty name is no name');
  assert.deepEqual(detailsChange({ ...sword.details, damage: null }, { ...sword.details, damage: 0 }), null, 'unworn either way');
  const change = detailsChange(sword.details, { ...named, enchantments: [], damage: 100 })!;
  const edit: PendingEdit = {
    target: 'item_details', key: '2', container: 'inventory', file: p.file, details: change,
    value: { kind: 'text', value: JSON.stringify(change) }, from: { kind: 'text', value: '' }, label: 'x', section: '', where: '', writtenTo: '',
  };
  const pending: Pending = { [detailsKey(p.file, 'inventory', '2')]: edit };
  const state = slotState(p, pending, 'inventory', '2');
  assert.equal(state.detailsChanged, true);
  assert.equal(state.change, null, 'the item and count stay');
  assert.equal(state.stack?.details.name?.text, 'Blade');
  assert.deepEqual(state.stack?.details.enchantments, []);
  assert.deepEqual(state.stack?.details.other, ['minecraft:repair_cost'], 'the rest is kept');
  assert.equal(detailsWords(change), 'named "Blade"; enchantments taken away; damage 100');
  const names = new Map([['minecraft:sharpness', { name: 'Sharpness', maxLevel: 5 }], ['minecraft:mending', { name: 'Mending', maxLevel: 1 }]]);
  assert.equal(enchantmentText('minecraft:sharpness', 5, names), 'Sharpness V');
  assert.equal(enchantmentText('minecraft:sharpness', 20, names), 'Sharpness 20');
  assert.equal(enchantmentText('minecraft:mending', 1, names), 'Mending');
  // A stack put in by a change waiting starts with no extra data; the details change applies to it.
  const { details: _, ...rest } = edit;
  const put: PendingEdit = { ...rest, target: 'set_item', value: { kind: 'text', value: 'minecraft:iron_sword' }, count: 1 };
  const both = withEdit(pending, put);
  assert.equal(slotState(p, both, 'inventory', '2').detailsBase?.enchantments.length, 0);
  // Saved after the item change it may follow, whatever order they were made in.
  assert.deepEqual(saveOrder([edit, put]).map((e) => e.target), ['set_item', 'item_details']);
});

test('a respawn point waits as one change per player, cleared to the world spawn', () => {
  assert.equal(respawnOf(player, {}), player.respawn);
  const moved = { ...player.respawn!, pos: [1, 64, 2] as [number, number, number], dimension: 'minecraft:the_nether', forced: false };
  const edit: PendingEdit = {
    target: 'respawn', key: 'respawn', file: player.file, respawn: moved,
    value: { kind: 'text', value: JSON.stringify(moved) }, from: { kind: 'text', value: JSON.stringify(player.respawn) }, label: 'x', section: '', where: '', writtenTo: '',
  };
  let pending = withEdit({}, edit);
  assert.deepEqual(respawnOf(player, pending), moved);
  assert.equal(respawnWords(moved), '1 64 2, The Nether, facing west, with a bed or anchor');
  pending = withEdit(pending, { ...edit, respawn: null, value: { kind: 'text', value: 'null' } });
  assert.equal(Object.keys(pending).length, 1, 'one change per player');
  assert.equal(respawnOf(player, pending), null);
  assert.equal(respawnWords(null), 'the world spawn');
  // Back to what the player has: no change.
  pending = withEdit(pending, { ...edit, respawn: player.respawn, value: edit.from });
  assert.equal(pending[respawnKey(player.file)], undefined);
});

test("game modes are named, Bedrock's world default and spectator among them", () => {
  assert.equal(gameModeName(0), 'Survival');
  assert.equal(gameModeName(3), 'Spectator');
  assert.equal(gameModeName(5), "The world's default");
  assert.equal(gameModeName(6), 'Spectator');
  assert.equal(gameModeName(9), '9');
});

test('land from the seed is made by the world\'s own version, or for old worlds one before it', () => {
  const java = { edition: 'java' as const };
  assert.deepEqual(seedVersions({ ...java, dataVersion: 5023, version: '26.3' }), ['26.3']);
  assert.deepEqual(seedVersions({ ...java, dataVersion: 512, version: '1.10.2', era: '1.10' }).slice(0, 3), ['1.10.2', '1.9.4', '1.8.9']);
  assert.deepEqual(seedVersions({ ...java, dataVersion: 169, version: '1.9', era: '1.9' })[0], '1.9');
  assert.deepEqual(seedVersions({ ...java, dataVersion: 0, version: '1.8 or older', era: '1.4' }), ['1.4.7', '1.3.2', '1.2.5']);
  assert.deepEqual(seedVersions({ ...java, dataVersion: 0, version: '1.8 or older' }), [], 'before 1.2');
  assert.deepEqual(['1.2.5', '1.13.2', '1.14', '1.21.4', '26.3'].map(onlyAroundSpawn), [true, true, false, false, false]);
});
