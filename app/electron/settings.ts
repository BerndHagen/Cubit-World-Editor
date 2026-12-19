/**
 * Settings kept between sessions, stored as JSON in the user data folder.
 * Writes go to a temporary file first and replace the old file in one step,
 * so a crash never leaves a half-written settings file.
 */
import fs from 'node:fs/promises';
import path from 'node:path';

export interface SettingsData {
  /** Extra folders the library scans, in the order they were added. */
  sources: string[];
  /** The schematic library's folder, once chosen. */
  structureFolder?: string;
  /** When the user agreed to the Minecraft EULA, which running the game's server asks of them. */
  minecraftEula?: string;
  /** False where Cubit may not ask by itself whether a newer version is out. */
  updateCheck?: boolean;
  /** When it last asked, in milliseconds since the Unix epoch, and the latest version it was told of. */
  updateCheckedAt?: number;
  updateLatest?: string;
}

const DEFAULTS: SettingsData = { sources: [] };

function sanitize(value: unknown): SettingsData {
  if (typeof value !== 'object' || value === null) return { ...DEFAULTS };
  const { sources, structureFolder, minecraftEula, updateCheck, updateCheckedAt, updateLatest } = value as Record<keyof SettingsData, unknown>;
  return {
    sources: Array.isArray(sources) ? sources.filter((s): s is string => typeof s === 'string') : [],
    ...(typeof structureFolder === 'string' && structureFolder.length > 0 ? { structureFolder } : {}),
    ...(typeof minecraftEula === 'string' && minecraftEula.length > 0 ? { minecraftEula } : {}),
    ...(typeof updateCheck === 'boolean' ? { updateCheck } : {}),
    ...(typeof updateCheckedAt === 'number' && Number.isFinite(updateCheckedAt) ? { updateCheckedAt } : {}),
    ...(typeof updateLatest === 'string' && /^\d+\.\d+\.\d+/.test(updateLatest) ? { updateLatest } : {}),
  };
}

export class Settings {
  private constructor(
    private readonly file: string,
    public data: SettingsData,
  ) {}

  static async load(folder: string): Promise<Settings> {
    const file = path.join(folder, 'settings.json');
    try {
      return new Settings(file, sanitize(JSON.parse(await fs.readFile(file, 'utf8'))));
    } catch {
      return new Settings(file, { ...DEFAULTS });
    }
  }

  async save(): Promise<void> {
    await fs.mkdir(path.dirname(this.file), { recursive: true });
    const temp = `${this.file}.tmp`;
    await fs.writeFile(temp, JSON.stringify(this.data, null, 2), 'utf8');
    await fs.rename(temp, this.file);
  }
}
