import assert from 'node:assert/strict';
import { test } from 'node:test';

import {
  addBookmark,
  chunkOf,
  duration,
  facing,
  gridLines,
  loadBookmarks,
  nextName,
  parseGoTo,
  regionFile,
  removeBookmark,
  renameBookmark,
  saveBookmarks,
  spawnPlace,
  standingAt,
} from './places.ts';

const memory = () => {
  const m = new Map<string, string>();
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v) };
};
const here = { dimension: 'nether' as const, position: [10.123, 70.5, -3] as [number, number, number], yaw: 1, pitch: -0.2 };

test('bookmarks are kept per world, named, renamed and removed', () => {
  const s = memory();
  let list = addBookmark([], here, 'a');
  assert.equal(list[0]!.name, 'Place 1');
  assert.deepEqual(list[0]!.position, [10.12, 70.5, -3], 'rounded to a hundredth');
  list = addBookmark(list, here, 'b', '  Fortress  ');
  assert.equal(list[1]!.name, 'Fortress');
  list = renameBookmark(list, 'a', 'Gate');
  assert.equal(nextName(list), 'Place 3');
  assert.equal(renameBookmark(list, 'a', '   ')[0]!.name, 'Gate', 'an empty name keeps the old one');
  saveBookmarks(s, 'C:/saves/W', list);
  assert.deepEqual(loadBookmarks(s, 'C:/saves/W'), list);
  assert.deepEqual(loadBookmarks(s, 'C:/saves/Other'), [], 'another world has its own');
  assert.deepEqual(removeBookmark(list, 'a').map((b) => b.id), ['b']);
  s.setItem('cubit.bookmarks:C:/saves/W', JSON.stringify([{ id: 'x', name: 'Bad', dimension: 'moon', position: [0, 0, 0], yaw: 0, pitch: 0 }, list[1]]));
  assert.deepEqual(loadBookmarks(s, 'C:/saves/W').map((b) => b.id), ['b'], 'what does not read as a bookmark is left out');
  s.setItem('cubit.bookmarks:C:/saves/W', '{not json');
  assert.deepEqual(loadBookmarks(s, 'C:/saves/W'), []);
});

test('facing, chunks, region files and durations', () => {
  assert.equal(facing(0), 'north');
  assert.equal(facing(Math.PI / 2), 'west');
  assert.equal(facing(-Math.PI / 2), 'east');
  assert.equal(facing(Math.PI), 'south');
  assert.equal(facing(7 * Math.PI / 4 + 0.1), 'north-east');
  assert.deepEqual(chunkOf(-1, 31), [-1, 1]);
  assert.equal(regionFile(-1, 511), 'r.-1.0.mca');
  assert.equal(regionFile(512, -513), 'r.1.-2.mca');
  assert.equal(duration(900), '45 s');
  assert.equal(duration(20 * 60 * 12), '12 min');
  assert.equal(duration(20 * 60 * (3 * 60 + 4)), '3 h 4 min');
  assert.equal(duration(20 * 3600 * 51), '2 days 3 h');
  assert.equal(duration(20 * 3600 * 24), '1 day');
});

test('going to coordinates, with or without a height', () => {
  assert.deepEqual(parseGoTo('120', '', '-48'), { x: 120, y: null, z: -48 });
  assert.deepEqual(parseGoTo(' 1.5', '70', '2'), { x: 1.5, y: 70, z: 2 });
  assert.ok('problem' in parseGoTo('abc', '', '1'));
  assert.ok('problem' in parseGoTo('1', 'high', '1'));
  assert.ok('problem' in parseGoTo('40000000', '', '1'));
  assert.deepEqual(standingAt(120, -48, 63, null, 100), [120.5, 63 + 1 + 1.62, -47.5], 'on the ground, at the column centre');
  assert.deepEqual(standingAt(1.5, 2, null, 70, 100), [1.5, 70, 2.5]);
  assert.deepEqual(standingAt(0, 0, null, null, 100), [0.5, 100, 0.5], 'ground not known: the height stays');
  assert.deepEqual(spawnPlace([8, 64, -4]), { dimension: 'overworld', position: [8.5, 64 + 1.62, -3.5], yaw: Math.PI, pitch: 0 });
});

test('the chunk grid: corners, region borders apart, the own chunk ringed at each section', () => {
  const g = gridLines(31, 0, 1, -64, 320);
  // Corners from chunk 30 to 33 (x 480 to 528) and -1 to 2: 16 uprights.
  assert.equal((g.chunks.length + g.regions.length) / 2, 16);
  assert.ok(g.regions.every((p) => p[0] % 512 === 0 || p[2] % 512 === 0));
  assert.ok(g.regions.some((p) => p[0] === 512), 'x 512 is a region border');
  assert.equal(g.sections.length / 8, 25, 'every 16 blocks from -64 to 320');
});
