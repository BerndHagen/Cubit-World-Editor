/**
 * The world library: the game's saves folder plus folders the user adds.
 */
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { app } from 'electron';

import type { Library, LibraryEntry, WorldInfo, WorldSource } from '../src/shared/api';
import type { Native, NativeWorldInfo } from './native';
import type { Settings } from './settings';

/**
 * Where the game keeps its worlds on this platform. `CUBIT_SAVES` replaces
 * it, so automated checks run against copies instead of real worlds.
 */
export function defaultSavesFolder(): string {
  const override = process.env['CUBIT_SAVES'];
  if (override) return path.resolve(override);
  switch (process.platform) {
    case 'win32':
      return path.join(app.getPath('appData'), '.minecraft', 'saves');
    case 'darwin':
      return path.join(app.getPath('appData'), 'minecraft', 'saves');
    default:
      return path.join(os.homedir(), '.minecraft', 'saves');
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
    icon: opt(w.icon),
    sizeBytes: w.sizeBytes,
    blockFiles: w.blockFiles,
    entityFiles: w.entityFiles,
    poiFiles: w.poiFiles,
    chunks: w.chunks,
  };
}

export class WorldLibrary {
  /** World folders from the latest scan. Only these may be checked or opened. */
  private known = new Map<string, string>();

  constructor(
    private readonly native: Native,
    private readonly settings: Settings,
  ) {}

  private sourcePaths(): { path: string; isDefault: boolean }[] {
    const seen = new Set<string>();
    const out: { path: string; isDefault: boolean }[] = [];
    const add = (p: string, isDefault: boolean) => {
      const key = pathKey(p);
      if (seen.has(key)) return;
      seen.add(key);
      out.push({ path: path.resolve(p), isDefault });
    };
    const saves = defaultSavesFolder();
    if (fs.existsSync(saves)) add(saves, true);
    for (const p of this.settings.data.sources) add(p, false);
    return out;
  }

  async load(): Promise<Library> {
    const sources: WorldSource[] = [];
    const entries: LibraryEntry[] = [];
    const known = new Map<string, string>();
    for (const { path: sourcePath, isDefault } of this.sourcePaths()) {
      try {
        const scanned = await this.native.scanWorlds(sourcePath);
        sources.push({ path: sourcePath, isDefault, available: true });
        for (const e of scanned) {
          known.set(pathKey(e.folder), e.folder);
          entries.push({
            folder: e.folder,
            source: sourcePath,
            world: e.world ? toWorldInfo(e.world) : undefined,
            error: e.error ?? undefined,
            inUse: e.inUse,
          });
        }
      } catch (err) {
        sources.push({ path: sourcePath, isDefault, available: false, error: String((err as Error).message ?? err) });
      }
    }
    this.known = known;
    return { sources, entries };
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

  async removeSource(folder: string): Promise<void> {
    const key = pathKey(folder);
    this.settings.data.sources = this.settings.data.sources.filter((s) => pathKey(s) !== key);
    await this.settings.save();
  }
}
