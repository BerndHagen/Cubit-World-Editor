/**
 * The Electron main process: one window, a locked-down renderer, and the
 * Rust core behind IPC.
 */
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { app, BrowserWindow, session } from 'electron';

import { registerIpc } from './ipc';
import { logError } from './log';
import { WorldLibrary } from './library';
import { loadNative } from './native';
import { Settings } from './settings';
import { GameServers } from './gameServer';
import { StructureLibrary } from './structures';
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
  registerIpc(win, native, library, structures, pictures, games, isTrustedUrl);

  if (devServer) await win.loadURL(devServer);
  else await win.loadFile(indexFile);
}

// Automated checks keep their settings apart from the user's.
const userDataOverride = process.env['CUBIT_USER_DATA'];
if (userDataOverride) app.setPath('userData', path.resolve(userDataOverride));

app.whenReady().then(() => {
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
