// Writes what each block state is to the blocks beside it that join (fences,
// panes, walls, redstone) into crates/cubit-registry/data/<data version>.sides.txt:
//
//   node tools/registry/sides.mjs <version>
//
// java/cubit/tools/Sides.java asks the game's own code; its bits are
// described there and in crates/cubit-registry/src/joins.rs. One version is
// enough: a world of before 1.13, or of an older Bedrock, is drawn by today's
// rules.
//
// The version's client jar and corpus server must exist (tools/corpus/build.mjs).
import { writeFileSync } from 'node:fs';
import path from 'node:path';

import { compileTools, jarEntry, jdk, repo, runGameTool } from './lib.mjs';

const [version] = process.argv.slice(2);
if (!version) throw new Error('usage: sides.mjs <version>');

/** The lines of one block: one value, the fewest properties that decide it, or every state. */
function blockLines(id, states) {
  if (new Set(states.map((s) => s.value)).size === 1) return [`${id} ${states[0].value}`];
  const keys = Object.keys(states[0].props);
  const sets = Array.from({ length: (1 << keys.length) - 1 }, (_, i) => keys.filter((_, k) => ((i + 1) >> k) & 1)).sort((a, b) => a.length - b.length);
  for (const set of sets) {
    const by = new Map();
    if (states.every((s) => { const v = set.map((k) => s.props[k]).join(','); if (!by.has(v)) by.set(v, s.value); return by.get(v) === s.value; })) {
      return [`${id} ${set.join(',')} ${[...by].map(([v, b]) => `${v}:${b}`).join(' ')}`];
    }
  }
  throw new Error(`${id}: its properties do not decide it`);
}

const bin = await jdk();
const { classes, remove } = compileTools(bin, 'sides');
try {
  const { stdout, client } = await runGameTool(classes, version, 'Sides');
  const dataVersion = JSON.parse(jarEntry(bin, client, 'version.json')).world_version;
  const byBlock = new Map();
  for (const [, id, props, value] of stdout.matchAll(/^([a-z0-9_:]+)(?:\[([^\]]*)\])? ([0-9a-f]+)\r?$/gm)) {
    if (!byBlock.has(id)) byBlock.set(id, []);
    byBlock.get(id).push({ props: Object.fromEntries((props ?? '').split(',').filter(Boolean).map((p) => p.split('='))), value });
  }
  const bits = (id, n = 0) => parseInt(byBlock.get(id)[n].value, 16);
  if ((bits('minecraft:stone') & 0x7ff) !== 0x7ff || bits('minecraft:air') !== 0 || !(bits('minecraft:oak_leaves') & 0x1000) || !(bits('minecraft:oak_planks') & 0x2000) || bits('minecraft:stone') & 0x2000) throw new Error('the tool is not reading the game right');
  const lines = [...byBlock].sort(([a], [b]) => a.localeCompare(b)).flatMap(([id, states]) => blockLines(id, states));
  const out = path.join(repo, 'crates', 'cubit-registry', 'data', `${dataVersion}.sides.txt`);
  writeFileSync(out, [
    `# What the block states of ${version} (data version ${dataVersion}) are to the blocks beside them, as the`,
    "# game's own code computes it: tools/registry/sides.mjs. \"<id> <bits>\", or \"<id> <property>[,...]",
    '# <value>[,...]:<bits>..." where properties decide. The bits, in hexadecimal: crates/cubit-registry/src/joins.rs.',
    ...lines, '',
  ].join('\n'));
  console.log(`${version}: ${byBlock.size} blocks -> ${path.relative(repo, out)}`);
} finally {
  remove();
}
