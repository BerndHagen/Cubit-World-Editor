// Which of the 4096 block numbers of before 1.13 (id and metadata) a game
// keeps: every one of them put into one section of a chunk of the corpus's
// world, which the version's own server loads and saves. 1.9 to 1.12 load a
// number none of their blocks is written as as air; 1.8 and older keep all.
//
//   node tools/corpus/block-numbers.mjs 1.12.2
//
// Prints each id and the bits of its metadata, as
// crates/cubit-datafix/data/numbers.txt holds them for 1.12.2 (there with
// tripwire's 0 to 14, which the game reads and then writes as fewer).
import { spawn } from 'node:child_process';
import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { deflateSync, inflateSync } from 'node:zlib';

import { cubit, prepare } from '../gate/lib.mjs';
import { readNbt } from '../gate/mca.mjs';

const version = process.argv[2] ?? '1.12.2';
const G = prepare(path.join(os.tmpdir(), 'cubit-gates'), 'block-numbers', version, 25799);
const [sx, , sz] = /Spawn\s+(-?\d+) (-?\d+) (-?\d+)/.exec(cubit(['info', G.world]).out).slice(1).map(Number);
const [cx, cz] = [sx >> 4, sz >> 4];
const file = path.join(G.world, 'region', `r.${cx >> 5}.${cz >> 5}.mca`);
const slot = 4 * ((cx & 31) + (cz & 31) * 32);

/** The chunk's NBT as stored. */
function stored() {
  const b = readFileSync(file);
  const at = b.readUIntBE(slot, 3) * 4096;
  return inflateSync(b.subarray(at + 5, at + 4 + b.readUInt32BE(at)));
}

const bytes = (name, v) => {
  const head = Buffer.alloc(3 + name.length + 4);
  head[0] = 7;
  head.writeUInt16BE(name.length, 1);
  head.write(name, 3);
  head.writeInt32BE(v.length, 3 + name.length);
  return Buffer.concat([head, v]);
};
const ids = Buffer.from(Array.from({ length: 4096 }, (_, i) => i >> 4));
const data = Buffer.from(Array.from({ length: 2048 }, (_, i) => ((2 * i) & 15) | (((2 * i + 1) & 15) << 4)));
const section = Buffer.concat([
  Buffer.from([1, 0, 1, 0x59, 12]),
  bytes('Blocks', ids),
  bytes('Data', data),
  bytes('BlockLight', Buffer.alloc(2048)),
  bytes('SkyLight', Buffer.alloc(2048, 255)),
  Buffer.from([0]),
]);
const raw = stored();
const k = raw.indexOf(Buffer.from([9, 0, 8, ...Buffer.from('Sections'), 10])) + 12;
const count = Buffer.alloc(4);
count.writeInt32BE(raw.readInt32BE(k) + 1);
const packed = deflateSync(Buffer.concat([raw.subarray(0, k), count, section, raw.subarray(k + 4)]));
const region = readFileSync(file);
const start = Math.ceil(region.length / 4096);
const sectors = Math.ceil((packed.length + 5) / 4096);
const grown = Buffer.alloc((start + sectors) * 4096);
region.copy(grown);
grown.writeUInt32BE(packed.length + 1, start * 4096);
grown[start * 4096 + 4] = 2;
packed.copy(grown, start * 4096 + 5);
grown.writeUIntBE(start, slot, 3);
grown[slot + 3] = sectors;
writeFileSync(file, grown);

await new Promise((resolve) => {
  const server = spawn(G.java, ['-Xmx1G', '-jar', 'server.jar', 'nogui'], { cwd: G.dir });
  let log = '';
  const onData = (d) => {
    log += d;
    // A block set there has the chunk saved.
    if (/Done \(/.test(log)) server.stdin.write(`setblock ${cx * 16 + 8} 250 ${cz * 16 + 8} stone\nsave-all\nstop\n`);
  };
  server.stdout.on('data', onData);
  server.stderr.on('data', onData);
  server.on('exit', resolve);
});
const root = readNbt(stored());
const after = (root.Level ?? root[''].Level).Sections.find((s) => Number(s.Y) === 12);
const masks = new Array(256).fill(0);
for (let i = 0; i < 4096; i++) {
  const meta = (after.Data[i >> 1] >> (4 * (i & 1))) & 15;
  if ((after.Blocks[i] & 255) === i >> 4 && meta === (i & 15)) masks[i >> 4] |= 1 << (i & 15);
}
masks.forEach((m, id) => m && console.log(`${id}\t${m.toString(16)}`));
rmSync(G.dir, { recursive: true, force: true });
