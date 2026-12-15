// Copying entities from a Java world into a Bedrock world in the built app,
// and whom tamed animals are given to. The Java 26.3 server makes a wolf
// and a horse its owner tamed (saddled); the app copies them, opens the
// world the Bedrock game made, which has a host player, and pastes. The
// paste panel says the copy holds two tamed animals and offers the
// world's players, the host chosen; choosing nobody, it names the wolf as
// left wild (a horse stays tame without an owner); choosing the host
// again, nothing. Between the cells stands a chest with diamonds: the panel
// says one block keeps what it holds. The paste is applied and saved, and
// Cubit's command line reads from disk the wolf and the horse tamed, both
// the host's, and the chest in Bedrock's form with its diamonds. The Java
// copy is also saved as a Bedrock structure (Ctrl+Shift+S, .mcstructure),
// and the file holds the chest's diamonds and both animals as Bedrock's.
//
//   node scripts/convert-check.mjs [output folder]
//
// Needs the corpus (the Java 26.3 server and world, the Bedrock game's
// world) and `cargo build --release -p cubit-cli`.
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { prepare as prepareJava, runServer } from '../../tools/gate/lib.mjs';
import { launchApp, repoDir, resize, stepDone } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-convert-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
  stepDone(name);
};

// ----- A Java world with a tamed wolf and horse, each in a stone cell.
const J = prepareJava(out, 'convert-check-java', '26.3', 25661);
const P = 'PersistenceRequired:1b,Owner:[I;1,2,3,4]';
await runServer(J.dir, J.java, [
  'forceload add 96 96 112 112',
  'say LOADED',
  '',
  '',
  'fill 100 199 100 109 203 104 stone',
  'fill 101 200 101 103 202 103 air',
  'fill 106 200 101 108 202 103 air',
  `summon wolf 102.5 200 102.5 {CustomName:"CubitWolf",${P}}`,
  'setblock 104 200 102 chest{Items:[{Slot:4b,id:"minecraft:diamond",count:5}]}',
  `summon horse 107.5 200 102.5 {CustomName:"CubitHorse",Tame:1b,${P},equipment:{saddle:{id:"minecraft:saddle",count:1}}}`,
]);
const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-convert-'));
cpSync(J.world, path.join(saves, 'Java world'), { recursive: true });
rmSync(path.join(saves, 'Java world', 'session.lock'), { force: true });
const bedrockWorld = path.join(saves, 'Bedrock world');
cpSync(path.join(corpus, 'bedrock', 'worlds', 'game-1.26.70'), bedrockWorld, { recursive: true });
const host = /unique_id\t(-?\d+)/.exec(spawnSync(cubit, ['player', bedrockWorld, '~local_player'], { encoding: 'utf8' }).stdout)?.[1];

async function openWorld(page, name) {
  await page.waitForSelector('[data-world]', { timeout: 60000 });
  await page.locator(`[data-world$="${name}"]`).first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
}
async function typeFields(page, values) {
  // Twice: the box keeps From as its lower corner, so a From typed above the To swaps them.
  for (let pass = 0; pass < 2; pass++) {
    for (const [name, v] of values) {
      const field = page.getByRole('textbox', { name, exact: true });
      await field.fill(String(v));
      await field.press('Enter');
    }
  }
}
const panel = async (page) => (await page.locator('.edit-panel').innerText()).replace(/\s+/g, ' ');

const savedStructure = path.join(out, 'cells.mcstructure');
rmSync(savedStructure, { force: true });
const harness = await launchApp({ saves, stallSeconds: 240, env: { CUBIT_TEST_SAVE_FILE: savedStructure } });
try {
  const { page, consoleErrors } = harness;
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);

  // Copy the two cells from the Java world.
  await openWorld(page, 'Java world');
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('b');
  const canvas = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(canvas.x + canvas.width * 0.5, canvas.y + canvas.height * 0.5);
  await page.mouse.click(canvas.x + canvas.width * 0.55, canvas.y + canvas.height * 0.55);
  await page.getByRole('textbox', { name: 'From X', exact: true }).waitFor({ timeout: 10000 });
  await typeFields(page, [['From X', 100], ['From Y', 199], ['From Z', 100], ['To X', 109], ['To Y', 203], ['To Z', 104]]);
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+c');
  const copied = await page.waitForFunction(() => /Copied/.test(document.querySelector('.history-notice')?.textContent ?? ''), null, { timeout: 30000 }).then(() => true, () => false);
  check('The Java world\'s cells are copied with their entities', copied && /2 entit/.test(await page.locator('.history-notice').innerText()), await page.locator('.history-notice').innerText().catch(() => ''));

  // Saved as a Bedrock structure from the Java world.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Shift+S');
  await page.waitForFunction(() => /Saved cells\.mcstructure/.test(document.querySelector('.history-notice')?.textContent ?? ''), null, { timeout: 30000 }).catch(() => {});
  const savedNotice = await page.locator('.history-notice').innerText().catch(() => '');
  check('Ctrl+Shift+S saves the Java copy as a Bedrock structure', /Saved cells\.mcstructure \(Bedrock structure\)/.test(savedNotice), savedNotice);

  // Paste into the Bedrock game's world: in chunks the game generated (x -464 to -433, z -144 to -97), high up.
  await page.getByRole('button', { name: 'Library' }).first().click();
  await openWorld(page, 'Bedrock world');
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+v');
  await page.waitForFunction(() => /tamed animals belong to/.test(document.querySelector('.edit-panel')?.textContent ?? ''), null, { timeout: 30000 }).catch(() => {});
  // A click on a block places it; then the fields say where exactly.
  await page.keyboard.press('b');
  const view = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(view.x + view.width / 2, view.y + view.height * 0.7);
  await page.getByRole('textbox', { name: 'Paste X', exact: true }).waitFor({ timeout: 10000 });
  for (const [name, v] of [['Paste X', -460], ['Paste Y', 150], ['Paste Z', -140]]) {
    const field = page.getByRole('textbox', { name, exact: true });
    await field.fill(String(v));
    await field.press('Enter');
  }
  const owner = page.getByRole('combobox', { name: /tamed animals belong to/ });
  const options = await owner.locator('option').allInnerTexts();
  check(
    'The paste panel says two tamed animals, and offers the host, chosen, and nobody',
    /2 tamed animals belong to/.test(await panel(page)) && (await owner.inputValue()) === '~local_player' && options.join('|') === 'Host player|Nobody: wolves, cats and parrots stay wild',
    `${await owner.inputValue()}; ${options.join(' | ')}`,
  );
  check('The paste panel says the chest keeps what it holds', /1 block keeps what it holds in Bedrock's form/.test(await panel(page)), (await panel(page)).slice(0, 400));
  check('Given to the host, nothing of them is left out', !/owner/.test(await panel(page)), (await panel(page)).slice(0, 400));
  await owner.selectOption('');
  await page.waitForFunction(() => /no player chosen/.test(document.querySelector('.edit-panel')?.textContent ?? ''), null, { timeout: 10000 }).catch(() => {});
  const nobody = await panel(page);
  check('Given to nobody, the wolf is named as left wild and the horse as tame without an owner', /minecraft:wolf owner \(no player chosen; left wild\)/.test(nobody) && /minecraft:horse owner \(no player chosen; tame without one\)/.test(nobody), nobody.slice(nobody.indexOf('leaves out'), nobody.indexOf('leaves out') + 300));
  await owner.selectOption('~local_player');
  await page.waitForFunction(() => !/no player chosen/.test(document.querySelector('.edit-panel')?.textContent ?? ''), null, { timeout: 10000 }).catch(() => {});
  check('Chosen again, the host has them', !/no player chosen/.test(await panel(page)));
  await page.locator('.edit-panel').screenshot({ path: path.join(out, 'convert-panel.png') });

  // Apply and save.
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  const saved = await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 120000 }).then(() => true, () => false);
  check('The paste is saved into the Bedrock world', saved, await page.locator('.history-notice').innerText().catch(() => ''));
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  // The window as it was, before it closes.
  await harness.page.screenshot({ path: path.join(out, 'convert-error.png') }).catch(() => {});
  throw error;
} finally {
  await harness.close();
}

// ----- From disk.
const lines = spawnSync(cubit, ['entities', bedrockWorld, 'all', 'records'], { encoding: 'utf8', maxBuffer: 1 << 28 }).stdout.split(/\r?\n/);
const record = (name) => {
  const i = lines.findIndex((l) => l.endsWith(`\t${name}`));
  return i >= 0 ? (lines[i + 1] ?? '') : '';
};
const owned = ['CubitWolf', 'CubitHorse'].map((n) => [/IsTamed: 1b/.test(record(n)), /OwnerNew: (-?\d+)L/.exec(record(n))?.[1]]);
check(`On disk: the wolf and the horse tamed, both the host's (${host})`, !!host && owned.every(([t, o]) => t && o === host), JSON.stringify(owned));
check('On disk: the horse saddled', /Saddled: 1b/.test(record('CubitHorse')) && /Name: "minecraft:saddle", Slot: 0b/.test(record('CubitHorse')));
// The box's lowest corner (100 199 100) pasted at -460 150 -140: the chest at -456 151 -138.
const chest = spawnSync(cubit, ['block-entities', bedrockWorld], { encoding: 'utf8', maxBuffer: 1 << 28 }).stdout.split(/\r?\n/).find((l) => l.split('\t')[1] === '-456 151 -138') ?? '';
check('On disk: the chest in Bedrock\'s form with its diamonds in their slot', /id: "Chest"/.test(chest) && /\{Count: 5b, Damage: 0s, Name: "minecraft:diamond", Slot: 4b/.test(chest), chest.slice(0, 300));
const fileInfo = spawnSync(cubit, ['structure', savedStructure], { encoding: 'utf8' }).stdout;
check('The saved .mcstructure holds the cells with the chest and both animals', /Size\s+10 x 5 x 5/.test(fileInfo) && /Block data\s+1/.test(fileInfo) && /Entities\s+2/.test(fileInfo), fileInfo.replace(/\s+/g, ' '));
rmSync(saves, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
