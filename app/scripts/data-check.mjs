// World data in the built app: a world's settings, game rules and players,
// opened from the library and from the world view, changed, saved, and read
// back from disk by the command line. A world before 26.1 keeps everything
// in level.dat, its host player too; since 26.1 the time of day, weather
// and game rules are in files of data/minecraft. In the world view, the
// spawn and the players are marked while the page is looked from.
//
//   CUBIT_UI_SAVES=<folder with "BuildMuseum" (1.21.11), "26.3" and "New World" (1.21.11, a host with items)> node scripts/data-check.mjs
//
// Needs the release command line: cargo build --release -p cubit-cli.
// CUBIT_DATA_OUT keeps the screenshots (else the temp folder).
import { spawnSync } from 'node:child_process';
import { cpSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { differingPixels, launchApp, repoDir, resize } from './harness.mjs';

const source = process.env.CUBIT_UI_SAVES;
if (!source) throw new Error('Set CUBIT_UI_SAVES to a folder with the worlds BuildMuseum and 26.3');
const cubit = path.join(repoDir, 'target', 'release', process.platform === 'win32' ? 'cubit.exe' : 'cubit');
const out = process.env.CUBIT_DATA_OUT ?? os.tmpdir();

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
};

const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-data-'));
for (const w of ['BuildMuseum', '26.3', 'New World']) {
  cpSync(path.join(source, w), path.join(saves, w), { recursive: true });
  rmSync(path.join(saves, w, 'session.lock'), { force: true });
}
const museum = path.join(saves, 'BuildMuseum');
const modern = path.join(saves, '26.3');
const hosted = path.join(saves, 'New World');

const harness = await launchApp({ saves });
try {
  const { page, consoleErrors, backups, stages } = harness;
  const env = { ...process.env, CUBIT_BACKUPS: backups, CUBIT_STAGES: stages };
  const run = (...args) => spawnSync(cubit, args, { encoding: 'utf8', env });
  /** The command line's view of a value: a setting's or a rule's. */
  const disk = (world, key) => {
    const text = run('data', world).stdout;
    const m = text.match(new RegExp(`^\\s*${key.replace(/[.:]/g, '\\$&')}\\s+(\\S+)`, 'm'));
    return m ? m[1] : null;
  };
  const shot = (name) => page.screenshot({ path: path.join(out, `data-${name}.png`) });
  const pageEl = page.locator('.world-data:not([hidden])');
  const badge = () => pageEl.locator('.world-data-toolbar .badge.warning').innerText().catch(() => '');

  await page.waitForSelector('[data-ready="true"]', { timeout: 20000 });
  await resize(page, 1440, 900);
  await page.waitForSelector('[data-world]', { timeout: 60000 });

  // ----- From the library: a world before 26.1.
  await page.locator(`[data-world$="BuildMuseum"]`).first().click();
  await page.getByRole('button', { name: 'World data', exact: true }).click();
  await pageEl.locator('.world-data-card').first().waitFor({ timeout: 20000 });
  check('World data opens from the library', (await page.locator('.titlebar-section').innerText()) === 'World data');
  const mode = pageEl.getByRole('radiogroup', { name: 'Game mode' });
  check('It shows the game mode the world has', (await mode.getByRole('radio', { name: 'Creative' }).getAttribute('aria-checked')) === 'true');
  check('The seed is shown, not editable', (await pageEl.getByText(String(disk(museum, 'seed'))).count()) === 1 && (await pageEl.locator('input[value="' + disk(museum, 'seed') + '"]').count()) === 0);
  await shot('general-1440');

  await mode.getByRole('radio', { name: 'Survival' }).click();
  await pageEl.getByRole('radiogroup', { name: 'Weather' }).getByRole('radio', { name: 'Rain' }).click();
  await pageEl.locator('.world-data-link', { hasText: 'Game rules' }).click();
  const filter = pageEl.getByRole('textbox', { name: 'Filter rules' });
  await filter.fill('keep');
  const keep = pageEl.locator('tr', { has: page.locator('td.world-data-id', { hasText: /^minecraft:keep_inventory$/ }) }).getByRole('checkbox');
  await keep.check();
  await filter.fill('random tick');
  const tick = pageEl.locator('tr', { has: page.locator('td.world-data-id', { hasText: /^minecraft:random_tick_speed$/ }) }).locator('input');
  await tick.fill('5');
  await tick.press('Enter');
  await filter.fill('');
  check('Four changes wait, counted in the toolbar', /^4 changes not saved$/.test(await badge()), await badge());
  check('Each is listed with its value before and after', (await pageEl.locator('.world-data-list li').count()) === 4);
  await shot('rules-1440');
  // Rain is the setting raining; thundering stays off, so it is no change.
  await pageEl.getByRole('button', { name: 'Undo Raining' }).click();
  check('Undo takes one back', /^3 changes not saved$/.test(await badge()), await badge());
  await pageEl.locator('.world-data-link', { hasText: 'Game rules' }).click();
  await filter.fill('');
  await pageEl.getByRole('radio', { name: /^Changed from default/ }).click();
  const changed = await pageEl.locator('td.world-data-id').allInnerTexts();
  check('"Changed from default" lists the changed rules', changed.includes('minecraft:keep_inventory') && changed.includes('minecraft:random_tick_speed'), changed.join(', '));

  await page.keyboard.press('Control+s');
  await pageEl.locator('.world-data-saved').waitFor({ timeout: 30000 });
  check('Saving says so and that a backup came first', /Saved 3 changes into the world\. A backup was taken first\./.test(await pageEl.locator('.world-data-saved').innerText()));
  check('Nothing waits after saving', (await badge()) === '');
  check('On disk: game mode Survival', disk(museum, 'game_mode') === '0', disk(museum, 'game_mode'));
  check('On disk: keep inventory on', disk(museum, 'minecraft:keep_inventory') === 'true');
  check('On disk: random tick speed 5', disk(museum, 'minecraft:random_tick_speed') === '5');
  check('On disk: the undone rain is not written', disk(museum, 'raining') === 'false');
  check('The page reads the world again: Survival is what it has', (await mode.getByRole('radio', { name: 'Survival' }).getAttribute('aria-checked').catch(() => null)) !== 'false');
  const list = run('backups', museum).stdout;
  check('The world was backed up before the change', /Before the first change/.test(list), list.trim().split('\n').length + ' backups');
  const verified = run('verify', museum);
  check('The world verifies after saving', verified.status === 0, verified.stdout.trim().split('\n').pop());

  // Back with a change waiting asks first.
  await pageEl.locator('.world-data-link', { hasText: 'General' }).click();
  await mode.getByRole('radio', { name: 'Adventure' }).click();
  await pageEl.getByRole('button', { name: 'Library', exact: true }).click();
  const confirm = page.getByRole('alertdialog');
  check('Going back with a change waiting asks first', await confirm.isVisible().catch(() => false));
  await confirm.getByRole('button', { name: 'Discard and go back' }).click();
  await page.waitForSelector('[data-world]', { timeout: 20000 });
  check('Discarding goes back and writes nothing', disk(museum, 'game_mode') === '0');

  // ----- From the world view: a 26.3 world, its time in world_clocks.dat.
  await page.locator(`[data-world$="26.3"]`).first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await page.getByRole('button', { name: /^World data/ }).click();
  await pageEl.locator('.world-data-card').first().waitFor({ timeout: 20000 });
  const time = pageEl.getByRole('textbox', { name: 'Time of day' });
  await time.fill('6000');
  await time.press('Enter');
  check('The clock reads noon', (await pageEl.getByText(/12:00 on day 1/).count()) === 1);
  await resize(page, 1280, 720);
  await shot('general-1280x720');
  // Nothing of a card is cut off: every row fits inside its card.
  const clipped = await pageEl.locator('.world-data-card').evaluateAll((cards) =>
    cards.flatMap((c) => [...c.querySelectorAll('.segmented, input')].filter((e) => e.getBoundingClientRect().right > c.getBoundingClientRect().right + 0.5).map((e) => e.getAttribute('aria-label') ?? e.className)),
  );
  check('At 1280 by 720 every control fits inside its card', clipped.length === 0, clipped.join(', '));
  await resize(page, 1440, 900);
  await pageEl.getByRole('button', { name: 'Show in view' }).click();
  await page.waitForTimeout(800);
  check('Show in view hides the page over the view', (await page.locator('.world-view-data').isHidden()));
  const toolbarBadge = await page.getByRole('button', { name: /^World data/ }).innerText();
  check('The change waits, counted on the World data button', /1 not saved/.test(toolbarBadge), toolbarBadge.replace(/\s+/g, ' '));
  await page.waitForFunction(() => document.querySelector('.world-view-canvas')?.dataset.pending === '0', null, { timeout: 120000, polling: 'raf' }).catch(() => {});
  await shot('spawn-marker');
  await page.getByRole('button', { name: /^World data/ }).click();
  check('Opened again, the change is still there', (await pageEl.locator('.world-data-list li').count()) === 1);
  await page.keyboard.press('Control+s');
  await pageEl.locator('.world-data-saved').waitFor({ timeout: 30000 });
  check('On disk: time of day 6000, in world_clocks.dat', disk(modern, 'day_time') === '6000' && /day_time\s+6000\s+data\/minecraft\/world_clocks\.dat/.test(run('data', modern).stdout));
  check('Ctrl+S on the page saved no block edits: none were staged', /No unsaved changes/.test(await page.locator('.world-view-edit-state .badge').innerText()));
  await pageEl.getByRole('button', { name: 'World', exact: true }).click();
  check('Back returns to the view', await page.locator('.world-view-data').isHidden());
  const verifiedModern = run('verify', modern);
  check('The 26.3 world verifies after saving', verifiedModern.status === 0, verifiedModern.stdout.trim().split('\n').pop());

  // ----- A player: the host of a 1.21.11 world, kept in level.dat with the world's settings.
  await page.getByRole('button', { name: 'Library', exact: true }).click();
  await page.waitForSelector('[data-world]', { timeout: 20000 });
  await page.locator(`[data-world$="New World"]`).first().click();
  await page.getByRole('button', { name: 'World data', exact: true }).click();
  await pageEl.locator('.world-data-card').first().waitFor({ timeout: 20000 });
  const playerLink = pageEl.locator('.world-data-link', { hasText: 'Host player' });
  check('The players are listed, the host first', (await pageEl.locator('.world-data-link').nth(2).innerText()).includes('Host player'));
  await pageEl.getByRole('radiogroup', { name: 'Difficulty' }).getByRole('radio', { name: 'Hard' }).click();
  await playerLink.click();
  await pageEl.locator('.world-data-slot').first().waitFor({ timeout: 20000 });
  const icons = await pageEl.locator('.world-data-slot .block-icon').first().waitFor({ timeout: 60000 }).then(() => true, () => false);
  check('Items are drawn from the game files', icons);
  await pageEl.getByRole('radiogroup', { name: 'Player game mode' }).getByRole('radio', { name: 'Survival' }).click();
  const health = pageEl.getByRole('textbox', { name: 'Health' });
  await health.fill('7.5');
  await health.press('Enter');
  await pageEl.getByRole('button', { name: /^Hotbar slot 5: Iron Nautilus Armor/ }).click();
  await pageEl.getByRole('button', { name: 'Take out' }).click();
  check('The taken item shows as taken out', /taken out when saved/.test((await pageEl.getByRole('button', { name: /^Hotbar slot 5:/ }).getAttribute('aria-label')) ?? ''));
  // An item put in an empty slot through the picker: more than a stack holds is held to the stack.
  await pageEl.getByRole('button', { name: /^Hotbar slot 9: empty/ }).dblclick();
  const picker = page.getByRole('dialog', { name: /^Put an item in Hotbar slot 9/ });
  await picker.waitFor({ timeout: 20000 });
  await picker.getByRole('textbox', { name: 'Find an item' }).fill('ender pearl');
  await picker.getByRole('option', { name: /Ender Pearl/ }).first().click();
  const amount = picker.getByRole('textbox', { name: 'Count' });
  await amount.fill('20');
  await amount.press('Enter');
  check('The picker holds a count to the stack size', (await amount.inputValue()) === '16', await amount.inputValue());
  await picker.locator('.item-picker-row .block-icon:not(.empty)').first().waitFor({ timeout: 60000 }).catch(() => {});
  await shot('item-picker');
  await picker.getByRole('button', { name: 'Put in' }).click();
  check('The slot shows the stack put in', /^Hotbar slot 9: Ender Pearl, 16, put in when saved$/.test((await pageEl.getByRole('button', { name: /^Hotbar slot 9:/ }).getAttribute('aria-label')) ?? ''));
  // A count changed on a stack the world has.
  await pageEl.getByRole('button', { name: /^Hotbar slot 1: Small Dripleaf/ }).click();
  const stackCount = pageEl.getByRole('textbox', { name: 'Count' });
  await stackCount.fill('32');
  await stackCount.press('Enter');
  check('The count waits as a change', /count changed when saved/.test((await pageEl.getByRole('button', { name: /^Hotbar slot 1:/ }).getAttribute('aria-label')) ?? ''));
  check('A setting and five player changes wait together', /^6 changes not saved$/.test(await badge()), await badge());
  await shot('player-items');
  await page.keyboard.press('Control+s');
  // Saved, or why not.
  await pageEl.locator('.world-data-saved, .world-data-changes .world-data-error').first().waitFor({ timeout: 30000 });
  const said = await pageEl.locator('.world-data-saved, .world-data-changes .world-data-error').first().innerText();
  check('Saving says so', /Saved 6 changes into the world/.test(said), said);
  const host = run('player', hosted, 'host').stdout;
  check('On disk: the host plays Survival', /^game_mode\s+0\b/m.test(host));
  check('On disk: the host has 7.5 health', /^health\s+7\.5\b/m.test(host));
  check('On disk: hotbar slot 5 is empty, the other items kept', !/^inventory\s+4\s/m.test(host) && /^inventory\s+7\s+minecraft:saddle/m.test(host));
  check('On disk: 16 ender pearls in hotbar slot 9', /^inventory\s+8\s+minecraft:ender_pearl\s+16\b/m.test(host));
  check('On disk: 32 small dripleaf in hotbar slot 1', /^inventory\s+0\s+minecraft:small_dripleaf\s+32\b/m.test(host));
  check('On disk: the difficulty is hard, in the same level.dat', disk(hosted, 'difficulty') === 'hard');
  check('The world verifies after saving', run('verify', hosted).status === 0);

  // The marks: from the view, the host and the spawn are marked while the page is looked from.
  await pageEl.getByRole('button', { name: 'Library', exact: true }).click();
  await page.waitForSelector('[data-world]', { timeout: 20000 });
  await page.locator(`[data-world$="New World"]`).first().click();
  await page.locator('.details-open').click();
  await page.waitForFunction(() => /[1-9][\d.,]* faces/.test(document.querySelector('.world-view-status')?.textContent ?? ''), null, { timeout: 180000 });
  await page.getByRole('button', { name: /^World data/ }).click();
  await pageEl.locator('.world-data-link', { hasText: 'Host player' }).click();
  await pageEl.getByRole('button', { name: 'Show in view' }).click();
  const settled = () => page.waitForFunction(() => document.querySelector('.world-view-canvas')?.dataset.pending === '0', null, { timeout: 120000, polling: 'raf' }).catch(() => {});
  await settled();
  await page.waitForTimeout(600);
  const marked = (await page.screenshot()).toString('base64');
  await shot('player-marker');
  await page.getByRole('button', { name: /^World data/ }).click();
  await pageEl.getByRole('button', { name: 'World', exact: true }).click();
  await page.waitForTimeout(600);
  const unmarked = (await page.screenshot()).toString('base64');
  const differ = await differingPixels(page, marked, unmarked);
  check('The marks show while looking from World data, and go with Back', differ > 40, `${differ} pixels`);
  check('No console errors', consoleErrors.length === 0, consoleErrors.slice(0, 3).join(' | '));
} finally {
  await harness.close();
  rmSync(saves, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}

const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length} of ${results.length} passed`);
process.exit(failed.length === 0 ? 0 : 1);
