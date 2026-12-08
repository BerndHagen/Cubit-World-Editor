import { useCallback, useEffect, useRef, useState } from 'react';

import { api } from '../api';
import { boxOf, columnsToRedraw, operation, type Box, type Corners, type Mode, type PatternRow, type Vec3 } from '../lib/edit';
import { pasteAtClick, pasteBox, pasteOperation, pasteProblem, turnedAt, type MirrorChoice, type Quarters } from '../lib/paste';
import { formatBytes, formatCount } from '../lib/format';
import { cancellable, finishJob, startJob, withProgress, type Job, type JobKind } from '../lib/jobs';
import type { ClipboardInfo, CopyResult, Dimension, EditResult, EditSummary, HistoryEntry, PaletteEntry, PaletteTab, PickHit, ViewerInfo, ViewerProgress, WorldInfo } from '../shared/api';
import { drawIcons, type IconSheet } from '../view/icons';
import { forward, rayThrough } from '../view/math';
import { parseBatch, WorldRenderer, type Camera, type FrameStats } from '../view/renderer';
import { ConfirmDialog } from './ConfirmDialog';
import { EditPanel, editProblem } from './EditPanel';
import { ActivityPanel } from './ActivityPanel';
import { Icon, type IconName } from './Icon';
import './WorldView.css';

const VIEW_DISTANCES = [8, 12, 16, 24, 32];
const BATCH = 48;
const IN_FLIGHT = 2;
const FOV = (70 * Math.PI) / 180;
/** The selection box's colour: the accent, as RGBA from 0 to 1. */
const SELECTION_COLOR = [0x7f / 255, 0xcf / 255, 0x68 / 255, 1];
/** Where a paste lands: amber, apart from the selection's green. */
const PASTE_COLOR = [0xf2 / 255, 0xb8 / 255, 0x4b / 255, 1];

type Tool = 'look' | 'select';

const RECENT_KEY = 'cubit.recentBlocks';
const RECENT_MAX = 8;

function loadRecent(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(RECENT_KEY) ?? '[]') as unknown;
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string').slice(0, RECENT_MAX) : [];
  } catch {
    return [];
  }
}

/** What the view's loop offers the editing interface. */
interface ViewControl {
  setSelection(box: Box | null): void;
  setPasteBox(box: Box | null): void;
  /** Shows a paste preview's meshes at a corner, or none. */
  setGhost(bytes: Uint8Array | null, at: Vec3): void;
  moveGhost(at: Vec3): void;
  /** Draws columns again, given as x, z, where they are loaded. */
  redraw(columns: [number, number][]): void;
  redrawAll(): void;
}
const DIMENSIONS: { id: Dimension; label: string; chunks: (w: WorldInfo) => number }[] = [
  { id: 'overworld', label: 'Overworld', chunks: (w) => w.overworldChunks },
  { id: 'nether', label: 'Nether', chunks: (w) => w.netherChunks },
  { id: 'end', label: 'End', chunks: (w) => w.endChunks },
];

type Phase =
  | { kind: 'loading'; message: string; progress?: ViewerProgress }
  | { kind: 'ready'; info: ViewerInfo }
  | { kind: 'error'; message: string }
  | { kind: 'empty' };

interface Props {
  folder: string;
  world: WorldInfo;
  onClose(): void;
}

/**
 * A world in 3D with the editor around it: fly through it, select a box,
 * fill or replace its blocks. Edits are staged, with undo and redo, until
 * they are saved.
 */
export function WorldView({ folder, world, onClose }: Props) {
  const name = world.name;
  const canvas = useRef<HTMLCanvasElement>(null);
  // The first dimension with chunks; a world without any shows its empty state.
  const [dimension, setDimension] = useState<Dimension | null>(() => DIMENSIONS.find((d) => d.chunks(world) > 0)?.id ?? null);
  const [distance, setDistance] = useState(16);
  const distanceRef = useRef(distance);
  const [phase, setPhase] = useState<Phase>({ kind: 'loading', message: 'Opening the world...' });
  const [stats, setStats] = useState<FrameStats & { fps: number; camera: Camera; speed: number; pending: number } | null>(null);
  const [locked, setLocked] = useState(false);
  const [hover, setHover] = useState<PickHit | null>(null);

  // Editing.
  const [tool, setTool] = useState<Tool>('look');
  const [mode, setMode] = useState<Mode>('fill');
  const [corners, setCorners] = useState<Corners | null>(null);
  const [rows, setRows] = useState<PatternRow[]>([{ block: 'stone', weight: '1' }]);
  const [mask, setMask] = useState('');
  const [history, setHistory] = useState<HistoryEntry[]>([]);
  const [editorReady, setEditorReady] = useState(false);
  const [jobs, setJobs] = useState<Job[]>([]);
  const nextJob = useRef(1);
  /** Set while a job runs, before React has drawn it. */
  const jobRunning = useRef(false);
  const [preview, setPreview] = useState<EditSummary | null>(null);
  const [editError, setEditError] = useState<string | null>(null);
  const [editNote, setEditNote] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ text: string; error: boolean } | null>(null);
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const [palette, setPalette] = useState<{ entries: PaletteEntry[]; tabs: PaletteTab[]; sheet: IconSheet | null; version: string | null } | null>(null);
  const [activeRow, setActiveRow] = useState(0);
  const [recent, setRecent] = useState<string[]>(loadRecent);
  // Pasting.
  const [clipboard, setClipboard] = useState<ClipboardInfo | null>(null);
  const [pasteAt, setPasteAt] = useState<Vec3 | null>(null);
  const [quarters, setQuarters] = useState<Quarters>(0);
  const [mirror, setMirror] = useState<MirrorChoice>('none');
  const [includeAir, setIncludeAir] = useState(true);
  const [showGhost, setShowGhost] = useState(true);
  /** The see-through preview: loading, shown, or too large to show. */
  const [ghostState, setGhostState] = useState<'none' | 'loading' | 'shown' | 'too-large'>('none');
  const pasteRef = useRef({ mode, clipboard, quarters });
  pasteRef.current = { mode, clipboard, quarters };
  /** The paste box as drawn, for a view that starts again (another dimension). */
  const pasteDrawRef = useRef<Box | null>(null);
  pasteDrawRef.current = mode === 'paste' && clipboard && pasteAt ? pasteBox(pasteAt, clipboard.size, quarters) : null;
  const activeRowRef = useRef(activeRow);
  activeRowRef.current = activeRow;
  const toolRef = useRef(tool);
  const control = useRef<ViewControl | null>(null);
  const cornersRef = useRef(corners);
  toolRef.current = tool;
  cornersRef.current = corners;
  const staged = history.filter((h) => h.applied).length;
  const runningJob = jobs.find((j) => j.outcome === null) ?? null;
  const busy = runningJob !== null;
  const dimensionRef = useRef(dimension);
  dimensionRef.current = dimension;

  useEffect(() => {
    distanceRef.current = distance;
  }, [distance]);

  // The world's stage: what an earlier session staged shows at once.
  useEffect(() => {
    let closed = false;
    api.editor
      .open(folder)
      .then(async (h) => {
        if (closed) return;
        setHistory(h);
        setEditorReady(true);
        // The clipboard outlives a world: a copy from another one may be pasted here.
        const c = await api.editor.clipboard();
        if (!closed) setClipboard(c);
      })
      .catch((e: Error) => !closed && setNotice({ text: `Editing is not available: ${e.message}`, error: true }));
    return () => {
      closed = true;
      void api.editor.close();
    };
  }, [folder]);

  /** Puts a block, or a full state picked from the view, into the active pattern row. */
  const pickBlock = useCallback((block: string) => {
    const bare = block.replace(/\[.*$/, '');
    const id = bare.includes(':') ? bare : `minecraft:${bare}`;
    setRows((rows) => rows.map((r, i) => (i === activeRowRef.current ? { ...r, block: block.replace(/^minecraft:/, '') } : r)));
    setRecent((recent) => {
      const next = [id, ...recent.filter((r) => r !== id)].slice(0, RECENT_MAX);
      localStorage.setItem(RECENT_KEY, JSON.stringify(next));
      return next;
    });
  }, []);
  const pickRef = useRef(pickBlock);
  pickRef.current = pickBlock;

  // Coordinates belong to a dimension.
  useEffect(() => {
    setCorners(null);
    setPasteAt(null);
  }, [dimension]);
  useEffect(
    () => control.current?.setPasteBox(mode === 'paste' && clipboard && pasteAt ? pasteBox(pasteAt, clipboard.size, quarters) : null),
    [mode, clipboard, pasteAt, quarters],
  );
  // The see-through preview: meshed again when what is pasted or how it is
  // turned changes; moved, not meshed, when only where changes.
  const ghostWanted = mode === 'paste' && clipboard !== null && pasteAt !== null && showGhost && phase.kind === 'ready';
  const pasteAtRef = useRef(pasteAt);
  pasteAtRef.current = pasteAt;
  useEffect(() => {
    if (!ghostWanted) {
      control.current?.setGhost(null, [0, 0, 0]);
      setGhostState('none');
      return;
    }
    let stale = false;
    setGhostState('loading');
    api.viewer
      .pastePreview(quarters, mirror)
      .then((bytes) => {
        if (stale) return;
        control.current?.setGhost(bytes, pasteAtRef.current ?? [0, 0, 0]);
        setGhostState(bytes ? 'shown' : 'too-large');
      })
      .catch(() => !stale && setGhostState('none'));
    return () => {
      stale = true;
    };
  }, [ghostWanted, clipboard, quarters, mirror]);
  useEffect(() => {
    if (pasteAt) control.current?.moveGhost(pasteAt);
  }, [pasteAt]);
  useEffect(() => control.current?.setSelection(corners ? boxOf(corners) : null), [corners]);
  // A preview counts the operation as it stood.
  useEffect(() => {
    setPreview(null);
    setEditNote(null);
  }, [mode, corners, rows, mask, dimension, pasteAt, quarters, mirror, includeAir, clipboard]);
  useEffect(() => api.editor.onProgress((progress) => setJobs((jobs) => withProgress(jobs, progress))), []);

  /**
   * Runs a job, one at a time, and lists it in the Jobs tab: `settle` tells
   * what it came to. Resolves to the task's result, or undefined when it failed.
   */
  const track = useCallback(
    async <T,>(kind: JobKind, name: string, task: () => Promise<T>, settle: (r: T) => { cancelled?: boolean; summary?: EditSummary | null }): Promise<T | undefined> => {
      if (jobRunning.current) return undefined;
      jobRunning.current = true;
      const id = nextJob.current++;
      setJobs((jobs) => [startJob(id, kind, name), ...jobs]);
      try {
        const r = await task();
        const { cancelled = false, summary = null } = settle(r);
        setJobs((jobs) => finishJob(jobs, id, cancelled ? 'cancelled' : 'done', { summary }));
        return r;
      } catch (e) {
        setJobs((jobs) => finishJob(jobs, id, 'failed', { error: (e as Error).message }));
        throw e;
      } finally {
        jobRunning.current = false;
      }
    },
    [],
  );

  /** Runs an edit step as a job and draws what it changed. */
  const run = useCallback(
    async (kind: JobKind, name: string, step: () => Promise<EditResult>, after?: (r: EditResult) => void) => {
      setEditError(null);
      setEditNote(null);
      try {
        const r = await track(kind, name, step, (r) => ({ cancelled: r.cancelled, summary: r.summary }));
        if (!r) return;
        setHistory(r.history);
        control.current?.redraw(columnsToRedraw(r.changed.filter((c) => c.dimension === dimensionRef.current)));
        if (r.cancelled) setEditNote('Cancelled; nothing changed.');
        else after?.(r);
      } catch (e) {
        setEditError((e as Error).message);
      }
    },
    [track],
  );
  const doCancel = () => {
    if (!runningJob || !cancellable(runningJob.kind)) return;
    setJobs((jobs) => jobs.map((j) => (j.id === runningJob.id ? { ...j, stopping: true } : j)));
    void api.editor.cancel();
  };

  const ready = editorReady && dimension !== null && !busy;
  const problem = mode === 'paste' ? pasteProblem(clipboard, pasteAt, world.dataVersion) : editProblem(mode, corners, rows, mask);
  const canRun = ready && problem === null;
  const currentPaste = () => (mode === 'paste' && dimension && clipboard && pasteAt ? pasteOperation(clipboard, dimension, pasteAt, quarters, mirror, includeAir) : null);
  const currentOp = () => (mode !== 'paste' && dimension && corners ? operation(mode, dimension, boxOf(corners), rows, mask) : null);
  const doPreview = () => {
    if (!canRun) return;
    const paste = currentPaste();
    const op = currentOp();
    if (paste) void run('preview', paste.name, () => api.editor.previewPaste(paste), (r) => setPreview(r.summary));
    else if (op) void run('preview', op.name, () => api.editor.preview(op), (r) => setPreview(r.summary));
  };
  const doApply = () => {
    if (!canRun) return;
    const paste = currentPaste();
    const op = currentOp();
    if (paste) void run('apply', paste.name, () => api.editor.paste(paste), () => setPreview(null));
    else if (op) void run('apply', op.name, () => api.editor.apply(op), () => setPreview(null));
  };
  const copyBox = corners?.b ? boxOf(corners) : null;
  const canCopy = ready && copyBox !== null;
  /** Copies the selection, or cuts it: copies, then fills it with air as one operation. */
  const doCopy = async (cut: boolean) => {
    const selected = copyBox;
    if (!canCopy || !dimension || !selected) return;
    const size = [0, 1, 2].map((i) => selected.max[i]! - selected.min[i]! + 1).join(' x ');
    setEditError(null);
    setEditNote(null);
    try {
      const r = await track<CopyResult>(cut ? 'cut' : 'copy', size, () => (cut ? api.editor.cut : api.editor.copy)(dimension, selected.min, selected.max), (r) => ({ cancelled: r.cancelled, summary: r.edit?.summary ?? null }));
      if (!r || r.cancelled || !r.clipboard) {
        if (r?.cancelled) setEditNote(`${cut ? 'Cut' : 'Copy'} cancelled; nothing changed.`);
        return;
      }
      setClipboard(r.clipboard);
      if (r.edit) {
        setHistory(r.edit.history);
        control.current?.redraw(columnsToRedraw(r.edit.changed.filter((c) => c.dimension === dimensionRef.current)));
      }
      // A cut is pasted back where it was until it is moved; a copy beside it.
      setPasteAt(cut ? [...selected.min] : [selected.max[0] + 1, selected.min[1], selected.min[2]]);
      setQuarters(0);
      setMirror('none');
      const mobs = r.clipboard.entities;
      const withEntities = mobs > 0 ? ` and ${formatCount(mobs)} ${mobs === 1 ? 'entity' : 'entities'}` : '';
      setNotice({ text: `${cut ? 'Cut' : 'Copied'} ${size}: ${formatCount(r.clipboard.blocks)} blocks${withEntities}. Paste with Ctrl+V.`, error: false });
    } catch (e) {
      setEditError((e as Error).message);
    }
  };
  /** Paste mode, starting beside the selection when no place is set. */
  const startPaste = () => {
    if (!clipboard) return;
    setMode('paste');
    if (!pasteAt) {
      const sel = corners ? boxOf(corners) : null;
      setPasteAt(sel ? [sel.max[0] + 1, sel.min[1], sel.min[2]] : null);
    }
  };
  const turn = (by: 1 | -1) => {
    const next = (((quarters + by) % 4) + 4) % 4 as Quarters;
    if (clipboard && pasteAt) setPasteAt(turnedAt(pasteAt, clipboard.size, quarters, next));
    setQuarters(next);
  };
  const doUndo = () => ready && staged > 0 && void run('undo', history[staged - 1]?.name ?? '', () => api.editor.undo());
  const doRedo = () => ready && history.length > staged && void run('redo', history[staged]?.name ?? '', () => api.editor.redo());
  const operations = (n: number) => `${formatCount(n)} ${n === 1 ? 'operation' : 'operations'}`;
  const doSave = async () => {
    if (!ready || staged === 0) return;
    setNotice(null);
    try {
      const saved = await track('save', operations(staged), () => api.editor.save(), () => ({}));
      if (!saved) return;
      setHistory([]);
      setNotice({ text: `Saved ${operations(saved.operations)} into the world. A backup was taken first.`, error: false });
    } catch (e) {
      setNotice({ text: `Not saved: ${(e as Error).message}`, error: true });
    }
  };
  const doDiscard = async () => {
    setConfirmDiscard(false);
    try {
      const done = await track('discard', operations(history.length), () => api.editor.discard().then(() => true), () => ({}));
      if (!done) return;
      setHistory([]);
      control.current?.redrawAll();
      setNotice({ text: 'Discarded the staged changes; the world is as it was.', error: false });
    } catch (e) {
      setNotice({ text: `Not discarded: ${(e as Error).message}`, error: true });
    }
  };

  // Shortcuts, as the prototype lists them; never while typing or looking around.
  const shortcuts = useRef<(e: KeyboardEvent) => void>(() => {});
  shortcuts.current = (e: KeyboardEvent) => {
    if (document.pointerLockElement || confirmDiscard) return;
    const target = e.target as HTMLElement | null;
    const typing = target?.tagName === 'INPUT' || target?.tagName === 'TEXTAREA' || target?.tagName === 'SELECT';
    const ctrl = e.ctrlKey || e.metaKey;
    if (ctrl && e.key === 'Enter') {
      e.preventDefault();
      doApply();
      return;
    }
    if (typing) return;
    const key = e.key.toLowerCase();
    if (ctrl && key === 'z' && !e.shiftKey) doUndo();
    else if (ctrl && (key === 'y' || (key === 'z' && e.shiftKey))) doRedo();
    else if (ctrl && key === 's') void doSave();
    else if (ctrl && key === 'c') void doCopy(false);
    else if (ctrl && key === 'x') void doCopy(true);
    else if (ctrl && key === 'v') startPaste();
    else if (ctrl || e.altKey) return;
    else if (mode === 'paste' && e.key === ']') turn(1);
    else if (mode === 'paste' && e.key === '[') turn(-1);
    else if (key === 'b') setTool('select');
    else if (key === 'l') setTool('look');
    else if (key === 'f' && e.shiftKey) setMode('fill');
    else if (key === 'r' && !e.shiftKey) setMode('replace');
    else if (e.key === 'Escape' && toolRef.current === 'select') setCorners(null);
    else return;
    e.preventDefault();
  };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => shortcuts.current(e);
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  useEffect(() => {
    const element = canvas.current;
    setStats(null);
    setHover(null);
    if (!dimension) {
      setPhase({ kind: 'empty' });
      return;
    }
    if (!element) return;
    let disposed = false;
    let renderer: WorldRenderer | null = null;
    let iconUrl: string | null = null;
    let frame = 0;
    const keys = new Set<string>();
    const camera: Camera = { x: 0, y: 100, z: 0, yaw: 0, pitch: -0.3 };
    let speed = 24;
    // The cursor over the canvas in normalised device coordinates, while the pointer is free.
    let cursor: [number, number] | null = null;

    const stopProgress = api.viewer.onProgress((progress) => {
      if (!disposed) setPhase({ kind: 'loading', message: `Getting the game files for ${progress.version}`, progress });
    });

    const start = async () => {
      setPhase({ kind: 'loading', message: 'Opening the world...' });
      const info = await api.viewer.open(folder, dimension);
      if (disposed) return;
      setPhase({ kind: 'loading', message: 'Loading textures...' });
      const levels = await api.viewer.textures();
      renderer = new WorldRenderer(element, (message) => !disposed && setPhase({ kind: 'error', message: `Graphics error: ${message}` }));
      await renderer.init(info.textureSize, info.textureLayers, levels);
      renderer.setSky(dimension);
      if (disposed) {
        renderer.destroy();
        return;
      }
      [camera.x, camera.y, camera.z] = info.start;
      setPhase({ kind: 'ready', info });
      // The palette: the world's blocks, drawn from the textures loaded above.
      api.viewer
        .palette()
        .then(async ({ blocks: entries, tabs }) => {
          if (disposed) return;
          setPalette({ entries, tabs, sheet: null, version: info.assets[0] ?? null });
          const sheet = await drawIcons(entries, levels[0]!, info.textureSize);
          if (disposed) {
            URL.revokeObjectURL(sheet.url);
            return;
          }
          iconUrl = sheet.url;
          setPalette({ entries, tabs, sheet, version: info.assets[0] ?? null });
        })
        .catch((e: Error) => !disposed && setNotice({ text: `The block palette is not available: ${e.message}`, error: true }));
      const drawn = renderer;
      const redraw = (columns: [number, number][]) => {
        const wanted = columns.filter(([x, z]) => drawn.has(x, z));
        for (let i = 0; i < wanted.length; i += BATCH) {
          const batch = wanted.slice(i, i + BATCH);
          api.viewer
            .mesh(batch.flat())
            .then((bytes) => {
              if (!disposed) for (const column of parseBatch(bytes)) drawn.upload(column);
            })
            .catch((e: Error) => !disposed && setPhase({ kind: 'error', message: e.message }));
        }
      };
      control.current = {
        setSelection: (box) => drawn.setSelection(box, SELECTION_COLOR),
        setPasteBox: (box) => drawn.setBox('paste', box, PASTE_COLOR),
        setGhost: (bytes, at) => (bytes ? drawn.setGhost(parseBatch(bytes), at) : drawn.clearGhost()),
        moveGhost: (at) => drawn.moveGhost(at),
        redraw,
        redrawAll: () => redraw([...drawn.keys()].map((c) => [c.x, c.z])),
      };
      const selected = cornersRef.current;
      drawn.setSelection(selected ? boxOf(selected) : null, SELECTION_COLOR);
      const p = pasteDrawRef.current;
      drawn.setBox('paste', p, PASTE_COLOR);

      // Streaming: keep the columns within the view distance meshed, nearest first.
      // It runs only when something it depends on changed: the camera entered
      // another chunk, the view distance changed, or a batch came back and
      // freed a request. Standing still, it does nothing.
      let inFlight = 0;
      // Columns asked for and not answered yet, and those not asked for yet.
      let inFlightColumns = 0;
      let pending = 0;
      let streamed: { cx: number; cz: number; radius: number } | null = null;
      let runAgain = false;
      // Chunk positions as numbers, not strings, so the sets cost no garbage.
      const OFFSET = 2 ** 21;
      const columnKey = (x: number, z: number) => (x + OFFSET) * 2 ** 22 + (z + OFFSET);
      const keyX = (key: number) => Math.floor(key / 2 ** 22) - OFFSET;
      const keyZ = (key: number) => (key % 2 ** 22) - OFFSET;
      const requested = new Set<number>();
      const stream = () => {
        if (!renderer || disposed) return;
        const radius = distanceRef.current;
        const cx = Math.floor(camera.x / 16);
        const cz = Math.floor(camera.z / 16);
        if (!runAgain && streamed && streamed.cx === cx && streamed.cz === cz && streamed.radius === radius) return;
        runAgain = false;
        streamed = { cx, cz, radius };
        renderer.setViewDistance(radius);
        const keep = (radius + 3) ** 2;
        for (const c of [...renderer.keys()]) {
          if ((c.x - cx) ** 2 + (c.z - cz) ** 2 > keep) renderer.remove(c.x, c.z);
        }
        for (const key of requested) {
          if ((keyX(key) - cx) ** 2 + (keyZ(key) - cz) ** 2 > keep) requested.delete(key);
        }
        const wanted: [number, number, number][] = [];
        for (let dz = -radius; dz <= radius; dz++) {
          for (let dx = -radius; dx <= radius; dx++) {
            const d = dx * dx + dz * dz;
            if (d > radius * radius) continue;
            if (!requested.has(columnKey(cx + dx, cz + dz))) wanted.push([cx + dx, cz + dz, d]);
          }
        }
        pending = wanted.length + inFlightColumns;
        // Exact, for automated runs; the status bar shows it twice a second.
        const el = canvas.current;
        if (el) {
          el.dataset.streamRadius = String(radius);
          el.dataset.pending = String(pending);
        }
        if (wanted.length === 0 || inFlight >= IN_FLIGHT) return;
        wanted.sort((a, b) => a[2] - b[2]);
        const batch = wanted.slice(0, BATCH);
        for (const [x, z] of batch) requested.add(columnKey(x, z));
        inFlight += 1;
        inFlightColumns += batch.length;
        // Room for another batch at once, while this one is meshed.
        if (inFlight < IN_FLIGHT) runAgain = true;
        api.viewer
          .mesh(batch.flatMap(([x, z]) => [x, z]))
          .then((bytes) => {
            if (disposed || !renderer) return;
            for (const column of parseBatch(bytes)) {
              if (requested.has(columnKey(column.x, column.z))) renderer.upload(column);
            }
          })
          .catch((e: Error) => !disposed && setPhase({ kind: 'error', message: e.message }))
          .finally(() => {
            inFlight -= 1;
            inFlightColumns -= batch.length;
            runAgain = true;
          });
      };

      // Picking: along the crosshair while looking around, else through the cursor.
      // A new pick goes out only when the ray changed, one at a time.
      let picking = false;
      let pickedRay = '';
      let hovered = '';
      const pick = () => {
        if (!renderer || picking) return;
        const isLocked = document.pointerLockElement === element;
        const aspect = element.width / Math.max(1, element.height);
        const direction = isLocked
          ? forward(camera.yaw, camera.pitch)
          : cursor && rayThrough(camera.yaw, camera.pitch, FOV, aspect, cursor[0], cursor[1]);
        const ray = direction ? [camera.x, camera.y, camera.z, ...direction].map((v) => v.toFixed(4)).join(',') : '';
        if (ray === pickedRay) return;
        pickedRay = ray;
        if (!direction) {
          renderer.setOutline(null);
          hovered = '';
          setHover(null);
          return;
        }
        picking = true;
        api.viewer
          .pick([camera.x, camera.y, camera.z], direction, distanceRef.current * 16, false)
          .then((hit) => {
            if (disposed || !renderer) return;
            renderer.setOutline(hit);
            // React hears of a new block or face only, not of every move along one.
            const key = hit ? `${hit.block.join(',')},${hit.face},${hit.state}` : '';
            if (key !== hovered) {
              hovered = key;
              setHover(hit);
            }
          })
          .catch((e: Error) => !disposed && setPhase({ kind: 'error', message: e.message }))
          .finally(() => {
            picking = false;
          });
      };

      let last = performance.now();
      let fpsFrames = 0;
      let fpsTime = last;
      let fps = 0;
      const tick = (now: number) => {
        if (disposed || !renderer) return;
        const dt = Math.min(0.1, (now - last) / 1000);
        last = now;
        const boost = keys.has('ControlLeft') || keys.has('ControlRight') ? 4 : 1;
        const step = speed * boost * dt;
        const [fx, , fz] = forward(camera.yaw, 0);
        const move = (ax: number, az: number) => {
          camera.x += ax * step;
          camera.z += az * step;
        };
        if (keys.has('KeyW')) move(fx, fz);
        if (keys.has('KeyS')) move(-fx, -fz);
        if (keys.has('KeyA')) move(fz, -fx);
        if (keys.has('KeyD')) move(-fz, fx);
        if (keys.has('Space') || keys.has('KeyE')) camera.y += step;
        if (keys.has('KeyQ') || keys.has('ShiftLeft') || keys.has('ShiftRight')) camera.y -= step;

        const rect = element.getBoundingClientRect();
        const ratio = window.devicePixelRatio || 1;
        const w = Math.max(1, Math.round(rect.width * ratio));
        const h = Math.max(1, Math.round(rect.height * ratio));
        if (element.width !== w || element.height !== h) {
          element.width = w;
          element.height = h;
        }
        stream();
        pick();
        const frameStats = renderer.render(camera, FOV);
        fpsFrames += 1;
        if (now - fpsTime >= 500) {
          fps = (fpsFrames * 1000) / (now - fpsTime);
          fpsFrames = 0;
          fpsTime = now;
          setStats({ ...frameStats, fps, camera: { ...camera }, speed, pending });
        }
        frame = requestAnimationFrame(tick);
      };
      frame = requestAnimationFrame(tick);
    };

    // Movement keys while looking around, or while the view has the focus.
    const onKey = (down: boolean) => (e: KeyboardEvent) => {
      const focused = document.activeElement === element;
      if (document.pointerLockElement !== element && !(focused && !e.ctrlKey && !e.metaKey && !e.altKey)) {
        if (!down) keys.delete(e.code);
        return;
      }
      if (document.pointerLockElement !== element) {
        // Shift is left out here: it picks the second corner.
        if (!['KeyW', 'KeyA', 'KeyS', 'KeyD', 'KeyQ', 'KeyE', 'Space'].includes(e.code)) return;
        if (down) keys.add(e.code);
        else keys.delete(e.code);
        e.preventDefault();
        return;
      }
      // The hint promises Esc lets go; do not depend on the host doing it.
      if (down && e.code === 'Escape') {
        e.preventDefault();
        document.exitPointerLock();
        return;
      }
      if (down) keys.add(e.code);
      else keys.delete(e.code);
      e.preventDefault();
    };
    const keyDown = onKey(true);
    const keyUp = onKey(false);
    // Holding the right button looks around without capturing the pointer.
    let dragLook = false;
    const onMouse = (e: MouseEvent) => {
      if (dragLook) {
        camera.yaw -= e.movementX * 0.0025;
        camera.pitch = Math.max(-1.55, Math.min(1.55, camera.pitch - e.movementY * 0.0025));
      }
      if (document.pointerLockElement !== element) {
        const rect = element.getBoundingClientRect();
        const inside = e.clientX >= rect.left && e.clientX < rect.right && e.clientY >= rect.top && e.clientY < rect.bottom;
        cursor = inside ? [((e.clientX - rect.left) / rect.width) * 2 - 1, 1 - ((e.clientY - rect.top) / rect.height) * 2] : null;
        return;
      }
      camera.yaw -= e.movementX * 0.0025;
      camera.pitch = Math.max(-1.55, Math.min(1.55, camera.pitch - e.movementY * 0.0025));
    };
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      speed = Math.max(2, Math.min(400, speed * (e.deltaY < 0 ? 1.25 : 0.8)));
    };
    const onLeave = () => {
      cursor = null;
    };
    const onLock = () => {
      const isLocked = document.pointerLockElement === element;
      setLocked(isLocked);
      if (!isLocked) keys.clear();
    };
    /**
     * The block a click hit: picked along the click's own ray, not taken from
     * the hover, which may still answer for where the cursor was before.
     * While looking around, along the crosshair.
     */
    const pickAtClick = (e: MouseEvent): Promise<PickHit | null> => {
      const locked = document.pointerLockElement === element;
      const rect = element.getBoundingClientRect();
      const aspect = element.width / Math.max(1, element.height);
      const direction = locked
        ? forward(camera.yaw, camera.pitch)
        : rayThrough(camera.yaw, camera.pitch, FOV, aspect, ((e.clientX - rect.left) / rect.width) * 2 - 1, 1 - ((e.clientY - rect.top) / rect.height) * 2);
      return api.viewer.pick([camera.x, camera.y, camera.z], direction, distanceRef.current * 16, false);
    };
    const onClick = (e: MouseEvent) => {
      const paste = pasteRef.current;
      if (toolRef.current === 'select' && paste.mode === 'paste' && paste.clipboard) {
        // In paste mode a click places the copy on the face clicked.
        pickAtClick(e)
          .then((hit) => {
            if (disposed || !hit) return;
            const { clipboard: c, quarters: q } = pasteRef.current;
            if (c) setPasteAt(pasteAtClick([...hit.block] as Vec3, hit.face, c.size, q));
          })
          .catch((err: Error) => !disposed && setPhase({ kind: 'error', message: err.message }));
        return;
      }
      if (toolRef.current === 'select') {
        // The block clicked is a corner: the first, or with Shift the second.
        const shift = e.shiftKey;
        pickAtClick(e)
          .then((hit) => {
            if (disposed || !hit) return;
            const block = [...hit.block] as [number, number, number];
            setCorners((c) => (shift && c ? { a: c.a, b: block } : { a: block, b: null }));
          })
          .catch((err: Error) => !disposed && setPhase({ kind: 'error', message: err.message }));
        return;
      }
      // Chromium refuses a lock right after one was let go; the hint stays and a later click works.
      if (document.pointerLockElement !== element) element.requestPointerLock().catch(() => {});
    };
    const onDown = (e: MouseEvent) => {
      // Focus for the movement keys, without the keyboard focus ring a click does not call for.
      element.focus({ focusVisible: false } as FocusOptions);
      if (e.button === 2) dragLook = true;
      // The middle button picks; it must not start scrolling.
      if (e.button === 1) e.preventDefault();
    };
    // A middle click picks the block under the cursor, as in the game.
    const onAux = (e: MouseEvent) => {
      if (e.button !== 1) return;
      pickAtClick(e)
        .then((hit) => !disposed && hit && pickRef.current(hit.state))
        .catch((err: Error) => !disposed && setPhase({ kind: 'error', message: err.message }));
    };
    const onUp = (e: MouseEvent) => {
      if (e.button === 2) dragLook = false;
    };
    const onMenu = (e: MouseEvent) => e.preventDefault();
    const onBlur = () => {
      dragLook = false;
      if (document.pointerLockElement !== element) keys.clear();
    };
    window.addEventListener('keydown', keyDown);
    window.addEventListener('keyup', keyUp);
    window.addEventListener('mousemove', onMouse);
    element.addEventListener('wheel', onWheel, { passive: false });
    element.addEventListener('click', onClick);
    element.addEventListener('mousedown', onDown);
    window.addEventListener('mouseup', onUp);
    element.addEventListener('contextmenu', onMenu);
    element.addEventListener('auxclick', onAux);
    element.addEventListener('blur', onBlur);
    element.addEventListener('mouseleave', onLeave);
    document.addEventListener('pointerlockchange', onLock);

    start().catch((e: Error) => !disposed && setPhase({ kind: 'error', message: e.message }));
    return () => {
      disposed = true;
      cancelAnimationFrame(frame);
      stopProgress();
      window.removeEventListener('keydown', keyDown);
      window.removeEventListener('keyup', keyUp);
      window.removeEventListener('mousemove', onMouse);
      element.removeEventListener('wheel', onWheel);
      element.removeEventListener('click', onClick);
      element.removeEventListener('mousedown', onDown);
      window.removeEventListener('mouseup', onUp);
      element.removeEventListener('contextmenu', onMenu);
      element.removeEventListener('auxclick', onAux);
      if (iconUrl) URL.revokeObjectURL(iconUrl);
      setPalette(null);
      element.removeEventListener('blur', onBlur);
      element.removeEventListener('mouseleave', onLeave);
      control.current = null;
      document.removeEventListener('pointerlockchange', onLock);
      if (document.pointerLockElement === element) document.exitPointerLock();
      renderer?.destroy();
      void api.viewer.close();
    };
  }, [folder, dimension]);

  const viewing = phase.kind === 'ready' ? phase.info : null;
  return (
    <div className="world-view">
      <div className="world-view-toolbar">
        <button className="button quiet" onClick={onClose}>
          <Icon name="arrowLeft" />
          Library
        </button>
        <span className="world-view-name" title={name}>
          {name}
        </span>
        <div className="segmented" role="radiogroup" aria-label="Dimension">
          {DIMENSIONS.map((d) => {
            // aria-disabled rather than disabled, so the tooltip still shows.
            const empty = d.chunks(world) === 0;
            return (
              <button
                key={d.id}
                role="radio"
                aria-checked={dimension === d.id}
                aria-disabled={empty}
                className={dimension === d.id ? 'active' : ''}
                title={empty ? `${name} has no chunks in the ${d.label} yet` : `${formatCount(d.chunks(world))} chunks`}
                onClick={() => !empty && setDimension(d.id)}
              >
                {d.label}
              </button>
            );
          })}
        </div>
        <label className="world-view-distance">
          View distance
          <select className="select" value={distance} onChange={(e) => setDistance(Number(e.target.value))}>
            {VIEW_DISTANCES.map((d) => (
              <option key={d} value={d}>
                {d} chunks
              </option>
            ))}
          </select>
        </label>
        <div className="world-view-edit-state">
          <span className={`badge${staged > 0 ? ' warning' : ''}`}>{staged === 0 ? 'No unsaved changes' : `${staged} unsaved ${staged === 1 ? 'change' : 'changes'}`}</span>
          <button className="button" disabled={!editorReady || busy || history.length === 0} onClick={() => setConfirmDiscard(true)}>
            <Icon name="trash" />
            Discard
          </button>
          <button className="button primary" disabled={!editorReady || busy || staged === 0} onClick={() => void doSave()} title="Ctrl+S">
            <Icon name="save" />
            Save
          </button>
        </div>
      </div>
      <div className="world-view-tools" role="toolbar" aria-label="Editing tools">
        <ToolButton icon="undo" label="Undo" keys="Ctrl+Z" disabled={!ready || staged === 0} onClick={doUndo} />
        <ToolButton icon="redo" label="Redo" keys="Ctrl+Y" disabled={!ready || history.length === staged} onClick={doRedo} />
        <span className="world-view-tools-sep" />
        <ToolButton icon="look" label="Look" keys="L" pressed={tool === 'look'} onClick={() => setTool('look')} />
        <ToolButton icon="box" label="Box select" keys="B" pressed={tool === 'select'} onClick={() => setTool('select')} />
        <span className="world-view-tools-sep" />
        <ToolButton icon="fill" label="Fill" keys="Shift+F" pressed={mode === 'fill'} onClick={() => setMode('fill')} />
        <ToolButton icon="replace" label="Replace" keys="R" pressed={mode === 'replace'} onClick={() => setMode('replace')} />
        <span className="world-view-tools-sep" />
        <ToolButton icon="copy" label="Copy" keys="Ctrl+C" disabled={!canCopy} onClick={() => void doCopy(false)} />
        <ToolButton icon="cut" label="Cut" keys="Ctrl+X" disabled={!canCopy} onClick={() => void doCopy(true)} />
        <ToolButton icon="paste" label="Paste" keys="Ctrl+V" pressed={mode === 'paste'} disabled={!clipboard} onClick={startPaste} />
      </div>
      <div className="world-view-work">
      <div className="world-view-main">
      <div className="world-view-stage">
        <canvas ref={canvas} className="world-view-canvas" data-ghost={ghostState} tabIndex={0} aria-label={`3D view of ${name}`} />
        {phase.kind === 'loading' && (
          <div className="world-view-overlay" role="status">
            <strong>{phase.message}</strong>
            {phase.progress && (
              <>
                <div className="check-bar" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round((100 * phase.progress.received) / Math.max(1, phase.progress.total))}>
                  <span style={{ width: `${(100 * phase.progress.received) / Math.max(1, phase.progress.total)}%` }} />
                </div>
                <span>
                  {formatBytes(phase.progress.received)} of {formatBytes(phase.progress.total)}, from Mojang, once
                </span>
              </>
            )}
          </div>
        )}
        {phase.kind === 'empty' && (
          <div className="world-view-overlay" role="status">
            <strong>{name} has no chunks yet.</strong>
            <span>The game creates them when a player first enters the world.</span>
          </div>
        )}
        {phase.kind === 'error' && (
          <div className="world-view-overlay error" role="alert">
            <strong>The world can't be shown.</strong>
            <span className="selectable">{phase.message}</span>
          </div>
        )}
        {viewing && locked && <div className="world-view-crosshair" aria-hidden="true" />}
        {viewing && !locked && tool === 'look' && (
          <div className="world-view-hint">Click to look around. W A S D to move, Space or E and Shift or Q to rise and sink, Ctrl to hurry, scroll to change speed, Esc to let go.</div>
        )}
        {viewing && tool === 'select' && mode === 'paste' && (
          <div className="world-view-hint">
            Click a block to paste onto it; [ and ] turn the paste. Hold the right mouse button to look around; W A S D to move, E and Q to rise and sink.
          </div>
        )}
        {viewing && tool === 'select' && mode !== 'paste' && (
          <div className="world-view-hint">
            Click a block for the first corner, Shift+click for the second; middle-click picks a block. Hold the right mouse button to look around; W A S D to move, E and Q to rise and sink.
          </div>
        )}
      </div>
      <ActivityPanel history={history} jobs={jobs} notice={notice} onCancel={doCancel} />
      </div>
      <EditPanel
        mode={mode}
        onMode={setMode}
        corners={corners}
        onCorners={setCorners}
        rows={rows}
        onRows={setRows}
        mask={mask}
        onMask={setMask}
        busy={busy || !editorReady}
        problem={problem}
        clipboard={clipboard}
        pasteAt={pasteAt}
        onPasteAt={setPasteAt}
        quarters={quarters}
        onTurn={turn}
        mirror={mirror}
        onMirror={setMirror}
        includeAir={includeAir}
        onIncludeAir={setIncludeAir}
        showGhost={showGhost}
        onShowGhost={setShowGhost}
        ghostState={ghostState}
        onPasteMode={startPaste}
        job={runningJob}
        onCancel={doCancel}
        preview={preview}
        error={editError}
        note={editNote}
        onPreview={doPreview}
        onApply={doApply}
        activeRow={Math.min(activeRow, rows.length - 1)}
        onActiveRow={setActiveRow}
        palette={palette}
        recent={recent}
        onPick={pickBlock}
      />
      </div>
      <footer className="world-view-status">
        {stats ? (
          <>
            <span className="mono">
              {stats.camera.x.toFixed(1)} {stats.camera.y.toFixed(1)} {stats.camera.z.toFixed(1)}
            </span>
            <span className="mono">
              chunk {Math.floor(stats.camera.x / 16)} {Math.floor(stats.camera.z / 16)}
            </span>
            {hover && (
              <span className="world-view-hover" title={hover.state}>
                <span className="mono">{hover.state}</span> at <span className="mono">{hover.block.join(' ')}</span>, {hover.face} side
              </span>
            )}
            <span>
              {formatCount(stats.visible)} of {formatCount(stats.columns)} columns drawn
            </span>
            {stats.pending > 0 && <span className="world-view-loading">{formatCount(stats.pending)} chunks to load</span>}
            <span>{formatCount(stats.faces + stats.quads)} faces</span>
            <span>{formatBytes(stats.bytes)} on the GPU</span>
            <span>{Math.round(stats.fps)} fps</span>
            <span>{Math.round(stats.speed)} blocks/s</span>
          </>
        ) : (
          <span>{viewing ? `${formatCount(viewing.chunks)} chunks` : ''}</span>
        )}
        <span className="statusbar-spacer" />
        {viewing && <span>Drawn with the {viewing.assets.join(' and ')} game files</span>}
      </footer>
      {confirmDiscard && (
        <ConfirmDialog title="Discard the staged changes?" confirm="Discard" danger onConfirm={() => void doDiscard()} onCancel={() => setConfirmDiscard(false)}>
          {staged === 0
            ? 'Only undone operations are left; they will be dropped.'
            : `${staged} ${staged === 1 ? 'operation' : 'operations'} will be dropped. The world on disk has never had them, so it stays as it is.`}
        </ConfirmDialog>
      )}
    </div>
  );
}

function ToolButton(props: { icon: IconName; label: string; keys: string; pressed?: boolean; disabled?: boolean; onClick(): void }) {
  return (
    <button
      className={`tool-button${props.pressed ? ' pressed' : ''}`}
      aria-pressed={props.pressed}
      aria-label={props.label}
      title={`${props.label}  ${props.keys}`}
      disabled={props.disabled}
      onClick={props.onClick}
    >
      <Icon name={props.icon} />
      <span>{props.label}</span>
    </button>
  );
}
