// Makes the portable zip from the app electron-builder packed: the app in a
// folder named Cubit, with an empty `data` folder beside Cubit.exe that makes
// it keep its settings, backups and staged edits there (electron/main.ts,
// portableData). The installer has no such folder, so it uses the profile.
//
//   node scripts/portable-zip.mjs        (run by `npm run package`)
//
// The zip is written by Windows' own tar.exe (bsdtar), as a standard zip.
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const appDir = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const release = path.join(appDir, 'release');
const unpacked = path.join(release, 'win-unpacked');
const { version } = JSON.parse(readFileSync(path.join(appDir, 'package.json'), 'utf8'));
const zip = path.join(release, `Cubit-${version}-win-x64.zip`);

if (!existsSync(path.join(unpacked, 'Cubit.exe'))) throw new Error(`No packed app in ${unpacked}: run electron-builder first`);
if (existsSync(path.join(unpacked, 'data'))) throw new Error(`${unpacked} has a data folder: it would ship someone's settings and backups`);

const staging = path.join(release, 'portable');
const folder = path.join(staging, 'Cubit');
rmSync(staging, { recursive: true, force: true });
cpSync(unpacked, folder, { recursive: true });
mkdirSync(path.join(folder, 'data'));
writeFileSync(
  path.join(folder, 'data', 'README.txt'),
  [
    'This folder makes this copy of Cubit portable.',
    '',
    'Cubit keeps everything it writes here, beside Cubit.exe: its settings,',
    'the backups it takes before changing a world, edits not saved yet, and',
    'the pictures and game files it keeps. Copy the whole Cubit folder to',
    'take all of it to another computer.',
    '',
    'Delete this folder to keep them in your Windows user profile instead,',
    'as the installed Cubit does.',
    '',
  ].join('\r\n'),
);

rmSync(zip, { force: true });
const tar = path.join(process.env.SystemRoot ?? 'C:\\Windows', 'System32', 'tar.exe');
const made = spawnSync(tar, ['-a', '-c', '-f', zip, '-C', staging, 'Cubit'], { stdio: 'inherit' });
if (made.status !== 0) throw new Error(`tar.exe failed with ${made.status ?? made.error}`);
rmSync(staging, { recursive: true, force: true });
console.log(`Portable zip: ${zip}`);
