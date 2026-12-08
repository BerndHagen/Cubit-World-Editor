/** The three dimensions the 3D view shows, with how many chunks a world has in each. */
import type { Dimension, WorldInfo } from '../shared/api';

export interface DimensionInfo {
  id: Dimension;
  label: string;
  chunks(w: WorldInfo): number;
  /** The block that stands for it: top, left and right face colours. */
  glyph: readonly [string, string, string];
}

export const DIMENSIONS: readonly DimensionInfo[] = [
  { id: 'overworld', label: 'Overworld', chunks: (w) => w.overworldChunks, glyph: ['#6aa84f', '#7a5434', '#5c3f27'] },
  { id: 'nether', label: 'Nether', chunks: (w) => w.netherChunks, glyph: ['#8a3232', '#722828', '#5a1f1f'] },
  { id: 'end', label: 'End', chunks: (w) => w.endChunks, glyph: ['#e2e2a8', '#cbcb8f', '#b0b077'] },
];
