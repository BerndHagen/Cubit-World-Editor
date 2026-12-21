/**
 * Biomes as the inspector and the map show them: names in words, a colour
 * each, what one biome cell covers in a world's version, and the operation
 * that sets them.
 */
import type { BiomeOperation, Dimension, RegionSpec } from '../shared/api';
import { maskItems } from './edit.ts';

/** The first data versions of 1.15 (biomes in 4 x 4 x 4 cells), 1.18 (biomes by name, read by height everywhere) and 26.4 (a biome for each block). */
export const BIOME_CELLS = 2225;
export const BIOME_NAMES = 2860;
export const BIOME_BLOCKS = 5136;

/** A biome id as typed: `desert` is `minecraft:desert`. */
export function biomeId(text: string): string {
  const t = text.trim().toLowerCase();
  return t.includes(':') ? t : `minecraft:${t}`;
}

/** A biome in words: `minecraft:snowy_plains` "Snowy plains"; a data pack's with its namespace, "Glade (mypack)". */
export function biomeLabel(id: string): string {
  const [ns, name] = id.includes(':') ? (id.split(':', 2) as [string, string]) : ['minecraft', id];
  const words = name.replace(/_/g, ' ');
  const label = words.charAt(0).toUpperCase() + words.slice(1);
  return ns === 'minecraft' ? label : `${label} (${ns})`;
}

/**
 * The map's biome colours: three categorical slots, the most a map can show
 * with every pair told apart (any two biomes may lie side by side), checked
 * against the map's dark surface with the dataviz validator (all pairs:
 * colour-blind separation 12.8, normal vision 19.4, contrast at least 3:1).
 * Every other biome is drawn in the neutral grey of "Other".
 */
export const BIOME_SLOTS = ['#338ced', '#e76624', '#00a888'] as const;
export const BIOME_OTHER = '#7d8082';

/** A biome's colour on the map: its pinned slot's, else Other's grey. */
export function biomeColor(id: string, pinned: readonly (string | null)[]): string {
  const slot = pinned.indexOf(id);
  return slot >= 0 && slot < BIOME_SLOTS.length ? BIOME_SLOTS[slot]! : BIOME_OTHER;
}

/** The biomes pinned to the map's colours: one per slot (null when free), and the order they were pinned in, oldest first. */
export interface Pins {
  slots: (string | null)[];
  order: string[];
}

export const NO_PINS: Pins = { slots: [null, null, null], order: [] };

/** Pins for these biomes, in slot order: the three largest when the map's biome layer first opens. */
export function pinsFor(ids: readonly string[]): Pins {
  const picked = ids.slice(0, BIOME_SLOTS.length);
  return { slots: [...picked, null, null, null].slice(0, BIOME_SLOTS.length), order: [...picked] };
}

/**
 * The pins after a click on a biome in the legend: an unpinned one takes the
 * first free slot, or, with all three taken, the slot of the one pinned
 * longest ago; a pinned one is let go. Every other pin keeps its slot, so
 * its colour does not move.
 */
export function togglePin(pins: Pins, id: string): Pins {
  const slots = [...pins.slots];
  const at = slots.indexOf(id);
  if (at >= 0) {
    slots[at] = null;
    return { slots, order: pins.order.filter((o) => o !== id) };
  }
  let slot = slots.indexOf(null);
  let order = [...pins.order];
  if (slot < 0) {
    const oldest = order[0]!;
    slot = slots.indexOf(oldest);
    order = order.slice(1);
  }
  slots[slot] = id;
  return { slots, order: [...order, id] };
}

/** What one biome changes in a world: a column, a 4 x 4 column (the overworld of 1.15 to 1.17, which the game reads by column), a 4 x 4 x 4 cell, or since 26.4 a block. */
export function biomeCell(dataVersion: number | undefined, dimension: Dimension): 'column' | 'column4' | 'cell' | 'block' {
  if (dataVersion !== undefined && dataVersion >= BIOME_BLOCKS) return 'block';
  if (dataVersion === undefined || dataVersion >= BIOME_NAMES) return 'cell';
  if (dataVersion < BIOME_CELLS) return 'column';
  return dimension === 'overworld' ? 'column4' : 'cell';
}

export const CELL_WORDS: Record<'column' | 'column4' | 'cell' | 'block', string> = {
  column: 'This version keeps a biome per block column: every column the selection reaches changes, top to bottom.',
  column4: 'This version keeps biomes in 4 x 4 x 4 cells but reads the overworld by column: every 4 x 4 column the selection reaches changes, top to bottom.',
  block: 'Every block has a biome of its own: those in the selection change.',
  cell: 'Biomes are kept in 4 x 4 x 4 cells: every cell the selection reaches changes.',
};

/** Why the biome cannot be set, or null. A world before 1.18 keeps biomes by number, so only its version's own have one; since then a data pack may add biomes under its own namespace. */
export function biomeProblem(biome: string, known: readonly string[], dataVersion: number | undefined, only: string): string | null {
  if (!biome.trim()) return 'Choose a biome.';
  const id = biomeId(biome);
  const numeric = dataVersion !== undefined && dataVersion < BIOME_NAMES;
  const ok = known.includes(id) || (!numeric && !id.startsWith('minecraft:'));
  if (!ok) return `${biomeLabel(id)} is not a biome of this world's game version.`;
  const unknown = maskItems(only).map(biomeId).find((b) => !known.includes(b) && (numeric || b.startsWith('minecraft:')));
  return unknown ? `${biomeLabel(unknown)} in "Only where it is" is not a biome of this version.` : null;
}

/** The biomes whose name or words match the search. */
export function filterBiomes(list: readonly string[], query: string): string[] {
  const q = query.trim().toLowerCase().replace(/\s+/g, '_');
  if (!q) return [...list];
  return list.filter((b) => b.includes(q) || biomeLabel(b).toLowerCase().includes(query.trim().toLowerCase()));
}

export function biomeOperation(dimension: Dimension, region: RegionSpec, biome: string, only: string, how = 'Biome'): BiomeOperation {
  const list = maskItems(only).map(biomeId);
  const id = biomeId(biome);
  return {
    name: list.length > 0 ? `${how} ${biomeLabel(id)} for ${list.map(biomeLabel).join(', ')}` : `${how} ${biomeLabel(id)}`,
    dimension,
    region,
    biome: id,
    only: list.length > 0 ? list : null,
  };
}
