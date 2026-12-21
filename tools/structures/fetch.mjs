// Gathers structure files written by other tools into the test corpus, for
// checking Cubit's readers against real files:
//
//   node tools/structures/fetch.mjs
//
// They are not part of this repository: FastAsyncWorldEdit's test schematics
// (Sponge 1 to 3 and a game structure) and litemapy's test Litematica files
// are GPL-licensed, and the game's own structures are Mojang's. Downloads go
// to <corpus>/structures/<source>/; every structure in each corpus server
// jar is unpacked to <corpus>/structures/vanilla/<version>/, keeping the
// jar's folders (data/minecraft/structures/ before 1.21, structure/ since).
import { existsSync, mkdirSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import os from 'node:os';
import path from 'node:path';

const corpus = path.resolve(
  process.env.CUBIT_CORPUS ??
    (process.platform === 'win32'
      ? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus')
      : path.join(os.homedir(), '.local', 'share', 'cubit', 'corpus')),
);

const SOURCES = {
  fawe: {
    base: 'https://raw.githubusercontent.com/IntellectualSites/FastAsyncWorldEdit/main/worldedit-core/src/test/resources/fastasyncworldedit/schematics/',
    files: ['sponge1.schem', 'sponge2.schem', 'sponge3.schem', 'minecraft_structure.nbt'],
  },
  litemapy: {
    base: 'https://raw.githubusercontent.com/SmylerMC/litemapy/master/tests/litematics/',
    files: [
      'valid/ArmorStand.litematic',
      'valid/Lite.litematic',
      'valid/SimpleHouse.litematic',
      'valid/Subversion.litematic',
      'filter/tree.litematic',
      'filter/tree-glass.litematic',
      'filter/concrete-full.litematic',
    ],
  },
};

for (const [name, source] of Object.entries(SOURCES)) {
  const dir = path.join(corpus, 'structures', name);
  mkdirSync(dir, { recursive: true });
  for (const file of source.files) {
    const r = await fetch(source.base + file);
    if (!r.ok) throw new Error(`${source.base + file}: HTTP ${r.status}`);
    const out = path.join(dir, path.basename(file));
    writeFileSync(out, Buffer.from(await r.arrayBuffer()));
    console.log(out);
  }
}

// Windows' own tar reads zip files; a GNU tar earlier on PATH (Git Bash) does not.
const tar = process.platform === 'win32' ? path.join(process.env.SystemRoot ?? 'C:\Windows', 'System32', 'tar.exe') : 'bsdtar';
const servers = path.join(corpus, 'servers');
for (const version of existsSync(servers) ? readdirSync(servers) : []) {
  // Before 1.13 the jar keeps its structures elsewhere, with numbered blocks.
  if (/^1\.([1-9]|1[0-2])(\.|$)/.test(version)) continue;
  const dir = path.join(corpus, 'structures', 'vanilla', version);
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  let jar = path.join(servers, version, 'server.jar');
  // Since 1.18 the server jar is a bundler holding the real one.
  const inner = `META-INF/versions/${version}/server-${version}.jar`;
  if (spawnSync(tar, ['-xf', jar, '-C', dir, inner]).status === 0) jar = path.join(dir, inner);
  const r = spawnSync(tar, ['-xf', jar, '-C', dir, 'data/minecraft/structures', 'data/minecraft/structure'], { encoding: 'utf8' });
  rmSync(path.join(dir, 'META-INF'), { recursive: true, force: true });
  const count = (d) => readdirSync(d, { withFileTypes: true }).reduce((n, e) => n + (e.isDirectory() ? count(path.join(d, e.name)) : e.name.endsWith('.nbt') ? 1 : 0), 0);
  // tar reports the one of the two folders that a version lacks; only an empty result is a failure.
  const n = count(dir);
  if (n === 0) throw new Error(`${version}: no structures unpacked (${r.stderr.trim()})`);
  console.log(`${dir}: ${n} structures`);
}
