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

/** WorldEdit's newest release for a server of `version`, a beta where there is no other; downloaded once and checked. */
export async function worldEditJar(version) {
  const query = `loaders=${encodeURIComponent('["paper"]')}&game_versions=${encodeURIComponent(JSON.stringify([version]))}`;
  const res = await fetch(`https://api.modrinth.com/v2/project/worldedit/version?${query}`, { headers: { 'User-Agent': 'cubit-gate' } });
  if (!res.ok) throw new Error(`Modrinth: HTTP ${res.status}`);
  const all = await res.json();
  const chosen = all.find((v) => v.version_type === 'release') ?? all[0];
  if (!chosen) throw new Error(`WorldEdit has no build for ${version}`);
  const file = chosen.files.find((f) => f.primary) ?? chosen.files[0];
  const jar = path.join(corpus, 'worldedit', file.filename);
  const sum = (bytes) => createHash('sha512').update(bytes).digest('hex');
  if (!existsSync(jar) || sum(readFileSync(jar)) !== file.hashes.sha512) {
    const bytes = Buffer.from(await (await fetch(file.url, { headers: { 'User-Agent': 'cubit-gate' } })).arrayBuffer());
    if (sum(bytes) !== file.hashes.sha512) throw new Error(`${file.filename}: SHA-512 does not match`);
    mkdirSync(path.dirname(jar), { recursive: true });
    writeFileSync(jar, bytes);
  }
  console.log(`  WorldEdit ${chosen.version_number}`);
  return jar;
}
