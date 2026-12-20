import { MARK_VIEWBOX, markSvg } from '../lib/mark';

/** Stroke icons drawn on a 16-unit grid. They take the surrounding text colour. */
const paths = {
  folder: 'M2 4.5h4l1.5 1.5H14v6.5H2z',
  plus: 'M8 3v10M3 8h10',
  search: 'M7 11.5a4.5 4.5 0 1 0 0-9 4.5 4.5 0 0 0 0 9zM10.5 10.5 14 14',
  check: 'M3 8.5 6.5 12 13 4.5',
  refresh: 'M13 8a5 5 0 1 1-1.5-3.5M13 2.5v3h-3',
  close: 'M4 4l8 8M12 4l-8 8',
  warning: 'M8 2.5 14.5 13.5h-13zM8 6.5v3.5M8 12v.01',
  shield: 'M8 1.8 13.5 4v4c0 3.2-2.4 5.4-5.5 6.2C4.9 13.4 2.5 11.2 2.5 8V4z',
  copy: 'M5 5h8v8H5zM3 11V3h8',
  openFile: 'M2 4.5h4l1.5 1.5H14v6.5H2zM8 11V7.5M6.5 9 8 7.5 9.5 9',
  saveFile: 'M4 1.5h5.5l3 3v10H4zM9.5 1.5v3h3M8.25 6.5v5M6.25 9.5l2 2 2-2',
  arrowUp: 'M8 13V3M4 7l4-4 4 4',
  arrowDown: 'M8 3v10M4 9l4 4 4-4',
  chevron: 'M6 4l4 4-4 4',
  chevronLeft: 'M10 4 6 8l4 4',
  /** A keyboard: the shortcut list. */
  keyboard: 'M1.5 4.5h13v7h-13zM4 7h.01M6.5 7h.01M9 7h.01M11.5 7h.01M4.5 9.5h7',
  arrowLeft: 'M13 8H3M7 4 3 8l4 4',
  cube: 'M8 1.8 14 5v6l-6 3.2L2 11V5zM2 5l6 3.2L14 5M8 8.2v6',
  /** A chunk: a column of the world, a section's edge across it. */
  chunk: 'M8 1.5 13.5 4v8.5L8 15l-5.5-2.5V4zM2.5 4 8 6.5 13.5 4M8 6.5V15M2.5 8.3 8 10.8l5.5-2.5',
  undo: 'M5 3.5 2 6.5l3 3M2 6.5h7.5a3.5 3.5 0 0 1 0 7H7',
  redo: 'M11 3.5l3 3-3 3M14 6.5H6.5a3.5 3.5 0 0 0 0 7H9',
  look: 'M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8zM8 10a2 2 0 1 0 0-4 2 2 0 0 0 0 4z',
  box: 'M2.5 2.5h11v11h-11z',
  fill: 'M2.5 8.5 7.5 3.5l5 5-5 5zM2.5 8.5h10M13.5 11c0 .9.6 1.8.6 1.8s.6-.9.6-1.8',
  replace: 'M3 5.5h9l-2.5-2.5M13 10.5H4l2.5 2.5',
  save: 'M3 2.5h8l2.5 2.5v8.5H3zM5.5 2.5v3h4v-3M5 13.5v-4h6v4',
  trash: 'M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.7 9h5.6l.7-9',
  cut: 'M4.5 13.5a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM11.5 13.5a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM6 10 12 2.5M10 10 4 2.5',
  paste: 'M5.5 3H3.5v11h9V3h-2M6 2h4v2.5H6zM6 8h4M6 10.5h4',
  turn: 'M12.5 6A5 5 0 1 0 13 9.5M12.5 2.5V6H9',
  lasso: 'M8 2.5c3.3 0 6 1.5 6 3.5S11.3 9.5 8 9.5 2 8 2 6s2.7-3.5 6-3.5zM5.5 9.2c-1 .9-.8 2.2.3 2.7 1 .5 1.2 1.5.4 2.6',
  wand: 'M2.5 13.5 9.5 6.5M11.5 1.5v2.5M11.5 7v2M14.5 5h-2M10 5H8M9.5 3l.7.7M13.5 7l-.7-.7M13.5 3l-.7.7',
  pencil: 'M10.5 2.5l3 3-8 8h-3v-3zM8.5 4.5l3 3',
  brush: 'M13.5 2.5 8.5 7.5M9.5 8.5l-2-2C5 6.5 3.5 8 3.5 10.5c0 1.5-.5 2.5-1 3 3.5 0 7-.5 7-5z',
  smooth: 'M1.5 10c1.5-3 3-3 4.5-1s3 2 4.5-1 3-2 4 0M1.5 13.5h13',
  stack: 'M3 10.5h10v3H3zM3 6.5h10v3H3zM5.5 2.5h5v3h-5z',
  overlay: 'M2.5 9.5h11v4h-11zM2.5 6.5h11M2.5 3.5h11',
  move: 'M8 1.5v13M1.5 8h13M6 3.5l2-2 2 2M6 12.5l2 2 2-2M3.5 6l-2 2 2 2M12.5 6l2 2-2 2',
  sphere: 'M8 14a6 6 0 1 0 0-12 6 6 0 0 0 0 12zM2 8c0 1.4 2.7 2.5 6 2.5s6-1.1 6-2.5',
  line: 'M4.5 11.5l7-7M2 11h3v3H2zM11 2h3v3h-3z',
  grid: 'M2.5 2.5h11v11h-11zM6.2 2.5v11M9.8 2.5v11M2.5 6.2h11M2.5 9.8h11',
  list: 'M2.5 4h11M2.5 8h11M2.5 12h11',
  map: 'M1.5 3.5 5.5 2l5 1.5 4-1.5v10.5l-4 1.5-5-1.5-4 1.5zM5.5 2v10.5M10.5 3.5V14',
  cutaway: 'M2.5 9.5h11v4h-11zM2.5 6.5h11M2.5 3.5h2M7 3.5h2M11.5 3.5h2',
  minus: 'M3 8h10',
  biome: 'M3 13.5c0-6.5 4-10.5 10.5-10.5 0 6.5-4 10.5-10.5 10.5zM3 13.5l6.5-6.5',
  ruler: 'M1.5 11 11 1.5l3.5 3.5L5 14.5zM4.5 8l1.5 1.5M6.5 6l1 1M8.5 4l1.5 1.5',
  hollow: 'M2 2h12v12H2zM5.5 5.5h5v5h-5z',
  naturalize: 'M2 7.5h12M2 10.5h12M2 13.5h12M3.5 7.5l1-3 1 3M7 7.5l1-4 1 4M10.5 7.5l1-3 1 3',
  deleteChunks: 'M2 2h12v12H2zM8 2v12M2 8h12M10 10l3 3M13 10l-3 3',
  // A page of lines with a run mark: scripts.
  script: 'M3 1.5h7l3 3v3M3 1.5v13h4.5M5.5 5h4M5.5 8h3M9.5 9.5l4.5 2.5-4.5 2.5z',
  // A drop over a level surface: draining and settling water and lava.
  formula: 'M2 13.5c2 0 2.4-1.3 3-5l.6-3.5c.4-2.2 1.2-3 2.9-2.7M3.5 6.5h5M9 8.5l4.5 5M13.5 8.5l-4.5 5',
  revolve: 'M8 6.5v3M6.8 1.5h2.4v2.4H6.8zM6.8 12.1h2.4v2.4H6.8zM1.5 6.8h2.4v2.4H1.5zM12.1 6.8h2.4v2.4h-2.4z',
  convert: 'M2.5 5h10M9.5 2l3 3-3 3M13.5 11h-10M6.5 8l-3 3 3 3',
  fluids: 'M8 1.5c-2 3-3.5 4.8-3.5 6.5a3.5 3.5 0 0 0 7 0c0-1.7-1.5-3.5-3.5-6.5zM1.5 14h13',
  // A magnifying glass: looking into a block's or a mob's data.
  inspect: 'M7 2.5a4.5 4.5 0 1 0 0 9a4.5 4.5 0 1 0 0-9M10.3 10.3l3.7 3.7',
  // Ground with a peak worn down: the terrain actions on a selection.
  terrain: 'M1.5 13.5h13M1.5 13.5l3.5-6 2.5 3 2-4.5 4.5 7.5M8.5 4.5l1-1.5',
  // A clock turned back: the hand, and an arrow running round against it.
  restore: 'M3.5 8a4.5 4.5 0 1 0 1.3-3.2M3.5 2.5V5H6M8 5.5V8l2 1.5',
  /** A house with a plus: the game's features and structures, placed. */
  place: 'M2.5 13.5V7.5L7 3.5l4.5 4v6zM12.5 1.5v4M10.5 3.5h4M5.5 13.5v-3h3v3',
  floorUp: 'M2 7.5h12M8 14V2M5 5l3-3 3 3',
  floorDown: 'M2 8.5h12M8 2v12M5 11l3 3 3-3',
  through: 'M8 2.5v11M2 8h12M11 5l3 3-3 3',
  play: 'M5 3.5 12 8l-7 4.5z',
  pause: 'M5.5 3.5v9M10.5 3.5v9',
  worldData: 'M2.5 4h11M2.5 8h11M2.5 12h11M5 2.5v3M10.5 6.5v3M7 10.5v3',
} as const;

export type IconName = keyof typeof paths;

export function Icon({ name, size = 16 }: { name: IconName; size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden="true" focusable="false">
      <path d={paths[name]} fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

/** Cubit's mark (lib/mark.ts), one drawing at every size; the markup is the module's own, made once. */
export function CubitMark({ size = 20 }: { size?: number }) {
  return <svg width={size} height={size} viewBox={MARK_VIEWBOX} aria-hidden="true" focusable="false" dangerouslySetInnerHTML={{ __html: markSvg() }} />;
}
