/**
 * The hotbar: nine slots of blocks, picked with keys 1 to 9. Slots stay where
 * they are, as in the game: a block already in the hotbar is selected where
 * it is; a new one goes into the first empty slot from the selected one on,
 * or else replaces the selected slot.
 */

export const SLOTS = 9;

export interface Hotbar {
  /** Blocks as the pattern takes them, such as `oak_log[axis=x]`; null for an empty slot. */
  slots: (string | null)[];
  selected: number;
}

const KEY = 'cubit.hotbar';

/** Without a saved hotbar, the most recently used blocks fill it. */
export function startingHotbar(recent: readonly string[]): Hotbar {
  const slots: (string | null)[] = recent.slice(0, SLOTS).map((id) => id.replace(/^minecraft:/, ''));
  while (slots.length < SLOTS) slots.push(null);
  return { slots, selected: 0 };
}

export function loadHotbar(recent: readonly string[], storage: Pick<Storage, 'getItem'> = localStorage): Hotbar {
  try {
    const saved = JSON.parse(storage.getItem(KEY) ?? 'null') as Partial<Hotbar> | null;
    if (
      saved &&
      Array.isArray(saved.slots) &&
      saved.slots.length === SLOTS &&
      saved.slots.every((s) => s === null || (typeof s === 'string' && s.length > 0 && s.length < 256)) &&
      Number.isInteger(saved.selected) &&
      saved.selected! >= 0 &&
      saved.selected! < SLOTS
    ) {
      return { slots: saved.slots, selected: saved.selected! };
    }
  } catch {
    // An unreadable hotbar starts again from the recent blocks.
  }
  return startingHotbar(recent);
}

export function saveHotbar(h: Hotbar, storage: Pick<Storage, 'setItem'> = localStorage): void {
  storage.setItem(KEY, JSON.stringify(h));
}

/** Puts a picked block into the hotbar, or selects it where it is. */
export function placeInHotbar(h: Hotbar, block: string): Hotbar {
  const b = block.replace(/^minecraft:/, '');
  const at = h.slots.indexOf(b);
  if (at >= 0) return { ...h, selected: at };
  const slots = [...h.slots];
  for (let i = 0; i < SLOTS; i++) {
    const slot = (h.selected + i) % SLOTS;
    if (slots[slot] === null) {
      slots[slot] = b;
      return { slots, selected: slot };
    }
  }
  slots[h.selected] = b;
  return { slots, selected: h.selected };
}

/** The slot a key selects: 1 to 9, or null for any other key. */
export function slotForKey(key: string): number | null {
  return /^[1-9]$/.test(key) ? Number(key) - 1 : null;
}
