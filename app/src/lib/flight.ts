/** The speed the view starts at: Minecraft's creative flight while sprinting, about 22 blocks a second (11 without). */
export const FLY_SPEED = 22;

/** The flying speeds offered, in blocks a second: chosen in the bar over the view, or a step at a time with the mouse wheel. */
export const FLY_SPEEDS = [2, 3, 5, 8, 11, 16, 22, 32, 48, 64, 96, 128, 192, 256, 400] as const;

/** The speed one step up (1) or down (-1) the list from `speed`; a speed between two steps goes to the next one that way. */
export function stepSpeed(speed: number, direction: 1 | -1): number {
  const list: readonly number[] = FLY_SPEEDS;
  if (direction > 0) return list.find((s) => s > speed) ?? list[list.length - 1]!;
  return [...list].reverse().find((s) => s < speed) ?? list[0]!;
}

/** A kept speed if it is one of the list's, else the one the view starts at. */
export function keptSpeed(value: string | null): number {
  const n = Number(value);
  return (FLY_SPEEDS as readonly number[]).includes(n) ? n : FLY_SPEED;
}
