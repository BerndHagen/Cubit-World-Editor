// Shortcuts, context menus and the layout's controls in the built app, on a
// copy of a world: every tool's and operation's key the F1 list names takes
// that tool or operation; Del deletes the selected blocks as one undoable
// step; right clicks open the world's, the text field's and the view's
// commands, and the text field's copy and paste work; a tool's button puts
// it down again (the ruler too); Esc cancels, then goes back to Look; a
// tool's key while flying frees the mouse; an operation picked in Look with
// nothing selected takes Box select; the splitters move by keys; the mouse
// wheel changes the flying speed and the list says so.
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
  // As in Windows, nothing is lit when it opens: a lit command has the accent tint, painted only on focus.
  const lit = () =>
    page.locator('.context-menu [role="menuitem"]').evaluateAll((els) => {
      const ground = (el) => getComputedStyle(el).backgroundColor;
      return els.filter((el) => ground(el) !== 'rgba(0, 0, 0, 0)').map((el) => el.textContent?.trim() ?? '');
    });
  const litOnOpen = await lit();
  await page.keyboard.press('ArrowDown');
  const litByKey = await lit();
  const third = page.locator('.context-menu [role="menuitem"]:not(:disabled)').nth(2);
  await third.hover();
  const litByPointer = await lit();
  const thirdText = (await third.textContent())?.trim();
  const firstText = (await page.locator('.context-menu [role="menuitem"]:not(:disabled)').first().textContent())?.trim();
  check('Nothing is lit when the menu opens; Down lights the first command, the pointer the one under it, one at a time', litOnOpen.length === 0 && litByKey.length === 1 && litByKey[0] === firstText && litByPointer.length === 1 && litByPointer[0] === thirdText, `open [${litOnOpen}] down [${litByKey}] pointer [${litByPointer}]`);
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
  // With forty places saved, more than the panel shows at once.
  await page.evaluate(() => {
    const folder = document.querySelector('[data-world$="BuildMuseum"]').getAttribute('data-world');
    localStorage.setItem(`cubit.bookmarks:${folder}`, JSON.stringify(Array.from({ length: 40 }, (_, n) => ({ id: `stop${n}`, name: `Stop ${n + 1}`, dimension: 'overworld', position: [n + 0.5, 80, 0.5], yaw: 0, pitch: 0 }))));
  });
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

  // Shift is sinking and a shortcut's modifier: Shift+F at a hand's pace leaves the camera's height as it was
  // (Shift held alone still sinks, at the end). The height is read from the status bar, at a tenth of a block.
  const cameraY = async () => Number((await page.locator('.world-view-status').innerText()).trim().split(/\s+/)[1]);
  await canvas.focus();
  await page.waitForTimeout(400);
  const y0 = await cameraY();
  await page.keyboard.down('Shift');
  await page.waitForTimeout(150);
  await page.keyboard.press('f');
  await page.keyboard.up('Shift');
  await page.waitForTimeout(800);
  const y1 = await cameraY();
  check('Shift+F at a hand\'s pace keeps the camera where it was', y1 === y0, `${y0} -> ${y1}`);
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');

  // An operation picked while looking around with nothing selected arms Box select, so a drag makes the selection it needs.
  await blur();
  await page.keyboard.press('g');
  const armed = await pressed();
  check('An operation picked in Look with nothing selected takes Box select', armed.some((t) => t.startsWith('Box select')), armed.join(', '));
  await page.keyboard.press('Escape');

  // A drop-down list keeps its focus border while the pointer is over it, as when its list is open.
  const speedList = page.getByRole('combobox', { name: 'Flying speed' });
  await speedList.focus();
  await speedList.hover();
  const speedBorder = await speedList.evaluate((el) => getComputedStyle(el).borderTopColor);
  check('A focused drop-down list keeps its focus border under the pointer', speedBorder === 'rgb(164, 212, 108)', speedBorder);
  await blur();

  // With nothing selected or copied, no key is silent: each says what it needs, over the view.
  const toastAfter = async (key) => {
    await canvas.focus();
    await page.keyboard.press(key);
    return page.locator('.world-view-toast').innerText({ timeout: 2000 }).catch(() => '');
  };
  const silent = [];
  for (const [key, said] of [['Delete', /^Nothing to delete: select blocks first with Box select \(B\)/], ['Control+c', /^Nothing to copy/], ['Control+x', /^Nothing to cut/], ['Control+v', /^Nothing to paste: copy a selection with Ctrl\+C first/]]) {
    const text = await toastAfter(key);
    if (!said.test(text)) silent.push(`${key}: "${text}"`);
    await page.waitForTimeout(150);
  }
  check('Del, Ctrl+C, Ctrl+X and Ctrl+V with nothing to act on say why over the view', silent.length === 0, silent.join('; '));
  const lookHint = await page.locator('.world-view-hint').first().innerText().catch(() => '');
  check('The Look hint says how to start editing', /select blocks with Box select \(B\)/.test(lookHint), lookHint);

  // A box dragged from one block to another is the box two clicks on those blocks make; the release sets no stray corner.
  const v = await canvas.boundingBox();
  const corners = async () => {
    const values = [];
    for (const name of ['From X', 'From Y', 'From Z', 'To X', 'To Y', 'To Z']) values.push(await page.getByRole('textbox', { name, exact: true }).inputValue({ timeout: 10000 }));
    return values.join(' ');
  };
  await blur();
  await page.keyboard.press('b');
  const p1 = [v.x + v.width * 0.45, v.y + v.height * 0.6];
  const p2 = [v.x + v.width * 0.56, v.y + v.height * 0.68];
  await page.mouse.move(...p1);
  await page.mouse.down();
  for (let i = 1; i <= 8; i++) await page.mouse.move(p1[0] + ((p2[0] - p1[0]) * i) / 8, p1[1] + ((p2[1] - p1[1]) * i) / 8);
  await page.waitForTimeout(400);
  const whileDragging = await page.getByRole('textbox', { name: 'To X', exact: true }).count();
  await page.mouse.up();
  await page.waitForTimeout(500);
  const dragged = await corners();
  const draggedHint = await page.locator('.world-view-hint').first().innerText().catch(() => '');
  await canvas.focus();
  await page.keyboard.press('Escape');
  await page.mouse.click(...p1);
  await page.mouse.click(...p2);
  await page.waitForTimeout(500);
  const clicked = await corners();
  check('Dragging from block to block selects the box two clicks select, shown while dragging', dragged === clicked && whileDragging > 0 && /^Selected /.test(draggedHint), `dragged ${dragged}, clicked ${clicked}, "${draggedHint.slice(0, 40)}"`);
  await canvas.focus();
  await page.keyboard.press('Escape');

  // A box on the floor in front of the spawn, deleted with Del and undone.
  await blur();
  await page.keyboard.press('b');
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
  // With a selection, picking an operation in Look keeps Look: the camera still moves, the panel applies it.
  await blur();
  await page.keyboard.press('l');
  await page.keyboard.press('g');
  const kept = await pressed();
  check('An operation picked in Look with a selection keeps Look', kept.some((t) => t.startsWith('Look')), kept.join(', '));
  await page.keyboard.press('b');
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
  check('The mouse wheel steps the flying speed, said over the view', before === '22' && after === '32' && /32 blocks\/s/.test(toast), `${before} -> ${after}, "${toast}"`);
  await speed.selectOption('22');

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
  // Shift held on its own is still flight: it sinks.
  await canvas.focus();
  await page.waitForTimeout(300);
  const ySink = await cameraY();
  await page.keyboard.down('Shift');
  await page.waitForTimeout(800);
  await page.keyboard.up('Shift');
  await page.waitForTimeout(800);
  const ySunk = await cameraY();
  check('Shift held alone sinks the camera', ySunk < ySink - 2, `${ySink} -> ${ySunk}`);
  // Through every control with Tab, the block palette among them: the window as a whole stays where it is, whichever tab is open below.
  await page.keyboard.press('Shift+F');
  await page.locator('.palette-grid').waitFor();
  const slid = [];
  for (const tab of ['Places', 'Objects', 'History']) {
    await page.getByRole('tab', { name: tab }).click();
    for (let n = 0; n < 90; n += 1) {
      await page.keyboard.press('Tab');
      const at = await page.evaluate(() => [document.scrollingElement.scrollTop, document.getElementById('root').scrollTop, Math.round(document.getElementById('root').getBoundingClientRect().top), document.activeElement?.getAttribute('aria-label') ?? document.activeElement?.tagName]);
      if (at[0] || at[1] || at[2]) slid.push(`${tab}, ${at[3]}: ${at.slice(0, 3).join(' ')}`);
    }
  }
  const page_ = await page.evaluate(() => [document.scrollingElement.scrollHeight, innerHeight]);
  check('Tab through the controls leaves the window in place', slid.length === 0 && page_[0] <= page_[1], slid[0] ?? page_.join(' of '));
  await page.getByRole('tab', { name: 'Places' }).click();
  const reached = await page.getByRole('button', { name: 'Go to Stop 40', exact: true }).click({ timeout: 5000 }).then(() => true, () => false);
  check('The last of forty saved places is reached by scrolling the list', reached);
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} finally {
  await harness.close();
  rmSync(saves, { recursive: true, force: true });
}
const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed}/${results.length} passed`);
process.exit(failed === 0 ? 0 : 1);
