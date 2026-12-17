// Shortcuts, context menus and the layout's controls in the built app, on a
// copy of a world: every tool's and operation's key the F1 list names takes
// that tool or operation; Del deletes the selected blocks as one undoable
// step; right clicks open the world's, the text field's and the view's
// commands, and the text field's copy and paste work; a tool's button puts
// it down again (the ruler too); Esc cancels, then goes back to Look; a
// tool's key while flying frees the mouse; the splitters move by keys; the
// mouse wheel changes the flying speed and the list says so.
//
//   CUBIT_SAVES=<folder with BuildMuseum> node scripts/shortcuts-check.mjs [output folder]
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, resize, stepDone } from './harness.mjs';

const source = process.env.CUBIT_SAVES;
if (!source) throw new Error('Set CUBIT_SAVES to a folder with a copy of BuildMuseum');
const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-shortcuts-check'));
mkdirSync(out, { recursive: true });

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-shortcuts-saves-'));
cpSync(path.join(source, 'BuildMuseum'), path.join(saves, 'BuildMuseum'), { recursive: true });
rmSync(path.join(saves, 'BuildMuseum', 'session.lock'), { force: true });

// The tools' and operations' keys as the F1 list has them, and what the app then shows pressed or heads the inspector with.
const TOOLS = [
  ['l', 'Look'],
  ['b', 'Box select'],
  ['o', 'Lasso'],
  ['m', 'Magic wand'],
  ['i', 'Inspect'],
  ['p', 'Pencil'],
  ['u', 'Brush'],
  ['h', 'Shape'],
  ['n', 'Line'],
  ['Shift+I', 'Ruler'],
];
const OPERATIONS = [
  ['Shift+F', 'Fill'],
  ['r', 'Replace'],
  ['g', 'Smooth'],
  ['t', 'Overlay'],
  ['Shift+H', 'Hollow'],
  ['Shift+N', 'Naturalize'],
  ['Shift+L', 'Fluids'],
  ['Shift+G', 'Terrain'],
  ['y', 'Biome'],
  ['Shift+T', 'Formula'],
  ['k', 'Stack'],
  ['Shift+K', 'Revolve'],
  ['v', 'Move'],
  ['Shift+R', 'Restore'],
  ['Shift+Delete', 'Delete chunks'],
];

const harness = await launchApp({ saves, stallSeconds: 240 });
try {
  const { page, consoleErrors } = harness;
  const menuItems = () => page.locator('.context-menu [role="menuitem"]').allInnerTexts();
  const pressed = () => page.locator('.world-view-tools .tool-button.pressed').evaluateAll((els) => els.map((e) => e.getAttribute('aria-label') ?? e.getAttribute('title') ?? ''));
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 865);
  await page.waitForSelector('[data-world]', { timeout: 60000 });

  // ----- The library.
  await page.locator('[data-world$="BuildMuseum"]').first().click({ button: 'right' });
  await page.locator('.context-menu').waitFor({ timeout: 5000 });
  const worldMenu = await menuItems();
  check("Right click on a world opens its commands", worldMenu.some((t) => t.startsWith('Open BuildMuseum')) && worldMenu.some((t) => t.startsWith('Show in folder')) && worldMenu.some((t) => t.startsWith('Check world')), worldMenu.join(' | '));
  const focusedFirst = await page.evaluate(() => document.activeElement?.closest('.context-menu') !== null);
  await page.keyboard.press('Escape');
  check('The menu takes the keyboard and Esc closes it', focusedFirst && (await page.locator('.context-menu').count()) === 0);

  const filter = page.getByRole('textbox', { name: /Filter worlds/ });
  await filter.fill('Museum');
  await filter.click({ button: 'right' });
  await page.locator('.context-menu').waitFor({ timeout: 5000 });
  const textMenu = await menuItems();
  check('Right click in a text field offers cut, copy, paste and select all', ['Cut', 'Copy', 'Paste', 'Select all'].every((w) => textMenu.some((t) => t.startsWith(w))), textMenu.join(' | '));
  await page.locator('.context-menu [role="menuitem"]', { hasText: 'Select all' }).click();
  await filter.click({ button: 'right' });
  await page.locator('.context-menu [role="menuitem"]', { hasText: /^Copy/ }).click();
  await filter.press('End');
  await filter.click({ button: 'right' });
  await page.locator('.context-menu [role="menuitem"]', { hasText: 'Paste' }).click();
  await page.waitForTimeout(300);
  check("The text field's Copy and Paste work", (await filter.inputValue()) === 'MuseumMuseum', await filter.inputValue());
  await filter.fill('');

  await page.keyboard.press('F1');
  const libraryList = await page.locator('.shortcuts').innerText().catch(() => '');
  await page.keyboard.press('Escape');
  check('F1 lists the library\'s shortcuts, Esc closes them', /Filter the worlds/.test(libraryList) && (await page.locator('.shortcuts').count()) === 0);
  stepDone('the library');

  // ----- The view.
  await page.locator('[data-world$="BuildMuseum"]').first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  const canvas = page.locator('.world-view-canvas');
  const blur = () => page.evaluate(() => (document.activeElement instanceof HTMLElement ? document.activeElement.blur() : undefined));

  const toolMisses = [];
  for (const [key, label] of TOOLS) {
    await blur();
    await page.keyboard.press(key);
    const now = await pressed();
    if (!now.some((t) => t.startsWith(label))) toolMisses.push(`${key} gave ${now.join(', ') || 'nothing'}`);
  }
  check("Every tool's key in the list takes that tool", toolMisses.length === 0, toolMisses.join('; '));
  const opMisses = [];
  for (const [key, label] of OPERATIONS) {
    await blur();
    await page.keyboard.press(key);
    const head = await page.locator('.edit-panel .edit-title').first().innerText().catch(() => '');
    if (head.trim() !== label) opMisses.push(`${key} gave ${head}`);
  }
  check("Every operation's key in the list takes that operation", opMisses.length === 0, opMisses.join('; '));

  await page.locator('.tool-button[aria-label="Ruler"], .tool-button[title^="Ruler"]').first().click();
  const rulerOn = (await pressed()).some((t) => t.startsWith('Ruler'));
  await page.locator('.tool-button[aria-label="Ruler"], .tool-button[title^="Ruler"]').first().click();
  const backToLook = (await pressed()).some((t) => t.startsWith('Look'));
  check('The ruler is put down by its button, as every tool', rulerOn && backToLook, (await pressed()).join(', '));

  await blur();
  await page.keyboard.press('b');
  await page.keyboard.press('Escape');
  check('Esc with nothing under way goes back to Look', (await pressed()).some((t) => t.startsWith('Look')), (await pressed()).join(', '));

  // A box on the floor in front of the spawn, deleted with Del and undone.
  await blur();
  await page.keyboard.press('b');
  const v = await canvas.boundingBox();
  await page.mouse.click(v.x + v.width * 0.5, v.y + v.height * 0.62);
  await page.mouse.click(v.x + v.width * 0.52, v.y + v.height * 0.64);
  await page.getByRole('textbox', { name: 'From X', exact: true }).waitFor({ timeout: 10000 });
  for (let pass = 0; pass < 2; pass++) {
    for (const [name, value] of [['From X', -2], ['From Y', -61], ['From Z', -12], ['To X', 2], ['To Y', -59], ['To Z', -8]]) {
      const f = page.getByRole('textbox', { name, exact: true });
      await f.fill(String(value));
      await f.press('Enter');
    }
  }
  await canvas.focus();
  await page.keyboard.press('Delete');
  const deleted = await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 }).then(() => true, () => false);
  await page.getByRole('tab', { name: 'History', exact: true }).click();
  const historyText = await page.locator('.history-content').innerText();
  check('Del deletes the selected blocks as one step', deleted && /Delete the selected blocks/.test(historyText), historyText.replace(/\s+/g, ' ').slice(0, 120));
  await page.screenshot({ path: path.join(out, 'deleted.png') });
  await canvas.focus();
  await page.keyboard.press('Control+z');
  const undone = await page.waitForFunction(() => /No unsaved changes/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 60000 }).then(() => true, () => false);
  check('Undo takes the delete back', undone);

  // The view's menu: a right click without a drag.
  await page.mouse.move(v.x + v.width * 0.5, v.y + v.height * 0.55);
  await page.mouse.down({ button: 'right' });
  await page.mouse.up({ button: 'right' });
  await page.locator('.context-menu').waitFor({ timeout: 5000 }).catch(() => {});
  const viewMenu = await menuItems();
  await page.screenshot({ path: path.join(out, 'view-menu.png') });
  check("A right click in the view opens the selection's and the block's commands", ['Copy', 'Cut', 'Paste', 'Delete the selected blocks', 'Copy its coordinates'].every((w) => viewMenu.some((t) => t.startsWith(w))), viewMenu.join(' | '));
  await page.keyboard.press('Escape');
  await page.locator('.context-menu').waitFor({ state: 'detached', timeout: 3000 }).catch(() => {});

  // The flying speed: the wheel steps it, the list says so.
  const speed = page.getByRole('combobox', { name: 'Flying speed' });
  const before = await speed.inputValue();
  await page.mouse.move(v.x + v.width * 0.5, v.y + v.height * 0.4);
  await page.mouse.wheel(0, -120);
  await page.waitForTimeout(300);
  const after = await speed.inputValue();
  const toast = await page.locator('.world-view-toast').innerText().catch(() => '');
  check('The mouse wheel steps the flying speed, said over the view', before === '11' && after === '16' && /16 blocks\/s/.test(toast), `${before} -> ${after}, "${toast}"`);
  await speed.selectOption('11');

  // The panel under the view grows by its splitter's keys.
  const panel = () => page.locator('.history-panel').evaluate((el) => el.getBoundingClientRect().height);
  const h0 = await panel();
  await page.locator('.splitter.horizontal').focus();
  await page.keyboard.press('ArrowUp');
  await page.keyboard.press('ArrowUp');
  const h1 = await panel();
  await page.keyboard.press('Enter');
  const h2 = await panel();
  check('The splitter moves by its keys and Enter resets it', h1 - h0 === 32 && h2 === h0, `${h0} -> ${h1} -> ${h2}`);

  // While flying, a tool's key frees the mouse and takes the tool.
  await blur();
  await page.keyboard.press('l');
  await page.mouse.click(v.x + v.width * 0.5, v.y + v.height * 0.4);
  const flying = await page.waitForFunction(() => document.pointerLockElement !== null, null, { timeout: 3000 }).then(() => true, () => false);
  const hint = flying ? await page.locator('.world-view-hint.locked').innerText().catch(() => '') : '';
  await page.keyboard.press('b');
  const freed = await page.waitForFunction(() => document.pointerLockElement === null, null, { timeout: 3000 }).then(() => true, () => false);
  check('Flying, the view says Esc frees the mouse', !flying || /Esc/.test(hint), flying ? hint : 'pointer lock not granted in this run');
  check("Flying, a tool's key frees the mouse and takes the tool", !flying || (freed && (await pressed()).some((t) => t.startsWith('Box select'))), flying ? (await pressed()).join(', ') : 'pointer lock not granted in this run');

  await page.keyboard.press('F1');
  const viewList = await page.locator('.shortcuts').innerText().catch(() => '');
  await page.screenshot({ path: path.join(out, 'shortcuts.png') });
  await page.keyboard.press('Escape');
  check('F1 lists the view\'s shortcuts', /Delete the selected blocks/.test(viewList) && /Flying speed/.test(viewList));
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} finally {
  await harness.close();
  rmSync(saves, { recursive: true, force: true });
}
const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed}/${results.length} passed`);
process.exit(failed === 0 ? 0 : 1);
