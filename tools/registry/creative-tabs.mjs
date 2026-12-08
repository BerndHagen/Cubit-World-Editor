// Writes the blocks of the creative inventory's tabs, in the order the game
// shows them, for one game version, into
// crates/cubit-registry/data/<data version>.creative-tabs.txt.
//
//   node tools/registry/creative-tabs.mjs <version>...
//
// Which tab holds which item, and in what order, is decided by the game's
// code (CreativeModeTabs since 1.19.3, each item's tab before), not by any
// file or data report. So this runs that code: java/cubit/tools/CreativeTabs.java, compiled
// with a JDK, calls it by reflection on the version's client jar, with the
// libraries of the version's corpus server. Obfuscated versions (before
// 26.1) are called through Mojang's official client mappings, downloaded
// and checked against the version's manifest. Mappings exist from 1.14.4;
// 1.13.2 has none, so a world of 1.13 uses the 1.14.4 table.
//
// The version's client jar and corpus server must exist
// (tools/corpus/build.mjs). Since 1.19.3 every feature flag is on and the
// operator tab is included, so experimental and operator blocks have a tab.
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, '..', '..');
const corpus = path.resolve(
  process.env.CUBIT_CORPUS ??
    (process.platform === 'win32'
      ? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus')
      : path.join(os.homedir(), '.local', 'share', 'cubit', 'corpus')),
);
const versions = process.argv.slice(2);
if (versions.length === 0) throw new Error('usage: creative-tabs.mjs <version>...');
const exe = (name) => (process.platform === 'win32' ? `${name}.exe` : name);

async function fetchJson(url) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  return response.json();
}

const sha = (algorithm, bytes) => createHash(algorithm).update(bytes).digest('hex');

/** Downloads `url` to `file` unless it is there already with this hash. */
async function download(url, file, algorithm, expected) {
  if (existsSync(file) && sha(algorithm, readFileSync(file)) === expected) return;
  console.log(`downloading ${url}`);
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  const bytes = Buffer.from(await response.arrayBuffer());
  if (sha(algorithm, bytes) !== expected) throw new Error(`${url}: ${algorithm} does not match`);
  mkdirSync(path.dirname(file), { recursive: true });
  writeFileSync(file, bytes);
}

let manifest;
async function versionInfo(version) {
  manifest ??= await fetchJson('https://piston-meta.mojang.com/mc/game/version_manifest_v2.json');
  const entry = manifest.versions.find((v) => v.id === version);
  if (!entry) throw new Error(`Mojang's manifest has no version ${version}`);
  return fetchJson(entry.url);
}

/** A Temurin JDK in the corpus, downloaded once; returns its bin folder. */
async function jdk() {
  const dir = path.join(corpus, 'java', 'jdk');
  const found = existsSync(dir) && readdirSync(dir).find((d) => existsSync(path.join(dir, d, 'bin', exe('javac'))));
  if (found) return path.join(dir, found, 'bin');
  const os_ = process.platform === 'win32' ? 'windows' : process.platform === 'darwin' ? 'mac' : 'linux';
  const arch = process.arch === 'arm64' ? 'aarch64' : 'x64';
  const [asset] = await fetchJson(`https://api.adoptium.net/v3/assets/latest/25/hotspot?os=${os_}&architecture=${arch}&image_type=jdk`);
  const pkg = asset.binary.package;
  const archive = path.join(dir, pkg.name);
  await download(pkg.link, archive, 'sha256', pkg.checksum);
  const unpack = pkg.name.endsWith('.zip')
    ? spawnSync('tar', ['-xf', archive, '-C', dir], { stdio: 'inherit' })
    : spawnSync('tar', ['-xzf', archive, '-C', dir], { stdio: 'inherit' });
  if (unpack.status !== 0) throw new Error(`could not unpack ${archive}`);
  rmSync(archive);
  return jdk();
}

/** Every jar below a folder. */
function jars(dir) {
  return readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((e) => e.isFile() && e.name.endsWith('.jar'))
    .map((e) => path.join(e.parentPath ?? e.path, e.name));
}

/** Runs `unzip -p`-like reading of one entry with Java's jar tool, which every JDK has. */
function jarEntry(bin, jar, entry) {
  const work = mkdtempSync(path.join(os.tmpdir(), 'cubit-jar-'));
  try {
    const r = spawnSync(path.join(bin, exe('jar')), ['xf', jar, entry], { cwd: work });
    if (r.status !== 0) throw new Error(`jar xf ${jar} ${entry} failed`);
    return readFileSync(path.join(work, entry), 'utf8');
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

const bin = await jdk();
const classes = mkdtempSync(path.join(os.tmpdir(), 'cubit-creative-tabs-'));
try {
  const sources = path.join(here, 'java', 'cubit', 'tools');
  const files = readdirSync(sources).filter((f) => f.endsWith('.java')).map((f) => path.join(sources, f));
  const compile = spawnSync(path.join(bin, exe('javac')), ['--release', '8', '-nowarn', '-d', classes, ...files], { encoding: 'utf8' });
  if (compile.status !== 0) throw new Error(`the tools do not compile:\n${compile.stdout}${compile.stderr}`);

  for (const version of versions) {
    const info = await versionInfo(version);
    const client = path.join(corpus, 'clients', `${version}.jar`);
    await download(info.downloads.client.url, client, 'sha1', info.downloads.client.sha1);
    const serverDir = path.join(corpus, 'servers', version);
    const corpusInfo = path.join(corpus, 'worlds', version, 'corpus.json');
    if (!existsSync(path.join(serverDir, 'server.jar')) || !existsSync(corpusInfo)) {
      throw new Error(`no corpus server for ${version}; run tools/corpus/build.mjs --only ${version} first`);
    }
    // Servers from 1.18 on unpack their libraries; older ones carry them inside.
    const libraries = existsSync(path.join(serverDir, 'libraries')) ? jars(path.join(serverDir, 'libraries')) : [path.join(serverDir, 'server.jar')];
    const { java } = JSON.parse(readFileSync(corpusInfo, 'utf8'));
    const javaDir = path.join(corpus, 'java', String(java));
    const javaExe = path.join(javaDir, readdirSync(javaDir)[0], 'bin', exe('java'));

    const args = ['-cp', [classes, client, ...libraries].join(path.delimiter), 'cubit.tools.CreativeTabs', client];
    if (info.downloads.client_mappings) {
      const mappings = path.join(corpus, 'mappings', `${version}.txt`);
      await download(info.downloads.client_mappings.url, mappings, 'sha1', info.downloads.client_mappings.sha1);
      args.push(mappings);
    }
    const work = mkdtempSync(path.join(os.tmpdir(), 'cubit-creative-tabs-run-'));
    const run = spawnSync(javaExe, args, { cwd: work, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
    rmSync(work, { recursive: true, force: true, maxRetries: 5 });
    if (run.status !== 0) throw new Error(`the game's code failed for ${version}:\n${run.stderr.split('\n').filter((l) => /Exception|Caused|at net\.minecraft|^\s*at Creative/.test(l)).slice(0, 20).join('\n')}`);

    const dataVersion = JSON.parse(jarEntry(bin, client, 'version.json')).world_version;
    if (!Number.isInteger(dataVersion)) throw new Error(`${version}: no world_version in version.json`);
    const lines = run.stdout.split(/\r?\n/).filter(Boolean);
    const tabs = lines.filter((l) => l.startsWith('tab ')).length;
    const blocks = lines.length - tabs;
    if (tabs < 5 || blocks < 400) throw new Error(`${version}: only ${tabs} tabs and ${blocks} blocks`);
    const out = path.join(repo, 'crates', 'cubit-registry', 'data', `${dataVersion}.creative-tabs.txt`);
    writeFileSync(
      out,
      [
        `# The creative inventory's tabs in ${version} (data version ${dataVersion}) and the blocks`,
        '# their items place, in the order the game shows them, as its own code',
        '# fills them: tools/registry/creative-tabs.mjs. "tab <id> <name>", then',
        '# one block id per line.',
        ...lines,
        '',
      ].join('\n'),
    );
    console.log(`${version}: ${tabs} tabs, ${blocks} blocks -> ${path.relative(repo, out)}`);
  }
} finally {
  rmSync(classes, { recursive: true, force: true });
}
