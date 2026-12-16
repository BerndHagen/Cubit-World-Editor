/**
 * The schematic library: the structure files of one folder (and the folders
 * in it), and the pictures drawn of them, kept in the user data folder so a
 * folder of hundreds opens at once the second time.
 *
 * The page names files by path; every path must lie inside the library's
 * folder as it was last listed, so the page cannot point the core or the
 * cache at other files.
 */
import { createHash } from 'node:crypto';
import fs from 'node:fs/promises';
import path from 'node:path';

import type { StructureCached, StructureEntry, StructureFolder, StructurePictureInfo } from '../src/shared/api';
import { minecraftFolder, pathKey } from './library';
import type { Settings } from './settings';

/** What Cubit opens; it saves all but .schematic (MCEdit's, from before 1.13), which it reads only. */
export const STRUCTURE_EXTENSIONS = ['schem', 'nbt', 'litematic', 'mcstructure', 'schematic'] as const;
/** How deep the listing looks into folders inside the library's folder. */
const MAX_DEPTH = 4;
/** The most files listed; a folder with more lists the first ones by name. */
const MAX_FILES = 5000;
/** Pictures are a few hundred kilobytes at most; anything larger is refused. */
const MAX_PICTURE_BYTES = 4 * 1024 * 1024;
const PNG_SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
/** Changes when the way pictures are drawn changes, so older pictures are drawn again. */
// 2: boxes too large to mesh whole are drawn smaller instead of not at all.
const PICTURE_VERSION = 2;

/** Folders where the game's mods keep schematics: Litematica, then WorldEdit for Fabric and Forge. */
export function knownStructureFolders(): string[] {
  const game = minecraftFolder();
  return [path.join(game, 'schematics'), path.join(game, 'config', 'worldedit', 'schematics')];
}

async function isFolder(p: string): Promise<boolean> {
  return fs.stat(p).then((s) => s.isDirectory()).catch(() => false);
}

export class StructureLibrary {
  /** The folder last listed; paths from the page must lie inside it. */
  private folder: string | null = null;

  constructor(
    private readonly settings: Settings,
    private readonly cacheFolder: string,
  ) {}

  /** The folder last listed. */
  get current(): string | null {
    return this.folder;
  }

  /** The folder the library opens on: the one chosen last, else the first mod folder that exists. */
  async defaultFolder(): Promise<string | null> {
    const chosen = this.settings.data.structureFolder;
    if (chosen && (await isFolder(chosen))) return chosen;
    for (const known of knownStructureFolders()) if (await isFolder(known)) return known;
    return null;
  }

  async choose(folder: string): Promise<void> {
    this.settings.data.structureFolder = path.resolve(folder);
    await this.settings.save();
  }

  /** The structure files in `folder` and up to four folders deep, by name. */
  async list(folder: string | null): Promise<StructureFolder> {
    const root = folder ?? (await this.defaultFolder());
    if (!root) {
      this.folder = null;
      return { folder: null, files: [], truncated: false, suggested: knownStructureFolders() };
    }
    const resolved = path.resolve(root);
    if (!(await isFolder(resolved))) throw new Error(`${resolved} is not a folder that can be read`);
    this.folder = resolved;
    const files: StructureEntry[] = [];
    let truncated = false;
    const walk = async (dir: string, depth: number): Promise<void> => {
      const entries = await fs.readdir(dir, { withFileTypes: true }).catch(() => []);
      entries.sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' }));
      for (const e of entries) {
        if (files.length >= MAX_FILES) {
          truncated = true;
          return;
        }
        if (e.name.startsWith('.')) continue;
        const full = path.join(dir, e.name);
        if (e.isDirectory()) {
          if (depth < MAX_DEPTH) await walk(full, depth + 1);
          continue;
        }
        const ext = path.extname(e.name).slice(1).toLowerCase();
        if (!e.isFile() || !(STRUCTURE_EXTENSIONS as readonly string[]).includes(ext)) continue;
        const stat = await fs.stat(full).catch(() => null);
        if (!stat) continue;
        files.push({
          path: full,
          name: path.basename(e.name, path.extname(e.name)),
          folder: path.relative(resolved, dir),
          format: ext as StructureEntry['format'],
          bytes: stat.size,
          modified: stat.mtimeMs,
        });
      }
    };
    await walk(resolved, 0);
    return { folder: resolved, files, truncated, suggested: [] };
  }

  /** `value` as a structure file inside the listed folder; throws for anything else. */
  file(value: unknown): string {
    if (typeof value !== 'string' || value.length === 0 || value.length > 4096) throw new Error('A structure file must be named by its path');
    if (!this.folder) throw new Error('No schematic folder is open');
    const resolved = path.resolve(value);
    const root = pathKey(this.folder);
    const key = pathKey(resolved);
    if (!key.startsWith(root + path.sep)) throw new Error('That file is not in the schematic folder');
    const ext = path.extname(resolved).slice(1).toLowerCase();
    if (!(STRUCTURE_EXTENSIONS as readonly string[]).includes(ext)) throw new Error('A structure file ends in .schem, .nbt, .litematic, .mcstructure or .schematic');
    return resolved;
  }

  /** The cache name of a file's picture: changes with the file and with the game files it was drawn with. */
  private async key(file: string, texturesKey: string): Promise<string> {
    const stat = await fs.stat(file);
    return createHash('sha1').update(JSON.stringify([PICTURE_VERSION, pathKey(file), stat.size, stat.mtimeMs, texturesKey])).digest('hex');
  }

  async cached(file: string, texturesKey: string): Promise<StructureCached | null> {
    const key = await this.key(file, texturesKey);
    const base = path.join(this.cacheFolder, key);
    try {
      const info = sanitizeInfo(JSON.parse(await fs.readFile(`${base}.json`, 'utf8')));
      if (!info) return null;
      const picture = info.drawn ? new Uint8Array(await fs.readFile(`${base}.png`)) : null;
      return { info, picture };
    } catch {
      return null;
    }
  }

  async store(file: string, texturesKey: string, infoValue: unknown, pictureValue: unknown): Promise<void> {
    const info = sanitizeInfo(infoValue);
    if (!info) throw new Error('That picture description is not complete');
    let picture: Buffer | null = null;
    if (info.drawn) {
      if (!(pictureValue instanceof Uint8Array) || pictureValue.byteLength > MAX_PICTURE_BYTES) throw new Error('A picture must be a PNG of at most 4 MB');
      picture = Buffer.from(pictureValue.buffer, pictureValue.byteOffset, pictureValue.byteLength);
      if (!picture.subarray(0, 8).equals(PNG_SIGNATURE)) throw new Error('A picture must be a PNG');
    }
    const key = await this.key(file, texturesKey);
    await fs.mkdir(this.cacheFolder, { recursive: true });
    const base = path.join(this.cacheFolder, key);
    // The picture first, then the description that says it exists.
    if (picture) await writeWhole(`${base}.png`, picture);
    await writeWhole(`${base}.json`, Buffer.from(JSON.stringify(info), 'utf8'));
  }
}

/** Written beside the file, then moved over it, so a reader never sees half of it. */
async function writeWhole(file: string, bytes: Buffer): Promise<void> {
  const temp = `${file}.${process.pid}.tmp`;
  await fs.writeFile(temp, bytes);
  await fs.rename(temp, file);
}

function sanitizeInfo(value: unknown): StructurePictureInfo | null {
  if (typeof value !== 'object' || value === null) return null;
  const v = value as Partial<StructurePictureInfo>;
  const size = v.size;
  if (!Array.isArray(size) || size.length !== 3 || !size.every((n) => Number.isInteger(n) && n >= 0 && n <= 1 << 24)) return null;
  if (typeof v.blocks !== 'number' || !Number.isFinite(v.blocks) || v.blocks < 0) return null;
  if (typeof v.dataVersion !== 'number' || !Number.isInteger(v.dataVersion)) return null;
  if (typeof v.unknown !== 'number' || !Number.isInteger(v.unknown) || v.unknown < 0) return null;
  if (typeof v.tooLarge !== 'boolean' || typeof v.drawn !== 'boolean') return null;
  if (typeof v.scale !== 'number' || !Number.isInteger(v.scale) || v.scale < 1) return null;
  return { size: [size[0]!, size[1]!, size[2]!], blocks: v.blocks, dataVersion: v.dataVersion, unknown: v.unknown, tooLarge: v.tooLarge, drawn: v.drawn, scale: v.scale };
}
