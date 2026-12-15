// Inspect in the built app: block entities and entities edited in place, on
// a copy of the corpus's 26.3 world (three dungeon chests with loot tables,
// two spawners, three pigs near the spawn), and in a Bedrock world (the
// corpus's game-1.26.70, which the Bedrock game made).
//
// Java: I chooses Inspect and Shift+I the ruler. A box over the spawn area
// is selected; the Objects tab lists its 5 block entities and 3 entities.
// The chest at 18 -1 48, picked from the list, is named "Armory" and given
// 12 ender pearls in slot 4 through the item picker; applied, it is one step
// and reads back with them (the step named for the chest as it leaves it: Armory). Go takes the camera to a pig; a click in the
// middle of the view with Inspect picks that pig by its box, not the ground
// behind it; it is named "Porky". Removing the box's entities with the
// defaults counts 2 pigs (the named one spared) and removes them. Saved;
// the command line, reading the world, finds the chest named, Porky alone
// of the pigs, and every chunk writing back byte for byte.
//
// Bedrock: the list names the objects by their kinds (cows, chest
// minecarts, spawners), never Cubit's wrapper. A mineshaft's chest minecart
// shows its 27 slots and loot table, and is given 12 ender pearls in slot 4
// through the item picker, from Bedrock's own items; a cow, its record
// under Raw data as the game stores it, is named "Daisy". Removing with the
// defaults counts 3 cows and the spider (Daisy spared) and removes them.
// Saved; the command line finds the pearls in the minecart's record, Daisy
// alone of the cows, no spider, and every record writing back byte for
// byte.
//
//   node scripts/objects-check.mjs [output folder]
//
// Needs the corpus's 26.3 and Bedrock game-1.26.70 worlds and
// `cargo build --release -p cubit-cli`.
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, repoDir, resize } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-objects-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-objects-saves-'));
const world = path.join(saves, 'World 26.3');
cpSync(path.join(corpus, 'worlds', '26.3'), world, { recursive: true });
rmSync(path.join(world, 'session.lock'), { force: true });
const bedrockWorld = path.join(saves, 'Bedrock world');
cpSync(path.join(corpus, 'bedrock', 'worlds', 'game-1.26.70'), bedrockWorld, { recursive: true });

const BOX = { from: [-64, -64, -64], to: [64, 120, 64] };
const BEDROCK_BOX = { from: [-500, -64, -200], to: [-400, 120, -60] };
/** A mineshaft's chest minecart of the Bedrock world, as the Objects tab places it. */
const CART = '-465.5 -13.9 -92.0';
/** The Java world's dungeon spawner of zombies, and a Bedrock one of the game's world. */
const SPAWNER = '20 -1 50';
const BEDROCK_SPAWNER = '-476 -15 -81';
const CHEST = '18 -1 48';

const harness = await launchApp({ saves });
const cli = (...args) => spawnSync(cubit, args, { encoding: 'utf8', env: { ...process.env, CUBIT_STAGES: harness.stages, CUBIT_BACKUPS: harness.backups } });
const listed = (w, box) => cli('stage', w, 'objects', ...box.from.map(String), ...box.to.map(String)).stdout.trim().split(/\r?\n/).map((l) => l.split('\t'));

const { page, consoleErrors } = harness;
const text = async (selector) => (await page.locator(selector).first().innerText().catch(() => '')).replace(/\s+/g, ' ');
const pressed = () => page.locator('.world-view-tools [aria-pressed="true"]').first().getAttribute('aria-label');
const badge = (re, timeout = 120000) => page.waitForFunction((src) => new RegExp(src).test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), re.source, { timeout }).then(() => true, () => false);
const title = () => page.locator('.object-panel .edit-title').innerText().catch(() => '');
/** Whether a slot draws its item's picture (not the name it shows until the picture comes), within 60 s. */
const drawn = (slot) => page.getByRole('button', { name: new RegExp(`^${slot}: `) }).locator('.block-icon:not(.empty)').waitFor({ timeout: 60000 }).then(() => true, () => false);

const openWorld = async (folder) => {
  await page.locator(`[data-world="${folder.replace(/\\/g, '\\\\')}"]`).first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
};
const selectBox = async ({ from, to }) => {
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('b');
  const view = await page.locator('.world-view-canvas').boundingBox();
  // Low in the view, on the ground: a world may open looking at the horizon.
  await page.mouse.click(view.x + view.width * 0.5, view.y + view.height * 0.8);
  await page.mouse.click(view.x + view.width * 0.55, view.y + view.height * 0.85);
  await page.getByRole('textbox', { name: 'From X', exact: true }).waitFor({ timeout: 10000 });
  // Twice: a corner moved past the other swaps them.
  for (let pass = 0; pass < 2; pass++) {
    for (const [i, axis] of ['X', 'Y', 'Z'].entries()) {
      for (const [name, v] of [[`From ${axis}`, from[i]], [`To ${axis}`, to[i]]]) {
        const f = page.getByRole('textbox', { name, exact: true });
        await f.fill(String(v));
        await f.press('Enter');
      }
    }
  }
};
/** Makes the spawner at `where` (as the Objects tab places it) spawn skeletons, the next in 100 ticks, as change number `n`. */
const spawnerTo = async (where, n) => {
  await objectsTab(/in the selection/);
  await page.locator('.history-content [role="row"]', { hasText: where }).locator('.objects-pick').click();
  await page.waitForFunction(() => document.querySelector('.object-panel .edit-title')?.textContent === 'Mob Spawner', null, { timeout: 20000 }).catch(() => {});
  const mob = page.locator('.object-panel').getByRole('combobox', { name: 'Mob' });
  await page.waitForFunction(() => !document.querySelector('.object-panel select[aria-label="Mob"]')?.hasAttribute('disabled'), null, { timeout: 20000 }).catch(() => {});
  const was = await mob.inputValue();
  await mob.selectOption('minecraft:skeleton');
  const delay = page.getByRole('textbox', { name: 'Next spawn', exact: true });
  await delay.fill('100');
  await delay.press('Enter');
  await page.screenshot({ path: path.join(out, `spawner-${n}.png`) });
  await page.getByRole('button', { name: /^Apply/ }).click();
  const staged = await badge(new RegExp(`${n} unsaved changes`));
  await page.waitForFunction(() => (document.querySelector('.object-panel select[aria-label="Mob"]')?.value ?? '') === 'minecraft:skeleton', null, { timeout: 20000 }).catch(() => {});
  check(`The spawner at ${where} turns from ${was.replace('minecraft:', '')} to skeletons, the next in 100 ticks, read back`, staged && (await mob.inputValue()) === 'minecraft:skeleton' && (await delay.inputValue()) === '100', `${was} -> ${await mob.inputValue()}, ${await delay.inputValue()}`);
};
const objectsTab = async (re) => {
  await page.getByRole('tab', { name: 'Objects' }).click();
  const ok = await page.waitForFunction((src) => new RegExp(src).test(document.querySelector('.history-content [role="status"]')?.textContent ?? ''), re.source, { timeout: 60000 }).then(() => true, () => false);
  return { ok, status: await text('.history-content [role="status"]') };
};

try {
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await openWorld(world);

  // ----- The keys
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('i');
  const inspect = await pressed();
  const panel = await page.locator('aside[aria-label="Inspect"]').count();
  await page.keyboard.press('Shift+I');
  const ruler = await pressed();
  check('I chooses Inspect, with its inspector; Shift+I the ruler', inspect === 'Inspect' && panel === 1 && ruler === 'Ruler', `${inspect}, ${panel} panel, then ${ruler}`);

  // ----- The Objects tab lists the selection's objects
  await selectBox(BOX);
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('i');
  const listedJava = await objectsTab(/5 block entities and 3 entities in the selection/);
  const kinds = await page.locator('.history-content .objects-pick').allInnerTexts();
  check('The Objects tab lists the selection: 5 block entities and 3 pigs', listedJava.ok && kinds.filter((k) => k === 'Pig').length === 3 && kinds.filter((k) => k === 'Chest').length === 3, `${listedJava.status} | ${kinds.join(', ')}`);

  // ----- A chest, picked from the list
  await page.locator('.history-content [role="row"]', { hasText: CHEST }).locator('.objects-pick').click();
  await page.waitForFunction(() => /27 slots/.test(document.querySelector('.object-panel')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
  const chestPanel = await text('.object-panel');
  check('Picking the chest opens its editor: 27 slots, and the loot table said', (await title()) === 'Chest' && /27 slots, 0 used/.test(chestPanel) && /loot table chests\/simple_dungeon/.test(chestPanel), chestPanel.slice(0, 160));
  await page.getByRole('textbox', { name: 'Name of the chest', exact: true }).fill('Armory');
  await page.getByRole('button', { name: 'Slot 4: empty' }).dblclick();
  const picker = page.getByRole('dialog', { name: 'Put an item in Slot 4' });
  await picker.waitFor({ timeout: 20000 });
  await picker.getByRole('textbox', { name: 'Find an item' }).fill('ender pearl');
  await picker.locator('[data-item="minecraft:ender_pearl"]').click();
  const amount = picker.getByRole('textbox', { name: 'Count' });
  await amount.fill('12');
  await amount.press('Enter');
  await picker.getByRole('button', { name: 'Put in' }).click();
  const waiting = await page.getByRole('button', { name: /^Slot 4: Ender Pearl, 12$/ }).count();
  await page.screenshot({ path: path.join(out, '1-chest.png') });
  await page.getByRole('button', { name: /^Apply/ }).click();
  const one = await badge(/1 unsaved change/);
  await page.waitForFunction(() => /27 slots, 1 used/.test(document.querySelector('.object-panel')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
  await page.getByRole('tab', { name: 'History' }).click();
  const step = await text('.history-content');
  const readBack = await page.getByRole('button', { name: /^Slot 4: Ender Pearl, 12$/ }).count();
  const named = await page.getByRole('textbox', { name: 'Name of the chest', exact: true }).inputValue();
  check('The pearls in slot 4 are drawn as the game draws them', await drawn('Slot 4'));
  check('Applied, the chest is one step, read back named with 12 ender pearls in slot 4', waiting === 1 && one && /Edit chest Armory at 18 -1 48/.test(step) && readBack === 1 && named === 'Armory', `${step.slice(0, 120)}; waiting ${waiting}, read back ${readBack}, named ${named}`);

  // ----- A pig, picked in the view by its box
  await objectsTab(/in the selection/);
  await page.locator('.history-content [role="row"]', { hasText: 'Pig' }).first().getByRole('button', { name: /^Go to Pig/ }).click();
  // The camera moved: the outlines are read again around it.
  await page.waitForTimeout(3000);
  await page.screenshot({ path: path.join(out, '2-pig-outlined.png') });
  const view = await page.locator('.world-view-canvas').boundingBox();
  await page.mouse.click(view.x + view.width / 2, view.y + view.height / 2);
  await page.waitForFunction(() => document.querySelector('.object-panel .edit-title')?.textContent === 'Pig', null, { timeout: 20000 }).catch(() => {});
  const pig = await title();
  const where = await text('.object-panel .object-where');
  check('A click in the view on the pig picks it by its box', pig === 'Pig' && /^pig /.test(where), `${pig}: ${where}`);
  await page.getByRole('textbox', { name: 'Name of the pig', exact: true }).fill('Porky');
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  const two = await badge(/2 unsaved changes/);
  await page.waitForFunction(() => /Pig "Porky"/.test(document.querySelector('.object-panel .edit-title')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
  check('Ctrl+Enter applies the name, read back in the title', two && (await title()) === 'Pig "Porky"', await title());

  // Its health and what it wears, as one more step.
  const healthField = page.getByRole('textbox', { name: 'Health', exact: true });
  const pigHealth = await healthField.inputValue();
  await healthField.fill('5');
  await healthField.press('Enter');
  await page.getByRole('button', { name: 'Head: empty' }).dblclick();
  const headPicker = page.getByRole('dialog', { name: 'Put an item in Head' });
  await headPicker.waitFor({ timeout: 20000 });
  await headPicker.getByRole('textbox', { name: 'Find an item' }).fill('diamond helmet');
  await headPicker.locator('[data-item="minecraft:diamond_helmet"]').click();
  await headPicker.getByRole('button', { name: 'Put in' }).click();
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  const geared = await badge(/3 unsaved changes/);
  await page.waitForFunction(() => /^Head: Diamond Helmet/.test(document.querySelector('.object-gear [aria-label^="Head:"]')?.getAttribute('aria-label') ?? ''), null, { timeout: 20000 }).catch(() => {});
  const head = await page.locator('.object-gear [aria-label^="Head:"]').getAttribute('aria-label');
  const slotsOffered = await page.locator('.object-gear .world-data-slot').evaluateAll((b) => b.map((x) => (x.getAttribute('aria-label') ?? '').split(':')[0]));
  check('The pig shows its health of 10 and six slots it wears and holds; 5 health and a diamond helmet apply as one step and read back', pigHealth === '10' && JSON.stringify(slotsOffered) === JSON.stringify(['Head', 'Chest', 'Legs', 'Feet', 'Main hand', 'Off hand']) && geared && head === 'Head: Diamond Helmet' && (await healthField.inputValue()) === '5', `${pigHealth}; ${slotsOffered.join(', ')}; ${head}; ${await healthField.inputValue()}`);
  await drawn('Head');
  await page.screenshot({ path: path.join(out, '3-pig.png') });

  // ----- Removing with the defaults spares the named one
  await page.locator('.object-panel').getByRole('button', { name: 'Close' }).click();
  const defaults = await page.locator('.object-panel input[type="checkbox"]').evaluateAll((c) => c.map((x) => x.checked));
  check('Remove entities starts at the defaults: mobs, sparing named ones, pets, villagers', JSON.stringify(defaults) === JSON.stringify([true, false, false, true, true, true]), JSON.stringify(defaults));
  await page.getByRole('button', { name: 'Count', exact: true }).click();
  await page.locator('.object-panel [aria-label="Would remove"]').waitFor({ timeout: 30000 }).catch(() => {});
  const counts = await text('.object-panel [aria-label="Would remove"]');
  const remove = page.locator('.object-panel').getByRole('button', { name: /^Remove/ });
  check('Counting finds 2 pigs, the named one spared', counts === 'Pig 2' && (await remove.innerText()) === 'Remove 2', `${counts}; ${await remove.innerText()}`);
  await page.screenshot({ path: path.join(out, '4-remove.png') });
  await remove.click();
  const four = await badge(/4 unsaved changes/);
  await page.getByRole('tab', { name: 'History' }).click();
  check('Removing is one step, named for what it removes; the pig\'s naming step names it Porky', four && /Remove 2 entities/.test(await text('.history-content')) && /2 Edit pig Porky at -34\.8 78 -57\.3/.test(await text('.history-content')), await text('.history-content'));

  // ----- The dungeon's spawner: skeletons, sooner.
  await spawnerTo(SPAWNER, 5);

  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+s');
  check('Saved', await badge(/No unsaved changes/, 180000));
  const after = await objectsTab(/5 block entities and 1 entity in the selection/);
  check('The Objects tab, read again, holds Porky alone of the pigs', after.ok && /Porky/.test(await text('.history-content')), after.status);
  await page.locator('.history-content [role="row"]', { hasText: 'Porky' }).locator('.objects-pick').click();
  await page.waitForFunction(() => /Pig "Porky"/.test(document.querySelector('.object-panel .edit-title')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
  check('Read from the saved world, Porky has 5 health and the diamond helmet', (await page.getByRole('textbox', { name: 'Health', exact: true }).inputValue()) === '5' && (await page.locator('.object-gear [aria-label^="Head:"]').getAttribute('aria-label')) === 'Head: Diamond Helmet');

  // ----- Bedrock
  await page.getByRole('button', { name: 'Library' }).first().click();
  await openWorld(bedrockWorld);
  await selectBox(BEDROCK_BOX);
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('i');
  const listedBedrock = await objectsTab(/block entities and 10 entities in the selection/);
  const bedrockKinds = await page.locator('.history-content .objects-pick').allInnerTexts();
  const ids = await page.locator('.history-content .objects-pick').evaluateAll((b) => b.map((x) => x.getAttribute('title') ?? ''));
  check('Bedrock objects are listed by their kinds, never as Cubit\'s wrapper', listedBedrock.ok && bedrockKinds.includes('Cow') && ids.includes('minecraft:chest_minecart') && ids.includes('minecraft:mob_spawner') && !ids.some((i) => i.startsWith('cubit:')), `${listedBedrock.status} | ${[...new Set(ids)].join(', ')}`);

  await page.locator('.history-content [role="row"]', { hasText: CART }).locator('.objects-pick').click();
  await page.waitForFunction(() => /27 slots/.test(document.querySelector('.object-panel')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
  const cartPanel = await text('.object-panel');
  check('The chest minecart shows its 27 slots and its loot table', (await title()) === 'Chest Minecart' && /27 slots, 0 used/.test(cartPanel) && /loot table chests\/abandoned_mineshaft/.test(cartPanel), cartPanel.slice(0, 200));
  await page.getByRole('button', { name: 'Slot 4: empty' }).dblclick();
  const bedrockPicker = page.getByRole('dialog', { name: 'Put an item in Slot 4' });
  await bedrockPicker.waitFor({ timeout: 20000 });
  await bedrockPicker.getByRole('textbox', { name: 'Find an item' }).fill('ender pearl');
  await bedrockPicker.locator('[data-item="minecraft:ender_pearl"]').click();
  const bedrockAmount = bedrockPicker.getByRole('textbox', { name: 'Count' });
  await bedrockAmount.fill('12');
  await bedrockAmount.press('Enter');
  await bedrockPicker.getByRole('button', { name: 'Put in' }).click();
  await page.getByRole('button', { name: /^Apply/ }).click();
  const cartStaged = await badge(/1 unsaved change/);
  await page.waitForFunction(() => /27 slots, 1 used/.test(document.querySelector('.object-panel')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
  check('Applied, the minecart reads back with 12 ender pearls in slot 4', cartStaged && (await page.getByRole('button', { name: /^Slot 4: Ender Pearl, 12$/ }).count()) === 1, await text('.object-panel .object-slots'));
  check('In Bedrock too, the pearls are drawn with the Java game\'s picture', await drawn('Slot 4'));
  await page.screenshot({ path: path.join(out, '5-bedrock-minecart.png') });

  await objectsTab(/in the selection/);
  await page.locator('.history-content [role="row"]', { hasText: 'Cow' }).first().locator('.objects-pick').click();
  await page.waitForFunction(() => document.querySelector('.object-panel .edit-title')?.textContent === 'Cow', null, { timeout: 20000 }).catch(() => {});
  await page.locator('.object-panel').getByRole('radio', { name: 'Raw data' }).click();
  const rawTree = await text('.object-panel [aria-label="Tags"]');
  await page.locator('.object-panel').getByRole('radio', { name: 'Edit' }).click();
  await page.getByRole('textbox', { name: 'Name of the cow', exact: true }).fill('Daisy');
  const cowHealth = page.getByRole('textbox', { name: 'Health', exact: true });
  const cowWas = await cowHealth.inputValue();
  await cowHealth.fill('5');
  await cowHealth.press('Enter');
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+Enter');
  const cowStaged = await badge(/2 unsaved changes/);
  await page.waitForFunction(() => /Cow "Daisy"/.test(document.querySelector('.object-panel .edit-title')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
  check('A cow, its record under Raw data as the game stores it, is named Daisy and given 5 of its 10 health', /identifier/.test(rawTree) && /minecraft:cow/.test(rawTree) && cowWas === '10' && cowStaged && (await title()) === 'Cow "Daisy"' && (await cowHealth.inputValue()) === '5', `${rawTree.slice(0, 80)}; ${await title()}; ${cowWas} -> ${await cowHealth.inputValue()}`);

  await page.locator('.object-panel').getByRole('button', { name: 'Close' }).click();
  await page.getByRole('button', { name: 'Count', exact: true }).click();
  await page.locator('.object-panel [aria-label="Would remove"]').waitFor({ timeout: 30000 }).catch(() => {});
  const bedrockCounts = await text('.object-panel [aria-label="Would remove"]');
  const bedrockRemove = page.locator('.object-panel').getByRole('button', { name: /^Remove/ });
  check('Counting finds 3 cows and the spider, Daisy spared', bedrockCounts === 'Cow 3 Spider 1' && (await bedrockRemove.innerText()) === 'Remove 4', `${bedrockCounts}; ${await bedrockRemove.innerText()}`);
  await bedrockRemove.click();
  check('Removing is the third step', await badge(/3 unsaved changes/));
  await spawnerTo(BEDROCK_SPAWNER, 4);
  await page.locator('.world-view-canvas').focus();
  await page.keyboard.press('Control+s');
  check('The Bedrock world is saved', await badge(/No unsaved changes/, 180000));

  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await page.screenshot({ path: path.join(out, 'objects-error.png') }).catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
}
await harness.close();

const disk = listed(world, BOX);
const chest = disk.find((r) => r[0] === 'block' && r[1] === CHEST);
const pigs = disk.filter((r) => r[0] === 'entity' && r[3] === 'minecraft:pig');
// Block rows: block, x y z, kind, name, holds; entity rows: entity, UUID, x y z, kind, name.
check('On disk: the chest is named Armory', chest?.[2] === 'minecraft:chest' && chest?.[3] === 'Armory', chest?.join(' | '));
check('On disk: Porky alone of the pigs', pigs.length === 1 && pigs[0][4] === 'Porky', pigs.map((p) => p.join(' ')).join(' / '));
const spawner = disk.find((r) => r[0] === 'block' && r[1] === SPAWNER);
check('On disk: the dungeon spawner spawns skeletons', spawner?.[4] === 'spawns skeleton', spawner?.join(' | '));
const verified = cli('verify', world).stdout.trim().split(/\r?\n/).at(-1) ?? '';
check('The world reads and writes back byte for byte', /byte for byte/.test(verified), verified);
const actors = cli('entities', bedrockWorld, 'all', 'records').stdout.split(/\r?\n/);
const records = actors.filter((l) => l.startsWith('record\t'));
const bedrockCows = listed(bedrockWorld, BEDROCK_BOX).filter((r) => r[0] === 'entity' && r[3] === 'minecraft:cow');
check('On disk in Bedrock: the minecart holds the 12 pearls in slot 4', records.some((r) => /identifier: "minecraft:chest_minecart"/.test(r) && /\{Count: 12b, Damage: 0s, Name: "minecraft:ender_pearl", Slot: 4b, WasPickedUp: 0b\}/.test(r)), '');
const bedrockSpawner = cli('block-entities', bedrockWorld).stdout.split(/\r?\n/).find((l) => l.split('\t')[1] === BEDROCK_SPAWNER) ?? '';
check('On disk in Bedrock: the spawner spawns skeletons, the next in 100 ticks', /EntityIdentifier: "minecraft:skeleton"/.test(bedrockSpawner) && /Delay: 100s/.test(bedrockSpawner), bedrockSpawner.slice(0, 200));
const daisy = records.find((r) => /identifier: "minecraft:cow"/.test(r) && /CustomName: "Daisy"/.test(r)) ?? '';
check('On disk in Bedrock: Daisy has 5 health', /Current: 5\.0f, DefaultMax: 10\.0f, DefaultMin: 0\.0f, Name: "minecraft:health"/.test(daisy), (/\{[^{}]*minecraft:health[^{}]*\}/.exec(daisy) ?? [''])[0]);
check('On disk in Bedrock: Daisy alone of the cows, and no spider', bedrockCows.length === 1 && bedrockCows[0][4] === 'Daisy' && !records.some((r) => /identifier: "minecraft:spider"/.test(r)), bedrockCows.map((c) => c.join(' ')).join(' / '));
const bedrockVerified = cli('verify', bedrockWorld).stdout.trim().split(/\r?\n/).at(-1) ?? '';
check('The Bedrock world reads and writes back byte for byte', /byte for byte/.test(bedrockVerified), bedrockVerified);
rmSync(saves, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
