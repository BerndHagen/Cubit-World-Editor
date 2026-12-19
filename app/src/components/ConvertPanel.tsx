import { useEffect, useState } from 'react';

import { api } from '../api';
import { convertedName, convertReportText, madeText, playerChoice, playersText, words, type ConvertState } from '../lib/convert';
import { formatCount, formatQuantity } from '../lib/format';
import type { ConvertResult, ConvertTarget, LibraryEntry, PlayerInfo } from '../shared/api';
import { Icon } from './Icon';
import { ProgressBar } from './ProgressBar';
import './CheckPanel.css';
import './ConvertPanel.css';

interface Props {
  entry: LibraryEntry;
  state: ConvertState | undefined;
  /** `player` is who becomes the host of a world of the other edition: their file, `none`, or null for the usual. */
  onConvert(target: ConvertTarget, name: string, place: string, player: string | null): void;
  onCancel(): void;
  /** Selects the world that was made. */
  onShow(folder: string): void;
  onClose(): void;
}

/** A part of the report that opens: its title, and a table of what it names. */
function Part({ title, head, rows }: { title: string; head?: string[]; rows: string[][] }) {
  const [open, setOpen] = useState(false);
  if (rows.length === 0) return null;
  return (
    <div className="convert-part">
      <button className="findings-toggle" aria-expanded={open} onClick={() => setOpen(!open)}>
        <Icon name="chevron" size={12} />
        <span>{title}</span>
      </button>
      {open && (
        <table className="check-tallies convert-table selectable">
          {head && (
            <thead>
              <tr>
                {head.map((h) => (
                  <th key={h} scope="col">
                    {h}
                  </th>
                ))}
              </tr>
            </thead>
          )}
          <tbody>
            {rows.map((cells) => (
              <tr key={cells.join(' ')}>
                {cells.map((c, i) => (
                  <td key={i}>{c}</td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}

/** What the conversion made, and everything that did not come along as it was. */
function Made({ from, made, target, onShow }: { from: string; made: ConvertResult; target: string; onShow(folder: string): void }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(timer);
  }, [copied]);
  const r = made.report;
  return (
    <>
      <p className="check-verdict passed">
        <Icon name="check" />
        <span>
          Made for {target}: {madeText(r)}
        </span>
      </p>
      <div className="convert-actions">
        <button className="button primary" onClick={() => made.folder && onShow(made.folder)}>
          Show the new world
        </button>
        <button className="button" onClick={() => void api.copyText(convertReportText(from, made, target)).then(() => setCopied(true))}>
          <Icon name={copied ? 'check' : 'copy'} />
          {copied ? 'Copied' : 'Copy report'}
        </button>
      </div>
      <Part title={`${formatQuantity(r.blocks.length, 'kind')} of block replaced`} head={['Block', 'Became', 'Blocks']} rows={r.blocks.map((b) => [words(b.from), words(b.to), formatCount(b.count)])} />
      <Part title={`${formatQuantity(r.biomes.length, 'biome')} replaced`} rows={r.biomes.map((b) => [words(b.from), words(b.to)])} />
      <Part title={`${formatQuantity(r.leftOut.length, 'kind')} of data left out`} rows={r.leftOut.map((l) => [words(l.what), formatCount(l.count)])} />
      {r.outside > 0 && <p className="check-meta">{formatQuantity(r.outside, 'block')} above or below what it can hold left out.</p>}
      {r.shallow > 0 && (
        <p className="check-meta">
          {formatQuantity(r.shallow, 'chunk')} without land below y 0, which the game had still to make in this world. Walk or fly over that land in Minecraft first if you want it.
        </p>
      )}
      {r.unfinished > 0 && <p className="check-meta">{formatQuantity(r.unfinished, 'chunk')} the game had not finished left for the new one to make.</p>}
      {r.notes.map((n) => (
        <p key={n} className="check-meta">
          {n}
        </p>
      ))}
    </>
  );
}

/** Makes the world anew for another version or edition: to what, its name and where, then progress and what came along. */
export function ConvertPanel({ entry, state, onConvert, onCancel, onShow, onClose }: Props) {
  const [targets, setTargets] = useState<ConvertTarget[] | null>(null);
  const [target, setTarget] = useState('');
  /** The name as typed; null while it follows the target. */
  const [typed, setTyped] = useState<string | null>(null);
  /** The folder chosen; null for the one each edition's worlds are in. */
  const [chosen, setChosen] = useState<string | null>(null);
  const [players, setPlayers] = useState<PlayerInfo[]>([]);
  /** Who goes along to the other edition; null for the usual. */
  const [player, setPlayer] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    api.world.players(entry.folder).then(
      (list) => {
        if (!live) return;
        setPlayers(list.players);
        // Names the world does not keep, from the players' accounts; only a choice between several needs them.
        const unnamed = list.players.filter((p) => !p.name && p.uuid).map((p) => p.uuid as string);
        if (list.players.length < 2 || unnamed.length === 0) return;
        void api.world.faces(entry.folder, unnamed.slice(0, 1000)).then(
          (faces) => {
            const names = new Map(unnamed.map((uuid, i) => [uuid, faces[i]?.name ?? null]));
            if (live) setPlayers(list.players.map((p) => ({ ...p, name: p.name ?? (p.uuid ? (names.get(p.uuid) ?? null) : null) })));
          },
          () => undefined, // Without names their UUIDs stand.
        );
      },
      (e: Error) => live && setProblem(e.message),
    );
    api.world.convertTargets(entry.folder).then(
      (list) => {
        if (!live) return;
        setTargets(list);
        setTarget((t) => t || (list[0]?.id ?? ''));
      },
      (e: Error) => live && setProblem(e.message),
    );
    return () => {
      live = false;
    };
  }, [entry.folder]);

  const to = targets?.find((t) => t.id === target) ?? null;
  const name = typed ?? (to ? convertedName(entry.world?.name ?? '', to.name) : '');
  const place = chosen ?? to?.place ?? '';
  const otherEdition = to !== null && (to.id === 'bedrock') !== (entry.world?.edition === 'bedrock');
  const { usual, choices } = playerChoice(players);
  const who = player ?? usual ?? 'none';
  const running = state?.status === 'running';
  const made = state?.status === 'done' && !state.result.report.cancelled ? state : null;
  const trouble = state?.status === 'error' ? state.message : problem;

  return (
    <section className="check convert" aria-labelledby="convert-heading" aria-live={running ? 'polite' : undefined}>
      <div className="check-head">
        <h3 id="convert-heading">Convert</h3>
        <button className="button small" onClick={running ? onCancel : onClose}>
          {running ? 'Cancel' : 'Close'}
        </button>
      </div>
      {running ? (
        <>
          <span>
            Converting to {state.target}: chunk {formatCount(state.done)} of {state.total > 0 ? formatCount(state.total) : '...'}
          </span>
          <ProgressBar value={state.total > 0 ? state.done / state.total : 0} label="Converting" />
        </>
      ) : made ? (
        <Made from={entry.folder} made={made.result} target={made.target} onShow={onShow} />
      ) : (
        <>
          {trouble && (
            <p className="check-verdict failed selectable" role="alert">
              <Icon name="warning" />
              <span>{trouble}</span>
            </p>
          )}
          {state?.status === 'done' && <p className="check-meta">Stopped; nothing was made.</p>}
          {targets?.length === 0 ? (
            <p className="check-meta">There is no older version Cubit converts this world to. Newer Java versions upgrade a world themselves when they open it.</p>
          ) : (
            <>
              <label className="convert-row">
                <span>To</span>
                <select className="select" aria-label="Convert to" value={target} disabled={!targets} onChange={(e) => setTarget(e.target.value)}>
                  {targets?.map((t) => (
                    <option key={t.id} value={t.id}>
                      {t.name}
                    </option>
                  ))}
                </select>
              </label>
              <label className="convert-row">
                <span>Name</span>
                <input className="convert-input" aria-label="Name of the new world" value={name} maxLength={100} spellCheck={false} onChange={(e) => setTyped(e.target.value)} />
              </label>
              {otherEdition && choices.length > 1 && (
                <label className="convert-row">
                  <span>Player</span>
                  <select className="select" aria-label="Who goes along" value={who} onChange={(e) => setPlayer(e.target.value)}>
                    {choices.map((c) => (
                      <option key={c.file} value={c.file}>
                        {c.label}
                      </option>
                    ))}
                    <option value="none">Nobody</option>
                  </select>
                </label>
              )}
              <div className="convert-row convert-row-place">
                <span>Folder</span>
                <span className="convert-place mono" title={place}>
                  {place}
                </span>
                <button className="button small" onClick={() => void api.world.chooseConvertPlace().then((p) => p && setChosen(p), (e: Error) => setProblem(e.message))}>
                  Change
                </button>
              </div>
              <p className="check-meta">
                Makes a new world; this one is only read. Blocks the new game does not have become the closest it has. {playersText(players.length, otherEdition, who !== 'none')}
                {(entry.staged?.names.length ?? 0) > 0 && ' Changes not saved yet are not in it.'}
              </p>
              <button className="button primary" disabled={!to || !name.trim() || !place} onClick={() => to && onConvert(to, name.trim(), place, otherEdition ? player : null)}>
                Convert to {to?.name ?? '...'}
              </button>
            </>
          )}
        </>
      )}
    </section>
  );
}
