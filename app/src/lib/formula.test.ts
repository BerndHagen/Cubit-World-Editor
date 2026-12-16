import assert from 'node:assert/strict';
import { test } from 'node:test';

import { deformOperation, formulaRegion, generateOperation, revolveLines, revolveOperation } from './formula.ts';

const region = { kind: 'box' as const, from: [0, 60, 0] as [number, number, number], to: [10, 70, 10] as [number, number, number] };
const box = { min: region.from, max: region.to };

test('a formula takes its part of the selection, and names itself briefly', () => {
  const f = { action: 'generate' as const, text: ' x^2 +\n z^2 < 1 ', origin: 'scaled' as const, hollow: true };
  const op = generateOperation('overworld', box, region, f, [{ block: 'minecraft:stone', weight: '1' }]);
  assert.equal(op.name, 'Generate stone, hollow, where x^2 + z^2 < 1');
  assert.deepEqual(op.region, { kind: 'formula', parts: [region], expression: 'x^2 +\n z^2 < 1', origin: 'scaled', hollow: true });
  const long = deformOperation('overworld', region, { ...f, text: 'x += 1; '.repeat(30) });
  assert.ok(long.name.length <= 91 && long.name.endsWith('...'));
  assert.equal(long.expression?.length, 239, 'the expression itself is whole');
  assert.equal(formulaRegion(region, 'y<0', 'world', false).kind, 'formula');
});

test('copies stand turned around the middle of the axis block', () => {
  assert.equal(revolveOperation('overworld', region, 4, [10.5, -3]).name, 'Revolve to 4 around 10.5 -3');
  // One block north of the axis at 0 0: its quarter turn is the block to the east.
  const lines = revolveLines({ min: [0, 60, -5], max: [0, 60, -5] }, 4, [0, 0], 0);
  assert.equal(lines.length, 2 + 3 * 24);
  const first = lines.slice(2, 26);
  const span = (i: number) => [Math.min(...first.map((p) => p[i]!)), Math.max(...first.map((p) => p[i]!))].map((v) => Math.round(v * 1e6) / 1e6 + 0);
  assert.deepEqual([span(0), span(2)], [[5, 6], [0, 1]]);
  assert.equal(revolveLines(box, 360, [0, 0], 0).length, 2 + 64 * 24, 'many are drawn thinned');
});
