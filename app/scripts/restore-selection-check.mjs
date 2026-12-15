// Restoring a selection from a backup in the built app, on a copy of the
// corpus's 26.3 world. Cubit's command line, with the app's own backup
// store, fills a box of 41 x 31 x 41 with gold blocks and saves, which takes
// the backup "Before the first change" and one of the world as saved. In the
// app, a box over the western half (x -20 to 0) is selected; Restore
// (Shift+R) offers both, the newest chosen, which changes nothing; the older
// one is chosen, previewed and applied; saving takes more backups, which
// Restore then lists first, the chosen one kept. The command line, reading the saved world, finds the gold of
// the eastern half alone: 20 x 31 x 41.
//
//   node scripts/restore-selection-check.mjs [output folder]
//
// Needs the corpus's 26.3 world and `cargo build --release -p cubit-cli`.
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-restore-selection-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-restore-saves-'));
const world = path.join(saves, 'World 26.3');
cpSync(path.join(corpus, 'worlds', '26.3'), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });

const harness = await launchApp({ saves });
const cli = (...args) => spawnSync(cubit, args, { encoding: 'utf8', env: { ...process.env, CUBIT_STAGES: harness.stages, CUBIT_BACKUPS: harness.backups } });
const gold = () => cli('stage', world, 'find', 'gold_block').stdout.trim().split(/\r?\n/).at(-1) ?? '';
cli('stage', world, 'fill', '-20', '60', '-20', '20', '90', '20', 'gold_block');
cli('stage', world, 'save');
check('Before: the box is gold, and the world has two backups', /^52111 found/.test(gold()) && cli('backups', world).stdout.trim().split(/\r?\n/).length === 2, gold());

try {
  const { page, consoleErrors } = harness;
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator('[data-world]').first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });

  // A box over the western half.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('b');
  const view = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(view.x + view.width * 0.5, view.y + view.height * 0.5);
  await page.mouse.click(view.x + view.width * 0.55, view.y + view.height * 0.55);
  await page.getByRole('textbox', { name: 'From X', exact: true }).waitFor({ timeout: 10000 });
  for (let pass = 0; pass < 2; pass++) {
    for (const [name, v] of [['From X', -20], ['From Y', 60], ['From Z', -20], ['To X', 0], ['To Y', 90], ['To Z', 20]]) {
      const f = page.getByRole('textbox', { name, exact: true });
      await f.fill(String(v));
      await f.press('Enter');
    }
  }

  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Shift+R');
  const picker = page.getByRole('combobox', { name: 'Backup to restore from' });
  await picker.waitFor({ timeout: 10000 });
  const options = await picker.locator('option').allInnerTexts();
  const pressed = await page.getByRole('button', { name: /^Restore/ }).first().getAttribute('aria-pressed');
  check('Shift+R opens Restore with both backups, the newest chosen', options.length === 2 && /Before the first change/.test(options[1]) && (await picker.inputValue()) === (await picker.locator('option').first().getAttribute('value')) && pressed === 'true', `${options.join(' | ')}; pressed ${pressed}`);
  await page.getByRole('button', { name: 'Preview' }).click();
  await page.waitForFunction(() => /Would change/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
  const same = (await page.locator('.edit-status').innerText().catch(() => '')).replace(/\s+/g, ' ');
  check('The newest backup is the world as saved: restoring from it changes nothing', /Would change 0 blocks/.test(same), same);
  await picker.selectOption({ label: options[1] });
  const chosen = await picker.inputValue();
  const inspector = (await page.locator('.edit-panel').innerText()).replace(/\s+/g, ' ');
  check('The inspector says what a restore puts back', /The selection as the backup holds it: its blocks, their data and the entities in it/.test(inspector) && /Entities still in the selection keep who they are/.test(inspector), inspector.slice(0, 200));

  await page.getByRole('button', { name: 'Preview' }).click();
  await page.waitForFunction(() => /Would change/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
  const preview = (await page.locator('.edit-status').innerText().catch(() => '')).replace(/\s+/g, ' ');
  const blocks = Number(/Would change ([\d.,]+) blocks/.exec(preview)?.[1]?.replace(/[.,]/g, '') ?? 0);
  check('The preview counts the western half: 21 x 31 x 41 blocks', blocks === 26691, preview);
  await page.screenshot({ path: path.join(out, 'restore.png') });

  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  const staged = await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 120000 }).then(() => true, () => false);
  const history = (await page.locator('.history-content').innerText().catch(() => '')).replace(/\s+/g, ' ');
  check('Applying stages it as one step, named for the backup', staged && /Restore from /.test(history), history.slice(0, 160));
  await page.keyboard.press('Control+s');
  const saved = await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 180000 }).then(() => true, () => false);
  check('The restore is saved', saved);
  await page.waitForFunction(() => (document.querySelector('[aria-label="Backup to restore from"]')?.querySelectorAll('option').length ?? 0) > 2, null, { timeout: 20000 }).catch(() => {});
  const after = await picker.locator('option').allInnerTexts();
  check('Saving took backups, which Restore lists first, keeping the one chosen', after.length > 2 && after[0] !== options[0] && (await picker.inputValue()) === chosen, after.join(' | '));
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await harness.page.screenshot({ path: path.join(out, 'restore-error.png') }).catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
const left = gold();
const verified = cli('verify', world).stdout.trim().split(/\r?\n/).at(-1) ?? '';
await harness.close();
check('On disk: the eastern half alone is gold, 20 x 31 x 41', /^25420 found/.test(left), left);
check('The world reads and writes back byte for byte', /byte for byte/.test(verified), verified);
rmSync(saves, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
