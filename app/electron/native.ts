/**
 * Loads the Rust core, compiled as a Node-API addon by `npm run native`.
 * Only the main process loads it; the sandboxed renderer reaches it through IPC.
 */
import { appendFileSync } from 'node:fs';
import path from 'node:path';
import { app } from 'electron';
import type { BackupInfo, BlockStateView, ChunkInfo, ConvertReport, CountResult, Dimension, EditOperation, EditSummary, FindResult, HistoryEntry } from '../src/shared/api';

export interface NativeWorldInfo {
  folder: string;
  edition: string;
  drawnAs?: string | null;
  era?: string | null;
  name: string;
  version?: string | null;
  dataVersion?: number | null;
  gameMode?: string | null;
  hardcore: boolean;
  lastPlayed?: number | null;
  seed?: string | null;
  spawn?: number[] | null;
  icon?: string | null;
  sizeBytes: number;
  blockFiles: number;
  entityFiles: number;
  poiFiles: number;
  chunks: number;
  overworldChunks: number;
  netherChunks: number;
  endChunks: number;
  dimensionFolders: string[];
}

export interface NativeScanEntry {
  folder: string;
  world?: NativeWorldInfo | null;
  error?: string | null;
  inUse: boolean;
  /** Edits staged in Cubit and not saved. */
  staged?: { names: string[]; modified?: number | null } | null;
  /** What became of a save that had been interrupted, for the log. */
  interrupted?: string | null;
}

export interface NativeBackup {
  id: string;
  created: number;
  label: string;
  sizeBytes: number;
  files: number;
}

export interface NativeVerifyFinding {
  file: string;
  chunkX?: number | null;
  chunkZ?: number | null;
  message: string;
}

export interface NativeVerifyResult {
  edition: string;
  durationMs: number;
  cancelled: boolean;
  tallies: { label: string; files: number; items: number; bytes: number }[];
  emptyRegions: number;
  decodedChunks: number;
  warnings: NativeVerifyFinding[];
  failures: NativeVerifyFinding[];
}

export interface NativeViewerTextures {
  size: number;
  layers: number;
  levels: Buffer[];
}

export interface NativePickHit {
  block: number[];
  face: string;
  state: string;
  distance: number;
  boxes: number[];
  biome?: string | null;
}

export interface NativeBiomeOperation {
  name: string;
  dimension: Dimension;
  region: NativeRegion;
  biome: string;
  only?: string[];
}

export interface NativePaletteLayer {
  texture: number;
  tint?: number | null;
}

/** A block's, or an item's, icon: a cube, a flat face, or none. */
export interface NativePaletteEntry {
  id: string;
  state: string;
  kind: string;
  top: NativePaletteLayer[];
  south: NativePaletteLayer[];
  east: NativePaletteLayer[];
  flat: NativePaletteLayer[];
  /** 64 x 64 RGBA, for an item or block the game draws with a shape of its own code. */
  picture?: Buffer | null;
  tags: string[];
}

export interface NativeViewer {
  textures(): NativeViewerTextures;
  palette(): Promise<{
    blocks: NativePaletteEntry[];
    tabs: { id: string; name: string; blocks: number[] }[];
  }>;
  /** Forgets chunks given as x, z pairs, so they are read again. */
  forget(chunks: number[]): void;
  forgetAll(): void;
  pick(origin: number[], direction: number[], maxDistance: number, fluids: boolean): Promise<NativePickHit | null>;
  biomes(): string[];
  /** The version's features, structures and structure templates, by id. */
  worldgen(): { features: string[]; structures: string[]; templates: string[] };
  biomeMap(x: number, z: number, width: number, height: number, step: number): Promise<{ palette: string[]; cells: number[] }>;
  placeInfo(x: number, y: number, z: number): Promise<{ chunk?: ChunkInfo | null; top?: number | null; biome?: string | null }>;
  /** Feet x, y, z for a move; null when there is nowhere. */
  floorAbove(x: number, y: number, z: number): Promise<number[] | null>;
  floorBelow(x: number, y: number, z: number): Promise<number[] | null>;
  standAbove(x: number, y: number, z: number): Promise<number[] | null>;
  through(eye: number[], direction: number[], eyeHeight: number): Promise<number[] | null>;
  mesh(columns: number[]): Promise<Buffer>;
  pastePreview(quarters: number, mirror: string): Promise<Buffer | null>;
  /** A structure file meshed in this world's version, without touching the clipboard. */
  structurePreview(path: string): Promise<{ mesh?: Buffer | null; size: number[]; content?: number[] | null; blocks: number; dataVersion: number; unknown: number; tooLarge: boolean; scale: number }>;
  /** The world around block x, y, z as a player standing there sees it: columns within `radius` chunks, and the ground below the point. */
  panorama(x: number, y: number, z: number, radius: number): Promise<{ mesh: Buffer; ground?: number | null; nearby?: number | null; columns: number; towardLand?: number | null }>;
  /** The yaw facing the chunks within `radius` chunks of block x, z where they do not lie all around it. */
  facingLand(x: number, z: number, radius: number): number | null;
  /** The height nearest to block y, from `low` to `high`, where a camera at x, z is inside nothing; y where there is none. */
  clearHeight(x: number, y: number, z: number, low: number, high: number): number;
  chunkPositions(): number[];
}

export interface NativePlayer {
  uuid?: string | null;
  host: boolean;
  name?: string | null;
  position?: number[] | null;
  rotation?: number[] | null;
  dimension?: string | null;
  lastSeen?: number | null;
  file: string;
}

export interface NativeConvertJob {
  run(): Promise<ConvertReport>;
  progress(): { done: number; total: number };
  cancel(): void;
}

export interface NativeVerifyJob {
  run(): Promise<NativeVerifyResult>;
  progress(): { done: number; total: number };
  cancel(): void;
}

export interface NativeEditResult {
  summary?: EditSummary | null;
  changed: { dimension: string; x: number; z: number }[];
  cancelled: boolean;
  notes: string[];
  failed?: string | null;
}

export interface NativeScriptOperation {
  name: string;
  dimension: Dimension;
  region: NativeRegion;
  source: string;
  settings: { key: string; value: string }[];
  seed: number;
}

export interface NativeScriptInfo {
  name?: string | null;
  about?: string | null;
  settings: { key: string; label: string; kind: string; first: string; least?: number | null; most?: number | null; choices: string[] }[];
  problem?: { message: string; line: number } | null;
}

export interface NativeObjectKey {
  block?: number[];
  uuid?: string;
}

export interface NativeObjectEntry {
  key: NativeObjectKey;
  id: string;
  position: number[];
  name?: string | null;
  summary: string;
  tamed: boolean;
  villager: boolean;
  riders: number;
  group?: string | null;
}

export interface NativeSignSide {
  lines: NativeTextLine[];
  color: string;
  glowing: boolean;
}

export interface NativeObjectView {
  key: NativeObjectKey;
  id: string;
  dataVersion: number;
  name?: NativeTextLine | null;
  nameRich: boolean;
  slots?: number | null;
  items: { container: string; slot: string; id: string; count: number; extra: string[]; details: NativeItemDetails }[];
  lootTable?: string | null;
  signFront?: NativeSignSide | null;
  signBack?: NativeSignSide | null;
  signWaxed?: boolean | null;
  entity?: { position: number[]; rotation: number[] } | null;
  health?: { value: number; max: number } | null;
  equipment?: string[] | null;
  spawner?: { mob?: string | null; values: { key: string; value: number }[] } | null;
  raw: NativeRawNode;
  snbt: string;
  bedrock: boolean;
}

export interface NativeObjectEditSpec {
  kind: string;
  text?: NativeTextLineSpec;
  slot?: number;
  id?: string;
  count?: number;
  details?: NativeDetailsSpec;
  back?: boolean;
  lines?: NativeTextLineSpec[];
  color?: string;
  on?: boolean;
  numbers?: number[];
  path?: string[];
  rawKey?: string;
  value?: string;
  gear?: string;
  spawnerKey?: string;
}

export interface NativeObjectOperation {
  name: string;
  dimension: Dimension;
  key: NativeObjectKey;
  near: number[];
  edits: NativeObjectEditSpec[];
}

export interface NativeChunkData {
  parts: { part: string; root: NativeRawNode; bytes: number }[];
  sections: { y: number; blocks: { id: string; count: number }[]; biomes: { id: string; count: number }[] }[];
  damage?: string;
  surface?: number[];
  dataVersion?: number;
  version?: string;
  form?: number;
}

export interface NativeChunkOperation {
  name: string;
  dimension: Dimension;
  x: number;
  z: number;
  edits: { kind: string; part?: string; path?: string[]; rawKey?: string; value?: string; section?: number; from?: string; to?: string }[];
}

export interface NativeRemoveEntitiesOperation {
  name: string;
  dimension: Dimension;
  region: NativeRegion;
  mobs: boolean;
  drops: boolean;
  things: boolean;
  kinds?: string[];
  keepNamed: boolean;
  keepTamed: boolean;
  keepVillagers: boolean;
}

export interface NativeRestoreOperation {
  name: string;
  dimension: Dimension;
  region: NativeRegion;
  /** The backup's id; empty with `generated`. */
  backup: string;
  /** A world the game's server generated the region in: the region is put back as it is there, biomes too. */
  generated?: string;
}

/** An operation as the core takes it: no mask is `undefined`, as Node-API's optional fields refuse `null`. */
export type NativeEditOperation = Omit<EditOperation, 'mask' | 'region'> & { mask?: string[]; region?: NativeRegion };

export interface NativeClipboardInfo {
  size: number[];
  blocks: number;
  positions: number;
  blockEntities: number;
  entities: number;
  dataVersion: number;
  biomes: boolean;
  /** The structure file it was opened from; absent for a copy from a world. */
  source?: string | null;
}

/** How the clipboard fits a world of another game version. */
export interface NativeClipboardFit {
  fromVersion: number;
  toVersion: number;
  fromName?: string | null;
  changed: number;
  unknown: { block: string; positions: number }[];
  dataChanged: number;
  dataLost: { what: string; count: number }[];
  converted: number;
  tamed: number;
  convertedBlocks: number;
  legacy: boolean;
  fromEdition: string;
  toEdition: string;
}

export interface NativePasteOperation {
  name: string;
  dimension: Dimension;
  at: number[];
  quarters: number;
  mirror: 'none' | 'north_south' | 'east_west';
  includeAir: boolean;
  biomes?: boolean;
}

export interface NativeCopyResult {
  clipboard?: NativeClipboardInfo | null;
  edit?: NativeEditResult | null;
  cancelled: boolean;
}

/** A region as the core takes it: flat number lists, optional fields absent rather than null. */
export interface NativeRegion {
  kind: string;
  from?: number[];
  to?: number[];
  points?: number[];
  minY?: number;
  maxY?: number;
  radius?: number;
  shape?: string;
  height?: number;
  faces?: boolean;
  thickness?: number;
  radii?: number[];
  levels?: number;
  hollow?: boolean;
  curved?: boolean;
  parts?: NativeRegion[];
  expression?: string;
  origin?: string;
}

export interface NativeOverlayOperation {
  name: string;
  dimension: Dimension;
  region: NativeRegion;
  pattern: { block: string; weight: number }[];
  layers: number;
  mask?: string[];
}

export interface NativeTerrainOperation {
  name: string;
  dimension: Dimension;
  region: NativeRegion;
  kind: 'hollow' | 'naturalize' | 'delete' | 'prune' | 'drain' | 'settle' | 'deform' | 'revolve';
  expression?: string;
  origin?: string;
  count?: number;
  axis?: number[];
  thickness: number;
  pattern: { block: string; weight: number }[];
  inhabitedMinutes?: number;
  fluids?: { water: boolean; lava: boolean; waterlogged: boolean };
}

export interface NativeBrushOperation {
  name: string;
  dimension: Dimension;
  region: NativeRegion;
  kind: string;
  erodeFaces?: number;
  erodePasses?: number;
  dilateFaces?: number;
  dilatePasses?: number;
  stack?: boolean;
  coarse?: boolean;
  density?: number;
  trees?: string[];
  features?: string[];
  pattern?: { block: string; weight: number }[];
  decay?: number;
  seed?: number;
  points?: number[];
  radius?: number;
  grey?: Buffer;
  width?: number;
  height?: number;
  intensity?: number;
  erase?: boolean;
  flatten?: boolean;
  centre?: number[];
  size?: number;
}

export interface NativeMoveOperation {
  name: string;
  dimension: Dimension;
  region: NativeRegion;
  by: number[];
  includeAir: boolean;
  biomes?: boolean;
  leave: { block: string; weight: number }[];
}

export interface NativeSmoothOperation {
  name: string;
  dimension: Dimension;
  region: NativeRegion;
  iterations: number;
  mask?: string[];
}

export interface NativeStackOperation {
  name: string;
  dimension: Dimension;
  region: NativeRegion;
  count: number;
  direction: number[];
  includeAir: boolean;
  biomes?: boolean;
}

export interface NativeEditor {
  /** How the clipboard fits this world when it comes from another game version; null otherwise. */
  clipboardFit(): NativeClipboardFit | null;
  /** A Java player's UUID or a Bedrock player's record key; null for nobody. */
  setPetOwner(player: string | null): void;
  preview(op: NativeEditOperation): Promise<NativeEditResult>;
  previewPaste(op: NativePasteOperation): Promise<NativeEditResult>;
  paste(op: NativePasteOperation): Promise<NativeEditResult>;
  copy(dimension: Dimension, region: NativeRegion): Promise<NativeCopyResult>;
  find(dimension: Dimension, blocks: string[], region: NativeRegion | null | undefined, near: number[]): Promise<FindResult>;
  count(dimension: Dimension, region: NativeRegion): Promise<CountResult>;
  trim(dimension: Dimension, region: NativeRegion, blocks: string[] | null | undefined): Promise<{ from?: number[] | null; to?: number[] | null; cancelled: boolean }>;
  blockState(dimension: Dimension, at: number[]): BlockStateView | null | undefined;
  /** Why a mask's text is not a mask of this world; absent when it is. */
  maskProblem(text: string): string | null | undefined;
  /** Holds every edit to a mask (WorldEdit's //gmask); none frees them. */
  setGlobalMask(text: string | undefined): void;
  /** Says what is selected, for the masks #region and #dregion. */
  setSelection(region: NativeRegion | undefined): void;
  cut(dimension: Dimension, region: NativeRegion): Promise<NativeCopyResult>;
  selectWand(dimension: Dimension, at: number[], exact: boolean, hole: { radius: number; depth: number; around: boolean } | undefined): Promise<{ blocks: number; complete: boolean; from: number[]; to: number[]; outline?: number[] | null; outlineStep: number; cancelled: boolean }>;
  previewSmooth(op: NativeSmoothOperation): Promise<NativeEditResult>;
  smooth(op: NativeSmoothOperation): Promise<NativeEditResult>;
  previewStack(op: NativeStackOperation): Promise<NativeEditResult>;
  stack(op: NativeStackOperation): Promise<NativeEditResult>;
  previewBiome(op: NativeBiomeOperation): Promise<NativeEditResult>;
  setBiome(op: NativeBiomeOperation): Promise<NativeEditResult>;
  previewOverlay(op: NativeOverlayOperation): Promise<NativeEditResult>;
  overlay(op: NativeOverlayOperation): Promise<NativeEditResult>;
  previewTerrain(op: NativeTerrainOperation): Promise<NativeEditResult>;
  terrain(op: NativeTerrainOperation): Promise<NativeEditResult>;
  backups(): Promise<BackupInfo[]>;
  /**
   * Makes `dest`, a folder that is empty or not there, a world for the game's server of this
   * world's version: its settings and data packs, the spawn in the middle of the region, a quiet
   * world; with `copy` the region's chunks as staged. Resolves to the region's chunks, x and z in turn.
   */
  prepareGameWorld(dimension: Dimension, dest: string, region: NativeRegion, copy: boolean): Promise<number[]>;
  objects(dimension: Dimension, region: NativeRegion): Promise<NativeObjectEntry[]>;
  object(dimension: Dimension, key: NativeObjectKey, near: number[]): Promise<NativeObjectView | null>;
  previewObject(op: NativeObjectOperation): Promise<NativeEditResult>;
  editObject(op: NativeObjectOperation): Promise<NativeEditResult>;
  chunkData(dimension: Dimension, cx: number, cz: number): Promise<NativeChunkData | null>;
  /** The land from above, `radius` chunks to every side of one. */
  land(dimension: Dimension, cx: number, cz: number, radius: number): Promise<{ blocks: string[]; cells: Uint16Array; heights: Int16Array }>;
  editChunk(op: NativeChunkOperation): Promise<NativeEditResult>;
  removalCounts(op: NativeRemoveEntitiesOperation): Promise<{ id: string; count: number }[]>;
  previewRemoveEntities(op: NativeRemoveEntitiesOperation): Promise<NativeEditResult>;
  removeEntities(op: NativeRemoveEntitiesOperation): Promise<NativeEditResult>;
  previewScript(op: NativeScriptOperation): Promise<NativeEditResult>;
  script(op: NativeScriptOperation): Promise<NativeEditResult>;
  previewRestore(op: NativeRestoreOperation): Promise<NativeEditResult>;
  restore(op: NativeRestoreOperation): Promise<NativeEditResult>;
  previewBrush(op: NativeBrushOperation): Promise<NativeEditResult>;
  brush(op: NativeBrushOperation): Promise<NativeEditResult>;
  previewMove(op: NativeMoveOperation): Promise<NativeEditResult>;
  moveRegion(op: NativeMoveOperation): Promise<NativeEditResult>;
  /** The lowest and highest heights blocks can be at in the chunk holding x, z; null where it is not generated. */
  heightRange(dimension: Dimension, x: number, z: number): number[] | null;
  /** The kinds of tree the world's version has the blocks of. */
  treeKinds(): { id: string; name: string; crown: string }[];
  featureKinds(): { id: string; name: string; group: string; block: string }[];
  apply(op: NativeEditOperation): Promise<NativeEditResult>;
  undo(): Promise<NativeEditResult>;
  redo(): Promise<NativeEditResult>;
  history(): HistoryEntry[];
  /** How far the step running has come, in chunks, or in files with the part of a save; null when none runs. */
  progress(): { done: number; total: number; step?: string | null } | null;
  /** Stops the operation or preview running before its next chunk. */
  cancel(): void;
  save(): Promise<{ operations: number; files: number }>;
  discard(): Promise<{ operations: number; files: number }>;
}

export interface Native {
  scriptInfo(source: string): NativeScriptInfo;
  scanWorlds(folder: string): Promise<NativeScanEntry[]>;
  /** Drops the edits staged for a world; the world is not touched. */
  discardStaged(folder: string): Promise<void>;
  readWorld(folder: string): Promise<NativeWorldInfo>;
  VerifyJob: new (folder: string) => NativeVerifyJob;
  ConvertJob: new (source: string, out: string, target: string, name: string, player?: string | null) => NativeConvertJob;
  convertTargets(dataVersion: number, bedrock: boolean): { id: string; name: string }[];
  listBackups(folder: string): Promise<NativeBackup[]>;
  backUp(folder: string): Promise<NativeBackup[]>;
  /** Puts the world back to a backup; the state before is backed up first and staged edits are dropped. */
  restoreBackup(folder: string, id: string): Promise<{ backups: NativeBackup[]; changed: number; droppedStaged: boolean }>;
  readWorldData(folder: string): Promise<{
    dataVersion: number;
    settings: { key: string; value: { kind: string; value: string }; file: string; editable: boolean }[];
    rules: { id: string; value: { kind: string; value: string }; stored: boolean; group: string; name: string; description: string; defaultValue?: string | null; editable: boolean }[];
    rulesFile: string;
    groups: { key: string; name: string }[];
    /** False where Cubit reads the world's data only. */
    editable: boolean;
  }>;
  saveWorldData(
    folder: string,
    edits: { target: string; key: string; value: { kind: string; value: string }; file?: string; container?: string; count?: number; details?: NativeDetailsSpec; respawn?: NativeRespawn; path?: string[]; rawKey?: string }[],
  ): Promise<{ edits: number; files: number }>;
  /** The items of a world at this data version, with stack sizes, durability and names. */
  itemTable(dataVersion: number): { id: string; maxStack: number; maxDamage: number; name: string }[];
  /** The items and the enchantments of a Minecraft before 1.13, such as 1.7, by their names since. */
  oldItemTable(era: string): { id: string; maxStack: number; maxDamage: number; name: string }[];
  oldEnchantmentTable(era: string): { id: string; maxLevel: number; name: string; items: string[]; exclusive: string[] }[];
  /** The items Cubit puts in a Bedrock player's slots, by the Java item each is where Java has it. */
  bedrockItemTable(): { id: string; maxStack: number; maxDamage: number; name: string }[];
  /** The entity types a spawner makes in a world at this data version. */
  mobTable(dataVersion: number): { id: string; name: string; living: boolean }[];
  /** The entity types Bedrock's game makes, by the Java type each is where Java has it. */
  bedrockMobTable(): { id: string; name: string; living: boolean }[];
  rawFiles(folder: string): { file: string; bytes: number }[];
  readRaw(folder: string, file: string): Promise<NativeRawNode>;
  parseSnbt(text: string): { kind?: string | null; text?: string | null; error?: string | null };
  /** The enchantments of a world at this data version. */
  enchantmentTable(dataVersion: number): { id: string; maxLevel: number; name: string; items: string[]; exclusive: string[] }[];
  /** Bedrock's enchantments by Java's names, with the items the game puts each on and those it clashes with. */
  bedrockEnchantmentTable(): { id: string; maxLevel: number; name: string; items: string[]; exclusive: string[] }[];
  readPlayerData(
    folder: string,
    file: string,
  ): Promise<{
    file: string;
    values: { key: string; value: { kind: string; value: string }; editable: boolean }[];
    items: { container: string; slot: string; id: string; count: number; extra: string[]; details: NativeItemDetails }[];
    equipmentCompound: boolean;
    respawn?: NativeRespawn | null;
    /** False where Cubit reads the player only: a Bedrock world's, yet. */
    editable: boolean;
  }>;
  worldInUse(folder: string): Promise<boolean>;
  /** Opens a dimension of a world; the core knows where each version keeps it. */
  openViewer(world: string, dimension: Dimension, jars: string[]): Promise<NativeViewer>;
  /** The players a world has saved, most recently seen first. */
  readPlayers(folder: string): Promise<{ players: NativePlayer[]; unreadable: string[] }>;
  /** The face of a skin image, 8 x 8 RGBA, or null for a file that is not a skin. */
  skinFace(png: Buffer): Buffer | null;
  /** Each UUID's default face from the jars, 8 x 8 RGBA, or empty. */
  defaultFaces(jars: string[], uuids: string[]): Promise<Buffer[]>;
  /** Item icons from the game's files in `jars`, one per id, as palette entries, and the texture layers they draw from. */
  itemIcons(jars: string[], ids: string[]): Promise<{ size: number; level0: Buffer; icons: NativePaletteEntry[] }>;
  /** Opens a world's stage for editing. */
  openEditor(world: string): Promise<NativeEditor>;
  /** What the clipboard, shared by every world of the session, holds. */
  clipboard(): NativeClipboardInfo | null;
  /** How many of each block the copy holds; null without one. */
  clipboardCount(): CountResult | null;
  /** How many requested chunks of the game's temporary world are not saved whole yet. */
  gameChunksWaiting(world: string, dimension: string, chunks: number[]): Promise<number>;
  /** Opens a structure file (.schem, .nbt, .litematic, .mcstructure, .schematic) as the clipboard. */
  importStructure(path: string): Promise<NativeClipboardInfo>;
  /** Saves the clipboard as a structure file, in the format its extension names. */
  exportStructure(path: string): Promise<void>;
  /** A lasso's outline (corners as x, z pairs), nine numbers an edge; null past 16 million columns. */
  lassoOutline(points: number[], minY: number, maxY: number): { outline: number[]; step: number } | null;
  expressionProblem(text: string, shape: boolean): string | null | undefined;
  regionOutline(region: NativeRegion): { outline: number[]; step: number; blocks: number; from: number[]; to: number[] } | null;
}

export function loadNative(): Native {
  const file = app.isPackaged
    ? path.join(process.resourcesPath, 'native', 'cubit_node.node')
    : path.join(__dirname, '..', '..', 'native', 'cubit_node.node');
  const native = require(file) as Native;
  const trace = process.env.CUBIT_TRACE;
  return trace ? traced(native, 'native', (line) => appendFileSync(trace, `${line}\n`)) : native;
}

/**
 * With CUBIT_TRACE naming a file, every call into the core is written to it
 * as it starts and as it ends (a promise's when it settles), each line at
 * once: a call that never returns, such as one that blocks the main process,
 * is the start without an end. Objects the core gives back (a viewer, an
 * editor) are traced the same way.
 */
let traceCalls = 0;
function traced<T extends object>(target: T, name: string, log: (line: string) => void): T {
  const isCoreObject = (v: unknown): v is object =>
    typeof v === 'object' && v !== null && !Array.isArray(v) && !Buffer.isBuffer(v) && !ArrayBuffer.isView(v) && Object.getPrototypeOf(v) !== Object.prototype;
  const wrap = (v: unknown, of: string): unknown => (isCoreObject(v) ? traced(v, `${of}()`, log) : v);
  return new Proxy(target, {
    get(obj, key) {
      const value: unknown = Reflect.get(obj, key, obj);
      if (typeof value !== 'function' || typeof key !== 'string') return value;
      // A class of the core (such as VerifyJob): made with new, its objects traced.
      if (/^[A-Z]/.test(key)) {
        return new Proxy(value, {
          construct(Class, args) {
            log(`${new Date().toISOString()} new ${name}.${key}`);
            return traced(Reflect.construct(Class, args) as object, `new ${key}`, log);
          },
        });
      }
      return (...args: unknown[]) => {
        const id = ++traceCalls;
        const call = `#${id} ${name}.${key}`;
        const started = performance.now();
        const ms = () => (performance.now() - started).toFixed(1);
        log(`${new Date().toISOString()} start ${call}`);
        let result: unknown;
        try {
          result = (value as (...a: unknown[]) => unknown).apply(obj, args);
        } catch (e) {
          log(`${new Date().toISOString()} threw ${call} after ${ms()} ms: ${String(e)}`);
          throw e;
        }
        if (result instanceof Promise) {
          log(`${new Date().toISOString()} pending ${call}, returned after ${ms()} ms`);
          return result.then(
            (v) => {
              log(`${new Date().toISOString()} end ${call} after ${ms()} ms`);
              return wrap(v, `${name}.${key}`);
            },
            (e) => {
              log(`${new Date().toISOString()} failed ${call} after ${ms()} ms: ${String(e)}`);
              throw e;
            },
          );
        }
        log(`${new Date().toISOString()} end ${call} after ${ms()} ms`);
        return wrap(result, `${name}.${key}`);
      };
    },
  });
}

/** A line of text; the core reads no colour as a missing `color`, and gives one back as null or missing. */
export interface NativeTextLine {
  text: string;
  color?: string | null;
  bold: boolean;
  italic: boolean;
}

/** A line as the core takes it: `color` left out for none, never null. */
export type NativeTextLineSpec = Omit<NativeTextLine, 'color'> & { color?: string };

/** What to change of a stack's extra data, as the core takes it: `removeName` takes the name away. */
export interface NativeDetailsSpec {
  name?: NativeTextLineSpec;
  removeName?: boolean;
  lore?: NativeTextLineSpec[];
  enchantments?: { id: string; level: number }[];
  damage?: number;
  unbreakable?: boolean;
}

export interface NativeItemDetails {
  name?: NativeTextLine | null;
  nameRich: boolean;
  lore: NativeTextLine[];
  loreRich: boolean;
  enchantments: { id: string; level: number }[];
  damage?: number | null;
  maxDamage?: number | null;
  unbreakable: boolean;
  other: string[];
}

/** A respawn point as the core gives and takes it. */
export interface NativeRespawn {
  pos: number[];
  dimension: string;
  yaw: number;
  pitch: number;
  forced: boolean;
}

/** A tag of a data file as the core gives it. */
export interface NativeRawNode {
  name: string;
  kind: string;
  value?: string | null;
  len: number;
  children: NativeRawNode[];
  known?: string | null;
}
