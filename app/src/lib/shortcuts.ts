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
      { keys: 'Space / Shift', does: 'Rise / sink' },
      { keys: 'Ctrl held', does: 'Fly twice as fast' },
      { keys: 'Mouse wheel', does: 'Flying speed a step faster or slower' },
      { keys: 'Esc', does: 'Free the mouse for the tools and panels' },
      { keys: 'E / Q', does: 'Up a floor / down a floor' },
      { keys: 'J', does: 'Onto the block under the cursor' },
      { keys: 'Shift+J', does: 'Through the wall ahead' },
      { keys: 'Ctrl+G', does: 'Go to coordinates, a player or a bookmark' },
      { keys: 'Ctrl+D', does: 'Bookmark where the camera is' },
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
      { keys: '[ / ]', does: 'Brush smaller / larger; turn the paste' },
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
    title: 'Selection and editing',
    shortcuts: [
      { keys: 'Del', does: 'Delete the selected blocks' },
      { keys: 'Esc', does: 'Clear the selection' },
      { keys: 'Arrow keys', does: 'Move the box a block' },
      { keys: 'Ctrl+arrow / Alt+arrow', does: 'Grow / shrink the box that way' },
      { keys: 'Backspace', does: "Take back the lasso's or line's last point" },
      { keys: 'Ctrl+C / Ctrl+X', does: 'Copy / cut the selection' },
      { keys: 'Ctrl+V', does: 'Paste' },
      { keys: 'Ctrl+Z', does: 'Undo' },
      { keys: 'Ctrl+Y or Ctrl+Shift+Z', does: 'Redo' },
      { keys: 'Ctrl+S', does: 'Save into the world' },
      { keys: 'Ctrl+Shift+S', does: 'Save the copy as a file' },
      { keys: 'Ctrl+O', does: 'Schematic library' },
      { keys: 'Right click', does: 'Commands for the selection and the block under the cursor' },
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
];

/** The library's shortcuts. */
export const LIBRARY_SHORTCUTS: ShortcutGroup[] = [
  {
    title: 'Library',
    shortcuts: [
      { keys: 'Arrow keys, Home, End', does: 'Choose a world' },
      { keys: 'Enter or double click', does: 'Open it' },
      { keys: 'Right click or menu key', does: "The world's commands" },
      { keys: 'Ctrl+F', does: 'Filter the worlds' },
      { keys: 'F5', does: 'Read the folders again' },
      { keys: 'F1', does: 'This list' },
    ],
  },
];
