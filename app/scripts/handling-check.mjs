// Placing and changing things by hand in the built app, on a copy of a world:
// number fields step by the arrow keys and take three coordinates at once; a
// paste, the blocks of Move, a shape and a mob are dragged by a side and
// moved by the arrow keys; the world spawn, the player and the axis of
// Revolve are clicked in the view; the spawn set so is read back from the
// saved world; rows and choices are chosen with the keys.
//
//   CUBIT_SAVES=<folder with "New World", a world with its host> node scripts/handling-check.mjs [output folder]
import { cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { launchApp, resize, stepDone } from './harness.mjs';

const source = process.env.CUBIT_SAVES;
if (!source) throw new Error('Set CUBIT_SAVES to a folder with a copy of "New World"');
const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-handling-check'));
mkdirSync(out, { recursive: true });

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  stepDone(name);
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-handling-saves-'));
cpSync(path.join(source, 'New World'), path.join(saves, 'New World'), { recursive: true });
rmSync(path.join(saves, 'New World', 'session.lock'), { force: true });

const harness = await launchApp({ saves, stallSeconds: 60 });
try {
  const { page, consoleErrors } = harness;
  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 865);
  const card = page.locator('[data-world$="New World"]').first();
  await card.waitFor({ timeout: 60000 });
  const openWorld = async () => {
    await card.click();
    await page.locator('.details-open').click();
    await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 60000 });
  };
  await openWorld();
  const canvas = page.locator('.world-view-canvas');
  const v = await canvas.boundingBox();
  const at = (fx, fy) => [v.x + v.width * fx, v.y + v.height * fy];
  const field = (name) => page.getByRole('textbox', { name, exact: true });
  const numbers = (names) => page.evaluate((all) => all.map((n) => Number(document.querySelector(`input[aria-label="${n}"]`)?.value ?? NaN)), names);
  const triple = (words) => ['X', 'Y', 'Z'].map((a) => `${words} ${a}`);
  /** The fields once they differ from `was` and stand still, or as they are after two seconds. */
  const changed = async (names, was) => {
    let last = null;
    let still = 0;
    for (let i = 0; i < 40; i++) {
      const now = JSON.stringify(await numbers(names));
      still = now === last ? still + 1 : 0;
      last = now;
      if (still >= 3 && now !== JSON.stringify(was)) break;
      await page.waitForTimeout(50);
    }
    return JSON.parse(last);
  };
  const by = (a, b) => b.map((n, i) => Math.round((n - a[i]) * 100) / 100);
  const pasteText = async (name, text) => {
    await page.evaluate((t) => navigator.clipboard.writeText(t).catch(() => {}), text);
    await field(name).evaluate((el, t) => {
      const data = new DataTransfer();
      data.setData('text', t);
      el.focus();
      el.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }));
    }, text);
  };
  /** Finds a side of what is held under the pointer, near the middle of the view, and drags it. */
  const dragSide = async (dx, dy, ctrl = false, wanted = null) => {
    for (let fy = 0.3; fy <= 0.85; fy += 0.05) {
      for (let fx = 0.3; fx <= 0.72; fx += 0.04) {
        const p = at(fx, fy);
        await page.mouse.move(...p);
        await page.waitForTimeout(25);
        const side = await canvas.getAttribute('data-grab');
        if (!side || (wanted && !wanted.includes(side))) continue;
        if (ctrl) await page.keyboard.down('Control');
        await page.mouse.down();
        await page.mouse.move(p[0] + dx, p[1] + dy, { steps: 6 });
        await page.mouse.up();
        if (ctrl) await page.keyboard.up('Control');
        return side;
      }
    }
    return null;
  };

  // ----- A box, its fields and the arrow keys in them.
  await canvas.focus();
  await page.keyboard.press('b');
  await page.mouse.click(...at(0.47, 0.6));
  await page.mouse.click(...at(0.53, 0.66));
  await field('From X').waitFor({ timeout: 10000 });
  await page.waitForFunction(() => / = /.test(document.querySelector('.edit-meta')?.textContent ?? ''), null, { timeout: 5000 });
  const from = triple('From');
  const to = triple('To');
  const box0 = await numbers([...from, ...to]);
  await field('To Y').press('ArrowUp');
  await field('To Y').press('ArrowUp');
  await field('To Y').press('PageUp');
  await field('To Y').press('Shift+ArrowDown');
  const box1 = await changed([...from, ...to], box0);
  check('Arrow keys step a number field by 1, Shift and the page keys by 10', by(box0, box1).join() === '0,0,0,0,2,0', by(box0, box1).join(' '));
  await field('To Y').press('Escape');
  const focused = await page.evaluate(() => document.activeElement?.className ?? '');
  check('Escape in a field with nothing to put back returns to the view', focused === 'world-view-canvas', focused);

  // ----- Paste: dragged, nudged, pasted into place, applied with Enter.
  await page.keyboard.press('Control+c');
  await page.waitForFunction(() => /^Copied/.test(document.querySelector('.history-panel')?.textContent?.match(/Copied/)?.[0] ?? ''), null, { timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(500);
  await page.keyboard.press('Control+v');
  const paste = triple('Paste');
  await field('Paste X').waitFor({ timeout: 10000 });
  const p0 = await numbers(paste);
  await canvas.focus();
  await page.keyboard.press('ArrowUp');
  await page.keyboard.press('PageUp');
  const p1 = await changed(paste, p0);
  const step = by(p0, p1);
  check('Arrow and page keys move the paste a block', Math.abs(step[0]) + Math.abs(step[2]) === 1 && step[1] === 1, step.join(' '));
  await page.keyboard.press('Control+ArrowUp');
  const p2 = await changed(paste, p1);
  check('With Ctrl they move it ten', Math.abs(by(p1, p2)[0]) + Math.abs(by(p1, p2)[2]) === 10, by(p1, p2).join(' '));
  await page.getByRole('button', { name: 'Bring here' }).click();
  const p3 = await changed(paste, p2);
  await page.waitForTimeout(300);
  await page.screenshot({ path: path.join(out, '1-paste.png') });
  const side = await dragSide(260, -120, false, ['y+', 'x+', 'x-', 'z+', 'z-']);
  const p4 = await changed(paste, p3);
  const axis = side ? 'xyz'.indexOf(side[0]) : -1;
  check('Dragging the paste by a side moves it with the pointer, in the plane of that side', side !== null && by(p3, p4)[axis] === 0 && by(p3, p4).some((n) => n !== 0), `${side}: ${by(p3, p4).join(' ')}`);
  await page.getByRole('button', { name: 'Bring here' }).click();
  await page.waitForTimeout(300);
  let p5 = await numbers(paste);
  // Looked down on, so every side has a way in or out on the screen.
  await page.mouse.move(...at(0.5, 0.2));
  await page.mouse.down({ button: 'right' });
  await page.mouse.move(...at(0.65, 0.3), { steps: 5 });
  await page.mouse.up({ button: 'right' });
  await page.getByRole('button', { name: 'Bring here' }).click();
  await page.waitForTimeout(400);
  p5 = await numbers(paste);
  const side2 = await dragSide(260, -160, true);
  const p6 = await changed(paste, p5);
  check('With Ctrl it is pushed or pulled the way the side looks', side2 !== null && by(p5, p6).every((n, i) => (i === 'xyz'.indexOf(side2[0]) ? n !== 0 : n === 0)), `${side2}: ${by(p5, p6).join(' ')}`);
  const target = [p5[0], p5[1] + 12, p5[2]];
  await pasteText('Paste X', target.join(' '));
  check('Three coordinates pasted into one field set all three', (await changed(paste, p6)).join(' ') === target.join(' '), (await numbers(paste)).join(' '));
  await canvas.focus();
  await page.keyboard.press('Enter');
  const applied = await page.waitForFunction(() => /1 unsaved change/.test(document.querySelector('.world-view-edit-state .badge')?.textContent ?? ''), null, { timeout: 30000 }).then(() => true, () => false);
  check('Enter pastes', applied);
  await canvas.focus();
  await page.keyboard.press('Escape');
  check('Esc takes the paste out of hand', (await field('Paste X').count()) === 0 && /Not placed yet/.test(await page.locator('.edit-panel').innerText()));

  // ----- Move: the blocks' new place dragged.
  await page.keyboard.press('v');
  const moves = triple('Move by');
  await field('Move by X').waitFor({ timeout: 5000 });
  const moveSide = await dragSide(200, -120, false, ['y+', 'x+', 'x-', 'z+', 'z-']);
  const m1 = await changed(moves, [0, 0, 0]);
  const boxKept = await numbers([...from, ...to]);
  check('In Move, dragging by a side moves the target, not the selection', moveSide !== null && m1['xyz'.indexOf(moveSide[0])] === 0 && m1.some((n) => n !== 0) && JSON.stringify(boxKept) === JSON.stringify(box1), `${moveSide}: ${m1.join(' ')}`);
  await page.screenshot({ path: path.join(out, '2-move.png') });
  await canvas.focus();
  await page.keyboard.press('Escape');
  check('Esc puts it back, the selection kept', (await changed(moves, m1)).join() === '0,0,0' && JSON.stringify(await numbers([...from, ...to])) === JSON.stringify(box1));

  // ----- Revolve's axis, clicked.
  await page.keyboard.press('Shift+K');
  await page.locator('.edit-panel').getByRole('button', { name: 'Pick in the view' }).click();
  const asking = await page.locator('.world-view-hint').innerText();
  await page.mouse.move(...at(0.35, 0.7));
  await page.waitForTimeout(400);
  const under = (await page.locator('.world-view-hover').innerText()).match(/at (-?\d+) (-?\d+) (-?\d+)/);
  await page.mouse.click(...at(0.35, 0.7));
  await page.waitForTimeout(400);
  const axisAt = await numbers(['Axis X', 'Axis Z']);
  check('The axis of Revolve is the block clicked', /axis should go through/.test(asking) && axisAt.join() === `${under[1]},${under[3]}`, `${axisAt.join(' ')}, clicked ${under[0]}`);

  // ----- A shape.
  await canvas.focus();
  await page.keyboard.press('h');
  await page.mouse.click(...at(0.5, 0.62));
  const placed = triple('Placed at');
  await field('Placed at X').waitFor({ timeout: 5000 });
  // Small enough for the camera to stand outside it.
  for (const a of ['X', 'Y', 'Z']) {
    await field(`Radius ${a}`).fill('1');
    await field(`Radius ${a}`).press('Enter');
  }
  await page.waitForTimeout(500);
  const s0 = await numbers(placed);
  await canvas.focus();
  await page.keyboard.press('PageUp');
  const s1 = await changed(placed, s0);
  const shapeSide = await dragSide(200, -120, false, ['y+', 'x+', 'x-', 'z+', 'z-']);
  const s2 = await changed(placed, s1);
  check('A shape is moved by the keys and by a side', by(s0, s1).join() === '0,1,0' && shapeSide !== null && by(s1, s2)['xyz'.indexOf(shapeSide[0])] === 0 && by(s1, s2).some((n) => n !== 0), `${by(s0, s1).join(' ')}; ${shapeSide}: ${by(s1, s2).join(' ')}`);

  // ----- The brush's size.
  await canvas.focus();
  await page.keyboard.press('u');
  const r0 = await numbers(['Radius']);
  await page.mouse.move(...at(0.5, 0.6));
  await page.keyboard.down('Control');
  await page.mouse.wheel(0, -120);
  await page.keyboard.up('Control');
  const r1 = await changed(['Radius'], r0);
  check('Ctrl and the wheel size the brush', r1[0] > r0[0], `${r0} -> ${r1}`);

  // ----- The world spawn, from the view's menu, then clicked for World data.
  await page.keyboard.press('b');
  await page.mouse.move(...at(0.6, 0.72));
  await page.waitForTimeout(400);
  const spot = (await page.locator('.world-view-hover').innerText()).match(/at (-?\d+) (-?\d+) (-?\d+), (\w+) side/);
  const beside = { up: [0, 1, 0], down: [0, -1, 0], north: [0, 0, -1], south: [0, 0, 1], west: [-1, 0, 0], east: [1, 0, 0] }[spot[4]];
  const stand = [1, 2, 3].map((i) => Number(spot[i]) + beside[i - 1]);
  await page.mouse.down({ button: 'right' });
  await page.mouse.up({ button: 'right' });
  await page.locator('.context-menu [role="menuitem"]', { hasText: 'Set the world spawn here' }).click();
  const said = await page.locator('.world-view-toast').innerText({ timeout: 8000 }).catch(() => '');
  check("The view's menu sets the world spawn, and says where it waits to be saved", said.startsWith(`The world spawn is at ${stand.join(' ')}.`) && /World data/.test(said), said);
  await page.screenshot({ path: path.join(out, '3-spawn-marked.png') });
  await page.getByRole('button', { name: /^World data/ }).click();
  const spawn = triple('Spawn');
  await field('Spawn X').waitFor({ timeout: 10000 });
  const w0 = await numbers(spawn);
  check('World data has it', w0.join() === stand.join(), w0.join(' '));
  await page.screenshot({ path: path.join(out, '4-world-data.png') });
  await page.locator('[aria-labelledby="wd-spawn"]').getByRole('button', { name: 'Pick in the view' }).click();
  const spawnAsk = await page.locator('.world-view-hint').innerText();
  await page.mouse.move(...at(0.4, 0.7));
  await page.waitForTimeout(400);
  await page.screenshot({ path: path.join(out, '5-picking.png') });
  await page.mouse.click(...at(0.4, 0.7));
  await field('Spawn X').waitFor({ state: 'visible', timeout: 5000 });
  const w1 = await changed(spawn, w0);
  check('A click in the view sets the spawn and comes back to World data', /world spawn should stand on/.test(spawnAsk) && JSON.stringify(w1) !== JSON.stringify(w0), `${w0.join(' ')} -> ${w1.join(' ')}`);
  await page.locator('[aria-labelledby="wd-spawn"]').getByRole('button', { name: 'Pick in the view' }).click();
  await page.keyboard.press('Escape');
  await field('Spawn X').waitFor({ state: 'visible', timeout: 5000 });
  check('Esc calls the click off, nothing changed', (await numbers(spawn)).join() === w1.join());
  await field('Spawn Y').press('ArrowUp');
  const w2 = await changed(spawn, w1);
  await page.keyboard.press('Control+z');
  const w3 = await changed(spawn, w2);
  await page.keyboard.press('Control+z');
  const w4 = await changed(spawn, w3);
  await page.keyboard.press('Control+y');
  const w5 = await changed(spawn, w4);
  check('Ctrl+Z and Ctrl+Y undo and redo on World data, a click in the view as one step', by(w1, w2).join() === '0,1,0' && w3.join() === w1.join() && w4.join() === w0.join() && w5.join() === w1.join(), [w2, w3, w4, w5].map((w) => w.join(' ')).join('; '));

  // ----- Choices are one stop, chosen by the arrow keys.
  const modes = page.getByRole('radiogroup', { name: 'Game mode' });
  await modes.locator('[aria-checked="true"]').focus();
  const wasMode = await modes.locator('[aria-checked="true"]').innerText();
  await page.keyboard.press('ArrowRight');
  const nowMode = await modes.locator('[aria-checked="true"]').innerText();
  const oneStop = await modes.locator('[tabindex="0"]').count();
  check('The arrow keys choose in a row of buttons, one stop for Tab', wasMode !== nowMode && oneStop === 1 && (await page.evaluate(() => document.activeElement?.textContent)) === nowMode, `${wasMode} -> ${nowMode}`);
  await page.keyboard.press('Control+z');

  // ----- The player, clicked.
  await page.locator('.world-data-link', { has: page.locator('.world-data-link-player') }).first().click();
  const position = triple('Position');
  const posNames = await page.locator('[aria-labelledby="wd-p-where"] .number-field').evaluateAll((els) => els.slice(0, 3).map((e) => e.getAttribute('aria-label')));
  const pl0 = await numbers(posNames);
  await page.locator('[aria-labelledby="wd-p-where"]').getByRole('button', { name: 'Pick in the view' }).first().click();
  await page.mouse.click(...at(0.55, 0.7));
  await page.locator('[aria-labelledby="wd-p-where"]').waitFor({ state: 'visible', timeout: 5000 });
  const pl1 = await changed(posNames, pl0);
  check('A click in the view stands the player there', JSON.stringify(pl1) !== JSON.stringify(pl0) && Math.abs(pl1[0] % 1) === 0.5, `${posNames.join(', ') || position}: ${pl0.join(' ')} -> ${pl1.join(' ')}`);
  await page.screenshot({ path: path.join(out, '6-player.png') });

  // ----- Saved, and read again from the world.
  await page.keyboard.press('Control+s');
  const saved = await page.locator('.world-data-saved').innerText({ timeout: 20000 }).catch(() => '');
  await page.keyboard.press('Alt+ArrowLeft');
  const backInView = await canvas.isVisible();
  check('Saving writes them, Alt+Left goes back to the view', /^Saved \d+ changes/.test(saved) && backInView, saved);
  await page.locator('.world-view-back').click();
  await page.waitForSelector('[data-world$="New World"]', { timeout: 15000 }).catch(() => {});
  await openWorld();
  await page.getByRole('button', { name: /^World data/ }).click();
  await field('Spawn X').waitFor({ timeout: 10000 });
  check('The world has the spawn that was clicked', (await numbers(spawn)).join() === w1.join(), (await numbers(spawn)).join(' '));
  await page.keyboard.press('Alt+ArrowLeft');

  // ----- Places: coordinates and rows by the keys.
  await canvas.focus();
  await page.keyboard.press('Control+g');
  await pasteText('Go to X', '/execute in minecraft:overworld run tp @s 10.50 90.00 -20.50 90.00 0.00');
  check('The command F3+C copies fills Go to', (await numbers(triple('Go to'))).join() === '10.5,90,-20.5', (await numbers(triple('Go to'))).join(' '));
  await field('Go to X').press('ArrowUp');
  check('Go to steps by the arrow keys too', (await numbers(['Go to X']))[0] === 11.5);
  await canvas.focus();
  await page.keyboard.press('Control+d');
  const rows = page.locator('.places-body [data-row]');
  const count0 = await rows.count();
  await page.locator('.places-body').focus();
  await page.keyboard.press('End');
  await page.keyboard.press('F2');
  await page.keyboard.type('The tower');
  await page.keyboard.press('Enter');
  const renamed = await page.locator('.places-name-input').last().inputValue();
  await page.locator('.places-body').focus();
  await page.keyboard.press('End');
  await page.keyboard.press('Delete');
  await page.waitForTimeout(200);
  check('F2 renames a bookmark and Delete removes it', renamed === 'The tower' && (await rows.count()) === count0 - 1, `${renamed}, ${count0} -> ${await rows.count()}`);
  const camera = async () => (await page.locator('.world-view-status').innerText()).trim().split(/\s+/).slice(0, 3).map(Number);
  const c0 = await camera();
  await page.keyboard.press('Home');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(900);
  const c1 = await camera();
  check('Enter goes to the place chosen: the spawn', Math.abs(c1[0] - 0.5 - w1[0]) < 0.2 && Math.abs(c1[2] - 0.5 - w1[2]) < 0.2, `${c0.join(' ')} -> ${c1.join(' ')}`);

  // ----- A mob, moved by hand.
  await canvas.focus();
  await page.keyboard.press('i');
  await page.getByRole('tab', { name: /^Objects/ }).click();
  await page.waitForTimeout(1500);
  const mob = page.locator('.objects-row[data-row]').filter({ hasNotText: 'Chest' }).filter({ has: page.locator('.mono', { hasText: '.' }) }).first();
  if ((await mob.count()) > 0) {
    await mob.focus();
    await page.keyboard.press('Enter');
    await field('Position X').waitFor({ timeout: 5000 });
    const o0 = await numbers(position);
    await canvas.focus();
    await page.keyboard.press('PageUp');
    await page.keyboard.press('ArrowRight');
    const o1 = await changed(position, o0);
    await page.waitForTimeout(100);
    const moved = by(o0, await numbers(position));
    check('A mob is moved by the keys, kept until applied', moved[1] === 1 && Math.abs(moved[0]) + Math.abs(moved[2]) === 1, `${moved.join(' ')} (${o1.join(' ')})`);
  } else check('A mob is moved by the keys, kept until applied', false, 'the world has no mob near its spawn');
  await page.keyboard.press('F1');
  await page.waitForTimeout(200);
  await page.screenshot({ path: path.join(out, '7-shortcuts.png') });
  await page.keyboard.press('Escape');
  check('No errors in the console', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} finally {
  await harness.close();
  rmSync(saves, { recursive: true, force: true });
}
const failed = results.filter((r) => !r.ok).length;
console.log(`${results.length - failed}/${results.length} passed`);
process.exit(failed === 0 ? 0 : 1);
