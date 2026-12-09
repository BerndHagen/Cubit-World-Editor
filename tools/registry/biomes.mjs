// Writes the biomes of game versions into
// crates/cubit-registry/data/<data version>.biomes.txt, from each version's
// own game:
//
//   node tools/registry/biomes.mjs <version>...
//
// - From 1.19.4 the client jar holds a file per biome
//   (data/minecraft/worldgen/biome); their names are the list.
// - 1.14.4 to 1.18.2: java/cubit/tools/Biomes.java asks the game's biome
//   registry (through Mojang's mappings) for each biome's numeric id and
//   name. Chunks before 1.18 store the ids; from 1.18 they store names, and
//   only the names are written.
// - 1.13.2 has no mappings: its biomes are registered in code as pairs of
//   an id and a name, which javap reads from the class that holds them.
//
// The version's client jar and corpus server and world must exist
// (tools/corpus/build.mjs).
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { compileTools, corpus, download, exe, jarEntries, jdk, repo, runGameTool, versionInfo } from './lib.mjs';

const versions = process.argv.slice(2);
if (versions.length === 0) throw new Error('usage: biomes.mjs <version>...');
const cubitExe = path.join(repo, 'target', 'release', exe('cubit'));

/** The data version the corpus world of `version` was saved with. */
function dataVersionOf(version) {
  const r = spawnSync(cubitExe, ['info', path.join(corpus, 'worlds', version)], { encoding: 'utf8' });
  const dv = Number(/^DataVersion\s+(\d+)/m.exec(r.stdout)?.[1]);
  if (!Number.isInteger(dv)) throw new Error(`${version}: cubit info names no data version (build cubit-cli in release first): ${r.stdout}${r.stderr}`);
  return dv;
}

/** 1.13's biomes as registered in its code: each `bipush/sipush id`, `ldc "name"` pair of the class holding them. */
function fromBytecode(bin, client) {
  const work = mkdtempSync(path.join(os.tmpdir(), 'cubit-biomes-1.13-'));
  try {
    if (spawnSync(path.join(bin, exe('jar')), ['xf', client], { cwd: work }).status !== 0) throw new Error(`jar xf ${client} failed`);
    // The class that registers them pushes an id immediately before each name.
    const candidates = readdirSync(work).filter((f) => f.endsWith('.class') && readFileSync(path.join(work, f)).includes('mushroom_field_shore'));
    let best = [];
    for (const holder of candidates) {
      const r = spawnSync(path.join(bin, exe('javap')), ['-c', '-p', '-constants', holder], { cwd: work, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
      const pairs = [];
      let id = null;
      for (const line of r.stdout.split(/\r?\n/)) {
        if (!/^\s+\d+: /.test(line)) continue;
        const push = /\b(?:bipush|sipush)\s+(-?\d+)|\biconst_(\d)/.exec(line);
        const name = /\bldc(?:_w)?\s.*\/\/ String ([a-z_]+)$/.exec(line);
        if (name && id !== null) pairs.push([id, `minecraft:${name[1]}`]);
        id = push ? Number(push[1] ?? push[2]) : null;
      }
      if (pairs.length > best.length) best = pairs;
    }
    return best;
  } finally {
    rmSync(work, { recursive: true, force: true, maxRetries: 5 });
  }
}

const bin = await jdk();
const { classes, remove } = compileTools(bin, 'biomes');
try {
  for (const version of versions) {
    const dv = dataVersionOf(version);
    const info = await versionInfo(version);
    const client = path.join(corpus, 'clients', `${version}.jar`);
    await download(info.downloads.client.url, client, 'sha1', info.downloads.client.sha1);
    const files = jarEntries(bin, client)
      .map((e) => /^data\/minecraft\/worldgen\/biome\/([a-z0-9_]+)\.json$/.exec(e)?.[1])
      .filter(Boolean)
      .map((n) => `minecraft:${n}`);
    let lines;
    let source;
    if (files.length > 0) {
      lines = files.sort();
      source = 'the biome files of its client jar';
    } else if (info.downloads.client_mappings) {
      const { stdout } = await runGameTool(classes, version, 'Biomes');
      const pairs = stdout
        .split(/\r?\n/)
        .filter(Boolean)
        .map((l) => l.split('\t'))
        .map(([i, n]) => [Number(i), n]);
      // Chunks store names from 1.18 (data version 2860) on.
      lines = dv >= 2860 ? pairs.map(([, n]) => n).sort() : pairs.sort((a, b) => a[0] - b[0]).map(([i, n]) => `${i}\t${n}`);
      source = "the game's biome registry";
    } else {
      lines = fromBytecode(bin, client)
        .sort((a, b) => a[0] - b[0])
        .map(([i, n]) => `${i}\t${n}`);
      source = 'the id and name pairs its code registers';
    }
    if (lines.length < 40) throw new Error(`${version}: only ${lines.length} biomes`);
    const out = path.join(repo, 'crates', 'cubit-registry', 'data', `${dv}.biomes.txt`);
    const what = lines[0].includes('\t') ? 'numeric id (as its chunks store it), a tab, name' : 'name (as its chunks store it)';
    writeFileSync(out, [`# The biomes of ${version} (data version ${dv}), from ${source}: ${what}.`, '# Written by tools/registry/biomes.mjs.', ...lines, ''].join('\n'));
    console.log(`${version}: ${lines.length} biomes -> ${path.relative(repo, out)}`);
  }
} finally {
  remove();
}
