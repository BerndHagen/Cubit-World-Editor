import { useEffect, useState } from 'react';

import { api } from '../api';
import { formatBytes, formatDate, formatRelative } from '../lib/format';
import type { BackupInfo } from '../shared/api';
import { Icon } from './Icon';
import './BackupsPanel.css';

type State =
  | { status: 'loading' }
  | { status: 'ready'; backups: BackupInfo[] }
  | { status: 'error'; message: string; backups: BackupInfo[] };

interface Props {
  folder: string;
  /** The game has the world open, so a backup could copy files it is writing. */
  inUse: boolean;
}

/** The world's backups, newest first, with "Back up now". */
export function BackupsPanel({ folder, inUse }: Props) {
  const [state, setState] = useState<State>({ status: 'loading' });
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let current = true;
    setState({ status: 'loading' });
    api.world.backups(folder).then(
      (backups) => current && setState({ status: 'ready', backups }),
      (e: Error) => current && setState({ status: 'error', message: e.message, backups: [] }),
    );
    return () => {
      current = false;
    };
  }, [folder]);

  const backUp = () => {
    setBusy(true);
    api.world
      .backUp(folder)
      .then(
        (backups) => setState({ status: 'ready', backups }),
        (e: Error) =>
          setState((s) => ({ status: 'error', message: e.message, backups: s.status === 'loading' ? [] : s.backups })),
      )
      .finally(() => setBusy(false));
  };

  const backups = state.status === 'loading' ? [] : state.backups;
  return (
    <section className="backups" aria-labelledby="backups-title">
      <div className="backups-head">
        <h3 id="backups-title">Backups</h3>
        <button
          className="button quiet"
          onClick={backUp}
          disabled={busy || inUse}
          title={inUse ? 'Close the world in Minecraft first' : 'Back up every file of the world now'}
        >
          <Icon name="shield" />
          {busy ? 'Backing up...' : 'Back up now'}
        </button>
      </div>
      {state.status === 'error' && (
        <p className="backups-error selectable" role="alert">
          {state.message}
        </p>
      )}
      {state.status === 'loading' ? (
        <p className="backups-note">Reading backups...</p>
      ) : backups.length === 0 ? (
        <p className="backups-note">No backups yet. Cubit backs a world up before it first changes it.</p>
      ) : (
        <ul className="backups-list">
          {backups.map((b) => (
            <li key={b.id} title={`${formatDate(b.created)}, ${b.files} files`}>
              <span className="backups-label">{b.label}</span>
              <span className="backups-when">{formatRelative(b.created)}</span>
              <span className="backups-size mono">{formatBytes(b.sizeBytes)}</span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
