/**
 * The Electron main process: one window, a locked-down renderer, and the
 * Rust core behind IPC.
 */
import { existsSync, mkdirSync, mkdtempSync, rmSync, statSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { app, BrowserWindow, dialog, session } from 'electron';

import { registerIpc, scriptInfo } from './ipc';
import { logError } from './log';
import { WorldLibrary } from './library';
import { loadNative } from './native';
import { Settings } from './settings';
import { GameServers } from './gameServer';
import { ScriptLibrary } from './scripts';
import { StructureLibrary } from './structures';
import { Updates } from './updates';
import { WorldPictures } from './worldPictures';

const devServer = process.env['VITE_DEV_SERVER_URL'];
/** The app folder; compiled files live in `dist-electron/electron`. */
const appRoot = path.join(__dirname, '..', '..');
const indexFile = path.join(appRoot, 'dist', 'index.html');
/** The window and taskbar icon, drawn from the mark by scripts/icon/make-icon.mjs. */
const iconFile = path.join(appRoot, 'resources', process.platform === 'win32' ? 'icon.ico' : 'icon.png');

/** Paths compare without regard to case where the file system ignores it, such as drive letters. */
function samePath(a: string, b: string): boolean {
  const [x, y] = [path.resolve(a), path.resolve(b)];
  return process.platform === 'linux' ? x === y : x.toLowerCase() === y.toLowerCase();
}

/** True for the app's own page: the dev server's origin, or the built index file. */
function isTrustedUrl(url: string): boolean {
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return false;
  }
  if (devServer) return parsed.origin === new URL(devServer).origin;
  return parsed.protocol === 'file:' && samePath(fileURLToPath(parsed), indexFile);
}

async function createWindow(): Promise<void> {
  const settings = await Settings.load(app.getPath('userData'));
  const native = loadNative();
  const library = new WorldLibrary(native, settings);

  const win = new BrowserWindow({
    width: 1440,
    height: 900,
    minWidth: 1100,
    minHeight: 680,
    show: false,
    title: 'Cubit',
    icon: iconFile,
    backgroundColor: '#151719',
    titleBarStyle: 'hidden',
    ...(process.platform === 'darwin'
      ? { trafficLightPosition: { x: 12, y: 11 } }
      : // One pixel short of the bar, so its bottom line runs under the buttons too.
        { titleBarOverlay: { color: '#1d2022', symbolColor: '#c9cfca', height: 35 } }),
    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      contextIsolation: true,
      sandbox: true,
      nodeIntegration: false,
      spellcheck: false,
      additionalArguments: [`--cubit-version=${app.getVersion()}`],
    },
  });

  win.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
  win.webContents.on('will-navigate', (event, url) => {
    if (!isTrustedUrl(url)) event.preventDefault();
  });
  win.once('ready-to-show', () => win.show());
  // Automated checks drive the window through DevTools; the real mouse, wherever
  // it rests on the desktop, must not hover or click in it meanwhile.
  if (process.env['CUBIT_IGNORE_OS_MOUSE'] === '1') win.setIgnoreMouseEvents(true);
  win.webContents.on('render-process-gone', (_event, details) => {
    logError('window process gone', `${details.reason} (exit code ${details.exitCode})`);
    // The page's state is gone with it; staged edits are kept on disk and come back.
    if (details.reason !== 'clean-exit' && !win.isDestroyed()) void win.webContents.reload();
  });
  win.webContents.on('unresponsive', () => logError('window unresponsive', 'the page stopped answering'));

  const structures = new StructureLibrary(settings, path.join(app.getPath('userData'), 'structure-pictures'));
  const pictures = new WorldPictures(path.join(app.getPath('userData'), 'world-pictures'));
  const games = new GameServers(settings, native);
  const scripts = new ScriptLibrary(path.join(app.getPath('userData'), 'scripts'), (source) => scriptInfo(native, source));
  registerIpc(win, native, library, structures, pictures, games, new Updates(settings, app.getVersion()), scripts, isTrustedUrl);

  if (devServer) await win.loadURL(devServer);
  else await win.loadFile(indexFile);
}

/**
 * The portable copy: a `data` folder beside Cubit.exe, as the zip ships it,
 * keeps everything Cubit writes (settings, logs, pictures, the game's
 * server, backups and staged edits) there instead of in the user's profile,
 * so the folder can be carried to another computer whole. The installed
 * copy has no such folder; deleting it makes a portable copy use the
 * profile too. Its absence is decided once, before anything is written.
 */
function portableData(): string | null {
  if (!app.isPackaged) return null;
  const dir = path.join(path.dirname(process.execPath), 'data');
  return existsSync(dir) && statSync(dir).isDirectory() ? dir : null;
}

/** Whether `dir` takes files: tried by writing one, as Windows' permissions cannot be read reliably. */
function writable(dir: string): boolean {
  const probe = path.join(dir, `.cubit-write-check-${process.pid}`);
  try {
    writeFileSync(probe, '');
    rmSync(probe);
    return true;
  } catch {
    return false;
  }
}

const portable = portableData();
/** A portable copy whose data folder takes no files: it says so once the app is ready, and stops. */
let refusedData: { folder: string; scratch: string } | null = null;
if (portable) {
  if (!writable(portable)) {
    // Falling back to the profile would scatter a portable copy's data without a word. Chromium's own
    // files go to a throwaway folder until the message is shown, so nothing lands in the profile either.
    const scratch = mkdtempSync(path.join(os.tmpdir(), 'cubit-refused-'));
    app.setPath('userData', scratch);
    refusedData = { folder: portable, scratch };
  } else {
    app.setPath('userData', path.join(portable, 'user'));
    // Read by the Rust core when it backs a world up or stages an edit; a check's own folders still win.
    process.env['CUBIT_BACKUPS'] ??= path.join(portable, 'backups');
    process.env['CUBIT_STAGES'] ??= path.join(portable, 'stages');
    for (const sub of ['user', 'backups', 'stages']) mkdirSync(path.join(portable, sub), { recursive: true });
  }
}

// Automated checks keep their settings apart from the user's, a portable copy's included.
const userDataOverride = process.env['CUBIT_USER_DATA'];
if (userDataOverride) app.setPath('userData', path.resolve(userDataOverride));

app.whenReady().then(() => {
  if (refusedData) {
    // dialog.showErrorBox returns at once and shows nothing on Windows (Electron 45, before or after ready); a message box does.
    dialog.showMessageBoxSync({
      type: 'error',
      title: 'Cubit',
      message: 'Cubit cannot write to its data folder',
      detail: `This copy of Cubit keeps its settings, backups and unsaved edits in\n${refusedData.folder}\nbut that folder cannot be written to. Move the Cubit folder somewhere you can write to, such as your Documents or a USB drive, or delete the data folder to keep them in your Windows user profile instead.`,
      buttons: ['Close'],
      // Esc and the title bar's X close it too.
      cancelId: 0,
      noLink: true,
    });
    rmSync(refusedData.scratch, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
    app.exit(1);
    return;
  }
  // The 3D view locks the pointer to look around; nothing else is granted.
  session.defaultSession.setPermissionRequestHandler((wc, permission, callback) =>
    callback(permission === 'pointerLock' && isTrustedUrl(wc.getURL())),
  );
  return createWindow();
});

app.on('child-process-gone', (_event, details) => {
  logError(`${details.type} process gone`, `${details.reason} (exit code ${details.exitCode})`);
});
process.on('uncaughtException', (error) => logError('main process error', error.message, error.stack));
process.on('unhandledRejection', (reason) => logError('main process rejection', String((reason as Error)?.message ?? reason), (reason as Error)?.stack));

app.on('window-all-closed', () => app.quit());
