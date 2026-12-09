/**
 * Places in a world: where the camera is, going to coordinates, the spawn
 * and players, bookmarks kept per world, and the chunk grid around the
 * camera.
 */
import type { Dimension, PlayerInfo } from '../shared/api';
import type { Vec3 } from './edit.ts';
import { EYE_HEIGHT, viewStartFor } from './players.ts';

/** A place to go: where the camera stands and which way it looks (radians, the view's yaw and pitch). */
export interface Place {
  dimension: Dimension;
  position: Vec3;
  yaw: number;
  pitch: number;
}

export interface Bookmark extends Place {
  id: string;
  name: string;
}

const KEY = (folder: string) => `cubit.bookmarks:${folder}`;
const NAME_MAX = 80;
const BOOKMARKS_MAX = 500;

const isNumber = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);
const isDimension = (v: unknown): v is Dimension => v === 'overworld' || v === 'nether' || v === 'end';

/** The world's bookmarks as stored; entries that do not read as bookmarks are left out. */
export function loadBookmarks(storage: Pick<Storage, 'getItem'>, folder: string): Bookmark[] {
  try {
    const raw = JSON.parse(storage.getItem(KEY(folder)) ?? '[]') as unknown;
    if (!Array.isArray(raw)) return [];
    return raw
      .filter(
        (b): b is Bookmark =>
          b !== null &&
          typeof b === 'object' &&
          typeof b.id === 'string' &&
          typeof b.name === 'string' &&
          isDimension(b.dimension) &&
          Array.isArray(b.position) &&
          b.position.length === 3 &&
          b.position.every(isNumber) &&
          isNumber(b.yaw) &&
          isNumber(b.pitch),
      )
      .slice(0, BOOKMARKS_MAX);
  } catch {
    return [];
  }
}

export function saveBookmarks(storage: Pick<Storage, 'setItem'>, folder: string, list: readonly Bookmark[]): void {
  storage.setItem(KEY(folder), JSON.stringify(list));
}

/** The first "Place n" no bookmark is called. */
export function nextName(list: readonly Bookmark[]): string {
  const taken = new Set(list.map((b) => b.name));
  let n = list.length + 1;
  while (taken.has(`Place ${n}`)) n++;
  return `Place ${n}`;
}

/** A bookmark of a place, named `name` or the next free "Place n". */
export function addBookmark(list: readonly Bookmark[], place: Place, id: string, name?: string): Bookmark[] {
  const trimmed = name?.trim().slice(0, NAME_MAX);
  const position = place.position.map((v) => Math.round(v * 100) / 100) as Vec3;
  return [...list, { ...place, position, id, name: trimmed || nextName(list) }].slice(-BOOKMARKS_MAX);
}

export function renameBookmark(list: readonly Bookmark[], id: string, name: string): Bookmark[] {
  const trimmed = name.trim().slice(0, NAME_MAX);
  return trimmed ? list.map((b) => (b.id === id ? { ...b, name: trimmed } : b)) : [...list];
}

export function removeBookmark(list: readonly Bookmark[], id: string): Bookmark[] {
  return list.filter((b) => b.id !== id);
}

const COMPASS = ['north', 'north-west', 'west', 'south-west', 'south', 'south-east', 'east', 'north-east'] as const;

/** Which way the camera faces, to an eighth: the view's yaw 0 faces north and grows towards the west. */
export function facing(yaw: number): (typeof COMPASS)[number] {
  const eighth = Math.round(yaw / (Math.PI / 4));
  return COMPASS[((eighth % 8) + 8) % 8]!;
}

/** The chunk a block position is in. */
export const chunkOf = (x: number, z: number): [number, number] => [Math.floor(x / 16), Math.floor(z / 16)];

/** The region file that stores the chunk holding a block position, such as `r.-1.0.mca`. */
export const regionFile = (x: number, z: number): string => `r.${Math.floor(x / 512)}.${Math.floor(z / 512)}.mca`;

/** A span of game ticks (20 a second) in words: "45 s", "12 min", "3 h 4 min", "2 days 3 h". */
export function duration(ticks: number): string {
  const s = Math.floor(ticks / 20);
  if (s < 60) return `${s} s`;
  const min = Math.floor(s / 60);
  if (min < 60) return `${min} min`;
  const h = Math.floor(min / 60);
  if (h < 24) return min % 60 ? `${h} h ${min % 60} min` : `${h} h`;
  const days = Math.floor(h / 24);
  return h % 24 ? `${days} ${days === 1 ? 'day' : 'days'} ${h % 24} h` : `${days} ${days === 1 ? 'day' : 'days'}`;
}

/**
 * Coordinates as typed for going there: x and z whole or decimal, y left
 * empty to land on the ground. Null with a reason when they cannot be used.
 */
export function parseGoTo(x: string, y: string, z: string): { x: number; y: number | null; z: number } | { problem: string } {
  const num = (s: string) => (/^\s*-?\d+(\.\d+)?\s*$/.test(s) ? Number(s) : NaN);
  const [px, pz] = [num(x), num(z)];
  if (!Number.isFinite(px) || !Number.isFinite(pz)) return { problem: 'Type X and Z, such as 120 and -48.' };
  if (Math.abs(px) > 30_000_000 || Math.abs(pz) > 30_000_000) return { problem: 'The world ends 30 million blocks out.' };
  if (y.trim() === '') return { x: px, y: null, z: pz };
  const py = num(y);
  if (!Number.isFinite(py) || Math.abs(py) > 4096) return { problem: 'Y is a height such as 64, or empty for the ground.' };
  return { x: px, y: py, z: pz };
}

/** The camera at a block column's centre, eyes above its highest block (or at `y` when given). */
export function standingAt(x: number, z: number, top: number | null, y: number | null, fallback: number): Vec3 {
  const eyes = y ?? (top !== null ? top + 1 + EYE_HEIGHT : fallback);
  const centre = (v: number) => (Number.isInteger(v) ? v + 0.5 : v);
  return [centre(x), eyes, centre(z)];
}

/** The world's spawn as a place: standing on it, looking south as a new player does. */
export function spawnPlace(spawn: Vec3 | undefined): Place | null {
  if (!spawn) return null;
  return { dimension: 'overworld', position: [spawn[0] + 0.5, spawn[1] + EYE_HEIGHT, spawn[2] + 0.5], yaw: Math.PI, pitch: 0 };
}

/** A player's place: their eyes, looking where they looked; null without one the view shows. */
export function playerPlace(p: PlayerInfo): Place | null {
  return viewStartFor(p);
}

/**
 * The chunk grid around a chunk, as line segments from `lo` to `hi`: an
 * upright at every chunk corner within `radius` chunks, those on a region
 * file's border apart, and the camera's own chunk ringed at every section
 * (16 blocks), as the game's chunk borders show it.
 */
export function gridLines(cx: number, cz: number, radius: number, lo: number, hi: number): { chunks: Vec3[]; regions: Vec3[]; sections: Vec3[] } {
  const chunks: Vec3[] = [];
  const regions: Vec3[] = [];
  for (let dz = -radius; dz <= radius + 1; dz++) {
    for (let dx = -radius; dx <= radius + 1; dx++) {
      const [x, z] = [(cx + dx) * 16, (cz + dz) * 16];
      const onRegion = x % 512 === 0 || z % 512 === 0;
      (onRegion ? regions : chunks).push([x, lo, z], [x, hi, z]);
    }
  }
  const sections: Vec3[] = [];
  const [x0, z0, x1, z1] = [cx * 16, cz * 16, cx * 16 + 16, cz * 16 + 16];
  for (let y = Math.ceil(lo / 16) * 16; y <= hi; y += 16) {
    sections.push([x0, y, z0], [x1, y, z0], [x1, y, z0], [x1, y, z1], [x1, y, z1], [x0, y, z1], [x0, y, z1], [x0, y, z0]);
  }
  return { chunks, regions, sections };
}
