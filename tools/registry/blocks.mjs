// Writes the block tables of game versions from the official servers' data
// reports, into crates/cubit-registry/data/<data version>.blocks.txt.
//
//   node tools/registry/blocks.mjs [version ...]
//
// Without versions it writes every version in VERSIONS: a release for each
// change of the block registry from 1.13 on, so that "the newest table not
// newer than a world" names exactly the blocks that world's game knows.
//
// A table line is a block id, then each property as name=values with the
// default value first: `minecraft:oak_stairs facing=north|south|west|east ...`.
// Blocks without properties are their id alone. Cubit uses the tables to tell
// whether a version has a block, to complete states, and to translate copies
// between versions.
//
// Server jars come from Mojang's manifest and are checked against its SHA-1;
// Java runtimes are the corpus's (tools/corpus/build.mjs downloads them).
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const corpus = path.resolve(
  process.env.CUBIT_CORPUS ??
    (process.platform === 'win32'
      ? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus')
      : path.join(os.homedir(), '.local', 'share', 'cubit', 'corpus')),
);

/** The last release of each version line, and the releases within a line that added blocks. */
export const VERSIONS = [
  '1.13.2', '1.14.4', '1.15.2', '1.16.5', '1.17.1', '1.18.2', '1.19.2', '1.19.4', '1.20.1', '1.20.4', '1.20.6',
  '1.21.1', '1.21.3', '1.21.4', '1.21.5', '1.21.8', '1.21.10', '1.21.11', '26.1.2', '26.2', '26.3', '26.4.1',
];

const MANIFEST = 'https://piston-meta.mojang.com/mc/game/version_manifest_v2.json';

async function json(url) {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`${url}: HTTP ${r.status}`);
  return r.json();
}

async function serverJar(version) {
  const dir = path.join(corpus, 'registry-servers', version);
  const jar = path.join(dir, 'server.jar');
  const manifest = await json(MANIFEST);
  const entry = manifest.versions.find((v) => v.id === version);
  if (!entry) throw new Error(`Mojang's manifest has no version ${version}`);
  const info = await json(entry.url);
  const server = info.downloads?.server;
  if (!server) throw new Error(`${version} has no server download`);
  const sha1 = (file) => createHash('sha1').update(readFileSync(file)).digest('hex');
  if (!existsSync(jar) || sha1(jar) !== server.sha1) {
    mkdirSync(dir, { recursive: true });
    const r = await fetch(server.url);
    if (!r.ok) throw new Error(`${server.url}: HTTP ${r.status}`);
    writeFileSync(jar, Buffer.from(await r.arrayBuffer()));
    if (sha1(jar) !== server.sha1) throw new Error(`the ${version} server did not match Mojang's SHA-1`);
  }
  return { dir, jar, java: info.javaVersion?.majorVersion ?? 8 };
}

function javaExe(major) {
  const majors = readdirSync(path.join(corpus, 'java')).map(Number).filter(Number.isInteger).sort((a, b) => a - b);
  const pick = majors.find((m) => m >= major);
  if (pick === undefined) throw new Error(`no Java ${major} or newer in ${path.join(corpus, 'java')}; run tools/corpus/build.mjs first`);
  const dir = path.join(corpus, 'java', String(pick));
  const home = readdirSync(dir).map((d) => path.join(dir, d)).find((d) => existsSync(path.join(d, 'bin')));
  return path.join(home, 'bin', process.platform === 'win32' ? 'java.exe' : 'java');
}

/** The data version from the jar's version.json (1.14 on); for 1.13.2 the one the game wrote. */
function dataVersionOf(jar, version) {
  const out = mkdtempSync(path.join(os.tmpdir(), 'cubit-version-'));
  try {
    const tar = process.platform === 'win32' ? path.join(process.env.SystemRoot ?? 'C:\\Windows', 'System32', 'tar.exe') : 'tar';
    spawnSync(tar, ['-xf', jar, '-C', out, 'version.json'], { stdio: 'ignore' });
    const file = path.join(out, 'version.json');
    if (existsSync(file)) return JSON.parse(readFileSync(file, 'utf8')).world_version;
  } finally {
    rmSync(out, { recursive: true, force: true });
  }
  const known = { '1.13.2': 1631 };
  if (known[version]) return known[version];
  throw new Error(`no data version for ${version}`);
}

async function table(version) {
  const { dir, jar, java } = await serverJar(version);
  const out = mkdtempSync(path.join(os.tmpdir(), 'cubit-reports-'));
  try {
    // Since 1.18 the server jar is a bundler that starts the data generator by a property; before, it is on the class path.
    const bundler = ['-DbundlerMainClass=net.minecraft.data.Main', '-jar', jar, '--reports', '--output', out];
    const plain = ['-cp', jar, 'net.minecraft.data.Main', '--reports', '--output', out];
    let run = spawnSync(javaExe(java), bundler, { cwd: dir, encoding: 'utf8' });
    if (!existsSync(path.join(out, 'reports', 'blocks.json'))) run = spawnSync(javaExe(java), plain, { cwd: dir, encoding: 'utf8' });
    const report = path.join(out, 'reports', 'blocks.json');
    if (!existsSync(report)) throw new Error(`the ${version} data generator wrote no blocks.json:\n${run.stdout}\n${run.stderr}`);
    const blocks = JSON.parse(readFileSync(report, 'utf8'));
    const lines = [];
    for (const [id, block] of Object.entries(blocks).sort(([a], [b]) => (a < b ? -1 : 1))) {
      const state = block.states.find((s) => s.default);
      if (!state) throw new Error(`${version}: ${id} has no default state`);
      const props = Object.entries(block.properties ?? {}).map(([name, values]) => {
        const first = state.properties[name];
        return `${name}=${[first, ...values.filter((v) => v !== first)].join('|')}`;
      });
      lines.push([id, ...props].join(' '));
    }
    const dataVersion = dataVersionOf(jar, version);
    const file = path.join(repo, 'crates', 'cubit-registry', 'data', `${dataVersion}.blocks.txt`);
    writeFileSync(
      file,
      `# Blocks of Minecraft ${version}, data version ${dataVersion}, from the server's data reports.\n` +
        `# Written by tools/registry/blocks.mjs: a block per line, each property with its default value first.\n` +
        `${lines.join('\n')}\n`,
    );
    console.log(`${version} (${dataVersion}): ${lines.length} blocks`);
  } finally {
    rmSync(out, { recursive: true, force: true });
  }
}

const wanted = process.argv.length > 2 ? process.argv.slice(2) : VERSIONS;
for (const v of wanted) await table(v);
