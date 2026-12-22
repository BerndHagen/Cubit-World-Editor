// Drives structure files in the built app: opens the 1.16.5 game's igloo in
// a world of another version, saves the clipboard as a Litematica file,
// pastes it with the see-through preview, saves the world, and then checks
// with Cubit's own tools that the saved world holds the igloo, translated,
// block for block. A second run opens a file Cubit refuses and expects the
// reason and an unchanged clipboard.
//
//   CUBIT_SAVES=<folder with world copies> node scripts/structure-check.mjs [world folder name] [output folder]
//
// Needs the vanilla structures (tools/structures/fetch.mjs), the release
// command line and the structure_check example built:
//   cargo build --release -p cubit-cli
//   cargo build --release -p cubit-world --example structure_check
// The world (BuildMuseum by default) is copied first; the original is never written.
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize } from './harness.mjs';

const saves = process.env.CUBIT_SAVES;
if (!saves) throw new Error('Set CUBIT_SAVES to a folder with copies of worlds');
const worldFolder = process.argv[2] ?? 'BuildMuseum';
const out = path.resolve(process.argv[3] ?? path.join(os.tmpdir(), 'cubit-structure-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const igloo = path.join(corpus, 'structures', 'vanilla', '1.16.5', 'data', 'minecraft', 'structures', 'igloo', 'top.nbt');
const refused = path.join(corpus, 'structures', 'fawe', 'sponge1.schem');
for (const f of [igloo, refused]) if (!existsSync(f)) throw new Error(`${f} is missing; run node tools/structures/fetch.mjs`);
const exe = (name) => path.join(repoDir, 'target', 'release', process.platform === 'win32' ? `${name}.exe` : name);
const cubit = exe('cubit');
const structureCheck = path.join(repoDir, 'target', 'release', 'examples', process.platform === 'win32' ? 'structure_check.exe' : 'structure_check');

const copy = mkdtempSync(path.join(os.tmpdir(), 'cubit-structure-saves-'));
const world = path.join(copy, worldFolder);
cpSync(path.join(saves, worldFolder), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
const savedFile = path.join(out, 'saved.litematic');
rmSync(savedFile, { force: true });

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
const run = (file, args) => {
  const r = spawnSync(file, args, { encoding: 'utf8' });
  return { ok: r.status === 0, out: `${r.stdout ?? ''}${r.stderr ?? ''}`.trim() };
};

async function openWorld(page) {
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator('[data-world]').first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await page.waitForFunction(() => document.querySelector('.world-view-canvas')?.dataset.pending === '0', null, { timeout: 180000, polling: 'raf' });
}
const notice = (page) => page.locator('.history-notice').innerText().catch(() => '');
/** Ctrl+O opens the schematic library; its last link hands over to the system's file dialog, which the test variable answers. */
async function browseFile(page) {
  await page.keyboard.press('Control+o');
  await page.getByRole('dialog', { name: 'Schematic library' }).waitFor({ timeout: 5000 });
  await page.getByRole('button', { name: 'Browse other files…' }).click();
}
const badge = (page) => page.locator('.world-view-edit-state .badge').innerText();

let pasteAt = null;
let size = null;
let harness = await launchApp({ saves: copy, env: { CUBIT_TEST_OPEN_FILE: igloo, CUBIT_TEST_SAVE_FILE: savedFile } });
try {
  const { page, consoleErrors } = harness;
  await openWorld(page);
  const save = page.getByRole('button', { name: 'Save copy as file' });
  check('Save copy as file waits for a clipboard', await save.isDisabled());
  await browseFile(page);
  await page.waitForFunction(() => /Opened top\.nbt/.test(document.querySelector('.history-notice')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
  const opened = await notice(page);
  check('Ctrl+O, Browse other files opens the file and says what it holds', /Opened top\.nbt: 7 x 5 x 8, [\d.,]+ blocks/.test(opened), opened);
  check('It starts pasting', (await page.getByRole('button', { name: 'Paste' }).getAttribute('aria-pressed')) === 'true');
  // The core works out how the copy fits this world after the file is open.
  await page.getByText(/^Made in Minecraft/).waitFor({ timeout: 15000 }).catch(() => {});
  const clip = (await page.locator('[aria-labelledby="edit-clipboard"]').innerText()).replace(/\s+/g, ' ');
  check('The clipboard names the file', /7 x 5 x 8 from top\.nbt/.test(clip), clip);
  check('It names the release the file is from and this world\'s', /Made in Minecraft 1\.16\.5; this world is 1\.21\.11\. Every block keeps its form\./.test(clip), clip);
  // The igloo's furnace changes form (1.21.4 renamed its fields); its two beds hold only their id.
  check('It says the block data takes this version\'s form', /1 with data \(chests and their items, signs, entities\) takes this version's form/.test(clip), clip);

  await page.keyboard.press('Control+Shift+S');
  await page.waitForFunction(() => /Saved saved\.litematic/.test(document.querySelector('.history-notice')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
  const savedNotice = await notice(page);
  check('Ctrl+Shift+S saves the clipboard and names the format', /Saved saved\.litematic \(Litematica schematic\)/.test(savedNotice), savedNotice);
  const sameFile = run(structureCheck, ['--same', igloo, savedFile]);
  check('The saved file holds the igloo', sameFile.ok, sameFile.out.split(/\r?\n/).slice(0, 3).join(' | '));

  // Place it where the view's centre points, then preview and apply.
  const box = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await page.waitForFunction(() => document.querySelector('[aria-label="Paste X"]'), null, { timeout: 10000 }).catch(() => {});
  pasteAt = await Promise.all(['X', 'Y', 'Z'].map((a) => page.locator(`[aria-label="Paste ${a}"]`).inputValue().then(Number).catch(() => NaN)));
  check('A click places the paste', pasteAt.every(Number.isFinite), pasteAt.join(' '));
  await page.waitForFunction(() => document.querySelector('.world-view-canvas')?.dataset.ghost === 'shown', null, { timeout: 30000 }).catch(() => {});
  check('The translated copy shows see-through', (await page.locator('.world-view-canvas').getAttribute('data-ghost')) === 'shown');
  await page.screenshot({ path: path.join(out, 'structure-paste.png') });
  await page.getByRole('button', { name: 'Preview' }).click();
  await page.waitForFunction(() => /Would change/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 30000 }).catch(() => {});
  const preview = await page.locator('.edit-status').innerText().catch(() => '');
  check('A preview counts the paste', /Would change [\d.,]+ blocks/.test(preview), preview);
  await page.keyboard.press('Control+Enter');
  await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 30000 }).catch(() => {});
  const row = (await page.locator('.history-body .history-row').first().innerText().catch(() => '')).replace(/\s+/g, ' ');
  check('Apply stages the paste', /Paste 7 x 5 x 8/.test(row), row);
  await page.keyboard.press('Control+s');
  await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
  check('Save writes it into the world', /No unsaved changes/.test(await badge(page)));
  size = [7, 5, 8];
  check('The page logged no errors', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
} finally {
  await harness.close();
}

// The saved world, read by Cubit's command line: the pasted box exported and compared with the file.
if (pasteAt?.every(Number.isFinite) && size) {
  const far = pasteAt.map((v, i) => v + size[i] - 1);
  const exported = path.join(out, 'pasted.nbt');
  const stages = mkdtempSync(path.join(os.tmpdir(), 'cubit-structure-stage-'));
  const env = { ...process.env, CUBIT_STAGES: stages };
  const r = spawnSync(cubit, ['stage', world, 'export', ...pasteAt.map(String), ...far.map(String), exported], { encoding: 'utf8', env });
  spawnSync(cubit, ['stage', world, 'discard'], { env });
  rmSync(stages, { recursive: true, force: true });
  const same = r.status === 0 ? run(structureCheck, ['--same', igloo, exported]) : { ok: false, out: r.stderr };
  check('The saved world holds the igloo, translated, block for block', same.ok, same.out.split(/\r?\n/).slice(0, 3).join(' | '));
  const verify = run(cubit, ['verify', world]);
  check('The world reads and writes back exactly', verify.ok, verify.out.split(/\r?\n/).pop());
}

// A file Cubit refuses: the reason, and the clipboard as it was.
harness = await launchApp({ saves: copy, env: { CUBIT_TEST_OPEN_FILE: refused } });
try {
  const { page, consoleErrors } = harness;
  await openWorld(page);
  await browseFile(page);
  await page.waitForFunction(() => /holds no blocks/.test(document.querySelector('.history-notice')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
  const why = await notice(page);
  check('A file Cubit refuses says why', /cannot be used: it holds no blocks/.test(why), why);
  check('The clipboard stays empty', await page.getByRole('button', { name: 'Paste' }).isDisabled());
  check('The second run logged no errors', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  check('Second run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
} finally {
  await harness.close();
  rmSync(copy, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed}/${results.length} checks passed`);
process.exitCode = failed ? 1 : 0;
