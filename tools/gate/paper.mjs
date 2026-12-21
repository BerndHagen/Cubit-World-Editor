// Paper's server, for the gates that need one of the Bukkit family.
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';

import { corpus } from './lib.mjs';

/** The latest stable Paper build of a version, downloaded once and checked. */
export async function paperJar(version) {
  const dir = path.join(corpus, 'paper', version);
  const jar = path.join(dir, 'server.jar');
  const sumFile = path.join(dir, 'server.jar.sha256');
  const sha256 = (file) => createHash('sha256').update(readFileSync(file)).digest('hex');
  if (existsSync(jar) && existsSync(sumFile) && sha256(jar) === readFileSync(sumFile, 'utf8').trim()) return jar;
  const res = await fetch(`https://fill.papermc.io/v3/projects/paper/versions/${version}/builds/latest`, { headers: { 'User-Agent': 'cubit-gate' } });
  if (!res.ok) throw new Error(`Paper has no build of ${version}: ${res.status}`);
  const build = await res.json();
  const download = build.downloads['server:default'];
  const bytes = Buffer.from(await (await fetch(download.url, { headers: { 'User-Agent': 'cubit-gate' } })).arrayBuffer());
  const got = createHash('sha256').update(bytes).digest('hex');
  if (got !== download.checksums.sha256) throw new Error(`${download.name}: SHA-256 ${got}, expected ${download.checksums.sha256}`);
  mkdirSync(dir, { recursive: true });
  writeFileSync(jar, bytes);
  writeFileSync(sumFile, `${got}\n`);
  console.log(`  downloaded ${download.name} (build ${build.id})`);
  return jar;
}
