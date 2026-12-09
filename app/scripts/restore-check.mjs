// Restoring a backup in the built app: a backup by hand, a change to the
// world on disk after it, an edit staged in Cubit, then Restore. The world
// on disk must be as it was at the backup, the staged edit dropped, and the
// world as it was before the restore kept as a backup, so the restore can
// be taken back.
//
//   CUBIT_SAVES=<folder with world copies> node scripts/restore-check.mjs [world folder name]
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
  // The palette's keys are the only strings that start with minecraft: in such a small file.
  return [...d.toString('latin1').matchAll(/minecraft:[a-z_]+(\[[^\]]*\])?/g)].map((m) => m[0]);
}

const copy = mkdtempSync(path.join(os.tmpdir(), 'cubit-restore-saves-'));
const world = path.join(copy, worldFolder);
cpSync(path.join(saves, worldFolder), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
const AT = ['0', '120', '0'];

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

  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  const before = blockNow();
  check('The block at 0 120 0 is read before anything changes', before.length > 0, before.join(', '));

  // A backup by hand, from the app.
  await page.locator('.backups').getByRole('button', { name: 'Back up now' }).click();
  await page.locator('.backups-list li', { hasText: 'Backed up by hand' }).waitFor({ timeout: 120000 });
  check('Back up now makes a backup', true);

  // The world changes on disk after it, and an edit is staged in Cubit.
  const set = run('set-block', world, ...AT, 'gold_block');
  check('The world changes on disk after the backup', set.status === 0 && blockNow().includes('minecraft:gold_block'), `${set.stdout}${set.stderr}`.trim());
  const staged = run('stage', world, 'fill', '2', '120', '2', '3', '121', '3', 'stone');
  check('An edit is staged in Cubit', staged.status === 0, staged.stdout.trim());
  await page.keyboard.press('F5');
  await page.locator('.details-staged').waitFor({ timeout: 10000 }).catch(() => {});

  // Restore, asked first.
  const row = page.locator('.backups-list li', { hasText: 'Backed up by hand' });
  await row.getByRole('button', { name: /Restore the backup/ }).click();
  const dialog = page.getByRole('alertdialog');
  const asked = (await dialog.innerText().catch(() => '')).replace(/\s+/g, ' ');
  check('Restore asks first and says what happens', /Restore the backup from/.test(asked) && /backed up first/.test(asked) && /go back by restoring/.test(asked), asked);
  check('It warns that the unsaved edit in Cubit is dropped', /1 unsaved edit in Cubit is dropped/.test(asked), asked);
  await dialog.getByRole('button', { name: 'Restore' }).click();
  await page.locator('.backups-done').waitFor({ timeout: 120000 }).catch(() => {});
  const said = (await page.locator('.backups-done').innerText().catch(() => '')).replace(/\s+/g, ' ');
  check('It says what the restore did, and where the world as it was went', /^Restored: \d+ files? put back/.test(said) && /kept as the backup “Before restoring Backed up by hand”/.test(said) && /unsaved edits in Cubit were dropped/.test(said), said);

  // On disk: the block as it was, the stage empty, the state before kept.
  const after = blockNow();
  check('The world on disk is as it was at the backup', after.join() === before.join(), `${after.join(', ')} (was ${before.join(', ')})`);
  const history = run('stage', world, 'history');
  check('The staged edit is dropped', /Nothing staged/.test(history.stdout), history.stdout.trim());
  const list = run('backups', world).stdout;
  check('The world as it was before the restore is kept as a backup, by name', /Before restoring Backed up by hand/.test(list) && /Restored Backed up by hand/.test(list), list.trim().split('\n').slice(-3).join(' | '));
  check('That backup is in the panel too', (await page.locator('.backups-list li', { hasText: 'Before restoring Backed up by hand' }).count()) === 1);

  // The same restore again: the world is as it was then, so nothing changes and no backup is added.
  const countBefore = (run('backups', world).stdout.match(/\n/g) ?? []).length;
  await page.locator('.backups-list li', { hasText: /^Backed up by hand/ }).getByRole('button', { name: /Restore the backup/ }).click();
  await page.getByRole('alertdialog').getByRole('button', { name: 'Restore' }).click();
  await page.waitForFunction(() => /nothing changed/.test(document.querySelector('.backups-done')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
  const again = await page.locator('.backups-done').innerText().catch(() => '');
  check('Restoring what is there already says nothing changed and adds no backup', /nothing changed/.test(again) && (run('backups', world).stdout.match(/\n/g) ?? []).length === countBefore, again);
  check('The unsaved badge is gone from the inspector', (await page.locator('.details-staged').count()) === 0);
  check('No console errors', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} finally {
  await harness.close();
  rmSync(copy, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}

const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length} of ${results.length} passed`);
process.exit(failed.length === 0 ? 0 : 1);
