// Hollow and Naturalize in the built app. A stone cube (x -44 to -40, y 200
// to 204, z 36 to 40) and a stone block (x -34 to -32, y 200 to 208, z 36 to
// 38) are staged high above a copy of a world; a box around each is typed
// into the inspector, Shift+H and Shift+N choose the modes, each is
// previewed and applied, the world is saved, and the blocks are read back
// from disk.
//
//   CUBIT_SAVES=<folder with world copies> [CUBIT_TERRAIN_OUT=<folder>] node scripts/terrain-check.mjs [world folder name]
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
const out = process.env.CUBIT_TERRAIN_OUT ?? os.tmpdir();
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const copy = mkdtempSync(path.join(os.tmpdir(), 'cubit-terrain-saves-'));
const world = path.join(copy, worldFolder);
cpSync(path.join(saves, worldFolder), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const harness = await launchApp({ saves: copy });
try {
  const { page, consoleErrors, backups, stages } = harness;
  const env = { ...process.env, CUBIT_BACKUPS: backups, CUBIT_STAGES: stages };
  const run = (...args) => spawnSync(cubit, args, { encoding: 'utf8', env });
  for (const fill of [
    ['-44', '200', '36', '-40', '204', '40', 'stone'],
    ['-34', '200', '36', '-32', '208', '38', 'stone'],
  ]) {
    const r = run('stage', world, 'fill', ...fill);
    if (r.status !== 0) throw new Error(`staging failed: ${r.stdout}${r.stderr}`);
  }
  const blockAt = (at) => {
    const file = path.join(copy, `probe-${Date.now()}-${Math.random()}.schem`);
    const r = run('stage', world, 'export', ...at, ...at, file);
    if (r.status !== 0) return `${r.stdout}${r.stderr}`.trim();
    return [...gunzipSync(readFileSync(file)).toString('latin1').matchAll(/minecraft:[a-z_]+(\[[^\]]*\])?/g)].map((m) => m[0]).find((n) => n !== 'minecraft:air') ?? 'minecraft:air';
  };

  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator('[data-world]').first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await page.waitForFunction(() => /2 unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 });

  const field = (name) => page.getByRole('textbox', { name, exact: true });
  const setBox = async (from, to) => {
    const values = [...from, ...to];
    for (const [i, name] of ['To X', 'To Y', 'To Z', 'From X', 'From Y', 'From Z'].entries()) {
      const v = i < 3 ? values[3 + i] : values[i - 3];
      await field(name).fill(String(v));
      await field(name).press('Enter');
    }
  };
  const press = async (key) => {
    await page.evaluate(() => (document.activeElement instanceof HTMLElement ? document.activeElement.blur() : undefined));
    await page.keyboard.press(key);
  };
  const preview = async () => {
    await page.getByRole('button', { name: 'Preview' }).click();
    await page.waitForFunction(() => /Would change/.test(document.querySelector('.edit-status')?.textContent ?? '') || !!document.querySelector('.edit-error'), null, { timeout: 60000 }).catch(() => {});
    return (await page.locator('.edit-status').innerText()).replace(/\s+/g, ' ');
  };
  const apply = async (n) => {
    await press('Control+Enter');
    await page.waitForFunction((re) => new RegExp(re).test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), `^${n} unsaved changes$`, { timeout: 60000 });
    return (await page.locator('.history-body .history-row').first().innerText()).replace(/\s+/g, ' ');
  };

  // A box first: two clicks, then the corners typed.
  await press('b');
  const canvas = await page.locator('.world-view-canvas').boundingBox();
  for (const [fx, fy] of [[0.48, 0.55], [0.52, 0.58]]) {
    await page.mouse.move(canvas.x + canvas.width * fx, canvas.y + canvas.height * fy);
    await page.waitForFunction(() => !!document.querySelector('.world-view-hover'), null, { timeout: 5000 }).catch(() => {});
    await page.mouse.click(canvas.x + canvas.width * fx, canvas.y + canvas.height * fy);
  }
  await field('From X').waitFor({ timeout: 5000 });
  await setBox([-45, 199, 35], [-39, 205, 41]);

  await press('Shift+H');
  const title = await page.locator('.edit-title').innerText();
  check('Shift+H chooses Hollow, with a shell thickness and what fills the inside', title === 'Hollow' && (await field('Shell thickness').count()) === 1 && (await page.getByText('Fill the inside with').count()) === 1, title);
  await page.screenshot({ path: path.join(out, 'terrain-hollow.png') });
  const hollowPreview = await preview();
  check('Hollow previews the 3 x 3 x 3 inside of the cube', /Would change 27 blocks/.test(hollowPreview), hollowPreview);
  const hollowRow = await apply(3);
  check('Applying stages it, named in the history', /Hollow/.test(hollowRow) && / 27 /.test(hollowRow), hollowRow);

  await setBox([-34, 200, 36], [-32, 210, 38]);
  await press('Shift+N');
  check('Shift+N chooses Naturalize', (await page.locator('.edit-title').innerText()) === 'Naturalize');
  const natPreview = await preview();
  check('Naturalize previews a grass and three dirt in each of the 9 columns', /Would change 36 blocks/.test(natPreview), natPreview);
  await apply(4);

  await press('Control+s');
  await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 120000 });
  const found = {
    inside: blockAt(['-42', '202', '38']),
    wall: blockAt(['-44', '202', '38']),
    grass: blockAt(['-33', '208', '37']),
    dirt: blockAt(['-33', '205', '37']),
    stone: blockAt(['-33', '204', '37']),
  };
  check('On disk the cube is hollow and its wall stays', found.inside === 'minecraft:air' && found.wall === 'minecraft:stone', `${found.inside}, ${found.wall}`);
  check('On disk the block is grass, three of dirt, then stone', /^minecraft:grass_block/.test(found.grass) && found.dirt === 'minecraft:dirt' && found.stone === 'minecraft:stone', `${found.grass}, ${found.dirt}, ${found.stone}`);
  check('No console errors', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} finally {
  await harness.close();
  rmSync(copy, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}

const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length} of ${results.length} passed`);
process.exit(failed.length === 0 ? 0 : 1);
