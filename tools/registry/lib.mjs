// What the registry tools share: the corpus, Mojang's version manifest,
// checked downloads, a JDK, jar entries, and running one of the Java tools
// in java/cubit/tools on a version's client jar with its server's libraries
// (through Mojang's official mappings where the jar is obfuscated).
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { inflateRawSync } from 'node:zlib';

export const here = path.dirname(fileURLToPath(import.meta.url));
export const repo = path.resolve(here, '..', '..');
export const corpus = path.resolve(
  process.env.CUBIT_CORPUS ??
    (process.platform === 'win32'
      ? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus')
      : path.join(os.homedir(), '.local', 'share', 'cubit', 'corpus')),
);
export const exe = (name) => (process.platform === 'win32' ? `${name}.exe` : name);

export async function fetchJson(url) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  return response.json();
}

const sha = (algorithm, bytes) => createHash(algorithm).update(bytes).digest('hex');

/** Downloads `url` to `file` unless it is there already with this hash. */
export async function download(url, file, algorithm, expected) {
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
export async function versionInfo(version) {
  manifest ??= await fetchJson('https://piston-meta.mojang.com/mc/game/version_manifest_v2.json');
  const entry = manifest.versions.find((v) => v.id === version);
  if (!entry) throw new Error(`Mojang's manifest has no version ${version}`);
  return fetchJson(entry.url);
}

/** A Temurin JDK in the corpus, downloaded once; returns its bin folder. */
export async function jdk() {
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
export function jars(dir) {
  return readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((e) => e.isFile() && e.name.endsWith('.jar'))
    .map((e) => path.join(e.parentPath ?? e.path, e.name));
}

/** Runs `unzip -p`-like reading of one entry with Java's jar tool, which every JDK has. */
export function jarEntry(bin, jar, entry) {
  const work = mkdtempSync(path.join(os.tmpdir(), 'cubit-jar-'));
  try {
    const r = spawnSync(path.join(bin, exe('jar')), ['xf', jar, entry], { cwd: work });
    if (r.status !== 0) throw new Error(`jar xf ${jar} ${entry} failed`);
    return readFileSync(path.join(work, entry), 'utf8');
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

/** The entries of a jar, by Java's jar tool. */
export function jarEntries(bin, jar) {
  const r = spawnSync(path.join(bin, exe('jar')), ['tf', jar], { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  if (r.status !== 0) throw new Error(`jar tf ${jar} failed`);
  return r.stdout.split(/\r?\n/).filter(Boolean);
}

/**
 * The files of a jar whose names `wanted` takes, as [name, bytes], read in
 * memory: thousands of small files are slow to unpack to a disk.
 */
export function jarFiles(jar, wanted) {
  const zip = readFileSync(jar);
  const end = zip.lastIndexOf(Buffer.from([0x50, 0x4b, 0x05, 0x06]));
  if (end < 0) throw new Error(`${jar} is not a zip`);
  const out = [];
  let at = zip.readUInt32LE(end + 16);
  for (let i = zip.readUInt16LE(end + 10); i > 0; i -= 1) {
    const [method, size, local] = [zip.readUInt16LE(at + 10), zip.readUInt32LE(at + 20), zip.readUInt32LE(at + 42)];
    const [name, extra, comment] = [28, 30, 32].map((o) => zip.readUInt16LE(at + o));
    const file = zip.toString('utf8', at + 46, at + 46 + name);
    if (wanted(file)) {
      const start = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28);
      const bytes = zip.subarray(start, start + size);
      out.push([file, method === 8 ? inflateRawSync(bytes) : bytes]);
    }
    at += 46 + name + extra + comment;
  }
  return out;
}

/** Compiles the Java tools into a temporary folder; returns it and how to remove it. */
export function compileTools(bin, name) {
  const classes = mkdtempSync(path.join(os.tmpdir(), `cubit-${name}-`));
  const sources = path.join(here, 'java', 'cubit', 'tools');
  const files = readdirSync(sources).filter((f) => f.endsWith('.java')).map((f) => path.join(sources, f));
  const compile = spawnSync(path.join(bin, exe('javac')), ['--release', '8', '-nowarn', '-d', classes, ...files], { encoding: 'utf8' });
  if (compile.status !== 0) throw new Error(`the tools do not compile:\n${compile.stdout}${compile.stderr}`);
  return { classes, remove: () => rmSync(classes, { recursive: true, force: true }) };
}

/**
 * Runs `tool` (a class in cubit.tools) on the version's client jar with its
 * corpus server's libraries and the version's Java, through Mojang's
 * mappings where the version has them. Returns its standard output and the
 * client jar.
 */
export async function runGameTool(classes, version, tool) {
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
  const args = ['-cp', [classes, client, ...libraries].join(path.delimiter), `cubit.tools.${tool}`, client];
  if (info.downloads.client_mappings) {
    const mappings = path.join(corpus, 'mappings', `${version}.txt`);
    await download(info.downloads.client_mappings.url, mappings, 'sha1', info.downloads.client_mappings.sha1);
    args.push(mappings);
  }
  const work = mkdtempSync(path.join(os.tmpdir(), `cubit-${tool}-run-`));
  try {
    const run = spawnSync(javaExe, args, { cwd: work, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 });
    if (run.status !== 0) {
      const trace = run.stderr.split(/\r?\n/).filter((l) => /Exception|Caused|at net\.minecraft|at cubit/.test(l));
      throw new Error(`the game's code failed for ${version}:\n${trace.slice(0, 20).join('\n')}`);
    }
    return { stdout: run.stdout, client, info };
  } finally {
    rmSync(work, { recursive: true, force: true, maxRetries: 5 });
  }
}
