// Formula gate: generate, generate-biome, deform and revolve through
// `cubit stage`, saved and checked by each version's server.
//
// In cleared air high above the ground:
//   - generate: a torus by WorldEdit's own example expression, solid in gold
//     and hollow in glass; the server counts each by cloning it, and the
//     counts must be what the expression gives here in JavaScript, whose
//     numbers are Java's.
//   - deform: a stone floor with a chest (holding diamonds) on it is taken
//     from 3 to the west; the chest stands 3 to the east and the server finds
//     the diamonds in it. A wall turned by rotate() a quarter lies along z.
//   - revolve: a stair and a chest around an axis to 4; the server finds each
//     stair turned and the chest's items in the copy opposite.
//   - generate-biome: mushroom fields in a half of a box; a fill masked by the
//     biome shows where Cubit put it, and the server counts that fill.
//
// With --negative everything is staged, then discarded.
//
//   node tools/gate/formula.mjs <version>... [--negative] [--out <folder>]
import { blockIs, cubit, forceload, parseArgs, prepare, report, runGates, runServer, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();
const box = (a, b) => [...a, ...b].map(String);

// WorldEdit's torus: major radius 0.75, minor radius 0.25.
const TORUS = '(0.75-sqrt(x^2+y^2))^2+z^2 < 0.25^2';
const torus = (x, y, z) => (0.75 - Math.sqrt(x ** 2 + y ** 2)) ** 2 + z ** 2 < 0.25 ** 2;
const SIZE = [41, 41, 19];
const inside = (i, j, k) => torus((i - 20) / 20, (j - 20) / 20, (k - 9) / 9);
let solid = 0;
let hollow = 0;
for (let i = 0; i < SIZE[0]; i++)
  for (let j = 0; j < SIZE[1]; j++)
    for (let k = 0; k < SIZE[2]; k++)
      if (inside(i, j, k)) {
        solid++;
        if ([[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]].some(([a, b, c]) => !inside(i + a, j + b, k + c))) hollow++;
      }

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepare(out, 'formula', version, Number(process.env.CUBIT_GATE_PORT ?? 25635));
  const at = (x, y, z) => [x, y, z];
  const steps = [
    ['fill', ...box([-253, 140, -115], [-195, 245, 6]), 'air'],
    ['generate', ...box([-250, 150, -110], [-210, 190, -92]), 'gold_block', TORUS],
    ['generate', ...box([-250, 200, -110], [-210, 240, -92]), 'glass', TORUS, 'hollow'],
    // Deform: the floor and its chest, read from 3 to the west.
    ['fill', ...box([-250, 180, -10], [-240, 180, -6]), 'stone'],
    ['fill', ...box([-246, 181, -8], [-246, 181, -8]), 'chest'],
    ['object', '-246', '181', '-8', 'item', '4', 'diamond', '7'],
    ['deform', ...box([-250, 180, -10], [-236, 181, -6]), 'x-=3', 'raw'],
    // A wall along x, turned a quarter about the middle of its box.
    ['fill', ...box([-225, 180, -10], [-217, 182, -10]), 'stone'],
    ['deform', ...box([-225, 180, -14], [-217, 182, -6]), 'rotate(x, z, pi/2)', 'center'],
    // Revolve: the stair north of the axis at -210 -30, the chest beyond it.
    ['fill', ...box([-210, 180, -35], [-210, 180, -35]), 'oak_stairs[facing=north]'],
    ['fill', ...box([-210, 180, -37], [-210, 180, -37]), 'chest[facing=north]'],
    ['object', '-210', '180', '-37', 'item', '0', 'emerald', '3'],
    ['revolve', ...box([-210, 180, -37], [-210, 180, -35]), '4', '-210', '-30'],
    // Biome: the half of 8 x 8 x 8 blocks west of the middle, whole cells.
    ['generate-biome', ...box([-248, 184, -44], [-241, 191, -37]), 'mushroom_fields', 'x < 0'],
    ['replace', ...box([-248, 184, -44], [-241, 191, -37]), '$mushroom_fields', 'red_wool'],
    [negative ? 'discard' : 'save'],
  ];
  for (const s of steps) {
    const r = cubit(['stage', world, ...s], env);
    const last = r.out.split(/\r?\n/).filter(Boolean).pop() ?? '';
    if (!r.ok || /^(generate|deform|revolve)/.test(s[0])) console.log(`  ${s[0]}: ${last}`);
    if (!r.ok) return false;
  }
  console.log(`  verify: ${verify(world)}`);
  const holds = (word, [x, y, z], slot, id) => [word, `execute if block ${x} ${y} ${z} minecraft:chest{Items:[{Slot:${slot}b,id:"minecraft:${id}"}]} run say ${word}`];
  const expected = [
    blockIs('TORUS-RING', at(-230, 185, -101), 'gold_block'),
    blockIs('TORUS-HOLE', at(-230, 170, -101), 'gold_block', true),
    blockIs('HOLLOW-INSIDE', at(-215, 220, -101), 'glass', true),
    blockIs('CHEST-MOVED', at(-243, 181, -8), 'chest'),
    holds('CHEST-ITEMS', at(-243, 181, -8), 4, 'diamond'),
    blockIs('CHEST-LEFT', at(-246, 181, -8), 'chest', true),
    blockIs('FLOOR-MOVED', at(-237, 180, -8), 'stone'),
    blockIs('WALL-ACROSS', at(-225, 181, -10), 'stone', true),
    blockIs('WALL-ALONG-Z', at(-221, 181, -14), 'stone'),
    blockIs('WALL-ALONG-Z-2', at(-221, 181, -6), 'stone'),
    blockIs('STAIR-EAST', at(-205, 180, -30), 'oak_stairs[facing=east]'),
    blockIs('STAIR-SOUTH', at(-210, 180, -25), 'oak_stairs[facing=south]'),
    blockIs('STAIR-WEST', at(-215, 180, -30), 'oak_stairs[facing=west]'),
    blockIs('CHEST-TURNED', at(-210, 180, -23), 'chest[facing=south]'),
    holds('CHEST-TURNED-ITEMS', at(-210, 180, -23), 0, 'emerald'),
  ];
  const clone = (a, b, to, block) => `clone ${a.join(' ')} ${b.join(' ')} ${to.join(' ')} filtered minecraft:${block} force`;
  const log = await runServer(dir, java, [
    ...forceload(version, [-253, -115, -130, 6]),
    'say LOADED', '', '',
    ...expected.map((e) => e[1]),
    clone(at(-250, 150, -110), at(-210, 190, -92), at(-190, 150, -110), 'gold_block'),
    clone(at(-250, 200, -110), at(-210, 240, -92), at(-190, 200, -110), 'glass'),
    clone(at(-248, 184, -44), at(-241, 191, -37), at(-180, 184, -44), 'red_wool'),
  ]);
  const counted = [...log.matchAll(/Successfully cloned (\d+) block|(\d+) blocks? cloned/g)].map((m) => Number(m[1] ?? m[2]));
  const want = [solid, hollow, 256];
  const right = JSON.stringify(counted) === JSON.stringify(want);
  console.log(`  the server counted ${counted.join(', ') || 'nothing'} (torus ${solid}, its hollow ${hollow}, biome half 256)`);
  const ok = report({ expected, log, negative, extraOk: right });
  if (negative) return ok && counted.length === 0;
  console.log(`  verify after the game saved: ${verify(world)}`);
  return ok;
});
