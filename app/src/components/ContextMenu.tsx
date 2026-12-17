import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';

import { api } from '../api';
import './ContextMenu.css';

/** One line of a context menu: a command, or a line between groups. */
export type MenuItem =
  | {
      label: string;
      /** The keys that do the same, shown at the right: "Ctrl+C". */
      keys?: string;
      disabled?: boolean;
      /** A command that changes or removes something for good. */
      danger?: boolean;
      run(): void;
    }
  | 'separator';

interface Open {
  x: number;
  y: number;
  items: MenuItem[];
  /** What had focus, given it back when the menu closes. */
  returnTo: HTMLElement | null;
}

type OpenMenu = (at: { clientX: number; clientY: number; target?: EventTarget | null }, items: MenuItem[]) => void;

const MenuContext = createContext<OpenMenu>(() => {});

/** Opens a context menu at a pointer event, with the given commands. */
export function useContextMenu(): OpenMenu {
  return useContext(MenuContext);
}

/** Whether `el` takes typing: a text field or a text area that can be changed. */
function editable(el: Element | null): el is HTMLInputElement | HTMLTextAreaElement {
  if (el instanceof HTMLTextAreaElement) return !el.disabled;
  if (!(el instanceof HTMLInputElement) || el.disabled) return false;
  return ['text', 'search', 'number', 'url', 'email', 'tel', 'password', ''].includes(el.type);
}

/**
 * The text field's commands, as Windows offers them: undo, cut, copy,
 * paste, delete and select all, each only when it can do something; done by
 * the app's own editing commands on the field, with its selection kept.
 */
function textItems(field: HTMLInputElement | HTMLTextAreaElement): MenuItem[] {
  const selected = (field.selectionEnd ?? 0) > (field.selectionStart ?? 0);
  const writable = !field.readOnly;
  const has = field.value.length > 0;
  const command = (c: Parameters<typeof api.editCommand>[0]) => () => {
    field.focus();
    void api.editCommand(c);
  };
  return [
    { label: 'Undo', keys: 'Ctrl+Z', disabled: !writable, run: command('undo') },
    'separator',
    { label: 'Cut', keys: 'Ctrl+X', disabled: !writable || !selected || field.type === 'password', run: command('cut') },
    { label: 'Copy', keys: 'Ctrl+C', disabled: !selected || field.type === 'password', run: command('copy') },
    { label: 'Paste', keys: 'Ctrl+V', disabled: !writable, run: command('paste') },
    { label: 'Delete', keys: 'Del', disabled: !writable || !selected, run: command('delete') },
    'separator',
    { label: 'Select all', keys: 'Ctrl+A', disabled: !has, run: command('selectAll') },
  ];
}

/**
 * Gives the app its context menus: components open theirs with
 * `useContextMenu`; text fields and selected text anywhere get the text
 * commands, and nothing else gets the browser's.
 */
export function ContextMenuProvider({ children }: { children: ReactNode }) {
  const [open, setOpen] = useState<Open | null>(null);

  const openMenu = useCallback<OpenMenu>((at, items) => {
    if (!items.some((i) => i !== 'separator')) return;
    const active = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    let { clientX: x, clientY: y } = at;
    // From the keyboard (the menu key or Shift+F10) there is no pointer: under the element instead.
    if (x === 0 && y === 0 && at.target instanceof Element) {
      const r = at.target.getBoundingClientRect();
      x = r.left + 8;
      y = r.bottom;
    }
    setOpen({ x, y, items, returnTo: active });
  }, []);

  // What no component answered: text fields and selected text get the text commands, the rest nothing.
  useEffect(() => {
    const onMenu = (e: MouseEvent) => {
      if (e.defaultPrevented) return;
      e.preventDefault();
      const target = e.target instanceof Element ? e.target : null;
      const field = target?.closest('input, textarea') ?? null;
      if (editable(field)) {
        openMenu(e, textItems(field));
        return;
      }
      const text = window.getSelection()?.toString() ?? '';
      if (text.trim()) openMenu(e, [{ label: 'Copy', keys: 'Ctrl+C', run: () => void api.copyText(text) }]);
    };
    window.addEventListener('contextmenu', onMenu);
    return () => window.removeEventListener('contextmenu', onMenu);
  }, [openMenu]);

  const close = useCallback((restore: boolean) => {
    setOpen((o) => {
      if (restore && o?.returnTo?.isConnected) o.returnTo.focus();
      return null;
    });
  }, []);

  return (
    <MenuContext.Provider value={openMenu}>
      {children}
      {open && createPortal(<Menu open={open} onClose={close} />, document.body)}
    </MenuContext.Provider>
  );
}

function Menu({ open, onClose }: { open: Open; onClose(restore: boolean): void }) {
  const box = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState<{ left: number; top: number } | null>(null);
  const commands = open.items.filter((i): i is Exclude<MenuItem, 'separator'> => i !== 'separator');

  // Kept inside the window: flipped to the left or above when it would run off.
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const { width, height } = el.getBoundingClientRect();
    const left = open.x + width > window.innerWidth - 4 ? Math.max(4, open.x - width) : open.x;
    const top = open.y + height > window.innerHeight - 4 ? Math.max(4, open.y - height) : open.y;
    setPlace({ left, top });
  }, [open]);

  // The menu itself has focus, so the keyboard works at once; as in Windows, no command is lit until pointed at or reached with the arrow keys.
  useEffect(() => {
    if (place) box.current?.focus();
  }, [place]);

  // Anything else closes it: a press elsewhere, the window losing focus or changing size, a scroll.
  useEffect(() => {
    const onDown = (e: PointerEvent) => {
      if (!box.current?.contains(e.target as Node)) onClose(false);
    };
    const onAway = () => onClose(false);
    window.addEventListener('pointerdown', onDown, true);
    window.addEventListener('blur', onAway);
    window.addEventListener('resize', onAway);
    window.addEventListener('wheel', onAway, true);
    return () => {
      window.removeEventListener('pointerdown', onDown, true);
      window.removeEventListener('blur', onAway);
      window.removeEventListener('resize', onAway);
      window.removeEventListener('wheel', onAway, true);
    };
  }, [onClose]);

  const onKeyDown = (e: React.KeyboardEvent) => {
    const items = [...(box.current?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]:not(:disabled)') ?? [])];
    const i = items.indexOf(document.activeElement as HTMLButtonElement);
    const go = (n: number) => items[(n + items.length) % items.length]?.focus();
    // With nothing lit yet, Down starts at the first command and Up at the last.
    if (e.key === 'ArrowDown') go(i + 1);
    else if (e.key === 'ArrowUp') go(i < 0 ? items.length - 1 : i - 1);
    else if (e.key === 'Home') go(0);
    else if (e.key === 'End') go(items.length - 1);
    else if (e.key === 'Escape') onClose(true);
    else if (e.key === 'Tab') onClose(true);
    else if (e.key.length === 1 && /\S/.test(e.key)) {
      // A letter goes to the next command starting with it.
      const letter = e.key.toLowerCase();
      const from = Math.max(0, i + 1);
      const next = [...items.slice(from), ...items.slice(0, from)].find((b) => b.textContent?.trim().toLowerCase().startsWith(letter));
      next?.focus();
    } else return;
    e.preventDefault();
    e.stopPropagation();
  };

  let index = 0;
  return (
    <div
      ref={box}
      className="context-menu"
      role="menu"
      aria-label="Commands"
      tabIndex={-1}
      style={place ? { left: place.left, top: place.top } : { left: open.x, top: open.y, visibility: 'hidden' }}
      onKeyDown={onKeyDown}
      onContextMenu={(e) => e.preventDefault()}
    >
      {open.items.map((item) => {
        if (item === 'separator') return <div key={`s${index++}`} className="context-menu-separator" role="separator" />;
        const key = `i${index++}`;
        return (
          <button
            key={key}
            role="menuitem"
            className={`context-menu-item${item.danger ? ' danger' : ''}`}
            disabled={item.disabled}
            // The command under the pointer is the one lit, and the keys go on from it; leaving it lights none.
            onPointerEnter={(e) => e.currentTarget.focus()}
            onPointerLeave={(e) => e.currentTarget === document.activeElement && box.current?.focus()}
            onClick={() => {
              onClose(false);
              item.run();
            }}
          >
            <span className="context-menu-label">{item.label}</span>
            {item.keys && <span className="context-menu-keys">{item.keys}</span>}
          </button>
        );
      })}
      {commands.length === 0 && <span className="context-menu-empty">Nothing to do here</span>}
    </div>
  );
}
