// Bedrock worlds of before 1.18 in the built app: the corpus's of 1.16.40
// and 1.6.1 (tools/corpus/bedrock-old.mjs).
//
// The library names their version; Check world passes; the view draws them
// and the toolbar says which version they are of. The blocks placed by the
// old server read by today's names. A fill reaching below y 0 says that the
// game has the land there still to make, sets the rest and saves; Cubit then
// reads it from disk.
//
//   node scripts/old-bedrock-check.mjs [output folder]
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize, stepDone } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-old-bedrock-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const results = [];
const check = (name, ok, detail = '') => {
  results.push(ok);
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
  stepDone(name);
};
const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-old-bedrock-'));
const worlds = [['1.16.40.02', '1.16.40'], ['1.6.1.0', '1.6.1']].map(([folder, version]) => {
  const world = path.join(saves, `World ${version}`);
  cpSync(path.join(corpus, 'bedrock', 'old-worlds', folder), world, { recursive: true });
  return { world, version };
});
const exe = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const blockAt = (world, ...at) => /Block\s+(\S+)/.exec(spawnSync(exe, ['block-at', world, ...at.map(String)], { encoding: 'utf8' }).stdout)?.[1];

const harness = await launchApp({ saves, stallSeconds: 240 });
const { page, consoleErrors } = harness;
const shot = (name) => page.screenshot({ path: path.join(out, `${name}.png`) });
const text = async (selector) => (await page.locator(selector).first().innerText().catch(() => '')).replace(/\s+/g, ' ').trim();
const field = (name) => page.getByRole('textbox', { name, exact: true });
try {
  await resize(page, 1600, 900);
  for (const { world, version } of worlds) {
    await page.locator(`[data-world="${world.replace(/\\/g, '\\\\')}"]`).first().click();
    await page.locator('.details-open').waitFor({ timeout: 20000 });
    const details = await text('aside.details');
    check(`${version}: the library names its version`, details.includes(`Bedrock Edition ${version}`), details.slice(0, 160));
    await page.locator('.details').getByRole('button', { name: 'Check world' }).click();
    await page.locator('.check-verdict').waitFor({ timeout: 120000 });
    check(`${version}: Check world passes`, /comes back exactly/.test(await text('.check-verdict')), await text('.check-verdict'));
    await page.locator('.details-open').click();
    const drawn = await page
      .waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 240000 })
      .then(() => true, () => false);
    await page.waitForTimeout(4000);
    await shot(`view-${version}`);
    check(`${version}: the view draws it, named in the toolbar`, drawn && (await text('.world-view-toolbar .badge')).startsWith(`Bedrock ${version}`), await text('.world-view-toolbar .badge'));

    await page.locator('.world-view-canvas').focus();
    await page.keyboard.press('b');
    const view = await page.locator('.world-view-canvas').boundingBox();
    await page.mouse.click(view.x + view.width * 0.5, view.y + view.height * 0.8);
    await page.mouse.click(view.x + view.width * 0.55, view.y + view.height * 0.85);
    await field('From X').waitFor({ timeout: 10000 });
    for (let pass = 0; pass < 2; pass++)
      for (const [axis, [from, to]] of Object.entries({ X: [40, 42], Y: [-5, 130], Z: [40, 42] }))
        for (const [name, v] of [[`From ${axis}`, from], [`To ${axis}`, to]]) {
          await field(name).fill(String(v));
          await field(name).press('Enter');
        }
    await field('Block 1').fill('minecraft:glass');
    await page.getByRole('button', { name: 'Preview' }).click();
    await page.waitForFunction(() => /Would change/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
    const preview = await text('.edit-status');
    check(`${version}: a fill reaching below y 0 says the land there is still to come`, /Would change 1[.,]179 blocks/.test(preview) && /nothing below y 0/.test(preview), preview);
    const changes = (n) => page.waitForFunction((n) => new RegExp(n === 0 ? 'No unsaved changes' : `^${n} unsaved`).test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), n, { timeout: 120000 }).catch(() => {});
    await page.keyboard.press('Control+Enter');
    await changes(1);
    await page.keyboard.press('Control+s');
    await changes(0);
    check(`${version}: it is saved into the world`, blockAt(world, 41, 100, 41) === 'minecraft:glass' && blockAt(world, 8, 200, 8) !== undefined, `${blockAt(world, 41, 100, 41)}, ${blockAt(world, 8, 200, 8)}`);
    await page.getByRole('button', { name: 'Library' }).first().click();
  }
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await shot('error').catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
await harness.close();
rmSync(saves, { recursive: true, force: true });
console.log(`${results.filter(Boolean).length} of ${results.length} passed`);
process.exit(results.every(Boolean) ? 0 : 1);
