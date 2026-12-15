import type { BlockCount } from '../shared/api.ts';

/** A block's name without its state: `minecraft:oak_log[axis=y]` is `minecraft:oak_log`. */
export const blockOf = (state: string): string => state.replace(/\[.*$/, '');

/** The counts with each block once, whatever its states, the most first, then by name (`//distr` without `-d`). */
export function byBlock(counts: readonly BlockCount[]): BlockCount[] {
  const sums = new Map<string, number>();
  for (const c of counts) sums.set(blockOf(c.block), (sums.get(blockOf(c.block)) ?? 0) + c.count);
  return [...sums].map(([block, count]) => ({ block, count })).sort((a, b) => b.count - a.count || a.block.localeCompare(b.block));
}

/** A count's share of all the blocks, as the table shows it: "53.2%", "<0.1%" for a few. */
export function share(count: number, of: number): string {
  if (of <= 0) return '';
  const p = (count * 100) / of;
  return p > 0 && p < 0.1 ? '<0.1%' : `${p.toFixed(1)}%`;
}
