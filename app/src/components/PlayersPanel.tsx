import { useEffect, useState } from 'react';

import { api } from '../api';
import { formatQuantity, formatRelative } from '../lib/format';
import { viewStartFor, whereLabel } from '../lib/players';
import type { PlayerList, ViewStart } from '../shared/api';
import './PlayersPanel.css';

/** Rows shown before "Show all". */
const FIRST_ROWS = 6;

type State = { kind: 'loading' } | { kind: 'ready'; list: PlayerList } | { kind: 'error'; message: string };

/** An 8 x 8 face as a data URL, drawn large with crisp pixels by CSS. */
function faceUrl(rgba: Uint8Array): string {
  const canvas = document.createElement('canvas');
  canvas.width = 8;
  canvas.height = 8;
  canvas.getContext('2d')!.putImageData(new ImageData(new Uint8ClampedArray(rgba), 8, 8), 0, 0);
  return canvas.toDataURL();
}

/**
 * Everyone the world has saved, with the face the game shows for them
 * without their own skin, and where they last stood. "Open here" starts the
 * 3D view at their eyes.
 */
export function PlayersPanel({ folder, canOpen, onOpenAt }: { folder: string; canOpen: boolean; onOpenAt(start: ViewStart): void }) {
  const [state, setState] = useState<State>({ kind: 'loading' });
  const [faces, setFaces] = useState<Map<string, { url: string | null; own: boolean; name: string | null }>>(new Map());
  const [all, setAll] = useState(false);

  useEffect(() => {
    let stale = false;
    setState({ kind: 'loading' });
    setFaces(new Map());
    setAll(false);
    api.world
      .players(folder)
      .then(async (list) => {
        if (stale) return;
        setState({ kind: 'ready', list });
        const uuids = list.players.map((p) => p.uuid).filter((u): u is string => u !== null);
        if (uuids.length === 0) return;
        const drawn = await api.world.faces(folder, uuids.slice(0, 1000));
        if (stale) return;
        const next = new Map<string, { url: string | null; own: boolean; name: string | null }>();
        drawn.forEach((f, i) => next.set(uuids[i]!, { url: f.face ? faceUrl(f.face) : null, own: f.own, name: f.name }));
        setFaces(next);
      })
      .catch((e: Error) => !stale && setState({ kind: 'error', message: e.message }));
    return () => {
      stale = true;
    };
  }, [folder]);

  const list = state.kind === 'ready' ? state.list : null;
  const players = list?.players ?? [];
  const shown = all ? players : players.slice(0, FIRST_ROWS);

  return (
    <section className="players" aria-labelledby="players-heading" aria-busy={state.kind === 'loading'}>
      <div className="players-head">
        <h3 id="players-heading">Players</h3>
        {players.length > 0 && <span className="players-count">{formatQuantity(players.length, 'player')}</span>}
      </div>
      {state.kind === 'loading' && <p className="players-note">Reading players...</p>}
      {state.kind === 'error' && (
        <p className="players-note error selectable" role="alert">
          {state.message}
        </p>
      )}
      {list && players.length === 0 && <p className="players-note">Nobody has played this world yet.</p>}
      {shown.length > 0 && (
        <ul className="players-list">
          {shown.map((p, i) => {
            const start = viewStartFor(p);
            const shown = p.uuid ? faces.get(p.uuid) : undefined;
            const face = shown?.url ?? undefined;
            const known = p.name ?? shown?.name ?? null;
            const name = known ?? 'Unknown name';
            const where = whereLabel(p);
            const seen = p.lastSeen !== null ? formatRelative(p.lastSeen) : null;
            return (
              <li key={p.uuid ?? `host-${i}`} title={p.uuid ? `${known ?? 'Name unknown'}\n${p.uuid}\n${shown?.own ? 'Their own skin' : 'The game\u2019s default skin for them'}` : undefined}>
                {face ? <img className="players-face" src={face} alt="" width={24} height={24} data-own={shown?.own ? 'true' : 'false'} /> : <span className="players-face" aria-hidden="true" />}
                <div className="players-text">
                  <span className={`players-name selectable${known ? '' : ' unknown'}`}>
                    {name}
                    {p.host && <span className="players-host"> (host)</span>}
                  </span>
                  <span className="players-where">{[where, seen].filter(Boolean).join(', ')}</span>
                </div>
                <button
                  className="link-button"
                  disabled={!canOpen || !start}
                  aria-label={`Open the 3D view where ${name} stood`}
                  title={start ? 'Open the 3D view where they stood, looking where they looked' : 'The 3D view cannot show where they are'}
                  onClick={() => start && onOpenAt(start)}
                >
                  Open here
                </button>
              </li>
            );
          })}
        </ul>
      )}
      {players.length > FIRST_ROWS && (
        <button className="link-button players-more" onClick={() => setAll(!all)}>
          {all ? 'Show fewer' : `Show all ${players.length}`}
        </button>
      )}
      {list && list.unreadable.length > 0 && (
        <p className="players-note" title={list.unreadable.join('\n')}>
          {formatQuantity(list.unreadable.length, 'player file')} could not be read.
        </p>
      )}
    </section>
  );
}
