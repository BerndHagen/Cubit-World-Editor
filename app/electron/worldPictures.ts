/**
 * Pictures of worlds for the library: a still from the spawn, drawn by the
 * page, kept in the user data folder. A picture belongs to the world as it
 * was and to the game files it was drawn with: when the game or Cubit saves
 * the world (level.dat, a region file or a Bedrock world's database changes)
 * or other game files would draw it, it is drawn again.
 */
import { createHash } from 'node:crypto';
import fs from 'node:fs/promises';
import path from 'node:path';

import { pathKey } from './library';

/** Changes when the way pictures are drawn changes, so older ones are drawn again. */
const PICTURE_VERSION = 2;
const MAX_PICTURE_BYTES = 4 * 1024 * 1024;
const PNG_SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

/** The newest change to the world's level.dat and overworld region files (a Bedrock world's database files), with level.dat's size. */
async function worldState(folder: string): Promise<string> {
  const level = await fs.stat(path.join(folder, 'level.dat'));
  let newest = 0;
  // Java's layout before 26.1 and since, and Bedrock's database, whose tables and log the game writes.
  for (const [dir, kind] of [
    [path.join(folder, 'region'), /\.mca$/],
    [path.join(folder, 'dimensions', 'minecraft', 'overworld', 'region'), /\.mca$/],
    [path.join(folder, 'db'), /\.(ldb|log)$/],
  ] as const) {
    const names = await fs.readdir(dir).catch(() => [] as string[]);
    for (const name of names) {
      if (!kind.test(name)) continue;
      const s = await fs.stat(path.join(dir, name)).catch(() => null);
      if (s && s.mtimeMs > newest) newest = s.mtimeMs;
    }
  }
  return `${level.size}:${level.mtimeMs}:${newest}`;
}

export class WorldPictures {
  constructor(private readonly folder: string) {}

  private async key(world: string, gameFiles: string): Promise<string> {
    return createHash('sha1').update(JSON.stringify([PICTURE_VERSION, pathKey(world), await worldState(world), gameFiles])).digest('hex');
  }

  /** The kept picture of `world` drawn with `gameFiles`; null when there is none for the world as it is now. */
  async cached(world: string, gameFiles: string): Promise<Uint8Array | null> {
    const file = path.join(this.folder, `${await this.key(world, gameFiles)}.png`);
    return fs.readFile(file).then((b) => new Uint8Array(b), () => null);
  }

  async store(world: string, gameFiles: string, value: unknown): Promise<void> {
    if (!(value instanceof Uint8Array) || value.byteLength > MAX_PICTURE_BYTES) throw new Error('A world picture must be a PNG of at most 4 MB');
    const png = Buffer.from(value.buffer, value.byteOffset, value.byteLength);
    if (!png.subarray(0, 8).equals(PNG_SIGNATURE)) throw new Error('A world picture must be a PNG');
    await fs.mkdir(this.folder, { recursive: true });
    const file = path.join(this.folder, `${await this.key(world, gameFiles)}.png`);
    const temp = `${file}.${process.pid}.tmp`;
    await fs.writeFile(temp, png);
    await fs.rename(temp, file);
  }
}
