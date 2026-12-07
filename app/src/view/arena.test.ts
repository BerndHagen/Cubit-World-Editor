import assert from 'node:assert/strict';
import { test } from 'node:test';

import { type Range, RangeAllocator } from './arena.ts';

test('ranges are aligned and fill a page before the next one is made', () => {
  const a = new RangeAllocator(4096, 256);
  const first = a.allocate(100);
  assert.deepEqual(first.range, { page: 0, offset: 0, size: 256 });
  assert.deepEqual(first.created, { page: 0, pageBytes: 4096 });
  const second = a.allocate(300);
  assert.deepEqual(second.range, { page: 0, offset: 256, size: 512 });
  assert.equal(second.created, undefined);
  const big = a.allocate(4096 - 768 + 1);
  assert.equal(big.range.page, 1, 'does not fit the rest of page 0');
  assert.equal(a.pageBytes, 8192);
});

test('a range larger than a page gets a page of its own size', () => {
  const a = new RangeAllocator(4096, 256);
  const huge = a.allocate(10_000);
  assert.deepEqual(huge.created, { page: 0, pageBytes: 10_240 });
  assert.equal(a.free(huge.range), 0, 'and the page goes when it is freed');
  assert.equal(a.pageCount, 0);
});

test('freed ranges merge with their neighbours and empty pages go', () => {
  const a = new RangeAllocator(1024, 256);
  const [r0, r1, r2, r3] = [0, 1, 2, 3].map(() => a.allocate(256).range) as [Range, Range, Range, Range];
  assert.equal(a.free(r1), null);
  assert.equal(a.free(r2), null);
  // r1 and r2 merged: a 512-byte range fits where they were.
  assert.deepEqual(a.allocate(512).range, { page: 0, offset: 256, size: 512 });
  a.free({ page: 0, offset: 256, size: 512 });
  assert.equal(a.free(r0), null);
  assert.equal(a.free(r3), 0, 'the last free empties the page');
  assert.equal(a.pageCount, 0);
});

test('freeing a free range is refused', () => {
  const a = new RangeAllocator(1024, 256);
  const r = a.allocate(256).range;
  a.allocate(256);
  a.free(r);
  assert.throws(() => a.free(r), /already free/);
});

test('random use never hands out overlapping bytes and frees everything', () => {
  const a = new RangeAllocator(64 * 1024, 256);
  let seed = 12345;
  const random = () => {
    seed = (seed * 1103515245 + 12345) >>> 0;
    return seed / 2 ** 32;
  };
  const live: Range[] = [];
  for (let step = 0; step < 20_000; step++) {
    if (live.length > 0 && random() < 0.45) {
      const [r] = live.splice(Math.floor(random() * live.length), 1);
      a.free(r!);
    } else {
      const size = random() < 0.02 ? 70_000 + Math.floor(random() * 50_000) : 1 + Math.floor(random() * 20_000);
      const { range } = a.allocate(size);
      assert.ok(range.size >= size && range.offset % 256 === 0 && range.size % 256 === 0);
      live.push(range);
    }
    if (step % 500 === 0) {
      // No two live ranges of a page overlap.
      const byPage = Map.groupBy(live, (r) => r.page);
      for (const ranges of byPage.values()) {
        const sorted = [...ranges].sort((x, y) => x.offset - y.offset);
        for (let i = 1; i < sorted.length; i++) assert.ok(sorted[i - 1]!.offset + sorted[i - 1]!.size <= sorted[i]!.offset);
      }
    }
  }
  for (const r of live) a.free(r);
  assert.equal(a.pageCount, 0, 'every page is returned');
});
