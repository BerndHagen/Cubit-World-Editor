import { useEffect, useRef, useState } from 'react';

import type { ShortcutGroup } from '../lib/shortcuts';
import { Icon } from './Icon';
import './ShortcutsDialog.css';

/**
 * Every shortcut at a glance, in columns by what it is for, with a filter.
 * Esc or the close button closes it; focus starts in the filter and goes
 * back where it was.
 */
export function ShortcutsDialog({ groups, onClose }: { groups: ShortcutGroup[]; onClose(): void }) {
  const [query, setQuery] = useState('');
  const field = useRef<HTMLInputElement>(null);
  const dialog = useRef<HTMLDivElement>(null);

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

  return (
    <div className="confirm-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div ref={dialog} className="shortcuts" role="dialog" aria-modal="true" aria-labelledby="shortcuts-title">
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
        <div className="shortcuts-body">
          {shown.length === 0 && <p className="shortcuts-none">No shortcut has “{query.trim()}” in it.</p>}
          {shown.map((g) => (
            <section key={g.title} className="shortcuts-group" aria-label={g.title}>
              <h3>{g.title}</h3>
              <dl>
                {g.shortcuts.map((s) => (
                  <div key={`${s.keys} ${s.does}`} className="shortcuts-row">
                    <dt>
                      <span className="kbd">{s.keys}</span>
                    </dt>
                    <dd>{s.does}</dd>
                  </div>
                ))}
              </dl>
            </section>
          ))}
        </div>
      </div>
    </div>
  );
}
