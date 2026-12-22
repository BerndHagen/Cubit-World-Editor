/**
 * Exposes the `CubitApi` contract to the sandboxed page. Nothing else from
 * Electron or Node reaches the renderer.
 */
import { contextBridge, ipcRenderer, webUtils, type IpcRendererEvent } from 'electron';

import type { CubitApi, EditProgress, VerifyProgress, ViewerProgress } from '../src/shared/api';

const versionArg = process.argv.find((a) => a.startsWith('--cubit-version='));

/**
 * Calls the main process. Electron wraps a handler's error as "Error invoking
 * remote method '<channel>': Error: <message>"; the page gets the message alone.
 */
async function invoke<T>(channel: string, ...args: unknown[]): Promise<T> {
  try {
    return (await ipcRenderer.invoke(channel, ...args)) as T;
  } catch (error) {
    const message = String((error as Error)?.message ?? error);
    throw new Error(message.replace(/^Error invoking remote method '[^']*': (?:Error: )?/, ''));
  }
}

const api: CubitApi = {
  version: versionArg ? versionArg.slice('--cubit-version='.length) : '0.0.0',
  platform: process.platform,
  // The path of a file or folder dropped on the page; the page itself never sees paths.
  pathForFile: (file) => webUtils.getPathForFile(file),
  library: {
    load: () => invoke('library:load'),
    addSource: () => invoke('library:add-source'),
    addPaths: (paths) => invoke('library:add-paths', paths),
    removeSource: (path) => invoke('library:remove-source', path),
  },
  copyText: (text) => invoke('clipboard:write-text', text),
  editCommand: (command) => invoke('edit:command', command),
  game: {
    eula: () => invoke('game:eula'),
    acceptEula: () => invoke('game:accept-eula'),
    openEula: () => invoke('game:open-eula'),
  },
  about: {
    info: () => invoke('about:info'),
    openSource: () => invoke('about:open-source'),
    showLog: () => invoke('about:show-log'),
  },
  updates: {
    state: () => invoke('updates:state'),
    daily: () => invoke('updates:daily'),
    ask: () => invoke('updates:ask'),
    setAutomatic: (on) => invoke('updates:automatic', on),
    open: () => invoke('updates:open'),
  },
  reportError: (report) => ipcRenderer.send('diagnostics:report', report),
  logFile: () => invoke('diagnostics:log-file'),
  world: {
    icon: (folder) => invoke('world:icon', folder),
    showInFolder: (folder) => invoke('world:show-in-folder', folder),
    verify: (folder) => invoke('world:verify', folder),
    cancelVerify: () => invoke('world:cancel-verify'),
    convertTargets: (folder) => invoke('world:convert-targets', folder),
    convert: (folder, target, name, place, player) => invoke('world:convert', folder, target, name, place, player),
    cancelConvert: () => invoke('world:cancel-convert'),
    chooseConvertPlace: () => invoke('world:choose-convert-place'),
    onConvertProgress: (listener) => {
      const wrapped = (_event: IpcRendererEvent, progress: VerifyProgress) => listener(progress);
      ipcRenderer.on('world:convert-progress', wrapped);
      return () => ipcRenderer.off('world:convert-progress', wrapped);
    },
    backups: (folder) => invoke('world:backups', folder),
    backUp: (folder) => invoke('world:back-up', folder),
    restoreBackup: (folder, id) => invoke('world:restore-backup', folder, id),
    data: (folder) => invoke('world:data', folder),
    saveData: (folder, edits) => invoke('world:save-data', folder, edits),
    playerData: (folder, file) => invoke('world:player-data', folder, file),
    itemIcons: (folder, ids) => invoke('world:item-icons', folder, ids),
    items: (table) => invoke('world:items', table),
    mobs: (table) => invoke('world:mobs', table),
    enchantments: (table) => invoke('world:enchantments', table),
    rawFiles: (folder) => invoke('world:raw-files', folder),
    rawRead: (folder, file) => invoke('world:raw-read', folder, file),
    parseSnbt: (text) => invoke('world:parse-snbt', text),
    preview: (folder, texturesKey) => invoke('world:preview', folder, texturesKey),
    picture: (folder) => invoke('world:picture', folder),
    storePicture: (folder, png) => invoke('world:store-picture', folder, png),
    discardStaged: (folder) => invoke('world:discard-staged', folder),
    players: (folder) => invoke('world:players', folder),
    faces: (folder, uuids) => invoke('world:faces', folder, uuids),
    onVerifyProgress: (listener) => {
      const wrapped = (_event: IpcRendererEvent, progress: VerifyProgress) => listener(progress);
      ipcRenderer.on('world:verify-progress', wrapped);
      return () => ipcRenderer.off('world:verify-progress', wrapped);
    },
  },
  scripts: {
    list: () => invoke('scripts:list'),
    info: (source) => invoke('scripts:info', source),
    save: (name, source, replace) => invoke('scripts:save', name, source, replace),
    openFolder: () => invoke('scripts:open-folder'),
    help: () => invoke('scripts:help'),
  },
  structures: {
    list: (folder) => invoke('structures:list', folder),
    chooseFolder: () => invoke('structures:choose-folder'),
    useFolder: (folder) => invoke('structures:use-folder', folder),
    openFolder: () => invoke('structures:open-folder'),
    cached: (file) => invoke('structures:cached', file),
    store: (file, info, picture) => invoke('structures:store', file, info, picture),
    preview: (file) => invoke('structures:preview', file),
  },
  editor: {
    open: (folder) => invoke('editor:open', folder),
    preview: (op) => invoke('editor:preview', op),
    apply: (op) => invoke('editor:apply', op),
    undo: () => invoke('editor:undo'),
    redo: () => invoke('editor:redo'),
    save: () => invoke('editor:save'),
    discard: () => invoke('editor:discard'),
    cancel: () => invoke('editor:cancel'),
    copy: (dimension, region) => invoke('editor:copy', dimension, region),
    find: (dimension, blocks, region, near) => invoke('editor:find', dimension, blocks, region, near),
    count: (dimension, region) => invoke('editor:count', dimension, region),
    trim: (dimension, region, blocks) => invoke('editor:trim', dimension, region, blocks),
    blockState: (dimension, at) => invoke('editor:block-state', dimension, at),
    clipboardCount: () => invoke('editor:clipboard-count'),
    maskProblem: (text) => invoke('editor:mask-problem', text),
    expressionProblem: (text, shape) => invoke('editor:expression-problem', text, shape),
    setSelection: (region) => invoke('editor:set-selection', region),
    setGlobalMask: (text) => invoke('editor:set-global-mask', text),
    cut: (dimension, region) => invoke('editor:cut', dimension, region),
    selectWand: (dimension, at, exact, hole) => invoke('editor:select-wand', dimension, at, exact, hole),
    lassoOutline: (points, minY, maxY) => invoke('editor:lasso-outline', points, minY, maxY),
    previewSmooth: (op) => invoke('editor:preview-smooth', op),
    smooth: (op) => invoke('editor:smooth', op),
    previewStack: (op) => invoke('editor:preview-stack', op),
    stack: (op) => invoke('editor:stack', op),
    previewBiome: (op) => invoke('editor:preview-biome', op),
    setBiome: (op) => invoke('editor:biome', op),
    previewOverlay: (op) => invoke('editor:preview-overlay', op),
    overlay: (op) => invoke('editor:overlay', op),
    previewTerrain: (op) => invoke('editor:preview-terrain', op),
    terrain: (op) => invoke('editor:terrain', op),
    backups: () => invoke('editor:backups'),
    objects: (dimension, region) => invoke('editor:objects', dimension, region),
    object: (dimension, key, near) => invoke('editor:object', dimension, key, near),
    previewObject: (op) => invoke('editor:preview-object', op),
    editObject: (op) => invoke('editor:edit-object', op),
    chunkData: (dimension, x, z) => invoke('editor:chunk-data', dimension, x, z),
    land: (dimension, x, z, radius) => invoke('editor:land', dimension, x, z, radius),
    editChunk: (op) => invoke('editor:edit-chunk', op),
    removalCounts: (op) => invoke('editor:removal-counts', op),
    previewRemoveEntities: (op) => invoke('editor:preview-remove-entities', op),
    removeEntities: (op) => invoke('editor:remove-entities', op),
    previewScript: (op) => invoke('editor:preview-script', op),
    script: (op) => invoke('editor:script', op),
    previewRestore: (op) => invoke('editor:preview-restore', op),
    restore: (op) => invoke('editor:restore', op),
    previewBrush: (op) => invoke('editor:preview-brush', op),
    brush: (op) => invoke('editor:brush', op),
    previewMove: (op) => invoke('editor:preview-move', op),
    move: (op) => invoke('editor:move', op),
    heightRange: (dimension, x, z) => invoke('editor:height-range', dimension, x, z),
    treeKinds: () => invoke('editor:tree-kinds'),
    featureKinds: () => invoke('editor:feature-kinds'),
    regionOutline: (region) => invoke('editor:region-outline', region),
    previewPaste: (op) => invoke('editor:preview-paste', op),
    paste: (op) => invoke('editor:paste', op),
    clipboard: () => invoke('editor:clipboard'),
    clipboardFit: () => invoke('editor:clipboard-fit'),
    setPetOwner: (player) => invoke('editor:set-pet-owner', player),
    openStructure: () => invoke('editor:open-structure'),
    importStructure: (file) => invoke('editor:import-structure', file),
    importDropped: (file) => invoke('editor:import-dropped', file),
    saveStructure: () => invoke('editor:save-structure'),
    close: () => invoke('editor:close'),
    onProgress: (listener) => {
      const wrapped = (_event: IpcRendererEvent, progress: EditProgress) => listener(progress);
      ipcRenderer.on('editor:progress', wrapped);
      return () => ipcRenderer.off('editor:progress', wrapped);
    },
  },
  viewer: {
    open: (folder, dimension, start) => invoke('viewer:open', folder, dimension, start),
    textures: () => invoke('viewer:textures'),
    mesh: (columns) => invoke('viewer:mesh', columns),
    pastePreview: (quarters, mirror) => invoke('viewer:paste-preview', quarters, mirror),
    palette: () => invoke('viewer:palette'),
    worldgen: () => invoke('viewer:worldgen'),
    pick: (origin, direction, maxDistance, fluids) => invoke('viewer:pick', origin, direction, maxDistance, fluids),
    placeInfo: (x, y, z) => invoke('viewer:place-info', x, y, z),
    move: (kind, at, direction) => invoke('viewer:move', kind, at, direction),
    biomes: () => invoke('viewer:biomes'),
    biomeMap: (x, z, width, height, step) => invoke('viewer:biome-map', x, z, width, height, step),
    close: () => invoke('viewer:close'),
    onProgress: (listener) => {
      const wrapped = (_event: IpcRendererEvent, progress: ViewerProgress) => listener(progress);
      ipcRenderer.on('viewer:progress', wrapped);
      return () => ipcRenderer.off('viewer:progress', wrapped);
    },
  },
};

contextBridge.exposeInMainWorld('cubit', api);
