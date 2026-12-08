import type { LibraryEntry, ViewStart } from '../shared/api';
import { baseName, formatBytes, formatCount, formatDate, formatQuantity } from '../lib/format';
import type { CheckState } from '../lib/check';
import { BackupsPanel } from './BackupsPanel';
import { CheckPanel } from './CheckPanel';
import { Icon } from './Icon';
import { PlayersPanel } from './PlayersPanel';
import { WorldIcon } from './WorldIcon';
import './WorldDetails.css';

interface Props {
  entry: LibraryEntry | null;
  check: CheckState | undefined;
  /** True while another world is being checked. */
  busy: boolean;
  onOpen(): void;
  /** Opens the 3D view at a place, such as where a player stood. */
  onOpenAt(start: ViewStart): void;
  onCheck(): void;
  onCancelCheck(): void;
  onShowInFolder(): void;
}

const IN_USE = "Open in Minecraft or a server. Close it there to check or back it up.";

function Fact({ label, children, mono = false }: { label: string; children: React.ReactNode; mono?: boolean }) {
  return (
    <>
      <dt>{label}</dt>
      <dd className={mono ? 'mono selectable' : 'selectable'}>{children}</dd>
    </>
  );
}

export function WorldDetails({ entry, check, busy, onOpen, onOpenAt, onCheck, onCancelCheck, onShowInFolder }: Props) {
  if (!entry) {
    return (
      <aside className="details details-empty" aria-label="World details">
        <p>Select a world to see its details.</p>
      </aside>
    );
  }
  const w = entry.world;
  const running = check?.status === 'running';

  return (
    <aside className="details" aria-label="World details">
      {!w && (
        <div className="details-head">
          <WorldIcon folder={entry.folder} hasIcon={false} size={48} />
          <div className="details-title">
            <h2>{baseName(entry.folder)}</h2>
            <span>This world can't be read</span>
          </div>
        </div>
      )}

      {entry.error && (
        <p className="details-error selectable" role="alert">
          {entry.error}
        </p>
      )}

      {!w && entry.inUse && (
        <p className="details-in-use" role="status">
          {IN_USE}
        </p>
      )}

      <div className="details-commands">
        <button className="button primary details-open" onClick={onOpen} disabled={!w} title="Open the world in 3D to look around and edit it">
          <Icon name="cube" />
          <span>{w ? `Open ${w.name}` : 'Open'}</span>
        </button>
        <div className="details-actions">
          <button
            className="button"
            onClick={onCheck}
            disabled={!w || running || busy || entry.inUse}
            title={
              entry.inUse
                ? 'Close the world in Minecraft first'
                : 'Read every chunk and data file and confirm that Cubit writes each one back exactly. The world is not changed.'
            }
          >
            <Icon name="shield" />
            Check world
          </button>
          <button className="button" onClick={onShowInFolder} title="Show in folder" aria-label="Show in folder">
            <Icon name="folder" />
          </button>
        </div>
      </div>

      {w && (
        <section className="details-section" aria-labelledby="details-heading">
          <h3 id="details-heading">Details</h3>
          <dl className="details-facts">
            {entry.inUse && (
              <>
                <dt>In use</dt>
                <dd className="details-in-use" role="status">
                  {IN_USE}
                </dd>
              </>
            )}
            <Fact label="Game mode">
              {w.gameMode ?? 'Unknown'}
              {w.hardcore && <span className="badge danger">Hardcore</span>}
            </Fact>
            <Fact label="Last played">{w.lastPlayed ? formatDate(w.lastPlayed) : 'Never'}</Fact>
            <Fact label="Seed" mono>
              {w.seed ?? 'Unknown'}
            </Fact>
            <Fact label="Data version">{w.dataVersion ?? 'Unknown'}</Fact>
            <Fact label="Size">{formatBytes(w.sizeBytes)}</Fact>
            <Fact label="Chunks">
              {formatCount(w.chunks)} in {formatQuantity(w.blockFiles, 'region file')}
            </Fact>
            <Fact label="Folder" mono>
              <span className="details-path" title={entry.folder}>
                {entry.folder}
              </span>
            </Fact>
          </dl>
        </section>
      )}

      {w && <PlayersPanel folder={entry.folder} canOpen onOpenAt={onOpenAt} />}

      <CheckPanel folder={entry.folder} check={check} onCancel={onCancelCheck} />

      {w && <BackupsPanel folder={entry.folder} inUse={entry.inUse} />}
    </aside>
  );
}
