import type { ConvertTarget, LibraryEntry, ViewStart } from '../shared/api';
import { DIMENSIONS } from '../lib/dimensions';
import { baseName, formatBytes, formatCount, formatDate, formatQuantity, formatRelative } from '../lib/format';
import type { CheckState } from '../lib/check';
import type { ConvertState } from '../lib/convert';
import { BackupsPanel } from './BackupsPanel';
import { BlockGlyph } from './BlockGlyph';
import { CheckPanel } from './CheckPanel';
import { ConvertPanel } from './ConvertPanel';
import { Icon } from './Icon';
import { PlayersPanel } from './PlayersPanel';
import { WorldIcon } from './WorldIcon';
import { WorldPreview } from './WorldPreview';
import './WorldDetails.css';

interface Props {
  entry: LibraryEntry | null;
  /** The world's picture as the library has drawn it, shown until its preview turns. */
  poster: string | null;
  check: CheckState | undefined;
  /** True while another world is being checked. */
  busy: boolean;
  onOpen(): void;
  /** Opens the 3D view at a place, such as where a player stood. */
  onOpenAt(start: ViewStart): void;
  onCheck(): void;
  onCancelCheck(): void;
  /** The world's conversion, and whether its panel is open. */
  convert: ConvertState | undefined;
  convertOpen: boolean;
  onConvertOpen(open: boolean): void;
  onConvert(target: ConvertTarget, name: string, place: string, player: string | null): void;
  onCancelConvert(): void;
  onShowWorld(folder: string): void;
  onShowInFolder(): void;
  /** Opens the world's settings and game rules. */
  onWorldData(): void;
  /** Drops the edits staged in Cubit, after asking. */
  onDiscardStaged(): void;
  /** The world on disk changed, as after a restore: the library reads it again. */
  onChanged(): void;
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

export function WorldDetails({ entry, poster, check, busy, onOpen, onOpenAt, onCheck, onCancelCheck, convert, convertOpen, onConvertOpen, onConvert, onCancelConvert, onShowWorld, onShowInFolder, onWorldData, onDiscardStaged, onChanged }: Props) {
  if (!entry) {
    return (
      <aside className="details details-empty" aria-label="World details">
        <p>Select a world to see its details.</p>
      </aside>
    );
  }
  const w = entry.world;
  const running = check?.status === 'running';
  const staged = entry.staged?.names ?? [];
  const facts = w
    ? [`${w.edition === 'bedrock' ? 'Bedrock' : 'Java'} Edition ${w.version ?? '(version unknown)'}`, w.gameMode, w.lastPlayed ? `played ${formatRelative(w.lastPlayed)}` : null].filter(Boolean).join(', ')
    : '';

  return (
    <aside className="details" aria-label="World details">
      {w && (
        <div className="details-hero">
          {/* The world turning around its spawn, with the dimensions it has chunks in. */}
          <div className="details-preview">
            <WorldPreview folder={entry.folder} hasIcon={Boolean(w.icon)} hasSpawn={Boolean(w.spawn)} poster={poster} />
            <ul className="details-dims" aria-label="Dimensions">
              {DIMENSIONS.map((d) => {
                const chunks = d.chunks(w);
                return (
                  <li key={d.id} className={chunks > 0 ? 'has' : 'none'} title={chunks > 0 ? `${formatCount(chunks)} chunks in the ${d.label}` : `No chunks in the ${d.label} yet`}>
                    <BlockGlyph faces={d.glyph} />
                    {d.label}
                  </li>
                );
              })}
            </ul>
          </div>
          <div className="details-name">
            <h2 title={w.name}>{w.name}</h2>
            <span>{facts}</span>
          </div>
        </div>
      )}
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
          <button className="button" onClick={onWorldData} disabled={!w} title={w?.edition === 'bedrock' ? "The world's settings, game rules and players: game mode, difficulty, spawn, time, weather" : "The world's settings and game rules: game mode, difficulty, spawn, time, weather"}>
            <Icon name="worldData" />
            World data
          </button>
          <button
            className="button"
            onClick={() => onConvertOpen(!convertOpen)}
            disabled={!w || entry.inUse}
            aria-expanded={convertOpen}
            title={entry.inUse ? 'Close the world in Minecraft first' : 'Make the world anew for an older Java version or the other edition. This one is not changed.'}
          >
            <Icon name="convert" />
            Convert
          </button>
          <button className="button" onClick={onShowInFolder}>
            <Icon name="folder" />
            Show in folder
          </button>
        </div>
      </div>

      {w && convertOpen && (
        <ConvertPanel key={entry.folder} entry={entry} state={convert} onConvert={onConvert} onCancel={onCancelConvert} onShow={onShowWorld} onClose={() => onConvertOpen(false)} />
      )}

      {staged.length > 0 && (
        <section className="details-staged" aria-labelledby="staged-heading">
          <h3 id="staged-heading">
            {staged.length === 1 ? '1 change not saved yet' : `${formatCount(staged.length)} changes not saved yet`}
          </h3>
          <p>
            {staged.slice(-3).join(', ')}
            {staged.length > 3 ? ` and ${formatCount(staged.length - 3)} more` : ''}
            {entry.staged?.modified ? `, the last ${formatRelative(entry.staged.modified)}` : ''}. They are kept apart from the world until you save them in the world; the game does not see them.
          </p>
          <div className="details-staged-actions">
            <button className="button primary" onClick={onOpen} disabled={!w}>
              Continue editing
            </button>
            <button className="button" onClick={onDiscardStaged}>
              Discard
            </button>
          </div>
        </section>
      )}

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
            {w.edition === 'bedrock' ? (
              <Fact label="Blocks drawn as">{w.drawnAs ? `Java ${w.drawnAs}` : 'Unknown'}</Fact>
            ) : (
              <>
                <Fact label="Data version">{w.dataVersion === 0 ? 'None, from before 1.9' : (w.dataVersion ?? 'Unknown')}</Fact>
                {/* A world from before 1.13: read as the game upgrades it, and not changed where it is from before 1.2. */}
                {w.drawnAs && <Fact label="Read as">{w.era ? `Java ${w.drawnAs}` : `Java ${w.drawnAs}, read only`}</Fact>}
              </>
            )}
            <Fact label="Size">{formatBytes(w.sizeBytes)}</Fact>
            <Fact label="Chunks">
              {w.edition === 'bedrock' ? `${formatCount(w.chunks)} in the world's database` : <>{formatCount(w.chunks)} in {formatQuantity(w.blockFiles, 'region file')}</>}
            </Fact>
            <Fact label="Folder" mono>
              <span className="details-path" title={entry.folder}>
                {entry.folder}
              </span>
            </Fact>
            {w.dimensionFolders.length > 0 && (
              <Fact label="Nether and End" mono>
                <span className="details-path" title={`The server keeps them in folders of their own beside the world:\n${w.dimensionFolders.join('\n')}`}>
                  {w.dimensionFolders.map(baseName).join(', ')}
                </span>
              </Fact>
            )}
          </dl>
        </section>
      )}

      {w && <PlayersPanel folder={entry.folder} canOpen onOpenAt={onOpenAt} />}

      <CheckPanel folder={entry.folder} check={check} onCancel={onCancelCheck} />

      {/* Cubit does not change Bedrock worlds yet, so it does not back them up either. */}
      {w && w.edition !== 'bedrock' && <BackupsPanel folder={entry.folder} inUse={entry.inUse} staged={staged.length} onRestored={onChanged} />}
    </aside>
  );
}
