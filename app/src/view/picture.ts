/**
 * Tight framing for structure pictures. A box fitted by its corners leaves
 * room wherever the structure does not reach them, as under a pitched
 * roof, so a picture is drawn once, measured here, and drawn again cropped
 * to what was drawn.
 */

/** How far a pixel may differ from the ground, summed over R, G and B, and still count as ground. */
const GROUND_TOLERANCE = 9;

/**
 * Where an RGBA image of `width` x `height` differs from `ground` (RGB, 0
 * to 255): left, bottom, right and top in normalised device coordinates
 * (-1 to 1, y up), outer pixel edges included. Null when nothing differs.
 */
export function drawnBounds(rgba: Uint8ClampedArray | Uint8Array, width: number, height: number, ground: readonly [number, number, number]): [number, number, number, number] | null {
  let [x0, y0, x1, y1] = [width, height, -1, -1];
  for (let y = 0; y < height; y++) {
    const row = y * width * 4;
    for (let x = 0; x < width; x++) {
      const i = row + x * 4;
      if (Math.abs(rgba[i]! - ground[0]) + Math.abs(rgba[i + 1]! - ground[1]) + Math.abs(rgba[i + 2]! - ground[2]) <= GROUND_TOLERANCE) continue;
      if (x < x0) x0 = x;
      if (x > x1) x1 = x;
      if (y < y0) y0 = y;
      if (y > y1) y1 = y;
    }
  }
  if (x1 < 0) return null;
  return [(x0 / width) * 2 - 1, 1 - ((y1 + 1) / height) * 2, ((x1 + 1) / width) * 2 - 1, 1 - (y0 / height) * 2];
}

/**
 * The framing that shows `crop` (left, bottom, right, top in the device
 * coordinates of a framing of `halfWidth` x `halfHeight` blocks) as large
 * as the frame allows with `margin` around it: its shift from the old
 * centre in the view's right and up directions, in blocks, and its half
 * extents.
 */
export function cropFraming(crop: readonly [number, number, number, number], halfWidth: number, halfHeight: number, margin: number) {
  const [l, b, r, t] = crop;
  const aspect = halfWidth / halfHeight;
  const across = ((r - l) / 2) * halfWidth;
  const tall = ((t - b) / 2) * halfHeight;
  const half = Math.max(across, tall * aspect, 0.5) * margin;
  return { right: ((l + r) / 2) * halfWidth, up: ((b + t) / 2) * halfHeight, halfWidth: half, halfHeight: half / aspect };
}
