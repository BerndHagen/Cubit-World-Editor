// The Terrain mode in the built app, on a copy of the corpus's 1.21.11
// world: a box over open ground is selected, Shift+G opens Terrain with the
// brush's terrain actions (not splatter or heightmap, which need a stroke or
// a point); snow is previewed and applied to the whole selection, then thaw
// takes back exactly as many blocks; morph shows the brush's own numbers;
// raise shows no options (an action without options once fell through to
// Extinguish's text, in the brush too). Both steps are undone; nothing is
// saved.
//
//   node scripts/terrain-check.mjs [output folder]
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, resize } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-terrain-check'));
mkdirSync(out, { recursive: true });
const corpus = process.env.CUBIT_CORPUS ?? path.join(process.env.LOCALAPPDATA ?? os.homedir(), 'Cubit', 'corpus');

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-terrain-saves-'));
cpSync(path.join(corpus, 'worlds', '1.21.11'), path.join(saves, 'World 1.21.11'), { recursive: true });
rmSync(path.join(saves, 'World 1.21.11', 'session.lock'), { force: true });

const number = (text) => Number(String(text).replace(/[.,]/g, ''));
const harness = await launchApp({ saves });
try {
  const { page, consoleErrors } = harness;
  const canvas = page.locator('.world-view-canvas');
  const status = async () => (await page.locator('.edit-status').innerText().catch(() => '')).replace(/\s+/g, ' ');
  const panel = async () => (await page.locator('.edit-panel').innerText()).replace(/\s+/g, ' ');
  const preview = async () => {
    await page.getByRole('button', { name: 'Preview' }).click();
    await page.waitForFunction(() => /Would change/.test(document.querySelector('.edit-status')?.textContent ?? ''), null, { timeout: 60000 }).catch(() => {});
    return number(/Would change ([\d.,]+) blocks/.exec(await status())?.[1] ?? 'NaN');
  };
  const applied = async (n) => {
    await canvas.focus();
    await page.keyboard.press('Control+Enter');
    await page.waitForFunction((k) => document.querySelectorAll('.history-content [role="row"]:not(.history-header), .history-content tbody tr').length >= k || new RegExp(`${k} unsaved change`).test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), n, { timeout: 60000 }).catch(() => {});
    return (await page.locator('.history-content').innerText().catch(() => '')).replace(/\s+/g, ' ');
  };

  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.locator('[data-world]').first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });

  // A box over the plains around x -48 z -58, from below the ground to the sky.
  await canvas.focus();
  await page.keyboard.press('b');
  const view = await canvas.boundingBox();
  await page.mouse.click(view.x + view.width * 0.5, view.y + view.height * 0.5);
  await page.mouse.click(view.x + view.width * 0.55, view.y + view.height * 0.55);
  await page.getByRole('textbox', { name: 'From X', exact: true }).waitFor({ timeout: 10000 });
  for (let pass = 0; pass < 2; pass++) {
    for (const [name, v] of [['From X', -60], ['From Y', 60], ['From Z', -70], ['To X', -40], ['To Y', 110], ['To Z', -50]]) {
      const f = page.getByRole('textbox', { name, exact: true });
      await f.fill(String(v));
      await f.press('Enter');
    }
  }

  await canvas.focus();
  await page.keyboard.press('Shift+G');
  const action = page.getByRole('combobox', { name: 'Terrain action' });
  await action.waitFor({ timeout: 10000 });
  const offered = await action.locator('option').evaluateAll((os) => os.map((o) => o.value));
  check('Shift+G opens Terrain with the actions a selection can take', offered.join(' ') === 'erode dilate morph raise lower gravity snow thaw green flora forest features' && (await action.inputValue()) === 'erode', offered.join(' '));

  await action.selectOption('snow');
  check('Snow shows its option', (await page.getByRole('checkbox', { name: /^Stack/ }).count()) === 1);
  const snow = await preview();
  check('Snow over the selection changes blocks', snow > 100, await status());
  const afterSnow = await applied(1);
  check('Applied as one step, named for the selection', /Snow, the selection/.test(afterSnow), afterSnow.slice(0, 160));

  await action.selectOption('thaw');
  const thaw = await preview();
  check('Thaw over the same selection takes back exactly the snow laid', thaw === snow, `snow ${snow}, thaw ${thaw}`);
  const afterThaw = await applied(2);
  check('Thaw applied as the next step', /Thaw, the selection/.test(afterThaw), afterThaw.slice(0, 200));

  // Flora over the thawed selection: some plants, every one on the ground, and none the second time.
  await action.selectOption('flora');
  const density = page.getByRole('textbox', { name: 'Density in percent' });
  check('Flora shows its density, 5 as in WorldEdit', (await density.inputValue()) === '5');
  const few = await preview();
  await density.fill('60');
  await density.press('Enter');
  const many = await preview();
  check('Flora plants, and more the higher the density', few > 0 && many > few * 4, `5%: ${few}, 60%: ${many}`);
  const afterFlora = await applied(3);
  check('Flora applied as one step with its density', /Flora, the selection, 60%/.test(afterFlora), afterFlora.slice(0, 200));
  await page.screenshot({ path: path.join(out, 'flora.png') });
  const again = await preview();
  check('Over the same ground again it plants nothing more', again === 0, `${again}`);

  // A forest of two kinds on the same ground, its crowns beyond the box; other trees on asking.
  await action.selectOption('forest');
  const kinds = page.getByRole('group', { name: 'Kinds of tree' });
  const add = page.getByRole('combobox', { name: 'Add a kind of tree' });
  await page.waitForFunction(() => document.querySelectorAll('select[aria-label="Add a kind of tree"] option').length > 10, null, { timeout: 10000 }).catch(() => {});
  const listed = await add.locator('option').allInnerTexts();
  check('The forest lists the kinds this version has', listed.includes('Pale oak') && listed.includes('Cherry') && !listed.some((t) => /poplar/i.test(t)), `${listed.length - 1} to add`);
  await add.selectOption('birch');
  check('Two kinds chosen', /Oak\s+Birch/.test(await kinds.innerText()), (await kinds.innerText()).replace(/\s+/g, ' '));
  const trees = await preview();
  check('A preview counts the trees\' blocks', trees > 200, `${trees}`);
  const repeated = await preview();
  await page.getByRole('button', { name: 'Draw other trees' }).click();
  const others = await preview();
  check('The same trees twice, others on asking', repeated === trees && others !== trees, `${trees}, ${repeated}, then ${others}`);
  const afterForest = await applied(4);
  check('The forest applied as one step', /Forest, the selection of oak and birch, 5%/.test(afterForest), afterForest.slice(0, 120));
  await page.waitForTimeout(1500);
  await page.screenshot({ path: path.join(out, 'forest.png') });

  // The game's features over the same ground: listed in groups, scattered, the same ones twice.
  await action.selectOption('features');
  const addFeature = page.getByRole('combobox', { name: 'Add a kind of feature' });
  await page.waitForFunction(() => document.querySelectorAll('select[aria-label="Add a kind of feature"] option').length > 20, null, { timeout: 10000 }).catch(() => {});
  const features = await addFeature.locator('option').allInnerTexts();
  const featureGroups = await addFeature.locator('optgroup').evaluateAll((g) => g.map((x) => x.label));
  check('The features are listed in groups', features.includes('Amethyst geode') && features.includes('Coal') && features.length > 40 && featureGroups.includes('In the rock') && featureGroups.includes('Veins'), `${features.length - 1} to add in ${featureGroups.join(', ')}`);
  await addFeature.selectOption('hay_pile');
  await page.screenshot({ path: path.join(out, 'features-panel.png') });
  const scattered = await preview();
  check('A preview counts the features\' blocks, the same twice', scattered > 0 && (await preview()) === scattered, `${scattered}`);
  const afterFeatures = await applied(5);
  check('The features applied as one step', /Features, the selection: boulder and hay pile, 1%/.test(afterFeatures), afterFeatures.slice(0, 120));
  await page.waitForTimeout(1500);
  await page.screenshot({ path: path.join(out, 'features.png') });

  await action.selectOption('morph');
  check('Morph shows the brush\'s own numbers', (await page.getByRole('textbox', { name: 'Erode faces' }).inputValue()) === '3');
  await action.selectOption('raise');
  const raiseText = await panel();
  check('Raise shows no options, and no other action\'s', (await page.locator('#edit-brush-action').count()) === 0 && !/Takes fire/.test(raiseText));
  check('It speaks of the selection, not a brush tip', /Lifts every block of the selection by one/.test(raiseText) && !/under the tip/.test(raiseText), raiseText.slice(raiseText.indexOf('Action'), raiseText.indexOf('Action') + 160));
  await page.screenshot({ path: path.join(out, 'terrain.png') });

  // The brush had the same fall-through: its raise showed Extinguish's text.
  await canvas.focus();
  await page.keyboard.press('u');
  await page.getByRole('combobox', { name: 'A stroke' }).selectOption('raise');
  const actionHead = await page.locator('#edit-brush-action').allInnerTexts();
  check('The brush\'s raise shows no options section, Extinguish\'s or another', actionHead.length === 0 && !/Takes fire/.test(await panel()), actionHead.join(' | '));

  await canvas.focus();
  // One tree at a click, on open ground beside the selection.
  await page.getByRole('combobox', { name: 'A stroke' }).selectOption('tree');
  check('One tree asks for no tip', (await page.locator('#edit-tip').count()) === 0 && (await page.getByText('Click the ground to grow a tree there.').count()) === 1);
  await page.mouse.click(view.x + view.width * 0.2, view.y + view.height * 0.8);
  const planted = await page
    .waitForFunction(() => /^6 staged/.test(document.querySelector('.history-count')?.textContent ?? ''), null, { timeout: 30000 })
    .then(() => true, () => false);
  check('A click grows one tree', planted && /Tree: oak or birch at/.test(await page.locator('.activity, .history').first().innerText().catch(() => '') || (await page.locator('body').innerText())), await status());
  await page.waitForTimeout(1500);
  await page.screenshot({ path: path.join(out, 'tree.png') });
  // One feature, and a flood fill, each at a click.
  const stagedNow = (n) => page.waitForFunction((n) => new RegExp(`^${n} staged`).test(document.querySelector('.history-count')?.textContent ?? ''), n, { timeout: 30000 }).then(() => true, () => false);
  await page.getByRole('combobox', { name: 'A stroke' }).selectOption('feature');
  check('One feature asks for no tip and says what to click', (await page.locator('#edit-tip').count()) === 0 && (await page.getByText('Click a block to make a feature there.').count()) === 1);
  await page.mouse.click(view.x + view.width * 0.25, view.y + view.height * 0.85);
  check('A click makes one feature', (await stagedNow(7)) && /Feature: boulder or hay pile at/.test(await page.locator('body').innerText()), await status());
  await page.getByRole('combobox', { name: 'A stroke' }).selectOption('flood');
  const fillWith = await panel();
  check('Flood fill asks for a pattern and a radius', /Fill with/i.test(fillWith) && /Radius/.test(fillWith) && !/Ellipsoid|Cylinder/.test(fillWith.slice(fillWith.indexOf('A stroke'), fillWith.indexOf('Radius'))), fillWith.slice(0, 200));
  await page.mouse.click(view.x + view.width * 0.3, view.y + view.height * 0.8);
  check('A click fills what is joined', (await stagedNow(8)) && /Flood fill at -?\d+ -?\d+ -?\d+/.test(await page.locator('body').innerText()), await status());
  await page.waitForTimeout(1500);
  await page.screenshot({ path: path.join(out, 'flood.png') });
  await canvas.focus();
  for (const left of [7, 6, 5, 4, 3, 2, 1, 0]) {
    await page.keyboard.press('Control+z');
    await page.waitForFunction((n) => (n === 0 ? /Nothing staged/ : new RegExp(`^${n} staged`)).test(document.querySelector('.history-count')?.textContent ?? ''), left, { timeout: 60000 }).catch(() => {});
  }
  check('Both steps undo', /Nothing staged/.test(await page.locator('.history-count').innerText().catch(() => '')));
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} catch (error) {
  await harness.page.screenshot({ path: path.join(out, 'terrain-error.png') }).catch(() => {});
  check('Run completes', false, String(error?.message ?? error).split(/\r?\n/)[0]);
} finally {
  await harness.close();
}
rmSync(saves, { recursive: true, force: true });

const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed} of ${results.length} passed`);
process.exit(failed > 0 ? 1 : 0);
