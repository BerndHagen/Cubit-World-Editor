/**
 * The block palette's order and filters: blocks in the order of the game's
 * creative inventory, its tabs as categories, and search by name or #tag.
 */
import type { PaletteEntry, PaletteTab } from '../shared/api';

/** The category of blocks no inventory tab holds, such as water, fire and portals. */
export const OTHER = 'other';
export const ALL = 'all';

export interface Category {
  /** ALL, OTHER or a tab's id. */
  id: string;
  name: string;
  /** Indices into the palette's blocks, in the order shown. */
  blocks: number[];
}

const short = (id: string) => id.replace(/^minecraft:/, '');

/**
 * The categories: every block first, in the inventory's order (each block
 * where it first appears, tab after tab) and then the blocks no tab holds,
 * by name; then each tab; then the blocks no tab holds, when there are any.
 */
export function categories(blocks: readonly PaletteEntry[], tabs: readonly PaletteTab[]): Category[] {
  const seen = new Set<number>();
  const ordered: number[] = [];
  for (const tab of tabs) {
    for (const i of tab.blocks) {
      if (!seen.has(i) && i >= 0 && i < blocks.length) {
        seen.add(i);
        ordered.push(i);
      }
    }
  }
  const other = blocks.map((_, i) => i).filter((i) => !seen.has(i)).sort((a, b) => short(blocks[a]!.id).localeCompare(short(blocks[b]!.id)));
  const out: Category[] = [{ id: ALL, name: 'All blocks', blocks: [...ordered, ...other] }];
  for (const tab of tabs) out.push({ id: tab.id, name: tab.name, blocks: tab.blocks.filter((i) => i >= 0 && i < blocks.length) });
  if (other.length > 0) out.push({ id: OTHER, name: 'Not in the inventory', blocks: other });
  return out;
}

/**
 * The blocks of a category that match a search: by part of the name
 * (`stone brick` finds stone_bricks), or with `#` by part of a tag's name
 * (`#logs` finds every block the minecraft:logs tag holds).
 */
export function search(blocks: readonly PaletteEntry[], category: Category, query: string): number[] {
  const q = query.trim().toLowerCase();
  if (!q) return category.blocks;
  if (q.startsWith('#')) {
    const tag = q.slice(1).replace(/^minecraft:/, '').replace(/\s+/g, '_');
    if (!tag) return category.blocks;
    return category.blocks.filter((i) => blocks[i]!.tags.some((t) => short(t).includes(tag)));
  }
  const name = q.replace(/^minecraft:/, '').replace(/\s+/g, '_');
  return category.blocks.filter((i) => short(blocks[i]!.id).includes(name));
}
