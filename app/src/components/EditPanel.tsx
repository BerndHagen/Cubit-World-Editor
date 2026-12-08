import { useEffect, useState } from 'react';

import { formatCount } from '../lib/format';
import {
  boxChunks,
  boxOf,
  boxSize,
  boxVolume,
  maskProblem,
  patternProblem,
  shares,
  type Corners,
  type Mode,
  type PatternRow,
  type Vec3,
} from '../lib/edit';
import type { EditSummary, PaletteEntry, PaletteTab } from '../shared/api';
import type { IconSheet } from '../view/icons';
import { cancellable, jobShare, progressText, runningLabel, type Job } from '../lib/jobs';
import { BlockIcon, BlockPalette } from './BlockPalette';
import { Icon } from './Icon';
import { ProgressBar } from './ProgressBar';
import './EditPanel.css';

interface Props {
  mode: Mode;
  onMode(mode: Mode): void;
  corners: Corners | null;
  onCorners(corners: Corners | null): void;
  rows: PatternRow[];
  onRows(rows: PatternRow[]): void;
  mask: string;
  onMask(mask: string): void;
  /** An operation is running; nothing can start. */
  busy: boolean;
  /** The job running, with its progress; null when none runs. */
  job: Job | null;
  onCancel(): void;
  /** The last preview of the operation as it stands, or null. */
  preview: EditSummary | null;
  error: string | null;
  /** What the last step came to when it is neither an error nor a preview, such as a cancel. */
  note: string | null;
  onPreview(): void;
  onApply(): void;
  /** The pattern row the palette and a middle-click in the view fill. */
  activeRow: number;
  onActiveRow(row: number): void;
  palette: { entries: PaletteEntry[]; tabs: PaletteTab[]; sheet: IconSheet | null; version: string | null } | null;
  recent: string[];
  onPick(id: string): void;
}

/** A block as typed, as the palette names it: `stone_bricks[...]` is `minecraft:stone_bricks`. */
const paletteId = (block: string) => {
  const id = block.trim().replace(/\[.*$/, '');
  return id.includes(':') ? id : `minecraft:${id}`;
};

/** Why the operation cannot run yet, or null. */
export function editProblem(mode: Mode, corners: Corners | null, rows: PatternRow[], mask: string): string | null {
  if (!corners) return 'Select a box first.';
  return (mode === 'replace' ? maskProblem(mask) : null) ?? patternProblem(rows);
}

/** A whole number field that keeps half-typed text and commits on Enter or leaving it. */
function NumberField({ value, label, onCommit }: { value: number; label: string; onCommit(v: number): void }) {
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  const commit = () => {
    const v = Number(text.trim());
    if (/^-?\d+$/.test(text.trim()) && Math.abs(v) <= 30_000_000) onCommit(v);
    else setText(String(value));
  };
  return (
    <input
      className="edit-number mono"
      aria-label={label}
      value={text}
      inputMode="numeric"
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === 'Enter') commit();
        if (e.key === 'Escape') setText(String(value));
      }}
    />
  );
}

/** The operation inspector: what to change and where, with its preview. */
export function EditPanel(props: Props) {
  const { mode, corners, rows, mask, busy, job, preview, error, note, activeRow } = props;
  const box = corners ? boxOf(corners) : null;
  const problem = editProblem(mode, corners, rows, mask);
  const share = shares(rows);
  const setCorner = (which: 'min' | 'max', axis: number, v: number) => {
    if (!box) return;
    const next: [Vec3, Vec3] = [[...box.min], [...box.max]];
    next[which === 'min' ? 0 : 1][axis] = v;
    props.onCorners({ a: next[0], b: next[1] });
  };
  const setRow = (i: number, row: Partial<PatternRow>) => props.onRows(rows.map((r, j) => (j === i ? { ...r, ...row } : r)));

  return (
    <aside className="edit-panel" aria-label="Operation">
      <div className="edit-head">
        <div className="segmented" role="radiogroup" aria-label="Operation">
          {(['fill', 'replace'] as const).map((m) => (
            <button key={m} role="radio" aria-checked={mode === m} className={mode === m ? 'active' : ''} onClick={() => props.onMode(m)}>
              {m === 'fill' ? 'Fill' : 'Replace'}
            </button>
          ))}
        </div>
        <span className="kbd">{mode === 'fill' ? 'Shift F' : 'R'}</span>
      </div>

      <section className="edit-section" aria-labelledby="edit-selection">
        <div className="edit-section-head">
          <h3 id="edit-selection">Selection</h3>
          {corners && (
            <button className="link-button edit-link" onClick={() => props.onCorners(null)}>
              Clear
            </button>
          )}
        </div>
        {box ? (
          <>
            <div className="edit-coords" role="group" aria-label="Selection corners">
              <span />
              <span className="edit-axis">X</span>
              <span className="edit-axis">Y</span>
              <span className="edit-axis">Z</span>
              <span className="edit-coord-label">From</span>
              {[0, 1, 2].map((i) => (
                <NumberField key={`min${i}`} label={`From ${'XYZ'[i]}`} value={box.min[i]!} onCommit={(v) => setCorner('min', i, v)} />
              ))}
              <span className="edit-coord-label">To</span>
              {[0, 1, 2].map((i) => (
                <NumberField key={`max${i}`} label={`To ${'XYZ'[i]}`} value={box.max[i]!} onCommit={(v) => setCorner('max', i, v)} />
              ))}
            </div>
            <p className="edit-meta mono">
              {boxSize(box).join(' x ')} = {formatCount(boxVolume(box))} blocks, {formatCount(boxChunks(box))} {boxChunks(box) === 1 ? 'chunk' : 'chunks'}
              {!corners?.b && <span className="edit-note"> - Shift+click for the second corner</span>}
            </p>
          </>
        ) : (
          <p className="edit-hint">
            With <strong>Box select</strong> <span className="kbd">B</span>, click a block for the first corner and Shift+click another for the second.
          </p>
        )}
      </section>

      {mode === 'replace' && (
        <section className="edit-section" aria-labelledby="edit-mask">
          <div className="edit-section-head">
            <h3 id="edit-mask">Replace only</h3>
          </div>
          <label className="field">
            <input aria-labelledby="edit-mask" className="mono" value={mask} placeholder="stone, andesite, oak_log[axis=y]" spellCheck={false} onChange={(e) => props.onMask(e.target.value)} />
          </label>
        </section>
      )}

      <section className="edit-section" aria-labelledby="edit-pattern">
        <div className="edit-row edit-section-head">
          <h3 id="edit-pattern">{mode === 'fill' ? 'Fill with' : 'Replace with'}</h3>
          <span className="edit-head-note">Weight</span>
        </div>
        <div className="edit-rows">
          {rows.map((r, i) => (
            <div key={i} className={`edit-row${i === activeRow ? ' active' : ''}`}>
              <BlockIcon id={paletteId(r.block)} sheet={props.palette?.sheet ?? null} size={22} />
              <input
                className="edit-block mono"
                aria-label={`Block ${i + 1}`}
                value={r.block}
                placeholder="stone_bricks"
                spellCheck={false}
                onFocus={() => props.onActiveRow(i)}
                onChange={(e) => setRow(i, { block: e.target.value })}
              />
              <input className="edit-weight mono" aria-label={`Weight of block ${i + 1}`} value={r.weight} inputMode="numeric" onChange={(e) => setRow(i, { weight: e.target.value })} />
              <span className="edit-share" aria-label={`${share[i]} percent`} title={`${share[i]}% of the blocks placed`}>
                <span style={{ width: `${share[i]}%` }} />
              </span>
              <span className="edit-percent mono">{share[i]}%</span>
              <button
                className="icon-button"
                aria-label={`Remove block ${i + 1}`}
                title="Remove"
                disabled={rows.length === 1}
                onClick={() => {
                  props.onRows(rows.filter((_, j) => j !== i));
                  props.onActiveRow(Math.max(0, Math.min(activeRow, rows.length - 2)));
                }}
              >
                <Icon name="close" size={14} />
              </button>
            </div>
          ))}
        </div>
        <button
          className="link-button edit-link"
          disabled={rows.length >= 64}
          onClick={() => {
            props.onRows([...rows, { block: '', weight: '1' }]);
            props.onActiveRow(rows.length);
          }}
        >
          <Icon name="plus" size={14} />
          Add block
        </button>
      </section>

      <div className="edit-actions">
        <button className="button" disabled={busy || problem !== null} onClick={props.onPreview}>
          Preview
        </button>
        <button className="button primary" disabled={busy || problem !== null} onClick={props.onApply} title="Ctrl+Enter">
          Apply
          <span className="edit-shortcut">Ctrl Enter</span>
        </button>
      </div>
      <div className="edit-status" aria-live="polite">
        {job ? (
          <div className="edit-job">
            <div className="edit-job-head">
              <span>
                {job.stopping ? 'Stopping' : runningLabel(job.kind)}
                {job.name && <> {job.name}</>}
                ...
              </span>
              {cancellable(job.kind) && (
                <button className="link-button" disabled={job.stopping} onClick={props.onCancel}>
                  Cancel
                </button>
              )}
            </div>
            <ProgressBar value={jobShare(job)} label={runningLabel(job.kind)} />
            <span className="edit-muted">{progressText(job) || '\u00a0'}</span>
          </div>
        ) : busy ? (
          <span className="edit-muted">Opening the world for editing...</span>
        ) : error ? (
          <span className="edit-error" role="alert">
            {error}
          </span>
        ) : note ? (
          <span>{note}</span>
        ) : problem ? (
          <span className="edit-muted">{problem}</span>
        ) : preview ? (
          <span>
            Would change <strong>{formatCount(preview.blocks)}</strong> blocks in {formatCount(preview.chunks)} {preview.chunks === 1 ? 'chunk' : 'chunks'}
            {preview.ungenerated > 0 && <>; {formatCount(preview.ungenerated)} chunks not generated are left alone</>}.
          </span>
        ) : (
          <span className="edit-muted">Preview counts what would change; nothing is written until you save.</span>
        )}
      </div>
      {props.palette && (
        <BlockPalette
          entries={props.palette.entries}
          tabs={props.palette.tabs}
          sheet={props.palette.sheet}
          version={props.palette.version}
          recent={props.recent}
          current={rows[activeRow]?.block ?? ''}
          onPick={props.onPick}
        />
      )}
    </aside>
  );
}
