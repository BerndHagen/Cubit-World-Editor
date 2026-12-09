// A server world of the Bukkit family before 26.1 in the built app: the
// Nether and End in folders of their own beside the main world. The world
// is made from a copy of a game world the way such a server migrates one:
// DIM-1 moved into world_nether/, DIM1 into world_the_end/, level.dat copied
// into each. The library must list it once, with its Nether and End; the
// Nether must open and draw; a fill staged in the Nether must be saved into
// world_nether, never into the main world's own DIM-1.
//
//   CUBIT_WORLD=<a pre-26.1 world with a Nether and an End> node scripts/server-check.mjs
//
// Needs the release command line: cargo build --release -p cubit-cli
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdtempSync, readFileSync, renameSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { gunzipSync } from 'node:zlib';

import { launchApp, repoDir, resize } from './harness.mjs';

const source = process.env.CUBIT_WORLD;
if (!source) throw new Error('Set CUBIT_WORLD to a world from before 26.1 with a Nether and an End');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
const blockIn = (file) => [...gunzipSync(readFileSync(file)).toString('latin1').matchAll(/minecraft:[a-z_]+(\[[^\]]*\])?/g)].map((m) => m[0]);

// The server folder: world, world_nether/DIM-1, world_the_end/DIM1.
const server = mkdtempSync(path.join(os.tmpdir(), 'cubit-server-'));
const world = path.join(server, 'world');
cpSync(source, world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
for (const [member, folder] of [['world_nether', 'DIM-1'], ['world_the_end', 'DIM1']]) {
  cpSync(path.join(world, 'level.dat'), path.join(server, member, 'level.dat'));
  renameSync(path.join(world, folder), path.join(server, member, folder));
}
const netherRegion = path.join(server, 'world_nether', 'DIM-1', 'region', 'r.0.0.mca');
const netherBefore = readFileSync(netherRegion);
const AT = ['1', '100', '1'];

const harness = await launchApp({ saves: server });
try {
  const { page, consoleErrors, backups, stages } = harness;
  const env = { ...process.env, CUBIT_BACKUPS: backups, CUBIT_STAGES: stages };
  const run = (...args) => spawnSync(cubit, args, { encoding: 'utf8', env });

  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.waitForSelector('[data-world]', { timeout: 60000 });
  const listed = await page.locator('[data-world]').evaluateAll((els) => [...new Set(els.map((e) => e.getAttribute('data-world')))]);
  check('The library lists the server world once, not its Nether and End folders', listed.length === 1 && listed[0].endsWith('world'), listed.join(' | '));

  await page.locator('[data-world]').first().click();
  const fact = await page.locator('.details dt', { hasText: 'Nether and End' }).locator('xpath=following-sibling::dd[1]').innerText().catch(() => '');
  check('Its details name the folders the server keeps the Nether and End in', fact.trim() === 'world_nether, world_the_end', fact);

  // A fill staged in the Nether before the world is opened.
  const staged = run('stage', world, 'fill', '0', '100', '0', '3', '100', '3', 'diamond_block', 'nether');
  check('A fill is staged in the Nether', staged.status === 0, staged.stdout.trim().split('\n').pop());

  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  const nether = page.getByRole('radiogroup', { name: 'Dimension' }).getByRole('radio', { name: 'Nether' });
  check('The Nether can be chosen: it has chunks', (await nether.getAttribute('aria-disabled')) !== 'true', await nether.getAttribute('title'));
  await nether.click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 }).catch(() => {});
  await page.waitForFunction(() => document.querySelector('.world-view-canvas')?.dataset.pending === '0', null, { timeout: 180000, polling: 'raf' }).catch(() => {});
  const status = await page.locator('.world-view-status').innerText();
  check('The Nether opens and draws', /[1-9][\d.,]* faces/.test(status), status.replace(/\s+/g, ' '));
  await page.screenshot({ path: path.join(process.env.CUBIT_SERVER_OUT ?? os.tmpdir(), 'server-nether.png') });

  await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
  check('The staged fill is one unsaved change', /1 unsaved change/.test(await page.locator('.world-view-edit-state .badge').innerText()));
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+s');
  await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 300000 });
  const notice = await page.getByText(/Saved 1 operation into the world/).first().innerText().catch(() => '');
  check('Saving says what was saved', /A backup was taken first/.test(notice), notice);

  // On disk.
  const probe = path.join(server, 'probe.schem');
  const exported = run('stage', world, 'export', ...AT, ...AT, probe, 'nether');
  const block = exported.status === 0 ? blockIn(probe) : [`${exported.stdout}${exported.stderr}`.trim()];
  check('The fill is in the Nether on disk', block.includes('minecraft:diamond_block'), block.join(', '));
  check('It was written into world_nether', !readFileSync(netherRegion).equals(netherBefore));
  check("Nothing was written into the main world's own DIM-1", !existsSync(path.join(world, 'DIM-1')));
  const verifyNether = run('verify', path.join(server, 'world_nether'));
  check('world_nether verifies', verifyNether.status === 0, verifyNether.stdout.trim().split('\n').pop());
  const list = run('backups', world).stdout;
  check('The world is backed up before and after', /Before the first change/.test(list) && /Saved 1 edit\(s\) from Cubit/.test(list), list.trim().split('\n').length + ' backups');
  check('No console errors', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} finally {
  await harness.close();
  rmSync(server, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}

const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length} of ${results.length} passed`);
process.exit(failed.length === 0 ? 0 : 1);
