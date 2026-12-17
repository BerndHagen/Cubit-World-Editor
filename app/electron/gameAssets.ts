/**
 * The game's client jars, which hold the block models and textures Cubit
 * draws with. Cubit never ships them: it uses the player's installed game,
 * and when a version is not installed it downloads Mojang's official jar
 * once, the same file the launcher downloads, checked against Mojang's
 * published SHA-1.
 */
import { createHash } from 'node:crypto';
import fs from 'node:fs/promises';
import path from 'node:path';
import { app } from 'electron';

import { minecraftFolder } from './library';

const MANIFEST_URL = 'https://piston-meta.mojang.com/mc/game/version_manifest_v2.json';

interface ManifestEntry {
  id: string;
  type: string;
  url: string;
  sha1: string;
}

interface Manifest {
  latest: { release: string; snapshot: string };
  versions: ManifestEntry[];
}

export interface DownloadProgress {
  version: string;
  received: number;
  total: number;
}

function cacheFolder(): string {
  return path.join(app.getPath('userData'), 'game');
}

async function sha1(file: string): Promise<string | null> {
  try {
    return createHash('sha1').update(await fs.readFile(file)).digest('hex');
  } catch {
    return null;
  }
}

async function readJson<T>(file: string): Promise<T | null> {
  try {
    return JSON.parse(await fs.readFile(file, 'utf8')) as T;
  } catch {
    return null;
  }
}

let manifestPromise: Promise<Manifest> | null = null;

/** Mojang's version list, fetched once per run and kept for offline use. */
function manifest(): Promise<Manifest> {
  manifestPromise ??= (async () => {
    const cached = path.join(cacheFolder(), 'version_manifest_v2.json');
    try {
      const response = await fetch(MANIFEST_URL);
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      const text = await response.text();
      await fs.mkdir(cacheFolder(), { recursive: true });
      await fs.writeFile(cached, text);
      return JSON.parse(text) as Manifest;
    } catch (error) {
      const offline = await readJson<Manifest>(cached);
      if (offline) return offline;
      manifestPromise = null;
      throw new Error(`Mojang's version list could not be read: ${(error as Error).message}`);
    }
  })();
  return manifestPromise;
}

export interface VersionJson {
  inheritsFrom?: string;
  downloads?: { client?: { sha1: string; size: number; url: string }; server?: { sha1: string; size: number; url: string } };
  /** The Java runtime Mojang's launcher runs the version with. */
  javaVersion?: { component: string; majorVersion: number };
}

/** A game version's file from Mojang, kept for offline use once read. */
export async function versionJson(version: string): Promise<VersionJson> {
  const cached = path.join(cacheFolder(), 'versions', `${version}.json`);
  try {
    const entry = (await manifest()).versions.find((v) => v.id === version);
    if (!entry) throw new Error(`Mojang does not list a game version ${version}`);
    const response = await fetch(entry.url);
    if (!response.ok) throw new Error(`Version ${version}: HTTP ${response.status}`);
    const text = await response.text();
    if (createHash('sha1').update(text).digest('hex') !== entry.sha1) throw new Error(`Version ${version}'s file did not match Mojang's checksum`);
    await fs.mkdir(path.dirname(cached), { recursive: true });
    await fs.writeFile(cached, text);
    return JSON.parse(text) as VersionJson;
  } catch (error) {
    const offline = await readJson<VersionJson>(cached);
    if (offline) return offline;
    throw error;
  }
}

async function clientDownload(version: string): Promise<{ sha1: string; size: number; url: string }> {
  const entry = (await manifest()).versions.find((v) => v.id === version);
  if (!entry) throw new Error(`Mojang does not list a game version ${version}`);
  const response = await fetch(entry.url);
  if (!response.ok) throw new Error(`Version ${version}: HTTP ${response.status}`);
  const json = (await response.json()) as VersionJson;
  if (!json.downloads?.client) throw new Error(`Version ${version} has no client download`);
  return json.downloads.client;
}

/** Jars found and checked this run, by version: hashing one takes a moment. */
const checked = new Map<string, string>();

/**
 * The client jar of a game version: installed, cached or downloaded, always
 * checked to be Mojang's unmodified file. With `download` false a version
 * not on this computer is an error.
 */
export async function clientJar(version: string, onProgress?: (p: DownloadProgress) => void, download = true): Promise<string> {
  const known = checked.get(version);
  if (known && (await fs.stat(known).then((s) => s.isFile(), () => false))) return known;
  const jar = await findClientJar(version, onProgress, download);
  checked.set(version, jar);
  return jar;
}

async function findClientJar(version: string, onProgress: ((p: DownloadProgress) => void) | undefined, download: boolean): Promise<string> {
  const versions = path.join(minecraftFolder(), 'versions');

  // The installed vanilla jar, checked against its own version file.
  const installed = path.join(versions, version, `${version}.jar`);
  const local = await readJson<VersionJson>(path.join(versions, version, `${version}.json`));
  const localSha = local?.downloads?.client?.sha1;
  if (localSha && (await sha1(installed)) === localSha) return installed;

  // Cubit's own copy.
  const cached = path.join(cacheFolder(), `${version}.jar`);
  const known = localSha ?? (await clientDownload(version).catch(() => null))?.sha1;
  if (known && (await sha1(cached)) === known) return cached;

  // Profiles such as Fabric keep a copy of the vanilla jar under their own name.
  if (known) {
    for (const folder of await fs.readdir(versions).catch(() => [] as string[])) {
      const json = await readJson<VersionJson>(path.join(versions, folder, `${folder}.json`));
      if (json?.inheritsFrom !== version) continue;
      const jar = path.join(versions, folder, `${folder}.jar`);
      if ((await sha1(jar)) === known) return jar;
    }
  }

  if (!download) throw new Error(`The game files for ${version} are not on this computer`);
  // Download it from Mojang, as the launcher would.
  const client = await clientDownload(version);
  const response = await fetch(client.url);
  if (!response.ok || !response.body) throw new Error(`Downloading ${version}: HTTP ${response.status}`);
  const chunks: Uint8Array[] = [];
  let received = 0;
  const reader = response.body.getReader();
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    chunks.push(value);
    received += value.length;
    onProgress?.({ version, received, total: client.size });
  }
  const bytes = Buffer.concat(chunks);
  if (createHash('sha1').update(bytes).digest('hex') !== client.sha1) {
    throw new Error(`The game files for ${version} did not match Mojang's checksum`);
  }
  await fs.mkdir(cacheFolder(), { recursive: true });
  const partial = `${cached}.part`;
  await fs.writeFile(partial, bytes);
  await fs.rename(partial, cached);
  return cached;
}

/**
 * The jars already on this computer that can draw a world of `version`,
 * its own version's first; nothing is downloaded. Empty when there are none.
 */
export async function localJarsFor(version: string | undefined): Promise<{ version: string; jar: string }[]> {
  let latest: string | undefined;
  try {
    latest = (await manifest()).latest.release;
  } catch {
    latest = undefined;
  }
  const wanted = [version, latest].filter((v, i, all): v is string => Boolean(v) && all.indexOf(v) === i);
  const jars: { version: string; jar: string }[] = [];
  for (const v of wanted) {
    const jar = await clientJar(v, undefined, false).catch(() => null);
    if (jar) jars.push({ version: v, jar });
  }
  return jars;
}

/**
 * The jars to draw a world of `version` with: its own version's first, then
 * the latest release's, which supplies biome data older jars lack and the
 * models of blocks renamed since.
 */
export async function jarsFor(
  version: string | undefined,
  onProgress?: (p: DownloadProgress) => void,
): Promise<{ version: string; jar: string }[]> {
  let latest: string | undefined;
  try {
    latest = (await manifest()).latest.release;
  } catch {
    latest = undefined;
  }
  const wanted = [version, latest].filter((v, i, all): v is string => Boolean(v) && all.indexOf(v) === i);
  if (wanted.length === 0) throw new Error('The world has no game version and Mojang cannot be reached');
  const jars: { version: string; jar: string }[] = [];
  for (const v of wanted) {
    try {
      jars.push({ version: v, jar: await clientJar(v, onProgress) });
    } catch (error) {
      // The latest release only adds data; the world's own version is required.
      if (v === version) throw error;
    }
  }
  return jars;
}
