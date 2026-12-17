import { useEffect, useLayoutEffect, useRef, useState } from 'react';

import { balanceColumns, keyTokens, type ShortcutGroup } from '../lib/shortcuts';
import { Icon } from './Icon';
import './ShortcutsDialog.css';

/** The narrowest a column of the list gets before there are fewer of them. */
const COLUMN_MIN = 290;
const COLUMN_GAP = 32;
/** The width a column is given when there is room: its keys and a line of what they do. */
const COLUMN_WIDE = 320;
/** The body's padding on both sides together. */
const BODY_PADDING = 40;
/** The narrowest the window is: its title, the search field and the close button on one line. */
const DIALOG_MIN = 560;

/** A shortcut's keys as keycaps, its mouse actions in words, with what joins them. */
function Keys({ keys }: { keys: string }) {
  return (
    <span className="shortcut-keys" aria-label={keys}>
      {keyTokens(keys).map((t, i) =>
        t.kind === 'key' ? (
          <kbd key={i} className="keycap">
            {t.text}
          </kbd>
        ) : (
          <span key={i} className={`shortcut-${t.kind}`} aria-hidden="true">
            {t.text}
          </span>
        ),
      )}
    </span>
  );
}

/**
 * Every shortcut at a glance, in columns by what it is for, with a filter:
 * up to four columns as the window allows, the groups kept in order and
 * shared out so the columns end close together, each column's keys in one
 * aligned column. Esc or the close button closes it; focus starts in the
 * filter and goes back where it was.
 */
export function ShortcutsDialog({ groups, onClose }: { groups: ShortcutGroup[]; onClose(): void }) {
  const [query, setQuery] = useState('');
  const [columns, setColumns] = useState(Math.min(4, groups.length));
  const field = useRef<HTMLInputElement>(null);
  const dialog = useRef<HTMLDivElement>(null);
  const body = useRef<HTMLDivElement>(null);

  // As many columns as fit the body's width, before the first frame and as the window changes.
  useLayoutEffect(() => {
    const el = body.current;
    if (!el) return;
    const fit = () => setColumns(Math.max(1, Math.min(4, groups.length, Math.floor((el.clientWidth + COLUMN_GAP) / (COLUMN_MIN + COLUMN_GAP)))));
    fit();
    const observer = new ResizeObserver(fit);
    observer.observe(el);
    return () => observer.disconnect();
  }, [groups.length]);

  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    field.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' || e.key === 'F1') {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      } else if (e.key === 'Tab' && dialog.current) {
        const stops = [...dialog.current.querySelectorAll<HTMLElement>('input, button')];
        const i = stops.indexOf(document.activeElement as HTMLElement);
        e.preventDefault();
        stops[(i + (e.shiftKey ? stops.length - 1 : 1)) % stops.length]?.focus();
      }
    };
    window.addEventListener('keydown', onKey, true);
    return () => {
      window.removeEventListener('keydown', onKey, true);
      before?.focus();
    };
  }, [onClose]);

  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const shown = groups
    .map((g) => ({ ...g, shortcuts: g.shortcuts.filter((s) => words.every((w) => `${s.keys} ${s.does}`.toLowerCase().includes(w))) }))
    .filter((g) => g.shortcuts.length > 0);
  // A heading weighs about two rows.
  const starts = balanceColumns(
    shown.map((g) => g.shortcuts.length + 2),
    columns,
  );
  const runs = starts.map((start, i) => shown.slice(start, starts[i + 1] ?? shown.length));

  return (
    <div className="confirm-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div
        ref={dialog}
        className="shortcuts"
        role="dialog"
        aria-modal="true"
        aria-labelledby="shortcuts-title"
        // As wide as its groups need, one column each up to four: a short list is a small window.
        style={{ width: `min(calc(100vw - 48px), ${Math.max(DIALOG_MIN, Math.min(4, groups.length) * (COLUMN_WIDE + COLUMN_GAP) - COLUMN_GAP + BODY_PADDING)}px)` }}
      >
        <header className="shortcuts-head">
          <h2 id="shortcuts-title">Keyboard and mouse</h2>
          <label className="field shortcuts-filter">
            <Icon name="search" />
            <input ref={field} value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Find a key or a command" aria-label="Find a key or a command" spellCheck={false} />
          </label>
          <button className="icon-button" onClick={onClose} aria-label="Close" title="Close  Esc">
            <Icon name="close" />
          </button>
        </header>
        <div ref={body} className="shortcuts-body" style={{ gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))`, columnGap: COLUMN_GAP }}>
          {shown.length === 0 && <p className="shortcuts-none">No shortcut has “{query.trim()}” in it.</p>}
          {runs.map((run) => (
            <div key={run[0]!.title} className="shortcuts-column">
              {run.map((g) => (
                <section key={g.title} className="shortcuts-group" aria-label={g.title}>
                  <h3>{g.title}</h3>
                  <dl>
                    {g.shortcuts.map((s) => (
                      <div key={`${s.keys} ${s.does}`} className="shortcuts-row">
                        <dt>
                          <Keys keys={s.keys} />
                        </dt>
                        <dd>{s.does}</dd>
                      </div>
                    ))}
                  </dl>
                </section>
              ))}
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
