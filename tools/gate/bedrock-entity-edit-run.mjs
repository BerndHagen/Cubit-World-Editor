// The editing half of bedrock-entity-edit.mjs: copies, moves and cuts
// entities of a Bedrock world through the app's native module, as the app
// does, and saves (or with --negative discards). In its own process, so the
// world is free when the server starts.
//
//   node tools/gate/bedrock-entity-edit-run.mjs <cubit_node.node> <world> [--negative]
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const n = require(process.argv[2]);
const world = process.argv[3];
const ed = await n.openEditor(world);
const box = (from, to) => ({ kind: 'box', from, to });
const say = (label, r) => console.log(`  ${label}: ${r.summary ? `${r.summary.blocks} blocks, ${r.summary.entities} entities, ${r.summary.chunks} chunks` : JSON.stringify(r.clipboard ?? r)}`);

// A: an armor stand and a chest minecart with diamonds, copied and pasted a quarter turn clockwise.
say('copy A', await ed.copy('overworld', box([2, 151, 3], [7, 152, 6])));
say('paste A', await ed.paste({ name: 'Paste', dimension: 'overworld', at: [2, 151, 20], quarters: 1, mirror: 'none', includeAir: true }));
// B: an armor stand and a boat, moved 10 south.
say('move B', await ed.moveRegion({ name: 'Move', dimension: 'overworld', region: box([19, 151, 3], [23, 152, 6]), by: [0, 0, 10], includeAir: true, leave: [] }));
// C: an armor stand, cut.
say('cut C', await ed.cut('overworld', box([35, 151, 3], [37, 152, 6])));
// D: a pig with a zombie riding it, in its cell, copied 26 south.
say('copy D', await ed.copy('overworld', box([50, 150, 3], [54, 154, 6])));
say('paste D', await ed.paste({ name: 'Paste', dimension: 'overworld', at: [50, 150, 29], quarters: 0, mirror: 'none', includeAir: true }));
// E: an armor stand of the Nether, moved 8 east.
say('move E', await ed.moveRegion({ name: 'Move', dimension: 'nether', region: box([3, 101, 3], [5, 102, 6]), by: [8, 0, 0], includeAir: true, leave: [] }));
const saved = process.argv.includes('--negative') ? await ed.discard() : await ed.save();
console.log(`  saved: ${JSON.stringify(saved)}`);
await ed.close?.();
