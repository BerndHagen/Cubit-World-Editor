/**
 * The editing interface's logic, without React or the GPU: selections,
 * patterns and masks as the inspector holds them, turned into operations.
 */
import type { Dimension, EditOperation, PatternEntry, RegionSpec } from '../shared/api';
import { formatCount } from './format.ts';

export type Vec3 = [number, number, number];

/** Two corners as picked: the second is absent until it is picked. */
export interface Corners {
  a: Vec3;
  b: Vec3 | null;
}

/** A box, both corners included, min below max on every axis. */
export interface Box {
  min: Vec3;
  max: Vec3;
}

export function boxOf(corners: Corners): Box {
  const b = corners.b ?? corners.a;
  return {
    min: [0, 1, 2].map((i) => Math.min(corners.a[i]!, b[i]!)) as Vec3,
    max: [0, 1, 2].map((i) => Math.max(corners.a[i]!, b[i]!)) as Vec3,
  };
}

export function boxSize(box: Box): Vec3 {
  return [0, 1, 2].map((i) => box.max[i]! - box.min[i]! + 1) as Vec3;
}

export function boxVolume(box: Box): number {
  return boxSize(box).reduce((a, b) => a * b, 1);
}

/** The chunks a box touches. */
export function boxChunks(box: Box): number {
  const span = (lo: number, hi: number) => Math.floor(hi / 16) - Math.floor(lo / 16) + 1;
  return span(box.min[0], box.max[0]) * span(box.min[2], box.max[2]);
}

/** A block id or state as typed: `stone`, `minecraft:stone`, `oak_log[axis=x]`; spaces are ignored. */
const BLOCK = /^([a-z0-9_.-]+:)?[a-z0-9_./-]+(\[[a-z0-9_]+=[a-z0-9_]+(,[a-z0-9_]+=[a-z0-9_]+)*\])?$/;

export function normaliseBlock(text: string): string {
  return text.replace(/\s+/g, '').toLowerCase();
}

export function isBlock(text: string): boolean {
  return BLOCK.test(normaliseBlock(text));
}

/** A pattern row as edited: the weight is text so that a half-typed number stays. */
export interface PatternRow {
  block: string;
  weight: string;
}

/** Why a pattern cannot be used, or null when it can. */
export function patternProblem(rows: readonly PatternRow[]): string | null {
  const used = rows.filter((r) => r.block.trim() !== '');
  if (used.length === 0) return 'Add a block to the pattern.';
  for (const r of used) {
    if (!isBlock(r.block)) return `"${r.block.trim()}" is not a block, such as stone or oak_log[axis=x].`;
    if (!/^\d+$/.test(r.weight.trim())) return `The weight of ${normaliseBlock(r.block)} must be a whole number.`;
  }
  if (used.every((r) => Number(r.weight) === 0)) return 'At least one block needs a weight above zero.';
  return null;
}

export function patternEntries(rows: readonly PatternRow[]): PatternEntry[] {
  return rows
    .filter((r) => r.block.trim() !== '')
    .map((r) => ({ block: normaliseBlock(r.block), weight: Number(r.weight) }));
}

/** Each block's share of the pattern, as a whole percentage. */
export function shares(rows: readonly PatternRow[]): number[] {
  const weights = rows.map((r) => (r.block.trim() && /^\d+$/.test(r.weight.trim()) ? Number(r.weight) : 0));
  const total = weights.reduce((a, b) => a + b, 0);
  return weights.map((w) => (total ? Math.round((100 * w) / total) : 0));
}

/** A list of blocks as typed, `stone, oak_log[axis=y]`: commas inside brackets do not split. */
export function maskItems(text: string): string[] {
  const out: string[] = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (c === '[') depth++;
    else if (c === ']') depth--;
    else if (c === ',' && depth === 0) {
      out.push(text.slice(start, i));
      start = i + 1;
    }
  }
  out.push(text.slice(start));
  return out.map(normaliseBlock).filter((s) => s !== '');
}

/** Why a list of blocks (what hollowing fills with, what a move leaves) is not one; null when it is. */
export function blocksProblem(text: string): string | null {
  const items = maskItems(text);
  if (items.length === 0) return 'Name the blocks.';
  const bad = items.find((i) => !isBlock(i));
  return bad ? `"${bad}" is not a block, such as stone or oak_log[axis=y].` : null;
}

/**
 * A mask field's text as the core takes it: one mask in WorldEdit's mask
 * language (`stone,dirt`, `##logs !birch_log`, `>grass_block`, `=y<64`),
 * which the core reads and checks; null when the field is empty.
 */
export function maskList(text: string): string[] | null {
  const t = text.trim();
  return t ? [t] : null;
}

/** A mask as names show it: as typed, without `minecraft:`. */
export function maskLabel(text: string): string {
  return text.trim().replace(/\s+/g, ' ').replace(/minecraft:/g, '');
}

/** Why a mask's text is not a mask of the open world, as the core says; null when it is or while it is asked. */
export type MaskCheck = (text: string) => string | null;

/** What the inspector does with the selection: fill or replace with a pattern, smooth its ground, lay blocks on it, stack or move it, or paste the clipboard. */
export type Mode = 'fill' | 'replace' | 'smooth' | 'overlay' | 'hollow' | 'naturalize' | 'fluids' | 'delete' | 'restore' | 'place' | 'terrain' | 'biome' | 'formula' | 'script' | 'stack' | 'revolve' | 'move' | 'paste';
/** The modes that set blocks to a pattern. */
export type FillMode = 'fill' | 'replace';

/** The history's name for an operation, short enough for one row. */
export function operationName(mode: FillMode, rows: readonly PatternRow[], mask: string): string {
  const entries = patternEntries(rows);
  const short = (b: string) => b.replace(/^minecraft:/, '');
  const p = shares(rows.filter((r) => r.block.trim() !== ''));
  const pattern =
    entries.length === 1 ? short(entries[0]!.block) : entries.map((e, i) => `${p[i]}% ${short(e.block)}`).join(', ');
  return mode === 'fill' ? `Fill with ${pattern}` : `Replace ${maskLabel(mask)} with ${pattern}`;
}

/** A fill or replace over `box`, or over `region` within it when the selection is not a box. */
export function operation(mode: FillMode, dimension: Dimension, box: Box, rows: readonly PatternRow[], mask: string, region?: RegionSpec | null): EditOperation {
  return {
    name: operationName(mode, rows, mask),
    dimension,
    from: box.min,
    to: box.max,
    pattern: patternEntries(rows),
    mask: mode === 'replace' ? maskList(mask) : null,
    ...(region && region.kind !== 'box' ? { region } : {}),
  };
}

/** The columns to draw again after chunks changed: each and its eight neighbours, whose faces and shading border on it. */
export function columnsToRedraw(changed: readonly { x: number; z: number }[]): [number, number][] {
  const seen = new Set<string>();
  const out: [number, number][] = [];
  for (const c of changed) {
    for (let dz = -1; dz <= 1; dz++) {
      for (let dx = -1; dx <= 1; dx++) {
        const key = `${c.x + dx},${c.z + dz}`;
        if (!seen.has(key)) {
          seen.add(key);
          out.push([c.x + dx, c.z + dz]);
        }
      }
    }
  }
  return out;
}

/** A block entity type as a plural noun: `minecraft:chest` "chests", `minecraft:chiseled_bookshelf` "chiseled bookshelves". */
function pluralBlock(id: string, n: number): string {
  const name = id.replace(/^[a-z0-9_.-]+:/, '').replace(/_/g, ' ');
  if (n === 1) return name;
  if (name.endsWith('shelf')) return `${name.slice(0, -1)}ves`;
  return /(s|x|ch|sh)$/.test(name) ? `${name}es` : `${name}s`;
}

/** What an edit leaves out because the world's Minecraft does not have it, the most first: "40 kelp, 2 tridents"; `most` kinds, the rest counted. */
export function absentText(absent: readonly { id: string; count: number }[], most = Infinity): string {
  const parts = [...absent]
    .sort((a, b) => b.count - a.count || a.id.localeCompare(b.id))
    .map(({ id, count }) => {
      // The core's words, with which Minecraft lacks it in brackets: `name of a minecraft:pig (...)`.
      const what = id.replace(/ \([^)]*\)$/, '');
      const plain = what.replace(/minecraft:/g, '').replace(/_/g, ' ');
      return `${formatCount(count)} × ${plain}`;
    });
  if (parts.length <= most) return parts.join(', ');
  return `${parts.slice(0, most).join(', ')} and ${formatCount(parts.length - most)} more kinds`;
}

/** The block entities an operation removes, in words, most first: "2 chests and 1 sign"; empty for none. */
export function removedText(removed: readonly { id: string; count: number }[]): string {
  const parts = [...removed].sort((a, b) => b.count - a.count || a.id.localeCompare(b.id)).map((r) => `${formatCount(r.count)} ${pluralBlock(r.id, r.count)}`);
  if (parts.length <= 1) return parts.join('');
  return `${parts.slice(0, -1).join(', ')} and ${parts[parts.length - 1]}`;
}
