// Converting a world in the built app, on a copy of the corpus's 26.3 world.
//
// The library's Convert offers Bedrock and the Java versions older than the
// world, names the new world for what it becomes, and puts it in the folder
// chosen. Stopped halfway it leaves nothing behind. Run through, it says what
// it made and names every block it replaced; the new world is in the library
// at its version, opens in the 3D view, and reads back whole from the command
// line. The source is the same, byte for byte, as before.
//
//   node scripts/convert-check.mjs [output folder]
//
// Needs the corpus's 26.3 world and `cargo build --release -p cubit-cli`.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-convert-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-convert-saves-'));
const place = mkdtempSync(path.join(os.tmpdir(), 'cubit-convert-place-'));
const world = path.join(saves, 'World 26.3');
cpSync(path.join(corpus, 'worlds', '26.3'), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
/** Every file of a folder with its contents, in one digest. */
const digest = (folder) => {
  const h = createHash('sha256');
  const walk = (d) => {
    for (const n of readdirSync(d).sort()) {
      const p = path.join(d, n);
      if (statSync(p).isDirectory()) walk(p);
      else h.update(path.relative(folder, p)).update(readFileSync(p));
    }
  };
  walk(folder);
  return h.digest('hex');
};
const before = digest(world);

const harness = await launchApp({ saves, env: { CUBIT_TEST_CONVERT_FOLDER: place } });
const { page, consoleErrors } = harness;
const panel = page.locator('.convert');
const text = async () => (await panel.innerText().catch(() => '')).replace(/\s+/g, ' ');
const says = async (re, timeout) => {
  await page.waitForFunction((src) => new RegExp(src).test((document.querySelector('.convert')?.textContent ?? '').replace(/\s+/g, ' ')), re.source, { timeout }).catch(() => {});
  return text();
};

try {
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator(`[data-world="${world.replace(/\\/g, '\\\\')}"]`).first().click();
  await page.getByRole('button', { name: 'Convert', exact: true }).click();
  const to = page.getByRole('combobox', { name: 'Convert to' });
  await page.waitForFunction(() => document.querySelectorAll('.convert select option').length > 0, null, { timeout: 10000 });
  const offered = await to.locator('option').allInnerTexts();
  check('It offers Bedrock and each older Java version, newest first', /^Bedrock/.test(offered[0] ?? '') && offered[1] === 'Java 26.2' && offered.at(-1) === 'Java 1.14.4' && !offered.includes('Java 26.3'), offered.join(', '));
  const name = page.getByRole('textbox', { name: 'Name of the new world' });
  const first = await name.inputValue();
  await to.selectOption({ label: 'Java 1.16.5' });
  check('The name says what it becomes, and follows the choice', /\(Bedrock\)$/.test(first) && /\(1\.16\.5\)$/.test(await name.inputValue()), `${first}, then ${await name.inputValue()}`);
  await page.getByRole('button', { name: 'Change', exact: true }).click();
  await page.waitForFunction((p) => document.querySelector('.convert-place')?.textContent === p, place, { timeout: 10000 }).catch(() => {});
  check('The folder chosen is where it goes', (await page.locator('.convert-place').innerText()) === place);
  await name.fill('Old World');
  await page.screenshot({ path: path.join(out, '1-choose.png') });

  // Stopped halfway.
  await page.getByRole('button', { name: 'Convert to Java 1.16.5' }).click();
  const going = await says(/chunk [1-9][\d.,]* of [1-9]/, 60000);
  await page.screenshot({ path: path.join(out, '2-running.png') });
  await panel.getByRole('button', { name: 'Cancel' }).click();
  const stopped = await says(/Stopped; nothing was made/, 60000);
  check('Progress counts chunks; stopped, it says so and leaves nothing behind', /Converting to Java 1\.16\.5: chunk/.test(going) && /Stopped; nothing was made/.test(stopped) && readdirSync(place).length === 0, `${going.slice(0, 90)} | ${readdirSync(place).join(' ')}`);

  // Run through.
  await page.getByRole('button', { name: 'Convert to Java 1.16.5' }).click();
  const made = await says(/Made for Java 1\.16\.5/, 180000);
  check('It says what it made', /Made for Java 1\.16\.5: 3[.,]888 chunks, [\d.,]+ blocks with data, such as chests, and [\d.,]+ entities/.test(made), made.slice(0, 200));
  const part = panel.getByRole('button', { name: /kinds of block replaced/ });
  await part.click();
  const rows = await panel.locator('.convert-table tbody tr').allInnerTexts();
  check('Each block replaced is named with what it became, the most first', /deepslate\s+stone\s+[\d.,]+/.test(rows[0] ?? ''), `${rows.length} rows, first ${(rows[0] ?? '').replace(/\s+/g, ' ')}`);
  await page.screenshot({ path: path.join(out, '3-made.png') });
  const fits = await page.locator('.details').evaluate((el) => el.scrollWidth <= el.clientWidth + 1 && [...el.querySelectorAll('.details-actions .button')].every((b) => b.getBoundingClientRect().right <= el.getBoundingClientRect().right - 8));
  check('The panel, its buttons and the report fit the window', fits);
  await panel.getByRole('button', { name: 'Show the new world' }).click();
  await page.waitForFunction(() => document.querySelector('.details-name h2')?.textContent === 'Old World', null, { timeout: 20000 }).catch(() => {});
  const shown = (await page.locator('.details-name').innerText()).replace(/\s+/g, ' ');
  check('The new world is in the library, at its version', /^Old World Java Edition 1\.16\.5/.test(shown), shown);
  await page.locator('.details-open').click();
  const faces = await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 }).then(() => true, () => false);
  await page.waitForTimeout(1500);
  await page.screenshot({ path: path.join(out, '4-opened.png') });
  check('It opens in the 3D view', faces);
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await page.screenshot({ path: path.join(out, 'convert-error.png') }).catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
await harness.close();

const verified = spawnSync(cubit, ['verify', path.join(place, 'Old World')], { encoding: 'utf8' });
check('Every record of the new world reads and writes back', /back byte for byte/.test(verified.stdout), verified.stdout.trim().split(/\r?\n/).at(-1));
check('The source is the same, byte for byte', digest(world) === before);
rmSync(saves, { recursive: true, force: true });
rmSync(place, { recursive: true, force: true });
const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
