/**
 * IPC handlers. Every handler checks that the call comes from the app's own
 * page and validates its arguments; world folders must come from the latest
 * library scan, so the renderer cannot point the core at arbitrary paths.
 */
import fs from 'node:fs/promises';
import { existsSync } from 'node:fs';
import path from 'node:path';
import { app, BrowserWindow, clipboard, dialog, ipcMain, shell, type IpcMainInvokeEvent } from 'electron';

import type { ConvertResult, ConvertTarget, FormulaOrigin, GearSlot, HoleChoice, MobTableEntry, ObjectSlot, SpawnerKey, WorldInfo, BiomeMap, BiomeOperation, DataEdit, DataValue, DetailsChange, EnchantmentTableEntry, ItemDetails, ItemIcons, ItemTableEntry, PaletteEntry, PlaceInfo, PlayerData, RawFileEntry, RawNode, RespawnPoint, SnbtValue, TextLine, WorldData } from '../src/shared/api';
import { PLACE_DATA_VERSION, type GamePlaceKind, type GamePlacement } from '../src/shared/api';
import type { ScriptInfo, ScriptOperation, ScriptSetting, ClipboardFit, ClipboardInfo, CopyResult, Dimension, BrushOperation, EditOperation, EditResult, MoveOperation, OverlayOperation, Palette, TerrainOperation, PasteOperation, PickHit, PlayerFace, PlayerList, ChunkData, ChunkOperation, ChunkPart, ObjectEdit, ObjectEntry, ObjectKey, ObjectOperation, ObjectView, RegionSpec, RemoveEntitiesOperation, RestoreOperation, SignSide, SmoothOperation, StackOperation, VerifyFinding, VerifyResult, ViewerInfo, WorldPictureResult, WorldPreviewResult } from '../src/shared/api';
import { jarsFor, localJarsFor } from './gameAssets';
import { EULA_URL, GAME_SUCCESS, type GameProgress, type GameServers } from './gameServer';
import { logError, logPath } from './log';
import { EYE_HEIGHT } from '../src/lib/players';
import { onlyAroundSpawn, seedVersions } from '../src/lib/worldData';
import { Skins } from './skins';
import { pathKey, type WorldLibrary } from './library';
import { SCRIPT_BYTES, type ScriptLibrary } from './scripts';
import { STRUCTURE_EXTENSIONS, type StructureLibrary } from './structures';
import type { Updates } from './updates';
import type { WorldPictures } from './worldPictures';
import type { Native, NativeScriptOperation, NativeClipboardInfo, NativeDetailsSpec, NativeItemDetails, NativeRawNode, NativeTextLine, NativeTextLineSpec, NativeCopyResult, NativeEditOperation, NativeEditor, NativeEditResult, NativeBiomeOperation, NativeMoveOperation, NativeOverlayOperation, NativePasteOperation, NativeChunkOperation, NativeObjectEditSpec, NativeObjectKey, NativeObjectOperation, NativeRegion, NativeRemoveEntitiesOperation, NativeRestoreOperation, NativeSignSide, NativeSmoothOperation, NativeStackOperation, NativeTerrainOperation, NativeBrushOperation, NativePaletteEntry, NativePaletteLayer, NativeVerifyFinding, NativeConvertJob, NativeVerifyJob, NativeViewer, NativeViewerTextures } from './native';

const MAX_ICON_BYTES = 1024 * 1024;
const PNG_SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
const PROGRESS_INTERVAL_MS = 120;

/** Generating land from the seed was cancelled: nothing changed. */
class GenerationCancelled extends Error {
  constructor() {
    super('Cancelled');
  }
}
const MAX_CLIPBOARD_CHARS = 16 * 1024 * 1024;

function requireString(value: unknown, name: string): string {
  if (typeof value !== 'string' || value.length === 0 || value.length > 4096) {
    throw new Error(`${name} must be a non-empty string`);
  }
  return value;
}

/** An item's id, as the game writes it. */
const ITEM_ID = /^[a-z0-9_.-]+:[a-z0-9_./-]+$/;

/** A line of text as the page sends it: one line, a colour the game knows (by name or #rrggbb), its style. */
const textLineOk = (t: unknown): t is TextLine => {
  const l = t as Partial<TextLine> | null;
  return (
    !!l &&
    typeof l.text === 'string' &&
    l.text.length <= 1024 &&
    !/[\r\n]/.test(l.text) &&
    (l.color === null || (typeof l.color === 'string' && /^(#[0-9a-fA-F]{6}|[a-z_]{3,16})$/.test(l.color))) &&
    typeof l.bold === 'boolean' &&
    typeof l.italic === 'boolean'
  );
};

/** A change to a stack's extra data as the page sends it; the core checks it against the version. */
function detailsOk(value: unknown): value is DetailsChange {
  const d = value as DetailsChange | null;
  if (!d || typeof d !== 'object') return false;
  const parts = ['name', 'lore', 'enchantments', 'damage', 'unbreakable'] as const;
  if (!parts.some((k) => k in d) || Object.keys(d).some((k) => !(parts as readonly string[]).includes(k))) return false;
  return (
    (!('name' in d) || d.name === null || textLineOk(d.name)) &&
    (d.lore === undefined || (Array.isArray(d.lore) && d.lore.length <= 256 && d.lore.every(textLineOk))) &&
    (d.enchantments === undefined ||
      (Array.isArray(d.enchantments) &&
        d.enchantments.length <= 128 &&
        d.enchantments.every((e) => !!e && typeof e.id === 'string' && ITEM_ID.test(e.id) && Number.isInteger(e.level) && e.level >= 1 && e.level <= 255))) &&
    (d.damage === undefined || (Number.isInteger(d.damage) && d.damage >= 0 && d.damage <= 2_147_483_647)) &&
    (d.unbreakable === undefined || typeof d.unbreakable === 'boolean')
  );
}

/** A line as the core takes it: no colour is a missing one, as the binding takes no null. */
const lineSpec = ({ text, color, bold, italic }: TextLine): NativeTextLineSpec => (color === null ? { text, bold, italic } : { text, color, bold, italic });

/** A data file named relative to the world: .dat, no way out of the folder. */
const isDataFile = (f: unknown): f is string => typeof f === 'string' && f.length <= 512 && f.endsWith('.dat') && !f.split(/[\\/]/).some((p) => p === '..' || p === '') && !/^[a-zA-Z]:|^[\\/]/.test(f);

/** A chunk's x or z as the page sends it. */
function chunkAt(n: unknown): number {
  if (!Number.isInteger(n) || Math.abs(n as number) > 1_875_000) throw new Error('A chunk is named by its x and z, whole numbers within the world');
  return n as number;
}

const rawNodeOf = (n: NativeRawNode): RawNode => ({ name: n.name, kind: n.kind, value: n.value ?? null, len: n.len, children: n.children.map(rawNodeOf), known: n.known ?? null });

/** A respawn point as the page sends it; the core checks it against the world's border and version. */
function respawnOk(value: unknown): value is RespawnPoint {
  const r = value as Partial<RespawnPoint> | null;
  return (
    !!r &&
    Array.isArray(r.pos) &&
    r.pos.length === 3 &&
    r.pos.every((n) => Number.isInteger(n) && Math.abs(n) <= 30_000_000) &&
    typeof r.dimension === 'string' &&
    /^[a-z0-9_.-]+:[a-z0-9_./-]+$/.test(r.dimension) &&
    Number.isFinite(r.yaw) &&
    Number.isFinite(r.pitch) &&
    typeof r.forced === 'boolean'
  );
}

/** The core's form of a change: a name taken away is `removeName`. */
function detailsSpec(d: DetailsChange): NativeDetailsSpec {
  const spec: NativeDetailsSpec = {};
  if (d.name === null) spec.removeName = true;
  else if (d.name) spec.name = lineSpec(d.name);
  if (d.lore) spec.lore = d.lore.map(lineSpec);
  if (d.enchantments) spec.enchantments = d.enchantments;
  if (d.damage !== undefined) spec.damage = d.damage;
  if (d.unbreakable !== undefined) spec.unbreakable = d.unbreakable;
  return spec;
}

const lineOf = (t: NativeTextLine): TextLine => ({ text: t.text, color: t.color ?? null, bold: t.bold, italic: t.italic });

function detailsOf(d: NativeItemDetails): ItemDetails {
  return {
    name: d.name ? lineOf(d.name) : null,
    nameRich: d.nameRich,
    lore: d.lore.map(lineOf),
    loreRich: d.loreRich,
    enchantments: d.enchantments,
    damage: d.damage ?? null,
    maxDamage: d.maxDamage ?? null,
    unbreakable: d.unbreakable,
    other: d.other,
  };
}

/** A palette entry from the core: a block's or an item's icon. */
function paletteEntry(e: NativePaletteEntry): PaletteEntry {
  const layer = (l: NativePaletteLayer) => ({ texture: l.texture, tint: l.tint ?? null });
  return {
    id: e.id,
    state: e.state,
    kind: e.kind === 'cube' || e.kind === 'flat' || (e.kind === 'picture' && e.picture) ? (e.kind as PaletteEntry['kind']) : 'none',
    top: e.top.map(layer),
    south: e.south.map(layer),
    east: e.east.map(layer),
    flat: e.flat.map(layer),
    ...(e.picture ? { picture: new Uint8Array(e.picture) } : {}),
    tags: e.tags,
  };
}

/** A player's file as the core names it: level.dat (the host before 26.1) or their own, in either layout. The core checks again. */
function isPlayerFile(file: unknown): file is string {
  return (
    typeof file === 'string' &&
    (file === 'level.dat' ||
      /^(playerdata|players\/data)\/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\.dat$/.test(file) ||
      // Up to 1.7.5 by the player's name.
      /^players\/[^/\\:]+\.dat$/.test(file) ||
      // A Bedrock world's players, by the key of their record in its database.
      file === '~local_player' ||
      /^player_server_[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(file))
  );
}

/**
 * The chunk to start at where a world has no spawn to start at: the one
 * nearest the middle of its chunks (x, z pairs), which is a chunk the world
 * has, where the middle itself may lie between its parts.
 */
export function middleChunk(positions: ArrayLike<number>): [number, number] {
  const n = positions.length / 2;
  let sx = 0;
  let sz = 0;
  for (let i = 0; i < positions.length; i += 2) {
    sx += positions[i]!;
    sz += positions[i + 1]!;
  }
  const [mx, mz] = [sx / n, sz / n];
  let best: [number, number] = [positions[0]!, positions[1]!];
  let bestDistance = Infinity;
  for (let i = 0; i < positions.length; i += 2) {
    const d = (positions[i]! - mx) ** 2 + (positions[i + 1]! - mz) ** 2;
    if (d < bestDistance) {
      bestDistance = d;
      best = [positions[i]!, positions[i + 1]!];
    }
  }
  return best;
}

/** What a script says of itself, as the page gets it: what is not there null. */
export function scriptInfo(native: Native, source: string): ScriptInfo {
  const i = native.scriptInfo(source);
  return {
    name: i.name ?? null,
    about: i.about ?? null,
    settings: i.settings.map((s) => ({ key: s.key, label: s.label, kind: s.kind as ScriptSetting['kind'], first: s.first, least: s.least ?? null, most: s.most ?? null, choices: s.choices })),
    problem: i.problem ?? null,
  };
}

export function registerIpc(win: BrowserWindow, native: Native, library: WorldLibrary, structures: StructureLibrary, pictures: WorldPictures, games: GameServers,
  updates: Updates, scripts: ScriptLibrary, isTrustedUrl: (url: string) => boolean): void {
  const trusted = (event: IpcMainInvokeEvent) => {
    const frame = event.senderFrame;
    if (!frame || frame !== win.webContents.mainFrame || !isTrustedUrl(frame.url)) {
      throw new Error('Request from an untrusted frame');
    }
  };
  /** The game version whose files draw a world: a Bedrock world's blocks are read as a Java version's. */
  // A Bedrock world, or a Java world from before 1.13, is drawn with another version's game files.
  const drawnAs = (info: WorldInfo | undefined | null) => info?.drawnAs ?? info?.version;
  const handle = (channel: string, fn: (event: IpcMainInvokeEvent, ...args: unknown[]) => unknown) =>
    ipcMain.handle(channel, (event, ...args) => {
      trusted(event);
      return fn(event, ...args);
    });
  const world = (value: unknown) => {
    const folder = library.resolveWorld(requireString(value, 'folder'));
    if (!folder) throw new Error('That world is not in the library');
    return folder;
  };

  handle('library:load', () => library.load());

  // Errors the page met, written to the log file. Sent without a reply, so a
  // failing page still gets them out.
  ipcMain.on('diagnostics:report', (event, value) => {
    if (event.senderFrame !== win.webContents.mainFrame || !isTrustedUrl(event.senderFrame.url)) return;
    const r = value as { kind?: unknown; message?: unknown; stack?: unknown } | null;
    const text = (v: unknown, max: number) => (typeof v === 'string' ? v.slice(0, max) : '');
    logError(`page ${text(r?.kind, 40) || 'error'}`, text(r?.message, 4000), text(r?.stack, 16000) || undefined);
  });
  handle('diagnostics:log-file', () => logPath());

  // The renderer has no clipboard permission; text is copied here instead.
  handle('clipboard:write-text', (_e, value) => {
    if (typeof value !== 'string' || value.length > MAX_CLIPBOARD_CHARS) throw new Error('text must be a string');
    clipboard.writeText(value);
  });

  // About Cubit: versions, where the log is, and the notices the build ships with.
  const SOURCE_URL = 'https://github.com/BerndHagen/Cubit-World-Editor';
  handle('about:info', async () => {
    const resources = app.isPackaged ? process.resourcesPath : path.join(__dirname, '..', '..', 'resources');
    const notices = await fs.readFile(path.join(resources, 'THIRD-PARTY-NOTICES.txt'), 'utf8').catch(() => null);
    return { electron: process.versions.electron, chrome: process.versions.chrome, node: process.versions.node, logFile: logPath(), notices, source: SOURCE_URL };
  });
  handle('scripts:help', () => shell.openExternal(`${SOURCE_URL}/blob/main/docs/scripts.md`));
  handle('about:open-source', () => shell.openExternal(SOURCE_URL));
  handle('updates:state', () => updates.state());
  handle('updates:daily', () => updates.daily());
  handle('updates:ask', () => updates.ask());
  handle('updates:automatic', (_e, value) => updates.setAutomatic(value === true));
  handle('updates:open', () => shell.openExternal(updates.page()));
  handle('about:show-log', () => shell.showItemInFolder(logPath()));

  // The text editing commands of the context menus, done as the keyboard's would be, on what has focus.
  const EDIT_COMMANDS = ['undo', 'redo', 'cut', 'copy', 'paste', 'delete', 'selectAll'] as const;
  handle('edit:command', (_e, value) => {
    const command = EDIT_COMMANDS.find((c) => c === value);
    if (!command) throw new Error('not an editing command');
    win.webContents[command]();
  });

  handle('library:add-source', async () => {
    // Automated checks name the folder instead of answering the dialog.
    const testAdd = process.env['CUBIT_TEST_ADD_FOLDER'];
    const result = testAdd ? { canceled: false, filePaths: [testAdd] } : await dialog.showOpenDialog(win, {
      title: 'Add a world folder, a folder of worlds or a server folder',
      properties: ['openDirectory'],
    });
    const folder = result.filePaths[0];
    if (result.canceled || !folder) return null;
    return library.addPaths([folder]);
  });
  // Folders dropped on the window: the user handed them over.
  handle('library:add-paths', async (_e, value) => {
    if (!Array.isArray(value) || value.length === 0 || value.length > 64) throw new Error('Name up to 64 dropped folders');
    return library.addPaths(value.map((v) => requireString(v, 'path')));
  });

  handle('library:remove-source', async (_e, value) => {
    await library.removeSource(requireString(value, 'path'));
    return library.load();
  });

  handle('world:icon', async (_e, value) => {
    const file = path.join(world(value), 'icon.png');
    try {
      const stat = await fs.stat(file);
      if (!stat.isFile() || stat.size > MAX_ICON_BYTES) return null;
      const bytes = await fs.readFile(file);
      if (!bytes.subarray(0, 8).equals(PNG_SIGNATURE)) return null;
      return `data:image/png;base64,${bytes.toString('base64')}`;
    } catch {
      return null;
    }
  });

  handle('world:show-in-folder', (_e, value) => {
    shell.showItemInFolder(path.join(world(value), 'level.dat'));
  });

  const toFinding = (f: NativeVerifyFinding): VerifyFinding => ({
    file: f.file,
    chunkX: f.chunkX ?? undefined,
    chunkZ: f.chunkZ ?? undefined,
    message: f.message,
  });

  let active: NativeVerifyJob | null = null;
  // The game rewrites region files in place while a world is open, so a
  // check could report damage that is not there, and a backup could copy it.
  const refuseInUse = async (folder: string) => {
    if (await native.worldInUse(folder)) {
      throw new Error('The world is open in Minecraft or a server. Close it there first.');
    }
  };

  handle('world:backups', (_e, value) => native.listBackups(world(value)));
  handle('world:back-up', async (_e, value) => {
    const folder = world(value);
    await refuseInUse(folder);
    return native.backUp(folder);
  });
  handle('world:restore-backup', async (_e, value, id) => {
    const folder = world(value);
    if (typeof id !== 'string' || !/^[\w.-]{1,80}$/.test(id)) throw new Error('A backup is named by its id');
    if (editor && editorFolder && pathKey(editorFolder) === pathKey(folder)) throw new Error('This world is open for editing; go back to the library first');
    await refuseInUse(folder);
    return native.restoreBackup(folder, id);
  });

  handle('world:data', async (_e, value): Promise<WorldData> => {
    const d = await native.readWorldData(world(value));
    const kind = (k: string): DataValue['kind'] => (k === 'bool' || k === 'int' || k === 'float' ? k : 'text');
    return {
      dataVersion: d.dataVersion,
      settings: d.settings.map((s) => ({ key: s.key, value: { kind: kind(s.value.kind), value: s.value.value }, file: s.file, editable: s.editable })),
      rules: d.rules.map((r) => ({ id: r.id, value: { kind: kind(r.value.kind), value: r.value.value }, stored: r.stored, group: r.group, name: r.name, description: r.description, defaultValue: r.defaultValue ?? null, editable: r.editable })),
      rulesFile: d.rulesFile,
      groups: d.groups,
      editable: d.editable,
    };
  });
  handle('world:player-data', async (_e, value, file): Promise<PlayerData> => {
    if (!isPlayerFile(file)) throw new Error('That is not a player of the world');
    const p = await native.readPlayerData(world(value), file);
    const kind = (k: string): DataValue['kind'] => (k === 'bool' || k === 'int' || k === 'float' ? k : 'text');
    return {
      file: p.file,
      values: p.values.map((v) => ({ key: v.key, value: { kind: kind(v.value.kind), value: v.value.value }, editable: v.editable })),
      items: p.items.map((i) => ({ container: i.container === 'ender_chest' ? 'ender_chest' : 'inventory', slot: i.slot, id: i.id, count: i.count, extra: i.extra, details: detailsOf(i.details) })),
      equipmentCompound: p.equipmentCompound,
      respawn: p.respawn ? { pos: [p.respawn.pos[0] ?? 0, p.respawn.pos[1] ?? 0, p.respawn.pos[2] ?? 0], dimension: p.respawn.dimension, yaw: p.respawn.yaw, pitch: p.respawn.pitch, forced: p.respawn.forced } : null,
      editable: p.editable,
    };
  });
  /** A Minecraft of before 1.13 as WorldSummary.era names it. */
  const isEra = (table: unknown): table is `1.${number}` => typeof table === 'string' && /^1\.\d{1,2}$/.test(table);
  handle('world:items', async (_e, table): Promise<ItemTableEntry[]> => {
    if (table === 'bedrock') return native.bedrockItemTable();
    if (isEra(table)) return native.oldItemTable(table);
    if (!Number.isInteger(table)) throw new Error('items take a data version or bedrock');
    return native.itemTable(table as number);
  });
  handle('world:mobs', async (_e, table): Promise<MobTableEntry[]> => {
    if (table === 'bedrock') return native.bedrockMobTable();
    if (!Number.isInteger(table)) throw new Error('mobs take a data version or bedrock');
    return native.mobTable(table as number);
  });
  handle('world:raw-files', async (_e, value): Promise<RawFileEntry[]> => native.rawFiles(world(value)));
  handle('world:raw-read', async (_e, value, file): Promise<RawNode> => {
    if (!isDataFile(file)) throw new Error('That is not a data file of the world');
    return rawNodeOf(await native.readRaw(world(value), file));
  });
  handle('world:parse-snbt', async (_e, text): Promise<SnbtValue> => {
    if (typeof text !== 'string' || text.length > 1_000_000) throw new Error('A value is text');
    const r = native.parseSnbt(text);
    return { kind: r.kind ?? null, text: r.text ?? null, error: r.error ?? null };
  });
  handle('world:enchantments', async (_e, table): Promise<EnchantmentTableEntry[]> => {
    if (table === 'bedrock') return native.bedrockEnchantmentTable();
    if (isEra(table)) return native.oldEnchantmentTable(table);
    if (!Number.isInteger(table)) throw new Error('enchantments take a data version or bedrock');
    return native.enchantmentTable(table as number);
  });
  handle('world:save-data', async (_e, value, edits) => {
    const folder = world(value);
    const ok = (e: unknown): e is DataEdit => {
      const d = e as Partial<DataEdit> | null;
      if (!d || !['setting', 'rule', 'player', 'remove_item', 'set_item', 'item_count', 'item_details', 'respawn', 'raw_set', 'raw_add', 'raw_remove'].includes(d.target ?? '')) return false;
      if (d.target === 'raw_set' || d.target === 'raw_add' || d.target === 'raw_remove') {
        // The core checks the file is one of the world's data files and the path is there.
        return (
          isDataFile(d.file) &&
          Array.isArray(d.path) &&
          d.path.length <= 512 &&
          d.path.every((p) => typeof p === 'string' && p.length <= 1024) &&
          !!d.value &&
          typeof d.value.value === 'string' &&
          d.value.value.length <= 1_000_000 &&
          (d.rawKey === undefined || (typeof d.rawKey === 'string' && d.rawKey.length > 0 && d.rawKey.length <= 1024))
        );
      }
      const item = d.target === 'remove_item' || d.target === 'set_item' || d.target === 'item_count' || d.target === 'item_details';
      const player = d.target === 'player' || d.target === 'respawn' || item;
      const counted = d.target === 'set_item' || d.target === 'item_count';
      return (
        typeof d.key === 'string' &&
        /^[\w:./-]{1,128}$/.test(d.key) &&
        !!d.value &&
        ['bool', 'int', 'float', 'text'].includes(d.value.kind) &&
        typeof d.value.value === 'string' &&
        d.value.value.length <= 512 &&
        (!player || isPlayerFile(d.file)) &&
        (!item || d.container === 'inventory' || d.container === 'ender_chest') &&
        (!counted || (Number.isInteger(d.count) && d.count! >= 1 && d.count! <= 99)) &&
        (d.target !== 'set_item' || ITEM_ID.test(d.value.value)) &&
        (d.target !== 'item_details' || detailsOk(d.details)) &&
        (d.target !== 'respawn' || d.respawn === null || respawnOk(d.respawn))
      );
    };
    if (!Array.isArray(edits) || edits.length === 0 || edits.length > 512 || !edits.every(ok)) throw new Error('Changes to world data are settings or rules with a value each');
    await refuseInUse(folder);
    return native.saveWorldData(
      folder,
      // A respawn point cleared goes to the core as none: its binding takes no null.
      (edits as DataEdit[]).map(({ details, respawn, ...e }) => ({ ...e, ...(details ? { details: detailsSpec(details) } : {}), ...(respawn ? { respawn } : {}) })),
    );
  });

  handle('world:verify', async (event, value): Promise<VerifyResult> => {
    const folder = world(value);
    if (active) throw new Error('A check is already running');
    await refuseInUse(folder);
    const job = new native.VerifyJob(folder);
    active = job;
    const sendProgress = () => {
      if (!event.sender.isDestroyed()) event.sender.send('world:verify-progress', { folder, ...job.progress() });
    };
    const timer = setInterval(sendProgress, PROGRESS_INTERVAL_MS);
    try {
      const result = await job.run();
      return { ...result, edition: result.edition === 'bedrock' ? 'bedrock' : 'java', warnings: result.warnings.map(toFinding), failures: result.failures.map(toFinding) };
    } finally {
      clearInterval(timer);
      sendProgress();
      active = null;
    }
  });

  handle('world:cancel-verify', () => active?.cancel());
  win.on('closed', () => active?.cancel());

  // Converting a world: one at a time, into a folder beside the game's other worlds or one the user chose.
  let converting: NativeConvertJob | null = null;
  const places = new Set<string>();
  handle('world:convert-targets', async (_e, value): Promise<ConvertTarget[]> => {
    const folder = world(value);
    const loaded = await library.load();
    const entry = loaded.entries.find((e) => e.folder === folder);
    if (!entry?.world) throw new Error('That world cannot be read');
    const placeOf = (edition: 'java' | 'bedrock') => loaded.sources.find((s) => s.isDefault && s.edition === edition && s.available)?.path ?? path.dirname(folder);
    const targets = native
      .convertTargets(entry.world.dataVersion ?? 0, entry.world.edition === 'bedrock')
      .map((t) => ({ ...t, place: placeOf(t.id === 'bedrock' ? 'bedrock' : 'java') }));
    for (const t of targets) places.add(t.place);
    return targets;
  });
  handle('world:choose-convert-place', async () => {
    // Automated checks name the folder instead of answering the dialog.
    const test = process.env['CUBIT_TEST_CONVERT_FOLDER'];
    const r = test ? { canceled: false, filePaths: [test] } : await dialog.showOpenDialog(win, { title: 'Where the new world goes', properties: ['openDirectory', 'createDirectory'] });
    const folder = r.filePaths[0];
    if (r.canceled || !folder) return null;
    places.add(folder);
    return folder;
  });
  handle('world:convert', async (event, value, target, name, place, player): Promise<ConvertResult> => {
    const folder = world(value);
    if (converting) throw new Error('A world is being converted already');
    if (typeof target !== 'string' || typeof name !== 'string' || !name.trim() || name.length > 100) throw new Error('A conversion needs what to convert to and a name');
    // Only folders this window offered or the user chose are written to.
    if (typeof place !== 'string' || !places.has(place)) throw new Error('Choose the folder for the new world');
    if (player !== null && typeof player !== 'string') throw new Error('A player is named by their file');
    await refuseInUse(folder);
    const stem = name.trim().replace(/[<>:"/\\|?*\u0000-\u001f]/g, '_').replace(/[. ]+$/, '') || 'World';
    let out = path.join(place, stem);
    for (let n = 2; existsSync(out); n++) out = path.join(place, `${stem} ${n}`);
    const job = new native.ConvertJob(folder, out, target, name.trim(), player);
    converting = job;
    const timer = setInterval(() => {
      if (!event.sender.isDestroyed()) event.sender.send('world:convert-progress', { folder, ...job.progress() });
    }, PROGRESS_INTERVAL_MS);
    try {
      const report = await job.run();
      return report.cancelled ? { folder: null, report, library: null } : { folder: out, report, library: (await library.addPaths([out])).library };
    } finally {
      clearInterval(timer);
      converting = null;
    }
  });
  handle('world:cancel-convert', () => converting?.cancel());
  win.on('closed', () => converting?.cancel());

  // The 3D viewer: one world at a time, read-only.
  let viewer: NativeViewer | null = null;
  let textures: NativeViewerTextures | null = null;
  /** What the open viewer draws structure pictures with: its game files and its world's version. */
  let viewerKey = '';
  const MAX_COLUMNS = 1024;

  handle('viewer:open', async (event, value, dim, at): Promise<ViewerInfo> => {
    const folder = world(value);
    const dimension: Dimension = dim === 'nether' || dim === 'end' ? dim : 'overworld';
    const given = Array.isArray(at) && at.length === 3 && at.every((c) => typeof c === 'number' && Number.isFinite(c) && Math.abs(c) < 30_000_000) ? (at as [number, number, number]) : null;
    const info = library.entry(folder)?.world;
    viewer = null;
    textures = null;
    viewerKey = '';
    const jars = await jarsFor(drawnAs(info), (progress) => {
      if (!event.sender.isDestroyed()) event.sender.send('viewer:progress', progress);
    });
    const opened = await native.openViewer(folder, dimension, jars.map((j) => j.jar));
    const positions = opened.chunkPositions();
    if (positions.length === 0) {
      throw new Error(`The ${dimension === 'overworld' ? 'Overworld' : dimension === 'nether' ? 'Nether' : 'End'} has no chunks yet.`);
    }
    // Start at the spawn in the overworld; elsewhere above the middle of the chunks.
    let start: [number, number, number];
    if (given) {
      start = given;
    } else if (dimension === 'overworld' && info?.spawn) {
      start = [info.spawn[0] + 0.5, info.spawn[1] + 24, info.spawn[2] + 0.5];
    } else {
      const [cx, cz] = middleChunk(positions);
      start = [cx * 16 + 8, 100, cz * 16 + 8];
    }
    // Never inside a tree or rock: up from a spawn's height, in the Nether wherever there is room under its roof.
    if (!given) {
      const at = start.map(Math.floor) as [number, number, number];
      const [low, high] = dimension === 'nether' ? [34, 118] : [at[1], at[1] + 160];
      start[1] += opened.clearHeight(at[0], at[1], at[2], low, high) - at[1];
    }
    // At the edge of the land the game has made it faces the land, as the library's picture does; a place asked for keeps its own way.
    const yaw = given ? null : opened.facingLand(Math.floor(start[0]), Math.floor(start[2]), PREVIEW_RADIUS);
    textures = opened.textures();
    viewer = opened;
    viewerKey = `${jars.map((j) => j.jar).join('|')}#${info?.dataVersion ?? info?.edition ?? ''}`;
    return {
      textureSize: textures.size,
      textureLayers: textures.layers,
      start,
      ...(typeof yaw === 'number' ? { yaw } : {}),
      chunks: positions.length / 2,
      assets: jars.map((j) => j.version),
    };
  });

  handle('viewer:textures', () => {
    if (!textures) throw new Error('No world is open for viewing');
    return textures.levels;
  });

  handle('viewer:paste-preview', async (_e, quarters, mirror) => {
    if (!viewer) throw new Error('No world is open for viewing');
    if (![0, 1, 2, 3].includes(quarters as number) || !['none', 'north_south', 'east_west'].includes(mirror as string)) {
      throw new Error('A preview needs a turn of 0 to 3 quarters and a mirror');
    }
    return viewer.pastePreview(quarters as number, mirror as string);
  });
  // The schematic library: files of one folder, pictures drawn in the open world's version.
  handle('structures:list', (_e, value) => structures.list(value === null || value === undefined ? null : requireString(value, 'folder')));
  handle('structures:choose-folder', async () => {
    const current = await structures.defaultFolder();
    const r = await dialog.showOpenDialog(win, {
      title: 'Choose the folder that holds your schematics',
      ...(current ? { defaultPath: current } : {}),
      properties: ['openDirectory'],
    });
    const folder = r.canceled ? undefined : r.filePaths[0];
    if (!folder) return null;
    const listed = await structures.list(folder);
    await structures.choose(folder);
    return listed;
  });
  handle('structures:use-folder', async (_e, value) => {
    const listed = await structures.list(requireString(value, 'folder'));
    await structures.choose(listed.folder!);
    return listed;
  });
  handle('structures:open-folder', async () => {
    const folder = structures.current;
    if (!folder) throw new Error('No schematic folder is open');
    const failure = await shell.openPath(folder);
    if (failure) throw new Error(failure);
  });
  handle('structures:cached', (_e, value) => {
    if (!viewer) return null;
    return structures.cached(structures.file(value), viewerKey);
  });
  handle('structures:store', (_e, value, info, picture) => {
    if (!viewer) throw new Error('No world is open for viewing');
    return structures.store(structures.file(value), viewerKey, info, picture);
  });
  handle('structures:preview', async (_e, value) => {
    if (!viewer) throw new Error('No world is open for viewing');
    const p = await viewer.structurePreview(structures.file(value));
    const c = p.content?.length === 6 ? (p.content as [number, number, number, number, number, number]) : null;
    return { mesh: p.mesh ?? null, size: [p.size[0] ?? 0, p.size[1] ?? 0, p.size[2] ?? 0], content: c, blocks: p.blocks, dataVersion: p.dataVersion, unknown: p.unknown, tooLarge: p.tooLarge, scale: p.scale };
  });

  handle('viewer:mesh', (_e, value) => {
    if (!viewer) throw new Error('No world is open for viewing');
    if (!Array.isArray(value) || value.length % 2 !== 0 || value.length > MAX_COLUMNS * 2) {
      throw new Error('columns must be up to 1024 x, z pairs');
    }
    if (!value.every((v) => Number.isInteger(v) && Math.abs(v as number) < 2_000_000)) {
      throw new Error('columns must be chunk coordinates');
    }
    return viewer.mesh(value as number[]);
  });

  handle('viewer:worldgen', () => {
    if (!viewer) throw new Error('No world is open for viewing');
    return viewer.worldgen();
  });
  handle('viewer:palette', async (): Promise<Palette> => {
    if (!viewer) throw new Error('No world is open for viewing');
    const palette = await viewer.palette();
    return { blocks: palette.blocks.map(paletteEntry), tabs: palette.tabs };
  });

  handle('world:item-icons', async (_e, value, ids): Promise<ItemIcons | null> => {
    const folder = world(value);
    // Every item of a version, for the item picker: about 1,700 in 26.3.
    if (!Array.isArray(ids) || ids.length > 2048 || !ids.every((id) => typeof id === 'string' && ITEM_ID.test(id))) {
      throw new Error('item icons take up to 2048 item ids');
    }
    // The game files already on this computer: item icons never download.
    const jars = await localJarsFor(drawnAs(library.entry(folder)?.world));
    if (jars.length === 0) return null;
    const drawn = await native.itemIcons(
      jars.map((j) => j.jar),
      ids as string[],
    );
    return { size: drawn.size, level0: new Uint8Array(drawn.level0), icons: drawn.icons.map(paletteEntry) };
  });

  handle('viewer:pick', async (_e, origin, direction, maxDistance, fluids): Promise<PickHit | null> => {
    if (!viewer) throw new Error('No world is open for viewing');
    const vector = (v: unknown) => Array.isArray(v) && v.length === 3 && v.every((c) => typeof c === 'number' && Number.isFinite(c));
    if (!vector(origin) || !vector(direction) || typeof maxDistance !== 'number' || typeof fluids !== 'boolean') {
      throw new Error('pick takes an origin, a direction, a distance and whether fluids stop the ray');
    }
    const hit = await viewer.pick(origin as number[], direction as number[], maxDistance, fluids);
    if (!hit) return null;
    return { ...hit, block: hit.block as [number, number, number], face: hit.face as PickHit['face'], biome: hit.biome ?? null };
  });

  handle('viewer:biomes', () => {
    if (!viewer) throw new Error('No world is open for viewing');
    return viewer.biomes();
  });
  handle('viewer:biome-map', async (_e, x, z, width, height, step): Promise<BiomeMap> => {
    if (!viewer) throw new Error('No world is open for viewing');
    const whole = (v: unknown, lo: number, hi: number) => Number.isInteger(v) && (v as number) >= lo && (v as number) <= hi;
    if (!whole(x, -30_000_000, 30_000_000) || !whole(z, -30_000_000, 30_000_000) || !whole(width, 1, 512) || !whole(height, 1, 512) || !whole(step, 1, 64)) {
      throw new Error('A biome map is a corner, 1 to 512 cells a side, and a cell of 1 to 64 blocks');
    }
    const map = await viewer.biomeMap(x as number, z as number, width as number, height as number, step as number);
    return { palette: map.palette, cells: Uint16Array.from(map.cells) };
  });
  handle('viewer:place-info', async (_e, x, y, z): Promise<PlaceInfo> => {
    if (!viewer) throw new Error('No world is open for viewing');
    const whole = (v: unknown) => Number.isInteger(v) && Math.abs(v as number) <= 30_000_000;
    if (!whole(x) || !whole(y) || !whole(z)) throw new Error('A place is three whole block coordinates');
    const r = await viewer.placeInfo(x as number, y as number, z as number);
    return { chunk: r.chunk ?? null, top: r.top ?? null, biome: r.biome ?? null };
  });

  handle('viewer:move', async (_e, kind, at, direction): Promise<[number, number, number] | null> => {
    if (!viewer) throw new Error('No world is open for viewing');
    const point = (v: unknown) => Array.isArray(v) && v.length === 3 && v.every((c) => typeof c === 'number' && Number.isFinite(c) && Math.abs(c) <= 30_000_000);
    if (!point(at)) throw new Error('A move starts at three coordinates');
    const [x, y, z] = at as [number, number, number];
    let r: number[] | null;
    if (kind === 'up') r = await viewer.floorAbove(x, y, z);
    else if (kind === 'down') r = await viewer.floorBelow(x, y, z);
    else if (kind === 'onto') r = await viewer.standAbove(Math.floor(x), Math.floor(y), Math.floor(z));
    else if (kind === 'through') {
      if (!point(direction)) throw new Error('Going through a wall needs the direction looked in');
      r = await viewer.through([x, y, z], direction as number[], EYE_HEIGHT);
    } else throw new Error('A move is up, down, onto or through');
    return r && r.length === 3 ? [r[0]!, r[1]!, r[2]!] : null;
  });

  handle('viewer:close', () => {
    viewer = null;
    textures = null;
  });

  // The library's turning preview: its own viewer, from game files already
  // on this computer, so selecting a world never downloads anything.
  // The latest preview's viewer is held, so its loaded game files stay
  // shared with a 3D view of the same version (see mesher_for in the core).
  const held: { preview: NativeViewer | null } = { preview: null };
  /** As far as the game's own default view reaches would be 12; 8 loads quickly and still shows the land around. */
  const PREVIEW_RADIUS = 8;
  /** A standing player's eyes above the block they stand on. */
  const EYE = 1.62;
  /** Where a preview looks where land lies all around: north-east, along the sun's path. */
  const PREVIEW_YAW = -Math.PI / 4;
  // The library's pictures of worlds: kept for each world as it is now, drawn by the page from `world:preview`.
  handle('world:picture', async (_e, value): Promise<WorldPictureResult> => {
    const folder = world(value);
    const info = library.entry(folder)?.world;
    if (!info) return { unavailable: "This world can't be read." };
    const jars = await localJarsFor(drawnAs(info));
    if (jars.length === 0) return { unavailable: `Opening the world downloads the game files for ${info.version ?? 'its version'}; its picture follows.` };
    const picture = await pictures.cached(folder, jars.map((j) => j.jar).join('|'));
    return picture ? { picture } : { draw: true };
  });
  handle('world:store-picture', async (_e, value, png) => {
    const folder = world(value);
    const jars = await localJarsFor(drawnAs(library.entry(folder)?.world));
    if (jars.length === 0) throw new Error('No game files to draw this world with');
    await pictures.store(folder, jars.map((j) => j.jar).join('|'), png);
  });
  handle('world:discard-staged', async (_e, value) => {
    const folder = world(value);
    if (editor && editorFolder && pathKey(editorFolder) === pathKey(folder)) throw new Error('This world is open for editing; discard its changes there');
    await native.discardStaged(folder);
    return library.load();
  });
  handle('world:preview', async (_e, value, key): Promise<WorldPreviewResult> => {
    const folder = world(value);
    const info = library.entry(folder)?.world;
    if (!info) return { unavailable: "This world can't be read." };
    held.preview = null;
    const jars = await localJarsFor(drawnAs(info));
    if (jars.length === 0) {
      return { unavailable: `The game files for ${drawnAs(info) ?? 'this version'} are not on this computer yet. Opening the world downloads them.` };
    }
    const opened = await native.openViewer(folder, 'overworld', jars.map((j) => j.jar));
    let spawn: [number, number, number];
    if (info.spawn) {
      spawn = [info.spawn[0], info.spawn[1], info.spawn[2]];
    } else {
      const positions = opened.chunkPositions();
      if (positions.length === 0) return { unavailable: 'The Overworld has no chunks yet.' };
      const [cx, cz] = middleChunk(positions);
      spawn = [cx * 16 + 8, 320, cz * 16 + 8];
    }
    // Stand on the surface at the spawn, as the game puts a player there: the stored
    // height can lie below the surface, which would stand the camera in a cave.
    const around = await opened.panorama(spawn[0], 4096, spawn[2], PREVIEW_RADIUS);
    if (around.columns === 0) return { unavailable: 'There are no chunks around the spawn.' };
    // In a pit the land around is hidden: then the eyes go just above the highest ground nearby.
    const ground = around.ground ?? spawn[1] - 1;
    const eyeY = Math.max(ground + 1 + EYE, (around.nearby ?? ground) + 2);
    held.preview = opened;
    const texturesKey = jars.map((j) => j.jar).join('|');
    const t = key === texturesKey ? null : opened.textures();
    return {
      preview: {
        texturesKey,
        textureSize: t?.size ?? 0,
        textureLayers: t?.layers ?? 0,
        textures: t ? t.levels : null,
        mesh: around.mesh,
        eye: [spawn[0] + 0.5, eyeY, spawn[2] + 0.5],
        // At the edge of the land the game has made, it faces the land, not the void beyond.
        yaw: around.towardLand ?? PREVIEW_YAW,
        radius: PREVIEW_RADIUS,
      },
    };
  });

  // Names: Paper and Spigot store them with the player; otherwise the game's
  // own user cache knows them: a server's beside its world, the game's own
  // (for singleplayer) beside its saves folder.
  const userCache = async (folder: string): Promise<Map<string, string>> => {
    const names = new Map<string, string>();
    for (const dir of [path.dirname(folder), path.dirname(path.dirname(folder))]) {
      try {
        const entries = JSON.parse(await fs.readFile(path.join(dir, 'usercache.json'), 'utf8')) as unknown;
        if (!Array.isArray(entries)) continue;
        for (const e of entries as { uuid?: unknown; name?: unknown }[]) {
          if (typeof e?.uuid === 'string' && typeof e.name === 'string' && !names.has(e.uuid.toLowerCase())) names.set(e.uuid.toLowerCase(), e.name);
        }
      } catch {
        // No cache there, or one the game is writing: names stay unknown.
      }
    }
    return names;
  };
  handle('world:players', async (_e, value): Promise<PlayerList> => {
    const folder = world(value);
    const [found, names] = await Promise.all([native.readPlayers(folder), userCache(folder)]);
    return {
      players: found.players.map((p) => ({
        uuid: p.uuid ?? null,
        host: p.host,
        name: p.name ?? (p.uuid ? names.get(p.uuid) : undefined) ?? null,
        position: p.position?.length === 3 ? (p.position as [number, number, number]) : null,
        rotation: p.rotation?.length === 2 ? (p.rotation as [number, number]) : null,
        dimension: p.dimension ?? null,
        lastSeen: p.lastSeen ?? null,
        file: p.file,
      })),
      unreadable: found.unreadable,
    };
  });
  const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
  const skins = new Skins(native);
  handle('world:faces', async (_e, value, uuids): Promise<PlayerFace[]> => {
    const folder = world(value);
    if (!Array.isArray(uuids) || uuids.length > 1000 || !uuids.every((u) => typeof u === 'string' && UUID.test(u))) {
      throw new Error('faces takes up to 1000 UUIDs');
    }
    const list = uuids as string[];
    // Their own skins first; the game's default face where an account has none or cannot be reached.
    const own = await Promise.all(list.map((u) => skins.lookup(u)));
    const jars = await localJarsFor(drawnAs(library.entry(folder)?.world));
    const defaults = jars.length > 0 ? await native.defaultFaces(jars.map((j) => j.jar), list) : list.map(() => Buffer.alloc(0));
    return list.map((_u, i) => {
      const mine = own[i]?.face;
      const fallback = defaults[i]?.length === 8 * 8 * 4 ? defaults[i]! : null;
      return { face: mine ?? fallback, own: Boolean(mine), name: own[i]?.name ?? null };
    });
  });

  // Staged editing of the world in view.
  let editor: NativeEditor | null = null;
  const BLOCK = /^[a-z0-9_.:-]+(\[[a-z0-9_]+=[a-z0-9_]+(,[a-z0-9_]+=[a-z0-9_]+)*\])?$/;
  const MAX_SPAN = 30_000_000;
  /** The largest radius, height or size of a shape, as the core allows. */
  const SHAPE_MAX = 512;
  /** An operation from the page, checked field by field, as the core takes it. */
  const operation = (value: unknown): NativeEditOperation => {
    const v = value as Partial<EditOperation> | null;
    const corner = (c: unknown) =>
      Array.isArray(c) && c.length === 3 && c.every((n) => Number.isInteger(n) && Math.abs(n as number) <= MAX_SPAN);
    const block = (b: unknown) => typeof b === 'string' && b.length <= 256 && BLOCK.test(b.replace(/\s+/g, ''));
    if (
      !v ||
      typeof v.name !== 'string' ||
      v.name.length > 200 ||
      (v.dimension !== 'overworld' && v.dimension !== 'nether' && v.dimension !== 'end') ||
      !corner(v.from) ||
      !corner(v.to) ||
      !Array.isArray(v.pattern) ||
      v.pattern.length === 0 ||
      v.pattern.length > 64 ||
      !v.pattern.every((e) => block(e?.block) && Number.isInteger(e?.weight) && e.weight >= 0 && e.weight <= 1_000_000) ||
      !(v.mask === null || Array.isArray(v.mask))
    ) {
      throw new Error('That operation is not complete: it needs a dimension, two corners, a pattern and, for a replace, a mask');
    }
    return {
      name: v.name,
      dimension: v.dimension,
      from: v.from as [number, number, number],
      to: v.to as [number, number, number],
      pattern: v.pattern.map((e) => ({ block: e.block.replace(/\s+/g, ''), weight: e.weight })),
      ...(v.mask ? { mask: maskOf(v.mask) ?? [] } : {}),
      ...(v.region !== undefined ? { region: regionOf(v.region) } : {}),
    };
  };
  const dimensionOf = (d: unknown): Dimension => {
    if (d !== 'overworld' && d !== 'nether' && d !== 'end') throw new Error('The dimension is overworld, nether or end');
    return d;
  };
  const coordinate = (n: unknown) => Number.isInteger(n) && Math.abs(n as number) <= MAX_SPAN;
  const expressionOk = (t: unknown): t is string => typeof t === 'string' && t.trim().length > 0 && t.length <= 2000;
  const originOk = (o: unknown): o is FormulaOrigin => o === 'scaled' || o === 'center' || o === 'world';
  /** A region from the page, checked, as the core takes it. */
  const regionOf = (value: unknown): NativeRegion => {
    const r = value as Partial<RegionSpec & { kind: string }> | null;
    const corner = (c: unknown) => Array.isArray(c) && c.length === 3 && c.every(coordinate);
    switch (r?.kind) {
      case 'box':
        if (corner(r.from) && corner(r.to)) return { kind: 'box', from: r.from as number[], to: r.to as number[] };
        break;
      case 'prism': {
        const points = r.points;
        if (Array.isArray(points) && points.length >= 1 && points.length <= 4096 && points.every((p) => Array.isArray(p) && p.length === 2 && p.every(coordinate)) && coordinate(r.minY) && coordinate(r.maxY)) {
          return { kind: 'prism', points: points.flat(), minY: r.minY as number, maxY: r.maxY as number };
        }
        break;
      }
      case 'brush': {
        const points = r.points;
        const shapeOk = r.shape === 'sphere' || r.shape === 'cylinder' || r.shape === 'cube';
        if (Array.isArray(points) && points.length >= 1 && points.length <= 65536 && points.every(corner) && typeof r.radius === 'number' && r.radius >= 0.5 && r.radius <= 64 && shapeOk) {
          return { kind: 'brush', points: points.flat(), radius: r.radius, shape: r.shape as string, ...(Number.isInteger(r.height) ? { height: r.height as number } : {}) };
        }
        break;
      }
      case 'wand':
        return { kind: 'wand' };
      case 'inscribed':
        if (corner(r.from) && corner(r.to) && (r.shape === 'ellipsoid' || r.shape === 'cylinder')) return { kind: 'inscribed', from: r.from as number[], to: r.to as number[], shape: r.shape };
        break;
      case 'convex': {
        const points = r.points;
        if (Array.isArray(points) && points.length >= 1 && points.length <= 64 && points.every(corner)) return { kind: 'convex', points: points.flat() };
        break;
      }
      case 'formula': {
        const parts = r.parts;
        if (Array.isArray(parts) && parts.length === 1 && (parts[0] as { kind?: unknown } | null)?.kind !== 'formula' && expressionOk(r.expression) && originOk(r.origin) && typeof r.hollow === 'boolean') {
          return { kind: 'formula', parts: [regionOf(parts[0])], expression: r.expression, origin: r.origin, hollow: r.hollow };
        }
        break;
      }
      case 'union': {
        const parts = r.parts;
        if (Array.isArray(parts) && parts.length >= 1 && parts.length <= 64 && parts.every((p) => !['union', 'formula'].includes((p as { kind?: string } | null)?.kind ?? ''))) return { kind: 'union', parts: parts.map(regionOf) };
        break;
      }
      case 'shell':
        if (corner(r.from) && corner(r.to) && typeof r.faces === 'boolean' && Number.isInteger(r.thickness) && (r.thickness as number) >= 1 && (r.thickness as number) <= 64) {
          return { kind: 'shell', from: r.from as number[], to: r.to as number[], faces: r.faces, thickness: r.thickness as number };
        }
        break;
      case 'shape': {
        const radii = r.radii;
        const count = { ellipsoid: 3, cylinder: 2, cone: 2, pyramid: 0 }[r.shape as string];
        const radiiOk = Array.isArray(radii) && radii.length === count && radii.every((v) => typeof v === 'number' && v >= 0 && v <= SHAPE_MAX);
        const levelsOk = r.shape === 'ellipsoid' || (Number.isInteger(r.levels) && r.levels !== 0 && Math.abs(r.levels as number) <= SHAPE_MAX);
        if (count !== undefined && corner(r.from) && radiiOk && levelsOk && typeof r.hollow === 'boolean') {
          return { kind: 'shape', shape: r.shape as string, from: r.from as number[], radii: radii as number[], levels: r.shape === 'ellipsoid' ? 1 : (r.levels as number), hollow: r.hollow };
        }
        break;
      }
      case 'line': {
        const points = r.points;
        if (Array.isArray(points) && points.length >= 1 && points.length <= 4096 && points.every(corner) && typeof r.radius === 'number' && r.radius >= 0 && r.radius <= 16) {
          if ((r.curved !== undefined && typeof r.curved !== 'boolean') || (r.hollow !== undefined && typeof r.hollow !== 'boolean')) break;
          return { kind: 'line', points: points.flat(), radius: r.radius, ...(r.curved ? { curved: true } : {}), ...(r.hollow ? { hollow: true } : {}) };
        }
        break;
      }
    }
    throw new Error('That selection is not one Cubit knows: a box, a lasso, a convex hull, a brush stroke, a magic wand selection, a box side, a shape, a line, or several of them');
  };
  /** Masks in WorldEdit's mask language, matching where any does; the core reads and checks each. */
  const maskOf = (m: unknown): string[] | undefined => {
    if (m === null || m === undefined) return undefined;
    if (!Array.isArray(m) || m.length > 64 || !m.every((b) => typeof b === 'string' && b.trim().length > 0 && b.length <= 1024)) {
      throw new Error('A mask is up to 64 masks of up to 1,024 characters');
    }
    return m.map((b: string) => b.trim());
  };
  const smoothOf = (value: unknown): NativeSmoothOperation => {
    const v = value as Partial<SmoothOperation> | null;
    if (!v || typeof v.name !== 'string' || v.name.length > 200 || !Number.isInteger(v.iterations) || (v.iterations as number) < 1 || (v.iterations as number) > 20) {
      throw new Error('Smoothing needs a name and 1 to 20 passes');
    }
    const mask = maskOf(v.mask);
    return { name: v.name, dimension: dimensionOf(v.dimension), region: regionOf(v.region), iterations: v.iterations as number, ...(mask ? { mask } : {}) };
  };
  const stackOf = (value: unknown): NativeStackOperation => {
    const v = value as Partial<StackOperation> | null;
    const d = v?.direction;
    if (!v || typeof v.name !== 'string' || v.name.length > 200 || !Number.isInteger(v.count) || (v.count as number) < 1 || (v.count as number) > 256 || !Array.isArray(d) || d.length !== 3 || d.map(Math.abs).reduce((a, b) => a + b, 0) !== 1 || typeof v.includeAir !== 'boolean') {
      throw new Error('A stack needs a name, 1 to 256 copies, a direction and whether air is included');
    }
    return { name: v.name, dimension: dimensionOf(v.dimension), region: regionOf(v.region), count: v.count as number, direction: d, includeAir: v.includeAir, biomes: v.biomes === true };
  };
  const patternOf = (p: unknown, allowEmpty: boolean): { block: string; weight: number }[] => {
    if (!Array.isArray(p) || (!allowEmpty && p.length === 0) || p.length > 64 || !p.every((e) => e && typeof e.block === 'string' && BLOCK.test(e.block.replace(/\s+/g, '')) && Number.isInteger(e.weight) && e.weight >= 0)) {
      throw new Error('A pattern is up to 64 blocks with whole-number weights');
    }
    return p.map((e: { block: string; weight: number }) => ({ block: e.block.replace(/\s+/g, ''), weight: e.weight }));
  };
  const biomeName = (b: unknown) => typeof b === 'string' && /^([a-z0-9_.-]+:)?[a-z0-9_./-]+$/.test(b.trim()) && b.length <= 200;
  const biomeOf = (value: unknown): NativeBiomeOperation => {
    const v = value as Partial<BiomeOperation> | null;
    if (!v || typeof v.name !== 'string' || v.name.length > 200 || !biomeName(v.biome)) throw new Error('Setting a biome needs a name and a biome, such as desert');
    if (v.only != null && (!Array.isArray(v.only) || v.only.length > 256 || !v.only.every(biomeName))) throw new Error('"Only where it is" lists biomes');
    return { name: v.name, dimension: dimensionOf(v.dimension), region: regionOf(v.region), biome: (v.biome as string).trim(), ...(v.only ? { only: v.only.map((b: string) => b.trim()) } : {}) };
  };
  const overlayOf = (value: unknown): NativeOverlayOperation => {
    const v = value as Partial<OverlayOperation> | null;
    if (!v || typeof v.name !== 'string' || v.name.length > 200 || !Number.isInteger(v.layers) || (v.layers as number) < 1 || (v.layers as number) > 64) {
      throw new Error('An overlay needs a name and 1 to 64 layers');
    }
    const mask = maskOf(v.mask);
    return { name: v.name, dimension: dimensionOf(v.dimension), region: regionOf(v.region), pattern: patternOf(v.pattern, false), layers: v.layers as number, ...(mask ? { mask } : {}) };
  };
  const terrainOf = (value: unknown): NativeTerrainOperation => {
    const v = value as Partial<TerrainOperation> | null;
    const kinds: readonly string[] = ['hollow', 'naturalize', 'delete', 'prune', 'drain', 'settle', 'deform', 'revolve'];
    if (!v || typeof v.name !== 'string' || v.name.length > 200 || !kinds.includes(v.kind as string) || !Number.isInteger(v.thickness) || (v.thickness as number) < 1 || (v.thickness as number) > 32) {
      throw new Error('Hollowing, naturalizing, deleting or pruning chunks, draining, settling, deforming or revolving needs a name, the kind and a shell 1 to 32 thick');
    }
    const minutes = v.inhabitedMinutes;
    if (minutes !== undefined && (!Number.isInteger(minutes) || minutes < 1 || minutes > 100000)) throw new Error('Chunks played in are kept for 1 to 100,000 minutes');
    const f = v.fluids;
    const fluids = f === undefined ? undefined : { water: f?.water === true, lava: f?.lava === true, waterlogged: f?.waterlogged === true };
    if ((v.kind === 'drain' || v.kind === 'settle') && !(fluids && (fluids.water || fluids.lava))) throw new Error('Draining or settling needs water, lava or both');
    if (v.kind === 'deform' && !(expressionOk(v.expression) && originOk(v.origin))) throw new Error('Deforming needs an expression of up to 2,000 characters and what its x, y and z are');
    const axis = v.axis;
    const axisOk = Array.isArray(axis) && axis.length === 2 && axis.every((n) => Number.isFinite(n) && Number.isInteger(n * 2) && Math.abs(n) <= MAX_SPAN);
    if (v.kind === 'revolve' && !(Number.isInteger(v.count) && v.count! >= 2 && v.count! <= 360 && axisOk)) throw new Error('Revolving needs 2 to 360 copies and the axis at whole or half blocks');
    return {
      name: v.name,
      dimension: dimensionOf(v.dimension),
      region: regionOf(v.region),
      kind: v.kind as TerrainOperation['kind'],
      thickness: v.thickness as number,
      pattern: patternOf(v.pattern, true),
      ...(minutes !== undefined ? { inhabitedMinutes: minutes } : {}),
      ...(fluids ? { fluids } : {}),
      ...(v.kind === 'deform' ? { expression: v.expression!, origin: v.origin!, ...(v.fromClipboard === true ? { fromClipboard: true } : {}) } : {}),
      ...(v.kind === 'revolve' ? { count: v.count!, axis: axis! } : {}),
    };
  };
  /** A terrain brush stroke as the page sends it: each number in its range; the core checks the rest. */
  const brushOf = (value: unknown): NativeBrushOperation => {
    const v = value as Partial<BrushOperation> | null;
    const kinds = ['morph', 'raise', 'lower', 'gravity', 'snow', 'thaw', 'green', 'flora', 'forest', 'tree', 'features', 'feature', 'flood', 'splatter', 'heightmap'];
    if (!v || typeof v.name !== 'string' || v.name.length > 200 || !kinds.includes(v.kind as string)) throw new Error('A brush stroke needs a name and a kind of brush');
    const whole = (n: unknown, lo: number, hi: number): number | undefined => {
      if (n === undefined) return undefined;
      if (!Number.isInteger(n) || (n as number) < lo || (n as number) > hi) throw new Error(`A brush setting is a whole number from ${lo} to ${hi}`);
      return n as number;
    };
    const op: NativeBrushOperation = { name: v.name, dimension: dimensionOf(v.dimension), region: regionOf(v.region), kind: v.kind as string };
    const set = <K extends keyof NativeBrushOperation>(k: K, x: NativeBrushOperation[K] | undefined) => {
      if (x !== undefined) op[k] = x;
    };
    set('erodeFaces', whole(v.erodeFaces, 0, 6));
    set('erodePasses', whole(v.erodePasses, 0, 20));
    set('dilateFaces', whole(v.dilateFaces, 0, 6));
    set('dilatePasses', whole(v.dilatePasses, 0, 20));
    set('density', whole(v.density, 0, 100));
    set('decay', whole(v.decay, 0, 10));
    set('seed', whole(v.seed, 0, Number.MAX_SAFE_INTEGER));
    set('size', whole(v.size, 1, 64));
    set('width', whole(v.width, 1, 4096));
    set('height', whole(v.height, 1, 4096));
    if (v.trees !== undefined) {
      if (!Array.isArray(v.trees) || v.trees.length === 0 || v.trees.length > 64 || !v.trees.every((t) => typeof t === 'string' && /^[a-z_]{1,40}$/.test(t))) throw new Error('A forest names its trees');
      op.trees = [...v.trees];
    }
    if (v.features !== undefined) {
      if (!Array.isArray(v.features) || v.features.length === 0 || v.features.length > 64 || !v.features.every((t) => typeof t === 'string' && /^[a-z_]{1,40}$/.test(t))) throw new Error('Name the features to place');
      op.features = [...v.features];
    }
    if (typeof v.stack === 'boolean') op.stack = v.stack;
    if (typeof v.coarse === 'boolean') op.coarse = v.coarse;
    if (typeof v.erase === 'boolean') op.erase = v.erase;
    if (typeof v.flatten === 'boolean') op.flatten = v.flatten;
    if (v.radius !== undefined) {
      if (typeof v.radius !== 'number' || !(v.radius >= 0.5 && v.radius <= 64)) throw new Error('A brush radius is 0.5 to 64');
      op.radius = v.radius;
    }
    if (v.intensity !== undefined) {
      if (typeof v.intensity !== 'number' || !(v.intensity >= 0 && v.intensity <= 256)) throw new Error('A heightmap intensity is 0 to 256');
      op.intensity = v.intensity;
    }
    if (v.pattern !== undefined) op.pattern = patternOf(v.pattern, false);
    if (v.points !== undefined) {
      if (!Array.isArray(v.points) || v.points.length === 0 || v.points.length > 65_536 || !v.points.every((p) => Array.isArray(p) && p.length === 3 && p.every(coordinate))) throw new Error('A stroke is up to 65,536 x, y, z points');
      op.points = v.points.flat();
    }
    if (v.centre !== undefined) {
      if (!Array.isArray(v.centre) || v.centre.length !== 3 || !v.centre.every(coordinate)) throw new Error('A heightmap is stamped at a block');
      op.centre = [...v.centre];
    }
    if (v.grey !== undefined) {
      if (!(v.grey instanceof Uint8Array) || v.grey.length !== (op.width ?? 0) * (op.height ?? 0)) throw new Error('A heightmap picture is width times height bytes');
      op.grey = Buffer.from(v.grey.buffer, v.grey.byteOffset, v.grey.byteLength);
    }
    return op;
  };
  const moveOf = (value: unknown): NativeMoveOperation => {
    const v = value as Partial<MoveOperation> | null;
    const by = v?.by;
    if (!v || typeof v.name !== 'string' || v.name.length > 200 || !Array.isArray(by) || by.length !== 3 || !by.every(coordinate) || typeof v.includeAir !== 'boolean') {
      throw new Error('A move needs a name, how far along x, y and z, and whether air moves too');
    }
    return { name: v.name, dimension: dimensionOf(v.dimension), region: regionOf(v.region), by, includeAir: v.includeAir, biomes: v.biomes === true, leave: patternOf(v.leave, true) };
  };
  const requireEditor = () => {
    if (!editor) throw new Error('No world is open for editing');
    return editor;
  };
  /** The result for the page; chunks that changed are read again by the viewer. */
  const result = (r: NativeEditResult, e: NativeEditor): EditResult => {
    const changed = r.changed.map((c) => ({ dimension: c.dimension as Dimension, x: c.x, z: c.z }));
    if (viewer && changed.length) viewer.forget(changed.flatMap((c) => [c.x, c.z]));
    return { summary: r.summary ?? null, cancelled: r.cancelled, changed, history: e.history(), notes: r.notes ?? [], failed: r.failed ?? null };
  };
  /** Waits for an editor step, sending its progress to the page while it runs. */
  const withProgress = async <T>(event: IpcMainInvokeEvent, e: NativeEditor, step: Promise<T>): Promise<T> => {
    const send = () => {
      const progress = e.progress();
      if (progress && !event.sender.isDestroyed()) event.sender.send('editor:progress', progress);
    };
    const timer = setInterval(send, PROGRESS_INTERVAL_MS);
    try {
      return await step;
    } finally {
      clearInterval(timer);
    }
  };
  const tracked = async (event: IpcMainInvokeEvent, e: NativeEditor, step: Promise<NativeEditResult>): Promise<EditResult> => result(await withProgress(event, e, step), e);
  const trackedCopy = (event: IpcMainInvokeEvent, e: NativeEditor, step: Promise<NativeCopyResult>) => withProgress(event, e, step);

  handle('editor:open', async (_e, value) => {
    editor = null;
    forgetGenerated();
    editorFolder = world(value);
    editor = await native.openEditor(editorFolder);
    return editor.history();
  });
  handle('editor:preview', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.preview(operation(op)));
  });
  handle('editor:apply', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.apply(operation(op)));
  });
  handle('editor:undo', (event) => {
    const e = requireEditor();
    return tracked(event, e, e.undo());
  });
  handle('editor:redo', (event) => {
    const e = requireEditor();
    return tracked(event, e, e.redo());
  });
  handle('editor:cancel', () => {
    gameAbort?.abort();
    editor?.cancel();
  });

  // The clipboard is the core's, shared by every world; the core names the
  // file it was opened from, and the main process remembers which world a
  // copy came from.
  let clipboardSource = '';
  let editorFolder = '';
  const clipboardInfo = (c: NativeClipboardInfo | null | undefined): ClipboardInfo | null =>
    c
      ? {
          size: [c.size[0] ?? 0, c.size[1] ?? 0, c.size[2] ?? 0],
          blocks: c.blocks,
          positions: c.positions,
          blockEntities: c.blockEntities,
          entities: c.entities,
          dataVersion: c.dataVersion,
          biomes: c.biomes,
          source: c.source ?? clipboardSource,
          fromFile: Boolean(c.source),
        }
      : null;
  // Structure files: the folder last used, for the next dialog.
  let structureFolder = '';
  const STRUCTURE_FORMATS = [
    { name: 'Sponge schematic, for WorldEdit', label: 'Sponge schematic', extensions: ['schem'] },
    { name: 'Structure block file', label: 'Structure block file', extensions: ['nbt'] },
    { name: 'Litematica schematic', label: 'Litematica schematic', extensions: ['litematic'] },
    { name: 'Bedrock structure', label: 'Bedrock structure', extensions: ['mcstructure'] },
  ];
  // Automated checks drive the page through DevTools and cannot answer a
  // native file dialog; they name the files in these variables instead.
  const testOpen = process.env['CUBIT_TEST_OPEN_FILE'];
  const testSave = process.env['CUBIT_TEST_SAVE_FILE'];
  handle('editor:open-structure', async () => {
    const r = testOpen ? { canceled: false, filePaths: [testOpen] } : await dialog.showOpenDialog(win, {
      title: 'Open a structure file',
      ...(structureFolder ? { defaultPath: structureFolder } : {}),
      properties: ['openFile'],
      filters: [
        { name: 'Structure files', extensions: [...STRUCTURE_EXTENSIONS] },
        ...STRUCTURE_FORMATS.map(({ name, extensions }) => ({ name, extensions })),
        { name: 'MCEdit schematic, before 1.13', extensions: ['schematic'] },
      ],
    });
    const file = r.canceled ? undefined : r.filePaths[0];
    if (!file) return null;
    structureFolder = path.dirname(file);
    return clipboardInfo(await native.importStructure(file));
  });
  handle('editor:import-structure', async (_e, value) => clipboardInfo(await native.importStructure(structures.file(value))));
  // A file dropped on the window: the user handed it over; only structure files are opened.
  handle('editor:import-dropped', async (_e, value) => {
    const file = path.resolve(requireString(value, 'file'));
    const ext = path.extname(file).slice(1).toLowerCase();
    if (!(STRUCTURE_EXTENSIONS as readonly string[]).includes(ext)) throw new Error(`${path.basename(file)} is not a structure file: Cubit opens .schem, .nbt, .litematic, .mcstructure and .schematic files`);
    structureFolder = path.dirname(file);
    return clipboardInfo(await native.importStructure(file));
  });
  handle('editor:save-structure', async () => {
    const c = native.clipboard();
    if (!c) throw new Error('Nothing has been copied yet');
    // The copy's own name, without characters Windows refuses in a file name.
    const stem = (c.source ? path.parse(c.source).name : clipboardSource || 'Copy').replace(/[<>:"/\\|?*\u0000-\u001f]/g, '_').trim() || 'Copy';
    const r = testSave
      ? { canceled: false, filePath: testSave }
      : await dialog.showSaveDialog(win, {
          title: 'Save the copy as a structure file',
          defaultPath: path.join(structureFolder, `${stem}.schem`),
          filters: STRUCTURE_FORMATS.map(({ name, extensions }) => ({ name, extensions })),
        });
    if (r.canceled || !r.filePath) return null;
    const ext = path.extname(r.filePath).slice(1).toLowerCase();
    const format = STRUCTURE_FORMATS.find((f) => f.extensions.includes(ext));
    if (!format) throw new Error('The file name must end in .schem, .nbt, .litematic or .mcstructure');
    await native.exportStructure(r.filePath);
    structureFolder = path.dirname(r.filePath);
    return { file: path.basename(r.filePath), format: format.label };
  });

  const copied = (r: NativeCopyResult, e: NativeEditor): CopyResult => {
    if (r.clipboard) clipboardSource = path.basename(editorFolder);
    return { clipboard: clipboardInfo(r.clipboard), edit: r.edit ? result(r.edit, e) : null, cancelled: r.cancelled };
  };
  const pasteOperation = (value: unknown): NativePasteOperation => {
    const v = value as Partial<PasteOperation> | null;
    const at = v?.at;
    if (
      !v ||
      typeof v.name !== 'string' ||
      v.name.length > 200 ||
      (v.dimension !== 'overworld' && v.dimension !== 'nether' && v.dimension !== 'end') ||
      !Array.isArray(at) ||
      at.length !== 3 ||
      !at.every((n) => Number.isInteger(n) && Math.abs(n) <= MAX_SPAN) ||
      ![0, 1, 2, 3].includes(v.quarters as number) ||
      !['none', 'north_south', 'east_west'].includes(v.mirror as string) ||
      typeof v.includeAir !== 'boolean'
    ) {
      throw new Error('That paste is not complete: it needs a dimension, a position, a turn and a mirror');
    }
    return { name: v.name, dimension: v.dimension, at, quarters: v.quarters as number, mirror: v.mirror as NativePasteOperation['mirror'], includeAir: v.includeAir, biomes: v.biomes === true };
  };
  handle('editor:find', async (event, dimension, blocks, region, near) => {
    const e = requireEditor();
    if (!Array.isArray(blocks) || blocks.length === 0 || blocks.length > 64 || !blocks.every((b) => typeof b === 'string' && b.length > 0 && b.length <= 1024)) {
      throw new Error('A search is one to 64 masks of up to 1,024 characters');
    }
    if (!Array.isArray(near) || near.length !== 3 || !near.every((v) => Number.isInteger(v))) throw new Error('Where to look from is three whole numbers');
    return withProgress(event, e, e.find(dimensionOf(dimension), blocks, region == null ? undefined : regionOf(region), near));
  });
  handle('editor:count', async (event, dimension, region) => {
    const e = requireEditor();
    return withProgress(event, e, e.count(dimensionOf(dimension), regionOf(region)));
  });
  handle('editor:clipboard-count', () => native.clipboardCount());
  handle('editor:block-state', (_event, dimension, at) => {
    if (!Array.isArray(at) || at.length !== 3 || !at.every(coordinate)) throw new Error('A block is at three whole numbers');
    return requireEditor().blockState(dimensionOf(dimension), at as number[]) ?? null;
  });
  handle('editor:mask-problem', (_event, text) => {
    if (typeof text !== 'string' || text.length > 1024) throw new Error('A mask is up to 1,024 characters');
    return requireEditor().maskProblem(text) ?? null;
  });
  handle('editor:set-selection', (_event, region) => {
    requireEditor().setSelection(region == null ? undefined : regionOf(region));
  });
  handle('editor:expression-problem', (_event, text, shape) => {
    if (typeof text !== 'string' || text.length > 2000) throw new Error('An expression is up to 2,000 characters');
    return native.expressionProblem(text, shape === true) ?? null;
  });
  handle('editor:set-global-mask', (_event, text) => {
    if (text !== null && (typeof text !== 'string' || text.length > 1024)) throw new Error('A mask is up to 1,024 characters');
    requireEditor().setGlobalMask(text ?? undefined);
  });
  handle('editor:trim', async (event, dimension, region, blocks) => {
    const e = requireEditor();
    if (blocks != null && (!Array.isArray(blocks) || blocks.length > 64 || !blocks.every((b) => typeof b === 'string' && b.length > 0 && b.length <= 1024))) throw new Error('A mask is up to 64 masks of up to 1,024 characters');
    const r = await withProgress(event, e, e.trim(dimensionOf(dimension), regionOf(region), blocks?.length ? blocks : undefined));
    const v3 = (p: number[] | null | undefined): [number, number, number] | null => (p ? [p[0] ?? 0, p[1] ?? 0, p[2] ?? 0] : null);
    return { from: v3(r.from), to: v3(r.to), cancelled: r.cancelled };
  });
  handle('editor:copy', async (event, dimension, region) => {
    const e = requireEditor();
    return copied(await trackedCopy(event, e, e.copy(dimensionOf(dimension), regionOf(region))), e);
  });
  handle('editor:cut', async (event, dimension, region) => {
    const e = requireEditor();
    return copied(await trackedCopy(event, e, e.cut(dimensionOf(dimension), regionOf(region))), e);
  });
  handle('editor:select-wand', async (event, dimension, at, exact, hole) => {
    const e = requireEditor();
    if (!Array.isArray(at) || at.length !== 3 || !at.every(coordinate) || typeof exact !== 'boolean') throw new Error('The wand needs a block and whether to match its state exactly');
    const whole = (v: unknown, min: number, max: number) => Number.isInteger(v) && (v as number) >= min && (v as number) <= max;
    const h = hole as Partial<HoleChoice> | null | undefined;
    if (h !== undefined && !(h && whole(h.radius, 0, 64) && whole(h.depth, 1, 4096) && typeof h.around === 'boolean')) throw new Error('A hole has a radius of 0 to 64, a depth of 1 to 4,096 and whether it goes under overhangs');
    const r = await withProgress(event, e, e.selectWand(dimensionOf(dimension), at, exact, h && { radius: h.radius!, depth: h.depth!, around: h.around! }));
    return { blocks: r.blocks, complete: r.complete, from: r.from as [number, number, number], to: r.to as [number, number, number], outline: r.outline ?? null, outlineStep: r.outlineStep, cancelled: r.cancelled };
  });
  handle('editor:lasso-outline', (_e, points, minY, maxY) => {
    if (
      !Array.isArray(points) ||
      points.length > 4096 ||
      !points.every((p) => Array.isArray(p) && p.length === 2 && p.every(coordinate)) ||
      !coordinate(minY) ||
      !coordinate(maxY)
    ) {
      throw new Error('A lasso needs up to 4096 corners and its heights');
    }
    return native.lassoOutline((points as number[][]).flat(), minY as number, maxY as number) ?? null;
  });
  handle('editor:preview-smooth', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.previewSmooth(smoothOf(op)));
  });
  handle('editor:smooth', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.smooth(smoothOf(op)));
  });
  handle('editor:preview-stack', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.previewStack(stackOf(op)));
  });
  handle('editor:stack', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.stack(stackOf(op)));
  });
  handle('editor:preview-biome', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.previewBiome(biomeOf(op)));
  });
  handle('editor:biome', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.setBiome(biomeOf(op)));
  });
  handle('editor:preview-overlay', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.previewOverlay(overlayOf(op)));
  });
  /**
   * A restore as the page sends it: a name, the dimension, the region and a
   * backup's id, for the core to find the backup; or, from the seed, no
   * backup, as the land is generated first ([`generated`]).
   */
  const restoreOf = (value: unknown): NativeRestoreOperation & { fromSeed: boolean; seedVersion: string | null; place: GamePlacement | null } => {
    const v = value as Partial<RestoreOperation> | null;
    if (!v || typeof v.name !== 'string' || v.name.length > 200) throw new Error('Restoring needs a name');
    const place = v.place === undefined ? null : placementOf(v.place);
    const fromSeed = v.fromSeed === true;
    if (fromSeed && place) throw new Error('A region is generated from the seed or has something placed in it, not both');
    if (!fromSeed && !place && (typeof v.backup !== 'string' || !/^[0-9A-Za-z_-]{1,64}$/.test(v.backup))) {
      throw new Error('Restoring needs one of the world\'s backups, or the seed');
    }
    return { name: v.name, dimension: dimensionOf(v.dimension), region: regionOf(v.region), backup: fromSeed || place ? '' : (v.backup ?? ''), fromSeed, seedVersion: typeof v.seedVersion === 'string' ? v.seedVersion : null, place };
  };
  /** A placement as the page sends it: the kind, a namespaced id the command line can take, and a block position. */
  const placementOf = (value: unknown): GamePlacement => {
    const p = value as Partial<GamePlacement> | null;
    const kinds: readonly GamePlaceKind[] = ['feature', 'structure', 'template'];
    if (!p || !kinds.includes(p.kind as GamePlaceKind)) throw new Error('A placement is a feature, a structure or a template');
    if (typeof p.id !== 'string' || !/^[a-z0-9_.-]+:[a-z0-9_./-]+$/.test(p.id) || p.id.length > 200) throw new Error('Name what to place by its id, such as minecraft:oak');
    if (!Array.isArray(p.at) || p.at.length !== 3 || !p.at.every(coordinate)) throw new Error('A placement needs a block position');
    return { kind: p.kind as GamePlaceKind, id: p.id, at: [p.at[0], p.at[1], p.at[2]] };
  };

  // Land generated from the seed: the version's own server makes it in a
  // world of Cubit's beside this one, and a restore takes it from there.
  // The last one is kept while its world and region are the same, so
  // Preview and Apply generate once.
  let generated: { key: string; world: string } | null = null;
  let gameAbort: AbortController | null = null;
  /** Spawn chunks of 1.13 and before, which have no forceload: how far from the middle of the selection its server makes land whole. */
  const OLD_SPAWN_REACH = 8;
  const generatedWorld = async (event: IpcMainInvokeEvent, e: NativeEditor, op: NativeRestoreOperation, place: GamePlacement | null, seedVersion: string | null): Promise<string> => {
    const info = library.entry(editorFolder)?.world;
    if (!info?.version) throw new Error('This world\'s version is not known, so Cubit cannot tell which server of the game to run');
    if (info.edition === 'bedrock') throw new Error('The game\'s server works on Java worlds here');
    const versions = seedVersions(info);
    const version = seedVersion ?? versions[0];
    if (!version || !versions.includes(version)) throw new Error(versions.length ? `The land of this world is made by the server of ${versions.join(', ')}` : 'Generating from the seed works on worlds of 1.2 and later');
    if (place && (info.dataVersion ?? 0) < PLACE_DATA_VERSION) throw new Error(`The server of ${info.version} has no place command: placing the game's features and structures needs 1.19 or later`);
    // A placement goes into the land as staged now, so the history is part of what it is placed into.
    const key = JSON.stringify([editorFolder, version, op.dimension, op.region, place, place ? e.history() : null]);
    if (generated?.key === key && existsSync(generated.world)) return generated.world;
    generated = null;
    const abort = new AbortController();
    gameAbort = abort;
    try {
      generated = { key, world: await generateInto(event, e, op, version, place, abort.signal) };
    } catch (error) {
      // Whatever an abort interrupts (a download, the server) is a cancel, not a failure.
      if (abort.signal.aborted) throw new GenerationCancelled();
      throw error;
    } finally {
      if (gameAbort === abort) gameAbort = null;
    }
    return generated.world;
  };
  /** Makes the world for the server and has it generate the region's chunks there; the world's folder. */
  const generateInto = async (event: IpcMainInvokeEvent, e: NativeEditor, op: NativeRestoreOperation, version: string, place: GamePlacement | null, signal: AbortSignal): Promise<string> => {
    const universe = await games.newUniverse();
    const world = path.join(universe, 'world');
    // To place something, the server gets the region's chunks as staged; to generate, none, so it makes them anew.
    const flat = await e.prepareGameWorld(op.dimension, world, op.region, place !== null);
    const chunks: [number, number][] = [];
    for (let i = 0; i + 1 < flat.length; i += 2) chunks.push([flat[i]!, flat[i + 1]!]);
    if (onlyAroundSpawn(version) && op.dimension !== 'overworld') throw new Error(`The server of ${version} makes land in the overworld only: it goes to the Nether and the End with a player`);
    if (onlyAroundSpawn(version) && chunks.length > 0) {
      const xs = chunks.map((c) => c[0]);
      const zs = chunks.map((c) => c[1]);
      if (Math.max(...xs) - Math.min(...xs) > OLD_SPAWN_REACH * 2 || Math.max(...zs) - Math.min(...zs) > OLD_SPAWN_REACH * 2) {
        throw new Error(`The server of ${version} generates land only around its spawn: select at most ${OLD_SPAWN_REACH * 2 + 1} by ${OLD_SPAWN_REACH * 2 + 1} chunks`);
      }
    }
    signal.throwIfAborted();
    const send = (p: GameProgress) => {
      if (!event.sender.isDestroyed()) event.sender.send('editor:progress', { done: p.done, total: p.total, game: p.step, version });
    };
    const commands = place ? [`place ${place.kind} ${place.id} ${place.at.join(' ')}`] : [];
    const replies = await games.run({ version, universe, dimension: op.dimension, chunks, commands, onProgress: send, signal });
    const failed = replies.find((r) => !GAME_SUCCESS.test(r));
    if (failed) throw new Error(`The game's server did not place it: ${failed}`);
    return world;
  };
  /** A restore's step, the land generated first when it comes from the seed; a cancelled generation changes nothing. */
  const restoreStep = async (event: IpcMainInvokeEvent, apply: boolean, value: unknown): Promise<EditResult> => {
    const e = requireEditor();
    const { fromSeed, seedVersion, place, ...op } = restoreOf(value);
    if (fromSeed || place) {
      try {
        op.generated = await generatedWorld(event, e, op, place, seedVersion);
      } catch (error) {
        if (error instanceof GenerationCancelled) return { summary: null, cancelled: true, changed: [], history: e.history(), notes: [], failed: null };
        throw error;
      }
    }
    return tracked(event, e, apply ? e.restore(op) : e.previewRestore(op));
  };
  /** Ends a generation still running and removes the land generated for the world that was open. */
  const forgetGenerated = () => {
    gameAbort?.abort();
    generated = null;
    void games.clearUniverses().catch(() => {});
  };
  handle('game:eula', () => ({ accepted: games.eulaAccepted(), url: EULA_URL }));
  handle('game:accept-eula', () => games.acceptEula());
  handle('game:open-eula', () => shell.openExternal(EULA_URL));
  handle('editor:backups', () => requireEditor().backups());
  /** An object's key as the page sends it: a block's x, y, z or an entity's UUID. */
  const objectKeyOf = (value: unknown): NativeObjectKey => {
    const k = value as ObjectKey | null;
    if (k && Array.isArray(k.block) && k.uuid === undefined && k.block.length === 3 && k.block.every((n) => Number.isInteger(n) && Math.abs(n) <= 30_000_000)) return { block: [...k.block] };
    if (k && typeof k.uuid === 'string' && k.block === undefined && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(k.uuid)) return { uuid: k.uuid };
    throw new Error('An object is a block or an entity\'s UUID');
  };
  const nearOf = (value: unknown): number[] => {
    if (!Array.isArray(value) || value.length !== 3 || !value.every((n) => Number.isInteger(n) && Math.abs(n) <= 30_000_000)) throw new Error('Where the object is: three whole numbers');
    return [...value];
  };
  const lineOk = (l: unknown): l is TextLine => {
    const t = l as Partial<TextLine> | null;
    return !!t && typeof t.text === 'string' && t.text.length <= 4096 && (t.color === null || t.color === undefined || (typeof t.color === 'string' && t.color.length <= 32)) && typeof t.bold === 'boolean' && typeof t.italic === 'boolean';
  };
  // The page's slot names and spawner numbers, checked here as the core names them.
  const GEAR_SLOTS: readonly GearSlot[] = ['head', 'chest', 'legs', 'feet', 'body', 'mainhand', 'offhand'];
  const SPAWNER_KEYS: readonly SpawnerKey[] = ['Delay', 'MinSpawnDelay', 'MaxSpawnDelay', 'SpawnCount', 'MaxNearbyEntities', 'RequiredPlayerRange', 'SpawnRange'];
  const slotOk = (n: unknown) => (Number.isInteger(n) && (n as number) >= 0 && (n as number) < 64) || GEAR_SLOTS.includes(n as GearSlot);
  /** A slot as the core takes it: a container's number, or an equipment slot by name. */
  const slotSpec = (n: ObjectSlot): { slot?: number; gear?: string } => (typeof n === 'number' ? { slot: n } : { gear: n });
  const countOk = (n: unknown) => Number.isInteger(n) && (n as number) >= 1 && (n as number) <= 99;
  /** A change to an object as the page sends it: each field of its kind checked; the core checks the rest against the object. */
  const objectEditOf = (value: unknown): NativeObjectEditSpec => {
    const e = value as ObjectEdit | null;
    const bad = () => new Error('That is not a change Cubit makes to an object');
    if (!e || typeof e !== 'object') throw bad();
    switch (e.kind) {
      case 'name':
        if (e.text !== null && !lineOk(e.text)) throw bad();
        return e.text ? { kind: 'name', text: lineSpec(e.text) } : { kind: 'name' };
      case 'set_item':
        if (!slotOk(e.slot) || !countOk(e.count) || typeof e.id !== 'string' || !ITEM_ID.test(e.id)) throw bad();
        return { kind: e.kind, ...slotSpec(e.slot), id: e.id, count: e.count };
      case 'item_count':
        if (!slotOk(e.slot) || !countOk(e.count)) throw bad();
        return { kind: e.kind, ...slotSpec(e.slot), count: e.count };
      case 'item_details':
        if (!slotOk(e.slot) || !detailsOk(e.details)) throw bad();
        return { kind: e.kind, ...slotSpec(e.slot), details: detailsSpec(e.details) };
      case 'remove_item':
        if (!slotOk(e.slot)) throw bad();
        return { kind: e.kind, ...slotSpec(e.slot) };
      case 'health':
        if (!Number.isFinite(e.value)) throw bad();
        return { kind: e.kind, numbers: [e.value] };
      case 'spawner_mob':
        if (typeof e.id !== 'string' || !ITEM_ID.test(e.id)) throw bad();
        return { kind: e.kind, id: e.id };
      case 'spawner_value':
        if (!SPAWNER_KEYS.includes(e.key) || !Number.isInteger(e.value)) throw bad();
        return { kind: e.kind, spawnerKey: e.key, numbers: [e.value] };
      case 'sign_lines':
        if (typeof e.back !== 'boolean' || !Array.isArray(e.lines) || e.lines.length !== 4 || !e.lines.every(lineOk)) throw bad();
        return { kind: e.kind, back: e.back, lines: e.lines.map(lineSpec) };
      case 'sign_color':
        if (typeof e.back !== 'boolean' || typeof e.color !== 'string' || !/^[a-z_]{1,16}$/.test(e.color)) throw bad();
        return { kind: e.kind, back: e.back, color: e.color };
      case 'sign_glowing':
        if (typeof e.back !== 'boolean' || typeof e.on !== 'boolean') throw bad();
        return { kind: e.kind, back: e.back, on: e.on };
      case 'sign_waxed':
        if (typeof e.on !== 'boolean') throw bad();
        return { kind: e.kind, on: e.on };
      case 'position':
      case 'rotation':
        if (!Array.isArray(e.numbers) || e.numbers.length !== (e.kind === 'position' ? 3 : 2) || !e.numbers.every((n) => Number.isFinite(n))) throw bad();
        return { kind: e.kind, numbers: [...e.numbers] };
      case 'raw_set':
        if (!Array.isArray(e.path) || e.path.length > 64 || !e.path.every((p) => typeof p === 'string' && p.length <= 256) || typeof e.value !== 'string' || e.value.length > 4_000_000) throw bad();
        return { kind: e.kind, path: [...e.path], value: e.value };
      default:
        throw bad();
    }
  };
  const objectOpOf = (value: unknown): NativeObjectOperation => {
    const v = value as Partial<ObjectOperation> | null;
    if (!v || typeof v.name !== 'string' || v.name.length > 200 || !Array.isArray(v.edits) || v.edits.length === 0 || v.edits.length > 512) throw new Error('Changing an object needs a name and the changes');
    return { name: v.name, dimension: dimensionOf(v.dimension), key: objectKeyOf(v.key), near: nearOf(v.near), edits: v.edits.map(objectEditOf) };
  };
  const removeOpOf = (value: unknown): NativeRemoveEntitiesOperation => {
    const v = value as Partial<RemoveEntitiesOperation> | null;
    const flags = ['mobs', 'drops', 'things', 'keepNamed', 'keepTamed', 'keepVillagers'] as const;
    if (!v || typeof v.name !== 'string' || v.name.length > 200 || !flags.every((f) => typeof v[f] === 'boolean')) throw new Error('Removing entities needs a name and its choices');
    if (v.kinds !== null && v.kinds !== undefined && (!Array.isArray(v.kinds) || v.kinds.length > 512 || !v.kinds.every((k) => typeof k === 'string' && ITEM_ID.test(k)))) throw new Error('Kinds are ids such as minecraft:zombie');
    return {
      name: v.name,
      dimension: dimensionOf(v.dimension),
      region: regionOf(v.region),
      mobs: v.mobs!,
      drops: v.drops!,
      things: v.things!,
      ...(v.kinds ? { kinds: [...v.kinds] } : {}),
      keepNamed: v.keepNamed!,
      keepTamed: v.keepTamed!,
      keepVillagers: v.keepVillagers!,
    };
  };
  const sideOf = (s: NativeSignSide | null | undefined): SignSide | null => (s ? { lines: s.lines.map(lineOf), color: s.color, glowing: s.glowing } : null);
  const v3 = (p: readonly number[]): [number, number, number] => [p[0] ?? 0, p[1] ?? 0, p[2] ?? 0];
  const keyOut = (k: NativeObjectKey): ObjectKey => (k.block ? { block: v3(k.block) } : { uuid: k.uuid ?? '' });
  handle('editor:objects', async (event, dimension, region): Promise<ObjectEntry[]> => {
    const e = requireEditor();
    const list = await withProgress(event, e, e.objects(dimensionOf(dimension), regionOf(region)));
    return list.map((o) => ({ key: keyOut(o.key), id: o.id, position: v3(o.position), name: o.name ?? null, summary: o.summary, tamed: o.tamed, villager: o.villager, riders: o.riders, group: (o.group ?? null) as ObjectEntry['group'] }));
  });
  handle('editor:object', async (_event, dimension, key, near): Promise<ObjectView | null> => {
    const v = await requireEditor().object(dimensionOf(dimension), objectKeyOf(key), nearOf(near));
    if (!v) return null;
    return {
      key: keyOut(v.key),
      id: v.id,
      dataVersion: v.dataVersion,
      name: v.name ? lineOf(v.name) : null,
      nameRich: v.nameRich,
      slots: v.slots ?? null,
      items: v.items.map((i) => ({ slot: i.container === 'equipment' ? (i.slot as GearSlot) : Number(i.slot), id: i.id, count: i.count, extra: i.extra, details: detailsOf(i.details) })),
      lootTable: v.lootTable ?? null,
      signFront: sideOf(v.signFront),
      signBack: sideOf(v.signBack),
      signWaxed: v.signWaxed ?? null,
      entity: v.entity ? { position: v3(v.entity.position), rotation: [v.entity.rotation[0] ?? 0, v.entity.rotation[1] ?? 0] } : null,
      health: v.health ?? null,
      equipment: v.equipment ? v.equipment.filter((g): g is GearSlot => GEAR_SLOTS.includes(g as GearSlot)) : null,
      spawner: v.spawner ? { mob: v.spawner.mob ?? null, values: Object.fromEntries(v.spawner.values.map((x) => [x.key, x.value])) } : null,
      raw: rawNodeOf(v.raw),
      snbt: v.snbt,
      bedrock: v.bedrock,
    };
  });
  handle('editor:preview-object', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.previewObject(objectOpOf(op)));
  });
  handle('editor:edit-object', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.editObject(objectOpOf(op)));
  });
  handle('editor:removal-counts', async (event, op) => {
    const e = requireEditor();
    return withProgress(event, e, e.removalCounts(removeOpOf(op)));
  });
  handle('editor:preview-remove-entities', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.previewRemoveEntities(removeOpOf(op)));
  });
  handle('editor:remove-entities', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.removeEntities(removeOpOf(op)));
  });
  /** A script's run as the page sends it: its text, what its settings are, and where. */
  const scriptOf = (value: unknown): NativeScriptOperation => {
    const v = value as Partial<ScriptOperation> | null;
    if (!v || typeof v.name !== 'string' || v.name.length > 200 || typeof v.source !== 'string' || v.source.length > SCRIPT_BYTES) throw new Error('Running a script needs a name and its text, at most 1 MB');
    if (!Array.isArray(v.settings) || v.settings.length > 200 || !v.settings.every((s) => typeof s?.key === 'string' && typeof s.value === 'string' && s.value.length <= 10_000)) throw new Error('A script\'s settings are keys and values');
    if (!Number.isInteger(v.seed) || v.seed! < 0 || v.seed! > 0xffffffff) throw new Error('A script\'s seed is a whole number');
    return { name: v.name, dimension: dimensionOf(v.dimension), region: regionOf(v.region), source: v.source, settings: v.settings.map((s) => ({ key: s.key, value: s.value })), seed: v.seed! };
  };
  handle('editor:preview-script', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.previewScript(scriptOf(op)));
  });
  handle('editor:script', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.script(scriptOf(op)));
  });
  handle('scripts:list', () => scripts.list());
  handle('scripts:info', (_e, value) => {
    const source = requireString(value, 'script');
    if (source.length > SCRIPT_BYTES) throw new Error('A script is text of at most 1 MB');
    return scriptInfo(native, source);
  });
  handle('scripts:save', (_e, name, source, replace) => scripts.save(name, source, replace));
  // The folder alone: the system would run a script it was asked to open.
  handle('scripts:open-folder', async () => {
    const failure = await shell.openPath(await scripts.ready());
    if (failure) throw new Error(failure);
  });
  handle('editor:preview-restore', (event, op) => restoreStep(event, false, op));
  handle('editor:restore', (event, op) => restoreStep(event, true, op));
  handle('editor:preview-terrain', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.previewTerrain(terrainOf(op)));
  });
  handle('editor:terrain', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.terrain(terrainOf(op)));
  });
  handle('editor:preview-brush', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.previewBrush(brushOf(op)));
  });
  handle('editor:brush', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.brush(brushOf(op)));
  });
  handle('editor:overlay', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.overlay(overlayOf(op)));
  });
  handle('editor:preview-move', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.previewMove(moveOf(op)));
  });
  handle('editor:move', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.moveRegion(moveOf(op)));
  });
  handle('editor:height-range', (_e, dimension, x, z) => {
    if (!coordinate(x) || !coordinate(z)) throw new Error('A height range needs a column, x and z');
    const r = requireEditor().heightRange(dimensionOf(dimension), x as number, z as number);
    return r ? [r[0], r[1]] : null;
  });
  handle('editor:chunk-data', async (_e, dimension, x, z): Promise<ChunkData | null> => {
    const d = await requireEditor().chunkData(dimensionOf(dimension), chunkAt(x), chunkAt(z));
    if (!d) return null;
    return {
      parts: d.parts.map((p) => ({ part: p.part as ChunkPart, root: rawNodeOf(p.root), bytes: p.bytes })),
      sections: d.sections,
      damage: d.damage ?? null,
      surface: d.surface ? [d.surface[0]!, d.surface[1]!] : null,
      dataVersion: d.dataVersion ?? null,
      version: d.version ?? null,
      form: d.form ?? null,
    };
  });
  handle('editor:land', (_e, dimension, x, z, radius) => {
    if (!Number.isInteger(radius) || (radius as number) < 0 || (radius as number) > 16) throw new Error('The land is shown up to 16 chunks to every side');
    return requireEditor().land(dimensionOf(dimension), chunkAt(x), chunkAt(z), radius as number);
  });
  /** A change to a chunk's stored data as the page sends it: each field of its kind checked; the core checks it against the chunk. */
  const chunkEditOf = (value: unknown): NativeChunkOperation['edits'][number] => {
    // Read as fields of unknown kind: the page's object is not trusted to be a ChunkEdit.
    const e = value as { [K in 'kind' | 'part' | 'path' | 'rawKey' | 'value' | 'section' | 'from' | 'to']?: unknown } | null;
    const bad = () => new Error("That is not a change Cubit makes to a chunk's data");
    const textOk = (s: unknown, most: number): s is string => typeof s === 'string' && s.length > 0 && s.length <= most;
    if (!e || typeof e !== 'object') throw bad();
    const { kind, part, path: at, rawKey, value: v, section, from, to } = e;
    if (kind === 'block' || kind === 'biome') {
      if (!Number.isInteger(section) || Math.abs(section as number) > 4096 || !textOk(from, 2000) || !textOk(to, 2000)) throw bad();
      return { kind, section: section as number, from, to };
    }
    if ((kind !== 'raw_set' && kind !== 'raw_add' && kind !== 'raw_remove') || (part !== 'blocks' && part !== 'entities' && part !== 'poi')) throw bad();
    if (!Array.isArray(at) || at.length > 512 || !at.every((p: unknown) => typeof p === 'string' && p.length <= 65_535)) throw bad();
    const path = [...(at as string[])];
    if (kind === 'raw_remove') return { kind, part, path };
    if (!textOk(v, 4_000_000)) throw bad();
    if (kind === 'raw_add' && rawKey !== undefined) {
      if (!textOk(rawKey, 65_535)) throw bad();
      return { kind, part, path, rawKey, value: v };
    }
    return { kind, part, path, value: v };
  };
  handle('editor:edit-chunk', (event, value) => {
    const v = value as Partial<ChunkOperation> | null;
    if (!v || typeof v.name !== 'string' || v.name.length > 200 || !Array.isArray(v.edits) || v.edits.length === 0 || v.edits.length > 10_000) throw new Error("A change to a chunk's data needs a name and what to change");
    const e = requireEditor();
    return tracked(event, e, e.editChunk({ name: v.name, dimension: dimensionOf(v.dimension), x: chunkAt(v.x), z: chunkAt(v.z), edits: v.edits.map(chunkEditOf) }));
  });
  handle('editor:tree-kinds', () => requireEditor().treeKinds());
  handle('editor:feature-kinds', () => requireEditor().featureKinds());
  handle('editor:region-outline', (_e, region) => {
    const r = native.regionOutline(regionOf(region));
    return r ? { outline: r.outline, step: r.step, blocks: r.blocks, from: r.from as [number, number, number], to: r.to as [number, number, number] } : null;
  });
  handle('editor:preview-paste', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.previewPaste(pasteOperation(op)));
  });
  handle('editor:paste', (event, op) => {
    const e = requireEditor();
    return tracked(event, e, e.paste(pasteOperation(op)));
  });
  handle('editor:clipboard', () => clipboardInfo(native.clipboard()));
  handle('editor:clipboard-fit', (): ClipboardFit | null => {
    const f = editor?.clipboardFit();
    return f ? { fromVersion: f.fromVersion, toVersion: f.toVersion, fromName: f.fromName ?? null, changed: f.changed, unknown: f.unknown, dataChanged: f.dataChanged, dataLost: f.dataLost, converted: f.converted, tamed: f.tamed, convertedBlocks: f.convertedBlocks, legacy: f.legacy, fromEdition: f.fromEdition === 'bedrock' ? 'bedrock' : 'java', toEdition: f.toEdition === 'bedrock' ? 'bedrock' : 'java' } : null;
  });
  handle('editor:set-pet-owner', (_event, player: unknown) => {
    if (player !== null && typeof player !== 'string') throw new Error('the owner is a player or null');
    requireEditor().setPetOwner(player);
  });
  handle('editor:save', async (event) => {
    const e = requireEditor();
    const saved = await withProgress(event, e, e.save());
    // The world's files changed and nothing is staged now.
    viewer?.forgetAll();
    return saved;
  });
  handle('editor:discard', async () => {
    await requireEditor().discard();
    viewer?.forgetAll();
  });
  handle('editor:close', () => {
    // A step still running stops; one that cannot (undo, redo, save) finishes on its own.
    editor?.cancel();
    editor = null;
    forgetGenerated();
  });
}
