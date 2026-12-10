import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { RawNode } from '../shared/api';
import { nodeAt, rawKey, rowsOf, snbtKey, toSnbt } from './rawData.ts';
import { withEdit, type PendingEdit } from './worldData.ts';

const leaf = (name: string, kind: string, value: string): RawNode => ({ name, kind, value, len: 0, children: [], known: null });
const list = (name: string, items: RawNode[]): RawNode => ({ name, kind: 'List', value: null, len: items.length, children: items, known: null });
const root: RawNode = {
  name: '', kind: 'Compound', value: null, len: 1, known: null,
  children: [{ name: 'Data', kind: 'Compound', value: null, len: 3, known: null, children: [leaf('WasModded', 'Byte', '1b'), list('Brands', [leaf('0', 'Text', '"a"'), leaf('1', 'Text', '"b"')]), leaf('a key', 'Int', '3')] }],
};
const file = 'level.dat';
const base = { file, section: 'raw', where: 'Raw data', writtenTo: file, label: 'x' };

test("raw rows keep the file's places: taken out stays, struck through; new ones come after", () => {
  assert.equal(nodeAt(root, ['Data', 'Brands', '1'])?.value, '"b"');
  assert.equal(nodeAt(root, ['Data', 'Nope']), null);
  const set: PendingEdit = { ...base, target: 'raw_set', key: JSON.stringify(['Data', 'WasModded']), path: ['Data', 'WasModded'], value: { kind: 'text', value: '0b' }, from: { kind: 'text', value: '1b' }, rawKind: 'Byte' };
  const remove: PendingEdit = { ...base, target: 'raw_remove', key: JSON.stringify(['Data', 'Brands', '0']), path: ['Data', 'Brands', '0'], value: { kind: 'text', value: '' }, from: { kind: 'text', value: '"a"' } };
  const append: PendingEdit = { ...base, target: 'raw_add', key: JSON.stringify(['Data', 'Brands', '#1']), path: ['Data', 'Brands'], value: { kind: 'text', value: '"c"' }, from: { kind: 'text', value: '' }, rawKind: 'Text' };
  let pending = withEdit(withEdit(withEdit({}, set), remove), append);
  const data = rowsOf(file, root, ['Data'], pending);
  assert.deepEqual(data.map((r) => [r.name, r.state, r.value]), [['WasModded', 'set', '0b'], ['Brands', 'same', null], ['a key', 'same', '3']]);
  assert.equal(data[0]!.was, '1b');
  const brands = rowsOf(file, root, ['Data', 'Brands'], pending);
  assert.deepEqual(brands.map((r) => [r.name, r.state]), [['0', 'removed'], ['1', 'same'], ['2', 'added']], 'the removed item keeps its index; the new one comes at the end');
  // Setting a tag and then taking it out are one change: the last one made.
  pending = withEdit(pending, { ...remove, key: set.key, path: ['Data', 'WasModded'], from: { kind: 'text', value: '1b' } });
  assert.equal(rowsOf(file, root, ['Data'], pending)[0]!.state, 'removed');
  assert.equal(Object.keys(pending).filter((k) => k === rawKey(file, ['Data', 'WasModded'])).length, 1);
  // A value set back to the file's is no change.
  pending = withEdit(pending, { ...set, value: { kind: 'text', value: '1b' } });
  assert.equal(rowsOf(file, root, ['Data'], pending)[0]!.state, 'same');
});

test("the notation of a subtree is the game's, keys quoted where they must be", () => {
  assert.equal(snbtKey('WasModded'), 'WasModded');
  assert.equal(snbtKey('a key'), '"a key"');
  assert.equal(toSnbt(nodeAt(root, ['Data'])!), '{\n  WasModded: 1b,\n  Brands: [\n    "a",\n    "b"\n  ],\n  "a key": 3\n}');
  assert.equal(toSnbt({ name: 'm', kind: 'Byte array', value: null, len: 16384, children: [], known: null }), '[B; ... 16384 items]');
});
