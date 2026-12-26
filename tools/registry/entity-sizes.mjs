// Writes each entity type's width and height, as the game gives them, to
// app/src/lib/entitySizes.json, for the view's outlines of entities while
// Inspect is chosen:
//
//   node tools/registry/entity-sizes.mjs [version]
//
// From 26.4.1's client jar unless another version is named
// (java/cubit/tools/EntitySizes.java). Kinds the table lacks (newer or
// older ones) are drawn as a block.
import { writeFileSync } from 'node:fs';
import path from 'node:path';

import { compileTools, jdk, repo, runGameTool } from './lib.mjs';

const version = process.argv[2] ?? '26.4.1';
const bin = await jdk();
const { classes, remove } = compileTools(bin, 'entity-sizes');
try {
  const { stdout } = await runGameTool(classes, version, 'EntitySizes');
  const sizes = {};
  for (const line of stdout.split(/\r?\n/)) {
    const m = /^(minecraft:[a-z0-9_]+) ([\d.]+) ([\d.]+)$/.exec(line.trim());
    if (m) sizes[m[1]] = [Number(m[2]), Number(m[3])];
  }
  const n = Object.keys(sizes).length;
  if (n < 100) throw new Error(`only ${n} entity types read`);
  const file = path.join(repo, 'app', 'src', 'lib', 'entitySizes.json');
  writeFileSync(file, `${JSON.stringify({ version, sizes }, null, 0)}\n`);
  console.log(`${n} entity types from ${version} written to ${path.relative(repo, file)}`);
} finally {
  remove();
}
