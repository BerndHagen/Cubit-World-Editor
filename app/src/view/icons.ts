/**
 * Block icons for the palette, drawn from the texture array the 3D view
 * already holds: full cubes from above with their top, south and east
 * faces, shaded as the game's inventory shades them; what the game draws
 * with a shape of its own, such as a chest, as its picture; the rest flat.
 * Every icon goes into one sprite sheet, served as an object URL.
 */
import type { PaletteEntry, PaletteLayer } from '../shared/api';

/** The light on each face, as the game's inventory draws a block. */
export const SHADE = { top: 1, south: 0.8, east: 0.6 } as const;

/**
 * One face's pixels: its layers in order, each tinted and laid over the
 * ones before by its alpha, then shaded. `level0` holds every layer of
 * `size` x `size` RGBA one after another.
 */
export function composeFace(level0: Uint8Array, size: number, layers: readonly PaletteLayer[], shade = 1): Uint8ClampedArray {
  const n = size * size;
  const out = new Uint8ClampedArray(n * 4);
  for (const layer of layers) {
    const base = layer.texture * n * 4;
    if (base + n * 4 > level0.length) continue;
    const tr = layer.tint === null ? 1 : ((layer.tint >> 16) & 255) / 255;
    const tg = layer.tint === null ? 1 : ((layer.tint >> 8) & 255) / 255;
    const tb = layer.tint === null ? 1 : (layer.tint & 255) / 255;
    for (let i = 0; i < n; i++) {
      const s = base + i * 4;
      const a = level0[s + 3]! / 255;
      if (a === 0) continue;
      const o = i * 4;
      const below = out[o + 3]! / 255;
      const alpha = a + below * (1 - a);
      const mix = (src: number, dst: number) => (src * a + dst * below * (1 - a)) / alpha;
      out[o] = mix(level0[s]! * tr, out[o]!);
      out[o + 1] = mix(level0[s + 1]! * tg, out[o + 1]!);
      out[o + 2] = mix(level0[s + 2]! * tb, out[o + 2]!);
      out[o + 3] = alpha * 255;
    }
  }
  if (shade !== 1) {
    for (let i = 0; i < n * 4; i += 4) {
      out[i] = out[i]! * shade;
      out[i + 1] = out[i + 1]! * shade;
      out[i + 2] = out[i + 2]! * shade;
    }
  }
  return out;
}

/** The sprite sheet: icon `i` is the cell at column `i % columns`, row `i / columns`. */
export interface IconSheet {
  url: string;
  /** Cell size in sheet pixels; the page shows cells at half that. */
  cell: number;
  columns: number;
  rows: number;
  /** Each block id's cell; blocks with nothing to show have none. */
  index: Map<string, number>;
  /** Each block id's colour from above: its top face's, or its flat icon's, red, green, blue. */
  colors: Map<string, [number, number, number]>;
}

/** The mean of a picture's pixels, each by how solid it is. */
function meanColor(pixels: Uint8ClampedArray): [number, number, number] {
  const sum = [0, 0, 0, 0];
  for (let i = 0; i < pixels.length; i += 4) {
    const a = pixels[i + 3]!;
    for (let c = 0; c < 3; c++) sum[c]! += pixels[i + c]! * a;
    sum[3]! += a;
  }
  const of = (v: number) => Math.round(v / (sum[3] || 1));
  return [of(sum[0]!), of(sum[1]!), of(sum[2]!)];
}

const CELL = 64;
const COLUMNS = 32;

/**
 * Draws every entry's icon. Cubes use the game's inventory projection: the
 * top a diamond, the south face to the left, the east face to the right.
 */
export async function drawIcons(entries: readonly PaletteEntry[], level0: Uint8Array, size: number): Promise<IconSheet> {
  const drawn = entries.filter((e) => e.kind !== 'none');
  const rows = Math.max(1, Math.ceil(drawn.length / COLUMNS));
  const sheet = new OffscreenCanvas(COLUMNS * CELL, rows * CELL);
  const ctx = sheet.getContext('2d')!;
  ctx.imageSmoothingEnabled = false;
  const face = new OffscreenCanvas(size, size);
  const faceCtx = face.getContext('2d')!;
  const put = (pixels: Uint8ClampedArray) => {
    faceCtx.clearRect(0, 0, size, size);
    faceCtx.putImageData(new ImageData(pixels as Uint8ClampedArray<ArrayBuffer>, size, size), 0, 0);
  };
  // The cube within a cell, in cell pixels: top corner, then left, front and right corners.
  const u = CELL / 32;
  const top = [16 * u, 1 * u];
  const left = [1.5 * u, 8.5 * u];
  const front = [16 * u, 16 * u];
  const right = [30.5 * u, 8.5 * u];
  const down = 15 * u;
  const index = new Map<string, number>();
  const colors = new Map<string, [number, number, number]>();
  drawn.forEach((entry, i) => {
    index.set(entry.id, i);
    const x0 = (i % COLUMNS) * CELL;
    const y0 = Math.floor(i / COLUMNS) * CELL;
    // Maps the face's texture so its u axis runs from `o` towards `a` and its v axis towards `b`.
    const quad = (o: number[], a: number[], b: number[]) => {
      ctx.setTransform((a[0]! - o[0]!) / size, (a[1]! - o[1]!) / size, (b[0]! - o[0]!) / size, (b[1]! - o[1]!) / size, x0 + o[0]!, y0 + o[1]!);
      ctx.drawImage(face, 0, 0);
    };
    if (entry.kind === 'cube') {
      put(composeFace(level0, size, entry.top, SHADE.top));
      colors.set(entry.id, meanColor(composeFace(level0, size, entry.top)));
      quad(left, top, front);
      put(composeFace(level0, size, entry.south, SHADE.south));
      quad(left, front, [left[0]!, left[1]! + down]);
      put(composeFace(level0, size, entry.east, SHADE.east));
      quad(front, right, [front[0]!, front[1]! + down]);
    } else if (entry.kind === 'picture' && entry.picture) {
      const pixels = new Uint8ClampedArray(entry.picture);
      colors.set(entry.id, meanColor(pixels));
      ctx.putImageData(new ImageData(pixels, CELL, CELL), x0, y0);
    } else {
      put(composeFace(level0, size, entry.flat));
      colors.set(entry.id, meanColor(composeFace(level0, size, entry.flat)));
      const pad = 4 * u;
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.drawImage(face, x0 + pad, y0 + pad, CELL - 2 * pad, CELL - 2 * pad);
    }
  });
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  const blob = await sheet.convertToBlob({ type: 'image/png' });
  return { url: URL.createObjectURL(blob), cell: CELL, columns: COLUMNS, rows, index, colors };
}
