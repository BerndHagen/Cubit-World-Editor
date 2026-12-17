import assert from 'node:assert/strict';
import test from 'node:test';

import { FLY_SPEED, FLY_SPEEDS, keptSpeed, stepSpeed } from './flight.ts';

test('the wheel steps through the speeds offered and stops at their ends', () => {
  assert.equal(stepSpeed(11, 1), 16);
  assert.equal(stepSpeed(11, -1), 8);
  assert.equal(stepSpeed(2, -1), 2);
  assert.equal(stepSpeed(400, 1), 400);
  // A speed between two steps goes to the next one the wheel's way.
  assert.equal(stepSpeed(12, 1), 16);
  assert.equal(stepSpeed(12, -1), 11);
  assert.ok(FLY_SPEEDS.includes(FLY_SPEED as (typeof FLY_SPEEDS)[number]));
});

test('the view starts at 22 blocks a second', () => {
  assert.equal(FLY_SPEED, 22);
});

test('a kept speed is used only if it is one of the list', () => {
  assert.equal(keptSpeed('64'), 64);
  assert.equal(keptSpeed('65'), FLY_SPEED);
  assert.equal(keptSpeed(null), FLY_SPEED);
});
