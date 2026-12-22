// WorldEdit formula gate: the same expressions given to WorldEdit and to
// Cubit, and the server they both stand on asked whether every block is equal.
//
//   node tools/gate/worldedit-formulas.mjs <version>... [--negative] [--keep] [--out <folder>]
//
// Two rows of boxes in cleared air, one for each. Cubit lays the same ground
// in both and runs its expressions over its own row; then Paper starts with
// WorldEdit, which runs them over the other. For each box the server's
// `execute if blocks ... all` must find the two equal: the noise functions,
// blocks chosen and asked for by their numbers of before 1.13, a program's
// memory, hollow shapes, and deformations of the world and of a copy with a
// chest in it. Each box must also hold something, or air would equal air.
//
// With --negative Cubit's work is discarded, so every box must differ.
import { cpSync, mkdirSync } from 'node:fs';
import path from 'node:path';

import { cubit, forceload, parseArgs, prepare, report, runGates, runServer, verify } from './lib.mjs';
import { paperJar, worldEditJar } from './paper.mjs';

const { versions, negative, out } = parseArgs();
const PORT = Number(process.env.CUBIT_GATE_PORT ?? 25663);

const SIZE = [17, 13, 15];
const LAND = 'y < 1.4 * perlin(5, x, 0, z, 1.5, 3, 0.5) - 0.7';
/** Each box: its ground, laid by Cubit in both rows, then what both do to it. `flag` as WorldEdit has it: c from the middle, h hollow, l from the copy. */
const CASES = {
  PERLIN: { block: 'stone', text: 'y < 2 * perlin(7, x, 0, z, 2, 4, 0.5) - 1' },
  RIDGED: { block: 'stone', flag: 'c', text: 'ridgedmulti(3, x, y, z, 0.11, 5) > voronoi(4, x, y, z, 0.2)' },
  NUMBERS: { block: 'stone', flag: 'c', text: 'type = 35; data = floor(voronoi(1, x, y, z, 0.15) * 15.99); 1' },
  QUERY: { ground: ['stone', LAND], block: 'gold_block', flag: 'c', text: 'query(x, y - 1, z, 1, -1) && queryRel(0, 0, 0, 0, 0)' },
  TYPE: { block: 'granite', text: 'type == 1 && data == 1 && y < x' },
  MEMORY: { block: 'stone', text: 'megabuf(0, 0.5); megabuf(1, 0.2); megabuf(2, 0.1); megabuf(3, -0.5); megabuf(4, -0.3); megabuf(5, 0); closest(x, y, z, 0, 2, 3) == 3' },
  HOLLOW: { block: 'stone', flag: 'h', text: 'x^2 + y^2 + z^2 < 0.5 + 0.5 * perlin(9, x, y, z, 1.5, 3, 0.6)' },
  DEFORM: { ground: ['stone', LAND], deform: true, flag: 'c', text: 'y += 6 * perlin(1, x, 0, z, 0.2, 3, 0.5) - 3' },
  COPY: { deform: true, flag: 'l', text: 'rotate(x, z, pi / 2); y *= 1.2' },
};
const plus = (p, d) => p.map((v, i) => v + d[i]);
const end = (p) => plus(p, SIZE.map((s) => s - 1));
const words = (...p) => p.flat().map(String);
const text = (p) => p.join(' ');
const spot = (p) => p.join(',');
const place = Object.fromEntries(Object.keys(CASES).map((word, i) => [word, { theirs: [-250, 110 + i * 20, -58], ours: [-250, 110 + i * 20, -26] }]));
/** What is copied: a slab with a stair, a wool corner and a chest. */
const SOURCE = [[-220, 110, -58], [-214, 114, -52]];

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepare(out, 'worldedit-formulas', version, PORT);
  cpSync(await paperJar(version), path.join(dir, 'server.jar'));
  mkdirSync(path.join(dir, 'plugins'), { recursive: true });
  cpSync(await worldEditJar(version), path.join(dir, 'plugins', 'worldedit.jar'));
  const file = path.join(dir, 'copy.schem');

  const run = (...step) => {
    const r = cubit(['stage', world, ...step], env);
    if (!r.ok) throw new Error(`cubit ${step.join(' ')}: ${r.out}`);
    return r.out.split(/\r?\n/).filter(Boolean).pop() ?? '';
  };
  run('fill', ...words([-256, 100, -64], [-208, 300, 0]), 'air');
  const [a, b] = SOURCE;
  run('fill', ...words(a, [b[0], a[1], b[2]]), 'stone');
  run('fill', ...words([-220, 111, -58], [-218, 113, -56]), 'red_wool');
  run('fill', ...words([-215, 111, -53], [-215, 111, -53]), 'chest[facing=west]');
  run('object', '-215', '111', '-53', 'item', '4', 'diamond', '7');
  for (const [word, c] of Object.entries(CASES)) {
    if (!c.ground) continue;
    for (const at of Object.values(place[word])) run('generate', ...words(at, end(at)), ...c.ground);
  }
  run('export', ...words(a, b), file);
  run('save');
  for (const [word, c] of Object.entries(CASES)) {
    const at = place[word].ours;
    const flags = [c.flag === 'c' ? 'center' : null, c.flag === 'h' ? 'hollow' : null, c.flag === 'l' ? `from=${file}` : null].filter(Boolean);
    console.log(`  ${word}: ${run(c.deform ? 'deform' : 'generate', ...words(at, end(at)), ...(c.deform ? [] : [c.block]), c.text, ...flags)}`);
  }
  run(negative ? 'discard' : 'save');
  console.log(`  verify: ${verify(world)}`);

  const theirs = Object.entries(CASES).flatMap(([word, c]) => {
    const at = place[word].theirs;
    const flag = c.flag ? ` -${c.flag}` : '';
    return [`//pos1 ${spot(at)}`, `//pos2 ${spot(end(at))}`, c.deform ? `//deform${flag} ${c.text}` : `//generate${flag} ${c.block} ${c.text}`, 400];
  });
  const expected = Object.entries(place).map(([word, { theirs: from, ours }]) => [word, `execute if blocks ${text(from)} ${text(end(from))} ${text(ours)} all run say ${word}`]);
  // Masked, the same question fails where nothing but air is there.
  const filled = Object.entries(place).map(([word, { theirs: from }]) => [`${word}-FILLED`, `execute unless blocks ${text(from)} ${text(end(from))} -230 280 -60 all run say ${word}-FILLED`]);
  const log = await runServer(dir, java, [
    ...forceload(version, [-256, -64, -208, 0]), 'say LOADED', '', '',
    '//world world', '/placement pos1', `//pos1 ${spot(a)}`, `//pos2 ${spot(b)}`, 300, '//copy', 500,
    ...theirs, 1000,
    ...[...expected, ...filled].map((e) => e[1]),
  ]);
  for (const l of log.split(/\r?\n/).filter((l) => /blocks? (?:have been|were|changed)|deformed|rror/i.test(l) && !/issued/.test(l)).slice(0, 16)) console.log(`    ${l.trim().slice(0, 200)}`);
  const made = filled.filter(([word]) => new RegExp(`\\] ${word}\\b`).test(log)).length;
  console.log(`  WorldEdit filled ${made} of ${filled.length} boxes`);
  const ok = report({ expected, log, negative, extraOk: made === filled.length });
  console.log(`  verify after the game saved: ${verify(world)}`);
  return ok && made === filled.length;
});
