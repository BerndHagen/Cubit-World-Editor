import assert from 'node:assert/strict';
import { test } from 'node:test';

import { grassDepth, MARK_VIEWBOX, markDrawing, markStyleFor, markSvg, sideMaterial } from './mark.ts';

test('the mark sits in the middle of its square view box, with room for the outline', () => {
  const [x, y, w, h] = MARK_VIEWBOX.split(' ').map(Number) as [number, number, number, number];
  assert.equal(w, h);
  const corners = markDrawing('flat').outline.points.split(' ').map((p) => p.split(',').map(Number) as [number, number]);
  const xs = corners.map(([cx]) => cx);
  const ys = corners.map(([, cy]) => cy);
  const pad = markDrawing('flat').outline.strokeWidth / 2;
  assert.ok(Math.min(...xs) - pad >= x && Math.max(...xs) + pad <= x + w);
  assert.ok(Math.min(...ys) - pad >= y && Math.max(...ys) + pad <= y + h);
  assert.ok(Math.abs((Math.min(...xs) + Math.max(...xs)) / 2 - (x + w / 2)) < 0.01, 'centred across');
  assert.ok(Math.abs((Math.min(...ys) + Math.max(...ys)) / 2 - (y + h / 2)) < 0.01, 'centred down');
});

test('one rule for every side: the grass hangs 2 to 5 pixels, dirt below, stone from half way', () => {
  for (let u = 0; u < 200; u++) {
    const d = grassDepth(u);
    assert.ok(d >= 2 && d <= 5, `column ${u}: ${d}`);
    for (let depth = 0; depth < 16; depth++) {
      const m = sideMaterial(u, depth);
      assert.equal(m, depth < d ? 'grass' : depth >= 8 ? 'stone' : 'dirt', `column ${u}, depth ${depth}`);
    }
  }
});

test('every side face, outside and on the cut, shows the same jagged grass edge', () => {
  // In the flat style the grass edge is one colour per face, so its depth can be read off the pixels.
  for (const f of markDrawing('flat').faces.filter((f) => f.kind !== 'top' && f.kind !== 'floor')) {
    const at = new Map<string, string>();
    for (const r of f.runs) for (let u = r.x; u < r.x + r.width; u++) at.set(`${u},${r.y}`, r.fill);
    const columns = [...new Set(f.runs.flatMap((r) => Array.from({ length: r.width }, (_, i) => r.x + i)))];
    const edge = at.get(`${columns[0]},0`);
    // Columns the cut took the upper half of start at the stone, under the cut's floor.
    const fromTop = columns.filter((u) => at.has(`${u},0`));
    assert.ok(fromTop.length >= 8, `${f.kind}: ${fromTop.length} columns reach the top`);
    for (const u of fromTop) {
      let depth = 0;
      while (at.get(`${u},${depth}`) === edge) depth += 1;
      assert.ok(depth >= 2 && depth <= 5, `${f.kind}, column ${u}: grass ${depth} rows deep`);
    }
  }
  // The cut's walls reach from the top to half way, where the stone floor is.
  for (const f of markDrawing('flat').faces.filter((f) => f.kind === 'cutLeft' || f.kind === 'cutRight')) {
    assert.deepEqual([Math.min(...f.runs.map((r) => r.y)), Math.max(...f.runs.map((r) => r.y))], [0, 7], f.kind);
  }
});

test('the flat style keeps to a few colours; the textured one is the same on every draw', () => {
  const flat = new Set(markDrawing('flat').faces.flatMap((f) => f.runs.map((r) => r.fill)));
  assert.ok(flat.size <= 14, `${flat.size} colours`);
  const textured = new Set(markDrawing('textured').faces.flatMap((f) => f.runs.map((r) => r.fill)));
  assert.ok(textured.size > 30, `${textured.size} colours`);
  assert.equal(markSvg('textured'), markSvg('textured'));
  assert.ok(markSvg('flat').length < markSvg('textured').length);
});

test('small sizes take the flat mark, large ones the textured', () => {
  assert.deepEqual([16, 20, 24, 32, 40, 48, 256].map(markStyleFor), ['flat', 'flat', 'flat', 'flat', 'textured', 'textured', 'textured']);
});
