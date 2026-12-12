import { baseName, formatCount } from '../lib/format';
import type { Library, WorldSource } from '../shared/api';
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
 * is gone says so.
 */
export function SourceTabs({ library, source, onSource, onRemove }: Props) {
  const count = (path: string | null) => (path === null ? library.entries.length : library.entries.filter((e) => e.source === path).length);
  return (
    <nav className="source-tabs" aria-label="Folders">
      <button className="source-tab" aria-pressed={source === null} onClick={() => onSource(null)}>
        All worlds <span className="source-count">{formatCount(count(null))}</span>
      </button>
      {library.sources.map((s) => (
        <span key={s.path} className="source-tab-wrap">
          <button className="source-tab" aria-pressed={source === s.path} onClick={() => onSource(s.path)} title={s.error ? `${s.path}\n${s.error}` : s.path}>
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
  );
}
