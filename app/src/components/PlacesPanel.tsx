import { useEffect, useState, type RefObject } from 'react';

import { formatBytes, formatCount, formatDate } from '../lib/format';
import { openRow, rowKeys } from '../lib/keys';
import { pointIn, stepText } from '../lib/number';
import { chunkOf, duration, facing, parseGoTo, regionFile } from '../lib/places';
import type { Dimension, MoveKind, PlaceInfo } from '../shared/api';
import { Icon } from './Icon';
import { NumberField } from './NumberField';
import './PlacesPanel.css';

/** A place in the list: the spawn, a player, or a bookmark. */
export interface PlaceRow {
  id: string;
  kind: 'spawn' | 'player' | 'bookmark';
  name: string;
  dimension: Dimension;
  position: [number, number, number];
}

const DIMENSION_LABEL: Record<Dimension, string> = { overworld: 'Overworld', nether: 'Nether', end: 'End' };

interface Props {
  /** Where the camera is, once the view runs. */
  here: { dimension: Dimension; position: [number, number, number]; yaw: number } | null;
  /** What is known about the camera's place; null until it is read. */
  info: PlaceInfo | null;
  places: PlaceRow[];
  onGoTo(x: number, y: number | null, z: number): void;
  onGo(row: PlaceRow): void;
  onRename(id: string, name: string): void;
  onRemove(id: string): void;
  /** Keeps where the camera is as a bookmark. */
  onBookmark(): void;
  /** Blocks above `y` are left out of the view when `on`. */
  cut: { on: boolean; y: number };
  onCut(cut: { on: boolean; y: number }): void;
  /** Up or down a floor, or through the wall ahead. */
  onMove(kind: MoveKind): void;
  /** The first coordinate field, which Ctrl+G focuses. */
  goToRef: RefObject<HTMLInputElement | null>;
  disabled: boolean;
  /** A Bedrock world: its chunks are in its database, not in region files. */
  bedrock?: boolean;
}

/** The Places tab: going to coordinates, the camera's place, and the spawn, players and bookmarks. */
export function PlacesPanel(props: Props) {
  const { here, info } = props;
  const [x, setX] = useState('');
  const [y, setY] = useState('');
  const [z, setZ] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  const go = () => {
    const target = parseGoTo(x, y, z);
    if ('problem' in target) {
      setProblem(target.problem);
      return;
    }
    setProblem(null);
    props.onGoTo(target.x, target.y, target.z);
  };
  const block = here ? here.position.map(Math.floor) : null;
  /** A coordinate to go to: empty until typed; the arrow keys step it, from where the camera is. */
  const coordinate = (axis: 0 | 1 | 2, value: string, set: (v: string) => void) => ({
    className: 'mono',
    'aria-label': `Go to ${'XYZ'[axis]}`,
    placeholder: 'XYZ'[axis],
    title: `${axis === 1 ? 'Empty to land on the ground. ' : ''}Up and Down change it by 1, with Shift by 10; pasting three coordinates fills all three.`,
    value,
    onChange: (e: React.ChangeEvent<HTMLInputElement>) => set(e.target.value),
    onPaste: (e: React.ClipboardEvent) => {
      const p = pointIn(e.clipboardData.getData('text'));
      if (!p) return;
      e.preventDefault();
      setX(String(p[0]));
      setY(String(p[1]));
      setZ(String(p[2]));
      setProblem(null);
    },
    onKeyDown: (e: React.KeyboardEvent) => {
      if (e.key === 'Enter') return go();
      const next = stepText(value, e, { decimals: 2, from: block?.[axis] });
      if (next === null) return;
      e.preventDefault();
      set(next);
    },
  });
  const chunk = info?.chunk ?? null;
  return (
    <div className="places">
      <div className="places-here">
        <div className="places-goto" role="group" aria-label="Go to">
          <span className="places-label">Go to</span>
          <input ref={props.goToRef} {...coordinate(0, x, setX)} />
          <input {...coordinate(1, y, setY)} />
          <input {...coordinate(2, z, setZ)} />
          <button className="button" disabled={props.disabled} onClick={go} title="Enter; leave Y empty to land on the ground">
            Go
          </button>
        </div>
        {problem ? (
          <p className="places-problem" role="alert">
            {problem}
          </p>
        ) : block && here ? (
          <dl className="places-facts" aria-label="Here">
            <dt>Here</dt>
            <dd>
              <span className="mono">{block.join(' ')}</span>, facing {facing(here.yaw)}
            </dd>
            <dt>Chunk</dt>
            <dd title={`Block ${((block[0]! % 16) + 16) % 16} ${((block[2]! % 16) + 16) % 16} of the chunk`}>
              <span className="mono">{chunkOf(block[0]!, block[2]!).join(' ')}</span>
              {!props.bedrock && (
                <>
                  {' '}
                  in <span className="mono">{regionFile(block[0]!, block[2]!)}</span>
                </>
              )}
              {chunk?.staged && <span className="places-note">, edited</span>}
            </dd>
            {chunk && props.bedrock ? (
              <>
                <dt>Stored</dt>
                <dd>
                  {`In the world's database, ${formatCount(chunk.sections)} ${chunk.sections === 1 ? 'sub-chunk' : 'sub-chunks'}, ${formatCount(chunk.blockEntities)} with data`}
                  {info?.biome && <>, {info.biome.replace(/^minecraft:/, '').replace(/_/g, ' ')}</>}
                </dd>
              </>
            ) : chunk ? (
              <>
                <dt>Stored</dt>
                <dd>
                  {chunk.status?.replace(/^minecraft:/, '') ?? 'no status'}
                  {chunk.storedBytes != null && `, ${formatBytes(chunk.storedBytes)}${chunk.compression ? ` ${chunk.compression}` : ''}`}
                  {chunk.external && ', in its own .mcc file'}
                  {chunk.written != null && `, written ${formatDate(chunk.written)}`}
                </dd>
                <dt title="How long players have spent near the chunk, all together; local difficulty rises with it">Inhabited</dt>
                <dd>
                  {chunk.inhabitedTicks != null ? duration(chunk.inhabitedTicks) : 'unknown'}
                  {info?.biome && <>, {info.biome.replace(/^minecraft:/, '').replace(/_/g, ' ')}</>}
                  {`, ${formatCount(chunk.blockEntities)} with data`}
                </dd>
              </>
            ) : (
              info && (
                <>
                  <dt>Stored</dt>
                  <dd className="places-muted">Not generated</dd>
                </>
              )
            )}
          </dl>
        ) : (
          <p className="places-muted">The view is still opening.</p>
        )}
        <div className="places-cut-row">
          <label className="checkbox places-cut" title="Leaves out every block above this height, to see inside buildings and caves. X turns it on at the camera's height.">
            <input type="checkbox" checked={props.cut.on} onChange={(e) => props.onCut({ ...props.cut, on: e.target.checked })} />
            Cut away above Y
          </label>
          <span className="places-cut-y">
            <NumberField label="Cut height" value={props.cut.y} min={-4096} max={4096} onCommit={(v) => props.onCut({ on: true, y: v })} />
          </span>
          <div className="places-moves" role="group" aria-label="Move">
            <button className="icon-button" disabled={props.disabled} aria-label="Up a floor" title="Up a floor: through the ceiling, onto the floor above  E" onClick={() => props.onMove('up')}>
              <Icon name="floorUp" />
            </button>
            <button className="icon-button" disabled={props.disabled} aria-label="Down a floor" title="Down a floor: below the floor, onto the one under it  Q" onClick={() => props.onMove('down')}>
              <Icon name="floorDown" />
            </button>
            <button className="icon-button" disabled={props.disabled} aria-label="Through the wall" title="Through the wall ahead, to the first room beyond it  Shift+J. J goes onto the block under the cursor." onClick={() => props.onMove('through')}>
              <Icon name="through" />
            </button>
          </div>
        </div>
      </div>
      <div className="places-list">
        {/* The list's own command, in a row level with Go to on the left. */}
        <div className="places-list-bar">
          <button className="button" disabled={props.disabled || !here} onClick={props.onBookmark} title="Keeps where the camera is as a bookmark, named so you can find it again  Ctrl+D">
            <Icon name="plus" size={14} />
            Bookmark here
          </button>
        </div>
        <div className="places-table" role="table" aria-label="Places">
          <div className="places-row places-header" role="row">
            <span role="columnheader">Place</span>
            <span role="columnheader">Dimension</span>
            <span role="columnheader">X Y Z</span>
            <span role="columnheader">
              <span className="visually-hidden">Actions</span>
            </span>
          </div>
          <div className="places-body" tabIndex={0} aria-label="Places; the arrow keys choose one, Enter goes there, F2 renames a bookmark, Delete removes it" onKeyDown={rowKeys}>
            {props.places.length === 0 ? (
              <p className="places-muted places-empty">No spawn, players or bookmarks yet.</p>
            ) : (
              props.places.map((row) => (
                <div key={row.id} className="places-row" role="row" data-row tabIndex={-1} onDoubleClick={openRow}>
                  <span role="cell" className="places-name">
                    {row.kind === 'bookmark' ? (
                      <NameField value={row.name} onCommit={(name) => props.onRename(row.id, name)} />
                    ) : (
                      <span title={row.name}>
                        {row.name}
                        <span className="places-kind">{row.kind === 'spawn' ? 'spawn' : 'player'}</span>
                      </span>
                    )}
                  </span>
                  <span role="cell">{DIMENSION_LABEL[row.dimension]}</span>
                  <span role="cell" className="mono">
                    {row.position.map(Math.floor).join(' ')}
                  </span>
                  <span role="cell" className="places-actions">
                    <button className="link-button" data-open tabIndex={-1} disabled={props.disabled} onClick={() => props.onGo(row)} aria-label={`Go to ${row.name}`}>
                      Go
                    </button>
                    {row.kind === 'bookmark' ? (
                      <button className="icon-button" data-remove tabIndex={-1} aria-label={`Remove ${row.name}`} title="Remove  Del" onClick={() => props.onRemove(row.id)}>
                        <Icon name="close" size={14} />
                      </button>
                    ) : (
                      // The remove button's place, so Go stands in one column.
                      <span className="places-no-remove" />
                    )}
                  </span>
                </div>
              ))
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

/** A bookmark's name, edited in place: Enter or leaving it renames, Esc keeps it. */
function NameField({ value, onCommit }: { value: string; onCommit(name: string): void }) {
  const [text, setText] = useState(value);
  useEffect(() => setText(value), [value]);
  return (
    <input
      className="places-name-input"
      data-rename
      tabIndex={-1}
      title="F2 renames it"
      aria-label={`Name of ${value}`}
      value={text}
      maxLength={80}
      spellCheck={false}
      onChange={(e) => setText(e.target.value)}
      onBlur={() => (text.trim() ? onCommit(text) : setText(value))}
      onKeyDown={(e) => {
        if (e.key === 'Enter') (e.target as HTMLInputElement).blur();
        if (e.key === 'Escape') {
          setText(value);
          (e.target as HTMLInputElement).blur();
        }
      }}
    />
  );
}
