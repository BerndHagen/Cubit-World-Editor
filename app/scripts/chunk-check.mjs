// Chunk data in the built app, on a copy of the corpus's 1.21.11 world and
// its village chunk -10, -13 (34 oak planks in section 5, a bell, an iron golem and a cat).
//
// The page opens on the camera's chunk and goes to -10, -13 by its X and Z
// fields. Tags: the blocks part's tags are told in plain words
// (InhabitedTime, "Time players spent here"), its place and sections are
// Fixed with no way to change them, and a section's packed blocks lead to
// Blocks by section. InhabitedTime is set to 72000L; the first mob under
// Mobs and items, an iron golem, is given Glowing 1b. Blocks by section: the 34 oak
// planks of y 80 to 95 become spruce planks, chosen in the palette. Three
// changes wait; Apply makes them one step, and the chunk reads back with
// them. The map draws the land, a click goes to the chunk beside, an arrow
// key back; with a change waiting, going elsewhere asks first. Show in view
// leaves the page and the page opens again on that chunk. Undo in the view
// takes the step back and Redo brings it; Save writes it. On disk, read by
// the command line: the time, the glowing golem, spruce planks and no
// oak planks in section 5, and every chunk writing back byte for byte.
//
//   node scripts/chunk-check.mjs [output folder]
//
// Needs the corpus's 1.21.11 world and `cargo build --release -p cubit-cli`.
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize, stepDone } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-chunk-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
  stepDone(name);
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-chunk-saves-'));
const world = path.join(saves, 'World 1.21.11');
cpSync(path.join(corpus, 'worlds', '1.21.11'), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
const [CX, CZ] = [-10, -13];

const harness = await launchApp({ saves, stallSeconds: 240 });
const cli = (...args) => spawnSync(cubit, args, { encoding: 'utf8', env: { ...process.env, CUBIT_STAGES: harness.stages, CUBIT_BACKUPS: harness.backups } });
const { page, consoleErrors } = harness;
const shot = (name) => page.screenshot({ path: path.join(out, `${name}.png`) });
const chunkPage = page.locator('.chunk-data');
const title = () => chunkPage.locator('.chunk-data-title').innerText().catch(() => '');
const titled = (x, z, timeout = 20000) => page.waitForFunction((t) => document.querySelector('.chunk-data .chunk-data-title')?.textContent === t, `Chunk ${x}, ${z}`, { timeout }).then(() => true, () => false);
const badge = (re, timeout = 120000) => page.waitForFunction((src) => new RegExp(src).test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), re.source, { timeout }).then(() => true, () => false);
/** A row of the tags table by its tag's name. */
const tagRow = (name) => chunkPage.locator('.raw-table .raw-row').filter({ has: page.locator('td.raw-name', { hasText: new RegExp(`^${name}$`) }) });
const treeItem = (label) => chunkPage.locator('.raw-tree-item', { hasText: label }).first();
const goTo = async (x, z) => {
  for (const [name, v] of [['Chunk X', x], ['Chunk Z', z]]) {
    const f = chunkPage.getByRole('textbox', { name, exact: true });
    await f.fill(String(v));
    await f.press('Enter');
  }
};
/** The tag's value cell, once its table shows it. */
const valueOf = async (name) => {
  await tagRow(name).first().waitFor({ timeout: 20000 }).catch(() => {});
  return (await tagRow(name).first().locator('.raw-value').first().innerText().catch(() => '')).trim();
};
const setTag = async (name, value) => {
  await tagRow(name).first().dblclick();
  const input = chunkPage.getByRole('textbox', { name: `${name}: value in the game's notation` });
  await input.fill(value);
  await input.press('Enter');
  await input.waitFor({ state: 'detached', timeout: 10000 }).catch(() => {});
};

try {
  await resize(page, 1600, 900);
  await page.locator(`[data-world="${world.replace(/\\/g, '\\\\')}"]`).first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  check('The world opens in the view', true);

  await page.getByRole('button', { name: /^Chunk data/ }).click();
  await chunkPage.locator('.raw-tree-item.file').first().waitFor({ timeout: 30000 });
  const first = await title();
  check("The page opens on the camera's chunk", /^Chunk -?\d+, -?\d+$/.test(first) && first !== `Chunk ${CX}, ${CZ}`, first);
  await goTo(CX, CZ);
  check('Its X and Z fields go to the village chunk', await titled(CX, CZ));
  await page.waitForFunction(() => /InhabitedTime/.test(document.querySelector('.chunk-data .raw-table')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
  const parts = (await chunkPage.locator('.raw-tree-item.file').allInnerTexts()).map((t) => t.replace(/\s+/g, ' ').trim());
  check('Its three parts are listed, with their sizes', parts.length === 3 && /^Blocks and land [\d.]+ KB$/.test(parts[0]) && /^Mobs and items/.test(parts[1]) && /^Points of interest/.test(parts[2]), parts.join(' / '));
  const version = await chunkPage.locator('.world-data-toolbar .badge').first().innerText().catch(() => '');
  check('Its version is named', version === '1.21.11', version);
  const inhabited = tagRow('InhabitedTime').first();
  check('A tag is told in plain words', (await inhabited.locator('td.raw-known').innerText()) === 'Time players spent here');
  const xPos = tagRow('xPos').first();
  check('Its place is Fixed, with nothing to change it by', (await xPos.locator('td.raw-actions').innerText()) === 'Fixed' && (await xPos.locator('button').count()) === 0);
  await xPos.dblclick();
  check('A Fixed value does not open for typing', (await chunkPage.getByRole('textbox', { name: "xPos: value in the game's notation" }).count()) === 0);
  await tagRow('sections').first().dblclick();
  await chunkPage.locator('.raw-table td.raw-name', { hasText: /^0$/ }).first().waitFor({ timeout: 10000 });
  const sectionLabel = await chunkPage.locator('.raw-table .raw-row').first().locator('td.raw-known').innerText();
  check('A section is told by its heights', sectionLabel === 'Blocks y -64 to -49', sectionLabel);
  await chunkPage.locator('.raw-table .raw-row').nth(9).dblclick();
  const packed = tagRow('block_states').first();
  await packed.waitFor({ timeout: 10000 });
  check('Packed blocks lead to Blocks by section', (await packed.locator('td.raw-actions').innerText()) === 'Blocks by section');
  await packed.dblclick();
  await tagRow('palette').first().waitFor({ timeout: 10000 });
  const addInside = chunkPage.getByRole('button', { name: 'Add a tag' });
  check('Nothing is added inside packed blocks, and their tags change on the other view', (await addInside.isDisabled()) && (await tagRow('palette').first().locator('td.raw-actions').innerText()) === 'Blocks by section');
  await shot('tags-packed');

  await chunkPage.locator('.raw-path .link-button').first().click();
  const wasInhabited = await valueOf('InhabitedTime');
  await setTag('InhabitedTime', '72000L');
  check('InhabitedTime is set, its old value beside it', (await valueOf('InhabitedTime')) === '72000L' && /was 0L/.test(await tagRow('InhabitedTime').first().innerText()), `${wasInhabited} -> ${await valueOf('InhabitedTime')}`);

  await treeItem('Mobs and items').click();
  await tagRow('Entities').first().dblclick();
  // The first mob, told by its kind.
  const mob = chunkPage.locator('.raw-table .raw-row').first();
  await mob.waitFor({ timeout: 10000 });
  const mobKind = (await mob.locator('td.raw-known').innerText()).trim();
  await mob.dblclick();
  await chunkPage.getByRole('button', { name: 'Add a tag' }).click();
  await chunkPage.getByRole('textbox', { name: "New tag's name" }).fill('Glowing');
  await chunkPage.getByRole('textbox', { name: "New tag's value in the game's notation" }).fill('1b');
  await chunkPage.locator('.raw-add').getByRole('button', { name: 'Add' }).click();
  check('The first mob is told by its kind and given Glowing', mobKind === 'Iron Golem' && (await tagRow('Glowing').count()) === 1, mobKind);
  await shot('tags-changed');

  await chunkPage.getByRole('tab', { name: 'Blocks by section' }).click();
  await chunkPage.locator('.chunk-section-list [role="option"]', { hasText: 'y 80 to 95' }).click();
  const planks = chunkPage.locator('.chunk-kinds .raw-row', { hasText: 'Oak Planks' }).first();
  await planks.waitFor({ timeout: 10000 });
  const plankCount = (await planks.locator('.chunk-count').first().innerText()).trim();
  check('Section 5 holds 34 oak planks, counted', plankCount === '34', plankCount);
  await planks.getByRole('button', { name: 'Replace' }).click();
  await chunkPage.locator('.chunk-replace').getByRole('textbox', { name: 'Search blocks' }).fill('spruce planks');
  await chunkPage.locator('.chunk-replace .palette-cell[title="spruce_planks"]').click();
  const typed = await chunkPage.getByRole('textbox', { name: 'The block state to put there' }).inputValue();
  check('The palette chooses spruce planks', typed === 'minecraft:spruce_planks', typed);
  await shot('replace');
  await chunkPage.locator('.chunk-replace-head').getByRole('button', { name: 'Replace' }).click();
  const spruce = chunkPage.locator('.chunk-kinds .raw-row', { hasText: 'Spruce Planks' }).first();
  await spruce.waitFor({ timeout: 10000 });
  check('They wait as spruce planks, the oak named beside them', /was Oak Planks/.test(await spruce.innerText()) && (await chunkPage.locator('.chunk-kinds .raw-row', { hasText: 'Oak Planks' }).filter({ hasNotText: 'was' }).count()) === 0);
  const waiting = await chunkPage.locator('.world-data-changes .world-data-list li').count();
  check('Three changes wait', waiting === 3 && /3 changes waiting/.test(await chunkPage.locator('.world-data-toolbar').innerText()), String(waiting));
  await shot('sections-waiting');

  await chunkPage.getByRole('button', { name: 'Apply' }).click();
  check('Apply makes one step of the history', await badge(/^1 unsaved change$/));
  await page.waitForFunction(() => /Applied as one step/.test(document.querySelector('.chunk-data .world-data-saved')?.textContent ?? ''), null, { timeout: 30000 }).catch(() => {});
  await page.waitForFunction(() => !/was Oak Planks/.test(document.querySelector('.chunk-data .chunk-kinds')?.textContent ?? '') && /Spruce Planks/.test(document.querySelector('.chunk-data .chunk-kinds')?.textContent ?? ''), null, { timeout: 30000 }).catch(() => {});
  const after = (await chunkPage.locator('.chunk-kinds').innerText()).replace(/\s+/g, ' ');
  check('The chunk reads back with spruce planks and nothing waits', /Spruce Planks/.test(after) && !/Oak Planks/.test(after) && (await chunkPage.locator('.world-data-changes .world-data-list li').count()) === 0, after.slice(0, 160));
  await chunkPage.getByRole('tab', { name: 'Tags' }).click();
  await treeItem('Blocks and land').click();
  await chunkPage.locator('.raw-path .link-button').first().click();
  check('InhabitedTime reads back as 72000L', (await valueOf('InhabitedTime')) === '72000L');
  await shot('applied');

  const map = chunkPage.locator('.chunk-map');
  await page.waitForTimeout(500);
  const drawn = await map.evaluate((c) => {
    const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
    let n = 0;
    for (let i = 3; i < d.length; i += 4) if (d[i] > 0) n++;
    return n / (d.length / 4);
  });
  check('The map draws the land', drawn > 0.5, `${(drawn * 100).toFixed(0)} % drawn`);
  const box = await map.boundingBox();
  const cell = box.width / 11;
  await page.mouse.click(box.x + cell * 6.5, box.y + cell * 5.5);
  check('A click on the map goes to the chunk beside', await titled(CX + 1, CZ));
  await map.focus();
  await page.keyboard.press('ArrowLeft');
  check('An arrow key goes back', await titled(CX, CZ));
  await valueOf('InhabitedTime');
  // There and back before the chunk beside is read: the chunk shown is read again
  // while a value is typed, which must stay as typed.
  let kept = 0;
  for (let i = 0; i < 6; i++) {
    await map.focus();
    await page.keyboard.press('ArrowRight');
    await page.keyboard.press('ArrowLeft');
    await tagRow('InhabitedTime').first().dblclick();
    const typing = chunkPage.getByRole('textbox', { name: "InhabitedTime: value in the game's notation" });
    await typing.fill('123L', { timeout: 3000 }).catch(() => {});
    await page.waitForTimeout(700);
    if ((await typing.count()) === 1 && (await typing.inputValue()) === '123L') kept++;
    if (await typing.count()) await typing.press('Escape');
  }
  check('A value being typed stays when the chunk is read again', kept === 6, `${kept} of 6`);
  await setTag('InhabitedTime', '5L');
  await map.focus();
  await page.keyboard.press('ArrowRight');
  const asked = await page.getByRole('alertdialog').waitFor({ timeout: 5000 }).then(() => true, () => false);
  await shot('confirm');
  await page.getByRole('alertdialog').getByRole('button', { name: 'Cancel' }).click().catch(() => {});
  check('With a change waiting, going elsewhere asks first, and Cancel stays', asked && (await title()) === `Chunk ${CX}, ${CZ}` && /1 change waiting/.test(await chunkPage.locator('.world-data-toolbar').innerText()));
  await chunkPage.locator('.world-data-toolbar').getByRole('button', { name: 'Discard' }).click();

  await resize(page, 1280, 720);
  await chunkPage.getByRole('tab', { name: 'Blocks by section' }).click();
  await shot('sections-1280');
  await chunkPage.getByRole('tab', { name: 'Tags' }).click();
  await shot('tags-1280');
  await resize(page, 1600, 900);

  await chunkPage.getByRole('button', { name: 'Show in view' }).click();
  const leftPage = await page.waitForFunction(() => document.querySelector('.chunk-data')?.closest('[hidden]') !== null, null, { timeout: 10000 }).then(() => true, () => false);
  await page.waitForTimeout(1500);
  await shot('shown-in-view');
  await page.getByRole('button', { name: /^Chunk data/ }).click();
  check('Show in view leaves the page, which opens again on that chunk', leftPage && (await titled(CX, CZ)));
  await chunkPage.locator('.world-data-toolbar').getByRole('button', { name: 'World' }).click();

  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+z');
  const undone = await badge(/No unsaved changes/, 30000);
  await page.getByRole('button', { name: /^Chunk data/ }).click();
  await goTo(CX, CZ);
  await titled(CX, CZ);
  await page.waitForFunction(() => /InhabitedTime/.test(document.querySelector('.chunk-data .raw-table')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
  await page.waitForFunction(() => /\b0L\b/.test([...document.querySelectorAll('.chunk-data .raw-row')].find((r) => r.querySelector('.raw-name')?.textContent === 'InhabitedTime')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
  check('Undo in the view takes the step back, and the page shows it', undone && (await valueOf('InhabitedTime')) === '0L', await valueOf('InhabitedTime'));
  await chunkPage.locator('.world-data-toolbar').getByRole('button', { name: 'World' }).click();
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+y');
  check('Redo brings it again', await badge(/^1 unsaved change$/, 30000));
  await page.keyboard.press('Control+s');
  check('The world is saved', await badge(/No unsaved changes/, 180000));
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await shot('chunk-error').catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
await harness.close();

const shown = cli('chunk', world, String(CX), String(CZ)).stdout.split(/\r?\n/);
const line = (re) => shown.find((l) => re.test(l)) ?? '';
check('On disk: InhabitedTime is 72000', /\t72000L/.test(line(/^blocks\/InhabitedTime\t/)), line(/^blocks\/InhabitedTime\t/));
check('On disk: the iron golem glows', shown.some((l) => /^entities\/Entities\/\d+\/Glowing\tByte\t1b/.test(l)));
const section5 = shown.filter((l) => /^section 5\t/.test(l));
check('On disk: section 5 has spruce planks and no oak planks', section5.some((l) => /\tminecraft:spruce_planks$/.test(l)) && !section5.some((l) => /oak_planks/.test(l)), section5.filter((l) => /planks/.test(l)).join(' / '));
const verified = cli('verify', world).stdout.trim().split(/\r?\n/).at(-1) ?? '';
check('The world reads and writes back byte for byte', /byte for byte/.test(verified), verified);
rmSync(saves, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
