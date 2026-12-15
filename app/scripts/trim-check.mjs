// Trimming the selection and taking its whole chunks in the built app, on a
// copy of the corpus's 26.3 world.
//
// A box from -250 50 -16 to -220 81 14 (the count gate's, across the ground,
// its surface and the air above) is selected by its typed corners. Trim with
// no blocks named shrinks it to every block but air, as the command line's
// `cubit stage <world> trim` finds it; trim to stone shrinks it to the stone,
// as the command line finds that; trim to a block the box does not hold
// says so and leaves the box. Whole chunks takes the chunks the box reaches
// from the world's lowest height to its highest: x -256 to -209, y -64 to
// 319, z -16 to 15.
//
//   node scripts/trim-check.mjs [output folder]
//
// Needs the corpus's 26.3 world and `cargo build --release -p cubit-cli`.
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-trim-check'));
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

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-trim-saves-'));
const world = path.join(saves, 'World 26.3');
cpSync(path.join(corpus, 'worlds', '26.3'), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });

const harness = await launchApp({ saves });
const cli = (...args) => spawnSync(cubit, args, { encoding: 'utf8', env: { ...process.env, CUBIT_STAGES: harness.stages, CUBIT_BACKUPS: harness.backups } });
const trimmed = (...blocks) => cli('stage', world, 'trim', ...FROM.map(String), ...TO.map(String), ...blocks).stdout.trim().split(/\r?\n/).at(-1);

const { page, consoleErrors } = harness;
const corners = async () => {
  const v = [];
  for (const name of ['From X', 'From Y', 'From Z', 'To X', 'To Y', 'To Z']) v.push(await page.getByRole('textbox', { name, exact: true }).inputValue());
  return v.join(' ');
};
const setBox = async () => {
  for (let pass = 0; pass < 2; pass++) {
    for (const [i, axis] of ['X', 'Y', 'Z'].entries()) {
      for (const [name, v] of [[`From ${axis}`, FROM[i]], [`To ${axis}`, TO[i]]]) {
        const f = page.getByRole('textbox', { name, exact: true });
        await f.fill(String(v));
        await f.press('Enter');
      }
    }
  }
};
const status = async () => (await page.locator('.edit-status').innerText().catch(() => '')).replace(/\s+/g, ' ');
const trim = async (blocks, wait = true) => {
  const before = await corners();
  const field = page.getByRole('textbox', { name: 'Blocks to keep', exact: true });
  await field.fill(blocks);
  await page.getByRole('group', { name: 'Trim the box' }).getByRole('button', { name: 'Trim', exact: true }).click();
  if (wait) await page.waitForFunction((b) => {
    const ids = ['From X', 'From Y', 'From Z', 'To X', 'To Y', 'To Z'];
    const v = ids.map((n) => document.querySelector(`[aria-label="${n}"]`)?.value).join(' ');
    return v !== b;
  }, before, { timeout: 60000 }).catch(() => {});
  else await page.waitForFunction(() => /holds no/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
  return corners();
};

try {
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator(`[data-world="${world.replace(/\\/g, '\\\\')}"]`).first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('b');
  const view = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(view.x + view.width * 0.5, view.y + view.height * 0.8);
  await page.mouse.click(view.x + view.width * 0.55, view.y + view.height * 0.85);
  await page.getByRole('textbox', { name: 'From X', exact: true }).waitFor({ timeout: 10000 });
  await setBox();

  const allButAir = await trim('');
  const cliAll = trimmed();
  check('Trim with no blocks named keeps every block but air, as the command line trims it', allButAir === cliAll && allButAir !== `${FROM.join(' ')} ${TO.join(' ')}`, `${allButAir} | command line ${cliAll}; ${await status()}`);
  await page.screenshot({ path: path.join(out, '1-trimmed.png') });

  await setBox();
  const stone = await trim('stone');
  const cliStone = trimmed('stone');
  check('Trim to stone keeps the stone, as the command line trims it', stone === cliStone, `${stone} | command line ${cliStone}`);

  await setBox();
  const kept = await trim('diamond_block', false);
  check('Trim to a block the box does not hold says so and leaves the box', kept === `${FROM.join(' ')} ${TO.join(' ')}` && /holds no diamond_block/.test(await status()), `${kept}; ${await status()}`);

  await setBox();
  await page.getByRole('button', { name: 'Whole chunks', exact: true }).click();
  await page.waitForFunction(() => document.querySelector('[aria-label="From X"]')?.value === '-256', null, { timeout: 20000 }).catch(() => {});
  const chunks = await corners();
  check('Whole chunks takes the chunks the box reaches, from the lowest height to the highest', chunks === '-256 -64 -16 -209 319 15', chunks);
  await page.screenshot({ path: path.join(out, '2-whole-chunks.png') });
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await page.screenshot({ path: path.join(out, 'trim-error.png') }).catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
await harness.close();
rmSync(saves, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
