/**
 * A small island drawn for Cubit: grass over dirt, a pond, a tree and the
 * Cubit block, the mark itself (lib/mark.ts). Flat faces, as the mark and
 * the block icons have them. Decoration only, so it is hidden from screen
 * readers.
 */
import { markFaces } from '../lib/mark';

type Material = 'grass' | 'dirt' | 'water' | 'log' | 'leaves' | 'cubit';
type Painted = Exclude<Material, 'cubit'>;

const FACES: Record<Painted, [string, string, string]> = {
  grass: ['#6aa84f', '#6e5232', '#584026'],
  dirt: ['#7a5434', '#6e4b2e', '#5a3d25'],
  water: ['#4a7fe0', '#3a68c4', '#2f57a8'],
  log: ['#9c7a4a', '#6e5232', '#584026'],
  leaves: ['#4f9a38', '#3e7f2c', '#326a23'],
};

/** Cubes as x, y, z (y up) and their material. */
function cubes(): [number, number, number, Material][] {
  const out: [number, number, number, Material][] = [];
  const missing = (x: number, z: number) => (x === 5 && z === 0) || (x === 0 && z === 4);
  for (let x = 0; x < 6; x++) {
    for (let z = 0; z < 5; z++) {
      if (missing(x, z)) continue;
      out.push([x, -1, z, 'dirt']);
      out.push([x, 0, z, x === 4 && z === 3 ? 'water' : 'grass']);
    }
  }
  out.push([1, 1, 1, 'log'], [1, 2, 1, 'log']);
  for (const [x, z] of [[1, 1], [0, 1], [2, 1], [1, 0], [1, 2]] as const) out.push([x, 3, z, 'leaves']);
  out.push([1, 4, 1, 'leaves'], [3, 1, 2, 'cubit']);
  // Back to front: further cubes first, then lower before higher.
  return out.sort((p, q) => p[0] + p[2] - (q[0] + q[2]) || p[1] - q[1]);
}

export function CubitIsland({ width = 160 }: { width?: number }) {
  const a = 10;
  const shapes = cubes().map(([x, y, z, m], i) => {
    const sx = 70 + (x - z) * a;
    const sy = 44 + ((x + z) * a) / 2 - y * a;
    const p = (pts: number[][]) => pts.map((v) => v.join(',')).join(' ');
    if (m === 'cubit') {
      // The mark in this cube's place: half-block units onto the island's projection.
      const faces = markFaces(([u, v, w]) => [sx + ((u - w) * a) / 2, sy + ((u + w) * a) / 4 + ((2 - v) * a) / 2]);
      return (
        <g key={i}>
          {faces.map((f, j) => (
            <polygon key={j} points={f.points} fill={f.fill} stroke={f.fill} strokeWidth="0.4" strokeLinejoin="round" />
          ))}
        </g>
      );
    }
    const [top, left, right] = FACES[m];
    return (
      <g key={i}>
        <polygon points={p([[sx, sy], [sx + a, sy + a / 2], [sx, sy + a], [sx - a, sy + a / 2]])} fill={top} stroke={top} strokeWidth="0.4" />
        <polygon points={p([[sx - a, sy + a / 2], [sx, sy + a], [sx, sy + 2 * a], [sx - a, sy + 1.5 * a]])} fill={left} stroke={left} strokeWidth="0.4" />
        <polygon points={p([[sx + a, sy + a / 2], [sx, sy + a], [sx, sy + 2 * a], [sx + a, sy + 1.5 * a]])} fill={right} stroke={right} strokeWidth="0.4" />
      </g>
    );
  });
  return (
    <svg className="cubit-island" width={width} height={(width * 120) / 160} viewBox="0 0 160 120" aria-hidden="true" focusable="false">
      {shapes}
    </svg>
  );
}
