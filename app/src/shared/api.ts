/**
 * The contract between the renderer and the main process. The preload script
 * exposes exactly this object as `window.cubit`.
 */

export interface WorldInfo {
  folder: string;
  name: string;
  version?: string | undefined;
  dataVersion?: number | undefined;
  gameMode?: string | undefined;
  hardcore: boolean;
  /** Milliseconds since the Unix epoch. */
  lastPlayed?: number | undefined;
  /** A string, because seeds exceed JavaScript's safe integer range. */
  seed?: string | undefined;
  icon?: string | undefined;
  sizeBytes: number;
  blockFiles: number;
  entityFiles: number;
  poiFiles: number;
  chunks: number;
}

/** A folder the library scans for worlds. */
export interface WorldSource {
  path: string;
  /** The game's own saves folder, found automatically. */
  isDefault: boolean;
  /** False when the folder no longer exists or cannot be read. */
  available: boolean;
  error?: string | undefined;
}

/** One world in the library: readable, or with the reason it is not. */
export interface LibraryEntry {
  folder: string;
  source: string;
  world?: WorldInfo | undefined;
  error?: string | undefined;
  /** True while Minecraft, a server or another Cubit window has the world open. */
  inUse: boolean;
}

/** One backup of a world, as Cubit's backup store keeps it. */
export interface BackupInfo {
  id: string;
  /** Milliseconds since the Unix epoch. */
  created: number;
  label: string;
  sizeBytes: number;
  files: number;
}

export interface Library {
  sources: WorldSource[];
  entries: LibraryEntry[];
}

export interface VerifyTally {
  label: string;
  files: number;
  items: number;
  bytes: number;
}

/** One warning or failure of a world check. */
export interface VerifyFinding {
  /** The file, relative to the world folder. */
  file: string;
  /** World chunk coordinates, when the finding is about one chunk. */
  chunkX?: number | undefined;
  chunkZ?: number | undefined;
  message: string;
}

export interface VerifyResult {
  durationMs: number;
  /** True when the check was stopped before every file was read. */
  cancelled: boolean;
  tallies: VerifyTally[];
  emptyRegions: number;
  /** Block and entity chunks decoded into blocks, biomes and entities, and for block chunks encoded again exactly. */
  decodedChunks: number;
  warnings: VerifyFinding[];
  failures: VerifyFinding[];
}

export interface VerifyProgress {
  folder: string;
  done: number;
  total: number;
}

export interface CubitApi {
  version: string;
  platform: 'win32' | 'darwin' | 'linux' | string;
  library: {
    load(): Promise<Library>;
    /** Asks for a folder with the native dialog. Resolves to null when cancelled. */
    addSource(): Promise<Library | null>;
    removeSource(path: string): Promise<Library>;
  };
  /** Puts text on the system clipboard. */
  copyText(text: string): Promise<void>;
  world: {
    /** The world's icon as a data URL, or null when it has none. */
    icon(folder: string): Promise<string | null>;
    showInFolder(folder: string): Promise<void>;
    /** Checks the world. Progress arrives through `onVerifyProgress`. */
    verify(folder: string): Promise<VerifyResult>;
    cancelVerify(): Promise<void>;
    /** The world's backups, newest first. */
    backups(folder: string): Promise<BackupInfo[]>;
    /** Backs the world up now; resolves to its backups, newest first. */
    backUp(folder: string): Promise<BackupInfo[]>;
    onVerifyProgress(listener: (progress: VerifyProgress) => void): () => void;
  };
}
