// Saving in the built app shows how far it has come. A large fill is
// staged, then saved with Ctrl+S; while the save runs the header names its
// part with a share and the edit panel says which step of four it is and
// how many files of how many. Every text both show is recorded as it
// changes, so a step that flashes by between two looks is still seen.
// Afterwards the block is on disk, nothing is staged and the backups name
// the save.
//
//   CUBIT_SAVES=<folder with world copies> [CUBIT_SAVE_OUT=<folder for a picture>] node scripts/save-check.mjs [world folder name]
//
// Needs the release command line: cargo build --release -p cubit-cli
import { spawnSync } from 'node:child_process';
import { cpSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { gunzipSync } from 'node:zlib';

import { launchApp, repoDir, resize } from './harness.mjs';

const saves = process.env.CUBIT_SAVES;
if (!saves) throw new Error('Set CUBIT_SAVES to a folder with copies of worlds');
const worldFolder = process.argv[2] ?? 'BuildMuseum';
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

/** The block names in a one-block Sponge schematic export. */
function blockIn(file) {
  const d = gunzipSync(readFileSync(file));
  return [...d.toString('latin1').matchAll(/minecraft:[a-z_]+(\[[^\]]*\])?/g)].map((m) => m[0]);
}

const STEPS = ['Preparing', 'Backing up', 'Writing', 'Finishing'];
const copy = mkdtempSync(path.join(os.tmpdir(), 'cubit-save-saves-'));
const world = path.join(copy, worldFolder);
cpSync(path.join(saves, worldFolder), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
const AT = ['0', '200', '0'];

const harness = await launchApp({ saves: copy });
try {
  const { page, consoleErrors, backups, stages } = harness;
  const env = { ...process.env, CUBIT_BACKUPS: backups, CUBIT_STAGES: stages };
  const run = (...args) => spawnSync(cubit, args, { encoding: 'utf8', env });
  const blockNow = () => {
    const file = path.join(copy, `probe-${Date.now()}.schem`);
    const r = run('stage', world, 'export', ...AT, ...AT, file);
    return r.status === 0 ? blockIn(file) : [`${r.stdout}${r.stderr}`.trim()];
  };

  // A fill across the four regions around the origin, so the save writes several files.
  const staged = run('stage', world, 'fill', '-300', '200', '-300', '300', '201', '300', 'gold_block');
  check('A large fill is staged', staged.status === 0, staged.stdout.trim().split('\n').pop());

  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator(`[data-world$="${worldFolder}"]`).first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 180000 });
  check('The world opens with the staged fill as one unsaved change', true);
  const button = page.locator('.world-view-edit-state').getByRole('button', { name: 'Save' });
  await button.waitFor({ timeout: 30000 });
  await page.waitForFunction(() => !document.querySelector('.world-view-edit-state button.primary')?.hasAttribute('disabled'), null, { timeout: 60000 });

  // Every text the header badge and the edit panel's status show, as each changes.
  await page.evaluate(() => {
    const seen = { badge: [], status: [] };
    window.__saveSeen = seen;
    const note = () => {
      const badge = document.querySelector('.world-view-edit-state .badge')?.textContent ?? '';
      const status = document.querySelector('.edit-status .edit-muted')?.textContent?.trim() ?? '';
      if (seen.badge.at(-1) !== badge) seen.badge.push(badge);
      if (status && seen.status.at(-1) !== status) seen.status.push(status);
    };
    window.__saveObserver = new MutationObserver(note);
    window.__saveObserver.observe(document.body, { subtree: true, childList: true, characterData: true });
    note();
  });
  await page.locator('.world-view-canvas').focus();
  const started = Date.now();
  await page.keyboard.press('Control+s');
  // A picture while the world is backed up, kept when CUBIT_SAVE_OUT names a folder.
  if (process.env.CUBIT_SAVE_OUT) {
    await page.waitForFunction(() => /^Backing up/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
    await page.screenshot({ path: path.join(process.env.CUBIT_SAVE_OUT, 'saving.png') });
  }
  await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 300000 });
  const took = Date.now() - started;
  const seen = await page.evaluate(() => {
    window.__saveObserver.disconnect();
    return window.__saveSeen;
  });
  const shown = seen.badge.filter((b) => !/unsaved change/.test(b));
  console.log(`      badge: ${seen.badge.join(' | ')}`);
  console.log(`      status: ${seen.status.join(' | ')}`);
  console.log(`      save took ${took} ms`);

  const named = shown.filter((b) => STEPS.some((s) => b.startsWith(s)));
  check('While it saves, the header says so instead of the unsaved count', shown.length > 0 && shown.every((b) => b === 'Saving' || STEPS.some((s) => b.startsWith(s))), shown.join(' | '));
  check('The header names the part that runs, with its share', named.some((b) => /^(Preparing|Backing up|Writing|Finishing) \d{1,3}%$/.test(b)), named.join(' | '));
  const order = named.map((b) => STEPS.findIndex((s) => b.startsWith(s)));
  check('The parts come in order', order.every((v, i) => i === 0 || v >= order[i - 1]), order.join(' '));
  const percents = named.map((b) => Number(/(\d+)%/.exec(b)?.[1] ?? -1));
  check('No share is above 100%', percents.every((p) => p <= 100), percents.join(' '));
  const steps = seen.status.filter((s) => /^Step [1-4] of 4: /.test(s));
  check('The edit panel says which step of four runs and counts its files', steps.some((s) => /\d of [\d\s., ]+ (region |changed |written )?files?/.test(s)), steps.slice(0, 4).join(' | '));
  check('The backup of the world is seen being made', steps.some((s) => /Backing up the world first/.test(s)) || named.some((b) => b.startsWith('Backing up')), steps.concat(named).join(' | '));

  const notice = await page.locator('.activity-panel, .world-view').getByText(/Saved 1 operation into the world/).first().innerText().catch(() => '');
  check('Afterwards it says what was saved', /A backup was taken first/.test(notice), notice);
  const jobRow = await page.locator('.jobs-row, .jobs li').first().innerText().catch(() => '');

  // On disk.
  const after = blockNow();
  check('The fill is in the world on disk', after.includes('minecraft:gold_block'), after.join(', '));
  const history = run('stage', world, 'history');
  check('Nothing is staged any more', /Nothing staged/.test(history.stdout), history.stdout.trim());
  const list = run('backups', world).stdout;
  check('The backups hold the world before and after the save', /Before the first change/.test(list) && /Saved 1 edit\(s\) from Cubit/.test(list), list.trim().split('\n').slice(-2).join(' | '));
  if (jobRow) console.log(`      job: ${jobRow.replace(/\s+/g, ' ')}`);
  check('No console errors', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} finally {
  await harness.close();
  rmSync(copy, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}

const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length} of ${results.length} passed`);
process.exit(failed.length === 0 ? 0 : 1);
