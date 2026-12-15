// The Count tab in the built app, on a copy of the corpus's 26.3 world.
//
// A box from -250 50 -16 to -220 81 14 (the count gate's, whose counts the
// game confirms by cloning each block) is selected by its typed corners. The
// Count tab counts it: every block and its count as the command line counts
// the same box, the most first, and the status says 30,752 blocks. By state,
// the states add up to the same. Find on a row looks for that block in the
// selection. Ctrl+C copies the box, and counting the copy gives the same
// counts as the selection.
//
//   node scripts/count-check.mjs [output folder]
//
// Needs the corpus's 26.3 world and `cargo build --release -p cubit-cli`.
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-count-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const FROM = [-250, 50, -16];
const TO = [-220, 81, 14];
const VOLUME = 31 * 32 * 31;

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-count-saves-'));
const world = path.join(saves, 'World 26.3');
cpSync(path.join(corpus, 'worlds', '26.3'), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });

const harness = await launchApp({ saves });
const cli = (...args) => spawnSync(cubit, args, { encoding: 'utf8', env: { ...process.env, CUBIT_STAGES: harness.stages, CUBIT_BACKUPS: harness.backups } });
/** The command line's count of the box, by block: block (without minecraft:) to count. */
const expected = new Map(
  cli('stage', world, 'count', ...FROM.map(String), ...TO.map(String), 'blocks')
    .stdout.split(/\r?\n/)
    .filter((l) => /^\d+\t/.test(l))
    .map((l) => l.split('\t'))
    .map(([n, block]) => [block.replace(/^minecraft:/, ''), Number(n)]),
);

const { page, consoleErrors } = harness;
const text = async (selector) => (await page.locator(selector).first().innerText().catch(() => '')).replace(/\s+/g, ' ');
const number = (s) => Number(String(s).replace(/[^\d]/g, ''));
/** The table's rows: name to count. */
const rows = async () => {
  const cells = await page.locator('.history-content [aria-label="Block counts"] .places-body [role="row"]').evaluateAll((rs) => rs.map((r) => [...r.querySelectorAll('[role="cell"]')].map((c) => c.textContent?.trim() ?? '')));
  return cells.map(([name, n, share]) => ({ name, n: Number(String(n).replace(/[^\d]/g, '')), share }));
};
const counted = (re) => page.waitForFunction((src) => new RegExp(src).test(document.querySelector('.history-content [role="status"]')?.textContent ?? ''), re.source, { timeout: 120000 }).then(() => true, () => false);

try {
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator(`[data-world="${world.replace(/\\/g, '\\\\')}"]`).first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });

  // The box, by its typed corners.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('b');
  const view = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(view.x + view.width * 0.5, view.y + view.height * 0.8);
  await page.mouse.click(view.x + view.width * 0.55, view.y + view.height * 0.85);
  await page.getByRole('textbox', { name: 'From X', exact: true }).waitFor({ timeout: 10000 });
  for (let pass = 0; pass < 2; pass++) {
    for (const [i, axis] of ['X', 'Y', 'Z'].entries()) {
      for (const [name, v] of [[`From ${axis}`, FROM[i]], [`To ${axis}`, TO[i]]]) {
        const f = page.getByRole('textbox', { name, exact: true });
        await f.fill(String(v));
        await f.press('Enter');
      }
    }
  }

  await page.getByRole('tab', { name: 'Count' }).click();
  const button = page.locator('.history-content').getByRole('button', { name: 'Count', exact: true });
  await button.click();
  const done = await counted(/blocks of \d+ kinds in the selection/);
  const status = await text('.history-content [role="status"]');
  const byBlock = await rows();
  const same = byBlock.length === expected.size && byBlock.every((r) => expected.get(r.name) === r.n);
  const sorted = byBlock.every((r, i) => i === 0 || byBlock[i - 1].n >= r.n);
  check('The selection is counted: every block as the command line counts it (the counts the game confirms), the most first', done && same && sorted, `${byBlock.length} rows; ${byBlock.slice(0, 4).map((r) => `${r.name} ${r.n} ${r.share}`).join(', ')}`);
  check('The status says how many blocks of how many kinds', number(status.split(' blocks')[0]) === VOLUME && new RegExp(`of ${expected.size} kinds`).test(status), status);
  await page.screenshot({ path: path.join(out, '1-by-block.png') });

  await page.locator('.history-content').getByRole('combobox', { name: 'Group by' }).selectOption('state');
  const byState = await rows();
  const states = byState.reduce((a, r) => a + r.n, 0);
  check('By state, the states add up to the same blocks', byState.length >= byBlock.length && states === VOLUME && (await text('.history-content [aria-label="Block counts"] [role="columnheader"]')) === 'State', `${byState.length} states, ${states} blocks`);
  await page.locator('.history-content').getByRole('combobox', { name: 'Group by' }).selectOption('block');

  await page.locator('.history-content').getByRole('button', { name: 'Find stone', exact: true }).click();
  const findText = await page.getByRole('textbox', { name: 'Blocks to find' }).inputValue();
  const findScope = await page.getByRole('combobox', { name: 'Where to look' }).inputValue();
  check('Find on a row looks for that block in the selection', findText === 'stone' && findScope === 'selection', `${findText} in ${findScope}`);

  // The copy of the same box counts the same.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+c');
  await page.waitForFunction(() => /Copied/.test(document.querySelector('.history-notice')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
  await page.getByRole('tab', { name: 'Count' }).click();
  await page.locator('.history-content').getByRole('combobox', { name: 'What to count' }).selectOption('copy');
  await button.click();
  const copyDone = await counted(/in the copy, 31 x 32 x 31/);
  const copyRows = await rows();
  const copySame = copyRows.length === byBlock.length && copyRows.every((r) => expected.get(r.name) === r.n);
  check('The copy of the box counts the same blocks', copyDone && copySame, `${await text('.history-content [role="status"]')}`);
  await page.screenshot({ path: path.join(out, '2-copy.png') });
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await page.screenshot({ path: path.join(out, 'count-error.png') }).catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
await harness.close();
rmSync(saves, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
