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
  arrowUp: 'M8 13V3M4 7l4-4 4 4',
  arrowDown: 'M8 3v10M4 9l4 4 4-4',
  chevron: 'M6 4l4 4-4 4',
  arrowLeft: 'M13 8H3M7 4 3 8l4 4',
  cube: 'M8 1.8 14 5v6l-6 3.2L2 11V5zM2 5l6 3.2L14 5M8 8.2v6',
} as const;

export type IconName = keyof typeof paths;

export function Icon({ name, size = 16 }: { name: IconName; size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden="true" focusable="false">
      <path d={paths[name]} fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

/** The Cubit mark: a grass block with ruler ticks. */
export function CubitMark({ size = 20 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" aria-hidden="true" focusable="false">
      <path d="M10 2 17 6 10 10 3 6z" fill="#7fcf68" />
      <path d="M3 6l7 4v8l-7-4z" fill="#8a6a48" />
      <path d="M17 6l-7 4v8l7-4z" fill="#6b5236" />
      <path d="M12 13v3M14.2 11.8v2" stroke="#e9d9b8" strokeWidth="1.2" />
    </svg>
  );
}
