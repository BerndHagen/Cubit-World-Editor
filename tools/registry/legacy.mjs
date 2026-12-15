// Writes the tables the game flattens pre-1.13 data with into
// crates/cubit-datafix/data/flattening.txt:
//
//   node tools/registry/legacy.mjs [version]
//
// The tables are in the game's DataFixer code, which every release still
// carries: java/cubit/tools/Legacy.java reads them out of its classes
// (BlockStateData, ChunkPalettedStorageFix's MappingConstants, ItemIdFix,
// ItemStackTheFlatteningFix, EntityIdFix, BlockEntityIdFix), from 26.3's
// client jar unless another version is named. Each state is written as
// `minecraft:name[key=value,...]`.
//
// The version's client jar and corpus server must exist (tools/corpus/build.mjs).
import { writeFileSync } from 'node:fs';
import path from 'node:path';

import { compileTools, jdk, repo, runGameTool } from './lib.mjs';

const version = process.argv[2] ?? '26.3';

/** A state as the game prints a Dynamic's value, `{Name:"minecraft:oak_log",Properties:{axis:"y"}}`, as `minecraft:oak_log[axis=y]`. */
function state(text) {
  const name = /"?Name"?\s*:\s*"([^"]+)"/.exec(text)?.[1];
  if (!name) throw new Error(`no Name in ${text}`);
  const props = /"?Properties"?\s*:\s*\{([^}]*)\}/.exec(text)?.[1];
  if (!props || !props.trim()) return name;
  const pairs = props
    .split(',')
    .map((p) => p.split(':').map((s) => s.trim().replace(/^"|"$/g, '')))
    .sort(([a], [b]) => a.localeCompare(b));
  return `${name}[${pairs.map(([k, v]) => `${k}=${v}`).join(',')}]`;
}

const bin = await jdk();
const { classes, remove } = compileTools(bin, 'legacy');
try {
  const { stdout } = await runGameTool(classes, version, 'Legacy');
  const lines = [];
  const count = {};
  for (const line of stdout.split(/\r?\n/)) {
    const f = line.split('\t');
    const kind = f[0];
    if (!['block', 'fix', 'virtual', 'single', 'map', 'dye', 'item', 'flatten', 'ids', 'damage', 'entity', 'blockentity', 'spawnegg', 'enchantment', 'painting', 'fallingblock', 'shulkercolor', 'nameable', 'renameentity', 'renameblock', 'renameitem'].includes(kind)) continue;
    count[kind] = (count[kind] ?? 0) + 1;
    if (kind === 'block') lines.push(`block\t${f[1]}\t${state(f[2])}`);
    else if (kind === 'single') lines.push(`single\t${f[1]}\t${state(f[2])}`);
    else if (kind === 'map') lines.push(`map\t${f[1]}\t${f[2]}\t${state(f[3])}`);
    else lines.push(f.join('\t'));
  }
  // The tool is reading the game right: stone, granite, an oak log's axis, the pots and doors.
  const has = (l) => {
    if (!lines.includes(l)) throw new Error(`missing "${l}": the tool is not reading the game right`);
  };
  has('block\t16\tminecraft:stone');
  has('block\t17\tminecraft:granite');
  has('block\t272\tminecraft:oak_log[axis=y]');
  if (count.block !== 4096 || !count.map || !count.item || !count.flatten || !count.entity) throw new Error(`incomplete: ${JSON.stringify(count)}`);
  const out = path.join(repo, 'crates', 'cubit-datafix', 'data', 'flattening.txt');
  writeFileSync(
    out,
    [
      `# The tables the game's DataFixer flattens pre-1.13 data with, read out of ${version}'s own classes by`,
      '# tools/registry/legacy.mjs (java/cubit/tools/Legacy.java); see that file for what each kind of line is.',
      ...lines,
      '',
    ].join('\n'),
  );
  console.log(`${version}: ${JSON.stringify(count)} -> ${path.relative(repo, out)}`);
} finally {
  remove();
}
