// The editing half of bedrock-block-data.mjs: places the blocks of its plan
// in a Bedrock world through the app's native module, as the app does, makes
// its moves, and saves (or with --negative discards). Then it opens the
// world again and places the same blocks: Cubit reads each block back as
// placed where that changes nothing. In its own process, so the world is
// free when the server starts.
//
//   node tools/gate/bedrock-block-data-edit.mjs <cubit_node.node> <world> <plan.json> [--negative]
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const n = require(process.argv[2]);
const world = process.argv[3];
const plan = JSON.parse(readFileSync(process.argv[4], 'utf8'));
const dimension = 'overworld';
const place = (ed, p) => ed.apply({ name: 'Place', dimension, from: p.at, to: p.at, pattern: [{ block: p.block, weight: 1 }], mask: undefined, region: undefined });

let ed = await n.openEditor(world);
let placed = 0;
for (const p of plan.blocks) placed += (await place(ed, p)).summary?.blocks ?? 0;
console.log(`  placed: ${placed} blocks of ${plan.blocks.length}`);
for (const m of plan.moves) {
  const r = await ed.moveRegion({ name: 'Move', dimension, region: { kind: 'box', from: m.from, to: m.to }, by: m.by, includeAir: true, leave: [] });
  console.log(`  moved: ${r.summary?.blocks} blocks`);
}
const saved = process.argv.includes('--negative') ? await ed.discard() : await ed.save();
console.log(`  saved: ${JSON.stringify(saved)}`);
await ed.close?.();

// Read back: placing the same blocks again changes none of them.
ed = await n.openEditor(world);
let again = 0;
let lone = 0;
const changed = [];
for (const p of plan.blocks) {
  const b = (await place(ed, p)).summary?.blocks ?? 0;
  // A lone half of a double chest is written as a single chest: placed again, it changes.
  if (p.lone) {
    lone += b;
    continue;
  }
  again += b;
  if (b) changed.push(`${p.block} at ${p.at.join(' ')}`);
}
await ed.discard();
console.log(`  again: ${again} blocks${changed.length ? `; first ${changed.slice(0, 4).join(', ')}` : ''}`);
console.log(`  lone half again: ${lone} blocks`);
