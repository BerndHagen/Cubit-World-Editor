import { useEffect, useState } from 'react';

import { formatCount } from '../lib/format';
import {
  boxChunks,
  boxOf,
  boxSize,
  boxVolume,
  maskProblem,
  patternProblem,
  removedText,
  shares,
  type Corners,
  type Mode,
  type PatternRow,
  type Vec3,
} from '../lib/edit';
import { pastedSize, type MirrorChoice, type Quarters } from '../lib/paste';
import { HEIGHT_MAX, RADIUS_MAX, RADIUS_MIN, type BrushSettings } from '../lib/brush';
import { measure as measured, PASSES_MAX, selectionBounds, STACK_DIRECTIONS, STACK_MAX, type Shape, type StackDirection } from '../lib/selection';
import type { BrushShape, ClipboardFit, ClipboardInfo, EditSummary, PaletteEntry, PaletteTab } from '../shared/api';
import type { Tool } from './WorldView';
import type { IconSheet } from '../view/icons';
import { cancellable, jobShare, progressText, runningLabel, type Job } from '../lib/jobs';
import { BlockIcon, BlockPalette } from './BlockPalette';
import { Icon } from './Icon';
import { ProgressBar } from './ProgressBar';
import './EditPanel.css';

interface Props {
  tool: Tool;
  mode: Mode;
  onMode(mode: Mode): void;
  corners: Corners | null;
  onCorners(corners: Corners | null): void;
  /** A lasso or a magic wand selection; it stands for the selection when set. */
  shape: Shape | null;
  onShape(shape: Shape | null): void;
  onClearSelection(): void;
  wandExact: boolean;
  onWandExact(exact: boolean): void;
  brush: BrushSettings;
  onBrush(brush: BrushSettings): void;
  /** The blocks smoothing takes as ground; empty for every block but air. */
  ground: string;
  onGround(ground: string): void;
  smoothPasses: number;
  onSmoothPasses(n: number): void;
  stackCount: number;
  onStackCount(n: number): void;
  stackDirection: StackDirection;
  onStackDirection(d: StackDirection): void;
  stackAir: boolean;
  onStackAir(include: boolean): void;
  /** The ruler's two ends; the second is absent until clicked. */
  measure: Corners | null;
  onMeasure(m: Corners | null): void;
  rows: PatternRow[];
  onRows(rows: PatternRow[]): void;
  mask: string;
  onMask(mask: string): void;
  /** An operation is running; nothing can start. */
  busy: boolean;
  /** Why the operation cannot run yet, or null. */
  problem: string | null;
  clipboard: ClipboardInfo | null;
  /** How the clipboard fits this world when made in another game version, or null. */
  clipboardFit: ClipboardFit | null;
  /** The open world's game version, such as `1.21.11`, when its files name it. */
  worldVersion: string | null;
  /** The pasted box's lowest corner. */
  pasteAt: Vec3 | null;
  onPasteAt(at: Vec3): void;
  quarters: Quarters;
  onTurn(by: 1 | -1): void;
  mirror: MirrorChoice;
  onMirror(mirror: MirrorChoice): void;
  includeAir: boolean;
  onIncludeAir(include: boolean): void;
  /** Whether the paste shows see-through before it is applied, and how that went. */
  showGhost: boolean;
  onShowGhost(show: boolean): void;
  ghostState: 'none' | 'loading' | 'shown' | 'too-large';
  /** Paste mode, which needs a clipboard. */
  onPasteMode(): void;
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

/** Why the operation on the selection cannot run yet, or null. Paste has its own (pasteProblem). */
export function editProblem(mode: Mode, selected: boolean, rows: PatternRow[], mask: string, ground: string): string | null {
  if (!selected) return 'Select blocks first: a box, a lasso or the magic wand.';
  if (mode === 'smooth') return ground.trim() ? maskProblem(ground) : null;
  if (mode === 'stack') return null;
  return (mode === 'replace' ? maskProblem(mask) : null) ?? patternProblem(rows);
}

const MODE_TITLE: Record<Mode, [string, string]> = {
  fill: ['Fill', 'Shift F'],
  replace: ['Replace', 'R'],
  smooth: ['Smooth', 'G'],
  stack: ['Stack', 'K'],
  paste: ['Paste', 'Ctrl V'],
};
const DIRECTION_LABEL: Record<StackDirection, [string, string]> = {
  up: ['Up', 'Up'],
  down: ['Down', 'Down'],
  north: ['N', 'North'],
  south: ['S', 'South'],
  west: ['W', 'West'],
  east: ['E', 'East'],
};
const SHAPES: [BrushShape, string][] = [
  ['sphere', 'Sphere'],
  ['cylinder', 'Cylinder'],
  ['cube', 'Cube'],
];

/** A choice of a few values as a row of buttons. */
function Choice<T extends string>(props: { label: string; value: T; options: readonly (readonly [T, string, string?])[]; onChange(v: T): void; className?: string }) {
  return (
    <div className={`segmented${props.className ? ` ${props.className}` : ''}`} role="radiogroup" aria-label={props.label}>
      {props.options.map(([v, text, title]) => (
        <button key={v} role="radio" aria-checked={props.value === v} className={props.value === v ? 'active' : ''} title={title} onClick={() => props.onChange(v)}>
          {text}
        </button>
      ))}
    </div>
  );
}

/** A whole number field that keeps half-typed text and commits on Enter or leaving it. */
function NumberField({ value, label, onCommit, min = -30_000_000, max = 30_000_000 }: { value: number; label: string; onCommit(v: number): void; min?: number; max?: number }) {
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  const commit = () => {
    const v = Number(text.trim());
    if (/^-?\d+$/.test(text.trim())) {
      const clamped = Math.max(min, Math.min(max, v));
      onCommit(clamped);
      setText(String(clamped));
    } else setText(String(value));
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

/** The inspector: what the tool in hand or the operation on the selection does, with its preview. */
/** What pasting a clipboard made in another game version does: translated, left out, carried over as written. */
function FitNotes({ fit, worldVersion }: { fit: ClipboardFit; worldVersion: string | null }) {
  const shown = fit.unknown.slice(0, 6);
  const more = fit.unknown.length - shown.length;
  const made = fit.fromName ? `Minecraft ${fit.fromName}` : `another game version (data version ${fit.fromVersion})`;
  const here = worldVersion ? `this world is ${worldVersion}` : `this world is data version ${fit.toVersion}`;
  return (
    <>
      <p className="edit-hint edit-fit">
        Made in {made}; {here}.{' '}
        {fit.changed > 0 ? `${formatCount(fit.changed)} ${fit.changed === 1 ? 'kind' : 'kinds'} of block take this version's form.` : 'Every block keeps its form.'}
      </p>
      {shown.length > 0 && (
        <p className="edit-hint edit-fit">
          Not in this version, so left as the world has them:{' '}
          {shown.map((u, i) => (
            <span key={u.block}>
              {i > 0 && ', '}
              {formatCount(u.positions)} <span className="mono">{u.block.replace(/^minecraft:/, '')}</span>
            </span>
          ))}
          {more > 0 && ` and ${formatCount(more)} more`}.
        </p>
      )}
      {fit.foreignData > 0 && (
        <p className="edit-hint edit-fit">
          Block data and entities keep what the other version wrote, and the game may not read all of it: items do not carry over between versions before and after 1.20.5.
        </p>
      )}
    </>
  );
}

export function EditPanel(props: Props) {
  const { tool, mode, corners, shape, rows, mask, busy, job, preview, error, note, activeRow, brush } = props;
  const painting = tool === 'pencil' || tool === 'brush';
  const pencil = tool === 'pencil';
  const ruler = tool === 'ruler';
  const smoothing = tool === 'brush' && brush.action === 'smooth';
  const box = corners ? boxOf(corners) : null;
  const bounds = selectionBounds(corners, shape);
  const clip = props.clipboard;
  const share = shares(rows);
  // A stroke has no Preview: what would stop it is said before it is drawn.
  const problem = painting
    ? smoothing
      ? props.ground.trim()
        ? maskProblem(props.ground)
        : null
      : ((mask.trim() ? maskProblem(mask) : null) ?? patternProblem(rows))
    : props.problem;
  const setCorner = (which: 'min' | 'max', axis: number, v: number) => {
    if (!box) return;
    const next: [Vec3, Vec3] = [[...box.min], [...box.max]];
    next[which === 'min' ? 0 : 1][axis] = v;
    props.onCorners({ a: next[0], b: next[1] });
  };
  const setRow = (i: number, row: Partial<PatternRow>) => props.onRows(rows.map((r, j) => (j === i ? { ...r, ...row } : r)));
  const setBrush = (b: Partial<BrushSettings>) => props.onBrush({ ...brush, ...b });
  const [title, keys] = painting ? (pencil ? ['Pencil', 'P'] : ['Brush', 'U']) : ruler ? ['Ruler', 'I'] : MODE_TITLE[mode];
  const short = (id: string) => id.replace(/^minecraft:/, '');

  const blocksField = (id: string, heading: string, value: string, onChange: (v: string) => void, placeholder: string) => (
    <section className="edit-section" aria-labelledby={id}>
      <div className="edit-section-head">
        <h3 id={id}>{heading}</h3>
      </div>
      <label className="field">
        <input aria-labelledby={id} className="mono" value={value} placeholder={placeholder} spellCheck={false} onChange={(e) => onChange(e.target.value)} />
      </label>
    </section>
  );

  const smoothSection = (value: number, onPasses: (n: number) => void) => (
    <>
      <section className="edit-section" aria-labelledby="edit-smooth">
        <div className="edit-section-head">
          <h3 id="edit-smooth">Smoothing</h3>
        </div>
        <div className="edit-field-row" title="Each pass evens out every column's ground with the columns around it: more passes, gentler slopes.">
          <span>Passes</span>
          <NumberField label="Passes" value={value} min={1} max={PASSES_MAX} onCommit={onPasses} />
        </div>
      </section>
      {blocksField('edit-ground', 'Ground is', props.ground, props.onGround, 'every block but air')}
    </>
  );

  const patternSection = (heading: string) => (
    <section className="edit-section" aria-labelledby="edit-pattern">
      <div className="edit-row edit-section-head">
        <h3 id="edit-pattern">{heading}</h3>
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
            <span className="edit-percent">{share[i]}%</span>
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
  );

  const selectionHint = () => {
    // With a selection tool in hand, the hint over the view says how to use it.
    if (tool === 'lasso' || tool === 'wand' || tool === 'select') return <span className="edit-muted">Nothing selected.</span>;
    return <>Select with <strong>Box select</strong> <span className="kbd">B</span>, the <strong>Lasso</strong> <span className="kbd">O</span> or the <strong>Magic wand</strong> <span className="kbd">M</span>.</>;
  };

  const selectionSection = (
    <section className="edit-section" aria-labelledby="edit-selection">
      <div className="edit-section-head">
        <h3 id="edit-selection">{shape?.kind === 'lasso' ? 'Lasso' : shape?.kind === 'wand' ? 'Magic wand' : 'Selection'}</h3>
        {(corners || shape) && (
          <button className="link-button edit-link" onClick={props.onClearSelection}>
            Clear
          </button>
        )}
      </div>
      {shape?.kind === 'lasso' && bounds ? (
        <>
          <div className="edit-coords edit-coords-one" role="group" aria-label="Lasso heights">
            <span />
            <span className="edit-axis">From</span>
            <span className="edit-axis">To</span>
            <span />
            <span className="edit-coord-label">Y</span>
            <NumberField label="Lasso from Y" value={shape.minY} onCommit={(v) => props.onShape({ ...shape, minY: Math.min(v, shape.maxY) })} />
            <NumberField label="Lasso to Y" value={shape.maxY} onCommit={(v) => props.onShape({ ...shape, maxY: Math.max(v, shape.minY) })} />
            <span />
          </div>
          <p className="edit-meta">
            {shape.points.length} {shape.points.length === 1 ? 'corner' : 'corners'}, within {boxSize(bounds).join(' x ')}
            {shape.points.length < 3 && <span className="edit-note"> - click more corners</span>}
          </p>
        </>
      ) : shape?.kind === 'wand' ? (
        <p className="edit-meta">
          {formatCount(shape.blocks)} {shape.blocks === 1 ? 'block' : 'blocks'} of {short(shape.exact ? shape.state : shape.state.replace(/\[.*$/, ''))} joined to{' '}
          {shape.start.join(' ')}, within {boxSize(shape.bounds).join(' x ')}
          {!shape.complete && <span className="edit-warning">. It stopped at {formatCount(shape.blocks)} blocks; more are joined.</span>}
          {!shape.outline && <span className="edit-note">. Too many to outline; the box marks where they are.</span>}
          {shape.outline && shape.outlineStep > 1 && (
            <span className="edit-note">. Outlined in {shape.outlineStep}-block cells; every block's edges would take too many lines.</span>
          )}
        </p>
      ) : box ? (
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
          <p className="edit-meta">
            {boxSize(box).join(' x ')} = {formatCount(boxVolume(box))} blocks, {formatCount(boxChunks(box))} {boxChunks(box) === 1 ? 'chunk' : 'chunks'}
            {!corners?.b && <span className="edit-note"> - click a block for the second corner</span>}
          </p>
        </>
      ) : (
        <p className="edit-hint">{selectionHint()}</p>
      )}
      {tool === 'wand' && (
        <label className="checkbox edit-option">
          <input type="checkbox" checked={props.wandExact} onChange={(e) => props.onWandExact(e.target.checked)} />
          Only the same state, such as the same facing
        </label>
      )}
    </section>
  );

  const pasteView = clip && (
    <>
      <section className="edit-section" aria-labelledby="edit-clipboard">
        <div className="edit-section-head">
          <h3 id="edit-clipboard">Clipboard</h3>
        </div>
        <p className="edit-meta">
          {clip.size.join(' x ')} from {clip.source}: {formatCount(clip.blocks)} blocks
          {clip.blockEntities > 0 && `, ${formatCount(clip.blockEntities)} with data`}
          {clip.entities > 0 && `, ${formatCount(clip.entities)} ${clip.entities === 1 ? 'entity' : 'entities'}`}
        </p>
        {props.clipboardFit && <FitNotes fit={props.clipboardFit} worldVersion={props.worldVersion} />}
      </section>
      <section className="edit-section" aria-labelledby="edit-paste-at">
        <div className="edit-section-head">
          <h3 id="edit-paste-at">Paste at</h3>
        </div>
        {props.pasteAt ? (
          <>
            <div className="edit-coords edit-coords-one" role="group" aria-label="Paste position">
              <span />
              <span className="edit-axis">X</span>
              <span className="edit-axis">Y</span>
              <span className="edit-axis">Z</span>
              <span className="edit-coord-label">Corner</span>
              {[0, 1, 2].map((i) => (
                <NumberField key={i} label={`Paste ${'XYZ'[i]}`} value={props.pasteAt![i]!} onCommit={(v) => props.onPasteAt(props.pasteAt!.map((c, j) => (j === i ? v : c)) as Vec3)} />
              ))}
            </div>
            <p className="edit-meta">{pastedSize(clip.size, props.quarters).join(' x ')} from this corner</p>
          </>
        ) : (
          <p className="edit-hint">
            {tool === 'select' ? (
              <span className="edit-muted">Not placed yet.</span>
            ) : (
              <>
                With <strong>Box select</strong> <span className="kbd">B</span>, click a block to paste onto it.
              </>
            )}
          </p>
        )}
      </section>
      <section className="edit-section" aria-labelledby="edit-turn">
        <div className="edit-section-head">
          <h3 id="edit-turn">Turn and mirror</h3>
          <span className="edit-head-note">
            <span className="kbd">[</span> <span className="kbd">]</span>
          </span>
        </div>
        <div className="edit-turn">
          <button className="icon-button" aria-label="Turn counterclockwise" title="Turn a quarter counterclockwise  [" onClick={() => props.onTurn(-1)}>
            <span className="edit-flip">
              <Icon name="turn" size={16} />
            </span>
          </button>
          <span className="edit-turn-value" aria-live="polite">
            {props.quarters * 90}°
          </span>
          <button className="icon-button" aria-label="Turn clockwise" title="Turn a quarter clockwise  ]" onClick={() => props.onTurn(1)}>
            <Icon name="turn" size={16} />
          </button>
          <Choice
            label="Mirror"
            className="edit-mirror"
            value={props.mirror}
            onChange={props.onMirror}
            options={[
              ['none', 'No mirror', 'Not mirrored'],
              ['north_south', 'N-S', 'Mirrored: north and south swap'],
              ['east_west', 'E-W', 'Mirrored: east and west swap'],
            ]}
          />
        </div>
        <label className="checkbox">
          <input type="checkbox" checked={props.includeAir} onChange={(e) => props.onIncludeAir(e.target.checked)} />
          Paste air too, clearing what is there
        </label>
        <label className="checkbox">
          <input type="checkbox" checked={props.showGhost} onChange={(e) => props.onShowGhost(e.target.checked)} />
          Show the blocks see-through before applying
        </label>
        {props.showGhost && props.ghostState === 'too-large' && <p className="edit-hint">Too large to show the blocks (over 4 million); the amber box marks where they go.</p>}
      </section>
    </>
  );

  const stackSection = (
    <section className="edit-section" aria-labelledby="edit-stack">
      <div className="edit-section-head">
        <h3 id="edit-stack">Copies</h3>
      </div>
      <div className="edit-field-row">
        <span>Copies</span>
        <NumberField label="Copies" value={props.stackCount} min={1} max={STACK_MAX} onCommit={props.onStackCount} />
      </div>
      <div className="edit-field-row">
        <span>Direction</span>
      </div>
      <Choice
        label="Direction"
        className="edit-wide"
        value={props.stackDirection}
        onChange={props.onStackDirection}
        options={STACK_DIRECTIONS.map((d) => [d, DIRECTION_LABEL[d][0], DIRECTION_LABEL[d][1]] as const)}
      />
      <label className="checkbox edit-option">
        <input type="checkbox" checked={props.stackAir} onChange={(e) => props.onStackAir(e.target.checked)} />
        Stack air too, clearing what is there
      </label>
      {bounds && (
        <p className="edit-meta">
          {props.stackCount} x {boxSize(bounds).join(' x ')}, the amber box
        </p>
      )}
    </section>
  );

  const brushView = (
    <>
      {!pencil && (
        <section className="edit-section" aria-labelledby="edit-stroke">
          <div className="edit-section-head">
            <h3 id="edit-stroke">A stroke</h3>
          </div>
          <Choice
            label="A stroke"
            className="edit-wide"
            value={brush.action}
            onChange={(action) => setBrush({ action })}
            options={[
              ['paint', 'Paints', 'Sets the blocks under the tip to the pattern'],
              ['smooth', 'Smooths', 'Evens out the ground under the tip'],
            ]}
          />
        </section>
      )}
      <section className="edit-section" aria-labelledby="edit-tip">
        <div className="edit-section-head">
          <h3 id="edit-tip">Tip</h3>
          {!pencil && (
            <span className="edit-head-note">
              <span className="kbd">[</span> <span className="kbd">]</span>
            </span>
          )}
        </div>
        {pencil ? (
          <p className="edit-meta">One block.</p>
        ) : (
          <>
            <Choice label="Tip shape" className="edit-wide" value={brush.shape} onChange={(shape) => setBrush({ shape })} options={SHAPES} />
            <div className="edit-field-row edit-slider-row">
              <span>Radius</span>
              <input
                type="range"
                className="edit-slider"
                aria-label="Radius slider"
                min={RADIUS_MIN}
                max={RADIUS_MAX}
                value={brush.radius}
                onChange={(e) => setBrush({ radius: Number(e.target.value) })}
              />
              <NumberField label="Radius" value={brush.radius} min={RADIUS_MIN} max={RADIUS_MAX} onCommit={(radius) => setBrush({ radius })} />
            </div>
            {brush.shape === 'cylinder' && (
              <div className="edit-field-row">
                <span>Height</span>
                <NumberField label="Height" value={brush.height} min={1} max={HEIGHT_MAX} onCommit={(height) => setBrush({ height })} />
              </div>
            )}
          </>
        )}
        {!smoothing && (
          <Choice
            label="Tip on"
            className="edit-wide edit-place"
            value={brush.place}
            onChange={(place) => setBrush({ place })}
            options={[
              ['on', 'Over blocks', 'Centred on the block under the cursor: paints over it'],
              ['against', 'Onto faces', 'Centred on the block in front of the face under the cursor: builds out'],
            ]}
          />
        )}
      </section>
      {smoothing ? (
        smoothSection(brush.passes, (n) => setBrush({ passes: n }))
      ) : (
        <>
          {blocksField('edit-only', 'Only change', mask, props.onMask, 'every block')}
          {patternSection('Paint with')}
        </>
      )}
    </>
  );

  const m = props.measure;
  const line = m?.b ? measured(m.a, m.b) : null;
  const rulerView = (
    <section className="edit-section" aria-labelledby="edit-measure">
      <div className="edit-section-head">
        <h3 id="edit-measure">Measure</h3>
        {m && (
          <button className="link-button edit-link" onClick={() => props.onMeasure(null)}>
            Clear
          </button>
        )}
      </div>
      {m ? (
        <dl className="edit-facts" aria-label="Measurement">
          <dt>From</dt>
          <dd>{m.a.join(' ')}</dd>
          <dt>To</dt>
          <dd className={m.b ? undefined : 'edit-muted'}>{m.b ? m.b.join(' ') : 'Click a second block'}</dd>
          {line && (
            <>
              <dt title="Between the centres of the two blocks">Distance</dt>
              <dd>{line.distance.toFixed(2)} blocks</dd>
              <dt>Along X Y Z</dt>
              <dd>
                {line.dx} {line.dy} {line.dz}
              </dd>
              <dt title="A line of blocks from one to the other, counting both ends">In a line</dt>
              <dd>{formatCount(line.blocks)} blocks</dd>
            </>
          )}
        </dl>
      ) : (
        <p className="edit-muted">Nothing measured.</p>
      )}
    </section>
  );

  const idleText = painting
    ? 'Each stroke is one operation. Nothing is written until you save.'
    : 'Nothing is written until you save.';

  return (
    <aside className="edit-panel" aria-label="Operation">
      <div className="edit-head">
        <h2 className="edit-title">{title}</h2>
        <span className="kbd">{keys}</span>
      </div>

      {painting ? (
        brushView
      ) : ruler ? (
        rulerView
      ) : mode === 'paste' && clip ? (
        pasteView
      ) : (
        <>
          {selectionSection}
          {mode === 'replace' && blocksField('edit-mask', 'Replace only', mask, props.onMask, 'stone, andesite, oak_log[axis=y]')}
          {mode === 'smooth' && smoothSection(props.smoothPasses, props.onSmoothPasses)}
          {mode === 'stack' && stackSection}
          {(mode === 'fill' || mode === 'replace') && patternSection(mode === 'fill' ? 'Fill with' : 'Replace with')}
        </>
      )}

      {!painting && !ruler && (
        <div className="edit-actions">
          <button className="button" disabled={busy || problem !== null} onClick={props.onPreview}>
            Preview
          </button>
          <button className="button primary" disabled={busy || problem !== null} onClick={props.onApply} title="Ctrl+Enter">
            Apply
            <span className="edit-shortcut">Ctrl Enter</span>
          </button>
        </div>
      )}
      {!ruler && (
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
          ) : preview && !painting ? (
            <span>
              Would change <strong>{formatCount(preview.blocks)}</strong> blocks
              {preview.entities > 0 && (
                <>
                  {' '}
                  and <strong>{formatCount(preview.entities)}</strong> {preview.entities === 1 ? 'entity' : 'entities'}
                </>
              )}{' '}
              in {formatCount(preview.chunks)} {preview.chunks === 1 ? 'chunk' : 'chunks'}
              {preview.ungenerated > 0 && <>; {formatCount(preview.ungenerated)} chunks not generated are left alone</>}.
              {preview.removed.length > 0 && (
                <span className="edit-warning">
                  {' '}
                  Removes {removedText(preview.removed)}, with what they hold.
                </span>
              )}
            </span>
          ) : (
            <span className="edit-muted">{idleText}</span>
          )}
        </div>
      )}
      {props.palette && (painting ? !smoothing : mode === 'fill' || mode === 'replace') && (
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
