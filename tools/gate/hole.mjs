// Hole gate: `cubit stage fill-hole`, saved and checked by each version's
// server.
//
// Cubit makes two blocks of stone, each with a shaft from its top and a room
// off the shaft's bottom under an overhang, across a chunk border. The first
// is filled straight down (WorldEdit's //fill): the shaft is glass, the room
// stays air. The second is filled all around (//fillr): the room is glass
// too. Nothing above either hole changes.
//
// With --negative neither is filled: the checks for glass must go unanswered.
//
//   node tools/gate/hole.mjs <version>... [--negative] [--out <folder>]
import { blockIs, cubit, forceload, parseArgs, prepare, report, runGates, runServer, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();

// The shaft at x -240 (a chunk's first column), the room west of it.
const SITES = [
  ['DOWN', -10, ['6', '10']],
  ['AROUND', -20, ['6', 'around']],
];

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepare(out, 'hole', version, Number(process.env.CUBIT_GATE_PORT ?? 25634));
  const steps = [['fill', '-250', '148', '-24', '-234', '160', '-4', 'air']];
  for (const [, z, how] of SITES) {
    steps.push(['fill', '-246', '150', `${z - 2}`, '-238', '155', `${z + 2}`, 'stone']);
    steps.push(['fill', '-240', '152', `${z}`, '-240', '155', `${z}`, 'air']);
    steps.push(['fill', '-243', '152', `${z}`, '-241', '153', `${z}`, 'air']);
    if (!negative) steps.push(['fill-hole', '-240', '155', `${z}`, 'glass', ...how]);
  }
  steps.push(['save']);
  for (const s of steps) {
    const r = cubit(['stage', world, ...s], env);
    if (!r.ok || s[0] === 'fill-hole') console.log(`  ${s[0]}: ${r.out.split(/\r?\n/).filter(Boolean).pop() ?? ''}`);
    if (!r.ok) return false;
  }
  console.log(`  verify: ${verify(world)}`);
  const expected = SITES.flatMap(([name, z]) => [
    blockIs(`${name}-TOP`, [-240, 155, z], 'glass'),
    blockIs(`${name}-BOTTOM`, [-240, 152, z], 'glass'),
    blockIs(`${name}-ROOM`, [-243, 153, z], 'glass', name !== 'AROUND'),
    blockIs(`${name}-ABOVE`, [-240, 156, z], 'glass', true),
    blockIs(`${name}-WALL`, [-239, 152, z], 'glass', true),
  ]);
  const log = await runServer(dir, java, [...forceload(version, [-250, -24, -234, -4]), 'say LOADED', '', '', ...expected.map((e) => e[1])]);
  const ok = report({ expected, log, negative });
  console.log(`  verify after the game saved: ${verify(world)}`);
  return ok;
});
