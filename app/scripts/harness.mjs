// Starts the built app for automated runs and connects to its window through
// the Chrome DevTools Protocol. Shared by ui-check and view-bench.
//
// The app runs with throwaway settings, backup and stage folders, and its window
// ignores the real mouse: Chromium would otherwise turn the desktop cursor's
// position into hover moves, and pointer lock leaves that cursor in the
// middle of the window.
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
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
export async function launchApp({ saves, port = 9339, debug = false, env = {} }) {
  const userData = mkdtempSync(path.join(os.tmpdir(), 'cubit-ui-data-'));
  const backups = mkdtempSync(path.join(os.tmpdir(), 'cubit-ui-backups-'));
  const stages = mkdtempSync(path.join(os.tmpdir(), 'cubit-ui-stages-'));
  const app = spawn(electronPath, ['.', `--remote-debugging-port=${port}`], {
    cwd: appDir,
    env: { ...process.env, ...env, CUBIT_SAVES: saves, CUBIT_USER_DATA: userData, CUBIT_BACKUPS: backups, CUBIT_STAGES: stages, CUBIT_IGNORE_OS_MOUSE: '1' },
    stdio: 'ignore',
  });
  let browser;
  const close = async () => {
    await browser?.close().catch(() => {});
    const exited = new Promise((resolve) => (app.exitCode !== null ? resolve() : app.once('exit', resolve)));
    app.kill();
    await exited;
    rmSync(userData, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    rmSync(backups, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    rmSync(stages, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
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
