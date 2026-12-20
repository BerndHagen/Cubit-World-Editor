// Worlds of older Bedrock versions, made by Mojang's server of each: the
// corpus of tools/gate/bedrock-old.mjs.
//
//   node tools/corpus/bedrock-old.mjs [<version>...]
//
// The servers (Mojang's downloads, checked by their SHA-256) go to
// bedrock/old-servers/<version> of the corpus, the worlds to
// bedrock/old-worlds/<version>. An old server loads no land without a
// player, and a ticking area can be added only once there is land; so one is
// written into the world it has made (cubit-leveldb's `put` example), and it
// loads that at its next start. In it the server places the blocks, chest,
// sign and mobs of `WANTED`, saves and stops.
//
// Running the servers accepts the Minecraft EULA and Privacy Policy.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { server } from '../gate/bedrock.mjs';
import { corpus, repo } from '../gate/lib.mjs';

const SERVERS = {
  '1.6.1.0': '6354e0a2376f52ba1973f836e2b17ca6f5ac18568ea3e97511c528f14cb5056d',
  '1.8.0.24': 'c076eb0a730599408677bbca1029a04035e6e7266da39f8aebdac4e90a184ac5',
  '1.12.0.28': '5f979b8325309f6dbf65cf544146460ab27bc65204653a54ac1327041fb27538',
  '1.13.3.0': 'f2dee471d8dc618065f83e00ca16076b2064e99717c9fda47e0573773870b865',
  '1.14.60.5': 'b4a2abebb6e47bfe7212e849547c16efe2210a99da84ff3eec30e5f90c139ec1',
  '1.16.40.02': 'df5f0fc17122ed7a10352b2c9d5082d03c5f0c6e34aa96867c77c9a1659a5c9e',
  '1.16.201.02': 'f62b10bd5f7fa2a0791142cf210e5dfb2c6964b323199337648fa48b913c3efd',
  '1.17.41.01': '5195533de3e4f19e95522aa960d6aec9d7771e53ec4ec14b87439b1cacd45172',
  '1.18.2.03': 'cfc66e8cb73646a26bcc48843483f76cf1187b7e465999f2161265788d0bca55',
};
/** The ticking area, in chunks. */
const AREA = [0, 0, 5, 5];
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

/** One little-endian NBT compound of ints, bytes and strings, without a name. */
function nbt(values) {
  const parts = [Buffer.from([10, 0, 0])];
  for (const [k, [kind, v]] of Object.entries(values)) {
    const head = Buffer.alloc(3 + k.length);
    head[0] = kind;
    head.writeUInt16LE(k.length, 1);
    head.write(k, 3);
    const body = kind === 1 ? Buffer.from([v]) : kind === 3 ? Buffer.alloc(4) : Buffer.alloc(2 + v.length);
    if (kind === 3) body.writeInt32LE(v);
    if (kind === 8) (body.writeUInt16LE(v.length), body.write(v, 2));
    parts.push(head, body);
  }
  return Buffer.concat([...parts, Buffer.from([0])]);
}

async function download(version) {
  const dir = path.join(corpus, 'bedrock', 'old-servers', version);
  if (existsSync(path.join(dir, 'bedrock_server.exe'))) return dir;
  mkdirSync(dir, { recursive: true });
  const url = `https://www.minecraft.net/bedrockdedicatedserver/bin-win/bedrock-server-${version}.zip`;
  const res = await fetch(url, { headers: { 'user-agent': 'Mozilla/5.0' } });
  if (!res.ok) throw new Error(`${url}: ${res.status}`);
  const bytes = Buffer.from(await res.arrayBuffer());
  const sha = createHash('sha256').update(bytes).digest('hex');
  if (sha !== SERVERS[version]) throw new Error(`${version}: SHA-256 ${sha}, expected ${SERVERS[version]}`);
  writeFileSync(path.join(dir, 'bds.zip'), bytes);
  // Windows' own tar unpacks zip files.
  const r = spawnSync('tar', ['-xf', 'bds.zip'], { cwd: dir });
  if (r.status !== 0) throw new Error(`${version} did not unpack`);
  return dir;
}

/** What each world gets: the place from the area's corner, and the command's words after it. */
const WANTED = [
  ['setblock', [8, 200, 8], 'wool 14'],
  ['setblock', [10, 200, 8], 'log 1'],
  ['setblock', [12, 200, 8], 'planks 4'],
  ['setblock', [14, 200, 8], 'stone 3'],
  ['setblock', [8, 200, 10], 'oak_stairs 6'],
  ['setblock', [10, 200, 10], 'stonebrick 2'],
  ['setblock', [12, 200, 10], 'stained_glass 11'],
  ['setblock', [14, 200, 10], 'quartz_block 5'],
  ['setblock', [8, 200, 12], 'chest 2'],
  ['setblock', [10, 200, 12], 'bookshelf'],
  ['setblock', [12, 200, 12], 'glowstone'],
];

for (const version of process.argv.length > 2 ? process.argv.slice(2) : Object.keys(SERVERS)) {
  const from = await download(version);
  const dir = path.join(corpus, 'bedrock', 'work');
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  for (const e of readdirSync(from)) if (!/^bds\.zip|\.pdb$/.test(e)) cpSync(path.join(from, e), path.join(dir, e), { recursive: true });
  const props = path.join(dir, 'server.properties');
  const set = { 'level-name': 'old', 'level-seed': '12345', 'server-port': '19232', 'server-portv6': '19233', 'white-list': 'true', 'allow-list': 'true', 'allow-cheats': 'true' };
  const own = readFileSync(props, 'utf8').split(/\r?\n/);
  writeFileSync(props, own.map((l) => (l.split('=')[0] in set && l.includes('=') ? `${l.split('=')[0]}=${set[l.split('=')[0]]}` : l)).join('\n'));
  const world = path.join(dir, 'worlds', 'old');
  // What an old server says comes in blocks of 4 KB, late: so it is given its time instead.
  let s = server(dir);
  await wait(30000);
  await s.stop();
  const [x1, z1, x2, z2] = AREA;
  const area = { Dimension: [3, 0], IsCircle: [1, 0], MaxX: [3, x2 * 16 + 15], MaxZ: [3, z2 * 16 + 15], MinX: [3, x1 * 16], MinZ: [3, z1 * 16], Name: [8, 'cubit'] };
  const file = path.join(dir, 'area.nbt');
  writeFileSync(file, nbt(area));
  const put = spawnSync(path.join(repo, 'target', 'release', 'examples', process.platform === 'win32' ? 'put.exe' : 'put'), [path.join(world, 'db'), `tickingarea_c0b17000-0000-4000-8000-000000000001=@${file}`], { encoding: 'utf8' });
  if (put.status !== 0) throw new Error(put.stderr || 'Build it first: cargo build --release -p cubit-leveldb --examples');
  s = server(dir);
  await wait(60000);
  const say = async (c) => (s.send(c), await wait(60));
  await say('gamerule domobspawning false');
  for (const [what, [x, y, z], words] of WANTED) await say(`${what} ${x1 * 16 + x} ${y} ${z1 * 16 + z} ${words}`);
  for (const mob of ['cow', 'sheep', 'villager', 'zombie']) await say(`summon ${mob} ${x1 * 16 + 24} 200 ${z1 * 16 + 8}`);
  // A chunk is saved once something in it changed.
  for (let cx = x1; cx <= x2; cx++)
    for (let cz = z1; cz <= z2; cz++) {
      await say(`setblock ${cx * 16 + 1} 250 ${cz * 16 + 1} stone`);
      await say(`setblock ${cx * 16 + 1} 250 ${cz * 16 + 1} gold_block`);
    }
  await wait(3000);
  await s.stop();
  const placed = (s.log.match(/Block placed/g) ?? []).length;
  const to = path.join(corpus, 'bedrock', 'old-worlds', version);
  rmSync(to, { recursive: true, force: true });
  cpSync(world, to, { recursive: true });
  rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
  console.log(`${version}: ${placed} of ${WANTED.length + 2 * (x2 - x1 + 1) * (z2 - z1 + 1)} blocks placed`);
}
