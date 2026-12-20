/**
 * The user's scripts: the `.js` files of one folder in Cubit's user data.
 * The page names a script by its file's name and never by a path. Scripts
 * are only ever read as text and handed to Cubit's own interpreter; nothing
 * here opens or runs one with the system, where a `.js` file is a program.
 */
import fs from 'node:fs/promises';
import path from 'node:path';

import type { ScriptFile, ScriptFolder, ScriptInfo } from '../src/shared/api';

/** The most a script's file holds; the interpreter reads no more. */
export const SCRIPT_BYTES = 1024 * 1024;
const MAX_FILES = 500;
/** What every system takes as a file's name: no path, no device name, no dot or blank at its end. */
const NAME = /^(?!(?:con|prn|aux|nul|com\d|lpt\d)$)[^\\/:*?"<>|\u0000-\u001f]{0,79}[^\\/:*?"<>|\u0000-\u001f. ]$/i;

export class ScriptLibrary {
  constructor(
    readonly folder: string,
    private readonly info: (source: string) => ScriptInfo,
  ) {}

  private file(name: unknown): string {
    if (typeof name !== 'string' || name.startsWith('.') || !NAME.test(name)) {
      throw new Error('A script\'s name is up to 80 characters, without \\ / : * ? " < > | and without a dot at either end');
    }
    return path.join(this.folder, `${name}.js`);
  }

  async list(): Promise<ScriptFolder> {
    const entries = await fs.readdir(this.folder, { withFileTypes: true }).catch(() => []);
    const names = entries.filter((e) => e.isFile() && /\.js$/i.test(e.name)).map((e) => e.name);
    names.sort((a, b) => a.localeCompare(b, undefined, { numeric: true, sensitivity: 'base' }));
    const files: ScriptFile[] = [];
    for (const name of names.slice(0, MAX_FILES)) {
      const full = path.join(this.folder, name);
      const stat = await fs.stat(full).catch(() => null);
      if (!stat) continue;
      const file = name.slice(0, -3);
      if (stat.size > SCRIPT_BYTES) {
        files.push({ file, source: '', info: { name: null, about: null, settings: [], problem: { message: 'The file is larger than the 1 MB a script may be', line: 0 } } });
        continue;
      }
      const source = await fs.readFile(full, 'utf8').catch(() => null);
      if (source !== null) files.push({ file, source, info: this.info(source) });
    }
    return { folder: this.folder, files };
  }

  /** Writes a script; one that is there already only when `replace` says so. */
  async save(name: unknown, source: unknown, replace: unknown): Promise<ScriptFolder> {
    const file = this.file(name);
    if (typeof source !== 'string' || Buffer.byteLength(source) > SCRIPT_BYTES) throw new Error('A script is text of at most 1 MB');
    await fs.mkdir(this.folder, { recursive: true });
    try {
      await fs.writeFile(file, source, { encoding: 'utf8', flag: replace === true ? 'w' : 'wx' });
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code === 'EEXIST') throw new Error(`There is a script named ${String(name)} already: choose another name`);
      throw e;
    }
    return this.list();
  }

  /** The folder, made when it is not there, for the file manager to show. */
  async ready(): Promise<string> {
    await fs.mkdir(this.folder, { recursive: true });
    return this.folder;
  }
}
