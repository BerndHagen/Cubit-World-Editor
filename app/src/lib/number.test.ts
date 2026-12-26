import assert from 'node:assert/strict';
import { test } from 'node:test';

import { pointIn, stepNotation, stepText } from './number.ts';

const key = (k: string, mods: Partial<{ shiftKey: boolean; ctrlKey: boolean; altKey: boolean }> = {}) => ({ key: k, shiftKey: false, ctrlKey: false, altKey: false, metaKey: false, ...mods });

test('arrow keys step by one, Shift and the page keys by ten, within the range', () => {
  assert.equal(stepText('5', key('ArrowUp')), '6');
  assert.equal(stepText('-1', key('ArrowUp')), '0');
  assert.equal(stepText('5', key('ArrowDown', { shiftKey: true })), '-5');
  assert.equal(stepText('5', key('PageUp')), '15');
  assert.equal(stepText('5', key('ArrowUp', { shiftKey: true }), { max: 9 }), '9');
  assert.equal(stepText('1', key('ArrowDown'), { min: 1 }), '1');
  assert.equal(stepText('5', key('ArrowLeft')), null);
  assert.equal(stepText('5', key('ArrowUp', { altKey: true })), null);
});

test('a fraction is kept, and Ctrl steps by a tenth where there are places for it', () => {
  assert.equal(stepText('12.37', key('ArrowUp'), { decimals: 2 }), '13.37');
  assert.equal(stepText('0.2', key('ArrowUp', { ctrlKey: true }), { decimals: 1 }), '0.3');
  assert.equal(stepText('2', key('ArrowUp', { ctrlKey: true }), { decimals: 1, fine: 0.5 }), '2.5');
  assert.equal(stepText('2', key('ArrowUp', { ctrlKey: true })), null);
});

test('an empty field starts from where it is told, and words are left alone', () => {
  assert.equal(stepText('', key('ArrowUp'), { from: 64 }), '65');
  assert.equal(stepText('abc', key('ArrowUp')), null);
});

test("numbers in the game's notation keep their kind and its range", () => {
  assert.equal(stepNotation('12b', key('ArrowUp')), '13b');
  assert.equal(stepNotation('127b', key('ArrowUp')), '127b');
  assert.equal(stepNotation('-128b', key('ArrowDown')), '-128b');
  assert.equal(stepNotation('9007199254740993L', key('ArrowUp')), '9007199254740994L');
  assert.equal(stepNotation('1.5f', key('ArrowUp')), '2.5f');
  assert.equal(stepNotation('1.5f', key('ArrowUp', { ctrlKey: true })), '1.6f');
  assert.equal(stepNotation('20f', key('ArrowDown')), '19f');
  assert.equal(stepNotation('"text"', key('ArrowUp')), null);
  assert.equal(stepNotation('{a: 1b}', key('ArrowUp')), null);
});

test('three coordinates are read however they were copied', () => {
  assert.deepEqual(pointIn('12 64 -30'), [12, 64, -30]);
  assert.deepEqual(pointIn(' 12, 64.5, -30\n'), [12, 64.5, -30]);
  assert.deepEqual(pointIn('X: 12 Y: 64 Z: -30'), [12, 64, -30]);
  assert.deepEqual(pointIn('[12; 64; -30]'), [12, 64, -30]);
  // F3+C in the game.
  assert.deepEqual(pointIn('/execute in minecraft:overworld run tp @s 123.45 64.00 -20.50 90.00 0.00'), [123.45, 64, -20.5]);
  assert.equal(pointIn('12'), null);
  assert.equal(pointIn('12 64'), null);
  assert.equal(pointIn('1 2 3 4'), null);
});
