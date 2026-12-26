/** A key or keys and what they do, as the shortcut list shows them. */
export interface Shortcut {
  keys: string;
  does: string;
}

export interface ShortcutGroup {
  title: string;
  shortcuts: Shortcut[];
}

/**
 * Every keyboard and mouse shortcut of the 3D view, by what it is for. The
 * list the F1 window shows; app/scripts/shortcuts-check.mjs presses each
 * tool's and operation's key in the app and checks it does what is said.
 */
export const VIEW_SHORTCUTS: ShortcutGroup[] = [
  {
    title: 'Flying and looking',
    shortcuts: [
      { keys: 'Click the view', does: 'Look around with the mouse (the Look tool)' },
      { keys: 'Right drag', does: 'Look around with any tool' },
      { keys: 'W A S D', does: 'Fly forward, left, back, right' },
      { keys: 'Space', does: 'Rise' },
      { keys: 'Shift', does: 'Sink' },
      { keys: 'Ctrl held', does: 'Fly twice as fast' },
      { keys: 'Mouse wheel', does: 'Flying speed a step faster or slower' },
      { keys: 'Esc', does: 'Free the mouse for the tools and panels' },
      { keys: 'E', does: 'Up a floor' },
      { keys: 'Q', does: 'Down a floor' },
      { keys: 'J', does: 'Onto the block under the cursor' },
      { keys: 'Shift+J', does: 'Through the wall ahead' },
      { keys: 'Ctrl+G', does: 'Go to coordinates, a player or a bookmark' },
      { keys: 'Ctrl+D', does: 'Bookmark where the camera is' },
    ],
  },
  {
    title: 'Fields and lists',
    shortcuts: [
      { keys: 'Up / Down', does: 'A number one more or less' },
      { keys: 'Shift+Up', does: 'By ten, as PgUp and PgDn' },
      { keys: 'Ctrl+Up', does: 'By a tenth, if allowed' },
      { keys: 'Ctrl+V', does: 'Three coordinates at once' },
      { keys: 'Esc', does: 'Put back, then to the view' },
      { keys: 'Arrow keys', does: 'Choose in a list' },
      { keys: 'Enter', does: 'Go there or open it' },
      { keys: 'F2 / Del', does: 'Rename, remove a bookmark' },
    ],
  },
  {
    title: 'Tools',
    shortcuts: [
      { keys: 'L', does: 'Look' },
      { keys: 'B', does: 'Box select' },
      { keys: 'O', does: 'Lasso' },
      { keys: 'M', does: 'Magic wand' },
      { keys: 'I', does: 'Inspect a block, chest, sign or mob' },
      { keys: 'P', does: 'Pencil' },
      { keys: 'U', does: 'Brush' },
      { keys: 'H', does: 'Shape' },
      { keys: 'N', does: 'Line' },
      { keys: 'Shift+I', does: 'Ruler' },
      { keys: 'Esc', does: 'Cancel what is under way, then back to Look' },
      { keys: '1 to 9', does: 'A block from the hotbar' },
      { keys: 'Middle click', does: 'Take the block under the cursor' },
      { keys: '[', does: 'Brush smaller; turn the paste counterclockwise' },
      { keys: ']', does: 'Brush larger; turn the paste clockwise' },
      { keys: 'Ctrl+Wheel', does: 'Brush larger or smaller' },
    ],
  },
  {
    title: 'A paste, a move, a shape or a mob',
    shortcuts: [
      { keys: 'Left drag', does: 'Move it by a side; with Ctrl, push or pull it' },
      { keys: 'Arrow keys', does: 'Move it a block; with Ctrl, ten' },
      { keys: 'PgUp / PgDn', does: 'Move it up or down' },
      { keys: 'Ctrl+V', does: 'Again: the paste to the block under the cursor' },
      { keys: 'Enter', does: 'Apply it' },
      { keys: 'Esc', does: 'Put it back' },
    ],
  },
  {
    title: 'Operations on the selection',
    shortcuts: [
      { keys: 'Shift+F', does: 'Fill' },
      { keys: 'R', does: 'Replace' },
      { keys: 'G', does: 'Smooth' },
      { keys: 'T', does: 'Overlay' },
      { keys: 'Shift+H', does: 'Hollow' },
      { keys: 'Shift+N', does: 'Naturalize' },
      { keys: 'Shift+L', does: 'Fluids' },
      { keys: 'Shift+G', does: 'Terrain' },
      { keys: 'Y', does: 'Biome' },
      { keys: 'Shift+T', does: 'Formula' },
      { keys: 'Shift+Y', does: 'Script' },
      { keys: 'K', does: 'Stack' },
      { keys: 'Shift+K', does: 'Revolve' },
      { keys: 'V', does: 'Move' },
      { keys: 'Shift+R', does: 'Restore from a backup or the seed' },
      { keys: 'Shift+P', does: 'Place a feature or structure of the game' },
      { keys: 'Shift+Del', does: 'Delete chunks' },
      { keys: 'Ctrl+Enter', does: 'Apply the operation' },
    ],
  },
  {
    title: 'View',
    shortcuts: [
      { keys: 'C', does: 'Chunk grid' },
      { keys: 'Shift+M', does: 'Map' },
      { keys: 'X', does: 'Cut away above the camera' },
      { keys: 'Ctrl+F', does: 'Find blocks' },
      { keys: 'F1', does: 'This list' },
    ],
  },
  {
    title: 'Selection and editing',
    shortcuts: [
      { keys: 'Del', does: 'Delete the selected blocks' },
      { keys: 'Esc', does: 'Clear the selection' },
      { keys: 'Arrow keys', does: 'Move the box a block' },
      { keys: 'PgUp / PgDn', does: 'Move it up or down' },
      { keys: 'Ctrl+Arrow', does: 'Grow the box that way' },
      { keys: 'Alt+Arrow', does: 'Shrink the box that way' },
      { keys: 'Left drag', does: 'Resize it by a side; with Ctrl, move it' },
      { keys: 'Backspace', does: "Take back the lasso's or line's last point" },
      { keys: 'Ctrl+C', does: 'Copy the selection' },
      { keys: 'Ctrl+X', does: 'Cut the selection' },
      { keys: 'Ctrl+V', does: 'Paste' },
      { keys: 'Ctrl+Z', does: 'Undo' },
      { keys: 'Ctrl+Y', does: 'Redo' },
      { keys: 'Ctrl+Shift+Z', does: 'Redo' },
      { keys: 'Ctrl+S', does: 'Save into the world' },
      { keys: 'Ctrl+Shift+S', does: 'Save the copy as a file' },
      { keys: 'Ctrl+O', does: 'Schematic library' },
      { keys: 'Right click', does: 'Commands for the selection and the block under the cursor' },
    ],
  },
];

/** The library's shortcuts. */
export const LIBRARY_SHORTCUTS: ShortcutGroup[] = [
  {
    title: 'Library',
    shortcuts: [
      { keys: 'Arrow keys', does: 'Choose a world' },
      { keys: 'Home / End', does: 'The first or the last world' },
      { keys: 'Enter or double click', does: 'Open it' },
      { keys: 'Right click or menu key', does: "The world's commands" },
      { keys: 'Ctrl+F', does: 'Filter the worlds' },
      { keys: 'F5', does: 'Read the folders again' },
      { keys: 'F1', does: 'This list' },
    ],
  },
];

/**
 * One piece of a shortcut as the list draws it: a key on a keycap, words
 * that are not keys (a mouse action, "held"), or what joins them: `+` within
 * a chord and `/`, `or` or `,` between alternatives.
 */
export type KeyToken = { kind: 'key' | 'text' | 'plus' | 'sep'; text: string };

/** Mouse actions, said in words rather than drawn as keys. */
const MOUSE = /^(click the view|right drag|left drag|mouse wheel|middle click|right click|double click)$/i;
/** Words that qualify a key rather than name one: "Ctrl held", "1 to 9", "Arrow keys". */
const QUALIFIERS = new Set(['held', 'to', 'keys', 'wheel']);

/** The pieces of `keys`, such as "Ctrl+Y or Ctrl+Shift+Z", in order. */
export function keyTokens(keys: string): KeyToken[] {
  const tokens: KeyToken[] = [];
  const alternatives = keys.split(/(\s+\/\s+|\s+or\s+|,\s+)/);
  for (const part of alternatives) {
    if (/^(\s+\/\s+|\s+or\s+|,\s+)$/.test(part)) {
      tokens.push({ kind: 'sep', text: part.trim() });
      continue;
    }
    if (MOUSE.test(part.trim())) {
      tokens.push({ kind: 'text', text: part.trim() });
      continue;
    }
    if (/^menu key$/i.test(part.trim())) {
      tokens.push({ kind: 'key', text: 'Menu' });
      continue;
    }
    part.split('+').forEach((piece, i) => {
      if (i > 0) tokens.push({ kind: 'plus', text: '+' });
      for (const word of piece.trim().split(/\s+/).filter(Boolean)) {
        tokens.push(QUALIFIERS.has(word.toLowerCase()) ? { kind: 'text', text: word } : { kind: 'key', text: word });
      }
    });
  }
  return tokens;
}

/**
 * The groups split into `columns` runs, in their order, so the tallest run is
 * as short as it can be: each group weighs its rows and its heading.
 * Returns the index of the first group of each column.
 */
export function balanceColumns(weights: readonly number[], columns: number): number[] {
  const n = weights.length;
  const k = Math.max(1, Math.min(columns, n));
  const sum = (a: number, b: number) => weights.slice(a, b).reduce((s, w) => s + w, 0);
  // best[c][i]: the shortest tallest column putting groups i.. into c columns; cut[c][i]: where its first column ends.
  const best: number[][] = Array.from({ length: k + 1 }, () => Array<number>(n + 1).fill(Infinity));
  const cut: number[][] = Array.from({ length: k + 1 }, () => Array<number>(n + 1).fill(n));
  best[0]![n] = 0;
  for (let c = 1; c <= k; c++) {
    for (let i = n - 1; i >= 0; i--) {
      for (let j = i + 1; j <= n; j++) {
        const tallest = Math.max(sum(i, j), best[c - 1]![j]!);
        if (tallest < best[c]![i]!) {
          best[c]![i] = tallest;
          cut[c]![i] = j;
        }
      }
    }
  }
  const starts: number[] = [];
  for (let c = k, i = 0; c > 0 && i < n; c--) {
    starts.push(i);
    i = cut[c]![i]!;
  }
  return starts;
}
