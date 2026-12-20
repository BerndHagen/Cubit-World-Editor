/**
 * The world library: the game's saves folder plus folders the user adds.
 */
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { app } from 'electron';

import type { AddResult, Library, LibraryEntry, WorldInfo, WorldSource } from '../src/shared/api';
import { logError } from './log';
import type { Native, NativeWorldInfo } from './native';
import type { Settings } from './settings';

/** The game's folder on this platform, or `CUBIT_MINECRAFT` when set. */
export function minecraftFolder(): string {
  const override = process.env['CUBIT_MINECRAFT'];
  if (override) return path.resolve(override);
  switch (process.platform) {
    case 'win32':
      return path.join(app.getPath('appData'), '.minecraft');
    case 'darwin':
      return path.join(app.getPath('appData'), 'minecraft');
    default:
      return path.join(os.homedir(), '.minecraft');
  }
}

/**
 * Where the game keeps its worlds. `CUBIT_SAVES` replaces it, so automated
 * checks run against copies instead of real worlds.
 */
export function defaultSavesFolder(): string {
  const override = process.env['CUBIT_SAVES'];
  return override ? path.resolve(override) : path.join(minecraftFolder(), 'saves');
}

/**
 * Where the Bedrock game keeps its worlds on Windows: since 1.21.120 under
 * `%APPDATA%\Minecraft Bedrock\Users\<account>\games\com.mojang\minecraftWorlds`
 * (and `Shared` for worlds of no one account), before that in the Microsoft
 * Store package's folder. Those that exist. None when `CUBIT_SAVES` is set,
 * so automated checks see only their copies, unless `CUBIT_BEDROCK_USERS`
 * names a copy of the `Users` folder to look in instead.
 */
export function defaultBedrockFolders(): { path: string; account?: string }[] {
  if (process.platform !== 'win32') return [];
  const copy = process.env['CUBIT_BEDROCK_USERS'];
  if (process.env['CUBIT_SAVES'] && !copy) return [];
  const out: { path: string; account?: string }[] = [];
  const users = copy ? path.resolve(copy) : path.join(app.getPath('appData'), 'Minecraft Bedrock', 'Users');
  try {
    for (const d of fs.readdirSync(users, { withFileTypes: true })) {
      if (d.isDirectory()) out.push({ path: path.join(users, d.name, 'games', 'com.mojang', 'minecraftWorlds'), account: d.name });
    }
  } catch {
    // No Bedrock game of 1.21.120 or later.
  }
  if (!copy) out.push({ path: path.join(process.env['LOCALAPPDATA'] ?? '', 'Packages', 'Microsoft.MinecraftUWP_8wekyb3d8bbwe', 'LocalState', 'games', 'com.mojang', 'minecraftWorlds') });
  return out.filter((f) => fs.existsSync(f.path));
}

/**
 * What tells the Bedrock game's folders apart where the library shows more
 * than one: `shared`, or the last four digits of the account's number (the
 * game keeps no name for it there).
 */
export function bedrockQualifiers(accounts: (string | undefined)[]): (string | undefined)[] {
  if (accounts.length < 2) return accounts.map(() => undefined);
  return accounts.map((a) => (a === undefined ? undefined : a.toLowerCase() === 'shared' ? 'shared' : a.slice(-4)));
}

/** True for a world folder, or a folder with a world directly inside it. */
function holdsWorlds(folder: string): boolean {
  if (fs.existsSync(path.join(folder, 'level.dat'))) return true;
  try {
    return fs.readdirSync(folder, { withFileTypes: true }).some((d) => d.isDirectory() && fs.existsSync(path.join(folder, d.name, 'level.dat')));
  } catch {
    return false;
  }
}

/** A comparable form of a path: resolved, and case-insensitive where the file system is. */
export function pathKey(p: string): string {
  const resolved = path.resolve(p);
  return process.platform === 'linux' ? resolved : resolved.toLowerCase();
}

function toWorldInfo(w: NativeWorldInfo): WorldInfo {
  const opt = <T>(v: T | null | undefined): T | undefined => v ?? undefined;
  return {
    folder: w.folder,
    name: w.name,
    version: opt(w.version),
    dataVersion: opt(w.dataVersion),
    gameMode: opt(w.gameMode),
    hardcore: w.hardcore,
    lastPlayed: opt(w.lastPlayed),
    seed: opt(w.seed),
    spawn: w.spawn && w.spawn.length === 3 ? [w.spawn[0]!, w.spawn[1]!, w.spawn[2]!] : undefined,
    icon: opt(w.icon),
    sizeBytes: w.sizeBytes,
    blockFiles: w.blockFiles,
    entityFiles: w.entityFiles,
    poiFiles: w.poiFiles,
    chunks: w.chunks,
    overworldChunks: w.overworldChunks,
    netherChunks: w.netherChunks,
    endChunks: w.endChunks,
    dimensionFolders: w.dimensionFolders,
    edition: w.edition === 'bedrock' ? 'bedrock' : 'java',
    drawnAs: opt(w.drawnAs),
    era: opt(w.era),
  };
}

export class WorldLibrary {
  /** World folders from the latest scan. Only these may be checked or opened. */
  private known = new Map<string, string>();
  /** The latest scan's entries, by folder key. */
  private entries = new Map<string, LibraryEntry>();

  constructor(
    private readonly native: Native,
    private readonly settings: Settings,
  ) {}

  private sourcePaths(): { path: string; isDefault: boolean; edition?: 'java' | 'bedrock'; account?: string }[] {
    const seen = new Set<string>();
    const out: { path: string; isDefault: boolean; edition?: 'java' | 'bedrock'; account?: string }[] = [];
    const add = (p: string, isDefault: boolean, edition?: 'java' | 'bedrock', account?: string) => {
      const key = pathKey(p);
      if (seen.has(key)) return;
      seen.add(key);
      out.push({ path: path.resolve(p), isDefault, ...(edition ? { edition } : {}), ...(account ? { account } : {}) });
    };
    const saves = defaultSavesFolder();
    if (fs.existsSync(saves)) add(saves, true, 'java');
    for (const f of defaultBedrockFolders()) add(f.path, true, 'bedrock', f.account);
    for (const p of this.settings.data.sources) add(p, false);
    return out;
  }

  async load(): Promise<Library> {
    const sources: WorldSource[] = [];
    const entries: LibraryEntry[] = [];
    const known = new Map<string, string>();
    // The Bedrock game makes a folder for each account and one shared, most of them empty: those it has no worlds in are left out.
    const bedrock: { source: WorldSource; account: string | undefined }[] = [];
    for (const { path: sourcePath, isDefault, edition, account } of this.sourcePaths()) {
      try {
        const scanned = await this.native.scanWorlds(sourcePath);
        const gameFolder = isDefault && edition === 'bedrock';
        if (gameFolder && scanned.length === 0) continue;
        const source: WorldSource = { path: sourcePath, isDefault, edition, available: true };
        sources.push(source);
        if (gameFolder) bedrock.push({ source, account });
        for (const e of scanned) {
          known.set(pathKey(e.folder), e.folder);
          if (e.interrupted) logError('save', `${e.folder}: ${e.interrupted}`);
          entries.push({
            folder: e.folder,
            source: sourcePath,
            world: e.world ? toWorldInfo(e.world) : undefined,
            error: e.error ?? undefined,
            inUse: e.inUse,
            staged: e.staged ? { names: e.staged.names, modified: e.staged.modified ?? undefined } : undefined,
          });
        }
      } catch (err) {
        sources.push({ path: sourcePath, isDefault, edition, available: false, error: String((err as Error).message ?? err) });
      }
    }
    bedrockQualifiers(bedrock.map((b) => b.account)).forEach((q, i) => {
      if (q) bedrock[i]!.source.qualifier = q;
    });
    this.known = known;
    this.entries = new Map(entries.map((e) => [pathKey(e.folder), e]));
    return { sources, entries, savesFolder: defaultSavesFolder() };
  }

  /** A world's entry from the latest scan. */
  entry(folder: string): LibraryEntry | null {
    return this.entries.get(pathKey(folder)) ?? null;
  }

  /** The canonical folder for a world from the latest scan, or null when unknown. */
  resolveWorld(folder: string): string | null {
    return this.known.get(pathKey(folder)) ?? null;
  }

  async addSource(folder: string): Promise<void> {
    const key = pathKey(folder);
    if (this.settings.data.sources.some((s) => pathKey(s) === key)) return;
    this.settings.data.sources.push(path.resolve(folder));
    await this.settings.save();
  }

  /**
   * Adds what the user chose or dropped: a world folder, a folder of worlds
   * (a saves folder, a backup) or a server's folder. A world the library
   * shows already is only named again. Returns the library, the worlds the
   * paths stand for (to select), and why a path added nothing.
   */
  async addPaths(paths: readonly string[]): Promise<AddResult> {
    const problems: string[] = [];
    const wanted: string[] = [];
    await this.load();
    for (const raw of paths) {
      const given = path.resolve(raw);
      const name = path.basename(given);
      const stat = await fs.promises.stat(given).catch(() => null);
      if (!stat) {
        problems.push(`${name} cannot be read.`);
        continue;
      }
      // The world's level.dat stands for its folder.
      const folder = stat.isFile() && name.toLowerCase() === 'level.dat' ? path.dirname(given) : given;
      if (stat.isFile() && folder === given) {
        problems.push(
          /\.(zip|rar|7z|tar|gz)$/i.test(name)
            ? `${name} is an archive. Unpack it first, then add the world folder inside.`
            : `${name} is a file. Add a world folder, a folder of worlds or a server's folder.`,
        );
        continue;
      }
      if (this.resolveWorld(folder)) {
        wanted.push(folder);
        continue;
      }
      if (!holdsWorlds(folder)) {
        problems.push(`${path.basename(folder)} holds no Minecraft world: no level.dat in it or in the folders directly inside it.`);
        continue;
      }
      await this.addSource(folder);
      wanted.push(folder);
    }
    const library = await this.load();
    const keys = new Set(wanted.map(pathKey));
    // A world named itself, or the worlds of a folder added.
    const added = library.entries.filter((e) => keys.has(pathKey(e.folder)) || keys.has(pathKey(e.source))).map((e) => e.folder);
    return { library, added, problems };
  }

  async removeSource(folder: string): Promise<void> {
    const key = pathKey(folder);
    this.settings.data.sources = this.settings.data.sources.filter((s) => pathKey(s) !== key);
    await this.settings.save();
  }
}
