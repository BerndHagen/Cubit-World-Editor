import assert from 'node:assert/strict';
import { test } from 'node:test';

import { grassDepth, MARK_VIEWBOX, markDrawing, markSvg, sideMaterial, tracePixels } from './mark.ts';

const points = (text: string) => text.split(' ').map((p) => p.split(',').map(Number) as [number, number]);

/** Whether (x, y) is inside the convex polygon, or on its edge within `slack`. */
function inside(poly: [number, number][], [x, y]: [number, number], slack = 0.01): boolean {
  let sign = 0;
  for (let i = 0; i < poly.length; i++) {
    const [ax, ay] = poly[i]!;
    const [bx, by] = poly[(i + 1) % poly.length]!;
    const cross = ((bx - ax) * (y - ay) - (by - ay) * (x - ax)) / Math.hypot(bx - ax, by - ay);
    if (Math.abs(cross) <= slack) continue;
    if (sign === 0) sign = Math.sign(cross);
    else if (Math.sign(cross) !== sign) return false;
  }
  return true;
}

test('the mark sits in the middle of its square view box, with room round it', () => {
  const [x, y, w, h] = MARK_VIEWBOX.split(' ').map(Number) as [number, number, number, number];
  assert.equal(w, h);
  const hull = points(markDrawing().hull);
  const xs = hull.map(([cx]) => cx);
  const ys = hull.map(([, cy]) => cy);
  assert.ok(Math.min(...xs) > x && Math.max(...xs) < x + w);
  assert.ok(Math.min(...ys) > y && Math.max(...ys) < y + h);
  assert.ok(Math.abs((Math.min(...xs) + Math.max(...xs)) / 2 - (x + w / 2)) < 0.01, 'centred across');
  assert.ok(Math.abs((Math.min(...ys) + Math.max(...ys)) / 2 - (y + h / 2)) < 0.01, 'centred down');
});

test('nothing is drawn past the block: every pixel and the underlay inside its silhouette', () => {
  const d = markDrawing();
  const hull = points(d.hull);
  for (const f of d.faces) {
    const [a, b, c, dd, e, g] = f.matrix;
    const at = (u: number, v: number): [number, number] => [a * u + c * v + e, b * u + dd * v + g];
    for (const r of f.runs) {
      for (const corner of [at(r.x, r.y), at(r.x + r.width, r.y), at(r.x, r.y + 1), at(r.x + r.width, r.y + 1)]) {
        assert.ok(inside(hull, corner), `${f.kind} run at ${r.x},${r.y}: ${corner} is outside the block`);
      }
    }
  }
  for (const u of d.underlay) for (const p of points(u.points)) assert.ok(inside(hull, p), `underlay ${p}`);
  for (const p of [...points(d.selection.floor), ...d.selection.edges.flat()]) assert.ok(inside(hull, p), `selection ${p}`);
  // The block has no outline: the only strokes are the selection box's edges.
  const svg = markSvg();
  const box = svg.slice(svg.lastIndexOf('<g stroke='));
  assert.ok(!/stroke/.test(svg.slice(0, svg.lastIndexOf('<g stroke='))), 'no outline on the block');
  assert.equal((box.match(/<line /g) ?? []).length, 9, 'the selection box: its nine edges in the air');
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
  // The grass edge is one colour per face, so its depth can be read off the pixels.
  for (const f of markDrawing().faces.filter((f) => f.kind !== 'top' && f.kind !== 'floor')) {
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
  for (const f of markDrawing().faces.filter((f) => f.kind === 'cutLeft' || f.kind === 'cutRight')) {
    assert.deepEqual([Math.min(...f.runs.map((r) => r.y)), Math.max(...f.runs.map((r) => r.y))], [0, 7], f.kind);
  }
});

test('a few colours, each one path per face, the same on every draw', () => {
  const colours = new Set(markDrawing().faces.flatMap((f) => f.runs.map((r) => r.fill)));
  assert.ok(colours.size <= 14, `${colours.size} colours`);
  const svg = markSvg();
  assert.equal(svg, markSvg());
  const paths = (svg.match(/<path /g) ?? []).length;
  const perFace = markDrawing().faces.reduce((n, f) => n + new Set(f.runs.map((r) => r.fill)).size, 0);
  assert.equal(paths, perFace);
});

test('pixels are traced round as one outline: no side between two pixels of a set', () => {
  // An L of three pixels and a ring of eight round a hole.
  assert.equal(tracePixels([{ x: 0, y: 0, width: 2, fill: 'a' }, { x: 0, y: 1, width: 1, fill: 'a' }]), 'M0 0L2 0L2 1L1 1L1 2L0 2Z');
  const ring = tracePixels([
    { x: 0, y: 0, width: 3, fill: 'a' },
    { x: 0, y: 1, width: 1, fill: 'a' },
    { x: 2, y: 1, width: 1, fill: 'a' },
    { x: 0, y: 2, width: 3, fill: 'a' },
  ]);
  assert.equal(ring.match(/M/g)?.length, 2, `the outside and the hole: ${ring}`);
  assert.ok(ring.includes('M0 0L3 0L3 3L0 3Z'), ring);
  assert.ok(ring.includes('M1 1L1 2L2 2L2 1Z'), `the hole the other way round: ${ring}`);
});
