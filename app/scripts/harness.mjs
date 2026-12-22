// Starts the built app for automated runs and connects to its window through
// the Chrome DevTools Protocol. Shared by ui-check and view-bench.
//
// The app runs with throwaway settings, backup and stage folders, and its window
// ignores the real mouse: Chromium would otherwise turn the desktop cursor's
// position into hover moves, and pointer lock leaves that cursor in the
// middle of the window.
import { spawn } from 'node:child_process';
import { cpSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readlinkSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import electronPath from 'electron';
import { chromium } from 'playwright-core';

export const appDir = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
export const repoDir = path.dirname(appDir);

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * Starts the app on `saves`, a folder of world copies, and returns its page.
 * `consoleErrors` collects what the page logs as errors; `close` stops the
 * app and removes its folders. `env` adds environment variables, such as
 * CUBIT_MINECRAFT for a game folder of the run's own.
 */
/**
 * Checks back worlds up, lock them, edit and save them: the worlds they are
 * given must be copies. A link or junction in the saves folder leads to a
 * world elsewhere, perhaps the real one, so it is refused.
 */
export function refuseLinkedWorlds(saves) {
  for (const name of readdirSync(saves)) {
    const entry = path.join(saves, name);
    if (lstatSync(entry).isSymbolicLink()) {
      throw new Error(`${entry} links to ${readlinkSync(entry)}: give the checks copies of worlds, never links to them`);
    }
  }
}

/** The last step a check finished, and when: what a stalled run reports. */
const progress = { step: 'starting the app', at: Date.now() };

/** Tells the watchdog a step finished. */
export function stepDone(name) {
  progress.step = name;
  progress.at = Date.now();
}

// What a check runs of the command line keeps its backups and staged edits
// apart too: without this it would write into the person's own folders.
for (const [name, folder] of [['CUBIT_BACKUPS', 'cubit-check-backups-'], ['CUBIT_STAGES', 'cubit-check-stages-']]) {
  if (process.env[name]) continue;
  const own = mkdtempSync(path.join(os.tmpdir(), folder));
  process.env[name] = own;
  process.on('exit', () => rmSync(own, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));
}

/** Removes a folder of the app's; Windows may hold its files for some seconds after the app is gone. */
async function removed(folder) {
  for (let attempt = 1; ; attempt += 1) {
    try {
      rmSync(folder, { recursive: true, force: true });
      return;
    } catch (error) {
      if (attempt === 60) {
        console.log(`Left behind: ${folder} (${error.code})`);
        return;
      }
      await sleep(500);
    }
  }
}

/**
 * Starts the app. `settings` is written as its settings file first. With `stallSeconds`, a watchdog ends a run in which no
 * step finished for that long: it says after which step, keeps a picture of
 * the window in the temp folder, closes the app and exits with 2, so a stall
 * is reported instead of waiting forever. A check failing with an error
 * closes the app too.
 */
export async function launchApp({ saves, port = Number(process.env.CUBIT_CHECK_PORT ?? 9339), debug = false, env = {}, stallSeconds = 0, settings = null, clients = process.env.CUBIT_CLIENTS }) {
  refuseLinkedWorlds(saves);
  const userData = mkdtempSync(path.join(os.tmpdir(), 'cubit-ui-data-'));
  // Settings to start with, such as the schematic library's folder.
  if (settings) writeFileSync(path.join(userData, 'settings.json'), JSON.stringify(settings));
  // CUBIT_CLIENTS, a folder of game files named by version such as 26.3.jar, saves each run its download of the textures.
  // A check of the app without game files passes `clients: null`.
  if (clients) {
    mkdirSync(path.join(userData, 'game'));
    for (const name of readdirSync(clients).filter((n) => /^26\.\d+(\.\d+)?\.jar$/.test(n))) cpSync(path.join(clients, name), path.join(userData, 'game', name));
  }
  const backups = mkdtempSync(path.join(os.tmpdir(), 'cubit-ui-backups-'));
  const stages = mkdtempSync(path.join(os.tmpdir(), 'cubit-ui-stages-'));
  // CUBIT_APP_EXE runs a packaged Cubit.exe, such as the installed one, instead of the built app in this folder.
  const exe = process.env.CUBIT_APP_EXE;
  const app = spawn(exe ?? electronPath, [...(exe ? [] : ['.']), `--remote-debugging-port=${port}`], {
    cwd: exe ? path.dirname(exe) : appDir,
    env: { ...process.env, CUBIT_RELEASES_URL: 'none', ...env, CUBIT_SAVES: saves, CUBIT_USER_DATA: userData, CUBIT_BACKUPS: backups, CUBIT_STAGES: stages, CUBIT_IGNORE_OS_MOUSE: '1' },
    stdio: 'ignore',
  });
  let browser;
  const close = async () => {
    await browser?.close().catch(() => {});
    const exited = new Promise((resolve) => (app.exitCode !== null ? resolve() : app.once('exit', resolve)));
    app.kill();
    await exited;
    for (const folder of [userData, backups, stages]) await removed(folder);
  };
  try {
    for (let attempt = 0; attempt < 50 && !browser; attempt += 1) {
      browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`).catch(() => sleep(200).then(() => undefined));
    }
    if (!browser) throw new Error('Could not connect to the app');
    let page;
    for (let attempt = 0; attempt < 50 && !page; attempt += 1) {
      page = browser.contexts().flatMap((c) => c.pages()).find((p) => p.url().endsWith('index.html'));
      if (!page) await sleep(200);
    }
    if (!page) throw new Error('The app window did not open');
    const consoleErrors = [];
    page.on('console', (m) => {
      if (debug) console.log(`  console.${m.type()}: ${m.text()}`);
      if (m.type() === 'error') consoleErrors.push(m.text());
    });
    page.on('pageerror', (e) => consoleErrors.push(String(e)));
    // Nothing may run out of the window, where no scroll bar leads: each place it does is logged once, as an error.
    await page.evaluate(() => {
      const said = new Set();
      setInterval(() => {
        const root = document.getElementById('root');
        if (!root || (root.scrollHeight <= root.clientHeight + 1 && document.scrollingElement.scrollHeight <= innerHeight + 1)) return;
        const lowest = [...root.querySelectorAll('*')].map((e) => [e.getBoundingClientRect().bottom, e]).filter(([bottom, e]) => {
          if (bottom <= innerHeight + 1) return false;
          for (let p = e.parentElement; p && p !== root; p = p.parentElement) if (getComputedStyle(p).overflowY !== 'visible') return false;
          return true;
        });
        const what = lowest.length ? `${lowest[0][1].tagName}.${lowest[0][1].className}` : 'something placed absolutely';
        if (said.has(what)) return;
        said.add(what);
        console.error(`Runs out of the window by ${root.scrollHeight - root.clientHeight} px: ${what}`);
      }, 500);
    });
    if (stallSeconds > 0) {
      stepDone('the app started');
      const timer = setInterval(async () => {
        if (Date.now() - progress.at < stallSeconds * 1000) return;
        clearInterval(timer);
        const picture = path.join(os.tmpdir(), `cubit-stalled-${Date.now()}.png`);
        await page.screenshot({ path: picture, timeout: 5000 }).catch(() => {});
        console.error(`STALLED: no step finished for ${stallSeconds} s after "${progress.step}". The window: ${picture}`);
        await close().catch(() => {});
        process.exit(2);
      }, 5000);
      timer.unref();
      const fail = async (e) => {
        console.error(`ERROR after "${progress.step}": ${e?.stack ?? e}`);
        clearInterval(timer);
        // The window as it was, to see why; a check that closed it on the way out leaves nothing to picture.
        if (page.isClosed()) {
          console.error('The window was closed before the error reached the harness: a check pictures it on its own way out.');
        } else {
          const picture = path.join(os.tmpdir(), `cubit-error-${Date.now()}.png`);
          const taken = await page.screenshot({ path: picture, timeout: 5000 }).then(() => true, () => false);
          console.error(taken ? `The window: ${picture}` : 'The window could not be pictured: the page did not answer in 5 s.');
        }
        // Failed whatever closing does: a close that never ends leaves Node nothing to wait on, and it would exit 0.
        process.exitCode = 1;
        await Promise.race([close().catch(() => {}), sleep(30000)]);
        process.exit(1);
      };
      process.once('unhandledRejection', fail);
      process.once('uncaughtException', fail);
    }
    return { app, page, consoleErrors, close, stages, backups, userData };
  } catch (error) {
    await close();
    throw error;
  }
}

/**
 * Sets the page's layout size. Electron's DevTools endpoint has no Browser
 * window commands, so sizes are set by viewport emulation: the page lays out
 * exactly as in a window of that content size.
 */
export async function resize(page, width, height) {
  await page.setViewportSize({ width, height });
  await page.waitForTimeout(300);
}

/** Pixels that differ clearly between two PNG screenshots (base64), compared in the page. */
export function differingPixels(page, a, b) {
  return page.evaluate(
    async ([a, b]) => {
      const load = async (s) => {
        const img = new Image();
        img.src = `data:image/png;base64,${s}`;
        await img.decode();
        const c = new OffscreenCanvas(img.width, img.height);
        const ctx = c.getContext('2d');
        ctx.drawImage(img, 0, 0);
        return ctx.getImageData(0, 0, img.width, img.height).data;
      };
      const [x, y] = await Promise.all([load(a), load(b)]);
      let n = 0;
      for (let i = 0; i < x.length; i += 4) if (Math.abs(x[i] - y[i]) + Math.abs(x[i + 1] - y[i + 1]) + Math.abs(x[i + 2] - y[i + 2]) > 30) n++;
      return n;
    },
    [a, b],
  );
}
