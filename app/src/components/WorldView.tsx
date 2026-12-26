import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { api } from '../api';
import { boxSize, columnsToRedraw, maskLabel, absentText, maskList, operation, patternProblem, removedText, type Box, type Corners, type Mode, type PatternRow, type Vec3 } from '../lib/edit';
import { pasteAtClick, pasteBox, pasteOperation, pasteProblem, turnedAt, type MirrorChoice, type Quarters } from '../lib/paste';
import { addPoint, DEFAULT_BRUSH, extinguishStroke, featureAt, floodAt, heightmapStamp, linesRelative, nextRadius, paintOperation, smoothStroke, stampCorner, StrokeCover, strokeLines, surfaceLines, strokeRegion, selectionTerrainOperation, terrainStroke, TERRAIN_ACTIONS, treeAt, tipAt, tipLines, tipName, type BrushAction, type BrushSettings, type HeightmapPicture } from '../lib/brush';
import { boxHint, convexAdd, DEFAULT_HOLE, growingBox, HULL_POINTS, joinedBounds, joinedRegion, lassoAdd, lassoAs, lassoLines, lassoReach, lassoUndo, outlinePoints, PARTS_MAX, selectionBounds, selectionRegion, smoothOperation, stackBox, stackOperation, type BoxForm, type SelectionPart, type Shape, type StackDirection } from '../lib/selection';
import { DIMENSIONS } from '../lib/dimensions';
import {
  boxBy,
  DEFAULT_SHAPE,
  fullHeight,
  wholeChunks,
  lineAdd,
  lineOperation,
  movedBox,
  movedRegion,
  chunksBox,
  deleteChunksOperation,
  pruneOperation,
  hollowOperation,
  moveOperation,
  naturalizeOperation,
  fluidsOperation,
  moveProblem,
  overlayOperation,
  partRegion,
  shapeOperation,
  shapeProblem,
  shapeSpec,
  type AmountAction,
  type AmountSide,
  type BoxPart,
  type ShapeSettings,
} from '../lib/regions';
import { dragAlong, dragWithin, faceLines, keyDirection, rayBox, resize as resizeBox, type Face } from '../lib/handles';
import { formatBytes, formatCount, formatDate } from '../lib/format';
import { FLY_SPEEDS, keptSpeed, stepSpeed } from '../lib/flight';
import { loadHotbar, placeInHotbar, saveHotbar, slotForKey, type Hotbar as HotbarState } from '../lib/hotbar';
import { EYE_HEIGHT } from '../lib/players';
import { cancellable, finishJob, progressText, saveBadge, startJob, withProgress, type Job, type JobKind } from '../lib/jobs';
import { PLACE_DATA_VERSION, type GamePlaceKind, type WorldgenList } from '../shared/api';
import type { BackupInfo, BlockStateView, EditOperation, EnchantmentTableEntry, FeatureKind, ItemTableEntry, MobTableEntry, ObjectEdit, ObjectEntry, ObjectKey, ObjectOperation, ObjectView, RemoveEntitiesOperation, ClipboardFit, ClipboardInfo, ChunkOperation, CopyResult, Dimension, EditResult, EditSummary, FluidChoice, HistoryEntry, MoveKind, PaletteEntry, PaletteTab, PickHit, PlaceInfo, PlayerInfo, RegionSpec, StructurePreview, ViewerInfo, ViewerProgress, ViewStart, WorldInfo, TreeKind } from '../shared/api';
import { drawIcons, type IconSheet } from '../view/icons';
import { forward, rayThrough } from '../view/math';
import { drawnBounds } from '../view/picture';
import { OUTLINE_PAD, parseBatch, WorldRenderer, type BoxKind, type Camera, type FrameStats } from '../view/renderer';
import { ConfirmDialog } from './ConfirmDialog';
import { DropOverlay, useFileDrop } from './FileDrop';
import { PICTURE_BACKGROUND, PICTURE_HEIGHT, PICTURE_WIDTH, StructureLibrary } from './StructureLibrary';
import { EditPanel, editProblem } from './EditPanel';
import { ActivityPanel, type ActivityTab } from './ActivityPanel';
import { PlacesPanel, type PlaceRow } from './PlacesPanel';
import { FindPanel, type FindState } from './FindPanel';
import { CountPanel, type CountState } from './CountPanel';
import { byBlock as countByBlock } from '../lib/count';
import { DEFAULT_REMOVE, ObjectPanel, type RemoveChoice } from './ObjectPanel';
import { ObjectsTab } from './ObjectsTab';
import { boxLines, editName, entityAt, keyText, nearOf, objectBox, sameKey, stateWith, withEdit } from '../lib/objects';
import { biomeCell, biomeColor, biomeLabel, biomeOperation, biomeProblem, CELL_WORDS, NO_PINS, pinsFor, togglePin, type Pins } from '../lib/biomes';
import { addBookmark, gridLines, loadBookmarks, regionFile, playerPlace, removeBookmark, renameBookmark, saveBookmarks, spawnPlace, standingAt, type Bookmark, type Place } from '../lib/places';
import { Hotbar } from './Hotbar';
import { useScripts } from './useScripts';
import { Choice } from './Choice';
import { Splitter, usePanelSize } from './Splitter';
import { useContextMenu } from './ContextMenu';
import { ShortcutsDialog } from './ShortcutsDialog';
import { VIEW_SHORTCUTS } from '../lib/shortcuts';
import { isTyping, usesArrows } from '../lib/keys';
import { WorldDataPage, type Marks, type PlaceRequest } from './WorldDataPage';
import { ChunkDataPage } from './ChunkDataPage';
import { lookoutFor, markerLines, ofOldForm, playerLabel, onlyAroundSpawn, petOwnerKey, readsOnly, seedVersions, spawnOf } from '../lib/worldData';
import { Icon, type IconName } from './Icon';
import { useMaskCheck } from './useMaskCheck';
import { DEFAULT_FORMULA, deformOperation, formulaRegion, generateOperation, revolveLines, revolveOperation, type FormulaSettings } from '../lib/formula';
import './WorldView.css';

const VIEW_DISTANCES = [8, 12, 16, 24, 32];
const BATCH = 48;
const IN_FLIGHT = 2;
const FOV = (70 * Math.PI) / 180;
/** The selection box's colour: the accent, as RGBA from 0 to 1. */
const SELECTION_COLOR = [0x7f / 255, 0xcf / 255, 0x68 / 255, 1];
/** The lines a click with the lasso would add: the selection's green, fainter. */
const REACH_COLOR = [0x7f / 255, 0xcf / 255, 0x68 / 255, 0.7];
/** The face of the selection under the pointer, ready to drag. */
const HANDLE_COLOR = [1, 1, 1, 0.9];
const FLY_SPEED_KEY = 'cubit.flySpeed';
/** How long a word over the view stays: a figure such as the flying speed, and a sentence to read. */
const SPEED_NOTICE_MS = 1600;
const VIEW_NOTICE_MS = 3200;
/** What a key that needs a selection says when there is none, and how to make one. */
const SELECT_FIRST = 'select blocks first with Box select (B), the Lasso (O) or the Magic wand (M).';
/** Ctrl held flies this many times as fast, as sprinting does in the game. */
const SPRINT = 2;
/** How quickly flight reaches its speed, and how quickly it glides to a stop (per second). */
const ACCELERATE = 10;
const GLIDE = 5;
/** How far ahead a paste goes where the view looks at nothing near. */
const PASTE_AHEAD = 24;
/** Keys that fly; the rest of the keyboard is left to the shortcuts. */
/**
 * How soon after Shift a key makes Shift a shortcut's (Shift+F) rather than sinking: about the time a
 * hand takes from Shift to the letter. Shift held longer was sinking on purpose and keeps its height.
 */
const SHORTCUT_MS = 500;
const FLY_KEYS = new Set(['KeyW', 'KeyA', 'KeyS', 'KeyD', 'Space', 'ShiftLeft', 'ShiftRight', 'ControlLeft', 'ControlRight']);
/** Where a paste lands: amber, apart from the selection's green. */
const PASTE_COLOR = [0xf2 / 255, 0xb8 / 255, 0x4b / 255, 1];
/** The brush's tip under the cursor, and the stroke drawn so far. */
const TIP_COLOR = [0.92, 0.94, 0.96, 0.9];
const STROKE_COLOR = [0x7f / 255, 0xcf / 255, 0x68 / 255, 1];
/** Past this many blocks a stroke's outline would cost more than it shows: its path is drawn instead. */
const STROKE_OUTLINE_MAX = 60_000;
/** The ruler's line: cool blue, apart from the selection and the paste. */
const MEASURE_COLOR = [0x6c / 255, 0xb8 / 255, 0xf0 / 255, 1];
/** The chunk grid as the game's chunk borders show it: chunk corners red, sections blue; region file borders yellow. */
const GRID_COLOR = [0.93, 0.36, 0.3, 0.75];
const GRID_SECTION_COLOR = [0.38, 0.58, 0.96, 0.6];
const GRID_REGION_COLOR = [0.98, 0.82, 0.26, 0.95];
/** The world spawn, marked while World data is in use: apart from every tool's colour. */
const MARKER_COLOR = [0.96, 0.44, 0.86, 1];
/** Each player, marked while World data is in use. */
const PLAYER_MARKER_COLOR = [0.36, 0.86, 0.94, 1];
/** Where the players come back after dying: the game's respawn anchor glow. */
const RESPAWN_MARKER_COLOR = [0.98, 0.78, 0.3, 1];
/** Blocks a search found: green, apart from the spawn's pink, the players' cyan and the respawn points' amber. */
const FOUND_MARKER_COLOR = [0.55, 0.92, 0.36, 1];
/** Entities while Inspect is chosen: a pale outline of each one's box; the one picked in amber. */
const OBJECT_COLOR = [0.86, 0.9, 0.84, 1];
const PICKED_OBJECT_COLOR = [1, 0.78, 0.3, 1];
/** The chunk Chunk data shows, outlined after Show in view: violet, apart from every other mark. */
const CHUNK_MARK_COLOR = [0.68, 0.58, 1, 1];
/** How far around the camera's chunk entities are outlined, in chunks. */
const OBJECT_RADIUS = 3;
/** How many of a search's blocks, the nearest, the view marks: each is a few lines, and more would crowd the view. */
const FOUND_MARKED = 300;
/** How many chunks around the camera's the grid shows. */
const GRID_RADIUS = 2;
/** How wide the map can show the land, in blocks. */
const MAP_SPANS = [64, 128, 256, 512, 1024];
/** Under the Nether's bedrock roof, which hides everything from above. */
const NETHER_MAP_CUT = 120;
/** How often the open map is drawn again, in milliseconds. */
const MAP_INTERVAL = 250;

/** What a click in the view does. */
export type Tool = 'look' | 'select' | 'lasso' | 'wand' | 'inspect' | 'pencil' | 'brush' | 'ruler' | 'shape' | 'line';
const PAINTING = (t: Tool) => t === 'pencil' || t === 'brush';
const askShape = (text: string) => api.editor.expressionProblem(text, true);
/** Tools that place what the inspector describes where blocks are clicked. */
const PLACING = (t: Tool) => t === 'shape' || t === 'line';
/** The tools the inspector shows instead of the operation on the selection. */
const OWN_PANEL = (t: Tool) => PAINTING(t) || PLACING(t) || t === 'ruler' || t === 'inspect';

const RECENT_KEY = 'cubit.recentBlocks';
const RECENT_MAX = 8;
/** The pattern's block when a world opens. */
const FIRST_BLOCK = 'stone';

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
  /** Shows line segments of this kind (pairs of points in block coordinates), or none. */
  setLines(kind: BoxKind, lines: readonly Vec3[] | null, color: readonly number[]): void;
  /** Shows a paste preview's meshes at a corner, or none. */
  setGhost(bytes: Uint8Array | null, at: Vec3): void;
  moveGhost(at: Vec3): void;
  /** Draws columns again, given as x, z, where they are loaded. */
  redraw(columns: [number, number][]): void;
  redrawAll(): void;
  /** Puts the camera at a place in this dimension, looking `yaw` and `pitch` when given, and stops it. */
  goTo(position: Vec3, yaw?: number, pitch?: number): void;
  /** Leaves out blocks above height `y`; null draws them all. */
  setCut(y: number | null): void;
  /** Where the camera is now, as the loop moves it. */
  camera(): Camera;
  /** Draws a meshed structure file as a picture for the schematic library; null when it cannot. */
  drawStructure(preview: StructurePreview): Promise<Blob | null>;
}

/**
 * A box in the view that the mouse and the arrow keys move: dragged by a
 * face, or a block at a time. A selection's faces also resize it.
 */
interface Held {
  what: 'selection' | 'paste' | 'move' | 'shape' | 'point' | 'object';
  box: Box;
  /** Puts it `by` blocks from where it is as this was made: a drag keeps the one it began with. */
  move(by: Vec3): void;
  resize?(box: Box): void;
}

/** A place asked for with a click in the view, whatever tool is in hand. */
interface Pointing {
  ask: string;
  /** What is marked under the cursor: the block to stand in, or the block itself. */
  marks: 'above' | 'block';
  done(block: Vec3): void;
  cancelled?(): void;
}

const plus = (a: Vec3, b: Vec3): Vec3 => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];

type Phase =
  | { kind: 'loading'; message: string; progress?: ViewerProgress }
  | { kind: 'ready'; info: ViewerInfo }
  | { kind: 'error'; message: string }
  | { kind: 'empty' };

interface Props {
  folder: string;
  world: WorldInfo;
  /** Where to start instead of the spawn, such as where a player stood. */
  start?: ViewStart | undefined;
  onClose(): void;
}

/**
 * A world in 3D with the editor around it: fly through it, select a box,
 * fill or replace its blocks. Edits are staged, with undo and redo, until
 * they are saved.
 */
export function WorldView({ folder, world, start: startAt, onClose }: Props) {
  const name = world.name;
  const canvas = useRef<HTMLCanvasElement>(null);
  // The asked-for dimension, else the first with chunks; a world without any shows its empty state.
  const [dimension, setDimension] = useState<Dimension | null>(() =>
    startAt && (DIMENSIONS.find((d) => d.id === startAt.dimension)?.chunks(world) ?? 0) > 0
      ? startAt.dimension
      : (DIMENSIONS.find((d) => d.chunks(world) > 0)?.id ?? null),
  );
  /** The asked-for start, used by the first opening of its dimension only. */
  const pendingStart = useRef(startAt ?? null);
  const [distance, setDistance] = useState(16);
  /** Flying speed in blocks a second, kept between sessions; the view's loop reads the ref. */
  const [flySpeed, setFlySpeedState] = useState<number>(() => keptSpeed(localStorage.getItem(FLY_SPEED_KEY)));
  const flySpeedRef = useRef(flySpeed);
  /**
   * A word over the view for a moment: the speed the wheel set, or why a key did nothing, so no key
   * is ever silent. A sentence stays longer than a figure, to be read.
   */
  const [viewNotice, setViewNotice] = useState<{ text: string; ms: number; at: number } | null>(null);
  const sayOverView = useCallback((text: string, ms = VIEW_NOTICE_MS) => setViewNotice({ text, ms, at: Date.now() }), []);
  const setFlySpeed = useCallback(
    (speed: number, fromWheel = false) => {
      flySpeedRef.current = speed;
      setFlySpeedState(speed);
      localStorage.setItem(FLY_SPEED_KEY, String(speed));
      if (fromWheel) sayOverView(`Flying speed ${speed} blocks/s`, SPEED_NOTICE_MS);
    },
    [sayOverView],
  );
  const setFlySpeedRef = useRef(setFlySpeed);
  useEffect(() => {
    if (!viewNotice) return;
    const timer = setTimeout(() => setViewNotice(null), viewNotice.ms);
    return () => clearTimeout(timer);
  }, [viewNotice]);
  const distanceRef = useRef(distance);
  const [phase, setPhase] = useState<Phase>({ kind: 'loading', message: 'Opening the world...' });
  const [stats, setStats] = useState<FrameStats & { fps: number; camera: Camera; speed: number; pending: number } | null>(null);
  const [locked, setLocked] = useState(false);
  const [hover, setHover] = useState<PickHit | null>(null);

  // Editing.
  const [tool, setTool] = useState<Tool>('look');
  const [mode, setMode] = useState<Mode>('fill');
  const [corners, setCorners] = useState<Corners | null>(null);
  const [rows, setRows] = useState<PatternRow[]>([{ block: FIRST_BLOCK, weight: '1' }]);
  const [mask, setMask] = useState('');
  const [history, setHistory] = useState<HistoryEntry[]>([]);
  const [editorReady, setEditorReady] = useState(false);
  /** The selection the editor was last told of, for the masks that name it. */
  const [selectionSent, setSelectionSent] = useState('');
  const [clipboard, setClipboard] = useState<ClipboardInfo | null>(null);
  const masks = useMaskCheck(editorReady, undefined, `${selectionSent !== ''} ${clipboard !== null}`);
  const expressions = useMaskCheck(editorReady, api.editor.expressionProblem);
  /** Those of shapes, which know the numbers of the block they set. */
  const shapeExpressions = useMaskCheck(editorReady, askShape);
  /** The global mask as typed, and as the editor last took it. */
  const [globalMask, setGlobalMask] = useState('');
  const [globalSent, setGlobalSent] = useState('');
  /** The global mask last sent to the editor; its answers come in the order they were sent. */
  const globalAsked = useRef('');
  const [jobs, setJobs] = useState<Job[]>([]);
  const nextJob = useRef(1);
  /** Set while a job runs, before React has drawn it. */
  const jobRunning = useRef(false);
  const [preview, setPreview] = useState<EditSummary | null>(null);
  const [editError, setEditError] = useState<string | null>(null);
  const [editNote, setEditNote] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ text: string; error: boolean } | null>(null);
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  /** The schematic library dialog. */
  const [libraryOpen, setLibraryOpen] = useState(false);
  const closeLibrary = useCallback(() => setLibraryOpen(false), []);
  /** World data: the world's settings and game rules, over the view, which stays loaded. */
  const [dataOpen, setDataOpen] = useState(false);
  /** Mounted from its first opening, so its changes survive a look at the view. */
  const [dataMounted, setDataMounted] = useState(false);
  const [dataPending, setDataPending] = useState(0);
  const [confirmLeave, setConfirmLeave] = useState(false);
  /** A place given to World data from the view, for it to set. */
  const [placeRequest, setPlaceRequest] = useState<PlaceRequest | null>(null);
  const openData = () => {
    setDataMounted(true);
    setDataOpen(true);
  };
  /** Leaves World data to look at a place, its marks showing. */
  const lookFromData = (place: Place) => {
    setDataOpen(false);
    setDataLook(true);
    goToPlace(place);
  };
  /** The world spawn as World data last read it; the library's until then. */
  const [spawnRead, setSpawnRead] = useState<Vec3 | null>(null);
  /** The spawn and the players as World data has them, with its changes waiting. */
  const [marks, setMarks] = useState<Marks | null>(null);
  /** True after "Show in view" on World data, until its Back: the view is looked at from the page, so its marks show. */
  const [dataLook, setDataLook] = useState(false);
  /** Chunk data: one chunk's stored data, over the view like World data, mounted from its first opening. */
  const [chunkOpen, setChunkOpen] = useState(false);
  const [chunkMounted, setChunkMounted] = useState(false);
  const [chunkPending, setChunkPending] = useState(0);
  /** Counts the openings, so each shows the chunk it opens on. */
  const [chunkOpened, setChunkOpened] = useState(0);
  /** The chunk an opening shows: the one looked at from the page, else the camera's. */
  const [chunkStart, setChunkStart] = useState<readonly [number, number] | null>(null);
  /** The chunk outlined after Show in view on Chunk data, until the page is opened again or left. */
  const [chunkLook, setChunkLook] = useState<{ x: number; z: number; bottom: number; top: number } | null>(null);
  // A structure file dropped on the window is opened to paste, as from the library.
  const dragging = useFileDrop(editorReady && !libraryOpen && !dataOpen && !chunkOpen && !confirmDiscard, (paths) => void doOpenStructure(paths[0], true));
  const [palette, setPalette] = useState<{ entries: PaletteEntry[]; tabs: PaletteTab[]; sheet: IconSheet | null; version: string | null } | null>(null);
  const [activeRow, setActiveRow] = useState(0);
  const [recent, setRecent] = useState<string[]>(loadRecent);
  // A first hotbar holds the blocks used last, or the pattern's first block.
  const [hotbar, setHotbar] = useState<HotbarState>(() => {
    const recentBlocks = loadRecent();
    return loadHotbar(recentBlocks.length > 0 ? recentBlocks : [FIRST_BLOCK]);
  });
  // Selections other than a box: a lasso, or what the magic wand selected.
  const [shape, setShape] = useState<Shape | null>(null);
  /** What a box selection holds of its box, and what the lasso's corners make. */
  const [form, setForm] = useState<BoxForm>('box');
  const [lassoMakes, setLassoMakes] = useState<'lasso' | 'convex'>('lasso');
  /** Selections kept beside the current one: an operation works on all of them. */
  const [parts, setParts] = useState<SelectionPart[]>([]);
  const [wandExact, setWandExact] = useState(false);
  /** Whether the wand takes the blocks joined to one, or the air of a hole, and how far that goes. */
  const [wandTakes, setWandTakes] = useState<'joined' | 'hole'>('joined');
  const [hole, setHole] = useState(DEFAULT_HOLE);
  // Painting, smoothing, stacking, measuring.
  const [brush, setBrush] = useState<BrushSettings>(DEFAULT_BRUSH);
  /** The heightmap brush's picture, chosen in the panel. */
  /** The kinds of tree this world's version has, for the forest. */
  const [treeKinds, setTreeKinds] = useState<TreeKind[]>([]);
  const [featureKinds, setFeatureKinds] = useState<FeatureKind[]>([]);
  const [heightmapPicture, setHeightmapPicture] = useState<HeightmapPicture | null>(null);
  const [ground, setGround] = useState('');
  const [smoothPasses, setSmoothPasses] = useState(2);
  const [hollowThickness, setHollowThickness] = useState(1);
  const [deleteOutside, setDeleteOutside] = useState(false);
  const [pruneMinutes, setPruneMinutes] = useState(0);
  const [backups, setBackups] = useState<BackupInfo[] | null>(null);
  const [restoreBackup, setRestoreBackup] = useState<string | null>(null);
  const [restoreNotes, setRestoreNotes] = useState<string[]>([]);
  const scripts = useScripts(mode === 'script');
  const [restoreFrom, setRestoreFrom] = useState<'backup' | 'seed'>('backup');
  /** Whose server makes the land from the seed: the world's own version, or for one from before 1.13 an earlier one. */
  const seedChoices = useMemo(() => seedVersions(world), [world]);
  const [seedChosen, setSeedVersion] = useState<string | null>(null);
  const seedVersion = seedChosen && seedChoices.includes(seedChosen) ? seedChosen : (seedChoices[0] ?? null);
  /** When the user agreed to the Minecraft EULA, which running the game's server asks; undefined until read. */
  const [eulaAccepted, setEulaAccepted] = useState<string | null | undefined>(undefined);
  const [placeKind, setPlaceKind] = useState<GamePlaceKind>('feature');
  const [placeId, setPlaceId] = useState('');
  /** The version's features, structures and templates, read when Game feature is first chosen. */
  const [worldgen, setWorldgen] = useState<WorldgenList | null>(null);
  const [terrainAction, setTerrainAction] = useState<BrushAction>('erode');
  // Inspect: the objects listed, those outlined around the camera, the one picked and the changes waiting for it.
  const [objects, setObjects] = useState<ObjectEntry[] | null>(null);
  const [objectsWhere, setObjectsWhere] = useState('');
  const [nearby, setNearby] = useState<ObjectEntry[]>([]);
  const nearbyRef = useRef(nearby);
  nearbyRef.current = nearby;
  const [picked, setPicked] = useState<{ key: ObjectKey; position: [number, number, number] } | null>(null);
  const [pickedView, setPickedView] = useState<ObjectView | null>(null);
  const [pickLoading, setPickLoading] = useState(false);
  const [draft, setDraft] = useState<ObjectEdit[]>([]);
  const [objectNote, setObjectNote] = useState<string | null>(null);
  const [removeChoice, setRemoveChoice] = useState<RemoveChoice>(DEFAULT_REMOVE);
  const [removalCounts, setRemovalCounts] = useState<{ id: string; count: number }[] | null>(null);
  const [objectItems, setObjectItems] = useState<ItemTableEntry[] | null>(null);
  const [objectEnchantments, setObjectEnchantments] = useState<EnchantmentTableEntry[] | null>(null);
  const [objectMobs, setObjectMobs] = useState<MobTableEntry[] | null>(null);
  const [itemSheet, setItemSheet] = useState<{ sheet: IconSheet; ids: Set<string> } | null>(null);
  const [allItemIcons, setAllItemIcons] = useState(false);
  /** Read the backups again: a save takes one. */
  const [backupsAsk, setBackupsAsk] = useState(0);
  const [hollowInside, setHollowInside] = useState('');
  const [stackCount, setStackCount] = useState(1);
  const [stackDirection, setStackDirection] = useState<StackDirection>('up');
  const [stackAir, setStackAir] = useState(true);
  const [measure, setMeasure] = useState<Corners | null>(null);
  // Navigation: the Places tab, bookmarks, the chunk grid, the map and the cut.
  const [activityTab, setActivityTab] = useState<ActivityTab>('history');
  const [bookmarks, setBookmarks] = useState<Bookmark[]>(() => loadBookmarks(localStorage, folder));
  const [players, setPlayers] = useState<PlayerInfo[]>([]);
  const [hereInfo, setHereInfo] = useState<PlaceInfo | null>(null);
  const [chunkGrid, setChunkGrid] = useState(false);
  const [gridRange, setGridRange] = useState<[number, number]>([-64, 320]);
  const [mapOpen, setMapOpen] = useState(false);
  /** The list of every shortcut, F1. */
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  /** The inspector's width and the activity panel's height, as the user drags them; kept between sessions. */
  const inspectorSize = usePanelSize('inspector', 300, 260, 640);
  const activitySize = usePanelSize('activity', 200, 96, 640);
  const [mapSpan, setMapSpan] = useState(256);
  const [cut, setCut] = useState<{ on: boolean; y: number }>({ on: false, y: 64 });
  // Biomes: the one set, those it only replaces, the version's list, and the map's layer.
  const [biome, setBiome] = useState('minecraft:plains');
  const [biomeOnly, setBiomeOnly] = useState('');
  const [biomes, setBiomes] = useState<string[]>([]);
  const [mapLayer, setMapLayer] = useState<'terrain' | 'biomes'>('terrain');
  const biomeCanvas = useRef<HTMLCanvasElement | null>(null);
  /** The biome map last read: its cells drawn once, where they lie, and what it counts. */
  const biomeImage = useRef<{ image: HTMLCanvasElement; x0: number; z0: number; step: number; w: number; h: number } | null>(null);
  const [biomeLegend, setBiomeLegend] = useState<{ biome: string; share: number }[]>([]);
  /** The biomes drawn in colour (three at most); the rest are Other's grey. */
  const [pins, setPins] = useState<Pins>(NO_PINS);
  /** The biome map as read: each cell's biome, and where the cells lie. */
  const [biomeData, setBiomeData] = useState<{ palette: string[]; cells: Uint16Array; x0: number; z0: number; step: number; w: number; h: number } | null>(null);
  /** What the pointer is over on the map: the column, and its biome on the biome layer. */
  const [mapHover, setMapHover] = useState<{ x: number; z: number; left: number; top: number; biome: string | null } | null>(null);
  /** Where the biome map was read around, so the frame loop can ask for it again once the camera has moved on. */
  const biomeCentre = useRef<{ x: number; z: number } | null>(null);
  const [biomeAsk, setBiomeAsk] = useState(0);
  const goToRef = useRef<HTMLInputElement | null>(null);
  const findRef = useRef<HTMLInputElement | null>(null);
  const [find, setFind] = useState<FindState>({ text: '', scope: 'dimension', result: null });
  const [count, setCount] = useState<CountState>({ source: 'selection', byBlock: true, result: null });
  const mapCanvas = useRef<HTMLCanvasElement | null>(null);
  const mapMarker = useRef<HTMLSpanElement | null>(null);
  /** What the frame loop needs to draw the map: open, how wide, the cut. */
  const mapState = useRef<{ open: boolean; span: number; cut: number | null; biomes: boolean }>({ open: false, span: 256, cut: null, biomes: false });
  // Region operations: the part of a box filled, overlays, moves, shapes and lines.
  const [part, setPart] = useState<BoxPart>('all');
  const [partThickness, setPartThickness] = useState(1);
  const [overlayLayers, setOverlayLayers] = useState(1);
  const [overlayOn, setOverlayOn] = useState('');
  const [moveBy, setMoveBy] = useState<Vec3>([0, 0, 0]);
  const [moveAir, setMoveAir] = useState(true);
  /** The Formula mode's expression; the one a biome is held to; and the axis and copies of Revolve. */
  const [formula, setFormula] = useState<FormulaSettings>(DEFAULT_FORMULA);
  const [biomeFormula, setBiomeFormula] = useState<Pick<FormulaSettings, 'text' | 'origin'>>({ text: '', origin: 'scaled' });
  const [revolveCount, setRevolveCount] = useState(4);
  const [revolveAxis, setRevolveAxis] = useState<[number, number] | null>(null);
  const [fluidAction, setFluidAction] = useState<'drain' | 'settle'>('drain');
  const [fluids, setFluids] = useState<FluidChoice>({ water: true, lava: false, waterlogged: false });
  const [moveLeave, setMoveLeave] = useState('');
  const [moveFollow, setMoveFollow] = useState(true);
  const [shapeSettings, setShapeSettings] = useState<ShapeSettings>(DEFAULT_SHAPE);
  const [shapeAt, setShapeAt] = useState<Vec3 | null>(null);
  const [linePoints, setLinePoints] = useState<Vec3[]>([]);
  const [lineThickness, setLineThickness] = useState(0);
  const [lineCurved, setLineCurved] = useState(false);
  const [lineHollow, setLineHollow] = useState(false);
  // Pasting.
  /** How the clipboard fits this world when it was made in another game version. */
  const [clipboardFit, setClipboardFit] = useState<ClipboardFit | null>(null);
  /** Whom tamed animals pasted from the other edition are given to (petOwnerKey); null for nobody; undefined until the players are known. */
  const [petOwner, setPetOwner] = useState<string | null | undefined>(undefined);
  const [pasteAt, setPasteAt] = useState<Vec3 | null>(null);
  const [quarters, setQuarters] = useState<Quarters>(0);
  const [mirror, setMirror] = useState<MirrorChoice>('none');
  const [includeAir, setIncludeAir] = useState(true);
  const [withBiomes, setWithBiomes] = useState(false);
  const [showGhost, setShowGhost] = useState(true);
  /** The see-through preview: loading, shown, or too large to show. */
  const [ghostState, setGhostState] = useState<'none' | 'loading' | 'shown' | 'too-large'>('none');
  const activeRowRef = useRef(activeRow);
  activeRowRef.current = activeRow;
  const toolRef = useRef(tool);
  const control = useRef<ViewControl | null>(null);
  toolRef.current = tool;
  const brushRef = useRef(brush);
  brushRef.current = brush;
  const staged = history.filter((h) => h.applied).length;
  const runningJob = jobs.find((j) => j.outcome === null) ?? null;
  const busy = runningJob !== null;
  const dimensionRef = useRef(dimension);
  dimensionRef.current = dimension;
  const mapCut = cut.on ? cut.y : dimension === 'nether' ? NETHER_MAP_CUT : null;
  mapState.current = { open: mapOpen, span: mapSpan, cut: mapCut, biomes: mapOpen && mapLayer === 'biomes' };
  /**
   * A Bedrock world is edited as its blocks read as Java's, and saved into its
   * database; its biome list holds only the biomes Bedrock has.
   */
  const bedrock = world.edition === 'bedrock';
  const cellKind = biomeCell(world.dataVersion, dimension ?? 'overworld');
  const seedProblem =
    bedrock
      ? 'Generating from the seed works on Java worlds.'
      : readsOnly(world)
        ? 'Generating from the seed works on worlds of 1.2 and later.'
        : seedVersion && onlyAroundSpawn(seedVersion) && dimension !== 'overworld'
        ? `The server of ${seedVersion} makes land in the overworld only.`
        : !world.version
          ? "This world's version is not known, so Cubit cannot tell which server of the game generates its land."
          : eulaAccepted === undefined
            ? 'Reading whether you agreed to the Minecraft EULA...'
            : eulaAccepted === null
              ? 'Agree to the Minecraft EULA first, in the panel: running the game\'s server asks for it.'
              : null;
  const placeName = placeId.trim().includes(':') ? placeId.trim() : `minecraft:${placeId.trim()}`;
  const placeProblem =
    bedrock
      ? "The game's features and structures are placed in Java worlds."
      : world.dataVersion !== undefined && world.dataVersion < PLACE_DATA_VERSION
        ? `Minecraft ${world.version ?? ''} has no place command: the game's features and structures need a world of 1.19 or later.`
        : !placeId.trim()
          ? `Name the ${placeKind} to place, such as ${placeKind === 'feature' ? 'minecraft:oak' : placeKind === 'structure' ? 'minecraft:village_plains' : 'minecraft:igloo/top'}.`
          : worldgen && worldgen[`${placeKind}s` as const].length > 0 && !worldgen[`${placeKind}s` as const].includes(placeName)
            ? `Minecraft ${world.version ?? ''} has no ${placeKind} ${placeName}.`
            : seedProblem;
  const restoreProblem =
    restoreFrom === 'seed' && !bedrock
      ? seedProblem
      : backups === null
        ? 'Reading the backups...'
        : backups.length === 0
          ? 'This world has no backups to restore from.'
          : !restoreBackup
            ? 'Choose a backup to restore from.'
            : null;
  const biomeTrouble = biomeProblem(biome, biomes, world.dataVersion, biomeOnly);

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
    setHotbar((h) => {
      const next = placeInHotbar(h, block);
      saveHotbar(next);
      return next;
    });
  }, []);
  /** Key 1 to 9 or a click: the slot's block goes into the active pattern row. */
  const selectSlot = (slot: number) => {
    const block = hotbar.slots[slot];
    if (block) pickBlock(block);
    else
      setHotbar((h) => {
        const next = { ...h, selected: slot };
        saveHotbar(next);
        return next;
      });
  };
  const pickRef = useRef(pickBlock);
  pickRef.current = pickBlock;

  // Coordinates belong to a dimension.
  useEffect(() => {
    setCorners(null);
    setShape(null);
    setParts([]);
    setPasteAt(null);
    setMeasure(null);
    setShapeAt(null);
    setLinePoints([]);
  }, [dimension]);
  // The current selection, and with the kept ones the whole an operation works on.
  const currentBounds = selectionBounds(corners, shape);
  const bounds = joinedBounds(parts, currentBounds);
  /** Where Game feature places: the selection's floor in the middle; a template by its lowest north-west corner. */
  const placeAt: [number, number, number] | null = bounds
    ? placeKind === 'template'
      ? [bounds.min[0], bounds.min[1], bounds.min[2]]
      : [Math.floor((bounds.min[0] + bounds.max[0]) / 2), bounds.min[1], Math.floor((bounds.min[2] + bounds.max[2]) / 2)]
    : null;
  /** A finished box selection whose faces can be dragged, with Box select in hand. */
  const handleBox = tool === 'select' && mode !== 'paste' && mode !== 'move' && !shape && corners?.b ? currentBounds : null;
  /** A click asked for in the view, for World data, an axis or a mob. */
  const [pointing, setPointing] = useState<Pointing | null>(null);
  const pointingRef = useRef(pointing);
  pointingRef.current = pointing;
  const heldRef = useRef<Held | null>(null);
  /** The face under the pointer, ready to drag. */
  const [grab, setGrab] = useState<Face | null>(null);
  const yawRef = useRef(0);
  const currentRegion = selectionRegion(corners, shape, form);
  const region = joinedRegion(parts, currentRegion);
  const selectedKey = region ? JSON.stringify(region) : '';
  // Masks may name the selection (#region): the editor is told of it before anything else asks.
  useEffect(() => {
    if (!editorReady) {
      setSelectionSent('');
      return;
    }
    let stale = false;
    api.editor
      .setSelection(region)
      .then(() => !stale && setSelectionSent(selectedKey))
      .catch((e: unknown) => setNotice({ text: (e as Error).message, error: true }));
    return () => {
      stale = true;
    };
    // The key stands for the region.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [editorReady, selectedKey]);
  // The core's outline of the lasso, around exactly the columns it selects;
  // `points` null past the size it outlines. The last one stays drawn until
  // the next arrives.
  const [lassoOutline, setLassoOutline] = useState<{ points: Vec3[] | null } | null>(null);
  useEffect(() => {
    if (shape?.kind !== 'lasso') {
      setLassoOutline(null);
      return;
    }
    let stale = false;
    api.editor
      .lassoOutline(shape.points, shape.minY, shape.maxY)
      .then((r) => !stale && setLassoOutline({ points: outlinePoints(r?.outline ?? null, OUTLINE_PAD) }))
      .catch(() => !stale && setLassoOutline({ points: null }));
    return () => {
      stale = true;
    };
  }, [shape]);

  // The core's outline of a convex selection or of what is inscribed in a
  // box, and how many blocks it holds; `points` null past the size it
  // outlines, where its box is drawn alone.
  const formRegion = currentRegion?.kind === 'inscribed' || currentRegion?.kind === 'convex' ? currentRegion : null;
  const formKey = formRegion ? JSON.stringify(formRegion) : '';
  const [formOutline, setFormOutline] = useState<{ key: string; points: Vec3[] | null; blocks: number | null } | null>(null);
  useEffect(() => {
    if (!formRegion) {
      setFormOutline(null);
      return;
    }
    let stale = false;
    const none = { key: formKey, points: null, blocks: null };
    api.editor
      .regionOutline(formRegion)
      .then((r) => !stale && setFormOutline(r ? { key: formKey, points: outlinePoints(r.outline, OUTLINE_PAD), blocks: r.blocks } : none))
      .catch(() => !stale && setFormOutline(none));
    return () => {
      stale = true;
    };
    // The key stands for the region.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [formKey]);
  /** The current selection's own lines; null when its box draws it. */
  const currentLines =
    shape?.kind === 'lasso'
      ? // Until the first outline arrives nothing is drawn, past its size the corners' polygon.
        lassoOutline
        ? (lassoOutline.points ?? lassoLines(shape, OUTLINE_PAD))
        : []
      : shape?.kind === 'wand'
        ? shape.outline
        : formRegion
          ? (formOutline?.points ?? null)
          : null;

  // The camera's block and chunk, as the status bar last showed them (twice a second).
  const hereBlock = stats ? ([Math.floor(stats.camera.x), Math.floor(stats.camera.y), Math.floor(stats.camera.z)] as Vec3) : null;
  const cameraChunk = hereBlock ? ([Math.floor(hereBlock[0] / 16), Math.floor(hereBlock[2] / 16)] as const) : null;
  // What the camera's chunk holds and the column's ground, read again when it moves to another block.
  const hereKey = hereBlock && dimension ? `${dimension} ${hereBlock.join(' ')}` : '';
  useEffect(() => {
    if (!hereBlock || phase.kind !== 'ready') return;
    let stale = false;
    api.viewer
      .placeInfo(hereBlock[0], hereBlock[1], hereBlock[2])
      .then((info) => !stale && setHereInfo(info))
      .catch(() => !stale && setHereInfo(null));
    return () => {
      stale = true;
    };
    // The key stands for the block and dimension.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [hereKey, phase.kind, history.length, staged]);
  // The grid spans the height the world stores in the camera's chunk.
  useEffect(() => {
    if (!chunkGrid || !cameraChunk || !dimension || !editorReady || busy) return;
    api.editor
      .heightRange(dimension, cameraChunk[0] * 16, cameraChunk[1] * 16)
      .then((r) => r && setGridRange((old) => (old[0] === r[0] && old[1] === r[1] ? old : r)))
      .catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [chunkGrid, cameraChunk?.[0], cameraChunk?.[1], dimension, editorReady, busy]);
  // The biomes of the world's version, for the biome edits.
  useEffect(() => {
    if (phase.kind !== 'ready') return;
    let stale = false;
    api.viewer
      .biomes()
      .then((list) => !stale && setBiomes(list))
      .catch(() => !stale && setBiomes([]));
    return () => {
      stale = true;
    };
  }, [phase.kind, dimension]);
  // The map's biome layer: the cells around the camera, half again as wide as the map, read again once the camera has moved a quarter of it.
  const mapBiomes = mapOpen && mapLayer === 'biomes' && phase.kind === 'ready';
  useEffect(() => {
    if (!mapBiomes || !stats) {
      if (!mapBiomes) biomeCentre.current = null;
      return;
    }
    let stale = false;
    const step = mapSpan >= 512 ? 8 : 4;
    const reach = Math.ceil((mapSpan * 1.5) / step / 2) * step;
    const x0 = Math.floor((stats.camera.x - reach) / step) * step;
    const z0 = Math.floor((stats.camera.z - reach) / step) * step;
    const cells = Math.min(512, Math.round((2 * reach) / step));
    biomeCentre.current = { x: stats.camera.x, z: stats.camera.z };
    api.viewer
      .biomeMap(x0, z0, cells, cells, step)
      .then((map) => {
        if (stale) return;
        setBiomeData({ palette: map.palette, cells: map.cells, x0, z0, step, w: cells, h: cells });
        const counts = new Array<number>(map.palette.length).fill(0);
        for (const v of map.cells) if (v !== 65535) counts[v]! += 1;
        const total = counts.reduce((a, b) => a + b, 0) || 1;
        const legend = map.palette.map((b, i) => ({ biome: b, share: counts[i]! / total })).sort((a, b) => b.share - a.share);
        setBiomeLegend(legend);
        // The three largest take the colours when the layer first opens; after that the pins stay.
        setPins((p) => (p.order.length === 0 ? pinsFor(legend.map((l) => l.biome)) : p));
      })
      .catch(() => {});
    return () => {
      stale = true;
    };
    // Read again when asked (the camera moved on), when the map's width changes, or after edits.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mapBiomes, mapSpan, biomeAsk, dimension, staged, history.length]);

  // The biome cells painted with the pinned colours, again whenever the pins change.
  useEffect(() => {
    if (!biomeData) {
      biomeImage.current = null;
      return;
    }
    const { palette, cells, x0, z0, step, w, h } = biomeData;
    const image = document.createElement('canvas');
    image.width = w;
    image.height = h;
    const g = image.getContext('2d')!;
    const pixels = g.createImageData(w, h);
    const rgb = palette.map((b) => {
      const c = biomeColor(b, pins.slots);
      return [parseInt(c.slice(1, 3), 16), parseInt(c.slice(3, 5), 16), parseInt(c.slice(5, 7), 16)];
    });
    cells.forEach((v, i) => {
      if (v !== 65535) pixels.data.set([...rgb[v]!, 255], i * 4);
    });
    g.putImageData(pixels, 0, 0);
    biomeImage.current = { image, x0, z0, step, w, h };
  }, [biomeData, pins]);
  /** The map's column under the pointer, and on the biome layer its biome from the last read. */
  const onMapMove = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (!stats) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const half = mapSpan / 2;
    const x = Math.floor(stats.camera.x + (((e.clientX - rect.left) / rect.width) * 2 - 1) * half);
    const z = Math.floor(stats.camera.z + (((e.clientY - rect.top) / rect.height) * 2 - 1) * half);
    let biome: string | null = null;
    if (mapLayer === 'biomes' && biomeData) {
      const col = Math.floor((x - biomeData.x0) / biomeData.step);
      const row = Math.floor((z - biomeData.z0) / biomeData.step);
      const v = col >= 0 && row >= 0 && col < biomeData.w && row < biomeData.h ? biomeData.cells[row * biomeData.w + col] : undefined;
      biome = v !== undefined && v !== 65535 ? (biomeData.palette[v] ?? null) : null;
    }
    setMapHover({ x, z, left: e.clientX - rect.left, top: e.clientY - rect.top, biome });
  };

  // The players the world has saved, for the Places list.
  useEffect(() => {
    let stale = false;
    api.world
      .players(folder)
      .then((list) => !stale && setPlayers(list.players))
      .catch(() => !stale && setPlayers([]));
    return () => {
      stale = true;
    };
  }, [folder]);
  useEffect(() => setBookmarks(loadBookmarks(localStorage, folder)), [folder]);
  const changeBookmarks = (next: Bookmark[]) => {
    setBookmarks(next);
    saveBookmarks(localStorage, folder, next);
  };

  /** Goes to a place: at once in this dimension, else the view opens that dimension there. */
  const goToPlace = (place: Place) => {
    if (place.dimension !== dimension) {
      pendingStart.current = place;
      setDimension(place.dimension);
      return;
    }
    control.current?.goTo(place.position, place.yaw, place.pitch);
  };
  /** Goes to coordinates in this dimension; without a height, onto the ground there. */
  const goToCoordinates = async (x: number, y: number | null, z: number) => {
    if (!dimension) return;
    const fallback = stats?.camera.y ?? 100;
    let top: number | null = null;
    if (y === null) {
      try {
        top = (await api.viewer.placeInfo(Math.floor(x), 0, Math.floor(z))).top;
      } catch {
        top = null;
      }
      if (top === null) setNotice({ text: `The game has not generated the ground at ${Math.floor(x)} ${Math.floor(z)}; the camera keeps its height.`, error: false });
    }
    control.current?.goTo(standingAt(x, z, top, y, fallback));
  };
  const bookmarkHere = () => {
    if (!stats || !dimension) return;
    const c = stats.camera;
    changeBookmarks(addBookmark(bookmarks, { dimension, position: [c.x, c.y, c.z], yaw: c.yaw, pitch: c.pitch }, crypto.randomUUID()));
    setActivityTab('places');
  };
  const spawn = spawnPlace(spawnRead ?? (world.spawn as Vec3 | undefined));
  const placeRows: PlaceRow[] = [
    ...(spawn ? [{ id: 'spawn', kind: 'spawn' as const, name: 'World spawn', dimension: spawn.dimension, position: spawn.position }] : []),
    ...players.flatMap((p, i) => {
      const at = playerPlace(p);
      return at ? [{ id: `player-${p.uuid ?? i}`, kind: 'player' as const, name: p.name ?? (p.host ? 'Host player' : (p.uuid ?? 'Player')), dimension: at.dimension, position: at.position }] : [];
    }),
    ...bookmarks.map((b) => ({ id: b.id, kind: 'bookmark' as const, name: b.name, dimension: b.dimension, position: b.position })),
  ];
  const goToRow = (row: PlaceRow) => {
    if (row.kind === 'bookmark') {
      const b = bookmarks.find((m) => m.id === row.id);
      if (b) goToPlace(b);
    } else if (row.kind === 'spawn') {
      if (spawn) goToPlace(spawn);
    } else {
      const p = players.find((q, i) => `player-${q.uuid ?? i}` === row.id);
      const at = p ? playerPlace(p) : null;
      if (at) goToPlace(at);
    }
  };
  /** A click on the map goes to that column, onto the ground. */
  const onMapClick = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (!stats) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const halfX = mapSpan / 2;
    const halfZ = halfX * (rect.height / rect.width);
    const x = stats.camera.x + ((e.clientX - rect.left) / rect.width * 2 - 1) * halfX;
    const z = stats.camera.z + ((e.clientY - rect.top) / rect.height * 2 - 1) * halfZ;
    void goToCoordinates(Math.floor(x), null, Math.floor(z));
  };

  // What the shape or line tool would place: its region, and the core's
  // outline of exactly its blocks (null past the size it outlines, where
  // its box is drawn). The last one stays drawn until the next arrives.
  const placedRegion: RegionSpec | null =
    tool === 'shape' && shapeAt && !shapeProblem(shapeSettings)
      ? { kind: 'shape', ...shapeSpec(shapeSettings, shapeAt) }
      : tool === 'line' && linePoints.length > 0
        ? { kind: 'line', points: linePoints, radius: lineThickness, ...(lineCurved ? { curved: true } : {}), ...(lineHollow && lineThickness > 0 ? { hollow: true } : {}) }
        : !OWN_PANEL(tool) && mode === 'formula' && formula.action === 'generate' && region && formula.text.trim() && shapeExpressions.known(formula.text) && !shapeExpressions.check(formula.text)
          ? formulaRegion(region, formula.text, formula.origin, formula.hollow)
          : null;
  const placedKey = placedRegion ? JSON.stringify(placedRegion) : '';
  // `key` names the region it was made for: the outline may lag a step behind, its count may not.
  const [placed, setPlaced] = useState<{ key: string; points: Vec3[] | null; blocks: number; bounds: Box | null; at?: Vec3 | null } | null>(null);
  useEffect(() => {
    if (!placedRegion) {
      setPlaced(null);
      return;
    }
    let stale = false;
    const ask = () =>
      api.editor
        .regionOutline(placedRegion)
        .then((r) => !stale && setPlaced(r ? { key: placedKey, points: outlinePoints(r.outline, OUTLINE_PAD), blocks: r.blocks, bounds: { min: r.from, max: r.to }, at: placedRegion.kind === 'shape' ? shapeAt : null } : { key: placedKey, points: null, blocks: 0, bounds: null }))
        .catch(() => !stale && setPlaced(null));
    // A formula is computed for every block: once it is typed, not at each letter.
    const timer = setTimeout(() => void ask(), placedRegion.kind === 'formula' ? 200 : 0);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
    // The key stands for the region.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [placedKey]);

  /**
   * Draws the outlines: the selection (box, lasso or the wand's bounds),
   * where a paste or a stack goes, the ruler, and the brush's tip at the
   * block under the cursor. Run again whenever one changes or the view
   * starts anew.
   */
  const drawOverlays = () => {
    const c = control.current;
    if (!c) return;
    // Every selection but a box draws its own lines; one past the size the core outlines, its box.
    const outlined = currentLines;
    // A box with its first corner only: that block marked at once, and the box growing from it to the cursor.
    const growing = tool === 'select' && mode !== 'paste' && !shape ? growingBox(corners, hover ? ([...hover.block] as Vec3) : null) : null;
    // What is inscribed in a box shows its box too, whose faces are dragged.
    c.setSelection(outlined && currentRegion?.kind !== 'inscribed' ? null : (currentBounds ?? growing));
    c.setLines('parts', parts.length > 0 ? parts.flatMap((p) => p.lines) : null, SELECTION_COLOR);
    c.setLines('corner', growing && corners ? tipLines(corners.a, brush, true) : null, HANDLE_COLOR);
    c.setLines('shape', outlined, SELECTION_COLOR);
    // While corners are placed, lines reach from the lasso to the block under the cursor.
    const lastPoint = linePoints[linePoints.length - 1];
    c.setLines(
      'reach',
      tool === 'lasso' && shape?.kind === 'lasso' && hover
        ? lassoReach(shape, [...hover.block] as Vec3, OUTLINE_PAD)
        : tool === 'line' && lastPoint && hover
          ? strokeLines([lastPoint, [...hover.block] as Vec3])
          : null,
      REACH_COLOR,
    );
    // What a shape or line places: its outline, or past the size the core outlines, its box (below).
    const onSelection = bounds && !PAINTING(tool) && !PLACING(tool) && tool !== 'ruler';
    // So does a formula's shape, and each copy of a revolved selection.
    const around = onSelection && mode === 'revolve' && revolveAxis ? revolveLines(bounds, revolveCount, revolveAxis, OUTLINE_PAD) : null;
    c.setLines('placed', PLACING(tool) || (onSelection && mode === 'formula') ? (placed?.points ?? null) : around, PASTE_COLOR);
    c.setPasteBox(
      mode === 'paste' && clipboard && pasteAt
        ? pasteBox(pasteAt, clipboard.size, quarters)
        : mode === 'stack' && onSelection
          ? stackBox(bounds, stackDirection, stackCount)
          : mode === 'move' && onSelection && moveBy.some((v) => v !== 0)
            ? movedBox(bounds, moveBy)
            : mode === 'delete' && onSelection
              ? chunksBox(bounds, gridRange[0], gridRange[1])
            : PLACING(tool) && placed && !placed.points
              ? placed.bounds
              : null,
    );
    const ends = measure ? [measure.a, measure.b ?? measure.a] : [];
    c.setLines(
      'measure',
      tool === 'ruler' && measure ? [...ends.flatMap((e) => tipLines(e, brush, true)), ...(measure.b ? strokeLines([measure.a, measure.b]) : [])] : null,
      MEASURE_COLOR,
    );
    // A heightmap covers the square around the block: its tip is a cube.
    const tip = brush.action === 'heightmap' ? { ...brush, shape: 'cube' as const } : brush;
    // One tree: the block it grows on.
    const oneTree = tool === 'brush' && brush.action === 'tree';
    c.setLines('brush', PAINTING(tool) && hover ? tipLines(tipAt([...hover.block] as Vec3, hover.face, oneTree ? 'on' : brush.place), tip, tool === 'pencil' || oneTree) : null, TIP_COLOR);
    const held = heldRef.current;
    c.setLines('handle', grab && held ? faceLines(held.box, grab, OUTLINE_PAD * 2) : null, HANDLE_COLOR);
    c.setLines('pick', pointing && hover ? markerLines(pointedAt(pointing, hover)) : null, HANDLE_COLOR);
    const grid = chunkGrid && cameraChunk ? gridLines(cameraChunk[0], cameraChunk[1], GRID_RADIUS, gridRange[0], gridRange[1] + 1) : null;
    c.setLines('grid', grid?.chunks ?? null, GRID_COLOR);
    c.setLines('gridRegion', grid?.regions ?? null, GRID_REGION_COLOR);
    c.setLines('gridSection', grid?.sections ?? null, GRID_SECTION_COLOR);
    // Marked while World data is open or looked from; each in its own dimension.
    const marking = (dataOpen || dataLook) && marks ? marks : null;
    const spawnMark = marking?.spawn && marking.spawn.dimension === dimension ? marking.spawn : null;
    const playerMarks = marking?.players.filter((p) => p.dimension === dimension) ?? [];
    c.setLines('marker', spawnMark ? markerLines(spawnMark.block) : null, MARKER_COLOR);
    c.setLines('playerMarker', playerMarks.length > 0 ? playerMarks.flatMap((p) => markerLines(p.block)) : null, PLAYER_MARKER_COLOR);
    const respawnMarks = marking?.respawns.filter((p) => p.dimension === dimension) ?? [];
    c.setLines('respawnMarker', respawnMarks.length > 0 ? respawnMarks.flatMap((p) => markerLines(p.block)) : null, RESPAWN_MARKER_COLOR);
    const found = find.result && find.result.dimension === dimension ? find.result.found.slice(0, FOUND_MARKED) : [];
    c.setLines('foundMarker', found.length > 0 ? found.flatMap((b) => markerLines([b.x, b.y, b.z])) : null, FOUND_MARKER_COLOR);
    const boxed = tool === 'inspect' ? nearby.filter((o) => o.key.uuid && !sameKey(o.key, picked?.key)) : [];
    c.setLines('objectBox', boxed.length > 0 ? boxed.flatMap((o) => boxLines(objectBox(o))) : null, OBJECT_COLOR);
    c.setLines(
      'pickedObject',
      tool === 'inspect' && picked && pickedPosition ? boxLines(objectBox({ id: pickedView?.id ?? '', key: picked.key, position: pickedPosition })) : null,
      PICKED_OBJECT_COLOR,
    );
    c.setLines(
      'chunkMark',
      chunkLook && !chunkOpen ? boxLines({ min: [chunkLook.x * 16, chunkLook.bottom, chunkLook.z * 16], max: [chunkLook.x * 16 + 16, chunkLook.top, chunkLook.z * 16 + 16] }) : null,
      CHUNK_MARK_COLOR,
    );
    c.setCut(cut.on ? cut.y : null);
  };
  const overlaysRef = useRef(drawOverlays);
  overlaysRef.current = drawOverlays;
  useEffect(drawOverlays, [corners, shape, form, parts, lassoOutline, formOutline, mode, clipboard, pasteAt, quarters, stackDirection, stackCount, revolveCount, revolveAxis, tool, measure, hover, brush, grab, placed, linePoints, moveBy, chunkGrid, cameraChunk?.[0], cameraChunk?.[1], gridRange, cut, marks, dataOpen, dataLook, chunkLook, chunkOpen, dimension, find.result, tool, nearby, picked, pickedView, draft, pointing]);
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
  // A preview counts the operation as it stood.
  useEffect(() => {
    setPreview(null);
    setEditNote(null);
    setRestoreNotes([]);
  }, [scripts.chosen, scripts.values, scripts.seed, terrainAction, brush, restoreBackup, restoreFrom, seedVersion, placeKind, placeId, mode, tool, corners, shape, form, parts, rows, mask, dimension, pasteAt, quarters, mirror, includeAir, withBiomes, clipboard, ground, smoothPasses, stackCount, stackDirection, stackAir, part, partThickness, overlayLayers, overlayOn, hollowThickness, hollowInside, deleteOutside, pruneMinutes, fluidAction, fluids, formula, biomeFormula, revolveCount, revolveAxis, moveBy, moveAir, moveLeave, shapeSettings, shapeAt, linePoints, lineThickness, lineCurved, lineHollow]);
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

  /**
   * Runs an edit step as a job and draws what it changed. An apply that
   * changed nothing leaves no operation to undo; `unchanged` says why.
   */
  const run = useCallback(
    async (kind: JobKind, name: string, step: () => Promise<EditResult>, after?: (r: EditResult) => void, unchanged = 'That changed no blocks, so the history has nothing new.') => {
      setEditError(null);
      setEditNote(null);
      try {
        const r = await track(kind, name, step, (r) => ({ cancelled: r.cancelled, summary: r.summary }));
        if (!r) return;
        setHistory(r.history);
        control.current?.redraw(columnsToRedraw(r.changed.filter((c) => c.dimension === dimensionRef.current)));
        if (r.cancelled) setEditNote('Cancelled; nothing changed.');
        else {
          after?.(r);
          const missing = r.summary?.ungenerated ?? 0;
          const where = missing > 0 ? ` ${formatCount(missing)} ${missing === 1 ? 'chunk is' : 'chunks are'} not generated and left alone.` : '';
          if (kind === 'apply' && r.summary && r.summary.blocks === 0 && r.summary.entities === 0 && r.summary.deleted === 0 && r.summary.biomes === 0) setEditNote(unchanged + where);
          else if (kind === 'apply' && r.summary && r.summary.removed.length > 0) setEditNote(`Removed ${removedText(r.summary.removed)}, with what they held. Undo brings them back.`);
          if (kind === 'apply' && r.summary && r.summary.absent.length > 0) setEditNote(`Left out, as this world's Minecraft does not have it: ${absentText(r.summary.absent, 5)}.`);
        }
      } catch (e) {
        setEditError((e as Error).message);
      }
    },
    [track],
  );
  const openChunk = () => {
    if (!dimension) return;
    setChunkStart(chunkLook ? [chunkLook.x, chunkLook.z] : cameraChunk);
    setChunkMounted(true);
    setChunkOpen(true);
    setChunkOpened((n) => n + 1);
    setChunkLook(null);
  };
  /** Applies Chunk data's changes as one step of the history; null when another job runs. Errors go to the page. */
  const applyChunk = async (op: ChunkOperation): Promise<EditResult | null> => {
    setEditError(null);
    setEditNote(null);
    const r = await track('apply', op.name, () => api.editor.editChunk(op), (r) => ({ cancelled: r.cancelled, summary: r.summary }));
    if (!r) return null;
    setHistory(r.history);
    control.current?.redraw(columnsToRedraw(r.changed.filter((c) => c.dimension === dimensionRef.current)));
    return r;
  };
  /** Leaves Chunk data to look at its chunk from the north and above, outlined from its lowest surface block up. */
  const showChunk = (x: number, z: number, surface: readonly [number, number] | null) => {
    if (!dimension) return;
    const [low, high] = surface ?? [62, 80];
    const up = 22;
    const back = 30;
    setChunkOpen(false);
    setChunkLook({ x, z, bottom: low - 2, top: high + 2 });
    goToPlace({ dimension, position: [x * 16 + 8, high + up, z * 16 + 8 - back], yaw: Math.PI, pitch: -Math.atan2(up, back) });
  };
  const doCancel = () => {
    if (!runningJob || !cancellable(runningJob.kind)) return;
    setJobs((jobs) => jobs.map((j) => (j.id === runningJob.id ? { ...j, stopping: true } : j)));
    void api.editor.cancel();
  };

  const ready = editorReady && dimension !== null && !busy;
  // The backups a selection can be restored from, read when Restore is chosen and after each save.
  useEffect(() => {
    if (mode !== 'restore' || !editorReady) return;
    let live = true;
    api.editor.backups().then(
      (list) => {
        if (!live) return;
        setBackups(list);
        // The newest unless one still listed is chosen.
        setRestoreBackup((chosen) => (list.some((b) => b.id === chosen) ? chosen : (list[0]?.id ?? null)));
      },
      (e) => live && setNotice({ text: `The backups could not be read: ${(e as Error).message}`, error: true }),
    );
    return () => {
      live = false;
    };
  }, [mode, editorReady, backupsAsk]);
  // What the game can place, read once Game feature is chosen and the view is open.
  useEffect(() => {
    if (mode !== 'place' || worldgen || phase.kind !== 'ready') return;
    let live = true;
    api.viewer.worldgen().then(
      (w) => live && setWorldgen(w),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [mode, worldgen, phase.kind]);
  // Whether the user agreed to the Minecraft EULA, read when Restore or Game feature is chosen.
  useEffect(() => {
    if ((mode !== 'restore' && mode !== 'place') || eulaAccepted !== undefined) return;
    let live = true;
    api.game.eula().then(
      (e) => live && setEulaAccepted(e.accepted),
      () => live && setEulaAccepted(null),
    );
    return () => {
      live = false;
    };
  }, [mode, eulaAccepted]);
  /** Why a search cannot run now; null when it can. */
  const findProblem: string | null = !find.text.trim()
      ? 'Name a block to find, such as diamond_ore.'
      : (masks.check(find.text) ?? (find.scope === 'selection' && !region ? 'Select a box or a lasso to search in it.' : null));
  const doFind = async () => {
    if (!dimension || !stats || !ready || findProblem) return;
    const blocks = maskList(find.text) ?? [];
    const label = maskLabel(find.text);
    const scope = find.scope;
    const near: Vec3 = [Math.floor(stats.camera.x), Math.floor(stats.camera.y), Math.floor(stats.camera.z)];
    try {
      const r = await track('find', `Find ${label}`, () => api.editor.find(dimension, blocks, scope === 'selection' ? region : null, near), (r) => ({ cancelled: r.cancelled }));
      if (r) setFind((f) => ({ ...f, result: { ...r, blocks: label, scope, dimension } }));
    } catch (e) {
      setNotice({ text: (e as Error).message, error: true });
    }
  };
  /** Why a count cannot run now; null when it can. */
  const countProblem: string | null =
    count.source === 'copy' ? (clipboard ? null : 'Copy something to count the copy.') : region ? null : 'Select a box or a lasso to count its blocks.';
  const doCount = async () => {
    if (!ready || countProblem) return;
    const source = count.source;
    try {
      if (source === 'copy') {
        const r = await api.editor.clipboardCount();
        const size = clipboard?.size.join(' x ') ?? '';
        if (r) setCount((c) => ({ ...c, result: { ...r, source, what: `the copy, ${size}`, dimension: null } }));
        return;
      }
      if (!dimension || !region) return;
      const r = await track('count', 'Count the blocks of the selection', () => api.editor.count(dimension, region), (r) => ({ cancelled: r.cancelled }));
      if (r) setCount((c) => ({ ...c, result: { ...r, source, what: 'the selection', dimension } }));
    } catch (e) {
      setNotice({ text: (e as Error).message, error: true });
    }
  };
  const placingProblem = (): string | null => {
    if (tool === 'shape') {
      if (!shapeAt) return 'Click a block to place the shape against it.';
      return shapeProblem(shapeSettings) ?? masks.check(mask) ?? patternProblem(rows);
    }
    if (linePoints.length < 2) return linePoints.length === 0 ? 'Click a block where the line starts.' : 'Click a block where the line goes.';
    return masks.check(mask) ?? patternProblem(rows);
  };
  // Edits wait until the editor holds them to the global mask as typed.
  const globalText = globalMask.trim();
  // Once set it stays as it was read: what it names (#region, #clipboard) may be gone since.
  const globalTrouble = globalText && globalText !== globalSent ? masks.check(globalText) : null;
  const globalProblem = globalTrouble ? `The global mask: ${globalTrouble}` : globalText !== globalSent ? 'Setting the global mask...' : null;
  useEffect(() => {
    if (!editorReady) {
      globalAsked.current = '';
      setGlobalSent('');
      return;
    }
    if (globalText === globalAsked.current || (globalText && (!masks.known(globalText) || masks.check(globalText) !== null))) return;
    globalAsked.current = globalText;
    api.editor
      .setGlobalMask(globalText || null)
      .then(() => setGlobalSent(globalText))
      .catch((e: unknown) => setNotice({ text: (e as Error).message, error: true }));
  }, [editorReady, globalText, masks]);
  const formulaProblem = !formula.text.trim() ? 'Write an expression, or choose an example.' : (formula.action === 'generate' ? (shapeExpressions.check(formula.text) ?? patternProblem(rows)) : (expressions.check(formula.text) ?? (formula.fromCopy && !clipboard ? 'Copy something to take its blocks.' : null)));
  // Biomes and whole chunks are not held to it, so they do not wait for it.
  const unmasked = !PLACING(tool) && (mode === 'biome' || mode === 'delete');
  const problem = (unmasked ? null : globalProblem) ?? (PLACING(tool)
    ? placingProblem()
    : mode === 'paste'
      ? pasteProblem(clipboard, pasteAt)
      : (editProblem(mode, region !== null, rows, mask, ground, overlayOn, mode === 'hollow' ? hollowInside : moveLeave, fluids, masks.check) ?? (mode === 'move' ? moveProblem(moveBy) : mode === 'formula' ? formulaProblem : mode === 'script' ? scripts.problem : mode === 'revolve' ? (revolveAxis ? null : 'Say where the axis is: X and Z.') : mode === 'biome' ? (biomeTrouble ?? (biomeFormula.text.trim() ? expressions.check(biomeFormula.text) : null)) : mode === 'restore' ? restoreProblem : mode === 'place' ? placeProblem : null)));
  const canRun = ready && problem === null;
  /** The operation the inspector describes, as the step that previews it and the one that applies it, and what follows applying it. */
  const currentSteps = (): { name: string; preview(): Promise<EditResult>; apply(): Promise<EditResult>; after?(): void } | null => {
    if (!dimension) return null;
    if (tool === 'shape') {
      if (!shapeAt) return null;
      const op = shapeOperation(dimension, shapeAt, shapeSettings, rows, mask);
      return { name: op.name, preview: () => api.editor.preview(op), apply: () => api.editor.apply(op) };
    }
    if (tool === 'line') {
      if (linePoints.length < 2) return null;
      const op = lineOperation(dimension, linePoints, lineThickness, rows, mask, lineCurved, lineHollow);
      // A line applied is done; the next one starts afresh.
      return { name: op.name, preview: () => api.editor.preview(op), apply: () => api.editor.apply(op), after: () => setLinePoints([]) };
    }
    if (mode === 'paste') {
      if (!clipboard || !pasteAt) return null;
      const op = pasteOperation(clipboard, dimension, pasteAt, quarters, mirror, includeAir, withBiomes);
      return { name: op.name, preview: () => api.editor.previewPaste(op), apply: () => api.editor.paste(op) };
    }
    if (!region || !bounds) return null;
    if (mode === 'smooth') {
      const op = smoothOperation(dimension, region, smoothPasses, ground);
      return { name: op.name, preview: () => api.editor.previewSmooth(op), apply: () => api.editor.smooth(op) };
    }
    if (mode === 'stack') {
      const op = stackOperation(dimension, region, stackDirection, stackCount, stackAir, withBiomes);
      return { name: op.name, preview: () => api.editor.previewStack(op), apply: () => api.editor.stack(op) };
    }
    if (mode === 'biome') {
      const held = biomeFormula.text.trim() ? formulaRegion(region, biomeFormula.text, biomeFormula.origin, false) : region;
      const op = biomeOperation(dimension, held, biome, biomeOnly);
      return { name: op.name, preview: () => api.editor.previewBiome(op), apply: () => api.editor.setBiome(op) };
    }
    if (mode === 'script') return scripts.steps(dimension, region);
    if (mode === 'formula' && formula.action === 'generate') {
      const op = generateOperation(dimension, bounds, region, formula, rows);
      return { name: op.name, preview: () => api.editor.preview(op), apply: () => api.editor.apply(op) };
    }
    if (mode === 'formula' || (mode === 'revolve' && revolveAxis)) {
      const op = mode === 'revolve' && revolveAxis ? revolveOperation(dimension, region, revolveCount, revolveAxis) : deformOperation(dimension, region, formula);
      return { name: op.name, preview: () => api.editor.previewTerrain(op), apply: () => api.editor.terrain(op) };
    }
    if (mode === 'overlay') {
      const op = overlayOperation(dimension, region, rows, overlayLayers, overlayOn);
      return { name: op.name, preview: () => api.editor.previewOverlay(op), apply: () => api.editor.overlay(op) };
    }
    if (mode === 'hollow' || mode === 'naturalize' || mode === 'delete') {
      const op =
        mode === 'hollow'
          ? hollowOperation(dimension, region, hollowThickness, hollowInside)
          : mode === 'delete'
            ? deleteOutside
              ? pruneOperation(dimension, region, bedrock ? 0 : pruneMinutes)
              : deleteChunksOperation(dimension, region)
            : naturalizeOperation(dimension, region);
      return { name: op.name, preview: () => api.editor.previewTerrain(op), apply: () => api.editor.terrain(op) };
    }
    if (mode === 'fluids') {
      const op = fluidsOperation(dimension, region, fluidAction, fluids);
      return { name: op.name, preview: () => api.editor.previewTerrain(op), apply: () => api.editor.terrain(op) };
    }
    if (mode === 'terrain') {
      const op = selectionTerrainOperation(dimension, region, terrainAction, brush);
      return { name: op.name, preview: () => api.editor.previewBrush(op), apply: () => api.editor.brush(op) };
    }
    if (mode === 'place') {
      if (!placeAt) return null;
      const op = { name: `Place ${placeName}`, dimension, region, place: { kind: placeKind, id: placeName, at: placeAt } };
      const noted = (step: () => Promise<EditResult>) => async () => {
        const r = await step();
        setRestoreNotes(r.notes);
        return r;
      };
      return { name: op.name, preview: noted(() => api.editor.previewRestore(op)), apply: noted(() => api.editor.restore(op)) };
    }
    if (mode === 'restore') {
      const chosen = backups?.find((b) => b.id === restoreBackup);
      const seed = restoreFrom === 'seed' && !bedrock;
      if (!seed && !chosen) return null;
      const op = seed ? { name: 'Regenerate from the seed', dimension, region, fromSeed: true, ...(seedVersion ? { seedVersion } : {}) } : { name: `Restore from ${formatDate(chosen!.created)}`, dimension, region, backup: chosen!.id };
      const noted = (step: () => Promise<EditResult>) => async () => {
        const r = await step();
        setRestoreNotes(r.notes);
        return r;
      };
      return { name: op.name, preview: noted(() => api.editor.previewRestore(op)), apply: noted(() => api.editor.restore(op)) };
    }
    if (mode === 'move') {
      const op = moveOperation(dimension, region, moveBy, moveAir, moveLeave, withBiomes);
      const by = moveBy;
      // The selection follows the blocks; the wand's cannot (the core keeps its blocks), so it is cleared.
      const after = () => {
        if (!moveFollow) return;
        setParts((all) =>
          all.map((p) => ({
            region: movedRegion(p.region, by) ?? p.region,
            bounds: movedBox(p.bounds, by),
            lines: p.lines.map((v) => v.map((n, i) => n + by[i]!) as Vec3),
          })),
        );
        const moved = currentRegion && movedRegion(currentRegion, by);
        if (moved?.kind === 'box' || moved?.kind === 'inscribed') setCorners({ a: moved.from, b: moved.to });
        else if (moved?.kind === 'convex') setShape(moved);
        else if (moved?.kind === 'prism') setShape({ kind: 'lasso', points: moved.points, minY: moved.minY, maxY: moved.maxY });
        else setShape(null);
      };
      return { name: op.name, preview: () => api.editor.previewMove(op), apply: () => api.editor.move(op), after };
    }
    // A box's walls or faces when the fill asks for a part of it.
    const filled = region.kind === 'box' && parts.length === 0 && part !== 'all' ? partRegion(bounds, part, partThickness) : region;
    const op = operation(mode === 'replace' ? 'replace' : 'fill', dimension, bounds, rows, mask, filled);
    const named = filled.kind === 'shell' ? { ...op, name: `${op.name}, ${filled.faces ? 'faces' : 'walls'}${filled.thickness > 1 ? ` ${filled.thickness} thick` : ''}` } : op;
    return { name: named.name, preview: () => api.editor.preview(named), apply: () => api.editor.apply(named) };
  };
  const doPreview = () => {
    const steps = canRun ? currentSteps() : null;
    if (steps) void run('preview', steps.name, steps.preview, (r) => setPreview(r.summary));
  };
  const doApply = () => {
    if (tool === 'inspect') return applyObject();
    const steps = canRun ? currentSteps() : null;
    if (steps)
      void run('apply', steps.name, steps.apply, () => {
        setPreview(null);
        steps.after?.();
      });
  };
  /** The box grown, shrunk or shifted by an amount, from the inspector. */
  const doBoxBy = (action: AmountAction, side: AmountSide, n: number) => {
    if (!currentBounds || shape) return;
    const next = boxBy(currentBounds, action, side, n);
    setCorners({ a: next.min, b: next.max });
  };
  /** The box from the world's lowest height to its highest. */
  const doFullHeight = async () => {
    if (!currentBounds || shape || !dimension || busy) return;
    const x = Math.floor((currentBounds.min[0] + currentBounds.max[0]) / 2);
    const z = Math.floor((currentBounds.min[2] + currentBounds.max[2]) / 2);
    try {
      const range = await api.editor.heightRange(dimension, x, z);
      if (!range) {
        setEditNote('The game has not generated the chunk there, so its height is not known.');
        return;
      }
      const next = fullHeight(currentBounds, range);
      setCorners({ a: next.min, b: next.max });
    } catch (e) {
      setEditError((e as Error).message);
    }
  };
  /** The whole chunks the box reaches, from the world's lowest height to its highest. */
  const doWholeChunks = async () => {
    if (!currentBounds || shape || !dimension || busy) return;
    const x = Math.floor((currentBounds.min[0] + currentBounds.max[0]) / 2);
    const z = Math.floor((currentBounds.min[2] + currentBounds.max[2]) / 2);
    try {
      const range = await api.editor.heightRange(dimension, x, z);
      if (!range) {
        setEditNote('The game has not generated the chunk there, so its height is not known.');
        return;
      }
      const next = wholeChunks(currentBounds, range);
      setCorners({ a: next.min, b: next.max });
    } catch (e) {
      setEditError((e as Error).message);
    }
  };
  /** The box shrunk to the smallest that holds the blocks named, or every block but air. */
  const doTrim = async (text: string) => {
    if (!currentRegion || shape || !dimension || busy) return;
    const blocks = maskList(text);
    const what = blocks ? maskLabel(text) : 'every block but air';
    setEditError(null);
    setEditNote(null);
    try {
      const r = await track('trim', `Trim to ${what}`, () => api.editor.trim(dimension, currentRegion, blocks), (r) => ({ cancelled: r.cancelled }));
      if (!r || r.cancelled) return;
      if (!r.from || !r.to) {
        setEditNote(`The selection holds no ${blocks ? what : 'block but air'}; the box stays as it was.`);
        return;
      }
      // The view says the new box's size, as for any change of the corners.
      setCorners({ a: r.from, b: r.to });
    } catch (e) {
      setEditError((e as Error).message);
    }
  };
  /** Keeps the current selection and lets the next clicks make another beside it. */
  const addSelection = () => {
    if (!currentRegion || !currentBounds || currentRegion.kind === 'wand' || parts.length >= PARTS_MAX - 1) return;
    setParts((all) => [...all, { region: currentRegion, bounds: currentBounds, lines: currentLines ?? boxLines({ min: currentBounds.min.map((v) => v - OUTLINE_PAD) as Vec3, max: currentBounds.max.map((v) => v + 1 + OUTLINE_PAD) as Vec3 }) }]);
    setCorners(null);
    setShape(null);
  };
  /** The lasso's corners as columns or as a convex hull. */
  const chooseLassoMakes = (kind: 'lasso' | 'convex') => {
    setLassoMakes(kind);
    setShape((s) => lassoAs(kind, s));
  };
  const canCopy = ready && region !== null && bounds !== null;
  /** Copies the selection, or cuts it: copies, then clears it as one operation. */
  const doCopy = async (cut: boolean) => {
    const selected = bounds;
    const copied = region;
    if (!canCopy || !dimension || !selected || !copied) return;
    if (cut && globalProblem) {
      setEditError(globalProblem);
      return;
    }
    const size = boxSize(selected).join(' x ');
    setEditError(null);
    setEditNote(null);
    try {
      const r = await track<CopyResult>(cut ? 'cut' : 'copy', size, () => (cut ? api.editor.cut : api.editor.copy)(dimension, copied), (r) => ({ cancelled: r.cancelled, summary: r.edit?.summary ?? null }));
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
  /** The painting and placing tools and the ruler have their own inspector; the modes work on the selection. */
  const inspectsTool = OWN_PANEL(tool);
  /** The tool or operation places blocks from the pattern, so the hotbar shows. */
  const usesBlocks = (tool === 'pencil' || PLACING(tool) || (tool === 'brush' && (brush.action === 'paint' || brush.action === 'splatter')) || (!inspectsTool && (mode === 'fill' || mode === 'replace' || mode === 'overlay' || (mode === 'formula' && formula.action === 'generate'))));
  /** A mode for the selection, leaving a tool whose inspector would hide it. */
  // An operation works on the selection (Paste alone on the cursor): picked with no selection while
  // looking around, it arms Box select, so the next drag in the view makes one instead of turning the camera.
  const chooseMode = (m: Mode) => {
    setMode(m);
    if (inspectsTool || (tool === 'look' && !region && m !== 'paste')) setTool('select');
  };
  // Tamed animals go to the world's host, or its one player, until another is chosen.
  useEffect(() => {
    if (petOwner !== undefined) return;
    const edition = bedrock ? 'bedrock' : 'java';
    const keyed = players.filter((p) => petOwnerKey(p, edition));
    const first = keyed.find((p) => p.host) ?? (keyed.length === 1 ? keyed[0] : undefined);
    if (first) setPetOwner(petOwnerKey(first, edition));
  }, [players, bedrock, petOwner]);
  // A clipboard from another game version is translated for this world; the panel says what that does.
  useEffect(() => {
    if (!editorReady || !clipboard) {
      setClipboardFit(null);
      return;
    }
    let current = true;
    api.editor
      .setPetOwner(petOwner ?? null)
      .then(() => api.editor.clipboardFit())
      .then((fit) => current && setClipboardFit(fit))
      .catch(() => current && setClipboardFit(null));
    return () => {
      current = false;
    };
  }, [clipboard, editorReady, petOwner]);
  /** Opens a structure file as the clipboard and starts pasting it: one the system's dialog asks for, or one of the schematic library. */
  const doOpenStructure = async (file?: string, dropped = false) => {
    if (!editorReady) return;
    setEditError(null);
    setEditNote(null);
    try {
      const c = file ? await (dropped ? api.editor.importDropped(file) : api.editor.importStructure(file)) : await api.editor.openStructure();
      if (!c) return;
      setClipboard(c);
      setQuarters(0);
      setMirror('none');
      // Where the view looks at first; a click, a drag or the arrow keys place it.
      setPasteAt(null);
      void bringPaste(c, 0);
      setMode('paste');
      setTool('select');
      const mobs = c.entities;
      const withEntities = mobs > 0 ? ` and ${formatCount(mobs)} ${mobs === 1 ? 'entity' : 'entities'}` : '';
      setNotice({ text: `Opened ${c.source}: ${c.size.join(' x ')}, ${formatCount(c.blocks)} blocks${withEntities}. Drag it by a side or click a block to place it, then Enter.`, error: false });
    } catch (e) {
      setNotice({ text: (e as Error).message, error: true });
    }
  };
  /** Saves the clipboard as a structure file. */
  const doSaveStructure = async () => {
    if (!clipboard) return;
    try {
      const saved = await api.editor.saveStructure();
      if (saved) setNotice({ text: `Saved ${saved.file} (${saved.format}).`, error: false });
    } catch (e) {
      setNotice({ text: (e as Error).message, error: true });
    }
  };
  /** Paste mode, starting beside the selection when no place is set. */
  /** Del: the selected blocks become air, as one operation that can be undone (WorldEdit's //set air). */
  const doDeleteBlocks = () => {
    if (!ready || !dimension || !region || !bounds || globalProblem) return;
    const op = { ...operation('fill', dimension, bounds, [{ block: 'minecraft:air', weight: '1' }], '', region), name: 'Delete the selected blocks' };
    void run('apply', op.name, () => api.editor.apply(op));
  };
  const openMenu = useContextMenu();
  /** The player the view's menu moves: the world's host, or its only one. On a server's world each has their page. */
  const mainPlayer = players.find((p) => p.host) ?? (players.length === 1 ? players[0]! : null);
  /** The view's commands at a right click: for the selection, the copy and the block under the cursor. */
  const viewMenuRef = useRef<(e: MouseEvent, hit: PickHit | null) => void>(() => {});
  viewMenuRef.current = (e, hit) => {
    const name = hit ? hit.state.replace(/^minecraft:/, '').replace(/\[.*$/, '') : '';
    const selected = region !== null && bounds !== null;
    openMenu(e, [
      { label: 'Copy', keys: 'Ctrl+C', disabled: !canCopy, run: () => void doCopy(false) },
      { label: 'Cut', keys: 'Ctrl+X', disabled: !canCopy, run: () => void doCopy(true) },
      { label: 'Paste', keys: 'Ctrl+V', disabled: !clipboard, run: startPaste },
      { label: 'Delete the selected blocks', keys: 'Del', disabled: !selected || !ready || globalProblem !== null, run: doDeleteBlocks },
      'separator',
      { label: 'Fill the selection…', keys: 'Shift+F', disabled: !selected, run: () => chooseMode('fill') },
      { label: 'Replace in the selection…', keys: 'R', disabled: !selected, run: () => chooseMode('replace') },
      {
        label: 'Count its blocks',
        disabled: !selected || !ready,
        run: () => {
          setActivityTab('count');
          setCount((c) => ({ ...c, source: 'selection' }));
          void doCount();
        },
      },
      { label: 'Clear the selection', keys: 'Esc', disabled: !selected && parts.length === 0, run: clearSelection },
      'separator',
      ...(hit
        ? ([
            { label: `Select ${name} at ${hit.block.join(' ')}`, run: () => { setTool('select'); setShape(null); setParts([]); setCorners({ a: hit.block as Vec3, b: hit.block as Vec3 }); } },
            { label: `Use ${name} as the block`, keys: 'Middle click', run: () => pickBlock(hit.state) },
            { label: 'Go onto this block', keys: 'J', disabled: phase.kind !== 'ready', run: () => void doMove('onto') },
            { label: 'Paste here', disabled: !clipboard, run: () => { chooseMode('paste'); setTool('select'); if (clipboard) setPasteAt(pasteAtClick([...hit.block] as Vec3, hit.face, clipboard.size, quarters)); } },
            'separator',
            { label: 'Set the world spawn here', disabled: readsOnly(world), run: () => setPlace(tipAt([...hit.block] as Vec3, hit.face, 'against'), null) },
            ...(mainPlayer ? [{ label: `Move ${playerLabel(mainPlayer)} here`, disabled: readsOnly(world), run: () => setPlace(tipAt([...hit.block] as Vec3, hit.face, 'against'), { file: mainPlayer.file, name: playerLabel(mainPlayer) }) }] : []),
            { label: 'Copy its coordinates', run: () => void api.copyText(hit.block.join(' ')) },
            'separator',
          ] as const)
        : []),
      { label: 'Bookmark this place', keys: 'Ctrl+D', disabled: phase.kind !== 'ready', run: bookmarkHere },
    ]);
  };
  const startPaste = () => {
    if (!clipboard) return;
    const again = mode === 'paste' && tool === 'select' && pasteAt !== null;
    chooseMode('paste');
    // Clicks place it, which Box select does.
    setTool('select');
    // Pressed once more, it comes to the block under the cursor.
    if (again && hover) setPasteAt(pasteAtClick([...hover.block] as Vec3, hover.face, clipboard.size, quarters));
    else if (!pasteAt && bounds) setPasteAt([bounds.max[0] + 1, bounds.min[1], bounds.min[2]]);
    else if (!pasteAt) void bringPaste(clipboard, quarters);
  };
  /** Puts the paste where the view looks: on the block there, or in the air ahead where there is none near. */
  const bringPaste = async (copy: ClipboardInfo, turned: Quarters) => {
    const c = control.current?.camera();
    if (!c) return;
    const way = forward(c.yaw, c.pitch);
    const eye: Vec3 = [c.x, c.y, c.z];
    const hit = await api.viewer.pick(eye, way, distanceRef.current * 16, false).catch(() => null);
    const ahead = eye.map((v, i) => Math.floor(v + way[i]! * PASTE_AHEAD)) as Vec3;
    setPasteAt(hit ? pasteAtClick([...hit.block] as Vec3, hit.face, copy.size, turned) : pasteAtClick(ahead, 'up', copy.size, turned));
  };
  /** Asks for a click in the view: the mouse is let go, and any tool waits until the place is given or Esc. */
  const pointAt = (ask: Pointing) => {
    if (document.pointerLockElement) document.exitPointerLock();
    setPointing(ask);
    canvas.current?.focus({ focusVisible: false } as FocusOptions);
  };
  const stopPointing = () => {
    setPointing(null);
    pointing?.cancelled?.();
  };
  /** World data asks for a place: the view shows, and the page comes back with it, or as it was. */
  const pickForData = (ask: string, done: (place: { block: [number, number, number]; dimension: Dimension }) => void) => {
    setDataOpen(false);
    setDataLook(true);
    pointAt({
      ask,
      marks: 'above',
      done: (block) => {
        setDataOpen(true);
        done({ block, dimension: dimensionRef.current! });
      },
      cancelled: () => setDataOpen(true),
    });
  };
  /** Gives World data a place without opening it: the world spawn, or a player's. */
  const setPlace = (block: Vec3, player: PlaceRequest['player']) => {
    if (!dimension) return;
    setDataMounted(true);
    setDataLook(true);
    setPlaceRequest((r) => ({ id: (r?.id ?? 0) + 1, block, dimension, player }));
  };

  /** A stroke of the pencil or the brush, finished: one operation. */
  const doStroke = async (points: Vec3[]) => {
    const pencil = toolRef.current === 'pencil';
    const clear = () => control.current?.setLines('stroke', null, STROKE_COLOR);
    if (!ready || !dimension || points.length === 0) {
      clear();
      return;
    }
    const smoothing = !pencil && brush.action === 'smooth';
    if (globalProblem && (pencil || brush.action !== 'biome')) {
      setEditError(globalProblem);
      clear();
      return;
    }
    // Once per click: a heightmap or the copy stamped at the stroke's first block.
    if (!pencil && brush.action === 'heightmap') {
      const at = points[0]!;
      const range = await api.editor.heightRange(dimension, at[0], at[2]).catch(() => null);
      if (!heightmapPicture) setEditError('Choose a picture for the heightmap first.');
      else if (!range) setEditError('The game has not made the chunk there yet.');
      else {
        const op = heightmapStamp(dimension, at, brush, heightmapPicture, range);
        await run('apply', op.name, () => api.editor.brush(op), undefined, 'The picture is black there, or the ground is as it would make it; nothing changed.');
      }
      clear();
      return;
    }
    if (!pencil && brush.action === 'tree') {
      const op = treeAt(dimension, points[0]!, brush, Math.floor(Math.random() * 2 ** 48));
      await run('apply', op.name, () => api.editor.brush(op), undefined, 'No tree has room there.');
      clear();
      return;
    }
    if (!pencil && brush.action === 'feature') {
      const op = featureAt(dimension, points[0]!, brush, Math.floor(Math.random() * 2 ** 48));
      await run('apply', op.name, () => api.editor.brush(op), undefined, 'The feature finds no place there.');
      clear();
      return;
    }
    if (!pencil && brush.action === 'flood') {
      const why = patternProblem(rows);
      if (why) setEditError(why);
      else {
        const op = floodAt(dimension, points[0]!, brush, rows);
        await run('apply', op.name, () => api.editor.brush(op), undefined, 'Those blocks are that already; nothing changed.');
      }
      clear();
      return;
    }
    if (!pencil && brush.action === 'clipboard') {
      if (!clipboard) setEditError('Copy something first: the brush stamps the copy.');
      else {
        const op = pasteOperation(clipboard, dimension, stampCorner(points[0]!, clipboard.size, quarters), quarters, mirror, includeAir, withBiomes);
        await run('apply', `Stamp: ${op.name}`, () => api.editor.paste({ ...op, name: `Stamp: ${op.name}` }));
      }
      clear();
      return;
    }
    if (!pencil && brush.action === 'extinguish') {
      const op = extinguishStroke(dimension, points, brush);
      await run('apply', op.name, () => api.editor.apply(op), undefined, 'Nothing burns under the stroke; nothing changed.');
      clear();
      return;
    }
    if (!pencil && TERRAIN_ACTIONS.includes(brush.action)) {
      const why = brush.action === 'splatter' ? patternProblem(rows) : null;
      if (why) setEditError(why);
      else {
        // A fresh seed per stroke: its draws are fixed once made, so undo and redo give the same blocks.
        const op = terrainStroke(dimension, points, brush, rows, Math.floor(Math.random() * 2 ** 48));
        await run('apply', op.name, () => api.editor.brush(op), undefined, 'The brush finds nothing to change under the stroke.');
      }
      clear();
      return;
    }
    if (!pencil && brush.action === 'biome') {
      if (biomeTrouble) {
        setEditError(biomeTrouble);
        clear();
        return;
      }
      const op = biomeOperation(dimension, strokeRegion(points, brush, false), biome, biomeOnly, `${tipName(brush, false)}: biome`);
      await run('apply', op.name, () => api.editor.setBiome(op), undefined, 'The cells under the stroke have that biome already; nothing changed.');
      clear();
      return;
    }
    const why = smoothing ? masks.check(ground) : (masks.check(mask) ?? patternProblem(rows));
    if (why) {
      setEditError(why);
      clear();
      return;
    }
    if (smoothing) {
      const op = smoothStroke(dimension, points, brush, ground);
      await run('apply', op.name, () => api.editor.smooth(op), undefined, 'The ground under the stroke is already even; nothing changed.');
    } else {
      const op = paintOperation(dimension, points, brush, pencil, rows, mask);
      await run('apply', op.name, () => api.editor.apply(op));
    }
    clear();
  };
  const strokeRef = useRef(doStroke);
  strokeRef.current = doStroke;
  /** Whether a stroke may start now: the editor is free. */
  const paintableRef = useRef(false);
  paintableRef.current = ready;

  /** Selects with the magic wand from a block. */
  const doWand = async (hit: PickHit) => {
    if (!ready || !dimension) return;
    const holed = wandTakes === 'hole';
    // A hole starts at the air against the face clicked.
    const at = holed ? tipAt([...hit.block] as Vec3, hit.face, 'against') : ([...hit.block] as Vec3);
    const name = holed ? 'hole' : hit.state.replace(/^minecraft:/, '').replace(/\[.*$/, '');
    setEditError(null);
    try {
      const r = await track('select', `${name} at ${at.join(' ')}`, () => api.editor.selectWand(dimension, at, wandExact, holed ? hole : undefined), (r) => ({ cancelled: r.cancelled }));
      if (!r) return;
      if (r.cancelled) {
        setEditNote('Cancelled; the selection is as it was.');
        return;
      }
      setCorners(null);
      setShape({ kind: 'wand', blocks: r.blocks, complete: r.complete, bounds: { min: r.from, max: r.to }, start: at, state: hit.state, exact: wandExact, outline: outlinePoints(r.outline, OUTLINE_PAD), outlineStep: r.outlineStep, ...(holed ? { hole: true } : {}) });
    } catch (e) {
      setEditError((e as Error).message);
    }
  };

  /** What a click on a block does with the tool in hand. */
  const onBlockClick = (hit: PickHit) => {
    const block = [...hit.block] as Vec3;
    if (pointing) {
      setPointing(null);
      pointing.done(pointedAt(pointing, hit));
      return;
    }
    const t = toolRef.current;
    if (t === 'select' && mode === 'paste' && clipboard) {
      setPasteAt(pasteAtClick(block, hit.face, clipboard.size, quarters));
    } else if (t === 'select') {
      // Two clicks pick the corners; a third starts a new box.
      setShape(null);
      setCorners((c) => (c && !c.b ? { a: c.a, b: block } : { a: block, b: null }));
    } else if (t === 'lasso') {
      setCorners(null);
      if (lassoMakes === 'convex' && shape?.kind === 'convex' && shape.points.length >= HULL_POINTS) setNotice({ text: `A convex selection has at most ${HULL_POINTS} corners.`, error: false });
      setShape((s) => (lassoMakes === 'convex' ? convexAdd(s, block) : lassoAdd(s, block)));
    } else if (t === 'wand') {
      void doWand(hit);
    } else if (t === 'ruler') {
      setMeasure((m) => (m && !m.b ? { a: m.a, b: block } : { a: block, b: null }));
    } else if (t === 'shape') {
      // Against the face clicked: a cylinder, cone or pyramid stands on the block, a sphere sits at its side.
      setShapeAt(tipAt(block, hit.face, 'against'));
    } else if (t === 'line') {
      setLinePoints((p) => lineAdd(p, block));
    }
  };
  const clickRef = useRef(onBlockClick);
  clickRef.current = onBlockClick;
  /** Box select by dragging: whether a press may start one now, and the box it makes, from the block pressed to the block under the cursor. */
  const boxDragRef = useRef<{ allowed(): boolean; set(a: Vec3, b: Vec3): void }>({ allowed: () => false, set: () => {} });
  boxDragRef.current = {
    allowed: () => toolRef.current === 'select' && mode !== 'paste' && !pointingRef.current,
    set: (a, b) => {
      setShape(null);
      setCorners({ a, b });
    },
  };

  // ----- Inspect: block entities and entities edited in place

  /** Where the picked object is with the changes waiting: an entity moved shows at its new place. */
  const pickedPosition = (() => {
    if (!picked) return null;
    const moved = [...draft].reverse().find((e) => e.kind === 'position');
    return moved && moved.kind === 'position' ? moved.numbers : picked.position;
  })();
  // What the mouse and the arrow keys move, for the tool and operation in hand.
  const entityPicked = tool === 'inspect' && picked?.key.uuid && pickedView?.entity && pickedPosition ? pickedPosition : null;
  const lineEnd = tool === 'line' ? linePoints[linePoints.length - 1] : undefined;
  const held: Held | null = ((): Held | null => {
    if (pointing) return null;
    if (tool === 'select' && mode === 'paste') return clipboard && pasteAt ? { what: 'paste', box: pasteBox(pasteAt, clipboard.size, quarters), move: (by) => setPasteAt(plus(pasteAt, by)) } : null;
    // The blocks to move, whatever selected them; while a box still wants its second corner, nothing.
    if ((tool === 'select' || tool === 'lasso' || tool === 'wand') && mode === 'move')
      return bounds && region && (!corners || corners.b) ? { what: 'move', box: movedBox(bounds, moveBy), move: (by) => setMoveBy(plus(moveBy, by)) } : null;
    if (handleBox) {
      const set = (b: Box) => setCorners({ a: b.min, b: b.max });
      return { what: 'selection', box: handleBox, move: (by) => set(movedBox(handleBox, by)), resize: set };
    }
    // Its outline may be a step behind where it stands.
    if (tool === 'shape' && shapeAt && placed?.bounds && placed.at)
      return { what: 'shape', box: movedBox(placed.bounds, plus(shapeAt, placed.at.map((v) => -v) as Vec3)), move: (by) => setShapeAt(plus(shapeAt, by)) };
    if (lineEnd) return { what: 'point', box: { min: lineEnd, max: lineEnd }, move: (by) => setLinePoints([...linePoints.slice(0, -1), plus(lineEnd, by)]) };
    if (entityPicked) {
      const b = objectBox({ id: pickedView!.id, key: picked!.key, position: entityPicked });
      return {
        what: 'object',
        // A held box counts its last block in; an entity's ends where it ends.
        box: { min: b.min, max: b.max.map((v) => v - 1) as Vec3 },
        move: (by) => setDraft((d) => withEdit(d, { kind: 'position', numbers: plus(entityPicked, by) })),
      };
    }
    return null;
  })();
  heldRef.current = held;
  // A tool or an operation taken up instead calls off the click that was asked for.
  useEffect(() => setPointing(null), [tool, mode]);
  // Nothing held, no face lit.
  const holds = held?.what ?? null;
  useEffect(() => setGrab(null), [holds]);
  /** The picked block and its properties. */
  const [pickedState, setPickedState] = useState<BlockStateView | null>(null);
  const pickReads = useRef(0);
  /** Reads the object picked, again after a change: null where it is not there any more. */
  const loadPicked = (key: ObjectKey, position: [number, number, number]) => {
    if (!dimension) return;
    setPickLoading(true);
    const block = key.block;
    // The state and the data arrive together, so the panel is drawn once; a later pick's answer wins.
    const read = ++pickReads.current;
    Promise.all([block ? api.editor.blockState(dimension, block) : null, api.editor.object(dimension, key, nearOf(position))]).then(
      ([state, view]) => {
        if (read !== pickReads.current) return;
        setPickLoading(false);
        setPickedState(state);
        if (!view) {
          setPickedView(null);
          // A block without data of its own still has its state.
          if (block) setDraft([]);
          else {
            setPicked(null);
            setObjectNote('It is not there any more.');
          }
          return;
        }
        setPicked({ key, position: view.entity ? view.entity.position : position });
        setPickedView(view);
      },
      (e: Error) => {
        if (read !== pickReads.current) return;
        setPickLoading(false);
        setObjectNote(e.message);
      },
    );
  };
  const pickObject = (key: ObjectKey, position: [number, number, number]) => {
    if (draft.length > 0 && !sameKey(key, picked?.key)) setObjectNote('The changes to the last one were dropped: apply them first to keep them.');
    else setObjectNote(null);
    if (!sameKey(key, picked?.key)) setDraft([]);
    setPicked({ key, position });
    setPickedView(null);
    setPickedState(null);
    loadPicked(key, position);
  };
  const closePicked = () => {
    pickReads.current++;
    setPickLoading(false);
    setPicked(null);
    setPickedView(null);
    setPickedState(null);
    setDraft([]);
    setObjectNote(null);
  };
  /** Sets one property of the picked block: a step of its own, as each click of WorldEdit's state cycler. */
  const setBlockProperty = (name: string, value: string) => {
    const at = picked?.key.block;
    if (!at || !pickedState || !dimension || !ready) return;
    if (globalProblem) {
      setEditError(globalProblem);
      return;
    }
    const op: EditOperation = {
      name: `Set ${name}=${value} of ${pickedState.id.replace(/^minecraft:/, '')} at ${at.join(' ')}`,
      dimension,
      from: at,
      to: at,
      pattern: [{ block: stateWith(pickedState, name, value), weight: 1 }],
      mask: null,
    };
    void run('apply', op.name, () => api.editor.apply(op), undefined, 'The global mask leaves this block as it is.');
  };
  /** A click with Inspect: the nearest entity's box along the ray, or the block behind it. */
  const onInspect = (origin: Vec3, direction: readonly number[], hit: PickHit | null) => {
    const entity = entityAt(origin, direction, nearbyRef.current);
    if (entity && (!hit || entity.t < hit.distance)) return pickObject(entity.entry.key, entity.entry.position);
    if (hit) pickObject({ block: [...hit.block] as [number, number, number] }, [...hit.block] as [number, number, number]);
  };
  const inspectRef = useRef(onInspect);
  inspectRef.current = onInspect;
  const applyObject = () => {
    if (!dimension || !picked || !pickedView || draft.length === 0 || busy) return;
    const op: ObjectOperation = { name: editName(pickedView, picked.position, draft), dimension, key: picked.key, near: nearOf(picked.position), edits: draft };
    const next = pickedPosition ?? picked.position;
    void run('apply', op.name, () => api.editor.editObject(op), () => {
      setDraft([]);
      loadPicked(picked.key, next);
    });
  };
  /** The area around the camera whose entities are outlined. */
  const nearbyRegion = (): RegionSpec | null =>
    cameraChunk
      ? {
          kind: 'box',
          from: [(cameraChunk[0] - OBJECT_RADIUS) * 16, gridRange[0], (cameraChunk[1] - OBJECT_RADIUS) * 16],
          to: [(cameraChunk[0] + OBJECT_RADIUS) * 16 + 15, gridRange[1], (cameraChunk[1] + OBJECT_RADIUS) * 16 + 15],
        }
      : null;
  const historyKey = history.map((h) => `${h.applied ? 1 : 0}`).join('');
  // The entities around the camera, outlined while Inspect is chosen; read again as the camera moves on or the world changes.
  useEffect(() => {
    if (tool !== 'inspect' || !editorReady || !dimension) return;
    const where = nearbyRegion();
    if (!where) return;
    let live = true;
    api.editor.objects(dimension, where).then(
      (list) => live && setNearby(list),
      () => live && setNearby([]),
    );
    return () => {
      live = false;
    };
  }, [tool, editorReady, dimension, cameraChunk?.[0], cameraChunk?.[1], gridRange[0], gridRange[1], historyKey]);
  // The Objects tab: what the selection holds, else what is around the camera.
  const objectsShown = tool === 'inspect' || activityTab === 'objects';
  const regionKey = region ? JSON.stringify(region) : '';
  const refreshObjects = () => {
    if (!editorReady || !dimension) return;
    const where = region ?? nearbyRegion();
    if (!where) return;
    const words = region ? 'in the selection' : 'around the camera';
    api.editor.objects(dimension, where).then(
      (list) => {
        setObjects(list);
        setObjectsWhere(words);
      },
      (e: Error) => setNotice({ text: `The objects could not be read: ${e.message}`, error: true }),
    );
  };
  useEffect(() => {
    if (objectsShown) refreshObjects();
  }, [objectsShown, editorReady, dimension, regionKey, historyKey, region ? '' : `${cameraChunk?.[0]},${cameraChunk?.[1]}`]);
  // Undo and redo change what the picked object holds: read it again.
  useEffect(() => {
    if (picked && tool === 'inspect') loadPicked(picked.key, picked.position);
  }, [historyKey]);
  // Counts are for the choices and selection they were made with.
  useEffect(() => setRemovalCounts(null), [removeChoice, regionKey, historyKey, dimension]);
  const removeOperation = (): RemoveEntitiesOperation | null =>
    region && dimension ? { name: 'Remove entities', dimension, region, kinds: null, ...removeChoice } : null;
  const countRemoval = async () => {
    const op = removeOperation();
    if (!op || busy) return;
    try {
      const counts = await track('preview', 'Count entities to remove', () => api.editor.removalCounts(op), () => ({}));
      if (counts) setRemovalCounts(counts);
    } catch (e) {
      setNotice({ text: (e as Error).message, error: true });
    }
  };
  const doRemoveEntities = () => {
    const op = removeOperation();
    if (!op || busy || !removalCounts) return;
    const total = removalCounts.reduce((n, k) => n + k.count, 0);
    const named = { ...op, name: `Remove ${total} ${total === 1 ? 'entity' : 'entities'}` };
    void run('apply', named.name, () => api.editor.removeEntities(named), () => setRemovalCounts(null));
  };
  // The kinds of tree, once something can grow one.
  const plantsTrees = tool === 'brush' ? brush.action === 'forest' || brush.action === 'tree' : mode === 'terrain';
  useEffect(() => {
    if (!plantsTrees || !ready || treeKinds.length > 0) return;
    api.editor.treeKinds().then(setTreeKinds, (e: Error) => setEditError(e.message));
  }, [plantsTrees, ready, treeKinds.length]);
  const placesFeatures = tool === 'brush' ? brush.action === 'features' || brush.action === 'feature' : mode === 'terrain';
  useEffect(() => {
    if (!placesFeatures || !ready || featureKinds.length > 0) return;
    api.editor.featureKinds().then(setFeatureKinds, (e: Error) => setEditError(e.message));
  }, [placesFeatures, ready, featureKinds.length]);
  // The items of the world's version and their pictures, for a container's slots.
  useEffect(() => {
    // A Bedrock world's items and enchantments are Bedrock's, named as Java's where Java has them.
    const table = bedrock ? 'bedrock' : world.dataVersion;
    if (tool !== 'inspect' || objectItems || !table) return;
    api.world.items(table).then(setObjectItems, () => setObjectItems([]));
    api.world.enchantments(table).then(setObjectEnchantments, () => setObjectEnchantments([]));
    api.world.mobs(table).then(setObjectMobs, () => setObjectMobs([]));
  }, [tool, world.dataVersion, bedrock]);
  const wantedIcons = (() => {
    const ids = new Set<string>(pickedView?.items.map((i) => i.id) ?? []);
    for (const e of draft) if (e.kind === 'set_item') ids.add(e.id);
    if (allItemIcons) for (const i of objectItems ?? []) ids.add(i.id);
    return [...ids].sort();
  })();
  const wantedKey = wantedIcons.join(',');
  useEffect(() => {
    if (wantedIcons.length === 0 || wantedIcons.every((id) => itemSheet?.ids.has(id))) return;
    let stale = false;
    api.world
      .itemIcons(folder, wantedIcons.slice(0, 2048))
      .then(async (drawn) => {
        if (stale || !drawn) return;
        const sheet = await drawIcons(drawn.icons, drawn.level0, drawn.size);
        if (stale) return URL.revokeObjectURL(sheet.url);
        setItemSheet({ sheet, ids: new Set(wantedIcons) });
      })
      // Without pictures the slots name their items.
      .catch(() => {});
    return () => {
      stale = true;
    };
  }, [wantedKey]);
  /** Cut-away on at the camera's height, or off. */
  const toggleCut = () => setCut((c) => (c.on ? { ...c, on: false } : { on: true, y: stats ? Math.floor(stats.camera.y) : c.y }));
  /** A tool's button: the tool, or Look again when it is the tool already, so every tool can be put down as it was taken up. */
  const toggleTool = (t: Tool) => setTool((now) => (now === t && t !== 'look' ? 'look' : t));
  const clearSelection = () => {
    setCorners(null);
    setShape(null);
    setParts([]);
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
      setBackupsAsk((n) => n + 1);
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

  /** Up or down a floor, onto the block under the cursor, or through the wall ahead, as WorldEdit moves. */
  const doMove = async (kind: MoveKind) => {
    const c = control.current?.camera();
    if (!c || phase.kind !== 'ready') return;
    const target = hover;
    if (kind === 'onto' && !target) {
      setNotice({ text: 'Point at a block to jump onto it.', error: false });
      return;
    }
    const at: Vec3 = kind === 'onto' ? (target!.block as Vec3) : kind === 'through' ? [c.x, c.y, c.z] : [c.x, c.y - EYE_HEIGHT, c.z];
    try {
      const feet = await api.viewer.move(kind, at, kind === 'through' ? forward(c.yaw, c.pitch) : undefined);
      if (!feet) {
        setNotice({ text: MOVE_NOWHERE[kind], error: false });
        return;
      }
      // Up and down keep the camera where it is across; the others go to the middle of the block.
      const across = kind === 'up' || kind === 'down' ? [c.x, c.z] : [feet[0], feet[2]];
      control.current?.goTo([across[0]!, feet[1] + EYE_HEIGHT, across[1]!]);
      setNotice(null);
    } catch (e) {
      setNotice({ text: `Could not move: ${(e as Error).message}`, error: true });
    }
  };

  // Shortcuts, as the prototype lists them; never while typing or looking around.
  const shortcuts = useRef<(e: KeyboardEvent) => void>(() => {});
  shortcuts.current = (e: KeyboardEvent) => {
    if (confirmDiscard || libraryOpen || dataOpen || chunkOpen || confirmLeave || shortcutsOpen) return;
    if (e.key === 'F1') {
      e.preventDefault();
      if (document.pointerLockElement) document.exitPointerLock();
      setShortcutsOpen(true);
      return;
    }
    const target = e.target as HTMLElement | null;
    const typing = isTyping(target);
    const ctrl = e.ctrlKey || e.metaKey;
    // Done with a field, Escape gives the keyboard back to the view.
    if (typing && e.key === 'Escape' && !e.defaultPrevented && target!.tagName !== 'SELECT' && target!.closest('.world-view-work') && !target!.closest('[role="dialog"]')) {
      e.preventDefault();
      canvas.current?.focus({ focusVisible: false } as FocusOptions);
      return;
    }
    if (e.defaultPrevented) return;
    if (pointing && e.key === 'Escape') {
      e.preventDefault();
      stopPointing();
      return;
    }
    // The hotbar's keys work while flying too, as in the game.
    const slot = slotForKey(e.key);
    if (slot !== null && usesBlocks && !typing && !ctrl && !e.altKey) {
      e.preventDefault();
      selectSlot(slot);
      return;
    }
    // Moves work while flying too.
    const move: MoveKind | null =
      typing || ctrl || e.altKey ? null : ({ e: 'up', q: 'down', j: e.shiftKey ? 'through' : 'onto' } as Record<string, MoveKind>)[e.key.toLowerCase()] ?? null;
    if (move) {
      e.preventDefault();
      void doMove(move);
      return;
    }
    // A click is waited for: the tools' keys wait too.
    if (pointing) return;
    if (document.pointerLockElement) {
      // A tool's key while flying lets the mouse go and takes the tool, so
      // nobody has to know Esc first; the view's own toggles keep flying.
      const letter = e.key.length === 1 && /[a-z]/i.test(e.key) ? e.key.toLowerCase() : '';
      if (ctrl || e.altKey || !letter || 'wasd'.includes(letter)) return;
      const viewToggle = letter === 'c' || letter === 'x' || (letter === 'm' && e.shiftKey);
      if (!viewToggle) document.exitPointerLock();
    }
    if (ctrl && e.key === 'Enter') {
      e.preventDefault();
      doApply();
      return;
    }
    if (typing) return;
    const key = e.key.toLowerCase();
    if (ctrl && key === 'z' && !e.shiftKey) doUndo();
    else if (ctrl && (key === 'y' || (key === 'z' && e.shiftKey))) doRedo();
    else if (ctrl && key === 's' && e.shiftKey) {
      if (clipboard) void doSaveStructure();
      else sayOverView('Nothing to save as a file: copy a selection with Ctrl+C first.');
    }
    else if (ctrl && key === 's') void doSave();
    else if (ctrl && key === 'o') setLibraryOpen(editorReady);
    else if ((ctrl && key === 'c') || (ctrl && key === 'x')) {
      if (region && bounds) void doCopy(key === 'x');
      else sayOverView(`Nothing to ${key === 'x' ? 'cut' : 'copy'}: ${SELECT_FIRST}`);
    } else if (ctrl && key === 'v') {
      if (clipboard) startPaste();
      else sayOverView('Nothing to paste: copy a selection with Ctrl+C first, or open the schematic library with Ctrl+O.');
    }
    else if (ctrl && key === 'g') {
      setActivityTab('places');
      // Once the tab is drawn.
      requestAnimationFrame(() => goToRef.current?.focus());
    } else if (ctrl && key === 'f') {
      setActivityTab('find');
      requestAnimationFrame(() => findRef.current?.focus());
    } else if (ctrl && key === 'd') bookmarkHere();
    else if (held && !e.shiftKey && !(held.what !== 'selection' && e.altKey) && !usesArrows(target) && keyDirection(e.key, yawRef.current)) {
      // Arrows move what is held a block. With Ctrl a selection's face that way grows, with Alt it shrinks; what only
      // moves goes ten blocks with Ctrl. (Not Shift: on its own it sinks the camera.) Fields, lists and grids keep their arrows.
      const d = keyDirection(e.key, yawRef.current)!;
      const face: Face = { axis: d.axis, side: d.sign };
      if (held.resize && (ctrl || e.altKey)) held.resize(resizeBox(held.box, face, ctrl ? 1 : -1));
      else held.move([0, 1, 2].map((i) => (i === d.axis ? d.sign * (ctrl ? 10 : 1) : 0)) as Vec3);
    } else if (e.key === 'Enter' && held && held.what !== 'selection' && (target === canvas.current || target === document.body)) doApply();
    else if (ctrl || e.altKey) return;
    else if (tool === 'brush' && (e.key === ']' || e.key === '[')) setBrush((b) => ({ ...b, radius: nextRadius(b.radius, e.key === ']' ? 1 : -1) }));
    else if (mode === 'paste' && e.key === ']') turn(1);
    else if (mode === 'paste' && e.key === '[') turn(-1);
    else if (key === 'b') setTool('select');
    else if (key === 'l' && !e.shiftKey) setTool('look');
    else if (key === 'o') setTool('lasso');
    else if (key === 'm' && e.shiftKey) setMapOpen((o) => !o);
    else if (key === 'm') setTool('wand');
    else if (key === 'c') setChunkGrid((g) => !g);
    else if (key === 'x') toggleCut();
    else if (key === 'p' && e.shiftKey) chooseMode('place');
    else if (key === 'p') setTool('pencil');
    else if (key === 'u') setTool('brush');
    else if (key === 'i' && e.shiftKey) setTool('ruler');
    else if (key === 'i') setTool('inspect');
    else if (e.key === 'Escape' && tool === 'inspect' && picked) closePicked();
    else if (key === 'h' && e.shiftKey) chooseMode('hollow');
    else if (key === 'n' && e.shiftKey) chooseMode('naturalize');
    else if (key === 'l' && e.shiftKey) chooseMode('fluids');
    else if (e.key === 'Delete' && e.shiftKey) chooseMode('delete');
    else if (e.key === 'Delete') {
      if (!region || !bounds) sayOverView(`Nothing to delete: ${SELECT_FIRST}`);
      else if (globalProblem) sayOverView(globalProblem);
      else doDeleteBlocks();
    }
    else if (key === 'r' && e.shiftKey) chooseMode('restore');
    else if (key === 'h') setTool('shape');
    else if (key === 'n') setTool('line');
    else if (key === 'f' && e.shiftKey) chooseMode('fill');
    else if (key === 'r' && !e.shiftKey) chooseMode('replace');
    else if (key === 'g' && e.shiftKey) chooseMode('terrain');
    else if (key === 'g') chooseMode('smooth');
    else if (key === 'k') chooseMode(e.shiftKey ? 'revolve' : 'stack');
    else if (key === 't') chooseMode(e.shiftKey ? 'formula' : 'overlay');
    else if (key === 'y') chooseMode(e.shiftKey ? 'script' : 'biome');
    else if (key === 'v') chooseMode('move');
    else if (e.key === 'Backspace' && tool === 'lasso' && shape && shape.kind !== 'wand') setShape(lassoUndo(shape));
    else if (e.key === 'Backspace' && tool === 'line' && linePoints.length > 0) setLinePoints(linePoints.slice(0, -1));
    // Before the selection, Esc puts back what was placed or moved of it.
    else if (e.key === 'Escape' && held?.what === 'paste') setPasteAt(null);
    else if (e.key === 'Escape' && held?.what === 'move' && moveBy.some((v) => v !== 0)) setMoveBy([0, 0, 0]);
    // Esc lets go of what is under way first: the points, the place, the measure, the selection; then of the tool.
    else if (e.key === 'Escape' && tool === 'line' && linePoints.length > 0) setLinePoints([]);
    else if (e.key === 'Escape' && tool === 'shape' && shapeAt) setShapeAt(null);
    else if (e.key === 'Escape' && tool === 'ruler' && measure) setMeasure(null);
    else if (e.key === 'Escape' && (tool === 'select' || tool === 'lasso' || tool === 'wand') && (corners || shape || parts.length > 0)) clearSelection();
    else if (e.key === 'Escape' && tool !== 'look') setTool('look');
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
    const velocity: [number, number, number] = [0, 0, 0];
    /** The camera's height when Shift went down alone: a shortcut such as Shift+F takes back the sinking Shift began. */
    let sinkFrom: { y: number; at: number } | null = null;
    let overCanvas = false;
    // The cursor over the canvas in normalised device coordinates, while the pointer is free.
    let cursor: [number, number] | null = null;

    const stopProgress = api.viewer.onProgress((progress) => {
      if (!disposed) setPhase({ kind: 'loading', message: `Getting the game files for ${progress.version}`, progress });
    });

    const start = async () => {
      setPhase({ kind: 'loading', message: 'Opening the world...' });
      const at = pendingStart.current?.dimension === dimension ? pendingStart.current : null;
      const info = await api.viewer.open(folder, dimension, at?.position);
      if (disposed) return;
      // Used once: switching dimensions and back starts as usual.
      pendingStart.current = null;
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
      if (at) {
        camera.yaw = at.yaw;
        camera.pitch = at.pitch;
      } else if (info.yaw !== undefined) {
        camera.yaw = info.yaw;
      }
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
      /** The schematic library's pictures are drawn on a canvas of their own, made on first use. */
      let pictureContext: GPUCanvasContext | null = null;
      let pictureProbe: OffscreenCanvasRenderingContext2D | null = null;
      // The columns the view streams, asked for and kept while within reach.
      // Chunk positions as numbers, not strings, so the sets cost no garbage.
      const OFFSET = 2 ** 21;
      const columnKey = (x: number, z: number) => (x + OFFSET) * 2 ** 22 + (z + OFFSET);
      const keyX = (key: number) => Math.floor(key / 2 ** 22) - OFFSET;
      const keyZ = (key: number) => (key % 2 ** 22) - OFFSET;
      const requested = new Set<number>();
      /**
       * Meshes changed columns again. Judged by what the view streams, not by
       * what is on the GPU: a column with nothing to draw (a deleted chunk)
       * has no mesh there, and undoing the delete must still draw it.
       */
      const redraw = (columns: [number, number][]) => {
        const wanted = columns.filter(([x, z]) => requested.has(columnKey(x, z)));
        for (let i = 0; i < wanted.length; i += BATCH) {
          const batch = wanted.slice(i, i + BATCH);
          api.viewer
            .mesh(batch.flat())
            .then((bytes) => {
              if (!disposed) for (const column of parseBatch(bytes)) if (requested.has(columnKey(column.x, column.z))) drawn.upload(column);
            })
            .catch((e: Error) => !disposed && setPhase({ kind: 'error', message: e.message }));
        }
      };
      control.current = {
        setSelection: (box) => drawn.setSelection(box, SELECTION_COLOR),
        setPasteBox: (box) => drawn.setBox('paste', box, PASTE_COLOR),
        setLines: (kind, lines, color) => {
          const { origin, data } = linesRelative(lines ?? []);
          drawn.setLines(kind, lines && lines.length > 0 ? true : null, origin, data, color);
        },
        setGhost: (bytes, at) => (bytes ? drawn.setGhost(parseBatch(bytes), at) : drawn.clearGhost()),
        moveGhost: (at) => drawn.moveGhost(at),
        redraw,
        redrawAll: () => redraw([...requested].map((key) => [keyX(key), keyZ(key)])),
        goTo: (position, yaw, pitch) => {
          [camera.x, camera.y, camera.z] = position;
          if (yaw !== undefined) camera.yaw = yaw;
          if (pitch !== undefined) camera.pitch = pitch;
          velocity.fill(0);
        },
        setCut: (y) => drawn.setCut(y),
        camera: () => ({ ...camera }),
        drawStructure: (preview) => {
          if (!pictureContext) {
            const canvas = document.createElement('canvas');
            canvas.width = PICTURE_WIDTH;
            canvas.height = PICTURE_HEIGHT;
            pictureContext = drawn.mapContext(canvas);
          }
          const context = pictureContext;
          if (!context || !preview.mesh) return Promise.resolve(null);
          // Framed on its blocks, not the air the file may hold around them;
          // then measured and drawn again, cropped to what shows.
          const c = preview.content ?? [0, 0, 0, ...preview.size];
          const columns = parseBatch(preview.mesh);
          const canvas = context.canvas as HTMLCanvasElement;
          const ground = PICTURE_BACKGROUND.map((v) => Math.round(v * 255)) as [number, number, number];
          drawn.renderStill(context, PICTURE_WIDTH, PICTURE_HEIGHT, columns, [c[0], c[1], c[2]], [c[3], c[4], c[5]], PICTURE_BACKGROUND);
          // Read in the same task as the draw, before the canvas presents and clears.
          pictureProbe ??= new OffscreenCanvas(PICTURE_WIDTH, PICTURE_HEIGHT).getContext('2d', { willReadFrequently: true });
          if (pictureProbe) {
            pictureProbe.clearRect(0, 0, PICTURE_WIDTH, PICTURE_HEIGHT);
            pictureProbe.drawImage(canvas, 0, 0);
            const crop = drawnBounds(pictureProbe.getImageData(0, 0, PICTURE_WIDTH, PICTURE_HEIGHT).data, PICTURE_WIDTH, PICTURE_HEIGHT, ground);
            if (crop) drawn.renderStill(context, PICTURE_WIDTH, PICTURE_HEIGHT, columns, [c[0], c[1], c[2]], [c[3], c[4], c[5]], PICTURE_BACKGROUND, crop);
          }
          return new Promise((resolve) => canvas.toBlob(resolve, 'image/png'));
        },
      };
      overlaysRef.current();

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
      let lastMap = 0;
      let mapContext: GPUCanvasContext | null = null;
      const tick = (now: number) => {
        if (disposed || !renderer) return;
        const dt = Math.min(0.1, (now - last) / 1000);
        last = now;
        // Flight as in the game's creative mode: it speeds up to the wanted
        // velocity and glides to a stop when the keys are let go.
        const boost = keys.has('ControlLeft') || keys.has('ControlRight') ? SPRINT : 1;
        const [fx, , fz] = forward(camera.yaw, 0);
        let wx = 0;
        let wz = 0;
        if (keys.has('KeyW')) [wx, wz] = [wx + fx, wz + fz];
        if (keys.has('KeyS')) [wx, wz] = [wx - fx, wz - fz];
        if (keys.has('KeyA')) [wx, wz] = [wx + fz, wz - fx];
        if (keys.has('KeyD')) [wx, wz] = [wx - fz, wz + fx];
        const flat = Math.hypot(wx, wz) || 1;
        const up = (keys.has('Space') ? 1 : 0) - (keys.has('ShiftLeft') || keys.has('ShiftRight') ? 1 : 0);
        const speed = flySpeedRef.current;
        const wanted = [(wx / flat) * speed * boost, up * speed * boost, (wz / flat) * speed * boost];
        for (let i = 0; i < 3; i++) {
          const rate = wanted[i] !== 0 ? ACCELERATE : GLIDE;
          velocity[i]! += (wanted[i]! - velocity[i]!) * (1 - Math.exp(-rate * dt));
          if (wanted[i] === 0 && Math.abs(velocity[i]!) < 0.01) velocity[i] = 0;
        }
        camera.x += velocity[0] * dt;
        camera.y += velocity[1] * dt;
        camera.z += velocity[2] * dt;
        yawRef.current = camera.yaw;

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
        // The open map, a few times a second: the loaded land around the camera from above.
        const map = mapState.current;
        const mapElement = mapCanvas.current;
        if (map.open && mapElement && now - lastMap >= MAP_INTERVAL) {
          lastMap = now;
          if (mapContext?.canvas !== mapElement) mapContext = renderer.mapContext(mapElement);
          const mw = Math.max(1, Math.round(mapElement.clientWidth * ratio));
          const mh = Math.max(1, Math.round(mapElement.clientHeight * ratio));
          if (mapElement.width !== mw || mapElement.height !== mh) {
            mapElement.width = mw;
            mapElement.height = mh;
          }
          if (mapContext) mapElement.dataset.columns = String(renderer.renderMap(mapContext, mw, mh, [camera.x, camera.z], map.span, map.cut));
          // The biome layer, its cells placed where they lie around the camera now.
          const overlay = biomeCanvas.current;
          const cells = biomeImage.current;
          if (overlay) {
            if (overlay.width !== mw || overlay.height !== mh) {
              overlay.width = mw;
              overlay.height = mh;
            }
            const g = overlay.getContext('2d')!;
            g.clearRect(0, 0, mw, mh);
            if (map.biomes && cells) {
              const scale = mw / map.span;
              g.imageSmoothingEnabled = false;
              g.drawImage(cells.image, (cells.x0 - (camera.x - map.span / 2)) * scale, (cells.z0 - (camera.z - (map.span / 2) * (mh / mw))) * scale, cells.w * cells.step * scale, cells.h * cells.step * scale);
              overlay.dataset.drawn = '1';
            } else overlay.dataset.drawn = '0';
          }
          const centre = biomeCentre.current;
          if (map.biomes && centre && Math.max(Math.abs(camera.x - centre.x), Math.abs(camera.z - centre.z)) > map.span / 4) {
            biomeCentre.current = null;
            setBiomeAsk((n) => n + 1);
          }
        }
        // The camera's marker turns with it: the view's yaw grows towards the west, counterclockwise from above.
        if (mapMarker.current) mapMarker.current.style.transform = `translate(-50%, -50%) rotate(${-camera.yaw}rad)`;
        fpsFrames += 1;
        if (now - fpsTime >= 500) {
          fps = (fpsFrames * 1000) / (now - fpsTime);
          fpsFrames = 0;
          fpsTime = now;
          setStats({ ...frameStats, fps, camera: { ...camera }, speed: flySpeedRef.current, pending });
        }
        frame = requestAnimationFrame(tick);
      };
      frame = requestAnimationFrame(tick);
    };

    // Flying keys work whenever the view is in use: looking around, the
    // pointer over it, or the view focused; never while typing in a field.
    const onKey = (down: boolean) => (e: KeyboardEvent) => {
      const locked = document.pointerLockElement === element;
      // The hint promises Esc lets go; do not depend on the host doing it.
      if (locked && down && e.code === 'Escape') {
        e.preventDefault();
        document.exitPointerLock();
        return;
      }
      const shift = (code: string) => code === 'ShiftLeft' || code === 'ShiftRight';
      if (!down) {
        keys.delete(e.code);
        if (shift(e.code) && !keys.has('ShiftLeft') && !keys.has('ShiftRight')) sinkFrom = null;
        return;
      }
      const target = e.target as HTMLElement | null;
      const typing = target?.tagName === 'INPUT' || target?.tagName === 'TEXTAREA' || target?.tagName === 'SELECT';
      const active = locked || dragLook || overCanvas || document.activeElement === element;
      // Shift with another key is a shortcut, such as Shift+F: it stops sinking, and the camera goes back to
      // the height it had when Shift went down, as if Shift had never flown it.
      if (!FLY_KEYS.has(e.code)) {
        if (sinkFrom && e.timeStamp - sinkFrom.at < SHORTCUT_MS && (keys.has('ShiftLeft') || keys.has('ShiftRight'))) {
          camera.y = sinkFrom.y;
          velocity[1] = 0;
        }
        sinkFrom = null;
        keys.delete('ShiftLeft');
        keys.delete('ShiftRight');
      }
      if (!active || typing || !FLY_KEYS.has(e.code) || e.altKey) return;
      // Shift going down with nothing else flying may yet be a shortcut's; another flying key makes it flight.
      if (shift(e.code)) {
        if (!keys.has('ShiftLeft') && !keys.has('ShiftRight') && keys.size === 0) sinkFrom = { y: camera.y, at: e.timeStamp };
      } else sinkFrom = null;
      // Ctrl+S saves while the pointer is free; flying backwards fast waits for the look-around.
      if (!locked && (e.ctrlKey || e.metaKey) && e.code === 'KeyS') return;
      keys.add(e.code);
      if (e.code !== 'ShiftLeft' && e.code !== 'ShiftRight' && e.code !== 'ControlLeft' && e.code !== 'ControlRight') e.preventDefault();
    };
    const keyDown = onKey(true);
    const keyUp = onKey(false);
    // Holding the right button looks around without capturing the pointer.
    let dragLook = false;
    // Dragging a face of the selection: which face, where the drag began, what was held then, and whether Ctrl moves the whole box.
    let faceDrag: { face: Face; start: Vec3; held: Held; whole: boolean; x: number; y: number; moved: boolean } | null = null;
    let swallowClick = false;
    let grabbed: Face | null = null;
    const pointerRay = (e: MouseEvent): [number, number, number] => {
      const rect = element.getBoundingClientRect();
      const aspect = element.width / Math.max(1, element.height);
      return rayThrough(camera.yaw, camera.pitch, FOV, aspect, ((e.clientX - rect.left) / rect.width) * 2 - 1, 1 - ((e.clientY - rect.top) / rect.height) * 2);
    };
    const setGrabbed = (face: Face | null) => {
      if (face?.axis === grabbed?.axis && face?.side === grabbed?.side) return;
      grabbed = face;
      setGrab(face);
    };
    const onMouse = (e: MouseEvent) => {
      if (faceDrag) {
        const d = faceDrag;
        if (Math.abs(e.clientX - d.x) + Math.abs(e.clientY - d.y) > 3) d.moved = true;
        if (!d.moved) return;
        const eye: Vec3 = [camera.x, camera.y, camera.z];
        // What only moves follows the pointer within the side held; Ctrl pushes or pulls it.
        if (!d.whole && !d.held.resize) {
          const to = dragWithin(d.face.axis, d.start, eye, pointerRay(e));
          if (to) d.held.move(to.map(Math.round) as Vec3);
          return;
        }
        const blocks = Math.round(dragAlong(d.face.axis, d.start, eye, pointerRay(e)));
        if (d.held.resize && !d.whole) d.held.resize(resizeBox(d.held.box, d.face, blocks));
        else d.held.move([0, 1, 2].map((i) => (i === d.face.axis ? blocks : 0)) as Vec3);
        return;
      }
      if (!dragLook && document.pointerLockElement !== element) {
        const h = heldRef.current;
        setGrabbed(h ? (rayBox([camera.x, camera.y, camera.z], pointerRay(e), h.box)?.face ?? null) : null);
      }
      if (dragLook) {
        camera.yaw -= e.movementX * 0.0025;
        camera.pitch = Math.max(-1.55, Math.min(1.55, camera.pitch - e.movementY * 0.0025));
      }
      if (stroke) strokeTo(e);
      if (boxDrag) {
        if (!boxDrag.moved && Math.abs(e.clientX - boxDrag.x) + Math.abs(e.clientY - boxDrag.y) > 3) boxDrag.moved = true;
        if (boxDrag.moved) boxTo(boxDrag, e);
      }
      if (document.pointerLockElement !== element) {
        const rect = element.getBoundingClientRect();
        const inside = e.clientX >= rect.left && e.clientX < rect.right && e.clientY >= rect.top && e.clientY < rect.bottom;
        cursor = inside ? [((e.clientX - rect.left) / rect.width) * 2 - 1, 1 - ((e.clientY - rect.top) / rect.height) * 2] : null;
        overCanvas = inside;
        return;
      }
      camera.yaw -= e.movementX * 0.0025;
      camera.pitch = Math.max(-1.55, Math.min(1.55, camera.pitch - e.movementY * 0.0025));
    };
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      // A step of the speeds offered, as the game's spectator mode does; said over the view.
      if (e.deltaY === 0) return;
      // With Ctrl and the brush in hand, its size, as in painting programs.
      if (e.ctrlKey && toolRef.current === 'brush' && document.pointerLockElement !== element) setBrush((b) => ({ ...b, radius: nextRadius(b.radius, e.deltaY < 0 ? 1 : -1) }));
      else setFlySpeedRef.current(stepSpeed(flySpeedRef.current, e.deltaY < 0 ? 1 : -1), true);
    };
    const onLeave = () => {
      cursor = null;
      overCanvas = false;
      if (!faceDrag) setGrabbed(null);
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
    const clickDirection = (e: MouseEvent) => {
      const locked = document.pointerLockElement === element;
      const rect = element.getBoundingClientRect();
      const aspect = element.width / Math.max(1, element.height);
      return locked
        ? forward(camera.yaw, camera.pitch)
        : rayThrough(camera.yaw, camera.pitch, FOV, aspect, ((e.clientX - rect.left) / rect.width) * 2 - 1, 1 - ((e.clientY - rect.top) / rect.height) * 2);
    };
    const pickAtClick = (e: MouseEvent): Promise<PickHit | null> =>
      api.viewer.pick([camera.x, camera.y, camera.z], clickDirection(e), distanceRef.current * 16, false);
    const onClick = (e: MouseEvent) => {
      if (swallowClick) {
        swallowClick = false;
        return;
      }
      const t = toolRef.current;
      if (pointingRef.current) {
        pickAtClick(e)
          .then((hit) => !disposed && hit && clickRef.current(hit))
          .catch((err: Error) => !disposed && setPhase({ kind: 'error', message: err.message }));
        return;
      }
      // The pencil and the brush work on press, drag and release, not on clicks.
      if (PAINTING(t)) return;
      if (t === 'inspect') {
        const origin: Vec3 = [camera.x, camera.y, camera.z];
        const direction = clickDirection(e);
        api.viewer
          .pick(origin, direction, distanceRef.current * 16, false)
          .then((hit) => !disposed && inspectRef.current(origin, direction, hit))
          .catch((err: Error) => !disposed && setPhase({ kind: 'error', message: err.message }));
        return;
      }
      if (t !== 'look') {
        pickAtClick(e)
          .then((hit) => !disposed && hit && clickRef.current(hit))
          .catch((err: Error) => !disposed && setPhase({ kind: 'error', message: err.message }));
        return;
      }
      // Chromium refuses a lock right after one was let go; the hint stays and a later click works.
      if (document.pointerLockElement !== element) element.requestPointerLock().catch(() => {});
    };

    // A stroke: the blocks the cursor passes over while the left button is
    // held, picked one at a time (the latest move waits for the pick before
    // it), drawn as it grows, and one operation once the button is let go.
    // While held, the stroke shows every block it will change: the outer
    // surface of what the tip has covered, grown with each block passed over.
    // A tree, a heightmap or a stamp acts at one place: its tip shows there.
    let stroke: { points: Vec3[]; picking: boolean; next: MouseEvent | null; ending: boolean; cover: StrokeCover | null } | null = null;
    const drawStroke = (s: NonNullable<typeof stroke>, added: Vec3 | null) => {
      if (s.cover && added) s.cover.add(added);
      const lines = s.cover && s.cover.blocks.length <= STROKE_OUTLINE_MAX ? surfaceLines(s.cover) : s.points.length > 1 ? strokeLines(s.points) : tipLines(s.points[0]!, DEFAULT_BRUSH, true);
      control.current?.setLines('stroke', lines, STROKE_COLOR);
    };
    const finishStroke = () => {
      const points = stroke?.points ?? [];
      stroke = null;
      void strokeRef.current(points);
    };
    const strokeTo = (e: MouseEvent) => {
      const s = stroke;
      if (!s) return;
      if (s.picking) {
        s.next = e;
        return;
      }
      s.picking = true;
      pickAtClick(e)
        .then((hit) => {
          if (disposed || !hit || stroke !== s) return;
          const before = s.points.length;
          s.points = addPoint(s.points, tipAt([...hit.block] as Vec3, hit.face, brushRef.current.action === 'tree' ? 'on' : brushRef.current.place));
          drawStroke(s, s.points.length > before ? s.points[s.points.length - 1]! : null);
        })
        .catch((err: Error) => !disposed && setPhase({ kind: 'error', message: err.message }))
        .finally(() => {
          s.picking = false;
          if (stroke !== s) return;
          const next = s.next;
          s.next = null;
          if (next) strokeTo(next);
          else if (s.ending) finishStroke();
        });
    };
    // Box select by dragging, as selection works elsewhere: pressed on one block and let go on
    // another, the box between them, following the cursor while the button is held. A press let go
    // where it was is a click, and the two-click way still picks a corner at a time.
    let boxDrag: { x: number; y: number; a: Vec3 | null; moved: boolean; picking: boolean; next: MouseEvent | null } | null = null;
    const boxTo = (d: NonNullable<typeof boxDrag>, e: MouseEvent) => {
      // Until the pressed block is known, and while a pick is under way, only the latest move waits.
      if (!d.a || d.picking) {
        d.next = e;
        return;
      }
      d.picking = true;
      pickAtClick(e)
        .then((hit) => !disposed && hit && boxDragRef.current.set(d.a!, [...hit.block] as Vec3))
        .catch((err: Error) => !disposed && setPhase({ kind: 'error', message: err.message }))
        .finally(() => {
          d.picking = false;
          const next = d.next;
          d.next = null;
          if (next) boxTo(d, next);
        });
    };

    let rightPress: { x: number; y: number; at: number } | null = null;
    const onDown = (e: MouseEvent) => {
      // Focus for the movement keys, without the keyboard focus ring a click does not call for.
      element.focus({ focusVisible: false } as FocusOptions);
      // A press starts afresh: a drag let go outside the view left no click to swallow.
      swallowClick = false;
      const h = heldRef.current;
      if (e.button === 0 && h && document.pointerLockElement !== element) {
        const hit = rayBox([camera.x, camera.y, camera.z], pointerRay(e), h.box);
        if (hit) {
          faceDrag = { face: hit.face, start: hit.point, held: h, whole: e.ctrlKey || e.metaKey, x: e.clientX, y: e.clientY, moved: false };
          return;
        }
      }
      if (e.button === 0 && document.pointerLockElement !== element && boxDragRef.current.allowed()) {
        const d = { x: e.clientX, y: e.clientY, a: null, moved: false, picking: false, next: null } as NonNullable<typeof boxDrag>;
        boxDrag = d;
        pickAtClick(e)
          .then((hit) => {
            if (disposed || !hit) return;
            d.a = [...hit.block] as Vec3;
            const next = d.next;
            d.next = null;
            if (next) boxTo(d, next);
          })
          .catch((err: Error) => !disposed && setPhase({ kind: 'error', message: err.message }));
      }
      if (e.button === 0 && PAINTING(toolRef.current) && !pointingRef.current && document.pointerLockElement !== element && paintableRef.current && !stroke) {
        const pencil = toolRef.current === 'pencil';
        const once = !pencil && ['tree', 'heightmap', 'clipboard'].includes(brushRef.current.action);
        stroke = { points: [], picking: false, next: null, ending: false, cover: once ? null : new StrokeCover(brushRef.current, pencil) };
        strokeTo(e);
      }
      if (e.button === 2) {
        dragLook = true;
        rightPress = { x: e.clientX, y: e.clientY, at: performance.now() };
      }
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
      if (e.button === 0 && faceDrag) {
        // A drag is not a click: the box keeps its corners.
        swallowClick = faceDrag.moved;
        faceDrag = null;
      }
      if (e.button === 0 && boxDrag) {
        // A drag made the box, ending where the button was let go; the click that follows is not a corner.
        if (boxDrag.moved) {
          boxTo(boxDrag, e);
          swallowClick = true;
        }
        boxDrag = null;
      }
      if (e.button === 2) dragLook = false;
      if (e.button === 0 && stroke) {
        stroke.ending = true;
        if (!stroke.picking) finishStroke();
      }
    };
    // A right click without a drag opens the view's commands for the block under the cursor; a right drag looks around.
    const onMenu = (e: MouseEvent) => {
      e.preventDefault();
      const press = rightPress;
      rightPress = null;
      if (!press || document.pointerLockElement === element) return;
      if (Math.hypot(e.clientX - press.x, e.clientY - press.y) > 5 || performance.now() - press.at > 700) return;
      pickAtClick(e)
        .then((hit) => !disposed && viewMenuRef.current(e, hit))
        .catch((err: Error) => !disposed && setPhase({ kind: 'error', message: err.message }));
    };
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
        <button className="button quiet world-view-back" onClick={() => (dataPending + chunkPending > 0 ? setConfirmLeave(true) : onClose())}>
          <Icon name="arrowLeft" />
          Library
        </button>
        <span className="world-view-name" title={name}>
          {name}
        </span>
        <Choice
          label="Dimension"
          value={dimension}
          onChange={setDimension}
          options={DIMENSIONS.map((d) => {
            const off = d.chunks(world) === 0;
            return { value: d.id, text: d.label, off, title: off ? `${name} has no chunks in the ${d.label} yet` : `${formatCount(d.chunks(world))} chunks` };
          })}
        />
        <label className="world-view-distance" title="Flying speed: how fast W A S D fly. The mouse wheel over the view changes it a step at a time; Ctrl held flies twice as fast.">
          <span className="world-view-label">Flying speed</span>
          <select className="select" aria-label="Flying speed" value={flySpeed} onChange={(e) => setFlySpeed(Number(e.target.value))}>
            {FLY_SPEEDS.map((s) => (
              <option key={s} value={s}>
                {s} blocks/s
              </option>
            ))}
          </select>
        </label>
        <label className="world-view-distance" title="View distance: how far around the camera chunks are drawn">
          <span className="world-view-label">View distance</span>
          <select className="select" aria-label="View distance" value={distance} onChange={(e) => setDistance(Number(e.target.value))}>
            {VIEW_DISTANCES.map((d) => (
              <option key={d} value={d}>
                {d} chunks
              </option>
            ))}
          </select>
        </label>
        {bedrock && (
          <span className="badge" title={`Cubit reads and writes Bedrock worlds exactly and draws their blocks with the Java ${viewing?.assets[0] ?? ''} game files; what is pasted from Java worlds is converted to Bedrock's.`}>
            Bedrock {world.version ?? ''}
          </span>
        )}
        {readsOnly(world) && (
          <span className="badge" title="A world from before 1.2, shown as the game upgrades it and drawn with the 1.13.2 game files. Looking, copying, counting, finding, exporting and converting to Bedrock work; Cubit does not change the world itself. Minecraft 1.2 to 1.12 convert its files when they open it, and Cubit can edit it from then on.">
            Before 1.2, read only
          </span>
        )}
        {world.era && (
          <span className="badge" title={`A world of Minecraft ${world.era}: shown by the block names of 1.13.2 and drawn with its game files, and saved the way Minecraft ${world.era} keeps it. What ${world.era} does not have is left out of an edit and named.`}>
            Minecraft {world.era}
          </span>
        )}
        <button className="button world-view-page" onClick={openData} title={bedrock ? "The world's settings, game rules and players: game mode, difficulty, spawn, time, weather" : "The world's settings and game rules: game mode, difficulty, spawn, time, weather"}>
          <Icon name="worldData" />
          <span className="world-view-label">World data</span>
          {dataPending > 0 && <span className="badge warning">{dataPending} not saved</span>}
        </button>
        <button
          className="button world-view-page"
          onClick={openChunk}
          aria-disabled={!dimension}
          title={bedrock ? "Everything the game stores of the camera's chunk: its blocks by section, its block data, its mobs and items and its own records" : "Everything the game stores of the camera's chunk: its tags, its blocks by section, its mobs and items and its points of interest"}
        >
          <Icon name="chunk" />
          <span className="world-view-label">Chunk data</span>
          {chunkPending > 0 && <span className="badge warning">{chunkPending} waiting</span>}
        </button>
        <div className="world-view-edit-state">
          {runningJob?.kind === 'save' ? (
            <span className="badge" role="status" title={progressText(runningJob) || undefined} data-save-progress>
              {saveBadge(runningJob) ?? 'Saving'}
            </span>
          ) : (
            <span className={`badge${staged > 0 ? ' warning' : ''}`}>{staged === 0 ? 'No unsaved changes' : `${staged} unsaved ${staged === 1 ? 'change' : 'changes'}`}</span>
          )}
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
        <ToolButton icon="look" label="Look" keys="L" detail={LOOK_DETAIL} pressed={tool === 'look'} onClick={() => toggleTool('look')} />
        <ToolButton icon="box" label="Box select" keys="B" pressed={tool === 'select'} onClick={() => toggleTool('select')} />
        <ToolButton icon="lasso" label="Lasso" keys="O" detail="Takes the columns inside the corners, from the lowest block clicked to the highest, or the convex hull of the corners." pressed={tool === 'lasso'} onClick={() => toggleTool('lasso')} />
        <ToolButton icon="wand" label="Magic wand" keys="M" pressed={tool === 'wand'} onClick={() => toggleTool('wand')} />
        <ToolButton icon="inspect" label="Inspect" keys="I" detail="Click a chest, sign, spawner or mob to edit its data; entities show as outlined boxes." pressed={tool === 'inspect'} onClick={() => toggleTool('inspect')} />
        <span className="world-view-tools-sep" />
        <ToolButton icon="fill" label="Fill" keys="Shift+F" pressed={!inspectsTool && mode === 'fill'} onClick={() => chooseMode('fill')} />
        <ToolButton icon="replace" label="Replace" keys="R" pressed={!inspectsTool && mode === 'replace'} onClick={() => chooseMode('replace')} />
        <ToolButton icon="smooth" label="Smooth" keys="G" pressed={!inspectsTool && mode === 'smooth'} onClick={() => chooseMode('smooth')} />
        <ToolButton icon="overlay" label="Overlay" keys="T" detail="Lays blocks on top of the ground in the selection." pressed={!inspectsTool && mode === 'overlay'} onClick={() => chooseMode('overlay')} />
        <ToolButton icon="hollow" label="Hollow" keys="Shift+H" detail="Empties what the solid blocks in the selection enclose, keeping a shell." pressed={!inspectsTool && mode === 'hollow'} onClick={() => chooseMode('hollow')} />
        <ToolButton icon="naturalize" label="Naturalize" keys="Shift+N" detail="Makes the grass, dirt and stone of the selection as the ground is: grass, three of dirt, stone." pressed={!inspectsTool && mode === 'naturalize'} onClick={() => chooseMode('naturalize')} />
        <ToolButton icon="fluids" label="Fluids" keys="Shift+L" detail="Drains the water or lava of the selection, or settles flowing water and lava into sources." pressed={!inspectsTool && mode === 'fluids'} onClick={() => chooseMode('fluids')} />
        <ToolButton icon="deleteChunks" label="Delete chunks" keys="Shift+Del" detail="Deletes the chunks the selection reaches, or every chunk outside it, whole, for the game to make anew." pressed={!inspectsTool && mode === 'delete'} onClick={() => chooseMode('delete')} />
        <ToolButton icon="terrain" label="Terrain" keys="Shift+G" detail="Gives the whole selection one of the brush's terrain actions: erode, dilate, morph, raise, lower, gravity, snow, thaw, green, flora or forest." pressed={!inspectsTool && mode === 'terrain'} onClick={() => chooseMode('terrain')} />
        <ToolButton icon="restore" label="Restore" keys="Shift+R" detail="Puts the selection back as one of the world's backups holds it, or as the game generates it from the world's seed: blocks, their data and entities." pressed={!inspectsTool && mode === 'restore'} onClick={() => chooseMode('restore')} />
        <ToolButton icon="place" label="Game feature" keys="Shift+P" detail="Has the game place one of its features or structures in the selection: a tree, an ore vein, a village, a temple." pressed={!inspectsTool && mode === 'place'} onClick={() => chooseMode('place')} />
        <ToolButton icon="biome" label="Biome" keys="Y" detail="Sets the biome of the selection; the brush paints biomes too." pressed={!inspectsTool && mode === 'biome'} onClick={() => chooseMode('biome')} />
        <ToolButton icon="formula" label="Formula" keys="Shift+T" detail="Makes a shape from an expression of x, y and z, or deforms the selection by one." pressed={!inspectsTool && mode === 'formula'} onClick={() => chooseMode('formula')} />
        <ToolButton icon="script" label="Script" keys="Shift+Y" detail="Runs a script over the selection: one of Cubit's, such as a gradient, a maze or hills, or your own." pressed={!inspectsTool && mode === 'script'} onClick={() => chooseMode('script')} />
        <ToolButton icon="stack" label="Stack" keys="K" pressed={!inspectsTool && mode === 'stack'} onClick={() => chooseMode('stack')} />
        <ToolButton icon="revolve" label="Revolve" keys="Shift+K" detail="Repeats the selection evenly around an upright axis." pressed={!inspectsTool && mode === 'revolve'} onClick={() => chooseMode('revolve')} />
        <ToolButton icon="move" label="Move" keys="V" detail="Moves the selection's blocks, block data and entities." pressed={!inspectsTool && mode === 'move'} onClick={() => chooseMode('move')} />
        <span className="world-view-tools-sep" />
        <ToolButton icon="copy" label="Copy" keys="Ctrl+C" disabled={!canCopy} onClick={() => void doCopy(false)} />
        <ToolButton icon="cut" label="Cut" keys="Ctrl+X" disabled={!canCopy} onClick={() => void doCopy(true)} />
        <ToolButton icon="paste" label="Paste" keys="Ctrl+V" pressed={!inspectsTool && mode === 'paste'} disabled={!clipboard} onClick={startPaste} />
        <ToolButton icon="openFile" label="Schematic library" keys="Ctrl+O" detail="Your .schem (WorldEdit), .nbt (structure block), .litematic, .mcstructure (Bedrock) and .schematic (MCEdit) files as pictures, from any game version" disabled={!editorReady} onClick={() => setLibraryOpen(true)} />
        <ToolButton icon="saveFile" label="Save copy as file" keys="Ctrl+Shift+S" detail="As .schem, .nbt, .litematic or .mcstructure" disabled={!clipboard} onClick={() => void doSaveStructure()} />
        <span className="world-view-tools-sep" />
        <ToolButton icon="pencil" label="Pencil" keys="P" pressed={tool === 'pencil'} onClick={() => toggleTool('pencil')} />
        <ToolButton icon="brush" label="Brush" keys="U" pressed={tool === 'brush'} onClick={() => toggleTool('brush')} />
        <ToolButton icon="sphere" label="Shape" keys="H" detail="A sphere, cylinder, cone or pyramid, placed with a click." pressed={tool === 'shape'} onClick={() => toggleTool('shape')} />
        <ToolButton icon="line" label="Line" keys="N" detail="A line through the blocks clicked." pressed={tool === 'line'} onClick={() => toggleTool('line')} />
        <span className="world-view-tools-sep" />
        <ToolButton icon="grid" label="Chunk grid" keys="C" detail="Chunk corners in red, sections of the camera's chunk in blue, region file borders in yellow." pressed={chunkGrid} onClick={() => setChunkGrid((g) => !g)} />
        <ToolButton icon="map" label="Map" keys="Shift+M" detail="The loaded land from above; click it to go there." pressed={mapOpen} onClick={() => setMapOpen((o) => !o)} />
        <ToolButton icon="cutaway" label="Cut away" keys="X" detail="Leaves out the blocks above the camera's height, to see inside. The height is in the Places tab." pressed={cut.on} onClick={toggleCut} />
        <ToolButton icon="ruler" label="Ruler" keys="Shift+I" pressed={tool === 'ruler'} onClick={() => toggleTool('ruler')} />
        <span className="world-view-tools-gap" />
        <ToolButton icon="keyboard" label="Keyboard and mouse" keys="F1" detail="Every shortcut, by what it is for." onClick={() => setShortcutsOpen(true)} />
      </div>
      <div className="world-view-work" style={{ '--inspector-width': `${inspectorSize.size}px`, '--activity-height': `${activitySize.size}px` } as React.CSSProperties}>
      <div className="world-view-main">
      <div className={`world-view-stage${viewing && usesBlocks ? ' has-hotbar' : ''}`}>
        <canvas ref={canvas} className="world-view-canvas" data-ghost={ghostState} data-grab={grab ? `${'xyz'[grab.axis]}${grab.side > 0 ? '+' : '-'}` : undefined} tabIndex={0} aria-label={`3D view of ${name}`} />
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
        {viewNotice && (
          <div key={viewNotice.at} className="world-view-toast" role="status" style={{ animationDuration: `${viewNotice.ms}ms` }}>
            {viewNotice.text}
          </div>
        )}
        {viewing && pointing && (
          <div className="world-view-hint waiting" role="status">
            {pointing.ask} Fly with W A S D, look around with the right mouse button; <span className="kbd">Esc</span> calls it off.
          </div>
        )}
        {viewing && !locked && !pointing && tool === 'look' && (
          <div className="world-view-hint">Click to look around; W A S D to fly, Space and Shift to rise and sink, Esc to let go. To edit, select blocks with Box select (B).</div>
        )}
        {viewing && locked && !pointing && (
          <div className="world-view-hint locked" role="status">
            <span className="kbd">Esc</span> frees the mouse for the tools and panels · <span className="kbd">Ctrl</span> flies faster · the wheel changes speed
          </div>
        )}
        {viewing && !pointing && tool !== 'look' && (
          <div className={`world-view-hint${tool === 'select' && mode !== 'paste' && corners && !corners.b ? ' waiting' : ''}`} role="status">
            {tool === 'select' && mode !== 'paste' && held?.what !== 'move' && !shape ? boxHint(corners, form) : tool === 'brush' && brush.action === 'tree' ? 'Click the ground to grow a tree there.' : tool === 'brush' && brush.action === 'feature' ? 'Click a block to make a feature there.' : tool === 'brush' && brush.action === 'flood' ? 'Click a block to fill it and every one of its kind joined to it.' : toolHint(tool, mode, held?.what === 'move')}
          </div>
        )}
        {mapOpen && viewing && (
          <div className="world-map" role="region" aria-label="Map">
            <div className="world-map-head">
              <Choice
                label="Map layer"
                className="world-map-layer"
                value={mapLayer}
                onChange={setMapLayer}
                options={[
                  ['terrain', 'Terrain'],
                  ['biomes', 'Biomes'],
                ]}
              />
              <span className="world-map-spacer" />
              <button className="icon-button" aria-label="Zoom out" title="Show more land" disabled={mapSpan >= MAP_SPANS[MAP_SPANS.length - 1]!} onClick={() => setMapSpan(MAP_SPANS[MAP_SPANS.indexOf(mapSpan) + 1] ?? mapSpan)}>
                <Icon name="minus" size={14} />
              </button>
              <button className="icon-button" aria-label="Zoom in" title="Show less land, larger" disabled={mapSpan <= MAP_SPANS[0]!} onClick={() => setMapSpan(MAP_SPANS[MAP_SPANS.indexOf(mapSpan) - 1] ?? mapSpan)}>
                <Icon name="plus" size={14} />
              </button>
              <button className="icon-button" aria-label="Close the map" title="Close  Shift+M" onClick={() => setMapOpen(false)}>
                <Icon name="close" size={14} />
              </button>
            </div>
            <div className="world-map-body">
              <canvas
                ref={mapCanvas}
                className="world-map-canvas"
                aria-label="The loaded land from above, north up; click to go there"
                onClick={onMapClick}
                onMouseMove={onMapMove}
                onMouseLeave={() => setMapHover(null)}
              />
              <canvas ref={biomeCanvas} className="world-map-biomes" aria-hidden="true" />
              <span ref={mapMarker} className="world-map-you" aria-hidden="true" />
              {mapHover && (
                <span className={`world-map-tip${mapHover.left > 150 ? ' left' : ''}`} style={{ left: mapHover.left, top: mapHover.top }} role="status">
                  {mapLayer === 'biomes' && <strong>{mapHover.biome ? biomeLabel(mapHover.biome) : 'Not generated'}</strong>}
                  <span className="mono">
                    {mapHover.x} {mapHover.z}
                  </span>
                </span>
              )}
            </div>
            <div className="world-map-foot">
              <span className="world-map-scale">
                {formatCount(mapSpan)} blocks wide{mapCut !== null && `, below Y ${mapCut}`}
              </span>
            </div>
            {mapLayer === 'biomes' && (
              <ul className="world-map-legend" aria-label="Biomes on the map">
                {biomeLegend.slice(0, 6).map((l) => (
                  <li key={l.biome}>
                    <button
                      className={`world-map-legend-item${pins.slots.includes(l.biome) ? ' pinned' : ''}`}
                      aria-pressed={pins.slots.includes(l.biome)}
                      title={`${l.biome}: ${pins.slots.includes(l.biome) ? 'click to draw it as Other' : 'click to draw it in a colour of its own'}`}
                      onClick={() => setPins((p) => togglePin(p, l.biome))}
                    >
                      <span className="biome-swatch" style={{ background: biomeColor(l.biome, pins.slots) }} />
                      <span className="world-map-legend-name">{biomeLabel(l.biome)}</span>
                      <span className="world-map-legend-share">{Math.max(1, Math.round(l.share * 100))}%</span>
                    </button>
                  </li>
                ))}
                {biomeLegend.length > 6 && <li className="world-map-legend-more">and {biomeLegend.length - 6} more</li>}
                {biomeLegend.length === 0 && <li className="world-map-legend-more">Reading the biomes...</li>}
              </ul>
            )}
          </div>
        )}
        {viewing && usesBlocks && <Hotbar hotbar={hotbar} current={rows[activeRow]?.block ?? ''} sheet={palette?.sheet ?? null} onSelect={selectSlot} />}
      </div>
      <Splitter orientation="horizontal" label="Height of the panel under the view" panel={activitySize} grows={-1} />
      <ActivityPanel
        history={history}
        jobs={jobs}
        notice={notice}
        onCancel={doCancel}
        tab={activityTab}
        onTab={setActivityTab}
        placesCount={`${bookmarks.length} ${bookmarks.length === 1 ? 'bookmark' : 'bookmarks'}`}
        findCount={find.result && !find.result.cancelled ? `${formatCount(find.result.total)} found` : ''}
        countSummary={
          count.result && !count.result.cancelled
            ? `${formatCount((count.byBlock ? countByBlock(count.result.counts) : count.result.counts).length)} kinds`
            : ''
        }
        count={
          <CountPanel
            state={count}
            onSource={(source) => setCount((c) => ({ ...c, source }))}
            onByBlock={(byBlock) => setCount((c) => ({ ...c, byBlock }))}
            onCount={() => void doCount()}
            onClear={() => setCount((c) => ({ ...c, result: null }))}
            onFind={(block) => {
              setFind((f) => ({ ...f, text: block.replace(/^minecraft:/, ''), scope: 'selection' }));
              setActivityTab('find');
            }}
            problem={countProblem}
            hasCopy={clipboard !== null}
            ready={ready && editorReady}
          />
        }
        objectsCount={objects ? `${formatCount(objects.length)} ${objectsWhere}` : ''}
        objects={
          <ObjectsTab
            entries={objects}
            where={objectsWhere}
            picked={picked?.key ?? null}
            ready={editorReady && !!dimension}
            onRefresh={refreshObjects}
            onPick={(o) => {
              setTool('inspect');
              pickObject(o.key, o.position);
            }}
            onGo={(o) => {
              const look = lookoutFor(nearOf(o.position));
              control.current?.goTo(look.position, look.yaw, look.pitch);
            }}
          />
        }
        find={
          <FindPanel
            state={find}
            onText={(text) => setFind((f) => ({ ...f, text }))}
            onScope={(scope) => setFind((f) => ({ ...f, scope }))}
            onFind={() => void doFind()}
            onClear={() => setFind((f) => ({ ...f, result: null }))}
            onGo={(x, y, z) => {
              const look = lookoutFor([x, y, z]);
              control.current?.goTo(look.position, look.yaw, look.pitch);
            }}
            here={stats ? [stats.camera.x, stats.camera.y, stats.camera.z] : null}
            problem={findProblem}
            ready={ready}
            fieldRef={findRef}
          />
        }
        places={
          <PlacesPanel
            here={stats && dimension ? { dimension, position: [stats.camera.x, stats.camera.y, stats.camera.z], yaw: stats.camera.yaw } : null}
            info={hereInfo}
            places={placeRows}
            onGoTo={(x, y, z) => void goToCoordinates(x, y, z)}
            onGo={goToRow}
            onRename={(id, name) => changeBookmarks(renameBookmark(bookmarks, id, name))}
            onRemove={(id) => changeBookmarks(removeBookmark(bookmarks, id))}
            onBookmark={bookmarkHere}
            cut={cut}
            onCut={setCut}
            onMove={(kind) => void doMove(kind)}
            goToRef={goToRef}
            disabled={phase.kind !== 'ready'}
            bedrock={bedrock}
          />
        }
      />
      </div>
      <Splitter orientation="vertical" label="Width of the inspector" panel={inspectorSize} grows={-1} />
      {tool === 'inspect' ? (
        <ObjectPanel
          // Its own slot, side and view for each object picked.
          key={picked ? keyText(picked.key) : 'none'}
          view={pickedView}
          state={pickedState}
          onState={setBlockProperty}
          loading={pickLoading}
          position={pickedPosition}
          draft={draft}
          onEdit={(e) => setDraft((d) => withEdit(d, e))}
          onDiscard={() => setDraft([])}
          onPickPlace={() => pointAt({ ask: 'Click the block it should stand on.', marks: 'above', done: (b) => setDraft((d) => withEdit(d, { kind: 'position', numbers: [b[0] + 0.5, b[1], b[2] + 0.5] })) })}
          onApply={applyObject}
          onClose={closePicked}
          items={objectItems}
          icons={itemSheet?.sheet ?? null}
          enchantments={objectEnchantments}
          mobs={objectMobs}
          onWantAllIcons={() => setAllItemIcons(true)}
          hasSelection={!!region}
          remove={removeChoice}
          onRemoveChoice={setRemoveChoice}
          counts={removalCounts}
          onCount={() => void countRemoval()}
          onRemove={doRemoveEntities}
          busy={busy || !editorReady}
          note={editNote ?? objectNote}
          error={editError}
        />
      ) : (
      <EditPanel
        tool={tool}
        mode={mode}
        onMode={chooseMode}
        corners={corners}
        onCorners={(c) => {
          setShape(null);
          setCorners(c);
        }}
        shape={shape}
        onShape={setShape}
        onClearSelection={clearSelection}
        form={form}
        onForm={setForm}
        formBlocks={formOutline?.key === formKey ? formOutline.blocks : null}
        lassoMakes={lassoMakes}
        onLassoMakes={chooseLassoMakes}
        kept={parts.length}
        onAddSelection={addSelection}
        wholeBounds={bounds}
        wandExact={wandExact}
        onWandExact={setWandExact}
        wandTakes={wandTakes}
        onWandTakes={setWandTakes}
        hole={hole}
        onHole={setHole}
        brush={brush}
        treeKinds={treeKinds}
        featureKinds={featureKinds}
        onBrush={setBrush}
        heightmap={heightmapPicture}
        onHeightmap={setHeightmapPicture}
        hasClipboard={clipboard !== null}
        copyHasBiomes={clipboard?.biomes ?? false}
        ground={ground}
        onGround={setGround}
        smoothPasses={smoothPasses}
        hollowThickness={hollowThickness}
        onHollowThickness={setHollowThickness}
        deleteOutside={deleteOutside}
        onDeleteOutside={setDeleteOutside}
        pruneMinutes={pruneMinutes}
        onPruneMinutes={setPruneMinutes}
        bedrock={bedrock}
        backups={backups}
        restoreBackup={restoreBackup}
        onRestoreBackup={setRestoreBackup}
        restoreNotes={restoreNotes}
        scripts={scripts}
        restoreFrom={restoreFrom}
        onRestoreFrom={setRestoreFrom}
        gameVersion={world.version ?? null}
        seedVersions={seedChoices}
        seedVersion={seedVersion}
        onSeedVersion={setSeedVersion}
        eulaAccepted={eulaAccepted}
        onAcceptEula={() => void api.game.acceptEula().then(() => api.game.eula()).then((e) => setEulaAccepted(e.accepted), (e) => setNotice({ text: (e as Error).message, error: true }))}
        onOpenEula={() => void api.game.openEula()}
        placeKind={placeKind}
        onPlaceKind={setPlaceKind}
        placeId={placeId}
        onPlaceId={setPlaceId}
        worldgen={worldgen}
        placeAt={placeAt}
        terrainAction={terrainAction}
        onTerrainAction={setTerrainAction}
        hollowInside={hollowInside}
        onHollowInside={setHollowInside}
        onSmoothPasses={setSmoothPasses}
        stackCount={stackCount}
        onStackCount={setStackCount}
        stackDirection={stackDirection}
        onStackDirection={setStackDirection}
        stackAir={stackAir}
        onStackAir={setStackAir}
        measure={measure}
        onMeasure={setMeasure}
        part={part}
        onPart={setPart}
        partThickness={partThickness}
        onPartThickness={setPartThickness}
        onBoxBy={doBoxBy}
        onFullHeight={() => void doFullHeight()}
        onWholeChunks={() => void doWholeChunks()}
        onTrim={(text) => void doTrim(text)}
        overlayLayers={overlayLayers}
        onOverlayLayers={setOverlayLayers}
        overlayOn={overlayOn}
        onOverlayOn={setOverlayOn}
        moveBy={moveBy}
        onMoveBy={setMoveBy}
        moveAir={moveAir}
        maskCheck={masks.check}
        globalMask={globalMask}
        onGlobalMask={setGlobalMask}
        globalProblem={globalProblem}
        formula={formula}
        onFormula={setFormula}
        formulaBlocks={placed?.key === placedKey && placed.points ? placed.blocks : null}
        biomeFormula={biomeFormula}
        onBiomeFormula={setBiomeFormula}
        revolveCount={revolveCount}
        onRevolveCount={setRevolveCount}
        revolveAxis={revolveAxis}
        onRevolveAxis={setRevolveAxis}
        onPickAxis={() => pointAt({ ask: 'Click the block the axis should go through.', marks: 'block', done: (b) => setRevolveAxis([b[0], b[2]]) })}
        here={hereBlock}
        fluidAction={fluidAction}
        onFluidAction={setFluidAction}
        fluids={fluids}
        onFluids={setFluids}
        onMoveAir={setMoveAir}
        moveLeave={moveLeave}
        onMoveLeave={setMoveLeave}
        moveFollow={moveFollow}
        onMoveFollow={setMoveFollow}
        shapeSettings={shapeSettings}
        onShapeSettings={setShapeSettings}
        shapeAt={shapeAt}
        onShapeAt={setShapeAt}
        placedBlocks={placed && placed.key === placedKey ? placed.blocks : null}
        linePoints={linePoints}
        onLinePoints={setLinePoints}
        lineThickness={lineThickness}
        onLineThickness={setLineThickness}
        lineCurved={lineCurved}
        onLineCurved={setLineCurved}
        lineHollow={lineHollow}
        onLineHollow={setLineHollow}
        biome={biome}
        onBiome={setBiome}
        biomeOnly={biomeOnly}
        onBiomeOnly={setBiomeOnly}
        biomes={biomes}
        biomeCellWords={CELL_WORDS[cellKind]}
        biomeUnit={cellKind === 'cell' || cellKind === 'block' ? cellKind : 'column'}
        era={world.era}
        biomeProblem={biomeTrouble}
        rows={rows}
        onRows={setRows}
        mask={mask}
        onMask={setMask}
        busy={busy || !editorReady}
        problem={problem}
        clipboard={clipboard}
        clipboardFit={clipboardFit}
        players={players}
        petOwner={petOwner ?? null}
        onPetOwner={setPetOwner}
        worldVersion={world.version ?? null}
        pasteAt={pasteAt}
        onPasteAt={setPasteAt}
        onBringPaste={() => clipboard && void bringPaste(clipboard, quarters)}
        quarters={quarters}
        onTurn={turn}
        mirror={mirror}
        onMirror={setMirror}
        includeAir={includeAir}
        onIncludeAir={setIncludeAir}
        withBiomes={withBiomes}
        onWithBiomes={setWithBiomes}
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
      )}
      </div>
      <footer className="world-view-status">
        {stats ? (
          <>
            <span>
              {stats.camera.x.toFixed(1)} {stats.camera.y.toFixed(1)} {stats.camera.z.toFixed(1)}
            </span>
            <span>
              chunk {Math.floor(stats.camera.x / 16)} {Math.floor(stats.camera.z / 16)}
              {!bedrock && <> in {regionFile(stats.camera.x, stats.camera.z)}</>}
            </span>
            {hover && (
              <span className="world-view-hover" title={hover.state}>
                {hover.state} at {hover.block.join(' ')}, {hover.face} side{hover.biome && <>, {biomeLabel(hover.biome)}</>}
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
        {globalSent && (
          <span className="world-view-global-mask" title="Every edit changes only the blocks the global mask matches. Biomes, entities and whole chunks are not held to it.">
            Global mask <span className="mono">{globalSent}</span>
          </span>
        )}
        {viewing && <span>Drawn with the {viewing.assets.join(' and ')} game files</span>}
      </footer>
      {shortcutsOpen && <ShortcutsDialog groups={VIEW_SHORTCUTS} onClose={() => setShortcutsOpen(false)} />}
      {dragging && <DropOverlay title="Drop to paste" detail="A .schem, .nbt, .litematic, .mcstructure or .schematic file opens as the copy to paste, from any game version or edition." />}
      {dataMounted && (
        <div className="world-view-data" hidden={!dataOpen}>
          <WorldDataPage
            folder={folder}
            world={world}
            backLabel="World"
            hidden={!dataOpen}
            onPendingChange={setDataPending}
            onClose={() => {
              setDataOpen(false);
              setDataLook(false);
            }}
            onData={(d) => {
              const s = spawnOf(d);
              setSpawnRead(s && s.dimension === 'overworld' ? s.block : null);
            }}
            onMarks={setMarks}
            onShowSpawn={(s) => lookFromData({ dimension: s.dimension, ...lookoutFor(s.block) })}
            onShowPlace={lookFromData}
            onPickPlace={pickForData}
            request={placeRequest}
            onRequestDone={(text, error) => {
              setNotice({ text, error });
              sayOverView(text);
            }}
            camera={() => (stats && dimension ? { position: [stats.camera.x, stats.camera.y - EYE_HEIGHT, stats.camera.z], dimension } : null)}
          />
        </div>
      )}
      {chunkMounted && dimension && (
        <div className="world-view-data" hidden={!chunkOpen}>
          <ChunkDataPage
            world={world}
            dimension={dimension}
            start={chunkStart}
            opened={chunkOpened}
            palette={palette}
            biomes={biomes}
            recent={recent}
            ready={ready}
            readOnly={ofOldForm(world) && !world.era}
            epoch={`${historyKey}:${history.length}`}
            hidden={!chunkOpen}
            onClose={() => {
              setChunkOpen(false);
              setChunkLook(null);
            }}
            onPendingChange={setChunkPending}
            onApply={applyChunk}
            onShow={showChunk}
          />
        </div>
      )}
      {libraryOpen && (
        <StructureLibrary
          draw={(preview) => control.current?.drawStructure(preview) ?? Promise.resolve(null)}
          onImport={(file) => {
            setLibraryOpen(false);
            void doOpenStructure(file);
          }}
          onBrowse={() => {
            setLibraryOpen(false);
            void doOpenStructure();
          }}
          onClose={closeLibrary}
        />
      )}
      {confirmLeave && (
        <ConfirmDialog title="Discard the changes not saved?" confirm="Discard and go back" danger onConfirm={onClose} onCancel={() => setConfirmLeave(false)}>
          {[
            dataPending > 0 && (dataPending === 1 ? 'one change to the world data is not saved' : `${dataPending} changes to the world data are not saved`),
            chunkPending > 0 && (chunkPending === 1 ? 'one change on Chunk data waits to be applied' : `${chunkPending} changes on Chunk data wait to be applied`),
          ]
            .filter(Boolean)
            .join(', and ')
            .replace(/^./, (c) => c.toUpperCase())}
          . Going back drops {dataPending + chunkPending === 1 ? 'it' : 'them'}; the world stays as it is.
        </ConfirmDialog>
      )}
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

/** The block a click asked for would give: the one to stand in, against the face, or the block itself. */
function pointedAt(ask: Pointing, hit: PickHit): Vec3 {
  return tipAt([...hit.block] as Vec3, hit.face, ask.marks === 'above' ? 'against' : 'on');
}

/** What a click in the view does now, for the hint over the view. */
function toolHint(tool: Tool, mode: Mode, moving: boolean): string {
  switch (tool) {
    case 'select':
      return mode === 'paste'
        ? 'Click a block to place it there, drag it by a side (Ctrl+drag pushes or pulls) or use the arrow keys; [ and ] turn it, Enter pastes.'
        : mode === 'move' && moving
          ? 'Drag the box by a side to move the blocks (Ctrl+drag pushes or pulls), or use the arrow keys; Enter moves them, Esc puts them back.'
        : 'Drag from one block to another, or click a block for each corner; drag a face to resize, Ctrl+drag to move, or use the arrow keys (Ctrl grows, Alt shrinks).';
    case 'lasso':
      return 'Click blocks for the corners; Backspace takes the last one back, Esc clears them.';
    case 'wand':
      return 'Click a block to select every block joined to it that is the same, or with Hole the air of a hole from the face clicked.';
    case 'inspect':
      return 'Click a block to change its state and what it holds, or an outlined mob or item to edit it and drag it by its box; Esc closes it.';
    case 'pencil':
      return 'Hold the left button and draw over blocks; each stroke is one operation.';
    case 'brush':
      return 'Hold the left button and paint; [ and ] change the size. Each stroke is one operation.';
    case 'ruler':
      return 'Click a block, then another, to measure between them; Esc clears.';
    case 'shape':
      return 'Click a block to place the shape against its face; drag it by a side or use the arrow keys. Enter applies, Esc clears.';
    case 'line':
      return 'Click blocks for the points of the line; Backspace takes the last one back, the arrow keys move it, Esc clears.';
    default:
      return '';
  }
}

/** What a move says when there is nowhere to go. */
const MOVE_NOWHERE: Record<MoveKind, string> = {
  up: 'There is no floor above here to go up to.',
  down: 'There is no floor below here to go down to.',
  onto: 'There is no room to stand on or above that block.',
  through: 'There is no wall within 64 blocks ahead, or no room beyond it.',
};

const LOOK_DETAIL =
  'Click the view, then W A S D to fly, Space and Shift to rise and sink, Ctrl to fly faster, scroll to change speed, Esc to let go. ' +
  'E and Q go up and down a floor, J onto the block under the cursor, Shift+J through the wall ahead. ' +
  'In the other tools, hold the right mouse button to look around.';

function ToolButton(props: { icon: IconName; label: string; keys: string; detail?: string; pressed?: boolean; disabled?: boolean; onClick(): void }) {
  // Icons only, as the row holds every tool; the name and the key are in the tooltip.
  return (
    <button
      className={`tool-button${props.pressed ? ' pressed' : ''}`}
      aria-pressed={props.pressed}
      aria-label={props.label}
      title={`${props.label}  ${props.keys}${props.detail ? `
${props.detail}` : ''}`}
      disabled={props.disabled}
      onClick={props.onClick}
    >
      <Icon name={props.icon} />
    </button>
  );
}
