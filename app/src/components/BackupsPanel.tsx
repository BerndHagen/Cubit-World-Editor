import { useEffect, useState } from 'react';

import { api } from '../api';
import { formatBytes, formatDate, formatQuantity, formatRelative } from '../lib/format';
import type { BackupInfo } from '../shared/api';
import { ConfirmDialog } from './ConfirmDialog';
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
  /** Edits staged in Cubit and not saved: a restore drops them. */
  staged: number;
  /** After a restore: the world on disk changed. */
  onRestored(): void;
}

/**
 * The world's backups, newest first, with "Back up now" and a Restore on
 * each. A restore asks first and says what happens: the world becomes as
 * it was then, its state now is kept as a backup, so the restore can be
 * taken back, and unsaved edits in Cubit are dropped.
 */
export function BackupsPanel({ folder, inUse, staged, onRestored }: Props) {
  const [state, setState] = useState<State>({ status: 'loading' });
  const [busy, setBusy] = useState(false);
  const [asking, setAsking] = useState<BackupInfo | null>(null);
  const [done, setDone] = useState<string | null>(null);

  useEffect(() => setDone(null), [folder]);

  const restore = () => {
    const b = asking;
    setAsking(null);
    if (!b) return;
    setBusy(true);
    setDone(null);
    api.world
      .restoreBackup(folder, b.id)
      .then(
        (r) => {
          setState({ status: 'ready', backups: r.backups });
          setDone(
            r.changed === 0
              ? 'The world was already as it was then; nothing changed.'
              : `Restored: ${formatQuantity(r.changed, 'file')} put back as they were ${formatRelative(b.created)}. The world as it was before is kept as the backup “Before restoring ${b.label}”${r.droppedStaged ? '; the unsaved edits in Cubit were dropped' : ''}.`,
          );
          onRestored();
        },
        (e: Error) => setState((s) => ({ status: 'error', message: e.message, backups: s.status === 'loading' ? [] : s.backups })),
      )
      .finally(() => setBusy(false));
  };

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
      {done && (
        <p className="backups-done" role="status">
          {done}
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
              <span className="backups-size">{formatBytes(b.sizeBytes)}</span>
              <button
                className="link-button"
                onClick={() => setAsking(b)}
                disabled={busy || inUse}
                title={inUse ? 'Close the world in Minecraft first' : `Put the world back as it was ${formatDate(b.created)}`}
                aria-label={`Restore the backup from ${formatDate(b.created)}`}
              >
                Restore
              </button>
            </li>
          ))}
        </ul>
      )}
      {asking && (
        <ConfirmDialog title={`Restore the backup from ${formatDate(asking.created)}?`} confirm="Restore" onConfirm={restore} onCancel={() => setAsking(null)}>
          {`The world becomes as it was then (${asking.label}). The world as it is now is backed up first, so you can go back by restoring that backup.`}
          {staged > 0 ? ` The ${formatQuantity(staged, 'unsaved edit')} in Cubit ${staged === 1 ? 'is' : 'are'} dropped: ${staged === 1 ? 'it was' : 'they were'} made on the world as it is now.` : ''}
        </ConfirmDialog>
      )}
    </section>
  );
}
