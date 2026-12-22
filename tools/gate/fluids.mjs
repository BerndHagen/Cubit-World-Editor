// Fluids gate: settle and drain through `cubit stage`, saved and checked by
// each version's server.
//
// Cubit walls in a row of single cells with stone and puts a fluid or a
// water plant in each: flowing water, flowing lava, a water source, kelp, a
// waterlogged slab and a lava source. Settle (water and lava) makes the two
// flowing ones sources; drain (water, with waterlogged) empties the source
// and the kelp, dries the slab and leaves the lava alone. The server must
// find each cell as Cubit left it.
//
// With --negative the cells are saved but neither settled nor drained: the
// checks for what settling and draining make must go unanswered.
//
//   node tools/gate/fluids.mjs <version>... [--negative] [--out <folder>]
import { blockIs, cubit, forceload, parseArgs, prepare, report, runGates, runServer, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();

const Y = 102;
const Z = -10;
const cell = (x) => [String(x), String(Y), String(Z), String(x), String(Y), String(Z)];

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepare(out, 'fluids', version, Number(process.env.CUBIT_GATE_PORT ?? 25632));
  const steps = [
    ['fill', '-250', '100', '-12', '-236', '104', '-8', 'stone'],
    ['fill', ...cell(-248), 'water[level=3]'],
    ['fill', ...cell(-246), 'lava[level=5]'],
    ['fill', ...cell(-244), 'water'],
    ['fill', ...cell(-242), 'kelp'],
    ['fill', ...cell(-240), 'oak_slab[type=bottom,waterlogged=true]'],
    ['fill', ...cell(-238), 'lava'],
    ...(negative
      ? []
      : [
          ['settle', '-248', String(Y), String(Z), '-246', String(Y), String(Z), 'both'],
          ['drain', '-244', String(Y), String(Z), '-238', String(Y), String(Z), 'water', 'waterlogged'],
        ]),
    ['save'],
  ];
  for (const s of steps) {
    const r = cubit(['stage', world, ...s], env);
    console.log(`  ${s[0]}: ${r.out.split(/\r?\n/).filter(Boolean).pop() ?? ''}`);
    if (!r.ok) return false;
  }
  console.log(`  verify: ${verify(world)}`);
  const at = (x) => [x, Y, Z];
  const expected = [
    blockIs('WATER-SETTLED', at(-248), 'water[level=0]'),
    blockIs('LAVA-SETTLED', at(-246), 'lava[level=0]'),
    blockIs('SOURCE-DRAINED', at(-244), 'air'),
    blockIs('KELP-DRAINED', at(-242), 'air'),
    blockIs('SLAB-DRIED', at(-240), 'oak_slab[type=bottom,waterlogged=false]'),
    // Draining water leaves lava: holds in the negative run too.
    blockIs('LAVA-KEPT', at(-238), 'lava[level=0]', false),
    blockIs('WALL-KEPT', [-249, Y, Z], 'stone'),
  ];
  const log = await runServer(dir, java, [...forceload(version, [-250, -12, -236, -8]), 'say LOADED', '', '', ...expected.map((e) => e[1])]);
  if (negative) {
    // The cells that were neither settled nor drained must not answer; the lava and the wall must.
    const kept = ['LAVA-KEPT', 'WALL-KEPT'];
    const said = new Set([...log.matchAll(/\[Server\] (\S+)/g)].map((m) => m[1]));
    const wrong = expected.map(([w]) => w).filter((w) => said.has(w) !== kept.includes(w));
    console.log(`  answered: ${[...said].filter((w) => expected.some(([e]) => e === w)).join(' ') || 'none'}`);
    const ok = wrong.length === 0;
    console.log(`  negative control: ${ok ? 'PASS' : `FAIL (${wrong.join(' ')})`}`);
    return ok;
  }
  const ok = report({ expected, log, negative });
  console.log(`  verify after the game saved: ${verify(world)}`);
  return ok;
});
