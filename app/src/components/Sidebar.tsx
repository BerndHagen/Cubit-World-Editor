import type { Library } from '../shared/api';
import { baseName, formatCount } from '../lib/format';
import { CubitIsland } from './CubitIsland';
import { Icon } from './Icon';
import './Sidebar.css';

interface Props {
  library: Library;
  /** The selected source folder, or null for all worlds. */
  source: string | null;
  onSource(source: string | null): void;
  onAddSource(): void;
  onRemoveSource(path: string): void;
  onReload(): void;
}

export function Sidebar({ library, source, onSource, onAddSource, onRemoveSource, onReload }: Props) {
  const count = (path: string | null) =>
    path === null ? library.entries.length : library.entries.filter((e) => e.source === path).length;

  return (
    <nav className="sidebar" aria-label="Library">
      <div className="sidebar-heading">
        <span>Worlds</span>
        <button className="icon-button" onClick={onReload} title="Reload the library (F5)" aria-label="Reload the library">
          <Icon name="refresh" />
        </button>
      </div>
      <button className="sidebar-item" aria-current={source === null} onClick={() => onSource(null)}>
        <span>All worlds</span>
        <span className="sidebar-count">{formatCount(count(null))}</span>
      </button>

      <div className="sidebar-heading">
        <span>Folders</span>
      </div>
      {library.sources.map((s) => (
        <div key={s.path} className="sidebar-source">
          <button
            className="sidebar-item"
            aria-current={source === s.path}
            onClick={() => onSource(s.path)}
            title={s.error ? `${s.path}\n${s.error}` : s.path}
          >
            <Icon name="folder" />
            <span className="sidebar-label">{s.isDefault ? 'Minecraft saves' : baseName(s.path)}</span>
            {s.available ? (
              <span className="sidebar-count">{formatCount(count(s.path))}</span>
            ) : (
              <span className="badge warning">Missing</span>
            )}
          </button>
          {!s.isDefault && (
            <button
              className="icon-button sidebar-remove"
              onClick={() => onRemoveSource(s.path)}
              title="Stop showing this folder. Its worlds are not deleted."
              aria-label={`Remove ${baseName(s.path)} from the library`}
            >
              <Icon name="close" size={14} />
            </button>
          )}
        </div>
      ))}
      {library.sources.length === 0 && <p className="sidebar-note">No Minecraft saves folder was found on this computer.</p>}

      <button className="button quiet sidebar-add" onClick={onAddSource}>
        <Icon name="plus" />
        Add folder
      </button>

      <div className="sidebar-art">
        <CubitIsland width={176} />
      </div>
    </nav>
  );
}
