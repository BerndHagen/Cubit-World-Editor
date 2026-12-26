/**
 * Chunk data: everything the game stores of one chunk, on a page of its own
 * over the world view. On the left a map of the land around
 * it to go from chunk to chunk, and what the chunk is; in the middle its
 * tags as Raw data shows a file's (its blocks and land, its mobs and items,
 * its points of interest; of a Bedrock chunk its block data, its mobs and
 * items, and the records only the game changes), or its sections as kinds of block and biome with
 * their counts, each kind replaced at once; on the right the changes
 * waiting. Apply makes them one step of the editor's history, undone like
 * any other; the world is written when the view saves.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { api } from '../api';
import { biomeLabel } from '../lib/biomes';
import { BEDROCK_FIXED_WHY, carriedState, chunkEdits, describeChunkTag, FIXED_WHY, landPixels, PACKED_WHY, PART_FOLDER, partLabel, projectSection, replacementKey, sectionWords, splitState, withReplacement, type Replacement } from '../lib/chunkData';
import { formatCount } from '../lib/format';
import { kindName } from '../lib/objects';
import { duration, regionFile } from '../lib/places';
import { nodeAt } from '../lib/rawData';
import { withEdit, withoutEdit, type Pending, type PendingEdit } from '../lib/worldData';
import type { ChunkData, ChunkOperation, ChunkPart, ChunkSection, Dimension, EditResult, Land, PaletteEntry, PaletteTab, RawNode, WorldInfo } from '../shared/api';
import type { IconSheet } from '../view/icons';
import { BiomePicker } from './BiomePicker';
import { BlockIcon, BlockPalette } from './BlockPalette';
import { ConfirmDialog } from './ConfirmDialog';
import { Icon } from './Icon';
import { rowKeys } from '../lib/keys';
import { Choice } from './Choice';
import { NumberField } from './NumberField';
import { RawDataSection, type KnownTag, type RawSource } from './RawDataSection';
import './WorldDataPage.css';
import './ChunkDataPage.css';

/** Chunks of land the map shows to every side of the one chosen. */
const RADIUS = 5;
const SIDE = (2 * RADIUS + 1) * 16;
/** The furthest chunk from the world's centre the game makes, 30 million blocks out. */
const FAR = 1_875_000;

/** Blocks with no picture from above, as the map colours them. */
const PLAIN: Record<string, [number, number, number]> = {
  'minecraft:water': [52, 92, 196],
  'minecraft:bubble_column': [52, 92, 196],
  'minecraft:lava': [214, 100, 20],
  'minecraft:snow': [240, 244, 250],
};

type View = 'tags' | 'sections';

/** Why the chunks of a world from before 1.2 are shown here and not changed. */
const READ_ONLY_WHY = 'A world from before 1.2, shown as the game upgrades it: its chunks as they are stored, their blocks by their 1.13 names. Cubit does not change such a world.';

interface Props {
  world: WorldInfo;
  dimension: Dimension;
  /** The chunk to show when the page opens with nothing waiting: the camera's. */
  start: readonly [number, number] | null;
  /** Counts the openings: each shows `start` again, unless changes wait. */
  opened: number;
  palette: { entries: PaletteEntry[]; tabs: PaletteTab[]; sheet: IconSheet | null; version: string | null } | null;
  biomes: readonly string[];
  recent: string[];
  /** The editor can take an operation now. */
  ready: boolean;
  /** A world from before 1.2: every tag and kind shown, nothing offered to change. */
  readOnly: boolean;
  /** Changes with the editor's history: the chunk is read again. */
  epoch: string;
  hidden: boolean;
  onClose(): void;
  /** The changes waiting, after each change. */
  onPendingChange(count: number): void;
  /** Applies the changes as one operation; null when it did not run. */
  onApply(op: ChunkOperation): Promise<EditResult | null>;
  /** Looks at the chunk in the 3D view; `surface` is its lowest and highest surface block, where known. */
  onShow(x: number, z: number, surface: readonly [number, number] | null): void;
}

/** The chunk's facts from its blocks part, as before 1.18 too. */
function fact(root: RawNode | null, name: string): string | null {
  return (root && (nodeAt(root, [name]) ?? nodeAt(root, ['Level', name]))?.value) ?? null;
}
const unquoted = (v: string | null) => v?.replace(/^["']|["']$/g, '') ?? null;
const sizeText = (bytes: number) => (bytes < 1024 ? `${bytes} B` : `${(bytes / 1024).toFixed(1)} KB`);

export function ChunkDataPage({ world, dimension, start, opened, palette, biomes, recent, ready, readOnly, epoch, hidden, onClose, onPendingChange, onApply, onShow }: Props) {
  const [at, setAt] = useState<readonly [number, number]>(start ?? [0, 0]);
  const [state, setState] = useState<{ key: string; data: ChunkData | null; error: string | null } | null>(null);
  const [view, setView] = useState<View>('tags');
  const [pending, setPending] = useState<Pending>({});
  const [replacements, setReplacements] = useState<Replacement[]>([]);
  const [notice, setNotice] = useState<{ text: string; error: boolean } | null>(null);
  const [applying, setApplying] = useState(false);
  /** Where to go once changes waiting are given up, and how the button says so. */
  const [confirm, setConfirm] = useState<{ go(): void; words: string } | null>(null);
  const count = Object.keys(pending).length + replacements.length;
  useEffect(() => onPendingChange(count), [count, onPendingChange]);

  // Each opening shows the camera's chunk, unless changes wait for the one shown.
  const lastOpened = useRef(opened);
  useEffect(() => {
    if (opened === lastOpened.current) return;
    lastOpened.current = opened;
    if (count === 0 && start) setAt(start);
  }, [opened, start, count]);

  // The chunk, read again after each step of the history; not while the page is hidden.
  const key = `${dimension}:${at[0]}:${at[1]}`;
  useEffect(() => {
    if (hidden) return;
    let stale = false;
    api.editor.chunkData(dimension, at[0], at[1]).then(
      (data) => !stale && setState({ key, data, error: null }),
      (e: Error) => !stale && setState({ key, data: null, error: e.message }),
    );
    return () => {
      stale = true;
    };
  }, [key, dimension, at, epoch, hidden]);
  const data = state?.key === key ? state.data : null;
  const loadError = state?.key === key ? state.error : null;
  const loading = state?.key !== key;

  /** Goes to another chunk, asking first where changes wait. */
  const goTo = useCallback(
    (x: number, z: number) => {
      const next = [Math.max(-FAR, Math.min(FAR, Math.round(x))), Math.max(-FAR, Math.min(FAR, Math.round(z)))] as const;
      if (next[0] === at[0] && next[1] === at[1]) return;
      const go = () => {
        setPending({});
        setReplacements([]);
        setNotice(null);
        setAt(next);
      };
      if (count > 0) setConfirm({ go, words: 'Discard and go there' });
      else go();
    },
    [at, count],
  );
  const leave = () => onClose();

  // ----- Tags: changes as Raw data makes them, each part a file.
  const parts = data?.parts ?? [];
  const bedrock = world.edition === 'bedrock';
  const labelOf = useCallback((file: string) => partLabel(file as ChunkPart, bedrock) ?? file, [bedrock]);
  const source = useMemo<RawSource>(
    () => ({
      list: async () => parts.map((p) => ({ file: p.part, bytes: p.bytes })),
      read: async (file) => {
        const p = parts.find((x) => x.part === file);
        if (!p) throw new Error(`the game keeps no ${labelOf(file).toLowerCase()} of this chunk`);
        return p.root;
      },
    }),
    // A new reading of the chunk is a new source; the parts are its.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [data],
  );
  const region = regionFile(at[0] * 16, at[1] * 16);
  const rawBase = (file: string, path: string[]) => ({ file, path, label: [labelOf(file), ...path].join(' > '), section: 'tags', where: labelOf(file), writtenTo: bedrock ? "The world's database" : `${PART_FOLDER[file as ChunkPart] ?? file}/${region}` });
  const appends = useRef(0);
  const rawHandlers = {
    onSet: (file: string, path: string[], node: RawNode, text: string, kind: string) => {
      setNotice(null);
      setPending((p) => withEdit(p, { ...rawBase(file, path), target: 'raw_set', key: JSON.stringify(path), value: { kind: 'text', value: text }, from: { kind: 'text', value: node.value ?? '' }, rawKind: kind }));
    },
    onRemove: (file: string, path: string[], node: RawNode) => {
      setNotice(null);
      setPending((p) => withEdit(p, { ...rawBase(file, path), target: 'raw_remove', key: JSON.stringify(path), value: { kind: 'text', value: '' }, from: { kind: 'text', value: node.value ?? node.kind } }));
    },
    onAdd: (file: string, path: string[], name: string | null, text: string, kind: string) => {
      setNotice(null);
      const k = JSON.stringify([...path, name ?? `#${++appends.current}`]);
      setPending((p) => withEdit(p, { ...rawBase(file, [...path, name ?? 'new item']), path, target: 'raw_add', key: k, ...(name !== null ? { rawKey: name } : {}), value: { kind: 'text', value: text }, from: { kind: 'text', value: '' }, rawKind: kind }));
    },
    onUndo: (edit: PendingEdit) => setPending((p) => withoutEdit(p, edit)),
  };
  const known = (code: string): KnownTag =>
    code === 'blocks' || code === 'biomes'
      ? { label: code === 'blocks' ? 'Blocks' : 'Biomes', waiting: null, page: 'Blocks by section', go: () => setView('sections'), why: PACKED_WHY }
      : { label: '', waiting: null, page: null, why: bedrock ? BEDROCK_FIXED_WHY : FIXED_WHY };
  const locks = useCallback((code: string) => code === 'blocks' || code === 'biomes' || code === 'own', []);
  const describe = useCallback((file: string, path: readonly string[], node: RawNode | null) => describeChunkTag(file as ChunkPart, path, node), []);
  const fileLabel = useCallback((file: string) => labelOf(file), [labelOf]);

  // ----- Apply: one operation, one step of the history.
  const projected = useMemo(() => (data ? data.sections.map((s) => ({ section: s, blocks: projectSection(s, 'block', replacements), biomes: projectSection(s, 'biome', replacements) })) : []), [data, replacements]);
  const stale = projected.flatMap((p) => [...p.blocks.stale, ...p.biomes.stale]);
  const apply = async () => {
    if (!data || count === 0 || applying || !ready || stale.length > 0) return;
    setApplying(true);
    setNotice(null);
    try {
      const op: ChunkOperation = { name: `Chunk data ${at[0]}, ${at[1]}`, dimension, x: at[0], z: at[1], edits: chunkEdits(pending, replacements) };
      const r = await onApply(op);
      if (!r) return;
      setPending({});
      setReplacements([]);
      setNotice(
        r.summary && r.summary.chunks === 0
          ? { text: 'That changed nothing in the chunk, so the history has nothing new.', error: false }
          : { text: 'Applied as one step: Undo in the view takes it back, and Save there writes it into the world.', error: false },
      );
    } catch (e) {
      setNotice({ text: `Not applied: ${(e as Error).message}`, error: true });
    } finally {
      setApplying(false);
    }
  };
  // Alt+Left goes back, as World data does.
  useEffect(() => {
    if (hidden) return;
    const onKey = (e: KeyboardEvent) => {
      if (!e.altKey || e.ctrlKey || e.key !== 'ArrowLeft' || document.querySelector('[role="dialog"]')) return;
      e.preventDefault();
      leave();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });
  // Ctrl+Enter applies while the page is shown.
  useEffect(() => {
    if (hidden || readOnly) return;
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
        e.preventDefault();
        void apply();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  const blocksRoot = parts.find((p) => p.part === 'blocks')?.root ?? null;
  const status = unquoted(fact(blocksRoot, 'status') ?? fact(blocksRoot, 'Status'));
  const inhabited = Number.parseInt(fact(blocksRoot, 'InhabitedTime') ?? '', 10);
  const editable = !!data && !loadError;

  return (
    <div className="world-data chunk-data" hidden={hidden}>
      <div className="world-data-toolbar">
        <button className="button quiet world-data-back" onClick={leave} title="Alt+Left">
          <Icon name="arrowLeft" />
          World
        </button>
        <span className="world-data-name" title={world.name}>
          {world.name}
        </span>
        <span className="chunk-data-title">
          Chunk {at[0]}, {at[1]}
        </span>
        {data?.version && <span className="badge">{data.version}</span>}
        <span className="world-data-spacer" />
        {readOnly ? (
          <span className="badge" title={READ_ONLY_WHY}>
            Read only
          </span>
        ) : (
          <>
            {count > 0 && <span className="badge warning">{count === 1 ? '1 change waiting' : `${count} changes waiting`}</span>}
            <button className="button" disabled={count === 0 || applying} onClick={() => (setPending({}), setReplacements([]), setNotice(null))}>
              <Icon name="trash" />
              Discard
            </button>
            <button
              className="button primary"
              disabled={count === 0 || applying || !ready || stale.length > 0 || !editable}
              onClick={() => void apply()}
              title={stale.length > 0 ? 'A replacement waits on a kind no longer in its section: undo it first' : !ready ? 'Waits for the editor' : 'One step of the history (Ctrl+Enter)'}
            >
              <Icon name="check" />
              {applying ? 'Applying...' : 'Apply'}
            </button>
          </>
        )}
      </div>
      <div className="world-data-body chunk-data-body">
        <nav className="world-data-rail chunk-rail" aria-label="Chunk">
          <ChunkMap dimension={dimension} at={at} epoch={epoch} hidden={hidden} sheet={palette?.sheet ?? null} onGo={goTo} />
          <div className="chunk-coords" role="group" aria-label="Go to a chunk">
            <span className="chunk-axis" aria-hidden="true">
              Chunk X
            </span>
            <span className="chunk-axis" aria-hidden="true">
              Chunk Z
            </span>
            <NumberField label="Chunk X" value={at[0]} min={-FAR} max={FAR} onCommit={(v) => goTo(v, at[1])} title="X" />
            <NumberField label="Chunk Z" value={at[1]} min={-FAR} max={FAR} onCommit={(v) => goTo(at[0], v)} title="Z" />
          </div>
          <div className="chunk-actions">
            <button className="button small" onClick={() => start && goTo(start[0], start[1])} disabled={!start} title="The chunk the camera is in">
              Camera's chunk
            </button>
            <button className="button small" onClick={() => onShow(at[0], at[1], data?.surface ?? null)} title="Look at this chunk in the 3D view; its changes keep waiting here">
              Show in view
            </button>
          </div>
          <dl className="chunk-facts">
            <dt>Blocks X</dt>
            <dd>
              {at[0] * 16} to {at[0] * 16 + 15}
            </dd>
            <dt>Blocks Z</dt>
            <dd>
              {at[1] * 16} to {at[1] * 16 + 15}
            </dd>
            {!bedrock && (
              <>
                <dt>Region file</dt>
                <dd className="mono">{region}</dd>
              </>
            )}
            {data && (
              <>
                <dt>{bedrock ? 'Chunk form' : 'Saved by'}</dt>
                <dd>{bedrock ? (data.form ?? 'before 1.0') : (data.version ?? (data.dataVersion !== null ? `data version ${data.dataVersion}` : 'unknown'))}</dd>
                {status && (
                  <>
                    <dt>How far made</dt>
                    <dd className="mono">{status.replace(/^minecraft:/, '')}</dd>
                  </>
                )}
                {Number.isFinite(inhabited) && (
                  <>
                    <dt>Players spent</dt>
                    <dd title={`${formatCount(inhabited)} ticks`}>{duration(inhabited)}</dd>
                  </>
                )}
                {data.surface && (
                  <>
                    <dt>Surface</dt>
                    <dd>
                      y {data.surface[0]} to {data.surface[1]}
                    </dd>
                  </>
                )}
                {data.parts.map((p) => (
                  <span key={p.part} className="chunk-fact-pair">
                    <dt>{labelOf(p.part)}</dt>
                    <dd>{sizeText(p.bytes)}</dd>
                  </span>
                ))}
              </>
            )}
          </dl>
        </nav>
        <main className="world-data-content raw chunk-main">
          <Choice
            tabs
            label="Show"
            className="chunk-views"
            value={view}
            onChange={setView}
            options={[
              { value: 'tags', text: 'Tags' },
              { value: 'sections', text: 'Blocks by section', off: !data || data.sections.length === 0 },
            ]}
          />
          {loadError ? (
            <p className="world-data-error chunk-wide" role="alert">
              Chunk {at[0]}, {at[1]} could not be read: {loadError}
            </p>
          ) : loading ? (
            <p className="world-data-muted">Reading chunk {at[0]}, {at[1]}...</p>
          ) : !data ? (
            <div className="raw-empty">
              <p>The game has not made chunk {at[0]}, {at[1]} yet, so nothing of it is stored.</p>
              <p className="world-data-muted">Choose a chunk with land on the map, or type its X and Z.</p>
            </div>
          ) : (
            <>
              {data.damage && (
                <p className="world-data-error chunk-wide" role="alert">
                  Its blocks do not read: {data.damage}. Its tags are shown; a change is applied only if the chunk reads afterwards.
                </p>
              )}
              {view === 'tags' || data.sections.length === 0 ? (
                <RawDataSection
                  source={source}
                  epoch={0}
                  pending={pending}
                  known={known}
                  locks={locks}
                  describe={describe}
                  fileLabel={fileLabel}
                  initialFile="blocks"
                  labelHeading="What it is"
                  treeLabel="The chunk's parts"
                  readOnly={readOnly}
                  {...rawHandlers}
                />
              ) : (
                <SectionsView readOnly={readOnly} projected={projected} replacements={replacements} palette={palette} biomes={biomes} recent={recent} onReplace={(r) => (setNotice(null), setReplacements((list) => withReplacement(list, r)))} onUndo={(r) => setReplacements((list) => list.filter((x) => replacementKey(x) !== replacementKey(r)))} />
              )}
            </>
          )}
        </main>
        <aside className="world-data-changes" aria-label={readOnly ? 'Read only' : 'Changes waiting'}>
          <h2>{readOnly ? 'Read only' : 'Changes waiting'}</h2>
          <p className="world-data-muted">{readOnly ? READ_ONLY_WHY : `Applied to chunk ${at[0]}, ${at[1]} as one step of the history, which Undo takes back. The world is written when you save in the view.`}</p>
          {readOnly ? null : count === 0 ? (
            <p className="world-data-none">Nothing changed yet.</p>
          ) : (
            <ul className="world-data-list">
              {Object.values(pending).map((e) => (
                <li key={`${e.file}:${e.target}:${e.key}`}>
                  <div>
                    <span className="world-data-what">{e.label}</span>
                    <span className="world-data-from">
                      {e.target === 'raw_remove' ? (
                        <b>Taken out</b>
                      ) : e.target === 'raw_add' ? (
                        <>
                          new {e.rawKind}: <b className="mono">{e.value.value.length > 60 ? `${e.value.value.slice(0, 60)}...` : e.value.value}</b>
                        </>
                      ) : (
                        <>
                          <span className="mono">{e.from.value}</span> to <b className="mono">{e.value.value.length > 60 ? `${e.value.value.slice(0, 60)}...` : e.value.value}</b>
                        </>
                      )}
                    </span>
                    <span className="world-data-file">{e.writtenTo}</span>
                  </div>
                  <button className="link-button" aria-label={`Undo ${e.label}`} onClick={() => rawHandlers.onUndo(e)}>
                    Undo
                  </button>
                </li>
              ))}
              {replacements.map((r) => {
                const gone = stale.some((s) => replacementKey(s) === replacementKey(r));
                const name = (id: string) => (r.kind === 'biome' ? biomeLabel(id) : kindName(splitState(id).id));
                return (
                  <li key={replacementKey(r)}>
                    <div>
                      <span className="world-data-what">
                        {sectionWords(r.section)}: {r.kind === 'biome' ? 'biome' : 'blocks'}
                      </span>
                      <span className="world-data-from">
                        {formatCount(r.count)} {name(r.from)} to <b>{name(r.to)}</b>
                      </span>
                      {gone ? (
                        <span className="world-data-error">Nothing of that kind is left to replace: undo this one.</span>
                      ) : (
                        <span className="world-data-file">
                          {PART_FOLDER.blocks}/{region}
                        </span>
                      )}
                    </div>
                    <button className="link-button" aria-label={`Undo replacing ${name(r.from)}`} onClick={() => setReplacements((list) => list.filter((x) => replacementKey(x) !== replacementKey(r)))}>
                      Undo
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
          {notice && (
            <p className={notice.error ? 'world-data-error' : 'world-data-saved'} role={notice.error ? 'alert' : 'status'}>
              {notice.text}
            </p>
          )}
          {!readOnly && (
            <div className="world-data-foot">
              <span>Tags marked Fixed keep the chunk readable: where it is, its version and how its sections are laid out.</span>
              <span>A change the chunk would not read after is refused, and nothing is applied.</span>
            </div>
          )}
        </aside>
      </div>
      {confirm && (
        <ConfirmDialog title="Discard the changes waiting?" confirm={confirm.words} danger onConfirm={() => (confirm.go(), setConfirm(null))} onCancel={() => setConfirm(null)}>
          {count === 1 ? 'One change to' : `${count} changes to`} chunk {at[0]}, {at[1]} {count === 1 ? 'waits' : 'wait'}. Apply {count === 1 ? 'it' : 'them'} first to keep {count === 1 ? 'it' : 'them'}.
        </ConfirmDialog>
      )}
    </div>
  );
}

interface MapProps {
  dimension: Dimension;
  at: readonly [number, number];
  epoch: string;
  hidden: boolean;
  sheet: IconSheet | null;
  onGo(x: number, z: number): void;
}

/**
 * The land around the chunk from above, each column its highest block's
 * colour; a click goes to a chunk, and so do the arrow keys while it has
 * focus. Chunks the game has not made stay clear.
 */
function ChunkMap({ dimension, at, epoch, hidden, sheet, onGo }: MapProps) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [land, setLand] = useState<{ around: readonly [number, number]; land: Land } | null>(null);
  const [hover, setHover] = useState<readonly [number, number] | null>(null);
  useEffect(() => {
    if (hidden) return;
    let stale = false;
    api.editor.land(dimension, at[0], at[1], RADIUS).then(
      (l) => !stale && setLand({ around: at, land: l }),
      () => !stale && setLand(null),
    );
    return () => {
      stale = true;
    };
  }, [dimension, at, epoch, hidden]);
  // The picture of the land, drawn again only when the land or the colours change.
  const picture = useMemo(() => {
    if (!land) return null;
    const colour = (id: string) => sheet?.colors.get(id) ?? PLAIN[id] ?? null;
    return new ImageData(landPixels(land.land.blocks, land.land.cells, land.land.heights, SIDE, colour), SIDE, SIDE);
  }, [land, sheet]);
  useEffect(() => {
    const c = canvas.current;
    const ctx = c?.getContext('2d');
    if (!c || !ctx) return;
    const scale = Math.max(1, Math.ceil(window.devicePixelRatio || 1));
    if (c.width !== SIDE * scale) c.width = c.height = SIDE * scale;
    ctx.imageSmoothingEnabled = false;
    ctx.clearRect(0, 0, c.width, c.height);
    if (picture && land) {
      // The picture is centred on the chunk it was read around; the chosen one may have moved since.
      const off = [(land.around[0] - at[0]) * 16 * scale, (land.around[1] - at[1]) * 16 * scale];
      void createImageBitmap(picture).then((bitmap) => {
        ctx.clearRect(0, 0, c.width, c.height);
        ctx.drawImage(bitmap, off[0]!, off[1]!, SIDE * scale, SIDE * scale);
        outline();
      });
    } else outline();
    function outline() {
      if (!ctx) return;
      const style = getComputedStyle(c!);
      ctx.lineWidth = scale;
      ctx.strokeStyle = style.getPropertyValue('--line').trim() || 'rgba(255,255,255,0.12)';
      for (let i = 1; i <= 2 * RADIUS; i++) {
        const p = i * 16 * scale + 0.5 * scale;
        ctx.beginPath();
        ctx.moveTo(p, 0);
        ctx.lineTo(p, c!.height);
        ctx.moveTo(0, p);
        ctx.lineTo(c!.width, p);
        ctx.stroke();
      }
      const box = (cx: number, cz: number, colour: string, width: number) => {
        ctx.lineWidth = width * scale;
        ctx.strokeStyle = colour;
        const x = (cx - at[0] + RADIUS) * 16 * scale + (width * scale) / 2;
        const z = (cz - at[1] + RADIUS) * 16 * scale + (width * scale) / 2;
        ctx.strokeRect(x, z, 16 * scale - width * scale, 16 * scale - width * scale);
      };
      if (hover && (hover[0] !== at[0] || hover[1] !== at[1])) box(hover[0], hover[1], style.getPropertyValue('--text-soft').trim() || '#ccc', 1);
      box(at[0], at[1], style.getPropertyValue('--accent').trim() || '#a4d46c', 2);
    }
  }, [picture, land, at, hover]);
  const chunkAt = (e: React.MouseEvent<HTMLCanvasElement>): [number, number] => {
    const r = e.currentTarget.getBoundingClientRect();
    const cell = r.width / (2 * RADIUS + 1);
    return [at[0] - RADIUS + Math.floor((e.clientX - r.left) / cell), at[1] - RADIUS + Math.floor((e.clientY - r.top) / cell)];
  };
  return (
    <canvas
      ref={canvas}
      className="chunk-map"
      tabIndex={0}
      role="img"
      aria-label={`Map of the land around chunk ${at[0]}, ${at[1]}; arrow keys go to the chunk beside it`}
      title={hover ? `Chunk ${hover[0]}, ${hover[1]}` : undefined}
      onMouseMove={(e) => {
        const [x, z] = chunkAt(e);
        if (!hover || hover[0] !== x || hover[1] !== z) setHover([x, z]);
      }}
      onMouseLeave={() => setHover(null)}
      onClick={(e) => onGo(...chunkAt(e))}
      onKeyDown={(e) => {
        const step = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
        if (!step) return;
        e.preventDefault();
        onGo(at[0] + step[0]!, at[1] + step[1]!);
      }}
    />
  );
}

interface SectionsProps {
  readOnly: boolean;
  projected: { section: ChunkSection; blocks: ReturnType<typeof projectSection>; biomes: ReturnType<typeof projectSection> }[];
  replacements: readonly Replacement[];
  palette: Props['palette'];
  biomes: readonly string[];
  recent: string[];
  onReplace(r: Replacement): void;
  onUndo(r: Replacement): void;
}

/**
 * The chunk's sections, highest first, and the kinds of block or biome of
 * the one chosen with their counts as they will be. Replace (Enter on a
 * row) makes every block of a kind another: chosen from the palette, its
 * properties kept where the new block has them, or typed as a state.
 */
function SectionsView({ readOnly, projected, replacements, palette, biomes, recent, onReplace, onUndo }: SectionsProps) {
  const ordered = useMemo(() => [...projected].sort((a, b) => b.section.y - a.section.y), [projected]);
  const [chosen, setChosen] = useState<number | null>(null);
  const [kind, setKind] = useState<'block' | 'biome'>('block');
  /** The kind being replaced, and what is typed for it. */
  const [replacing, setReplacing] = useState<{ from: string; count: number; to: string } | null>(null);
  const [error, setError] = useState<string | null>(null);
  // The section with most besides air, at first.
  const current = ordered.find((p) => p.section.y === chosen) ?? [...ordered].sort((a, b) => solid(b.section) - solid(a.section))[0] ?? null;
  useEffect(() => {
    setReplacing(null);
    setError(null);
  }, [current?.section.y, kind]);
  if (!current) return <p className="world-data-muted">No section holds blocks.</p>;
  const hasBiomes = current.section.biomes.length > 0;
  const shownKind = hasBiomes ? kind : 'block';
  // 64 cells of 4 x 4 x 4 blocks in a section, or since 26.4 a biome for each of its 4096 blocks.
  const biomeBlocks = current.section.biomes.reduce((n, b) => n + b.count, 0) > 64;
  const rows = (shownKind === 'block' ? current.blocks : current.biomes).rows;
  const total = rows.reduce((n, r) => n + r.count, 0);
  const sample = (id: string) => palette?.entries.find((e) => e.id === id)?.state ?? null;
  const start = (from: string, count: number) => {
    if (readOnly) return;
    setError(null);
    setReplacing({ from, count, to: shownKind === 'block' ? from : '' });
  };
  const commit = (to: string) => {
    if (!replacing) return;
    const t = to.trim();
    if (!t) return setError(shownKind === 'block' ? 'Name a block, such as minecraft:stone' : 'Choose a biome');
    if (shownKind === 'block' && !/^[a-z0-9_.-]+:[a-z0-9_./-]+(\[[a-z0-9_]+=[a-z0-9_]+(,[a-z0-9_]+=[a-z0-9_]+)*\])?$/.test(t)) return setError('A block state, such as minecraft:oak_stairs[facing=east]');
    onReplace({ kind: shownKind, section: current.section.y, from: replacing.from, to: t, count: replacing.count });
    setReplacing(null);
  };
  const changedIn = (y: number) => replacements.filter((r) => r.section === y).length;
  return (
    <div className="chunk-sections">
      <div className="raw-tree chunk-section-list" role="listbox" aria-label="Sections, highest first">
        {ordered.map((p) => {
          const n = changedIn(p.section.y);
          return (
            <div
              key={p.section.y}
              role="option"
              aria-selected={p === current}
              tabIndex={p === current ? 0 : -1}
              className={`raw-tree-item${p === current ? ' selected' : ''}`}
              onClick={() => setChosen(p.section.y)}
              onKeyDown={(e) => {
                const i = ordered.indexOf(p);
                const next = { ArrowDown: ordered[i + 1], ArrowUp: ordered[i - 1], Home: ordered[0], End: ordered[ordered.length - 1] }[e.key];
                if (!next) return;
                e.preventDefault();
                setChosen(next.section.y);
                (e.currentTarget.parentElement?.querySelector(`[data-y="${next.section.y}"]`) as HTMLElement | null)?.focus();
              }}
              data-y={p.section.y}
              title={`Section ${p.section.y}`}
            >
              <span className="raw-tree-file">
                y {p.section.y * 16} to {p.section.y * 16 + 15}
              </span>
              {n > 0 ? <span className="world-data-changed">{n === 1 ? '1 change' : `${n} changes`}</span> : <span className="world-data-count">{solid(p.section) === 0 ? 'air' : `${p.section.blocks.length} kinds`}</span>}
            </div>
          );
        })}
      </div>
      <section className="raw-main" aria-label="Kinds in the section">
        <div className="raw-head">
          <span className="raw-path">
            {sectionWords(current.section.y)}
            <span className="world-data-muted chunk-section-number">section {current.section.y}</span>
          </span>
          <span className="world-data-muted raw-head-count">
            {rows.length} {rows.length === 1 ? 'kind' : 'kinds'}
          </span>
        </div>
        {hasBiomes && (
          <div className="raw-tools">
            <Choice
              label="Kinds of"
              value={shownKind}
              onChange={setKind}
              options={[
                ['block', 'Blocks'],
                ['biome', 'Biomes', biomeBlocks ? 'One for each block' : 'In cells of 4 by 4 by 4 blocks'],
              ]}
            />
          </div>
        )}
        <div className="raw-table-pane">
          <table className="world-data-table chunk-kinds">
            <thead>
              <tr>
                <th>{shownKind === 'block' ? 'Block' : 'Biome'}</th>
                <th>{shownKind === 'block' ? 'State' : 'Id'}</th>
                <th>{shownKind === 'block' || biomeBlocks ? 'Blocks' : 'Cells'}</th>
                <th>Share</th>
                <th aria-label="Actions" />
              </tr>
            </thead>
            <tbody onKeyDown={rowKeys}>
              {rows.map((r) => {
                const { id, properties } = splitState(r.id);
                const changed = r.from.length > 0;
                const isReplacing = replacing?.from === r.id;
                return (
                  <tr
                    key={r.id}
                    className={`raw-row${changed ? ' set' : ''}`}
                    data-row
                    tabIndex={0}
                    onKeyDown={(e) => {
                      if (e.target !== e.currentTarget) return;
                      if (e.key === 'Enter' && !changed) start(r.id, r.count);
                      else return;
                      e.preventDefault();
                    }}
                    onDoubleClick={() => !changed && start(r.id, r.count)}
                  >
                    <td title={r.id}>
                      <span className="chunk-kind">
                        {shownKind === 'block' && <BlockIcon id={id} sheet={palette?.sheet ?? null} size={20} />}
                        <span className="chunk-kind-name">{shownKind === 'block' ? kindName(id) : biomeLabel(id)}</span>
                      </span>
                    </td>
                    <td className="mono world-data-muted" title={properties || id}>
                      {shownKind === 'block' ? properties || '' : id}
                      {changed && <span className="world-data-was">was {r.from.map((f) => (shownKind === 'block' ? kindName(splitState(f).id) : biomeLabel(f))).join(', ')}</span>}
                    </td>
                    <td className="chunk-count">{formatCount(r.count)}</td>
                    <td className="chunk-count world-data-muted">{total ? `${((100 * r.count) / total).toFixed(r.count * 1000 < total ? 2 : 1)} %` : ''}</td>
                    <td className="raw-actions">
                      {changed && r.replacing ? (
                        <button className="link-button" onClick={() => onUndo(r.replacing!)}>
                          Undo
                        </button>
                      ) : !isReplacing && !readOnly ? (
                        <button className="link-button" onClick={() => start(r.id, r.count)} title="Every one of them becomes another kind (Enter)">
                          Replace
                        </button>
                      ) : null}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
        {replacing && (
          <div className="chunk-replace" role="group" aria-label="Replace">
            <div className="chunk-replace-head">
              <span>
                Replace {formatCount(replacing.count)} {shownKind === 'block' ? kindName(splitState(replacing.from).id) : biomeLabel(replacing.from)} with
              </span>
              {shownKind === 'block' && (
                <input
                  className="raw-input mono"
                  aria-label="The block state to put there"
                  autoFocus
                  value={replacing.to}
                  spellCheck={false}
                  aria-invalid={!!error}
                  onChange={(e) => (setReplacing({ ...replacing, to: e.target.value }), setError(null))}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') commit(replacing.to);
                    if (e.key === 'Escape') {
                      e.stopPropagation();
                      setReplacing(null);
                    }
                  }}
                />
              )}
              {shownKind === 'block' && (
                <button className="button small primary" onClick={() => commit(replacing.to)} disabled={replacing.to.trim() === replacing.from}>
                  Replace
                </button>
              )}
              <button className="button small" onClick={() => setReplacing(null)}>
                Cancel
              </button>
            </div>
            {error && (
              <span className="raw-error" role="alert">
                {error}
              </span>
            )}
            {shownKind === 'block' ? (
              palette && (
                <div className="chunk-replace-palette">
                  <BlockPalette
                    entries={palette.entries}
                    tabs={palette.tabs}
                    sheet={palette.sheet}
                    version={palette.version}
                    recent={recent}
                    current={splitState(replacing.to).id}
                    onPick={(id) => (setReplacing({ ...replacing, to: carriedState(replacing.from, id, sample(id)) }), setError(null))}
                  />
                </div>
              )
            ) : (
              <BiomePicker biomes={biomes} value={replacing.to} onChange={(b) => commit(b)} label="Biomes" />
            )}
          </div>
        )}
      </section>
    </div>
  );
}

/** Blocks in a section besides air. */
function solid(s: ChunkSection): number {
  return s.blocks.reduce((n, b) => (/^minecraft:(cave_|void_)?air$/.test(b.id) ? n : n + b.count), 0);
}
