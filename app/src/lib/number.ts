/**
 * Numbers typed into a field, stepped with the keyboard as number fields do
 * elsewhere: the arrow keys by one, with Shift or the page keys by ten, with
 * Ctrl by a fraction where the field takes one. And three coordinates pasted
 * at once, from what Cubit or the game copies.
 */
import type { Vec3 } from './edit.ts';

export interface StepOptions {
  min?: number | undefined;
  max?: number | undefined;
  /** Places after the point; 0 for whole numbers. */
  decimals?: number | undefined;
  /** What Ctrl with an arrow key steps by in a field with decimals; a tenth unless given. */
  fine?: number | undefined;
  /** Where an empty field starts from. */
  from?: number | undefined;
}

export interface StepKey {
  key: string;
  shiftKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  metaKey: boolean;
}

/** What each field says of its keys in its tooltip. */
export const STEP_HINT = 'Up and Down change it by 1, with Shift by 10';

/** By how much a key steps a number, or null when it does not. */
export function stepOf(e: StepKey, decimals = 0, fine = 0.1): number | null {
  if (e.altKey || e.metaKey) return null;
  const sign = e.key === 'ArrowUp' || e.key === 'PageUp' ? 1 : e.key === 'ArrowDown' || e.key === 'PageDown' ? -1 : 0;
  if (sign === 0) return null;
  if (e.key.startsWith('Page')) return e.ctrlKey || e.shiftKey ? null : sign * 10;
  if (e.ctrlKey) return decimals > 0 && !e.shiftKey ? sign * fine : null;
  return sign * (e.shiftKey ? 10 : 1);
}

/** A number as a field shows it: rounded to its places, without trailing zeros. */
export function numberText(value: number, decimals = 0): string {
  if (decimals === 0) return String(Math.round(value));
  return String(Number(value.toFixed(decimals)));
}

/** The field's text after the key, within its range; null when the key does not step it or the text is no number. */
export function stepText(text: string, e: StepKey, options: StepOptions = {}): string | null {
  const { min = -Infinity, max = Infinity, decimals = 0, fine, from = 0 } = options;
  const by = stepOf(e, decimals, fine);
  if (by === null) return null;
  const t = text.trim();
  if (t !== '' && !/^-?\d+(\.\d+)?$/.test(t)) return null;
  const now = t === '' ? from : Number(t);
  return numberText(Math.max(min, Math.min(max, now + by)), decimals);
}

/** What each kind of whole number of the game's notation can hold, by its suffix. */
const WHOLE: Record<string, bigint> = { b: 127n, s: 32767n, '': 2147483647n, l: 9223372036854775807n };

/** A number in the game's notation (5, 12b, 1.5f) after the key, its suffix and kind kept; null for anything else. */
export function stepNotation(text: string, e: StepKey): string | null {
  const m = /^(-?\d+)(\.\d+)?([bslfd]?)$/i.exec(text.trim());
  if (!m) return null;
  const [, whole, fraction, suffix] = m as unknown as [string, string, string | undefined, string];
  const most = WHOLE[suffix.toLowerCase()];
  // Whole numbers of 64 bits are more than a JavaScript number holds exactly.
  if (!fraction && most !== undefined) {
    const by = stepOf(e);
    if (by === null) return null;
    const next = BigInt(whole) + BigInt(by);
    return `${next > most ? most : next < -most - 1n ? -most - 1n : next}${suffix}`;
  }
  const places = Math.max(1, (fraction?.length ?? 1) - 1);
  const by = stepOf(e, places);
  if (by === null) return null;
  const next = (Number(`${whole}${fraction ?? ''}`) + by).toFixed(places);
  return `${fraction ? next : next.replace(/\.0+$/, '')}${suffix}`;
}

/**
 * Three coordinates in pasted text: "12 64 -30", "12, 64, -30",
 * "x: 12 y: 64 z: -30", or the command the game copies with F3+C. Null for
 * anything else, so a single number still pastes as itself.
 */
export function pointIn(text: string): Vec3 | null {
  const n = '(-?\\d+(?:\\.\\d+)?)';
  const command = new RegExp(`\\btp\\s+\\S+\\s+${n}\\s+${n}\\s+${n}(?:\\s|$)`).exec(text);
  const plain = new RegExp(`^[\\s([{]*(?:x\\s*[:=]?\\s*)?${n}[\\s,;/]+(?:y\\s*[:=]?\\s*)?${n}[\\s,;/]+(?:z\\s*[:=]?\\s*)?${n}[\\s)\\]}]*$`, 'i').exec(text);
  const m = command ?? plain;
  return m ? [Number(m[1]), Number(m[2]), Number(m[3])] : null;
}
