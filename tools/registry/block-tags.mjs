// Writes the block tags of game versions, from each version's built-in data
// pack, into crates/cubit-registry/data/<data version>.block-tags.txt:
//
//   node tools/registry/block-tags.mjs <version>...
//
// A tag is `data/<namespace>/tags/block/<path>.json` in the client jar
// (`tags/blocks/` before 1.21), a list of blocks and other tags (`#name`),
// some entries `{"id": ..., "required": false}`. The table writes each tag
// with the blocks it holds, tags inside it followed, so a mask's `##logs`
// needs no further reading. An optional entry is counted as present, as
// the game counts it when the block exists, which in a vanilla data pack it
// does.
import { mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';

import { corpus, download, exe, jarEntry, jdk, repo, versionInfo } from './lib.mjs';

const versions = process.argv.slice(2);
if (versions.length === 0) throw new Error('usage: block-tags.mjs <version>...');

const resource = (id) => (id.includes(':') ? id : `minecraft:${id}`);

/** Every file below a folder, as paths relative to it with forward slashes. */
function files(dir, base = dir) {
  return readdirSync(dir).flatMap((name) => {
    const full = path.join(dir, name);
    return statSync(full).isDirectory() ? files(full, base) : [path.relative(base, full).split(path.sep).join('/')];
  });
}

const bin = await jdk();
for (const version of versions) {
  const info = await versionInfo(version);
  const client = path.join(corpus, 'clients', `${version}.jar`);
  await download(info.downloads.client.url, client, 'sha1', info.downloads.client.sha1);
  // Clients before 1.14 have no version.json; 1.13.2 is data version 1631.
  const dataVersion = version === '1.13.2' ? 1631 : JSON.parse(jarEntry(bin, client, 'version.json')).world_version;
  if (!Number.isInteger(dataVersion)) throw new Error(`${version}: no world_version in version.json`);
  const work = mkdtempSync(path.join(os.tmpdir(), 'cubit-tags-'));
  try {
    const r = spawnSync(path.join(bin, exe('jar')), ['xf', client, 'data'], { cwd: work });
    if (r.status !== 0) throw new Error(`${version}: jar xf data failed`);
    const raw = new Map();
    for (const file of files(path.join(work, 'data'))) {
      const m = /^([^/]+)\/tags\/blocks?\/(.+)\.json$/.exec(file);
      if (!m) continue;
      const json = JSON.parse(readFileSync(path.join(work, 'data', file), 'utf8'));
      const values = (json.values ?? []).map((v) => (typeof v === 'string' ? v : v.id)).filter((v) => typeof v === 'string');
      raw.set(`${m[1]}:${m[2]}`, values.map((v) => (v.startsWith('#') ? `#${resource(v.slice(1))}` : resource(v))));
    }
    const members = (tag, seen = new Set()) => {
      if (seen.has(tag)) return [];
      seen.add(tag);
      return (raw.get(tag) ?? []).flatMap((v) => (v.startsWith('#') ? members(v.slice(1), seen) : [v]));
    };
    const lines = [...raw.keys()].sort().map((tag) => [tag, ...[...new Set(members(tag))].sort()].join(' '));
    const logs = lines.find((l) => l.startsWith('minecraft:logs '));
    if (!logs || !logs.includes(' minecraft:oak_log')) throw new Error(`${version}: minecraft:logs holds no oak_log; the jar was not read right`);
    if (raw.size < 30) throw new Error(`${version}: only ${raw.size} tags`);
    const out = path.join(repo, 'crates', 'cubit-registry', 'data', `${dataVersion}.block-tags.txt`);
    writeFileSync(
      out,
      [
        `# Block tags of ${version} (data version ${dataVersion}), from its built-in data pack:`,
        '# tools/registry/block-tags.mjs. "<tag> <block>...": the blocks each tag holds, tags inside it followed.',
        ...lines,
        '',
      ].join('\n'),
    );
    console.log(`${version}: ${raw.size} tags -> ${path.relative(repo, out)}`);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}
