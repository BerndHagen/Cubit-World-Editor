import { rowKeys } from '../lib/keys';
import type { ObjectEntry, ObjectKey } from '../shared/api';
import { formatCount } from '../lib/format';
import { keyText, kindName, sameKey } from '../lib/objects';
import './PlacesPanel.css';
import './FindPanel.css';
import './ObjectsTab.css';

interface Props {
  /** What the selection (or the area around the camera) holds; null before it is read. */
  entries: ObjectEntry[] | null;
  /** Where they were read: "in the selection" or "around the camera". */
  where: string;
  picked: ObjectKey | null;
  onPick(entry: ObjectEntry): void;
  onGo(entry: ObjectEntry): void;
  onRefresh(): void;
  ready: boolean;
}

/** The Objects tab: the block entities and entities of the selection, to pick, go to or edit. */
export function ObjectsTab({ entries, where, picked, onPick, onGo, onRefresh, ready }: Props) {
  const blocks = entries?.filter((e) => e.key.block).length ?? 0;
  const entities = (entries?.length ?? 0) - blocks;
  return (
    <div className="find">
      <p className={`find-status${entries ? '' : ' places-muted'}`} role="status">
        {entries === null
          ? 'Choose Inspect (I) or refresh to list what is here.'
          : `${formatCount(blocks)} ${blocks === 1 ? 'block entity' : 'block entities'} and ${formatCount(entities)} ${entities === 1 ? 'entity' : 'entities'} ${where}. Click one to edit it.`}
        <button className="link-button find-clear" disabled={!ready} onClick={onRefresh}>
          Refresh
        </button>
      </p>
      {entries && entries.length > 0 && (
        <div className="places-list find-list" role="table" aria-label="Objects">
          <div className="places-row objects-row places-header" role="row">
            <span role="columnheader">Kind</span>
            <span role="columnheader">Name or holds</span>
            <span role="columnheader">X Y Z</span>
            <span role="columnheader" />
          </div>
          <div className="places-body" tabIndex={0} aria-label="Objects; the arrow keys choose one, Enter opens it" onKeyDown={rowKeys}>
            {entries.map((e) => (
              <div
                key={keyText(e.key)}
                className={`places-row objects-row${sameKey(e.key, picked) ? ' objects-picked' : ''}`}
                role="row"
                data-row
                tabIndex={-1}
                aria-selected={sameKey(e.key, picked)}
                onClick={() => onPick(e)}
              >
                <span role="cell" className="places-name">
                  <button className="link-button objects-pick" data-open tabIndex={-1} onClick={(ev) => { ev.stopPropagation(); onPick(e); }} title={e.id}>
                    {kindName(e.id)}
                  </button>
                </span>
                <span role="cell" className="objects-holds" title={[e.name, e.summary].filter(Boolean).join(': ')}>
                  {e.name ? <strong>{e.name}</strong> : null}
                  {e.name && e.summary ? ': ' : ''}
                  {e.summary}
                  {e.tamed ? ' (pet)' : ''}
                  {e.riders > 0 ? ` (${e.riders} riding)` : ''}
                </span>
                <span role="cell" className="mono">
                  {e.key.block ? e.position.join(' ') : e.position.map((v) => v.toFixed(1)).join(' ')}
                </span>
                <span role="cell" className="places-actions">
                  <button className="link-button" onClick={(ev) => { ev.stopPropagation(); onGo(e); }} aria-label={`Go to ${kindName(e.id)} at ${e.position.map((v) => Math.floor(v)).join(' ')}`}>
                    Go
                  </button>
                </span>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
