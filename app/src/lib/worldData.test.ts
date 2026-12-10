import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { DataRule, WorldData } from '../shared/api';
import { clockOf, facingOf, lookoutFor, markerLines, spawnOf, MARKER_RISE, offDefault, ruleGroups, settingValue, ticksText, withEdit, withoutEdit, type PendingEdit } from './worldData.ts';

const rule = (id: string, group: string, value: string, dflt: string | null, name = id): DataRule => ({
  id,
  value: { kind: value === 'true' || value === 'false' ? 'bool' : 'int', value },
  stored: true,
  group,
  name,
  description: '',
  defaultValue: dflt,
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
  file: 'level.dat',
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
  assert.deepEqual(withoutEdit(withEdit({}, edit('game_mode', '2', '1')), 'setting', 'game_mode'), {});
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
