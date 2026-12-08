/**
 * Pasting the clipboard: where its box lands, turned and mirrored, and what
 * the history calls it.
 */
import type { ClipboardInfo, Dimension, PasteOperation } from '../shared/api';
import type { Box, Vec3 } from './edit.ts';

export type Quarters = 0 | 1 | 2 | 3;
export type MirrorChoice = PasteOperation['mirror'];

/** The pasted box's size: x and z swap for a quarter turn. */
export function pastedSize(size: Vec3, quarters: Quarters): Vec3 {
  return quarters % 2 === 1 ? [size[2], size[1], size[0]] : [size[0], size[1], size[2]];
}

/** The box a paste covers, from its lowest corner. */
export function pasteBox(at: Vec3, size: Vec3, quarters: Quarters): Box {
  const s = pastedSize(size, quarters);
  return { min: [...at], max: [at[0] + s[0] - 1, at[1] + s[1] - 1, at[2] + s[2] - 1] };
}

const NORMALS: Record<string, Vec3> = { up: [0, 1, 0], down: [0, -1, 0], north: [0, 0, -1], south: [0, 0, 1], west: [-1, 0, 0], east: [1, 0, 0] };

/**
 * Where to paste for a click on a block's face: on the block next to that
 * face, centred across x and z, standing on it (or hanging below a face
 * seen from beneath).
 */
export function pasteAtClick(block: Vec3, face: string, size: Vec3, quarters: Quarters): Vec3 {
  const n = NORMALS[face] ?? [0, 1, 0];
  const target: Vec3 = [block[0] + n[0], block[1] + n[1], block[2] + n[2]];
  const s = pastedSize(size, quarters);
  const y = face === 'down' ? target[1] - s[1] + 1 : target[1];
  return [target[0] - Math.floor((s[0] - 1) / 2), y, target[2] - Math.floor((s[2] - 1) / 2)];
}

/** Turning keeps the box's centre where it was, as far as whole blocks allow. */
export function turnedAt(at: Vec3, size: Vec3, from: Quarters, to: Quarters): Vec3 {
  const a = pastedSize(size, from);
  const b = pastedSize(size, to);
  return [at[0] + Math.floor((a[0] - b[0]) / 2), at[1], at[2] + Math.floor((a[2] - b[2]) / 2)];
}

const MIRROR_NAME: Record<MirrorChoice, string> = { none: '', north_south: 'mirrored north to south', east_west: 'mirrored east to west' };

/** "Paste 12 x 6 x 9, turned 90°, mirrored north to south". */
export function pasteName(clipboard: ClipboardInfo, quarters: Quarters, mirror: MirrorChoice): string {
  const parts = [`Paste ${clipboard.size.join(' x ')}`];
  if (quarters) parts.push(`turned ${quarters * 90}°`);
  if (mirror !== 'none') parts.push(MIRROR_NAME[mirror]);
  return parts.join(', ');
}

export function pasteOperation(clipboard: ClipboardInfo, dimension: Dimension, at: Vec3, quarters: Quarters, mirror: MirrorChoice, includeAir: boolean): PasteOperation {
  return { name: pasteName(clipboard, quarters, mirror), dimension, at: [...at], quarters, mirror, includeAir };
}

/** Why the clipboard cannot be pasted here yet, or null. */
export function pasteProblem(clipboard: ClipboardInfo | null, at: Vec3 | null, worldDataVersion: number | undefined): string | null {
  if (!clipboard) return 'Copy a box first: select it, then Copy (Ctrl+C).';
  if (worldDataVersion !== undefined && clipboard.dataVersion !== worldDataVersion) {
    return `The copy is from ${clipboard.source}, a world of another game version; Cubit pastes only between worlds of one version.`;
  }
  if (!at) return 'Click a block in the view to paste onto it, or type where.';
  return null;
}
