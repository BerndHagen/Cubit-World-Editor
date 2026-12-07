/**
 * IPC handlers. Every handler checks that the call comes from the app's own
 * page and validates its arguments; world folders must come from the latest
 * library scan, so the renderer cannot point the core at arbitrary paths.
 */
import fs from 'node:fs/promises';
import path from 'node:path';
import { BrowserWindow, clipboard, dialog, ipcMain, shell, type IpcMainInvokeEvent } from 'electron';

import type { VerifyFinding, VerifyResult } from '../src/shared/api';
import type { WorldLibrary } from './library';
import type { Native, NativeVerifyFinding, NativeVerifyJob } from './native';

const MAX_ICON_BYTES = 1024 * 1024;
const PNG_SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
const PROGRESS_INTERVAL_MS = 120;
const MAX_CLIPBOARD_CHARS = 16 * 1024 * 1024;

function requireString(value: unknown, name: string): string {
  if (typeof value !== 'string' || value.length === 0 || value.length > 4096) {
    throw new Error(`${name} must be a non-empty string`);
  }
  return value;
}

export function registerIpc(win: BrowserWindow, native: Native, library: WorldLibrary, isTrustedUrl: (url: string) => boolean): void {
  const trusted = (event: IpcMainInvokeEvent) => {
    const frame = event.senderFrame;
    if (!frame || frame !== win.webContents.mainFrame || !isTrustedUrl(frame.url)) {
      throw new Error('Request from an untrusted frame');
    }
  };
  const handle = (channel: string, fn: (event: IpcMainInvokeEvent, ...args: unknown[]) => unknown) =>
    ipcMain.handle(channel, (event, ...args) => {
      trusted(event);
      return fn(event, ...args);
    });
  const world = (value: unknown) => {
    const folder = library.resolveWorld(requireString(value, 'folder'));
    if (!folder) throw new Error('That world is not in the library');
    return folder;
  };

  handle('library:load', () => library.load());

  // The renderer has no clipboard permission; text is copied here instead.
  handle('clipboard:write-text', (_e, value) => {
    if (typeof value !== 'string' || value.length > MAX_CLIPBOARD_CHARS) throw new Error('text must be a string');
    clipboard.writeText(value);
  });

  handle('library:add-source', async () => {
    const result = await dialog.showOpenDialog(win, {
      title: 'Add a folder with Minecraft worlds',
      properties: ['openDirectory'],
    });
    const folder = result.filePaths[0];
    if (result.canceled || !folder) return null;
    await library.addSource(folder);
    return library.load();
  });

  handle('library:remove-source', async (_e, value) => {
    await library.removeSource(requireString(value, 'path'));
    return library.load();
  });

  handle('world:icon', async (_e, value) => {
    const file = path.join(world(value), 'icon.png');
    try {
      const stat = await fs.stat(file);
      if (!stat.isFile() || stat.size > MAX_ICON_BYTES) return null;
      const bytes = await fs.readFile(file);
      if (!bytes.subarray(0, 8).equals(PNG_SIGNATURE)) return null;
      return `data:image/png;base64,${bytes.toString('base64')}`;
    } catch {
      return null;
    }
  });

  handle('world:show-in-folder', (_e, value) => {
    shell.showItemInFolder(path.join(world(value), 'level.dat'));
  });

  const toFinding = (f: NativeVerifyFinding): VerifyFinding => ({
    file: f.file,
    chunkX: f.chunkX ?? undefined,
    chunkZ: f.chunkZ ?? undefined,
    message: f.message,
  });

  let active: NativeVerifyJob | null = null;
  // The game rewrites region files in place while a world is open, so a
  // check could report damage that is not there, and a backup could copy it.
  const refuseInUse = async (folder: string) => {
    if (await native.worldInUse(folder)) {
      throw new Error('The world is open in Minecraft or a server. Close it there first.');
    }
  };

  handle('world:backups', (_e, value) => native.listBackups(world(value)));
  handle('world:back-up', async (_e, value) => {
    const folder = world(value);
    await refuseInUse(folder);
    return native.backUp(folder);
  });

  handle('world:verify', async (event, value): Promise<VerifyResult> => {
    const folder = world(value);
    if (active) throw new Error('A check is already running');
    await refuseInUse(folder);
    const job = new native.VerifyJob(folder);
    active = job;
    const sendProgress = () => {
      if (!event.sender.isDestroyed()) event.sender.send('world:verify-progress', { folder, ...job.progress() });
    };
    const timer = setInterval(sendProgress, PROGRESS_INTERVAL_MS);
    try {
      const result = await job.run();
      return { ...result, warnings: result.warnings.map(toFinding), failures: result.failures.map(toFinding) };
    } finally {
      clearInterval(timer);
      sendProgress();
      active = null;
    }
  });

  handle('world:cancel-verify', () => active?.cancel());
  win.on('closed', () => active?.cancel());
}
