/**
 * Cubit's mark: a block of stone under dirt and grass, its front top corner
 * cut out. One geometry for every place that draws it (the title bar, world
 * icons without a picture, the island, the window icon), projected by each.
 *
 * Coordinates are in half blocks, 0 to 2 on each axis, y up; the visible
 * sides are +x (right) and +z (left), as in the block icons.
 */
export type Point3 = readonly [number, number, number];
export type Project = (p: Point3) => readonly [number, number];
export interface MarkFace {
  points: string;
  fill: string;
}

const GRASS = '#7fcf68';
const GRASS_LEFT = '#5f9a45';
const GRASS_RIGHT = '#4c8338';
const DIRT_LEFT = '#8a6a48';
const DIRT_RIGHT = '#6b5236';
/** The cut's walls, darker than the outside so they read as inside. */
const CUT_LEFT = '#6f5236';
const CUT_RIGHT = '#5b4229';
const STONE = '#9a9e9f';
const STONE_LEFT = '#7d8183';
const STONE_RIGHT = '#64686a';
/** How far the grass reaches down the sides, in half blocks. */
const FRINGE = 0.2;

/** Faces back to front, so each one may cover the ones before it. */
const FACES: readonly (readonly [readonly Point3[], string])[] = (() => {
  const g = 2 - FRINGE;
  return [
    // Stone, the lower half, whole: its top shows as the cut's floor.
    [[[0, 1, 0], [2, 1, 0], [2, 1, 2], [0, 1, 2]], STONE],
    [[[0, 1, 2], [2, 1, 2], [2, 0, 2], [0, 0, 2]], STONE_LEFT],
    [[[2, 1, 0], [2, 1, 2], [2, 0, 2], [2, 0, 0]], STONE_RIGHT],
    // Dirt and grass, the upper half less its front corner.
    [[[0, 2, 0], [2, 2, 0], [2, 2, 1], [1, 2, 1], [1, 2, 2], [0, 2, 2]], GRASS],
    [[[0, 2, 2], [1, 2, 2], [1, 1, 2], [0, 1, 2]], DIRT_LEFT],
    [[[2, 2, 0], [2, 2, 1], [2, 1, 1], [2, 1, 0]], DIRT_RIGHT],
    [[[1, 2, 1], [2, 2, 1], [2, 1, 1], [1, 1, 1]], CUT_LEFT],
    [[[1, 2, 1], [1, 2, 2], [1, 1, 2], [1, 1, 1]], CUT_RIGHT],
    // The grass's edge over the dirt, outside and in the cut.
    [[[0, 2, 2], [1, 2, 2], [1, g, 2], [0, g, 2]], GRASS_LEFT],
    [[[2, 2, 0], [2, 2, 1], [2, g, 1], [2, g, 0]], GRASS_RIGHT],
    [[[1, 2, 1], [2, 2, 1], [2, g, 1], [1, g, 1]], GRASS_LEFT],
    [[[1, 2, 1], [1, 2, 2], [1, g, 2], [1, g, 1]], GRASS_RIGHT],
  ];
})();

const round = (n: number) => Math.round(n * 100) / 100;

/** The mark's faces in drawing order, as SVG polygon points through `project`. */
export function markFaces(project: Project): MarkFace[] {
  return FACES.map(([corners, fill]) => ({
    points: corners.map((c) => project(c).map(round).join(',')).join(' '),
    fill,
  }));
}

/**
 * The projection of the 20 x 20 icon box: top corner (10, 2), side corners
 * (3, 6) and (17, 6), bottom corner (10, 18).
 */
export const ICON_PROJECTION: Project = ([x, y, z]) => [10 + (x - z) * 3.5, 2 + (x + z) * 2 + (2 - y) * 4];
