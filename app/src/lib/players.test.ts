import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { PlayerInfo } from '../shared/api.ts';
import { forward } from '../view/math.ts';
import { dimensionLabel, viewStartFor, whereLabel } from './players.ts';

const player = (over: Partial<PlayerInfo>): PlayerInfo => ({
  uuid: '7c0b1e5a-2d3f-4a6b-8c9d-0e1f2a3b4c55',
  host: false,
  name: null,
  position: [212.7, 71, -88.2],
  rotation: [0, 0],
  dimension: 'minecraft:overworld',
  file: 'playerdata/7c0b1e5a-2d3f-4a6b-8c9d-0e1f2a3b4c55.dat',
  lastSeen: null,
  ...over,
});

test('dimensions read as names', () => {
  assert.equal(dimensionLabel('minecraft:the_nether'), 'Nether');
  assert.equal(dimensionLabel('mypack:moon'), 'mypack:moon');
  assert.equal(whereLabel(player({})), 'Overworld, 212 71 -89');
  assert.equal(whereLabel(player({ position: null })), 'Overworld');
});

test('the view starts at the eyes, looking where the player looked', () => {
  const close = (a: number[], b: number[]) => a.every((v, i) => Math.abs(v - b[i]!) < 1e-9);
  // The game's yaw 0 looks south (+z), 90 west (-x); pitch 90 looks down.
  const south = viewStartFor(player({ rotation: [0, 0] }))!;
  assert.deepEqual(south.position, [212.7, 72.62, -88.2]);
  assert.ok(close(forward(south.yaw, south.pitch), [0, 0, 1]));
  const west = viewStartFor(player({ rotation: [90, 0] }))!;
  assert.ok(close(forward(west.yaw, west.pitch), [-1, 0, 0]));
  const down = viewStartFor(player({ rotation: [0, 45] }))!;
  assert.ok(forward(down.yaw, down.pitch)[1] < -0.7);
  assert.equal(viewStartFor(player({ dimension: 'minecraft:the_end' }))!.dimension, 'end');
});

test('there is no start without a position or in a dimension the view lacks', () => {
  assert.equal(viewStartFor(player({ position: null })), null);
  assert.equal(viewStartFor(player({ dimension: 'mypack:moon' })), null);
});
