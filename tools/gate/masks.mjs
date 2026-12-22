// Masks gate: replaces through `cubit stage` with each kind of mask, saved
// and checked by each version's server.
//
// Cubit builds every layout itself, high above the ground (y 150 to 185),
// so what each mask must match is known:
//   - tags: a row of logs, wood, planks and other blocks, and a copy of it
//     beside; `##logs` turns the row's logs to gold. The game judges by its
//     own tags: in the copy, `execute if block ... #minecraft:logs` must hold
//     exactly where the row is gold. The same for `!##planks`.
//   - `>stone` and `<stone`: glass on the stones of a broken floor and under
//     those of a broken ceiling, not beside them.
//   - `~diamond_block`: glass on the six faces of a diamond block at z 0,
//     one of them across the chunk border, not on its edges.
//   - `#surface`: a stone cube from z -5 to -1 becomes a glass shell with
//     stone inside; its z -1 face has air only across the chunk border.
//   - `%50`: about half of 500 stones become glass; the server counts as
//     many as Cubit changed, and a preview picks the same count first.
//   - `=(x+z)%2==0`: a chequered floor.
//   - `$mushroom_fields`: glass only in cells Cubit made that biome.
//   - `^[axis=x]` and `^=[axis=x]`: the lying log, and the stone that has
//     no axis only for the lenient one.
//   - `oak_log, birch_log`: a list with a space after its comma, both gold.
//   - `##logs !birch_log`: the oak log, not the birch log or the planks.
//   - `--mask "=y<169"`, the global mask: a fill of y 165 to 172 stops at 168.
//
// With --negative everything is staged and then discarded: the checks of
// what the masks did must go unanswered, and the tag rows disagree.
//
//   node tools/gate/masks.mjs <version>... [--negative] [--out <folder>]
import { blockIs, cubit, forceload, parseArgs, prepare, report, runGates, runServer, saidIn, verify } from './lib.mjs';

const { versions, negative, out } = parseArgs();

const ROW = ['oak_log', 'spruce_log', 'birch_wood', 'stripped_oak_log', 'oak_planks', 'stone', 'oak_leaves', 'acacia_log', 'dark_oak_wood', 'stripped_jungle_wood', 'crafting_table', 'spruce_planks'];
const X0 = -250;
const xs = ROW.map((_, i) => X0 + i);
const box = (a, b) => [...a, ...b].map(String);
/** Fills one block. */
const put = (p, block) => ['fill', ...box(p, p), block];

await runGates(versions, async (version) => {
  const { dir, world, java, env } = prepare(out, 'masks', version, Number(process.env.CUBIT_GATE_PORT ?? 25633));
  // Air everywhere the layouts and their neighbours are, whatever the ground is there.
  const steps = [['fill', ...box([-253, 146, -13], [-199, 186, 6]), 'air']];
  // Tag rows: A (z -2) replaced with ##logs, B (z -4) its copy; C (z -6) with !##planks, D (z -8) its copy.
  for (const [i, block] of ROW.entries()) for (const z of [-2, -4, -6, -8]) steps.push(put([xs[i], 150, z], block));
  steps.push(['replace', ...box([X0, 150, -2], [xs.at(-1), 150, -2]), '##logs', 'gold_block']);
  steps.push(['replace', ...box([X0, 150, -6], [xs.at(-1), 150, -6]), '!##planks', 'gold_block']);
  // Offsets: stones at x -230, -228, -226 of a floor (y 150) and a ceiling (y 160), z 4.
  for (const x of [-230, -228, -226]) steps.push(put([x, 150, 4], 'stone'), put([x, 160, 4], 'stone'));
  steps.push(['replace', ...box([-230, 151, 4], [-226, 151, 4]), '>stone', 'glass']);
  steps.push(['replace', ...box([-230, 159, 4], [-226, 159, 4]), '<stone', 'glass']);
  // Beside: a diamond block at z 0, its z -1 face across the chunk border.
  steps.push(put([-235, 150, 0], 'diamond_block'));
  steps.push(['replace', ...box([-237, 148, -2], [-233, 152, 2]), '~diamond_block', 'glass']);
  // Surface: a stone cube from z -5 to -1.
  steps.push(['fill', ...box([-222, 150, -5], [-218, 154, -1]), 'stone']);
  steps.push(['replace', ...box([-222, 150, -5], [-218, 154, -1]), '#surface', 'glass']);
  // A share: 500 stones.
  steps.push(['fill', ...box([-250, 165, -10], [-241, 169, -1]), 'stone']);
  steps.push(['preview', 'replace', ...box([-250, 165, -10], [-241, 169, -1]), '%50', 'glass']);
  steps.push(['replace', ...box([-250, 165, -10], [-241, 169, -1]), '%50', 'glass']);
  // An expression: a chequered floor.
  steps.push(['fill', ...box([-230, 165, -10], [-221, 165, -1]), 'stone']);
  steps.push(['replace', ...box([-230, 165, -10], [-221, 165, -1]), '=(x+z)%2==0', 'glass']);
  // A biome: cells x -248 to -241, y 176 to 183, z -12 to -5 made mushroom fields; glass where the box is in them.
  steps.push(['biome', ...box([-248, 176, -12], [-241, 183, -5]), 'mushroom_fields']);
  steps.push(['replace', ...box([-252, 176, -12], [-233, 183, -5]), '$mushroom_fields', 'glass']);
  // Properties: logs lying east to west, upright, north to south, and a stone; twice.
  for (const y of [176, 178]) {
    for (const [i, axis] of ['x', 'y', 'z'].entries()) steps.push(put([-210 + i, y, -10], `oak_log[axis=${axis}]`));
    steps.push(put([-207, y, -10], 'stone'));
  }
  steps.push(['replace', ...box([-210, 176, -10], [-207, 176, -10]), '^[axis=x]', 'gold_block']);
  steps.push(['replace', ...box([-210, 178, -10], [-207, 178, -10]), '^=[axis=x]', 'gold_block']);
  // Both: logs but not birch.
  steps.push(put([-210, 180, -10], 'oak_log'), put([-209, 180, -10], 'birch_log'), put([-208, 180, -10], 'oak_planks'));
  steps.push(['replace', ...box([-210, 180, -10], [-208, 180, -10]), '##logs !birch_log', 'gold_block']);
  // A list with a space after its comma.
  steps.push(put([-210, 182, -10], 'oak_log'), put([-209, 182, -10], 'birch_log'), put([-208, 182, -10], 'oak_planks'));
  steps.push(['replace', ...box([-210, 182, -10], [-208, 182, -10]), 'oak_log, birch_log', 'gold_block']);
  // The global mask.
  steps.push(['fill', ...box([-205, 165, -10], [-203, 172, -8]), 'glass', '--mask', '=y<169']);
  steps.push([negative ? 'discard' : 'save']);

  let previewed = NaN;
  let shared = NaN;
  for (const s of steps) {
    const r = cubit(['stage', world, ...s], env);
    const last = r.out.split(/\r?\n/).filter(Boolean).pop() ?? '';
    if (s.includes('%50')) {
      const n = Number(/ ([\d]+) blocks/.exec(last)?.[1] ?? NaN);
      if (s[0] === 'preview') previewed = n;
      else shared = n;
    }
    if (!r.ok) {
      console.log(`  ${s.join(' ')}: ${last}`);
      return false;
    }
  }
  console.log(`  ${steps.length} steps staged; %50 changed ${shared} of 500 (the preview said ${previewed})`);
  console.log(`  verify: ${verify(world)}`);

  const tagChecks = [];
  for (const x of xs) {
    // The row is gold exactly where the copy is in the tag (or, for !##planks, is not).
    tagChecks.push(`execute if block ${x} 150 -4 #minecraft:logs unless block ${x} 150 -2 minecraft:gold_block run say TAG-MISMATCH`);
    tagChecks.push(`execute unless block ${x} 150 -4 #minecraft:logs if block ${x} 150 -2 minecraft:gold_block run say TAG-MISMATCH`);
    tagChecks.push(`execute if block ${x} 150 -8 #minecraft:planks if block ${x} 150 -6 minecraft:gold_block run say TAG-MISMATCH`);
    tagChecks.push(`execute unless block ${x} 150 -8 #minecraft:planks unless block ${x} 150 -6 minecraft:gold_block run say TAG-MISMATCH`);
  }
  const expected = [
    blockIs('LOG-GOLD', [X0, 150, -2], 'gold_block'),
    blockIs('PLANKS-KEPT', [xs[4], 150, -2], 'oak_planks'),
    blockIs('NOT-PLANKS-GOLD', [xs[5], 150, -6], 'gold_block'),
    blockIs('ON-STONE', [-228, 151, 4], 'glass'),
    blockIs('BESIDE-NOT-ON', [-229, 151, 4], 'air'),
    blockIs('UNDER-STONE', [-226, 159, 4], 'glass'),
    blockIs('BESIDE-NOT-UNDER', [-227, 159, 4], 'air'),
    ...[[-236, 150, 0], [-234, 150, 0], [-235, 151, 0], [-235, 149, 0], [-235, 150, 1], [-235, 150, -1]].map((p, i) => blockIs(`FACE-${i}`, p, 'glass')),
    blockIs('DIAMOND-KEPT', [-235, 150, 0], 'diamond_block'),
    blockIs('EDGE-NOT-FACE', [-236, 151, 0], 'air'),
    blockIs('SHELL-CORNER', [-222, 150, -5], 'glass'),
    blockIs('SHELL-ACROSS-BORDER', [-220, 152, -1], 'glass'),
    blockIs('SHELL-FAR-FACE', [-220, 152, -5], 'glass'),
    blockIs('INSIDE-KEPT', [-220, 152, -3], 'stone'),
    blockIs('EVEN', [-230, 165, -10], 'glass'),
    blockIs('ODD', [-229, 165, -10], 'stone'),
    blockIs('EVEN-2', [-225, 165, -3], 'glass'),
    blockIs('IN-BIOME', [-246, 180, -8], 'glass'),
    blockIs('IN-BIOME-2', [-242, 177, -11], 'glass'),
    blockIs('OUT-OF-BIOME', [-238, 180, -8], 'air'),
    blockIs('OUT-OF-BIOME-2', [-250, 180, -8], 'air'),
    blockIs('LENIENT-X', [-210, 176, -10], 'gold_block'),
    blockIs('LENIENT-Y-KEPT', [-209, 176, -10], 'oak_log'),
    blockIs('LENIENT-STONE', [-207, 176, -10], 'gold_block'),
    blockIs('STRICT-X', [-210, 178, -10], 'gold_block'),
    blockIs('STRICT-STONE-KEPT', [-207, 178, -10], 'stone'),
    blockIs('OAK-NOT-BIRCH', [-210, 180, -10], 'gold_block'),
    blockIs('BIRCH-KEPT', [-209, 180, -10], 'birch_log'),
    blockIs('PLANKS-NOT-LOGS', [-208, 180, -10], 'oak_planks'),
    blockIs('LIST-OAK', [-210, 182, -10], 'gold_block'),
    blockIs('LIST-BIRCH', [-209, 182, -10], 'gold_block'),
    blockIs('LIST-PLANKS-KEPT', [-208, 182, -10], 'oak_planks'),
    blockIs('GLOBAL-BELOW', [-204, 168, -9], 'glass'),
    blockIs('GLOBAL-ABOVE', [-204, 169, -9], 'air'),
  ];
  const area = forceload(version, [-253, -13, -130, 6]);
  // The 500 stones' glass, counted by cloning it alone beside them.
  const count = 'clone -250 165 -10 -241 169 -1 -150 165 -10 filtered minecraft:glass force';
  const log = await runServer(dir, java, [...area, 'say LOADED', '', '', ...expected.map((e) => e[1]), ...tagChecks, count]);
  const counted = Number(/Successfully cloned (\d+) block|(\d+) blocks? cloned/.exec(log)?.slice(1).find(Boolean) ?? 0);
  const said = saidIn(log);
  const mismatched = log.split(/\r?\n/).filter((l) => /\[Server\] TAG-MISMATCH/.test(l)).length;
  console.log(`  tags: ${mismatched} positions where the game's tags and Cubit's disagree; the game counted ${counted} glass of the share`);
  if (negative) {
    const ok = mismatched > 0 && expected.filter(([w]) => !/KEPT|NOT|ODD|OUT-OF|ABOVE/.test(w)).every(([w]) => !said.has(w));
    console.log(`  negative control: ${ok ? 'PASS' : 'FAIL'}`);
    return ok;
  }
  const shareOk = shared === previewed && shared === counted && shared > 200 && shared < 300;
  const ok = report({ expected, log, negative, extraOk: mismatched === 0 && shareOk });
  if (!shareOk) console.log(`  share: Cubit ${shared}, preview ${previewed}, the game ${counted}`);
  console.log(`  verify after the game saved: ${verify(world)}`);
  return ok;
});
