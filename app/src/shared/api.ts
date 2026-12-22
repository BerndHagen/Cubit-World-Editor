/**
 * The contract between the renderer and the main process. The preload script
 * exposes exactly this object as `window.cubit`.
 */

export interface WorldInfo {
  folder: string;
  /** Bedrock worlds are shown, read as Java 26.3's blocks, and not edited yet. */
  edition: 'java' | 'bedrock';
  /** The Java version whose blocks and game files the world is read and drawn as when not its own: a Bedrock world's, and 1.13.2 for a Java world from before 1.13. */
  drawnAs?: string | undefined;
  /** For a Java world from before 1.13 that Cubit writes to: the Minecraft whose blocks and things it has, such as 1.8. Without it such a world is read only. */
  era?: string | undefined;
  name: string;
  version?: string | undefined;
  dataVersion?: number | undefined;
  gameMode?: string | undefined;
  hardcore: boolean;
  /** Milliseconds since the Unix epoch. */
  lastPlayed?: number | undefined;
  /** A string, because seeds exceed JavaScript's safe integer range. */
  seed?: string | undefined;
  /** The world spawn as block coordinates. */
  spawn?: [number, number, number] | undefined;
  icon?: string | undefined;
  sizeBytes: number;
  blockFiles: number;
  entityFiles: number;
  poiFiles: number;
  chunks: number;
  /** Chunks per dimension; data pack dimensions count only in `chunks`. */
  overworldChunks: number;
  netherChunks: number;
  endChunks: number;
  /** A server world's folders beside it that hold its Nether and End, such as world_nether; empty for a world in one folder. */
  dimensionFolders: string[];
}

/** A folder the library scans for worlds. */
export interface WorldSource {
  path: string;
  /** The game's own saves folder, found automatically. */
  isDefault: boolean;
  /** For a default folder, which game's it is: the Bedrock game keeps its worlds apart from Java's. */
  edition?: 'java' | 'bedrock' | undefined;
  /**
   * What tells one of the Bedrock game's folders from another where the
   * library shows several: `shared` for the worlds of no one account, else
   * the end of the account's number.
   */
  qualifier?: string | undefined;
  /** False when the folder no longer exists or cannot be read. */
  available: boolean;
  error?: string | undefined;
}

/** What adding worlds did: the library now, the worlds the added paths stand for, and why a path added nothing. */
export interface AddResult {
  library: Library;
  added: string[];
  problems: string[];
}

/** One world in the library: readable, or with the reason it is not. */
export interface LibraryEntry {
  folder: string;
  source: string;
  world?: WorldInfo | undefined;
  error?: string | undefined;
  /** True while Minecraft, a server or another Cubit window has the world open. */
  inUse: boolean;
  /** Edits made in Cubit and not saved: the operations in effect, oldest first, and when the last was made. */
  staged?: { names: string[]; modified?: number | undefined } | undefined;
}

/** What a world can be converted to. */
export interface ConvertTarget {
  id: string;
  /** Such as "Java 1.20.6" or "Bedrock 1.26.70". */
  name: string;
  /** The folder its edition's game keeps its worlds in, or the one the world itself is in; the new world goes there unless another is chosen. */
  place: string;
}

/** What a conversion made, and what it could not bring along. */
export interface ConvertReport {
  /** Stopped before its end; nothing was made. */
  cancelled: boolean;
  chunks: number;
  /** Players brought along. */
  players: number;
  /** Chunks the game had not finished, left for the new one to make. */
  unfinished: number;
  /** Chunks whose land below y 0 the source's game had still to make: the new world has none there. */
  shallow: number;
  entities: number;
  blockEntities: number;
  /** Blocks above or below what the new game can hold. */
  outside: number;
  /** Blocks the new game does not have, what stands in for each and how many, the most first. */
  blocks: { from: string; to: string; count: number }[];
  biomes: { from: string; to: string }[];
  leftOut: { what: string; count: number }[];
  notes: string[];
}

export interface ConvertResult {
  /** The new world's folder; null when stopped. */
  folder: string | null;
  report: ConvertReport;
  /** The library with the new world in it; null when stopped. */
  library: Library | null;
}

/** What restoring a backup did. */
export interface RestoreResult {
  /** The backups after it, newest first; the state before the restore is the newest. */
  backups: BackupInfo[];
  /** Files written or removed. */
  changed: number;
  /** Edits staged in Cubit were dropped. */
  droppedStaged: boolean;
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
  /** Where Cubit looks for the game's worlds, found or not. */
  savesFolder: string;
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
  /** For `bedrock`, the tallies count records of the world's database by kind, without files or bytes, and decodedChunks counts sub-chunks. */
  edition: 'java' | 'bedrock';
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

export type Dimension = 'overworld' | 'nether' | 'end';

/** What opening a world for viewing returns. */
export interface ViewerInfo {
  /** Texture layer size in pixels and number of layers. */
  textureSize: number;
  textureLayers: number;
  /** Where the camera starts, in block coordinates. */
  start: [number, number, number];
  /**
   * Which way it first looks (radians, 0 north, growing towards the west),
   * when the land lies to one side of the start; else it looks north.
   */
  yaw?: number;
  /** How many chunks the dimension has. */
  chunks: number;
  /** The game versions whose files draw the world, the first used first. */
  assets: string[];
}

/** The world around its spawn as a player standing there sees it, turning slowly, for the library. */
export interface WorldPreview {
  /** Names the game files the meshes were made with; textures come only when the page lacks them. */
  texturesKey: string;
  textureSize: number;
  textureLayers: number;
  /** The texture array's mipmap levels, when the page asked for them. */
  textures: Uint8Array[] | null;
  /** Columns in the `viewer.mesh` batch format. */
  mesh: Uint8Array;
  /** Where the camera stands: a player's eyes at the spawn. */
  eye: [number, number, number];
  /**
   * Which way it looks first (radians, 0 north, growing towards the west):
   * north-east, along the sun's path, unless the land lies to one side.
   */
  yaw: number;
  /** How far the loaded chunks reach, in chunks. */
  radius: number;
}

/** A world preview, or why there is none. */
export type WorldPreviewResult = { preview: WorldPreview } | { unavailable: string };

/** A world's picture for the library: kept from before, to be drawn now (from `preview`), or why there can be none. */
export type WorldPictureResult = { picture: Uint8Array } | { draw: true } | { unavailable: string };

/** A player the world has saved. */
export interface PlayerInfo {
  uuid: string | null;
  /** The player whose singleplayer world this is. */
  host: boolean;
  /** From the server's player data or the game's user cache; null when neither knows it. */
  name: string | null;
  position: [number, number, number] | null;
  /** Yaw and pitch in degrees as the game counts them: yaw 0 faces south and grows towards the west, pitch grows downwards. */
  rotation: [number, number] | null;
  /** Such as `minecraft:the_nether`. */
  dimension: string | null;
  /** Milliseconds since the Unix epoch. */
  lastSeen: number | null;
  /** The file the game loads them from, relative to the world: `level.dat` for the host before 26.1, else their own. World data names them by it. */
  file: string;
}

/** How to show a player: their face and, from their account, their name. */
export interface PlayerFace {
  /** 8 x 8 RGBA, or null where neither a skin nor the game's files are at hand. */
  face: Uint8Array | null;
  /** True for the player's own skin; false for the game's default face for them. */
  own: boolean;
  /** The account's name, where Mojang was asked. */
  name: string | null;
}

export interface PlayerList {
  players: PlayerInfo[];
  /** Player files, relative to the world, that could not be read. */
  unreadable: string[];
}

/** Where to start the 3D view instead of the spawn. */
export interface ViewStart {
  dimension: Dimension;
  /** The camera's position, in blocks. */
  position: [number, number, number];
  /** The camera's direction, as the 3D view counts it (yaw 0 north, pitch up positive), in radians. */
  yaw: number;
  pitch: number;
}

export type Face = 'down' | 'up' | 'north' | 'south' | 'west' | 'east';

/** What a chunk's file says about it. */
export interface ChunkInfo {
  dataVersion: number;
  /** How far the game generated it, such as `minecraft:full`. */
  status?: string | null;
  /** Ticks players have spent near it, all together. */
  inhabitedTicks?: number | null;
  /** Game time in ticks when it was last saved. */
  lastUpdate?: number | null;
  /** When the game last wrote it, in milliseconds since the Unix epoch. */
  written?: number | null;
  storedBytes?: number | null;
  compression?: string | null;
  /** Too large for the region file, kept in its own .mcc file. */
  external: boolean;
  /** Changed by edits not saved yet. */
  staged: boolean;
  sections: number;
  blockEntities: number;
}

/** What is known about a place: its chunk, its column's highest block, its biome. */
/** up: a floor up; down: a floor down; onto: onto a block; through: through the wall ahead. */
export type MoveKind = 'up' | 'down' | 'onto' | 'through';

/** A value of the world's data as text with its kind: seeds and times exceed JavaScript's safe whole numbers. */
export interface DataValue {
  kind: 'bool' | 'int' | 'float' | 'text';
  value: string;
}

export interface DataSetting {
  /** Such as game_mode, difficulty (peaceful, easy, normal or hard), spawn_x, day_time, raining. */
  key: string;
  value: DataValue;
  /** The file it is kept in, relative to the world folder. */
  file: string;
  /** False for what is shown only: the seed, the time played, when last played. */
  editable: boolean;
}

export interface DataRule {
  /** As the world stores it: keepInventory before 1.21.11, minecraft:keep_inventory since. */
  id: string;
  value: DataValue;
  /** False for a rule the file does not hold yet: it has its default. */
  stored: boolean;
  /** The group of the game's Edit Game Rules screen; empty before 1.16 and for rules of data packs or mods. */
  group: string;
  name: string;
  description: string;
  /** As the rule writes it; null for a rule the version does not know. */
  defaultValue: string | null;
  /** False for a rule Cubit shows only: one Bedrock keeps nowhere in level.dat. */
  editable: boolean;
}

export interface WorldData {
  dataVersion: number;
  settings: DataSetting[];
  rules: DataRule[];
  rulesFile: string;
  groups: { key: string; name: string }[];
  /** False where Cubit reads the world's data only: a Bedrock world, yet. */
  editable: boolean;
}

/**
 * A change to the world's data: a setting by its key, a rule by its id, a
 * player's value by its key, or for the item edits the stack in a player's
 * slot, `key` being the slot: taken out (`remove_item`), put in
 * (`set_item`), counted (`item_count`) or its extra data changed
 * (`item_details`).
 */
export interface DataEdit {
  target: 'setting' | 'rule' | 'player' | 'remove_item' | 'set_item' | 'item_count' | 'item_details' | 'respawn' | 'raw_set' | 'raw_add' | 'raw_remove';
  key: string;
  value: DataValue;
  /** For `player` and `remove_item`: the player's file, as PlayerInfo.file. */
  file?: string;
  /** For the item edits. */
  container?: ItemContainer;
  /** For `set_item` (whose value is the item's id) and `item_count`: the stack's count. */
  count?: number;
  /** For `item_details`: what changes of the stack's extra data. */
  details?: DetailsChange;
  /** For `respawn`: the player's new respawn point; null clears it, so they come back at the world spawn. */
  respawn?: RespawnPoint | null;
  /**
   * For the raw edits: the tag's path from the file's root, as the file has
   * it when read (for `raw_add`, the compound's or list's). `file` is the
   * data file; `value.value` the value in the game's notation.
   */
  path?: string[];
  /** For `raw_add` into a compound: the new tag's name; absent appends to a list. */
  rawKey?: string;
}

/** One of the world's data files. */
export interface RawFileEntry {
  /** Relative to the world folder, with /. */
  file: string;
  bytes: number;
}

/** A tag of a data file, with those in it. */
export interface RawNode {
  /** Its key in a compound or its index in a list; empty for the file's root. */
  name: string;
  /** Byte, Short, Int, Long, Float, Double, Text, Byte array, Int array, Long array, List, Compound. */
  kind: string;
  /** In the game's notation; null for compounds, lists and arrays too long to show. */
  value: string | null;
  /** Tags in a compound or list, items in an array. */
  len: number;
  children: RawNode[];
  /** What Cubit's pages call it: setting:<key>, rule:<id>, player:<key>, items, respawn; in a chunk fixed, blocks, biomes. */
  known: string | null;
}

/** A value read from the game's notation: its kind and how the game writes it, or why it is not one. */
export interface SnbtValue {
  kind: string | null;
  text: string | null;
  error: string | null;
}

/** Where a player comes back after dying: a bed's or anchor's block, or one /spawnpoint set. */
export interface RespawnPoint {
  pos: [number, number, number];
  /** Such as minecraft:the_nether; always the overworld before 1.16. */
  dimension: string;
  /** The way they face, in degrees; kept from 1.16. */
  yaw: number;
  /** Looking up or down, kept from 1.21.9. */
  pitch: number;
  /** Holds without a bed or charged respawn anchor there, as /spawnpoint sets it. */
  forced: boolean;
}

/** A line of text with one style: a custom name or a lore line. */
export interface TextLine {
  text: string;
  /** A colour name, as the game names them, or #rrggbb (1.16 on); null for the game's own. */
  color: string | null;
  bold: boolean;
  /** The game draws custom names and lore in italics unless told not to. */
  italic: boolean;
}

export interface EnchantmentLevel {
  id: string;
  level: number;
}

/** What Cubit shows and changes of a stack's extra data. */
export interface ItemDetails {
  name: TextLine | null;
  /** The name holds more than one style or text that is not plain; `name` is its plain text. */
  nameRich: boolean;
  lore: TextLine[];
  loreRich: boolean;
  /** As stored; an enchanted book's are the ones it gives. */
  enchantments: EnchantmentLevel[];
  /** Null when the stack keeps none. */
  damage: number | null;
  /** The stack's own most damage (1.20.5 on), in place of the item's. */
  maxDamage: number | null;
  unbreakable: boolean;
  /** Everything else it holds, kept as it is, such as minecraft:dyed_color or display.color. */
  other: string[];
}

/** What to change of a stack's extra data; what is absent stays as it is. */
export interface DetailsChange {
  /** Null takes the name away. */
  name?: TextLine | null;
  /** The whole lore; empty takes it away. */
  lore?: TextLine[];
  /** The whole list. */
  enchantments?: EnchantmentLevel[];
  damage?: number;
  unbreakable?: boolean;
}

/** An enchantment of the world's version, for choosing one. */
export interface EnchantmentTableEntry {
  id: string;
  /** The highest level the game gives; data holds up to 255. */
  maxLevel: number;
  name: string;
  /** The items it goes on, as the anvil and /enchant decide. */
  items: string[];
  /** The enchantments it cannot be combined with. */
  exclusive: string[];
}

/** An item of the world's version, for choosing one. */
export interface ItemTableEntry {
  id: string;
  /** The most a stack holds: the game drops a larger one since 1.20.5. */
  maxStack: number;
  /** How much damage it takes before it breaks; 0 when it does not wear. */
  maxDamage: number;
  /** As the game names it in English. */
  name: string;
}

export type ItemContainer = 'inventory' | 'ender_chest';

/** A player's value, such as health, game_mode, pos_x or may_fly. */
export interface PlayerValue {
  key: string;
  value: DataValue;
  /** False for what is shown only: the dimension, the experience in all. */
  editable: boolean;
}

export interface ItemStack {
  container: ItemContainer;
  /** '0' to '35' (the hotbar is 0 to 8), or head, chest, legs, feet, offhand; '0' to '26' in the ender chest. */
  slot: string;
  /** Such as minecraft:diamond_sword. */
  id: string;
  count: number;
  /** The keys of its extra data, such as minecraft:enchantments or display; empty for an item as the game makes it. */
  extra: string[];
  details: ItemDetails;
}

/** Items drawn as the game's inventory draws them, from the game files on this computer. */
export interface ItemIcons {
  /** Texture size: `level0` holds layers of size x size RGBA. */
  size: number;
  level0: Uint8Array;
  /** One per id asked, in order. */
  icons: PaletteEntry[];
}

export interface PlayerData {
  file: string;
  values: PlayerValue[];
  items: ItemStack[];
  /** True when armour and the off hand are kept apart from the inventory (1.21.5 on). */
  equipmentCompound: boolean;
  /** Null: they come back at the world spawn. */
  respawn: RespawnPoint | null;
  /** False where Cubit reads the player only: a Bedrock world's, yet. */
  editable: boolean;
}

export interface PlaceInfo {
  /** Null where the game has not generated the chunk. */
  chunk: ChunkInfo | null;
  top: number | null;
  /** Null before 1.18, whose chunks name biomes by number. */
  biome: string | null;
}

/** The block a ray from the camera hit first. */
export interface PickHit {
  block: [number, number, number];
  face: Face;
  /** The block state, such as `minecraft:oak_stairs[facing=east,half=bottom]`. */
  state: string;
  distance: number;
  /** The outline: boxes relative to the block, six numbers each (min x y z, max x y z). */
  boxes: number[];
  /** The biome there, such as `minecraft:plains`; null where the chunk keeps none. */
  biome: string | null;
}

/** The biomes of an area from above: a cell per `step` blocks, row by row from the north-west. */
export interface BiomeMap {
  palette: string[];
  /** An index into `palette` per cell, 65,535 where no chunk is generated. */
  cells: Uint16Array;
}

/** A texture of a palette icon: a layer of the texture array, tinted with RGB where the game tints it. */
export interface PaletteLayer {
  texture: number;
  tint: number | null;
}

/**
 * A block of the world's version and how to draw its icon: a cube from its
 * top, south and east faces, as the game's inventory does, a flat face, or
 * nothing to show.
 */
export interface PaletteEntry {
  /** Such as `minecraft:oak_log`. */
  id: string;
  /** The state the icon shows, such as `minecraft:oak_log[axis=y]`. */
  state: string;
  kind: 'cube' | 'flat' | 'picture' | 'none';
  top: PaletteLayer[];
  south: PaletteLayer[];
  east: PaletteLayer[];
  flat: PaletteLayer[];
  /** The whole icon, 64 x 64 RGBA, for what the game draws with a shape of its own code: chests, beds, heads, banners, the shield. */
  picture?: Uint8Array;
  /** The game's block tags that hold it, such as `minecraft:logs` or `minecraft:mineable/axe`. */
  tags: string[];
}

/** A tab of the game's creative inventory: its blocks, as indices into the palette's, in the game's order. */
export interface PaletteTab {
  /** Such as `minecraft:building_blocks`. */
  id: string;
  /** Such as "Building Blocks". */
  name: string;
  blocks: number[];
}

/** Every block of the world's version, and the creative inventory's tabs that hold any of them. */
export interface Palette {
  blocks: PaletteEntry[];
  tabs: PaletteTab[];
}

/** A block of a pattern and its weight. */
export interface PatternEntry {
  /** Such as `stone_bricks` or `oak_stairs[facing=east]`. */
  block: string;
  weight: number;
}

/** A fill: a box's blocks set to a pattern, only where the mask matches when there is one. */
/**
 * The blocks an operation works on: a box; a lasso (a polygon of columns,
 * corners as x, z, between two heights); a brush stroke (points as x, y, z,
 * a radius and a tip shape; a pencil is radius 0.5); or the blocks the last
 * magic wand selected.
 */
export type RegionSpec =
  | { kind: 'box'; from: [number, number, number]; to: [number, number, number] }
  | { kind: 'prism'; points: [number, number][]; minY: number; maxY: number }
  | { kind: 'brush'; points: [number, number, number][]; radius: number; shape: BrushShape; height?: number }
  | { kind: 'wand' }
  /** The ellipsoid or upright cylinder that touches a box's sides. */
  | { kind: 'inscribed'; from: [number, number, number]; to: [number, number, number]; shape: 'ellipsoid' | 'cylinder' }
  /** The convex hull of up to 64 blocks. */
  | { kind: 'convex'; points: [number, number, number][] }
  /** The blocks of one region (`parts`) for which WorldEdit's expression is above 0, or with `hollow` its outside only. */
  | { kind: 'formula'; parts: RegionSpec[]; expression: string; origin: FormulaOrigin; hollow: boolean }
  /** The blocks of any of up to 64 regions, none of them a union. */
  | { kind: 'union'; parts: RegionSpec[] }
  /** The four walls of a box, or with `faces` all six sides, `thickness` blocks deep. */
  | { kind: 'shell'; from: [number, number, number]; to: [number, number, number]; faces: boolean; thickness: number }
  /** A shape at a block: see `ShapeSpec`. */
  | ({ kind: 'shape' } & ShapeSpec)
  /** A line through the points, `radius` thick (0 for one block wide). */
  /** A line through `points`, `radius` thick; `curved` a smooth curve through them (WorldEdit's //curve), `hollow` a thick one's outside only. */
  | { kind: 'line'; points: [number, number, number][]; radius: number; curved?: boolean; hollow?: boolean };

/** A shape placed at a block: an ellipsoid centred there (three radii), or a
 * cylinder, cone (two radii, x and z) or pyramid standing on it, `levels` high
 * (a pyramid's size; negative goes down). */
export interface ShapeSpec {
  shape: ShapeKind;
  from: [number, number, number];
  radii: number[];
  levels: number;
  hollow: boolean;
}

export type ShapeKind = 'ellipsoid' | 'cylinder' | 'cone' | 'pyramid';

/** The outline of a shape or line before it is applied, as a wand selection's, with its size. */
export interface RegionOutline {
  outline: number[];
  step: number;
  blocks: number;
  from: [number, number, number];
  to: [number, number, number];
}

export type BrushShape = 'sphere' | 'cylinder' | 'cube';

/** What a magic wand selected: the blocks joined to the one clicked that are the same block. */
/** A block and its properties: each one's value, and every value it takes. */
export interface BlockStateView {
  id: string;
  properties: { name: string; value: string; values: string[] }[];
}

/** The air of a hole for the magic wand, from a block of air at its top: how far (0 to 64), how many levels down, and whether under overhangs too. */
export interface HoleChoice {
  radius: number;
  depth: number;
  around: boolean;
}

export interface WandSelection {
  blocks: number;
  /** False when it stopped at 2 million blocks before every joined block. */
  complete: boolean;
  from: [number, number, number];
  to: [number, number, number];
  /** Its outline as segments, six numbers each (from x y z, to x y z, block corners); null when too large to draw. */
  outline: number[] | null;
  /** 1 when the outline is the blocks' own; else the side of the cells it is drawn in (2, 4 ... 64), as the blocks' would take too many lines. */
  outlineStep: number;
  /** Stopped by `editor.cancel`: nothing selected, the last selection kept; the other fields are empty. */
  cancelled: boolean;
}

/** Ground smoothing over a region: column heights evened out `iterations` times. */
export interface SmoothOperation {
  name: string;
  dimension: Dimension;
  region: RegionSpec;
  iterations: number;
  /** The blocks that count as ground; null for every block but air. */
  mask: string[] | null;
}

/** A region repeated `count` times next to itself, one step along `direction` (a unit vector). */
export interface StackOperation {
  name: string;
  dimension: Dimension;
  region: RegionSpec;
  count: number;
  direction: [number, number, number];
  includeAir: boolean;
  /** Whether its biomes are repeated too. */
  biomes?: boolean;
}

/** A biome for the cells a region reaches, only where they are one of `only` when given. */
export interface BiomeOperation {
  name: string;
  dimension: Dimension;
  region: RegionSpec;
  biome: string;
  only: string[] | null;
}

/** Layers of a pattern on the surface of each column of a region: its highest block that is not air, where it is in the mask when there is one. */
export interface OverlayOperation {
  name: string;
  dimension: Dimension;
  region: RegionSpec;
  pattern: PatternEntry[];
  layers: number;
  mask: string[] | null;
}

/** A region moved `by` blocks with its block data and entities, what it leaves set to `leave` (air when empty). */
/**
 * A region put back as one of the world's backups (`backup`, its id) holds
 * it, or with `fromSeed` as the world's version generates it from its seed:
 * blocks, their data and the entities in it, and from the seed its biomes.
 */
export interface RestoreOperation {
  name: string;
  dimension: Dimension;
  region: RegionSpec;
  /** The backup's id; left out with `fromSeed`. */
  backup?: string;
  /** Generate the region anew with the game's own server of the world's version, then put it back as generated. */
  fromSeed?: boolean;
  /** With `fromSeed` in a world from before 1.13: the version whose server makes the land, one of `seedVersions`; the world's own when left out. */
  seedVersion?: string;
  /**
   * Have the game's own server place one of its features, structures or
   * structure templates at `at` into the region as it is staged, then put
   * the region back as the server left it. Java from 1.19, whose `place`
   * command does it.
   */
  place?: GamePlacement;
}

/** What the game's `place` command puts where. */
export interface GamePlacement {
  kind: GamePlaceKind;
  /** Such as `minecraft:oak`, `minecraft:village_plains` or `minecraft:igloo/top`. */
  id: string;
  /** Block x, y and z: a feature's and structure's origin, a template's north-west bottom corner. */
  at: [number, number, number];
}

export type GamePlaceKind = 'feature' | 'structure' | 'template';

/** The first data version whose server has the `place` command: 1.19. */
export const PLACE_DATA_VERSION = 3105;

/** What the game's `place` command can put into a world of a version, by id. */
export interface WorldgenList {
  features: string[];
  structures: string[];
  templates: string[];
}

/** Which object: a block entity by its block, or an entity by its UUID. */
export interface ObjectKey {
  block?: [number, number, number];
  uuid?: string;
}

/** A block entity or entity as the Objects list shows it. */
export interface ObjectEntry {
  key: ObjectKey;
  /** Such as minecraft:chest or minecraft:zombie. */
  id: string;
  /** A block entity's block, an entity's feet. */
  position: [number, number, number];
  name: string | null;
  /** What it holds or says, in a few words. */
  summary: string;
  tamed: boolean;
  villager: boolean;
  /** Entities riding it, all the way up. */
  riders: number;
  /** An entity's group for removing: mob, drop or thing; null for a block entity. */
  group: 'mob' | 'drop' | 'thing' | null;
}

/** One side of a sign. */
export interface SignSide {
  lines: TextLine[];
  /** A dye name, such as black. */
  color: string;
  glowing: boolean;
}

/** A stack in a container's slot. */
/** A slot of what a living entity wears and holds, as the game names it in `equipment`. */
export type GearSlot = 'head' | 'chest' | 'legs' | 'feet' | 'body' | 'mainhand' | 'offhand';
export const GEAR_SLOTS: readonly GearSlot[] = ['head', 'chest', 'legs', 'feet', 'body', 'mainhand', 'offhand'];
/** A slot of an object: a container's by number, or one of what an entity wears and holds. */
export type ObjectSlot = number | GearSlot;

/** A spawner's numbers, as both games name them. */
export type SpawnerKey = 'Delay' | 'MinSpawnDelay' | 'MaxSpawnDelay' | 'SpawnCount' | 'MaxNearbyEntities' | 'RequiredPlayerRange' | 'SpawnRange';
export const SPAWNER_KEYS: readonly SpawnerKey[] = ['Delay', 'MinSpawnDelay', 'MaxSpawnDelay', 'SpawnCount', 'MaxNearbyEntities', 'RequiredPlayerRange', 'SpawnRange'];

/** An entity type a spawner can make. */
export interface MobTableEntry {
  id: string;
  name: string;
  /** A living one (a mob). */
  living: boolean;
}

export interface SlotStack {
  slot: ObjectSlot;
  id: string;
  count: number;
  extra: string[];
  details: ItemDetails;
}

/** One object as its editor shows it. */
export interface ObjectView {
  key: ObjectKey;
  id: string;
  /** The data version it is kept at: its chunk's. */
  dataVersion: number;
  name: TextLine | null;
  nameRich: boolean;
  /** A container's slots; null for what holds none. */
  slots: number | null;
  items: SlotStack[];
  lootTable: string | null;
  signFront: SignSide | null;
  /** From 1.20 on. */
  signBack: SignSide | null;
  signWaxed: boolean | null;
  /** An entity's feet and facing (yaw, pitch). */
  entity: { position: [number, number, number]; rotation: [number, number] } | null;
  /** A living entity's health and the most it has. */
  health: { value: number; max: number } | null;
  /** The slots of what a living entity wears and holds that the editor offers; their stacks are in `items`. */
  equipment: GearSlot[] | null;
  /** A spawner's mob (as Java names it where Java has it) and numbers. */
  spawner: { mob: string | null; values: Partial<Record<SpawnerKey, number>> } | null;
  raw: RawNode;
  /** Every tag in the game's notation. */
  snbt: string;
  /** A Bedrock world's: names, lore and sign lines are plain text; the raw tags are its record as the game stores it. */
  bedrock: boolean;
}

/** One change to an object. */
export type ObjectEdit =
  | { kind: 'name'; text: TextLine | null }
  | { kind: 'set_item'; slot: ObjectSlot; id: string; count: number }
  | { kind: 'item_count'; slot: ObjectSlot; count: number }
  | { kind: 'item_details'; slot: ObjectSlot; details: DetailsChange }
  | { kind: 'remove_item'; slot: ObjectSlot }
  | { kind: 'health'; value: number }
  | { kind: 'spawner_mob'; id: string }
  | { kind: 'spawner_value'; key: SpawnerKey; value: number }
  | { kind: 'sign_lines'; back: boolean; lines: TextLine[] }
  | { kind: 'sign_color'; back: boolean; color: string }
  | { kind: 'sign_glowing'; back: boolean; on: boolean }
  | { kind: 'sign_waxed'; on: boolean }
  | { kind: 'position'; numbers: [number, number, number] }
  | { kind: 'rotation'; numbers: [number, number] }
  | { kind: 'raw_set'; path: string[]; value: string };

/** Changes to one object, staged as one operation; `near` is a block where it is now. */
export interface ObjectOperation {
  name: string;
  dimension: Dimension;
  key: ObjectKey;
  near: [number, number, number];
  edits: ObjectEdit[];
}

/** Removing a region's entities by group and kind, sparing named ones, pets and villagers unless asked. */
export interface RemoveEntitiesOperation {
  name: string;
  dimension: Dimension;
  region: RegionSpec;
  mobs: boolean;
  drops: boolean;
  things: boolean;
  /** Only these kinds of the groups; null for all of them. */
  kinds: string[] | null;
  keepNamed: boolean;
  keepTamed: boolean;
  keepVillagers: boolean;
}

/** The fluids a drain or a settle takes; `waterlogged` has a water drain dry blocks that hold water. */
export interface FluidChoice {
  water: boolean;
  lava: boolean;
  waterlogged: boolean;
}

/**
 * Hollowing (a shell `thickness` thick stays, the inside becomes `pattern`,
 * air when empty), naturalizing, deleting every chunk a region reaches,
 * pruning (every chunk of the dimension it does not reach), draining
 * fluids to air or settling flowing fluids into sources.
 */
/** What x, y and z are in a formula: -1 to 1 across the selection's box, blocks from its middle, or the world's coordinates. */
export type FormulaOrigin = 'scaled' | 'center' | 'world';

export interface TerrainOperation {
  name: string;
  dimension: Dimension;
  region: RegionSpec;
  kind: 'hollow' | 'naturalize' | 'delete' | 'prune' | 'drain' | 'settle' | 'deform' | 'revolve';
  thickness: number;
  pattern: PatternEntry[];
  /** For pruning: chunks players spent at least this many minutes in are kept too. */
  inhabitedMinutes?: number;
  /** For draining and settling. */
  fluids?: FluidChoice;
  /** For deforming: the expression that moves x, y and z to the block to take, and what they are. */
  expression?: string;
  origin?: FormulaOrigin;
  /** For deforming: the blocks come from the copy, not from the world. */
  fromClipboard?: boolean;
  /** For revolving: how many stand around the axis (2 to 360), and the axis, x and z; a half is the border between two blocks. */
  count?: number;
  axis?: [number, number];
}

/** The terrain brushes, as WorldEdit's of these names. */
export type TerrainBrush = 'morph' | 'raise' | 'lower' | 'gravity' | 'snow' | 'thaw' | 'green' | 'flora' | 'forest' | 'tree' | 'features' | 'feature' | 'flood' | 'splatter' | 'heightmap';

/**
 * A terrain brush stroke: morph (erode and dilate are its presets), raise,
 * lower, gravity, snow, thaw, green, flora, forest, one tree, splatter, or a heightmap stamped at a point.
 */
export interface BrushOperation {
  name: string;
  dimension: Dimension;
  region: RegionSpec;
  kind: TerrainBrush;
  erodeFaces?: number;
  erodePasses?: number;
  dilateFaces?: number;
  dilatePasses?: number;
  /** Snow: a layer more on snow already there. */
  stack?: boolean;
  /** Green: coarse dirt turns to grass too. */
  coarse?: boolean;
  /** Flora and forest: the share of columns that get a plant or a tree, in percent. */
  density?: number;
  /** Forest and tree: the kinds, by id. */
  trees?: string[];
  /** Features and one feature: the kinds, by id. */
  features?: string[];
  /** Flood fill: the blocks and how far from the region's block it goes (`radius`). Splatter: the blocks, how fast the chance falls off (0 to 10), the draws' seed, the stroke and the tip's radius. */
  pattern?: PatternEntry[];
  decay?: number;
  seed?: number;
  points?: [number, number, number][];
  radius?: number;
  /** Heightmap: the picture's brightness 0 to 255 row by row, its size, and the settings. */
  grey?: Uint8Array;
  width?: number;
  height?: number;
  intensity?: number;
  erase?: boolean;
  flatten?: boolean;
  centre?: [number, number, number];
  size?: number;
}

/** Where the game keeps a chunk: its blocks and land, its entities (since 1.17), its points of interest (since 1.14). */
/** Where a chunk's data is kept: a Java chunk's three files, or a Bedrock chunk's block data, its mobs and items, and the records only the game changes. */
export type ChunkPart = 'blocks' | 'entities' | 'poi' | 'records';

/** What one 16 high section of a chunk holds, most first; biomes by name since 1.18. */
export interface ChunkSection {
  /** In sections: blocks from y * 16 up. */
  y: number;
  blocks: { id: string; count: number }[];
  biomes: { id: string; count: number }[];
}

/** Everything stored of one chunk. Tags known as fixed, blocks or biomes are not changed as tags. */
export interface ChunkData {
  /** Each part with its size, compressed. */
  parts: { part: ChunkPart; root: RawNode; bytes: number }[];
  sections: ChunkSection[];
  /** Why its blocks do not read, where they do not. */
  damage: string | null;
  /** The lowest and the highest surface block. */
  surface: [number, number] | null;
  dataVersion: number | null;
  /** Its version's name, such as 1.21.11. */
  version: string | null;
  /** Of a Bedrock chunk, the number of its form, such as 42. */
  form: number | null;
}

/** Each column's highest block, row by row from the north-west, by its place in `blocks` (65535 for none), and its height. */
export interface Land {
  blocks: string[];
  cells: Uint16Array;
  heights: Int16Array;
}

export type ChunkEdit =
  | { kind: 'raw_set'; part: ChunkPart; path: string[]; value: string }
  /** Into a compound under `rawKey`, or at the end of a list without one. */
  | { kind: 'raw_add'; part: ChunkPart; path: string[]; rawKey?: string; value: string }
  | { kind: 'raw_remove'; part: ChunkPart; path: string[] }
  /** Every block of one state, or every cell of one biome, of a section. */
  | { kind: 'block' | 'biome'; section: number; from: string; to: string };

export interface ChunkOperation {
  name: string;
  dimension: Dimension;
  x: number;
  z: number;
  edits: ChunkEdit[];
}

/** A kind of tree: its id, its name, and the block its crown is of. */
export interface TreeKind {
  id: string;
  name: string;
  crown: string;
}

/** A kind of the game's natural features, such as a boulder: its id, name, the group it is listed in, and the block it is known by. */
export interface FeatureKind {
  id: string;
  name: string;
  group: string;
  block: string;
}

export interface MoveOperation {
  name: string;
  dimension: Dimension;
  region: RegionSpec;
  by: [number, number, number];
  includeAir: boolean;
  /** Whether its biomes come along. */
  biomes?: boolean;
  leave: PatternEntry[];
}

export interface EditOperation {
  /** Shown in the history. */
  name: string;
  dimension: Dimension;
  /** The blocks to change when not the box from `from` to `to`. */
  region?: RegionSpec;
  /** Opposite corners, both included. */
  from: [number, number, number];
  to: [number, number, number];
  pattern: PatternEntry[];
  /** Blocks to change, such as `stone` or `oak_log[axis=y]`; null for every block. */
  mask: string[] | null;
}

/** What the clipboard holds: copied blocks, shared by every world of the session. */
export interface ClipboardInfo {
  /** Along x, y and z, as copied. */
  size: [number, number, number];
  /** Blocks other than air. */
  blocks: number;
  /** Positions the world had a block for; a paste leaves the others alone. */
  positions: number;
  blockEntities: number;
  /** Entities copied with the blocks: mobs, item frames, paintings, armor stands. */
  entities: number;
  /** The game version it was made in; a paste into a world of another one is translated (see ClipboardFit). */
  dataVersion: number;
  /** Whether it holds biomes: a copy from a world does, of the files a .schem that kept them. */
  biomes: boolean;
  /** The name of the world copied from, or of the structure file opened. */
  source: string;
  /** Whether it was opened from a structure file rather than copied from a world. */
  fromFile: boolean;
}

/** How the clipboard fits the open world when it was made in another game version. */
export interface ClipboardFit {
  fromVersion: number;
  toVersion: number;
  /** The release it was made in, such as `1.16.5`, when known exactly; else only its data version is. */
  fromName: string | null;
  /** Kinds of block that change form: renamed, or properties fitted. */
  changed: number;
  /** Blocks the world's version lacks; a paste leaves those positions as they are. */
  unknown: { block: string; positions: number }[];
  /** Block entities and entities whose data is brought into this version's form. */
  dataChanged: number;
  /** What this version cannot hold, such as the back of a sign going to a version before 1.20, with how often; between editions, also what Cubit does not convert yet. */
  dataLost: { what: string; count: number }[];
  /** Entities converted from the other edition: a Bedrock world's made Java's, or the other way. */
  converted: number;
  /** Of those, tamed animals: given to the player setPetOwner named, else left wild where they need an owner. */
  tamed: number;
  /** Block entities converted from the other edition: a chest with its items, a sign with its text. */
  convertedBlocks: number;
  /** Made before 1.13 (an MCEdit schematic): fromVersion is the 1.13.2 form it was brought into when opened. */
  legacy: boolean;
  /** The edition the copy was made in, and this world's. */
  fromEdition: 'java' | 'bedrock';
  toEdition: 'java' | 'bedrock';
}

/** A structure file saved from the clipboard. */
export interface SavedStructure {
  file: string;
  /** Such as `Sponge schematic`. */
  format: string;
}

/** A paste of the clipboard with its lowest corner at `at`: mirrored, then turned clockwise by `quarters` quarter turns, seen from above. */
export interface PasteOperation {
  name: string;
  dimension: Dimension;
  at: [number, number, number];
  quarters: 0 | 1 | 2 | 3;
  /** `north_south` swaps north and south (flips z), `east_west` east and west (flips x). */
  mirror: 'none' | 'north_south' | 'east_west';
  /** Whether the copy's air replaces what is there. */
  includeAir: boolean;
  /** Whether the copy's biomes are set too. */
  biomes?: boolean;
}

/** What a copy or cut did: the clipboard afterwards (null when cancelled), and for a cut the edit. */
export interface CopyResult {
  clipboard: ClipboardInfo | null;
  edit: EditResult | null;
  cancelled: boolean;
}

/** What an operation changed, or would change. */
export interface EditSummary {
  name: string;
  blocks: number;
  chunks: number;
  /** Chunks of the box the game has not generated; left alone. */
  ungenerated: number;
  /** Chunks whose part below y 0 the game has still to make, where the box reaches there; nothing is set there. */
  awaiting: number;
  /** Entities added or removed. */
  entities: number;
  /** Block entities whose data it removes (a chest with its contents, a sign with its text), by type; data moved to another block is not counted. */
  removed: { id: string; count: number }[];
  /** What the world's Minecraft (before 1.13) does not have and the edit left out, named, with how many. */
  absent: { id: string; count: number }[];
  /** Biome cells whose biome it changes (columns before 1.15, and in the overworld of 1.15 to 1.17). */
  biomes: number;
  /** Chunks deleted, for the game to make anew. */
  deleted: number;
  /** Chunks a prune left because players spent long enough in them. */
  kept: number;
  millis: number;
}

/** A block a search found, with its state. */
export interface FoundBlock {
  x: number;
  y: number;
  z: number;
  block: string;
}

/** What a search for blocks found: the nearest (up to 10,000), nearest first; how many in all; the chunks looked through. */
/** One block of a count: its whole state and how many. */
export interface BlockCount {
  block: string;
  count: number;
}

/** How many of each block a region or the copy holds, the most first; positions without a block apart. */
export interface CountResult {
  counts: BlockCount[];
  /** Positions without a block: outside the world's heights, in chunks not generated, left out of a copy. */
  empty: number;
  total: number;
  cancelled: boolean;
}

/** Whether a newer Cubit is out, as far as Cubit knows. */
export interface UpdateState {
  /** Whether Cubit asks once a day by itself. */
  automatic: boolean;
  /** When it last asked, in milliseconds since the Unix epoch. */
  checkedAt: number | null;
  /** The version to get, null where this one is the latest. */
  available: string | null;
}

export interface FindResult {
  found: FoundBlock[];
  total: number;
  chunks: number;
  cancelled: boolean;
}

/** What applying, undoing or redoing did; `summary` is null when there was nothing to undo or redo, or when it was cancelled. */
export interface EditResult {
  summary: EditSummary | null;
  /** Stopped by `editor.cancel` before it finished; nothing changed. */
  cancelled: boolean;
  /** Chunks that changed, which the view draws again. */
  changed: { dimension: Dimension; x: number; z: number }[];
  /** The history afterwards. */
  history: HistoryEntry[];
  /** What the user should know about what was done, as sentences: for a restore, what the backup did not have or what changed form. */
  notes: string[];
  /** Why a script did not run to its end, with the line; nothing changed, and `notes` are what it printed until then. */
  failed: string | null;
}

/** One thing a script asks for before it runs, from its `@setting` lines. */
export interface ScriptSetting {
  key: string;
  label: string;
  kind: 'number' | 'integer' | 'text' | 'yesno' | 'choice' | 'block' | 'blocks' | 'biome';
  /** What it is at first, as text; `yes` or `no` for a yes or no. */
  first: string;
  least: number | null;
  most: number | null;
  /** What a choice offers. */
  choices: string[];
}

/** What a script says of itself in the comments at its top, and why it cannot run. */
export interface ScriptInfo {
  name: string | null;
  about: string | null;
  settings: ScriptSetting[];
  /** `line` counts from 1; 0 where the problem stands nowhere in the text. */
  problem: { message: string; line: number } | null;
}

/** A script of the user's: its file's name without `.js`, and its text. */
export interface ScriptFile {
  file: string;
  source: string;
  info: ScriptInfo;
}

export interface ScriptFolder {
  folder: string;
  files: ScriptFile[];
}

/** A run of a script over a region. The same text, settings and seed make the same. */
export interface ScriptOperation {
  name: string;
  dimension: Dimension;
  region: RegionSpec;
  source: string;
  settings: { key: string; value: string }[];
  seed: number;
}

/** One operation of the history. */
export interface HistoryEntry {
  name: string;
  blocks: number;
  /** Biome cells (or columns) it changed. */
  biomes: number;
  chunks: number;
  millis: number;
  /** False for an operation undone and waiting to be redone. */
  applied: boolean;
}

/** The part of a save that runs: region files prepared, the world backed up, changed files written, written files kept as a backup. */
export type SaveStep = 'prepare' | 'backup' | 'write' | 'record';

/** How far the editor's running step has come, in chunks, or in files for a save; `total` is 0 until it is known. */
export interface EditProgress {
  done: number;
  total: number;
  /** Set while a save runs. */
  step?: SaveStep | null;
  /** Set while the game's server generates land: downloading it or Java (bytes), starting, generating (chunks), stopping. */
  game?: GameStep | null;
  /** The game version whose server runs. */
  version?: string;
}

/** What generating land with the game's server is doing. */
export type GameStep = 'server' | 'java' | 'start' | 'generate' | 'stop';

export interface ViewerProgress {
  /** Downloading a game version's files from Mojang. */
  version: string;
  received: number;
  total: number;
}

/** A structure file in the schematic library's folder. */
export interface StructureEntry {
  path: string;
  /** The file name without its extension. */
  name: string;
  /** The folder it is in, relative to the library's folder; empty at the top. */
  folder: string;
  format: 'schem' | 'nbt' | 'litematic' | 'mcstructure' | 'schematic';
  bytes: number;
  /** Last changed, in milliseconds since 1970. */
  modified: number;
}

/** The schematic library's folder and its files, by name. */
export interface StructureFolder {
  /** Null when no folder was chosen and none of the mods' folders exists. */
  folder: string | null;
  files: StructureEntry[];
  /** True when the folder holds more files than are listed. */
  truncated: boolean;
  /** Where the mods keep schematics, offered when there is no folder yet. */
  suggested: string[];
}

/** What a structure file's picture shows, kept with it. */
export interface StructurePictureInfo {
  size: [number, number, number];
  /** Blocks other than air. */
  blocks: number;
  /** The data version the file was saved by. */
  dataVersion: number;
  /** Kinds of block the open world's version does not have. */
  unknown: number;
  /** Too many positions to draw. */
  tooLarge: boolean;
  /** False when there is no picture: no blocks, or too large. */
  drawn: boolean;
  /** How many times smaller than the file the picture's blocks are: 1, or more for a box too large to draw whole. */
  scale: number;
}

export interface StructureCached {
  info: StructurePictureInfo;
  /** PNG bytes; null when `info.drawn` is false. */
  picture: Uint8Array | null;
}

/** A structure file meshed in the open world's version. */
export interface StructurePreview {
  /** Meshes in the batch format of `viewer.mesh`, lowest corner at 0, 0, 0; null without blocks or when too large. */
  mesh: Uint8Array | null;
  size: [number, number, number];
  /** Where its blocks other than air are: lowest corner and highest plus one, x, y, z each; what a picture frames. */
  content: [number, number, number, number, number, number] | null;
  blocks: number;
  dataVersion: number;
  unknown: number;
  tooLarge: boolean;
  /** How many times smaller than the file the mesh is along each axis: 1, or more for a box too large to mesh whole. */
  scale: number;
}

export interface CubitApi {
  version: string;
  platform: 'win32' | 'darwin' | 'linux' | string;
  /** The path of a file or folder dropped on the window; empty for one that is not on disk. */
  pathForFile(file: File): string;
  library: {
    load(): Promise<Library>;
    /** Asks for a world folder, a folder of worlds or a server folder with the native dialog and adds it. Resolves to null when cancelled. */
    addSource(): Promise<AddResult | null>;
    /** Adds folders dropped on the window, as `addSource` does. */
    addPaths(paths: string[]): Promise<AddResult>;
    removeSource(path: string): Promise<Library>;
  };
  /** Puts text on the system clipboard. */
  copyText(text: string): Promise<void>;
  game: {
    /** When the user agreed to the Minecraft EULA (null before), which running the game's server asks; and where to read it. */
    eula(): Promise<{ accepted: string | null; url: string }>;
    /** Records the user's agreement to the Minecraft EULA. */
    acceptEula(): Promise<void>;
    /** Opens the Minecraft EULA in the browser. */
    openEula(): Promise<void>;
  };
  about: {
    /** What the About window shows: the versions Cubit runs on, the log file, and the third-party notices (null in a build without them). */
    info(): Promise<{ electron: string; chrome: string; node: string; logFile: string; notices: string | null; source: string }>;
    /** Opens Cubit's source code in the browser. */
    openSource(): Promise<void>;
    /** Shows the log file in Explorer. */
    showLog(): Promise<void>;
  };
  updates: {
    state(): Promise<UpdateState>;
    /** Asks GitHub whether a newer Cubit is out, at most once a day and only while that is turned on. */
    daily(): Promise<UpdateState>;
    /** Asks now; fails with the reason when there is no answer. */
    ask(): Promise<UpdateState>;
    /** Whether Cubit asks by itself. */
    setAutomatic(on: boolean): Promise<UpdateState>;
    /** Opens the newer version's page in the browser, or that of all releases. */
    open(): Promise<void>;
  };
  /** A text editing command on what has focus, as its keyboard shortcut would do it: for the context menus of text fields. */
  editCommand(command: 'undo' | 'redo' | 'cut' | 'copy' | 'paste' | 'delete' | 'selectAll'): Promise<void>;
  /** Writes an error the page met into Cubit's log file, so a failure can be traced afterwards. */
  reportError(report: { kind: string; message: string; stack?: string }): void;
  /** Where the log file is, for showing to the user. */
  logFile(): Promise<string>;
  world: {
    /** The world's icon as a data URL, or null when it has none. */
    icon(folder: string): Promise<string | null>;
    showInFolder(folder: string): Promise<void>;
    /** Checks the world. Progress arrives through `onVerifyProgress`. */
    verify(folder: string): Promise<VerifyResult>;
    cancelVerify(): Promise<void>;
    /** What the world can be converted to, the other edition first, then Java versions from the newest; none where only its game upgrades it. */
    convertTargets(folder: string): Promise<ConvertTarget[]>;
    /** Makes the world anew as `target` under `name`, in a new folder inside `place`; the world itself is only read. `player` is who becomes the host of a world of the other edition: a player's `file`, `none` for nobody, null for the world's own host or only player. Progress arrives through `onConvertProgress`. Fails while the game has the world open. */
    convert(folder: string, target: string, name: string, place: string, player: string | null): Promise<ConvertResult>;
    cancelConvert(): Promise<void>;
    /** Asks for the folder to put a converted world in; null when none was chosen. */
    chooseConvertPlace(): Promise<string | null>;
    onConvertProgress(listener: (progress: VerifyProgress) => void): () => void;
    /** The world's backups, newest first. */
    backups(folder: string): Promise<BackupInfo[]>;
    /** Backs the world up now; resolves to its backups, newest first. */
    backUp(folder: string): Promise<BackupInfo[]>;
    /** Puts the world back to one of its backups. The world as it is now is backed up first, so the restore can be taken back; edits staged in Cubit are dropped. Fails while the game has the world open. */
    restoreBackup(folder: string, id: string): Promise<RestoreResult>;
    /** The world's settings and game rules, where each is kept. */
    data(folder: string): Promise<WorldData>;
    /** Writes changes to the world's settings and game rules in one commit, backed up first. Fails while the game has the world open. */
    saveData(folder: string, edits: DataEdit[]): Promise<{ edits: number; files: number }>;
    /** One player's values and items; `file` as PlayerInfo.file names them. */
    playerData(folder: string, file: string): Promise<PlayerData>;
    /** The items of a Java world at this data version, of one of a Minecraft before 1.13 (its era, such as '1.7'), or of a Bedrock world ('bedrock', as Java items where Java has them), by id: what a slot can hold and how many. */
    items(table: number | 'bedrock' | `1.${number}`): Promise<ItemTableEntry[]>;
    /** The entity types a spawner makes in a world of this data version, or Bedrock's. */
    mobs(table: number | 'bedrock'): Promise<MobTableEntry[]>;
    /** The world's data files, for Raw data. */
    rawFiles(folder: string): Promise<RawFileEntry[]>;
    /** Every tag of one data file. */
    rawRead(folder: string, file: string): Promise<RawNode>;
    /** Reads a value in the game's notation, such as 5b or {a: 1}. */
    parseSnbt(text: string): Promise<SnbtValue>;
    /** The enchantments of a Java world at this data version, or of a Bedrock world ('bedrock', by Java's names): levels, names, the items each goes on. */
    enchantments(table: number | 'bedrock' | `1.${number}`): Promise<EnchantmentTableEntry[]>;
    /** Icons of items, from the game files of the world's version already on this computer; null where there are none. Never downloads. */
    itemIcons(folder: string, ids: string[]): Promise<ItemIcons | null>;
    onVerifyProgress(listener: (progress: VerifyProgress) => void): () => void;
    /** The world around its spawn as a player sees it, to turn in the library, from game files already on this computer; never downloads. */
    preview(folder: string, texturesKey: string | null): Promise<WorldPreviewResult>;
    /** The world's picture for the library, kept for the world as it is now; `draw` when the page is to draw it from `preview` and `storePicture` it. */
    picture(folder: string): Promise<WorldPictureResult>;
    storePicture(folder: string, png: Uint8Array): Promise<void>;
    /** Drops the edits staged for the world in Cubit; the world on disk never had them. Resolves to the library. */
    discardStaged(folder: string): Promise<Library>;
    /** The players the world has saved, most recently seen first. */
    players(folder: string): Promise<PlayerList>;
    /** Each player's face: their own skin from Mojang where they have an account, else the game's default face for them; with the account's name. */
    faces(folder: string, uuids: string[]): Promise<PlayerFace[]>;
  };
  viewer: {
    /** Opens a world's dimension for viewing, read-only. */
    open(folder: string, dimension: Dimension, start?: [number, number, number]): Promise<ViewerInfo>;
    /** The texture array's mipmap levels, each with every layer's RGBA. */
    textures(): Promise<Uint8Array[]>;
    /** Meshes columns given as x, z pairs; see the cubit-mesh format. */
    mesh(columns: number[]): Promise<Uint8Array>;
    /** The clipboard as it would be pasted, meshed in a frame of its own (lowest corner at 0, 0, 0); null without a clipboard or for one too large to show. */
    pastePreview(quarters: 0 | 1 | 2 | 3, mirror: 'none' | 'north_south' | 'east_west'): Promise<Uint8Array | null>;
    /** Every block of the world's version with its icon and tags, and the creative inventory's tabs, for the palette. */
    palette(): Promise<Palette>;
    /** The features, structures and structure templates of the world's version, which the game's `place` command takes. */
    worldgen(): Promise<WorldgenList>;
    /** The first block along a ray within `maxDistance` blocks; fluids stop it only when asked. */
    pick(origin: [number, number, number], direction: [number, number, number], maxDistance: number, fluids: boolean): Promise<PickHit | null>;
    /** What is known about the place at block x, y, z. */
    placeInfo(x: number, y: number, z: number): Promise<PlaceInfo>;
    /**
     * Where the feet go for a move: up or down a floor from feet at `at`, onto the block at `at`,
     * or through the wall in front of eyes at `at` looking along `direction`. Null when there is nowhere.
     */
    move(kind: MoveKind, at: [number, number, number], direction?: [number, number, number]): Promise<[number, number, number] | null>;
    /** The biomes of the world's game version, by name. */
    biomes(): Promise<string[]>;
    /** The biomes of `width` x `height` cells of `step` blocks from block x, z, each at its centre column's surface. */
    biomeMap(x: number, z: number, width: number, height: number, step: number): Promise<BiomeMap>;
    close(): Promise<void>;
    onProgress(listener: (progress: ViewerProgress) => void): () => void;
  };
  /**
   * Staged editing of one world: edits are kept apart from it, with undo and
   * redo, and written only by `save`. The viewer shows the staged world.
   */
  scripts: {
    /** The user's scripts, by name. */
    list(): Promise<ScriptFolder>;
    /** What a script's text says of itself, and whether it reads as a script. */
    info(source: string): Promise<ScriptInfo>;
    /** Saves a script under a name; one there already only with `replace`. */
    save(name: string, source: string, replace: boolean): Promise<ScriptFolder>;
    /** Opens the scripts' folder in the file manager. */
    openFolder(): Promise<void>;
    /** Opens the guide to writing scripts in the browser. */
    help(): Promise<void>;
  };
  structures: {
    /** The structure files of `folder`, or of the library's own folder when null. */
    list(folder: string | null): Promise<StructureFolder>;
    /** Asks for a folder, makes it the library's and lists it; null when cancelled. */
    chooseFolder(): Promise<StructureFolder | null>;
    /** Makes a suggested folder the library's and lists it. */
    useFolder(folder: string): Promise<StructureFolder>;
    /** Opens the library's folder in the file manager. */
    openFolder(): Promise<void>;
    /** A file's picture drawn earlier in the open world's version; null when there is none or the file changed. */
    cached(path: string): Promise<StructureCached | null>;
    /** Keeps a file's picture for next time. */
    store(path: string, info: StructurePictureInfo, picture: Uint8Array | null): Promise<void>;
    /** Meshes a file in the open world's version, for its picture. */
    preview(path: string): Promise<StructurePreview>;
  };
  editor: {
    /** Opens the world's stage, with what an earlier session staged; resolves to its history. */
    open(folder: string): Promise<HistoryEntry[]>;
    /** Counts what an operation would change. */
    preview(op: EditOperation): Promise<EditResult>;
    apply(op: EditOperation): Promise<EditResult>;
    undo(): Promise<EditResult>;
    redo(): Promise<EditResult>;
    /** Writes the staged edits into the world, backed up first; refused while the game has it open. */
    save(): Promise<{ operations: number; files: number }>;
    /** Drops the staged edits. */
    discard(): Promise<void>;
    /** Copies a box of the staged world into the clipboard. */
    copy(dimension: Dimension, region: RegionSpec): Promise<CopyResult>;
    /** Finds the blocks of a dimension any of `blocks` matches, in the staged world, within `region` when given; the nearest to `near` first. */
    find(dimension: Dimension, blocks: string[], region: RegionSpec | null, near: [number, number, number]): Promise<FindResult>;
    /** The smallest box holding the region's blocks that `blocks` names, or every block but air (`//trim`); from and to null when none is. */
    trim(dimension: Dimension, region: RegionSpec, blocks: string[] | null): Promise<{ from: [number, number, number] | null; to: [number, number, number] | null; cancelled: boolean }>;
    /** Counts each block of a region of the staged world (`//count`, `//distr`). */
    count(dimension: Dimension, region: RegionSpec): Promise<CountResult>;
    /** The block at a position as it is now, unsaved edits included; null where no chunk holds one. */
    blockState(dimension: Dimension, at: [number, number, number]): Promise<BlockStateView | null>;
    /** Counts each block of the copy; null without one. */
    clipboardCount(): Promise<CountResult | null>;
    /** Why a mask's text (WorldEdit's mask language) is not a mask of the open world; null when it is. */
    maskProblem(text: string): Promise<string | null>;
    /** Why a text is not a program of WorldEdit's expression language; null when it is. */
    expressionProblem(text: string, shape?: boolean): Promise<string | null>;
    /** Says what is selected, for the masks #region and #dregion. */
    setSelection(region: RegionSpec | null): Promise<void>;
    /** Holds every edit from now on to a mask (WorldEdit's //gmask); null frees them. Biomes, entities and whole chunks are not held to it. */
    setGlobalMask(text: string | null): Promise<void>;
    /** Copies a region into the clipboard and clears it (air, entities removed), as one operation. */
    cut(dimension: Dimension, region: RegionSpec): Promise<CopyResult>;
    /** Selects with the magic wand: the blocks joined to `at` that are the same block, or with `exact` the same state. */
    selectWand(dimension: Dimension, at: [number, number, number], exact: boolean, hole?: HoleChoice): Promise<WandSelection>;
    /** A lasso's outline around exactly the columns it selects, as a wand selection's (nine numbers an edge) with its step; null past 16 million columns. */
    lassoOutline(points: [number, number][], minY: number, maxY: number): Promise<{ outline: number[]; step: number } | null>;
    previewSmooth(op: SmoothOperation): Promise<EditResult>;
    smooth(op: SmoothOperation): Promise<EditResult>;
    previewStack(op: StackOperation): Promise<EditResult>;
    stack(op: StackOperation): Promise<EditResult>;
    previewBiome(op: BiomeOperation): Promise<EditResult>;
    setBiome(op: BiomeOperation): Promise<EditResult>;
    previewOverlay(op: OverlayOperation): Promise<EditResult>;
    overlay(op: OverlayOperation): Promise<EditResult>;
    previewTerrain(op: TerrainOperation): Promise<EditResult>;
    /** A terrain brush stroke: what it would change, and staged. */
    previewBrush(op: BrushOperation): Promise<EditResult>;
    brush(op: BrushOperation): Promise<EditResult>;
    terrain(op: TerrainOperation): Promise<EditResult>;
    /** The block entities and entities of a region, as the stage has it now. */
    objects(dimension: Dimension, region: RegionSpec): Promise<ObjectEntry[]>;
    /** One object as its editor shows it; null where it is not there any more. */
    object(dimension: Dimension, key: ObjectKey, near: [number, number, number]): Promise<ObjectView | null>;
    /** Changes to one object: what they would change, and staged as one operation. */
    previewObject(op: ObjectOperation): Promise<EditResult>;
    editObject(op: ObjectOperation): Promise<EditResult>;
    /** How many of each kind removing would take. */
    /** Everything stored of one chunk with what is staged; null where the game has not generated it. */
    chunkData(dimension: Dimension, x: number, z: number): Promise<ChunkData | null>;
    /** The land from above around a chunk, `radius` chunks to every side. */
    land(dimension: Dimension, x: number, z: number, radius: number): Promise<Land>;
    /** Changes what is stored of one chunk, as one operation. */
    editChunk(op: ChunkOperation): Promise<EditResult>;
    removalCounts(op: RemoveEntitiesOperation): Promise<{ id: string; count: number }[]>;
    previewRemoveEntities(op: RemoveEntitiesOperation): Promise<EditResult>;
    removeEntities(op: RemoveEntitiesOperation): Promise<EditResult>;
    /** The world's backups, newest first, Bedrock worlds' included: what a region can be restored from. */
    backups(): Promise<BackupInfo[]>;
    /** Restoring a region from a backup: what it would change, and staged. */
    /** Runs a script and counts what it would change. */
    previewScript(op: ScriptOperation): Promise<EditResult>;
    /** Runs a script and stages what it makes as one step. */
    script(op: ScriptOperation): Promise<EditResult>;
    previewRestore(op: RestoreOperation): Promise<EditResult>;
    restore(op: RestoreOperation): Promise<EditResult>;
    previewMove(op: MoveOperation): Promise<EditResult>;
    move(op: MoveOperation): Promise<EditResult>;
    /** The lowest and highest heights blocks can be at where x, z is, as the world stores them; null where the game has not generated it. */
    heightRange(dimension: Dimension, x: number, z: number): Promise<[number, number] | null>;
    /** The kinds of tree the world's version has the blocks of, in the order to list them. */
    treeKinds(): Promise<TreeKind[]>;
    /** The natural features whose blocks the world's version has. */
    featureKinds(): Promise<FeatureKind[]>;
    /** The outline of a shape or line before it is applied; null past 8 million blocks. */
    regionOutline(region: RegionSpec): Promise<RegionOutline | null>;
    /** Counts what a paste would change. */
    previewPaste(op: PasteOperation): Promise<EditResult>;
    paste(op: PasteOperation): Promise<EditResult>;
    /** What the clipboard holds; null before the first copy. */
    clipboard(): Promise<ClipboardInfo | null>;
    /** How the clipboard fits the open world when made in another game version; null without one or when the versions match. */
    clipboardFit(): Promise<ClipboardFit | null>;
    /** The player of this world whom tamed animals pasted from the other edition are given to: a Java player's UUID, a Bedrock player's file (PlayerInfo.file); null for nobody. */
    setPetOwner(player: string | null): Promise<void>;
    /** Asks for a structure file (.schem, .nbt, .litematic, .mcstructure, .schematic) and opens it as the clipboard; null when none was chosen. */
    openStructure(): Promise<ClipboardInfo | null>;
    /** Opens a file of the schematic library as the clipboard. */
    importStructure(path: string): Promise<ClipboardInfo | null>;
    /** Opens a structure file dropped on the window as the clipboard. */
    importDropped(path: string): Promise<ClipboardInfo | null>;
    /** Asks where to save the clipboard as a structure file and saves it; null when cancelled. */
    saveStructure(): Promise<SavedStructure | null>;
    /** Stops a running preview or apply before its next chunk; it resolves as cancelled, having changed nothing. */
    cancel(): Promise<void>;
    close(): Promise<void>;
    /** Progress of the running preview, apply, undo or redo, a few times a second. */
    onProgress(listener: (progress: EditProgress) => void): () => void;
  };
}
