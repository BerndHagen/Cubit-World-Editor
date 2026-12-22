// Count gate: how many of each block a box holds, counted by Cubit
// (`cubit stage <world> count <box> blocks`), against the game's own count.
//
// The box, 31 x 32 x 31 blocks from y 50 to 81, takes in the ground, its
// surface and the air above it: before 1.18 the game keeps no section that
// is all air, whose blocks Cubit counts as air. For each block Cubit counts,
// the server clones that block alone (`clone ... filtered <block>`, any
// state) to an empty place beside the box and says how many it cloned,
// which is how many of it the box holds; the source is left as it was. Each
// count must be the server's, and Cubit's kinds must add up to the box.
//
// With --negative Cubit counts the box shifted one block east: the counts
// differ from the server's.
//
//   node tools/gate/count.mjs <version>... [--negative] [--out <folder>]
import path from 'node:path';

import { cubit, forceload, parseArgs, prepare, problemsIn, runGates, runServer } from './lib.mjs';

const { versions, negative, out } = parseArgs();

const FROM = [-250, 50, -16];
const TO = [-220, 81, 14];
/** Where the server clones each block to, east of the box, as large as the box. */
const SHIFT = 40;
const VOLUME = (TO[0] - FROM[0] + 1) * (TO[1] - FROM[1] + 1) * (TO[2] - FROM[2] + 1);

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepare(out, 'count', version, Number(process.env.CUBIT_GATE_PORT ?? 25631));
  const counted = negative ? [FROM[0] + 1, FROM[1], FROM[2], TO[0] + 1, TO[1], TO[2]] : [...FROM, ...TO];
  const r = cubit(['stage', world, 'count', ...counted.map(String), 'blocks'], env);
  if (!r.ok) {
    console.log(`  cubit count failed: ${r.out}`);
    return false;
  }
  const lines = r.out.split(/\r?\n/).filter(Boolean);
  const kinds = lines.filter((l) => /^\d+\t/.test(l)).map((l) => l.split('\t')).map(([n, block]) => [block, Number(n)]);
  const summary = lines.at(-1) ?? '';
  const sum = kinds.reduce((a, [, n]) => a + n, 0);
  const empty = Number(/; (\d+) positions without a block/.exec(summary)?.[1] ?? NaN);
  console.log(`  Cubit: ${summary}`);
  if (sum + empty !== VOLUME) {
    console.log(`  the kinds and empty positions add up to ${sum + empty}, not the box's ${VOLUME}`);
    return false;
  }
  const area = forceload(version, [FROM[0], FROM[2], TO[0] + SHIFT, TO[2]]);
  const dest = [FROM[0] + SHIFT, FROM[1], FROM[2]];
  const clones = kinds.map(([block]) => `clone ${FROM.join(' ')} ${TO.join(' ')} ${dest.join(' ')} filtered ${block} force`);
  const log = await runServer(dir, java, [...area, 'say LOADED', '', '', ...clones]);
  // The server answers each clone in order: how many it cloned, or that it cloned none.
  const answers = [...log.matchAll(/Successfully cloned (\d+) block|No blocks were cloned|(\d+) blocks? cloned/g)].map((m) => Number(m[1] ?? m[2] ?? 0));
  const problems = problemsIn(log);
  let ok = answers.length === kinds.length && problems.length === 0;
  kinds.forEach(([block, n], i) => {
    const game = answers[i];
    const same = game === n;
    ok &&= same;
    console.log(`  ${same ? 'same' : 'DIFFERS'}  ${block}: Cubit ${n}, the game ${game ?? 'no answer'}`);
  });
  console.log(`  server: ${answers.length}/${kinds.length} answered; ${problems.length} warnings or errors`);
  if (negative) {
    console.log(`  negative control: ${ok ? 'FAIL (the shifted box counted the same)' : 'PASS'}`);
    return !ok;
  }
  console.log(`  gate: ${ok ? 'PASS' : 'FAIL'}`);
  return ok;
});
