/** Keys that work the same wherever they are pressed: in fields, in lists and tables, and over the view. */

const element = (target: EventTarget | null): HTMLElement | null => (target instanceof HTMLElement ? target : null);

/** Whether the keyboard is typing into a field there, so letters and Delete are the field's. */
export function isTyping(target: EventTarget | null): boolean {
  const tag = element(target)?.tagName;
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';
}

/** Whether what has the keyboard uses the arrow keys itself: a field, a choice, a list, a table's row, a splitter. */
export function usesArrows(target: EventTarget | null): boolean {
  return isTyping(target) || !!element(target)?.closest('[role="radiogroup"], [role="tablist"], [role="listbox"], [role="tree"], [role="grid"], [role="menu"], [role="separator"], [role="dialog"], [role="row"], tr, [role="table"]');
}

interface RowKeys {
  key: string;
  target: EventTarget;
  currentTarget: HTMLElement;
  defaultPrevented: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  metaKey: boolean;
  preventDefault(): void;
}

const ROWS = '[data-row]';
/** Rows PageUp and PageDown pass over. */
const PAGE = 10;

/**
 * The keys of a list's rows, for its container's onKeyDown: Up, Down, Page
 * keys, Home and End move from row to row, Enter does what a double click
 * does (the row's `[data-open]` button), Delete its `[data-remove]`, F2 goes
 * to its name (`[data-rename]`). Rows carry `data-row` and `tabIndex={-1}`,
 * the container `tabIndex={0}`. Keys pressed in a row's own field stay there.
 */
export function rowKeys(e: RowKeys): void {
  if (e.defaultPrevented || e.ctrlKey || e.altKey || e.metaKey || isTyping(e.target)) return;
  const rows = [...e.currentTarget.querySelectorAll<HTMLElement>(ROWS)];
  if (rows.length === 0) return;
  const row = element(e.target)?.closest<HTMLElement>(ROWS) ?? null;
  const at = row ? rows.indexOf(row) : -1;
  const last = rows.length - 1;
  const next = {
    ArrowDown: Math.min(last, at + 1),
    ArrowUp: Math.max(0, at - 1),
    PageDown: Math.min(last, Math.max(0, at) + PAGE),
    PageUp: Math.max(0, at - PAGE),
    Home: 0,
    End: last,
  }[e.key];
  if (next !== undefined) {
    e.preventDefault();
    rows[next]!.focus();
    return;
  }
  // The rest is for a row itself: a button in it keeps its own Enter.
  if (!row || e.target !== row) return;
  const button = (name: string) => row.querySelector<HTMLButtonElement>(`${name}:not(:disabled)`);
  if (e.key === 'Enter') button('[data-open]')?.click();
  else if (e.key === 'Delete' && button('[data-remove]')) {
    button('[data-remove]')!.click();
    // The row is gone once drawn anew: its place's next one, or the list, keeps the keyboard.
    const list = e.currentTarget;
    requestAnimationFrame(() => {
      if (document.activeElement !== document.body) return;
      const left = list.querySelectorAll<HTMLElement>(ROWS);
      (left[Math.min(at, left.length - 1)] ?? list).focus();
    });
  } else if (e.key === 'F2') {
    const field = row.querySelector<HTMLInputElement>('[data-rename]');
    field?.focus();
    field?.select();
  } else return;
  e.preventDefault();
}

/** A double click on a row does what its Enter does; on a field or button in it, only that one's own. */
export function openRow(e: { target: EventTarget; currentTarget: HTMLElement }): void {
  if (element(e.target)?.closest('button, input, select')) return;
  e.currentTarget.querySelector<HTMLButtonElement>('[data-open]:not(:disabled)')?.click();
}
