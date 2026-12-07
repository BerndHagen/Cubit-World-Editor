/**
 * IPC handlers. Every handler checks that the call comes from the app's own
 * page and validates its arguments; world folders must come from the latest
 * library scan, so the renderer cannot point the core at arbitrary paths.
 */
import fs from 'node:fs/promises';
import path from 'node:path';
import { BrowserWindow, clipboard, dialog, ipcMain, shell, type IpcMainInvokeEvent } from 'electron';

import type { Dimension, PickHit, VerifyFinding, VerifyResult, ViewerInfo } from '../src/shared/api';
import { jarsFor } from './gameAssets';
import type { WorldLibrary } from './library';
import type { Native, NativeVerifyFinding, NativeVerifyJob, NativeViewer, NativeViewerTextures } from './native';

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

  // The 3D viewer: one world at a time, read-only.
  let viewer: NativeViewer | null = null;
  let textures: NativeViewerTextures | null = null;
  const MAX_COLUMNS = 1024;
  const dimensionFolder: Record<Dimension, string[]> = {
    overworld: ['region'],
    nether: ['DIM-1', 'region'],
    end: ['DIM1', 'region'],
  };

  handle('viewer:open', async (event, value, dim): Promise<ViewerInfo> => {
    const folder = world(value);
    const dimension: Dimension = dim === 'nether' || dim === 'end' ? dim : 'overworld';
    const info = library.entry(folder)?.world;
    viewer = null;
    textures = null;
    const jars = await jarsFor(info?.version, (progress) => {
      if (!event.sender.isDestroyed()) event.sender.send('viewer:progress', progress);
    });
    const opened = await native.openViewer(path.join(folder, ...dimensionFolder[dimension]), jars.map((j) => j.jar));
    const positions = opened.chunkPositions();
    if (positions.length === 0) {
      throw new Error(`The ${dimension === 'overworld' ? 'Overworld' : dimension === 'nether' ? 'Nether' : 'End'} has no chunks yet.`);
    }
    // Start at the spawn in the overworld; elsewhere above the middle of the chunks.
    let start: [number, number, number];
    if (dimension === 'overworld' && info?.spawn) {
      start = [info.spawn[0] + 0.5, info.spawn[1] + 24, info.spawn[2] + 0.5];
    } else {
      let sx = 0;
      let sz = 0;
      for (let i = 0; i < positions.length; i += 2) {
        sx += positions[i]!;
        sz += positions[i + 1]!;
      }
      const n = positions.length / 2;
      start = [(sx / n) * 16 + 8, 100, (sz / n) * 16 + 8];
    }
    textures = opened.textures();
    viewer = opened;
    return {
      textureSize: textures.size,
      textureLayers: textures.layers,
      start,
      chunks: positions.length / 2,
      assets: jars.map((j) => j.version),
    };
  });

  handle('viewer:textures', () => {
    if (!textures) throw new Error('No world is open for viewing');
    return textures.levels;
  });

  handle('viewer:mesh', (_e, value) => {
    if (!viewer) throw new Error('No world is open for viewing');
    if (!Array.isArray(value) || value.length % 2 !== 0 || value.length > MAX_COLUMNS * 2) {
      throw new Error('columns must be up to 1024 x, z pairs');
    }
    if (!value.every((v) => Number.isInteger(v) && Math.abs(v as number) < 2_000_000)) {
      throw new Error('columns must be chunk coordinates');
    }
    return viewer.mesh(value as number[]);
  });

  handle('viewer:pick', async (_e, origin, direction, maxDistance, fluids): Promise<PickHit | null> => {
    if (!viewer) throw new Error('No world is open for viewing');
    const vector = (v: unknown) => Array.isArray(v) && v.length === 3 && v.every((c) => typeof c === 'number' && Number.isFinite(c));
    if (!vector(origin) || !vector(direction) || typeof maxDistance !== 'number' || typeof fluids !== 'boolean') {
      throw new Error('pick takes an origin, a direction, a distance and whether fluids stop the ray');
    }
    const hit = await viewer.pick(origin as number[], direction as number[], maxDistance, fluids);
    if (!hit) return null;
    return { ...hit, block: hit.block as [number, number, number], face: hit.face as PickHit['face'] };
  });

  handle('viewer:close', () => {
    viewer = null;
    textures = null;
  });
}
