// The copying half of bedrock-entity-convert.mjs: copies a box from one
// world and pastes it into another through the app's native module, as the
// app does when a copy goes from one world's view to another's, and saves;
// then prints what the paste said of the copy (`clipboardFit`: entities
// converted between the editions, and what did not convert). In its own
// process, so the worlds are free when the servers start.
//
//   node tools/gate/convert-paste.mjs <cubit_node.node> <from world> <to world> x1 y1 z1 x2 y2 z2 x y z [owner]
//
// With an owner (a Java player's UUID or a Bedrock player's record key),
// tamed animals are given to that player of the world pasted into.
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const n = require(process.argv[2]);
const [from, to] = [process.argv[3], process.argv[4]];
const [x1, y1, z1, x2, y2, z2, x, y, z] = process.argv.slice(5, 14).map(Number);
const source = await n.openEditor(from);
const copied = await source.copy('overworld', { kind: 'box', from: [x1, y1, z1], to: [x2, y2, z2] });
console.log(`  copied: ${JSON.stringify(copied)}`);
await source.discard();
const target = await n.openEditor(to);
if (process.argv[14]) target.setPetOwner(process.argv[14]);
const fit = target.clipboardFit();
console.log(`  fit: ${JSON.stringify(fit)}`);
const pasted = await target.paste({ name: 'Paste', dimension: 'overworld', at: [x, y, z], quarters: 0, mirror: 'none', includeAir: true });
console.log(`  pasted: ${JSON.stringify(pasted.summary ?? pasted)}`);
console.log(`  saved: ${JSON.stringify(await target.save())}`);
console.log(`FIT ${JSON.stringify(fit)}`);
