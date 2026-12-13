// The editing half of bedrock-biomes.mjs: sets the biomes of its plan in a
// Bedrock world through the app's native module, as the app does, and saves
// (or with --negative discards). In its own process, so the world is free
// when the server starts.
//
//   node tools/gate/bedrock-biomes-edit.mjs <cubit_node.node> <world> <plan.json> [--negative]
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const n = require(process.argv[2]);
const world = process.argv[3];
const plan = JSON.parse(readFileSync(process.argv[4], 'utf8'));
const ed = await n.openEditor(world);
const dimension = 'overworld';
const box = (from, to) => ({ kind: 'box', from, to });
for (const f of plan.fills) {
  const r = await ed.apply({ name: 'Fill', dimension, from: f.from, to: f.to, pattern: [{ block: f.block, weight: 1 }], mask: undefined, region: undefined });
  console.log(`  fill ${f.block}: ${r.summary?.blocks} blocks`);
}
let cells = 0;
for (const b of plan.biomes) {
  const r = await ed.setBiome({ name: 'Biome', dimension, region: box(b.from, b.to), biome: b.biome });
  cells += r.summary?.biomes ?? 0;
}
console.log(`  biomes: ${plan.biomes.length} operations, ${cells} cells`);
for (const biome of plan.refused) {
  try {
    await ed.setBiome({ name: 'Biome', dimension, region: box([0, 64, 0], [3, 67, 3]), biome });
    console.log(`  ${biome}: ACCEPTED`);
  } catch (e) {
    console.log(`  ${biome}: refused: ${e.message}`);
  }
}
const saved = process.argv.includes('--negative') ? await ed.discard() : await ed.save();
console.log(`  saved: ${JSON.stringify(saved)}`);
