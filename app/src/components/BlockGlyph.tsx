/** A block drawn as the inventory shows one: its top, left and right faces. */
export function BlockGlyph({ faces, size = 16 }: { faces: readonly [string, string, string]; size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" aria-hidden="true" focusable="false">
      <polygon points="8,1.5 14.5,4.75 8,8 1.5,4.75" fill={faces[0]} />
      <polygon points="1.5,4.75 8,8 8,14.5 1.5,11.25" fill={faces[1]} />
      <polygon points="14.5,4.75 8,8 8,14.5 14.5,11.25" fill={faces[2]} />
    </svg>
  );
}
