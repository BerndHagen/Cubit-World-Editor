/**
 * The camera of the library's turning preview: it circles a cut-out of the
 * world at a fixed height and distance, looking at a point above its middle
 * chosen so the cut-out fills the view.
 */
import { forward, multiply, perspective, view } from './math.ts';

/** A cut-out: the block x, z it turns about, the heights it spans, and half its width. */
export interface Cutout {
  center: readonly [number, number];
  floor: number;
  top: number;
  reach: number;
}

export interface OrbitCamera {
  x: number;
  y: number;
  z: number;
  yaw: number;
  pitch: number;
}

/** Turns the camera samples when fitting: enough that no turn between them shows more. */
const FIT_TURNS = 32;
/** The share of the view the cut-out may fill at most, leaving a margin. */
const FILL = 0.92;

/** Where the camera looks (a height above the middle) and from how far. */
export interface Framing {
  lookY: number;
  distance: number;
}

/** The camera looking at the middle at `lookY` from `distance`, from `yaw` and `pitch`. */
export function cameraAt(c: Cutout, framing: Framing, yaw: number, pitch: number): OrbitCamera {
  const [fx, fy, fz] = forward(yaw, pitch);
  const d = framing.distance;
  return { x: c.center[0] - fx * d, y: framing.lookY - fy * d, z: c.center[1] - fz * d, yaw, pitch };
}

/** How far the furthest corner of the cut-out lands from the middle of the view, in device coordinates (1 is the edge). */
export function extent(c: Cutout, camera: OrbitCamera, fovY: number, aspect: number): number {
  const m = multiply(perspective(fovY, aspect, 0.05), view(camera.yaw, camera.pitch));
  let most = 0;
  for (const x of [c.center[0] - c.reach, c.center[0] + c.reach]) {
    for (const y of [c.floor, c.top]) {
      for (const z of [c.center[1] - c.reach, c.center[1] + c.reach]) {
        const p = [x - camera.x, y - camera.y, z - camera.z];
        const clip = [0, 1, 3].map((row) => m[row]! * p[0]! + m[4 + row]! * p[1]! + m[8 + row]! * p[2]! + m[12 + row]!);
        const w = clip[2]!;
        if (w <= 0) return Infinity;
        most = Math.max(most, Math.abs(clip[0]! / w), Math.abs(clip[1]! / w));
      }
    }
  }
  return most;
}

/** The nearest distance at which the cut-out stays in view at every turn, looking at `lookY`. */
export function distanceFor(c: Cutout, lookY: number, pitch: number, fovY: number, aspect: number): number {
  const fits = (distance: number) => {
    for (let i = 0; i < FIT_TURNS; i++) {
      if (extent(c, cameraAt(c, { lookY, distance }, (i / FIT_TURNS) * Math.PI * 2, pitch), fovY, aspect) > FILL) return false;
    }
    return true;
  };
  let near = 1;
  let far = 16;
  while (!fits(far)) far *= 2;
  for (let i = 0; i < 24; i++) {
    const mid = (near + far) / 2;
    if (fits(mid)) far = mid;
    else near = mid;
  }
  return far;
}

/** Steps of the search for the height to look at. */
const LOOK_STEPS = 12;

/** The framing that shows the whole cut-out largest at every turn. */
export function fit(c: Cutout, pitch: number, fovY: number, aspect: number): Framing {
  let lo = c.floor;
  let hi = c.top;
  let best: Framing = { lookY: (lo + hi) / 2, distance: distanceFor(c, (lo + hi) / 2, pitch, fovY, aspect) };
  // The distance needed falls and then rises as the look moves up: narrow in on its low point.
  for (let round = 0; round < 3; round++) {
    const step = (hi - lo) / LOOK_STEPS;
    for (let i = 0; i <= LOOK_STEPS; i++) {
      const lookY = lo + i * step;
      const distance = distanceFor(c, lookY, pitch, fovY, aspect);
      if (distance < best.distance) best = { lookY, distance };
    }
    lo = Math.max(c.floor, best.lookY - step);
    hi = Math.min(c.top, best.lookY + step);
  }
  return best;
}
