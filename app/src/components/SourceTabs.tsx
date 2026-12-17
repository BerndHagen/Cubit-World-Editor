import { useCallback, useEffect, useRef, useState } from 'react';

import { api } from '../api';
import { baseName, formatCount } from '../lib/format';
import type { Library, WorldSource } from '../shared/api';
import { useContextMenu } from './ContextMenu';
import { Icon } from './Icon';
import './SourceTabs.css';

interface Props {
  library: Library;
  /** The folder shown, or null for every world. */
  source: string | null;
  onSource(source: string | null): void;
  onRemove(path: string): void;
}

/** How the library names a folder of worlds. */
export function sourceLabel(s: Pick<WorldSource, 'path' | 'isDefault' | 'edition' | 'qualifier'>): string {
  if (!s.isDefault) return baseName(s.path);
  if (s.edition !== 'bedrock') return 'Minecraft saves';
  // Beside another of the game's folders, short: the tab's tooltip gives the whole path.
  return s.qualifier ? `Bedrock, ${s.qualifier === 'shared' ? 'shared' : `…${s.qualifier}`}` : 'Bedrock worlds';
}

/**
 * The folders the library shows worlds from, as tabs over the worlds: All
 * worlds first, then each folder with its count. A folder the user added
 * can be taken out of the library (its worlds stay on disk); a folder that
 * is gone says so. Past the room there is, the tabs scroll, with buttons at
 * the ends that say so; the chosen tab is always scrolled into view.
 */
export function SourceTabs({ library, source, onSource, onRemove }: Props) {
  const count = (path: string | null) => (path === null ? library.entries.length : library.entries.filter((e) => e.source === path).length);
  const strip = useRef<HTMLElement>(null);
  const openMenu = useContextMenu();
  const [more, setMore] = useState({ before: false, after: false });
  const measure = useCallback(() => {
    const el = strip.current;
    if (!el) return;
    const before = el.scrollLeft > 1;
    const after = el.scrollLeft + el.clientWidth < el.scrollWidth - 1;
    setMore((m) => (m.before === before && m.after === after ? m : { before, after }));
  }, []);
  useEffect(() => {
    const el = strip.current;
    if (!el) return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    for (const child of el.children) observer.observe(child);
    measure();
    return () => observer.disconnect();
  }, [measure, library.sources.length]);
  useEffect(() => {
    strip.current?.querySelector('[aria-pressed="true"]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }, [source]);
  const scroll = (direction: -1 | 1) => strip.current?.scrollBy({ left: direction * strip.current.clientWidth * 0.8, behavior: 'smooth' });
  return (
    <div className="source-tabs-frame">
      {more.before && (
        <button className="source-scroll" onClick={() => scroll(-1)} aria-label="Show earlier folders" title="Earlier folders">
          <Icon name="chevronLeft" size={14} />
        </button>
      )}
    <nav ref={strip} className="source-tabs" aria-label="Folders" onScroll={measure}>
      <button className="source-tab" aria-pressed={source === null} onClick={() => onSource(null)}>
        All worlds <span className="source-count">{formatCount(count(null))}</span>
      </button>
      {library.sources.map((s) => (
        <span key={s.path} className="source-tab-wrap">
          <button
            className="source-tab"
            aria-pressed={source === s.path}
            onClick={() => onSource(s.path)}
            onContextMenu={(e) => {
              e.preventDefault();
              openMenu(e, [
                { label: 'Show its worlds', run: () => onSource(s.path) },
                { label: 'Copy folder path', run: () => void api.copyText(s.path) },
                ...(s.isDefault ? [] : (['separator', { label: 'Remove from the library', run: () => onRemove(s.path) }] as const)),
              ]);
            }}
            title={s.error ? `${s.path}\n${s.error}` : s.path}
          >
            <Icon name="folder" size={14} />
            <span className="source-label">{sourceLabel(s)}</span>
            {s.available ? <span className="source-count">{formatCount(count(s.path))}</span> : <span className="badge warning">Missing</span>}
          </button>
          {!s.isDefault && (
            <button
              className="source-remove"
              onClick={() => onRemove(s.path)}
              title="Stop showing this folder. Its worlds are not deleted."
              aria-label={`Remove ${sourceLabel(s)} from the library`}
            >
              <Icon name="close" size={12} />
            </button>
          )}
        </span>
      ))}
    </nav>
      {more.after && (
        <button className="source-scroll" onClick={() => scroll(1)} aria-label="Show more folders" title="More folders">
          <Icon name="chevron" size={14} />
        </button>
      )}
    </div>
  );
}
