// Whether a newer Cubit is out, in the built app, asked of a server of this
// check's own in place of GitHub.
//
// Starting, the app asks once and tells of the newer version in the status
// bar; started again the same day it does not ask, and still tells. With the
// daily question turned off in About it does not ask at all. Asked by hand,
// About says the version is the latest, or why there was no answer. The
// request carries nothing but the question.
//
//   node scripts/updates-check.mjs [output folder]
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import os from 'node:os';
import path from 'node:path';

import { launchApp, resize, stepDone } from './harness.mjs';

const out = path.resolve(process.argv[2] ?? path.join(os.tmpdir(), 'cubit-updates-check'));
mkdirSync(out, { recursive: true });
const results = [];
const check = (name, ok, detail = '') => {
  results.push(ok);
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail ? `  (${detail})` : ''}`);
  stepDone(name);
};

const version = JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8')).version;
let asked = [];
let answer = { status: 200, body: { tag_name: 'v99.1.0' } };
const server = createServer((req, res) => {
  asked.push({ url: req.url, headers: req.headers });
  res.writeHead(answer.status, { 'Content-Type': 'application/json' }).end(JSON.stringify(answer.body));
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const CUBIT_RELEASES_URL = `http://127.0.0.1:${server.address().port}/latest`;
const saves = mkdtempSync(path.join(os.tmpdir(), 'cubit-updates-saves-'));

/** One run of the app with its settings, which are returned as it leaves them. */
async function run(settings, steps) {
  asked = [];
  const harness = await launchApp({ saves, settings, env: { CUBIT_RELEASES_URL }, stallSeconds: 120 });
  const { page, userData } = harness;
  try {
    await resize(page, 1600, 900);
    await page.locator('.statusbar').waitFor({ timeout: 20000 });
    await page.waitForTimeout(1500);
    await steps(page);
    return JSON.parse(readFileSync(path.join(userData, 'settings.json'), 'utf8'));
  } finally {
    await harness.close();
  }
}
const told = (page) => page.locator('.statusbar-update').innerText({ timeout: 1000 }).catch(() => null);
const status = async (page) => (await page.locator('.about-update [role="status"]').innerText()).trim();
const openAbout = async (page) => {
  await page.locator('.statusbar-about').last().click();
  await page.locator('.about-update').waitFor();
};

try {
  const first = await run({ sources: [] }, async (page) => {
    check('It asks once as it starts', asked.length === 1, `${asked.length} requests`);
    check('The status bar tells of the newer version', (await told(page)) === 'Cubit 99.1.0 is available', String(await told(page)));
    const sent = JSON.stringify(asked[0]?.headers ?? {});
    check('The request names no user, folder or computer', !sent.toLowerCase().includes(os.userInfo().username.toLowerCase()) && !sent.includes(os.hostname()) && asked[0]?.url === '/latest', sent.slice(0, 160));
    await openAbout(page);
    check('About offers its page', (await status(page)) === 'Cubit 99.1.0 is available.' && (await page.getByRole('button', { name: 'Open its page' }).isVisible()));
    await page.screenshot({ path: path.join(out, 'available.png') });
  });
  await run(first, async (page) => {
    check('Started again the same day it does not ask, and still tells', asked.length === 0 && (await told(page)) !== null);
    await openAbout(page);
    await page.locator('.about-update input').click();
    await page.waitForTimeout(400);
    check('Turned off, the setting is kept', !(await page.locator('.about-update input').isChecked()));
  });
  await run({ ...first, updateCheck: false, updateCheckedAt: 0, updateLatest: version }, async (page) => {
    check('Turned off it never asks by itself', asked.length === 0 && (await told(page)) === null);
    answer = { status: 200, body: { tag_name: `v${version}` } };
    await openAbout(page);
    await page.getByRole('button', { name: 'Check for updates' }).click();
    await page.waitForTimeout(800);
    check('Asked by hand it says this is the latest', asked.length === 1 && (await status(page)) === 'This is the latest version.', await status(page));
    answer = { status: 500, body: {} };
    await page.getByRole('button', { name: 'Check for updates' }).click();
    await page.waitForTimeout(800);
    check('Without an answer it says why', (await status(page)) === 'GitHub answered with error 500. Try again later.', await status(page));
    await page.screenshot({ path: path.join(out, 'problem.png') });
  });
} finally {
  server.close();
  rmSync(saves, { recursive: true, force: true });
}
console.log(`${results.filter(Boolean).length} of ${results.length} passed`);
process.exit(results.every(Boolean) ? 0 : 1);
