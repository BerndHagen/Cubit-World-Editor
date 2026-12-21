/**
 * Chunk data: what the page says of a chunk's stored tags, and the changes
 * waiting for one chunk. The game keeps a chunk in up to three places, its
 * parts; their tags are named in plain words beside the game's own names.
 * A section's blocks and biomes are packed numbers, shown as kinds with
 * counts and changed by replacing one kind with another. Pure, so it can be
 * tested without the app.
 */
import type { ChunkEdit, ChunkPart, ChunkSection, RawNode } from '../shared/api';
import { kindName } from './objects.ts';
import type { Pending } from './worldData.ts';

/** The parts in the order the page lists them. */
export const PARTS: readonly ChunkPart[] = ['blocks', 'entities', 'poi', 'records'];

export const PART_LABEL: Record<ChunkPart, string> = {
  blocks: 'Blocks and land',
  entities: 'Mobs and items',
  poi: 'Points of interest',
  records: "The game's own records",
};

/** A Bedrock chunk's blocks are packed records, so of its first part only the block data is tags. */
export const partLabel = (part: ChunkPart, bedrock: boolean) => (bedrock && part === 'blocks' ? 'Block data' : PART_LABEL[part]);

/** Where the game keeps each part, for the page's notes. */
export const PART_FOLDER: Record<ChunkPart, string> = { blocks: 'region', entities: 'entities', poi: 'poi', records: 'db' };

/** Tags by their name, the same wherever they are. */
const NAMES: Record<string, string> = {
  DataVersion: 'Game version it was saved by',
  Level: 'Everything else, as before 1.18',
  xPos: 'Chunk X',
  zPos: 'Chunk Z',
  yPos: 'Lowest section',
  Status: 'How far the game made it',
  status: 'How far the game made it',
  LastUpdate: 'Last saved, in game ticks',
  InhabitedTime: 'Time players spent here',
  isLightOn: 'Light worked out',
  LightPopulated: 'Light worked out',
  TerrainPopulated: 'Trees and ores placed',
  Heightmaps: 'Highest blocks of each column',
  WORLD_SURFACE: 'Highest block',
  WORLD_SURFACE_WG: 'Highest block, while generating',
  MOTION_BLOCKING: 'Highest block that stops movement or holds a liquid',
  MOTION_BLOCKING_NO_LEAVES: 'The same, leaves left out',
  OCEAN_FLOOR: 'Highest solid block',
  OCEAN_FLOOR_WG: 'Highest solid block, while generating',
  sections: 'Sections, 16 blocks high each',
  Y: 'Height, in sections',
  block_states: 'Blocks',
  BlockStates: 'Packed block numbers',
  palette: 'Kinds',
  Palette: 'Kinds of block',
  data: 'Packed numbers',
  biomes: 'Biomes',
  Biomes: 'Biomes',
  BlockLight: 'Light from blocks',
  SkyLight: 'Light from the sky',
  block_entities: 'Chests, signs and other block data',
  TileEntities: 'Chests, signs and other block data',
  Entities: 'Mobs and items',
  block_ticks: 'Blocks waiting for their update',
  TileTicks: 'Blocks waiting for their update',
  fluid_ticks: 'Water and lava waiting to flow',
  LiquidTicks: 'Water and lava waiting to flow',
  PostProcessing: 'Blocks the game fits to their neighbours on loading',
  ToBeTicked: 'Blocks to update on loading',
  LiquidsToBeTicked: 'Liquids to update on loading',
  structures: 'Structures',
  Structures: 'Structures',
  starts: 'Structures that start here',
  Starts: 'Structures that start here',
  References: 'Structures reaching into it',
  CarvingMasks: 'Where caves were carved',
  carving_mask: 'Where caves were carved',
  blending_data: 'Blending with land of older versions',
  below_zero_retrogen: 'Land added below 0 on upgrading',
  UpgradeData: 'Changes left from an upgrade',
  Lights: 'Light sources',
  Position: 'Chunk position',
  // Mobs, items and block data.
  id: 'Kind',
  Pos: 'Position',
  Motion: 'Speed',
  Rotation: 'Facing',
  Health: 'Health',
  CustomName: 'Name',
  UUID: 'Identity',
  Air: 'Air left',
  Fire: 'Burning for, in ticks',
  FallDistance: 'Falling for, in blocks',
  OnGround: 'On the ground',
  Invulnerable: 'Cannot be hurt',
  PersistenceRequired: 'Stays when players are far',
  NoAI: 'Stands still',
  NoGravity: 'Floats',
  Silent: 'Makes no sound',
  Glowing: 'Glows',
  Tags: 'Tags',
  Passengers: 'Riders',
  Age: 'Age',
  Item: 'Item',
  Items: 'Items',
  ArmorItems: 'Armour',
  HandItems: 'Held items',
  equipment: 'Equipment',
  Attributes: 'Attributes',
  attributes: 'Attributes',
  active_effects: 'Effects',
  ActiveEffects: 'Effects',
  VillagerData: 'Profession and level',
  Offers: 'Trades',
  Inventory: 'Inventory',
  Brain: 'What it remembers',
  leash: 'Lead',
  Leash: 'Lead',
  keepPacked: 'Kept as an item when broken',
  // Waiting updates.
  i: 'Block',
  t: 'In ticks',
  p: 'Order among those of the same tick',
  // Points of interest.
  Valid: 'Up to date',
  Records: 'Points',
  type: 'Kind',
  pos: 'Block',
  free_tickets: 'Places free',
  // Bedrock's.
  BlockEntities: 'Chests, signs and other block data',
  identifier: 'Kind',
  UniqueID: 'Identity',
  definitions: 'What its kind is made of',
  IsBaby: 'Is young',
  Variant: 'Look',
  MarkVariant: 'Second look',
  Color: 'Colour',
  Color2: 'Second colour',
  Armor: 'Armour',
  Mainhand: 'Held item',
  Offhand: 'Held in the other hand',
  ChestItems: 'Inventory',
  LinksTag: 'Riders',
  LeasherID: 'Who holds its lead',
  OwnerNew: 'Owner',
  Persistent: 'Stays when players are far',
  internalComponents: 'How the game files it',
  FrontText: 'Front of the sign',
  BackText: 'Back of the sign',
  IsWaxed: 'Waxed',
  Version: "The chunk's form",
  FinalizedState: 'How far the game made it',
  PendingTicks: 'Blocks waiting for their update',
  RandomTicks: 'Blocks waiting for a random update',
  Heights: 'Height above the highest block of each column',
  SubChunks: 'Sections as they are packed',
  Form: 'Form it is packed in',
  BitsPerBlock: 'Bits for each block, by layer',
  Kinds: 'Kinds of block, by layer',
  Bytes: 'Size in the database',
  BiomeState: 'Snow of each biome',
  HardcodedSpawners: 'Where structures spawn mobs',
  BorderBlocks: 'Border blocks',
  Checksums: 'Checksums',
  MetaDataHash: 'Which metadata it uses',
  GenerationSeed: 'Seed it was made with',
  BlendingData: 'Blending with land of older versions',
  AABBVolumes: 'Areas of its structures',
  ActorDigestVersion: 'Form of its list of mobs',
  LegacyTerrain: 'Its blocks, as before 1.0',
};

/** A tag's value as a number, such as 4 for 4b; null for others. */
const numberOf = (node: RawNode | null | undefined) => {
  const n = node?.value ? Number.parseInt(node.value, 10) : Number.NaN;
  return Number.isFinite(n) ? n : null;
};
const child = (node: RawNode | null, name: string) => node?.children.find((c) => c.name === name) ?? null;
/** A text tag's text without its quotes. */
const textOf = (node: RawNode | null) => node?.value?.replace(/^["']|["']$/g, '') ?? null;

/** The heights a section holds, such as "Blocks y 64 to 79". */
export const sectionWords = (y: number) => `Blocks y ${y * 16} to ${y * 16 + 15}`;

/**
 * What a tag of a chunk's part is, in plain words; null where the page
 * knows no better than its name. An item of a list is told by what it
 * holds: a section by its heights, a mob or block by its kind.
 */
export function describeChunkTag(part: ChunkPart, path: readonly string[], node: RawNode | null): string | null {
  const name = path[path.length - 1];
  if (name === undefined) return null;
  const parent = path[path.length - 2];
  if (part === 'poi' && path.length === 1 && name === 'Sections') return 'Points of interest by section';
  if (part === 'poi' && parent === 'Sections' && path.length === 2) {
    const y = Number.parseInt(name, 10);
    return Number.isFinite(y) ? sectionWords(y) : null;
  }
  if (/^\d+$/.test(name) && parent !== undefined) {
    if (parent === 'sections' || parent === 'Sections') {
      const y = numberOf(child(node, 'Y'));
      return y === null ? null : sectionWords(y);
    }
    if (parent === 'SubChunks') {
      const y = numberOf(child(node, 'Y'));
      return y === null ? null : sectionWords(y);
    }
    if (parent === 'Entities' || parent === 'Passengers') {
      const id = textOf(child(node, 'id') ?? child(node, 'identifier'));
      return id ? kindName(id) : null;
    }
    if (parent === 'block_entities' || parent === 'TileEntities' || parent === 'BlockEntities') {
      const id = textOf(child(node, 'id'));
      const at = ['x', 'y', 'z'].map((k) => numberOf(child(node, k)));
      return id ? `${kindName(id)}${at.every((n) => n !== null) ? ` at ${at.join(' ')}` : ''}` : null;
    }
    if (parent === 'Records') {
      const type = textOf(child(node, 'type'));
      return type ? kindName(type) : null;
    }
    if (parent === 'block_ticks' || parent === 'fluid_ticks' || parent === 'TileTicks' || parent === 'LiquidTicks') {
      const id = textOf(child(node, 'i'));
      return id ? kindName(id) : null;
    }
    return null;
  }
  // A block entity's or a waiting update's place.
  if ((name === 'x' || name === 'y' || name === 'z') && parent !== undefined && /^\d+$/.test(parent)) return `Block ${name.toUpperCase()}`;
  return NAMES[name] ?? null;
}

/** Why a known tag of a chunk is not changed as a tag. */
export const FIXED_WHY = 'The game would drop or misread the chunk with another value: where it is, its version and how its sections are laid out stay as they are.';
export const BEDROCK_FIXED_WHY = 'The game keeps it for itself, or it says where a thing is, which one it is and whom it names: a move, a copy and Inspect change those.';
export const PACKED_WHY = "Packed numbers: change the section's kinds under Blocks by section.";

/** A kind of block or biome replaced in a section, waiting. */
export interface Replacement {
  kind: 'block' | 'biome';
  section: number;
  /** As the section lists it: a full block state, or a biome id. */
  from: string;
  to: string;
  /** How many blocks or biome cells, when it was made. */
  count: number;
}

export const replacementKey = (r: Pick<Replacement, 'kind' | 'section' | 'from'>) => `${r.kind}:${r.section}:${r.from}`;

/** The replacements with `r` made: one per kind of a section, in the order first made; to itself, none. */
export function withReplacement(list: readonly Replacement[], r: Replacement): Replacement[] {
  const key = replacementKey(r);
  const at = list.findIndex((x) => replacementKey(x) === key);
  if (r.from === r.to) return list.filter((_, i) => i !== at);
  if (at < 0) return [...list, r];
  return list.map((x, i) => (i === at ? r : x));
}

/** One kind of a section as it will be, with the replacements waiting. */
export interface KindRow {
  id: string;
  count: number;
  /** The kind the section holds now that this row replaces, or null for one the section keeps. */
  replacing: Replacement | null;
  /** Kinds that become this one. */
  from: string[];
}

/**
 * A section's kinds as they will be, most first: each replacement in turn
 * moves the count of its kind to another, as the core does them. A
 * replacement whose kind is gone by then is `stale`.
 */
export function projectSection(section: ChunkSection, kind: 'block' | 'biome', list: readonly Replacement[]): { rows: KindRow[]; stale: Replacement[] } {
  const counts = new Map<string, number>();
  for (const k of kind === 'block' ? section.blocks : section.biomes) counts.set(k.id, k.count);
  const from = new Map<string, string[]>();
  const replacing = new Map<string, Replacement>();
  const stale: Replacement[] = [];
  for (const r of list) {
    if (r.kind !== kind || r.section !== section.y) continue;
    const n = counts.get(r.from);
    if (!n) {
      stale.push(r);
      continue;
    }
    counts.delete(r.from);
    counts.set(r.to, (counts.get(r.to) ?? 0) + n);
    from.set(r.to, [...(from.get(r.to) ?? []), r.from, ...(from.get(r.from) ?? [])]);
    from.delete(r.from);
    replacing.set(r.to, r);
  }
  const rows = [...counts].map(([id, count]) => ({ id, count, replacing: from.has(id) ? (replacing.get(id) ?? null) : null, from: from.get(id) ?? [] }));
  rows.sort((a, b) => b.count - a.count || a.id.localeCompare(b.id));
  return { rows, stale };
}

/** The changes waiting as the core takes them: the tags' first, then the replacements in order. */
export function chunkEdits(pending: Pending, replacements: readonly Replacement[]): ChunkEdit[] {
  const edits: ChunkEdit[] = [];
  for (const e of Object.values(pending)) {
    const part = e.file as ChunkPart;
    if (!PARTS.includes(part) || !e.path) continue;
    if (e.target === 'raw_set') edits.push({ kind: 'raw_set', part, path: e.path, value: e.value.value });
    else if (e.target === 'raw_remove') edits.push({ kind: 'raw_remove', part, path: e.path });
    else if (e.target === 'raw_add') edits.push({ kind: 'raw_add', part, path: e.path, ...(e.rawKey !== undefined ? { rawKey: e.rawKey } : {}), value: e.value.value });
  }
  for (const r of replacements) edits.push({ kind: r.kind, section: r.section, from: r.from, to: r.to });
  return edits;
}

/** A block state's id and its properties apart: minecraft:oak_stairs[facing=east] to its id and "facing=east". */
export function splitState(state: string): { id: string; properties: string } {
  const at = state.indexOf('[');
  return at < 0 ? { id: state, properties: '' } : { id: state.slice(0, at), properties: state.slice(at + 1, state.endsWith(']') ? -1 : undefined) };
}

/**
 * The state to replace `from` with when `id` is chosen: `from`'s properties
 * the new block also has, by `sample`, a state of the new block that names
 * its properties (the palette's), so stairs stay turned and logs lie.
 */
export function carriedState(from: string, id: string, sample: string | null): string {
  const keys = new Set(splitState(sample ?? '').properties.split(',').filter(Boolean).map((p) => p.split('=')[0]));
  const kept = splitState(from)
    .properties.split(',')
    .filter((p) => p && keys.has(p.split('=')[0]));
  return kept.length ? `${id}[${kept.join(',')}]` : id;
}

/** Each column's colour from above, for the map: its block's, lighter where higher than the one north-west. */
export function landPixels(blocks: readonly string[], cells: Uint16Array, heights: Int16Array, width: number, colour: (id: string) => readonly [number, number, number] | null): Uint8ClampedArray<ArrayBuffer> {
  const out = new Uint8ClampedArray(cells.length * 4);
  const colours = blocks.map((b) => colour(b));
  for (let i = 0; i < cells.length; i++) {
    const c = cells[i]!;
    if (c === 0xffff) continue;
    const rgb = colours[c] ?? [128, 128, 128];
    const x = i % width;
    const up = i >= width && x > 0 ? i - width - 1 : -1;
    const step = up >= 0 && cells[up] !== 0xffff ? Math.sign(heights[i]! - heights[up]!) : 0;
    const light = 1 + 0.14 * step;
    out[i * 4] = rgb[0] * light;
    out[i * 4 + 1] = rgb[1] * light;
    out[i * 4 + 2] = rgb[2] * light;
    out[i * 4 + 3] = 255;
  }
  return out;
}
