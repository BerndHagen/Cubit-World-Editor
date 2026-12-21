// Litematica gate: Cubit's .litematic files read by Litematica itself, and
// Litematica's read by Cubit, judged by the game's own reading.
//
//   node tools/gate/litematica.mjs <version>... [--negative] [--keep] [--out <folder>]
//
// 1. Cubit saves each structure Mojang ships with the version (its .nbt files,
//    kept by tools/structures/fetch.mjs) as a .litematic.
// 2. Litematica reads each one, without a game window: its own classes on the
//    game's client jar. Every block state, every block's data and every
//    entity must be as the game reads them from Mojang's file.
// 3. Litematica saves what it read as a .litematic of its own, Cubit makes that
//    an .nbt again, and the game's reading of it is compared the same way.
//    (Not from Mojang's files: of those Litematica saves block data without
//    saying where it belongs.)
//
// With --negative each of Cubit's files is of the next structure, so none may match.
//
// Litematica and MaLiLib come from Modrinth, the client and its libraries
// from Mojang, the Fabric loader (whose classes MaLiLib names) and its
// libraries from Fabric's Maven, each checked by its hash and kept in the corpus.
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { corpus, parseArgs, repo, runGates } from './lib.mjs';
import { scratch } from './scratch.mjs';

const { versions, negative, out } = parseArgs();
const agent = { headers: { 'User-Agent': 'cubit-gate' } };
const json = async (url) => {
  const res = await fetch(url, agent);
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
  return res.json();
};
const sum = (algorithm, bytes) => createHash(algorithm).update(bytes).digest('hex');

async function keep(url, algorithm, hash, file) {
  if (existsSync(file) && sum(algorithm, readFileSync(file)) === hash) return file;
  const res = await fetch(url, agent);
  const bytes = Buffer.from(await res.arrayBuffer());
  if (!res.ok || sum(algorithm, bytes) !== hash) throw new Error(`${url}: HTTP ${res.status}, or its hash does not match`);
  mkdirSync(path.dirname(file), { recursive: true });
  writeFileSync(file, bytes);
  return file;
}

/** The work done `width` at a time. */
async function each(items, width, work) {
  const queue = [...items.entries()];
  const results = [];
  await Promise.all(
    Array.from({ length: width }, async () => {
      for (let next = queue.shift(); next; next = queue.shift()) results[next[0]] = await work(next[1], next[0]);
    }),
  );
  return results;
}

async function classpath(version) {
  const jars = path.join(corpus, 'litematica', 'jars');
  const found = [];
  for (const project of ['litematica', 'malilib']) {
    const all = await json(`https://api.modrinth.com/v2/project/${project}/version?game_versions=${encodeURIComponent(JSON.stringify([version]))}`);
    if (!all[0]) throw new Error(`${project} has no build for ${version}`);
    const file = all[0].files.find((f) => f.primary) ?? all[0].files[0];
    found.push(await keep(file.url, 'sha512', file.hashes.sha512, path.join(jars, file.filename)));
    console.log(`  ${file.filename}`);
  }
  const manifest = await json('https://piston-meta.mojang.com/mc/game/version_manifest_v2.json');
  const info = await json(manifest.versions.find((v) => v.id === version).url);
  found.push(await keep(info.downloads.client.url, 'sha1', info.downloads.client.sha1, path.join(corpus, 'clients', `${version}.jar`)));
  const wanted = info.libraries.filter((l) => l.downloads?.artifact && !/:natives-/.test(l.name)).map((l) => l.downloads.artifact);
  found.push(...(await each(wanted, 6, (a) => keep(a.url, 'sha1', a.sha1, path.join(jars, path.basename(a.path))))));
  const loader = (await json('https://meta.fabricmc.net/v2/versions/loader')).find((l) => l.stable).version;
  // The loader and what it is made with, as its launcher profile lists them.
  const profile = await json(`https://meta.fabricmc.net/v2/versions/loader/${version}/${loader}/profile/json`);
  for (const { name, url } of profile.libraries) {
    const [group, id, v] = name.split(':');
    const at = `${url}${group.replaceAll('.', '/')}/${id}/${v}/${id}-${v}.jar`;
    const hash = (await (await fetch(`${at}.sha1`, agent)).text()).trim();
    found.push(await keep(at, 'sha1', hash, path.join(jars, `${id}-${v}.jar`)));
  }
  return found.join(path.delimiter);
}

const run = (file, args, options = {}) =>
  new Promise((resolve, reject) => {
    const p = spawn(file, args, options);
    let text = '';
    p.stdout.on('data', (d) => (text += d));
    p.stderr.on('data', (d) => (text += d));
    p.on('error', reject);
    p.on('close', (code) => resolve({ code, text }));
  });

await runGates(versions, async (version) => {
  const jdk = path.join(corpus, 'java', 'jdk');
  const java = path.join(jdk, readdirSync(jdk)[0], 'bin', process.platform === 'win32' ? 'java.exe' : 'java');
  const cubit = path.join(repo, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
  const jars = await classpath(version);
  const source = path.join(corpus, 'structures', 'vanilla', version);
  if (!existsSync(source)) throw new Error(`No structures of ${version}; run node tools/structures/fetch.mjs`);
  const files = readdirSync(source, { recursive: true }).map(String).filter((f) => f.endsWith('.nbt')).map((f) => path.join(source, f));
  const dir = path.join(out, `litematica-${version}`);
  scratch(dir);
  for (const d of ['ours', 'theirs', 'back', 'game']) mkdirSync(path.join(dir, d), { recursive: true });
  const width = Math.max(2, Math.min(8, os.availableParallelism() - 2));
  const convert = (from, to) => each(from, width, async (f, i) => (await run(cubit, ['structure', f, to(i)])).code === 0);

  const ours = (i) => path.join(dir, 'ours', `${i}.litematic`);
  const theirs = (i) => path.join(dir, 'theirs', `${i}.litematic`);
  const back = (i) => path.join(dir, 'back', `${i}.nbt`);
  const judge = async (mode, lines) => {
    const list = path.join(dir, `${mode}.txt`);
    writeFileSync(list, lines.join('\n'));
    // Its lists are read in parts side by side, each by a Java of its own.
    const parts = Math.max(1, Math.min(4, Math.floor(width / 2)));
    const texts = await each(Array.from({ length: parts }, (_, k) => k), parts, async (k) => {
      const part = path.join(dir, `${mode}-${k}.txt`);
      writeFileSync(part, lines.filter((_, i) => i % parts === k).join('\n'));
      return (await run(java, ['-Xmx2g', '-cp', jars, path.join(repo, 'tools', 'gate', 'Litematica.java'), mode, part], { cwd: dir })).text;
    });
    const text = texts.join('\n');
    writeFileSync(path.join(dir, `${mode}.log`), text);
    const at = (word) => [...text.matchAll(new RegExp(`(?:^|: )${word}\\t(.*)$`, 'gm'))].map((m) => m[1].trim());
    const results = at('RESULT').map((r) => r.split('\t').map(Number));
    if (results.length !== parts) {
      console.log(text.split(/\r?\n/).slice(0, 40).join('\n'));
      throw new Error('Litematica did not finish');
    }
    const [same, differ, blocks, data, entities] = results.reduce((a, b) => a.map((v, i) => v + b[i]));
    const differs = at('DIFFERS');
    console.log(`  ${mode}: ${same} the same, ${differ} not; ${blocks} blocks, ${data} with data, ${entities} entities; ${at('UNSAVED').length} not saved`);
    if (!negative) for (const d of differs.slice(0, 12)) console.log(`    ${d.replace(source, '').slice(0, 400)}`);
    return { same, differ };
  };

  const made = await convert(files, ours);
  console.log(`  ${made.filter(Boolean).length} of ${files.length} structures saved as .litematic`);
  const forth = await judge('forth', files.map((f, i) => [f, ours(negative ? (i + 1) % files.length : i), theirs(i)].join('\t')));
  if (negative) return forth.same === 0 || forth.differ > forth.same;
  const read = await convert(files.map((_, i) => theirs(i)), back);
  console.log(`  ${read.filter(Boolean).length} of Litematica's files read by Cubit`);
  const again = await judge('back', files.map((f, i) => [f, back(i)].join('\t')));
  return forth.differ + again.differ === 0 && made.every(Boolean) && read.every(Boolean);
});
