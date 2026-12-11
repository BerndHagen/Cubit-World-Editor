// Draws the window icon from the mark's own geometry (src/lib/mark.ts):
// resources/icon.ico with 16 to 256 px images, and resources/icon.png at
// 256 px for platforms that take a PNG. Each size is drawn from the vector
// by Electron's renderer, not scaled down from a larger picture: the flat
// mark up to 32 px, the textured one from 40 px, as markStyleFor says.
// It also writes images/cubit-logo.svg, the textured mark the README shows.
//
//   node scripts/icon/make-icon.mjs
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { MARK_VIEWBOX, markStyleFor, markSvg } from '../../src/lib/mark.ts';

const here = path.dirname(fileURLToPath(import.meta.url));
const app = path.join(here, '..', '..');
const SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256];

/** Each size's SVG, in the style that size calls for. */
const svgFor = (size) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${MARK_VIEWBOX}" shape-rendering="geometricPrecision">${markSvg(markStyleFor(size))}</svg>`;

const temp = mkdtempSync(path.join(os.tmpdir(), 'cubit-icon-'));
try {
  writeFileSync(path.join(temp, 'job.json'), JSON.stringify({ svgs: Object.fromEntries(SIZES.map((s) => [s, svgFor(s)])), sizes: SIZES, out: temp }));
  const electron = createRequire(import.meta.url)('electron');
  const run = spawnSync(electron, [path.join(here, 'render.cjs'), path.join(temp, 'job.json')], { stdio: 'inherit' });
  if (run.status !== 0) throw new Error(`the renderer exited with ${run.status}`);
  const images = SIZES.map((size) => ({ size, png: readFileSync(path.join(temp, `${size}.png`)) }));
  writeFileSync(path.join(app, 'resources', 'icon.ico'), ico(images));
  writeFileSync(path.join(app, 'resources', 'icon.png'), images.at(-1).png);
  const logoDir = path.join(app, '..', 'images');
  mkdirSync(logoDir, { recursive: true });
  writeFileSync(path.join(logoDir, 'cubit-logo.svg'), `${svgFor(256)}\n`);
  console.log(`resources/icon.ico (${SIZES.join(', ')} px), resources/icon.png (256 px) and images/cubit-logo.svg`);
} finally {
  rmSync(temp, { recursive: true, force: true });
}

/** An ICO file holding PNG images (allowed since Windows Vista). */
function ico(images) {
  const header = Buffer.alloc(6 + 16 * images.length);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(images.length, 4);
  let offset = header.length;
  images.forEach(({ size, png }, i) => {
    const e = 6 + 16 * i;
    header.writeUInt8(size >= 256 ? 0 : size, e);
    header.writeUInt8(size >= 256 ? 0 : size, e + 1);
    header.writeUInt8(0, e + 2);
    header.writeUInt8(0, e + 3);
    header.writeUInt16LE(1, e + 4);
    header.writeUInt16LE(32, e + 6);
    header.writeUInt32LE(png.length, e + 8);
    header.writeUInt32LE(offset, e + 12);
    offset += png.length;
  });
  return Buffer.concat([header, ...images.map((i) => i.png)]);
}
