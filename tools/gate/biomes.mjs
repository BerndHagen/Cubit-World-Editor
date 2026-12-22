// Biome gate: Cubit sets biomes through `cubit stage` and saves; the game's
// own server then says which biome is where.
//
//   node tools/gate/biomes.mjs <version>... [--negative] [--out <folder>]
//
// Box A (x -256..-241, y 60..99, z -12..-1, whole 4 x 4 x 4 cells) becomes
// mushroom fields. Box B (x -236..-225) becomes swamp, then a wider box
// (x -248..-221) is set to desert only where it is swamp: B turns desert,
// A's cells in the wider box stay mushroom fields, and a cell between them
// keeps the biome the world had.
//
// The game does not read a block's biome from the cell under it alone: it
// picks among the neighbouring cells with a jitter from the world's seed,
// so a block at a cell's edge may report its neighbour's biome. The game is
// asked only in cells whose neighbours are all of the same edit; that the
// box's edge cells changed too, Cubit reads back from what the game saved.
// In the overworld of 1.15 to 1.17 the game reads biomes by column, from
// each column's lowest cell, so there Cubit changes whole columns.
//
// The game is asked where it can be: `execute if biome` from 1.19.3; from
// 1.15 a data pack's location predicates (`execute if predicate`). 1.13 and
// 1.14 have no way to ask, so there the server changes a block in each
// edited chunk, saves them, and Cubit reads the biomes back from what the
// game wrote. Every version: no warnings, and `cubit verify` before and
// after the game saved.
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { cubit, forceload, parseArgs, prepare, problemsIn, report, runGates, runServer, saidIn, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();

const atLeast = (version, than) => {
  const a = version.split('.').map(Number);
  const b = than.split('.').map(Number);
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    if ((a[i] ?? 0) !== (b[i] ?? 0)) return (a[i] ?? 0) > (b[i] ?? 0);
  }
  return true;
};
/** The data pack format of each version that asks by predicate. */
const PACK_FORMAT = { '1.15': 5, '1.16': 6, '1.17': 7, '1.18': 9, '1.19': 10 };

const A_IN = [-251, 70, -6];
const A_EDGE = [-256, 60, -12]; // A's corner cell: read back by Cubit only
const A_KEPT = [-247, 70, -6]; // in A and in the wider box: not swamp, so stays mushroom fields
const OUTSIDE = [-263, 70, -6]; // two cells west of A
const B_IN = [-231, 70, -6];
// From 26.4 each block has a biome of its own: a box of 3 x 2 x 1 within A, off every 4 x 4 x 4 cell's edge.
const SMALL = [[-253, 66, -10], [-251, 67, -10]];
const BETWEEN = [-239, 70, -6]; // in the wider box, in neither A nor B

await runGates(versions, async (version) => {
  const { dir, world, java, env, old113 } = prepare(out, 'biomes', version, Number(process.env.CUBIT_GATE_PORT ?? 25615));
  const old114 = !atLeast(version, '1.15');
  const byCommand = atLeast(version, '1.19.3');
  const byBlock = atLeast(version, '26.4');
  const biomeAt = (p) => cubit(['biome-at', world, ...p.map(String)], env).out.trim();
  const before = { outside: biomeAt(OUTSIDE), between: biomeAt(BETWEEN) };
  console.log(`  before: west of A ${before.outside}, between ${before.between}`);
  const steps = [
    ['biome', '-256', '60', '-12', '-241', '99', '-1', 'mushroom_fields'],
    ['biome', '-236', '60', '-12', '-225', '99', '-1', 'swamp'],
    ['biome', '-248', '60', '-12', '-221', '99', '-1', 'desert', 'only', 'swamp'],
    ...(byBlock ? [['biome', ...SMALL.flat().map(String), 'taiga']] : []),
    [negative ? 'discard' : 'save'],
  ];
  for (const s of steps) {
    const r = cubit(['stage', world, ...s], env);
    console.log(`  ${s[0]}: ${r.out.split(/\r?\n/).filter(Boolean).pop() ?? ''}`);
    if (!r.ok) return false;
  }
  console.log(`  verify: ${verify(world)}`);

  // How the game is asked whether a biome is at a block.
  const predicates = new Set();
  const ask = (word, [x, y, z], biome, unless = false) => {
    if (byCommand) return [word, `execute ${unless ? 'unless' : 'if'} biome ${x} ${y} ${z} minecraft:${biome} run say ${word}`];
    predicates.add(biome);
    return [word, `execute positioned ${x} ${y} ${z} ${unless ? 'unless' : 'if'} predicate cubit:in_${biome} run say ${word}`];
  };
  const area = forceload(version, [-264, -12, -221, 0]);
  if (old114) {
    // Make the game load, change and write back every edited chunk.
    const log = await runServer(dir, java, [...area, 'say LOADED', '', '', 'fill -256 255 -12 -221 255 -1 minecraft:glass', 'say TOUCHED']);
    const problems = problemsIn(log);
    const found = { in: biomeAt(A_IN), edge: biomeAt(A_EDGE), kept: biomeAt(A_KEPT), b: biomeAt(B_IN), between: biomeAt(BETWEEN), outside: biomeAt(OUTSIDE) };
    console.log(`  read back from what the game wrote: ${JSON.stringify(found)}; ${problems.length} warnings or errors`);
    for (const l of problems.slice(0, 5)) console.log(`    ${l.trim().slice(0, 220)}`);
    const want = { in: 'minecraft:mushroom_fields', edge: 'minecraft:mushroom_fields', kept: 'minecraft:mushroom_fields', b: 'minecraft:desert', between: before.between, outside: before.outside };
    const same = Object.keys(want).every((k) => found[k] === want[k]);
    const edited = ['in', 'edge', 'kept', 'b'].some((k) => found[k] === want[k] && before[k] !== want[k]);
    const ok = (negative ? !['in', 'edge', 'kept', 'b'].some((k) => found[k] === want[k]) : same && saidIn(log).has('TOUCHED')) && problems.length === 0;
    console.log(`  ${negative ? 'negative control' : 'gate'}: ${ok ? 'PASS' : 'FAIL'}${edited ? '' : ''}`);
    console.log(`  verify after the game saved: ${verify(world)}`);
    return ok;
  }
  const expected = [
    ask('A-IN', A_IN, 'mushroom_fields'),
    ask('A-KEPT', A_KEPT, 'mushroom_fields'),
    ask('B-DESERT', B_IN, 'desert'),
    ask('B-NOT-SWAMP', B_IN, 'swamp', true),
    ask('OUTSIDE-NOT-MUSHROOM', OUTSIDE, 'mushroom_fields', true),
  ];
  if (byBlock) {
    const [low, high] = SMALL;
    const beside = [0, 1, 2].flatMap((axis) => [low.with(axis, low[axis] - 1), high.with(axis, high[axis] + 1)]);
    expected.push(ask('SMALL-LOW', low, 'taiga'), ask('SMALL-HIGH', high, 'taiga'));
    beside.forEach((p, i) => expected.push(ask(`SMALL-BESIDE-${i}`, p, 'mushroom_fields')));
  }
  if (!byCommand) {
    const [major, minor] = version.split('.');
    const pack = path.join(world, 'datapacks', 'cubit');
    const folder = path.join(pack, 'data', 'cubit', 'predicates');
    mkdirSync(folder, { recursive: true });
    writeFileSync(path.join(pack, 'pack.mcmeta'), JSON.stringify({ pack: { pack_format: PACK_FORMAT[`${major}.${minor}`], description: 'Cubit biome gate' } }));
    for (const biome of predicates) {
      writeFileSync(path.join(folder, `in_${biome}.json`), JSON.stringify({ condition: 'minecraft:location_check', predicate: { biome: `minecraft:${biome}` } }));
    }
  }
  const log = await runServer(dir, java, [...area, 'say LOADED', '', '', ...expected.map((e) => e[1])]);
  const between = biomeAt(BETWEEN);
  const edge = biomeAt(A_EDGE);
  const kept = between === before.between && (negative || edge === 'minecraft:mushroom_fields');
  console.log(`  after the game saved: A's corner cell ${edge}; between A and B ${between} (was ${before.between})`);
  const ok = report({ expected, log, negative, extraOk: kept });
  console.log(`  verify after the game saved: ${verify(world)}`);
  return ok && kept;
});
