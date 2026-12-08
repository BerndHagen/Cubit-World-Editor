/** What the library shows about a world's players, and where "Open here" starts the view. */
import type { Dimension, PlayerInfo, ViewStart } from '../shared/api';

/** The player's eyes above their feet, standing. */
export const EYE_HEIGHT = 1.62;

const DIMENSIONS: Record<string, { id: Dimension; label: string }> = {
  'minecraft:overworld': { id: 'overworld', label: 'Overworld' },
  'minecraft:the_nether': { id: 'nether', label: 'Nether' },
  'minecraft:the_end': { id: 'end', label: 'End' },
};

/** The dimension's name, such as Nether; a data pack's dimension by its id. */
export function dimensionLabel(id: string | null): string | null {
  if (!id) return null;
  return DIMENSIONS[id]?.label ?? id;
}

/** Where the player stood, such as "Nether, -14 33 40". */
export function whereLabel(p: PlayerInfo): string | null {
  const dimension = dimensionLabel(p.dimension);
  const at = p.position?.map((v) => Math.floor(v)).join(' ');
  if (dimension && at) return `${dimension}, ${at}`;
  return dimension ?? at ?? null;
}

/**
 * The 3D view at the player's eyes, looking where they looked; null for a
 * player without a position or in a dimension the view cannot show. The
 * game's yaw 0 faces south and grows towards the west, its pitch grows
 * downwards; the view's yaw 0 faces north and its pitch grows upwards.
 */
export function viewStartFor(p: PlayerInfo): ViewStart | null {
  const dimension = p.dimension ? DIMENSIONS[p.dimension]?.id : 'overworld';
  if (!dimension || !p.position) return null;
  const [yaw, pitch] = p.rotation ?? [180, 0];
  const radians = (deg: number) => (deg * Math.PI) / 180;
  const limit = Math.PI / 2 - 0.01;
  return {
    dimension,
    position: [p.position[0], p.position[1] + EYE_HEIGHT, p.position[2]],
    yaw: Math.PI - radians(yaw),
    pitch: Math.max(-limit, Math.min(limit, -radians(pitch))),
  };
}
