// Moving in the built app as WorldEdit does: up and down a floor, through a
// wall, onto the block under the cursor. A house is staged in a copy of a
// world high above the ground, its floors at y 200, 205 and 210 (x -44 to
// -36, z 36 to 44) and a wall two blocks thick at x -37 to -36 in the
// lowest room; the camera's position is read from the status bar.
//
//   CUBIT_SAVES=<folder with world copies> node scripts/moves-check.mjs [world folder name]
//
// Needs the release command line: cargo build --release -p cubit-cli
import { spawnSync } from 'node:child_process';
import { cpSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize } from './harness.mjs';

const saves = process.env.CUBIT_SAVES;
if (!saves) throw new Error('Set CUBIT_SAVES to a folder with copies of worlds');
const worldFolder = process.argv[2] ?? 'BuildMuseum';
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const copy = mkdtempSync(path.join(os.tmpdir(), 'cubit-moves-saves-'));
const world = path.join(copy, worldFolder);
cpSync(path.join(saves, worldFolder), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};
const EYE = 1.62;
const near = (a, b, d = 0.05) => Math.abs(a - b) <= d;

const harness = await launchApp({ saves: copy });
try {
  const { page, consoleErrors, backups, stages } = harness;
  const env = { ...process.env, CUBIT_BACKUPS: backups, CUBIT_STAGES: stages };
  for (const fill of [
    ['-44', '200', '36', '-36', '200', '44', 'stone'],
    ['-44', '205', '36', '-36', '205', '44', 'stone'],
    ['-44', '210', '36', '-36', '210', '44', 'stone'],
    ['-37', '201', '36', '-36', '204', '44', 'stone'],
  ]) {
    const r = spawnSync(cubit, ['stage', world, 'fill', ...fill], { encoding: 'utf8', env });
    if (r.status !== 0) throw new Error(`staging the house failed: ${r.stdout}${r.stderr}`);
  }

  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  const folder = await page.locator('[data-world]').first().getAttribute('data-world');
  // Two places to start from: in the lowest room facing the wall (+x), and above the roof looking down.
  await page.evaluate(
    ([key, list]) => localStorage.setItem(key, JSON.stringify(list)),
    [
      `cubit.bookmarks:${folder}`,
      [
        { id: 'room', name: 'Room', dimension: 'overworld', position: [-39.5, 201 + EYE, 40.5], yaw: -Math.PI / 2, pitch: 0 },
        { id: 'above', name: 'Above', dimension: 'overworld', position: [-39.5, 230, 40.5], yaw: 0, pitch: -Math.PI / 2 + 0.001 },
      ],
    ],
  );
  await page.locator('[data-world]').first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await page.getByRole('tab', { name: 'Places' }).click();

  const cameraAt = async () => (await page.locator('.world-view-status span').first().innerText()).split(/\s+/).map((v) => Number(v.replace(',', '.')));
  const cameraWhen = async (test, timeout = 5000) => {
    const end = Date.now() + timeout;
    let at = await cameraAt();
    while (!test(at) && Date.now() < end) {
      await page.waitForTimeout(150);
      at = await cameraAt();
    }
    return at;
  };
  const notice = () => page.locator('.history-notice').innerText().catch(() => '');
  const go = async (name) => {
    await page.getByRole('button', { name: `Go to ${name}` }).click();
    await page.locator('.world-view-canvas').focus();
  };
  const key = async (k, expectY) => {
    const before = await cameraAt();
    await page.keyboard.press(k);
    return cameraWhen((c) => (expectY === null ? !near(c[1], before[1], 1e-9) : near(c[1], expectY)), expectY === null ? 1000 : 5000);
  };

  await go('Room');
  const start = await cameraWhen((c) => near(c[0], -39.5) && near(c[1], 201 + EYE));
  check('The camera starts in the lowest room', near(start[1], 201 + EYE), start.join(' '));
  const up1 = await key('e', 206 + EYE);
  check('E goes through the ceiling onto the floor above', near(up1[1], 206 + EYE) && near(up1[0], start[0]) && near(up1[2], start[2]), up1.join(' '));
  const up2 = await key('e', 211 + EYE);
  check('E again lands on the roof', near(up2[1], 211 + EYE), up2.join(' '));
  const up3 = await key('e', null);
  check('Above the roof E says there is no floor and stays', near(up3[1], up2[1]) && /no floor above/.test(await notice()), `${up3.join(' ')}: ${await notice()}`);
  const down1 = await key('q', 206 + EYE);
  check('Q goes below the roof onto the floor under it', near(down1[1], 206 + EYE), down1.join(' '));
  const down2 = await key('q', 201 + EYE);
  check('Q again lands in the lowest room', near(down2[1], 201 + EYE), down2.join(' '));
  const ground = await key('q', null);
  check('Below the house Q lands on the ground', ground[1] < 200 && Number.isFinite(ground[1]), ground.join(' '));

  await go('Room');
  await cameraWhen((c) => near(c[1], 201 + EYE));
  await page.keyboard.press('Shift+J');
  const beyond = await cameraWhen((c) => c[0] > -36);
  check('Shift+J goes through the wall to the first room beyond it', near(beyond[0], -34.5) && near(beyond[1], 201 + EYE) && near(beyond[2], 40.5), beyond.join(' '));
  await page.getByRole('button', { name: 'Through the wall' }).click();
  await page.waitForTimeout(800);
  const stay = await cameraAt();
  check('With no wall ahead the button says so and stays', near(stay[0], beyond[0]) && /no wall within 64 blocks/.test(await notice()), `${stay.join(' ')}: ${await notice()}`);

  await go('Above');
  await cameraWhen((c) => near(c[1], 230));
  const box = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.waitForFunction(() => /minecraft:stone at -?\d+ 210 /.test(document.querySelector('.world-view-hover')?.textContent ?? ''), null, { timeout: 5000 }).catch(() => {});
  const hovered = await page.locator('.world-view-hover').innerText().catch(() => '');
  await page.keyboard.press('j');
  const onto = await cameraWhen((c) => near(c[1], 211 + EYE));
  check('J lands on the block under the cursor', /at -?\d+ 210 /.test(hovered) && near(onto[1], 211 + EYE), `${hovered.replace(/\s+/g, ' ')} -> ${onto.join(' ')}`);
  await page.getByRole('button', { name: 'Down a floor' }).click();
  const viaButton = await cameraWhen((c) => near(c[1], 206 + EYE));
  check('The Down a floor button moves as Q does', near(viaButton[1], 206 + EYE), viaButton.join(' '));
  check('No console errors', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} finally {
  await harness.close();
  rmSync(copy, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}

const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length} of ${results.length} passed`);
process.exit(failed.length === 0 ? 0 : 1);
