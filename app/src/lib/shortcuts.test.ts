import assert from 'node:assert/strict';
import test from 'node:test';

import { LIBRARY_SHORTCUTS, VIEW_SHORTCUTS, balanceColumns, keyTokens } from './shortcuts.ts';

const show = (keys: string) => keyTokens(keys).map((t) => (t.kind === 'key' ? `[${t.text}]` : t.text)).join(' ');

test('chords are keycaps joined by +, alternatives by / or or', () => {
  assert.equal(show('Shift+F'), '[Shift] + [F]');
  assert.equal(show('Ctrl+Shift+S'), '[Ctrl] + [Shift] + [S]');
  assert.equal(show('Ctrl+Y or Ctrl+Shift+Z'), '[Ctrl] + [Y] or [Ctrl] + [Shift] + [Z]');
  assert.equal(show('E / Q'), '[E] / [Q]');
  assert.equal(show('[ / ]'), '[[] / []]');
  assert.equal(show('Arrow keys, Home, End'), '[Arrow] keys , [Home] , [End]');
});

test('mouse actions and qualifiers are words, not keys', () => {
  assert.equal(show('Click the view'), 'Click the view');
  assert.equal(show('Right click or menu key'), 'Right click or [Menu]');
  assert.equal(show('Enter or double click'), '[Enter] or double click');
  assert.equal(show('Ctrl held'), '[Ctrl] held');
  assert.equal(show('1 to 9'), '[1] to [9]');
  assert.equal(show('W A S D'), '[W] [A] [S] [D]');
});

test('every listed shortcut has a key or a mouse action, and no empty piece', () => {
  for (const s of [...VIEW_SHORTCUTS, ...LIBRARY_SHORTCUTS].flatMap((g) => g.shortcuts)) {
    const tokens = keyTokens(s.keys);
    assert.ok(tokens.some((t) => t.kind === 'key' || t.kind === 'text'), s.keys);
    assert.ok(tokens.every((t) => t.text.length > 0), s.keys);
  }
});

test('columns keep the groups in order and make the tallest as short as can be', () => {
  // The 3D view's list: 12, 15, 18, 13 and 5 rows, each heading worth two.
  assert.deepEqual(balanceColumns([14, 17, 20, 15, 7], 3), [0, 2, 3]);
  assert.deepEqual(balanceColumns([14, 17, 20, 15, 7], 1), [0]);
  assert.deepEqual(balanceColumns([5, 5], 3), [0, 1]);
  assert.deepEqual(balanceColumns([10, 1, 1, 10], 2), [0, 2]);
});
