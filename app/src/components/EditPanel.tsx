import { useState } from 'react';

import { formatBytes, formatCount, formatDate, formatRelative } from '../lib/format';
import {
  boxChunks,
  boxOf,
  type Box,
  boxSize,
  boxVolume,
  blocksProblem,
  patternProblem,
  absentText,
  removedText,
  shares,
  type Corners,
  type MaskCheck,
  type Mode,
  type PatternRow,
  type Vec3,
} from '../lib/edit';
import { pastedSize, type MirrorChoice, type Quarters } from '../lib/paste';
import { BRUSH_ACTIONS, SELECTION_TERRAIN, SELECTION_TERRAIN_DETAIL, HEIGHT_MAX, RADIUS_MAX, RADIUS_MIN, type BrushAction, type BrushSettings, type HeightmapPicture } from '../lib/brush';
import { HOLE_RADIUS_MAX, measure as measured, PARTS_MAX, PASSES_MAX, selectionBounds, STACK_DIRECTIONS, STACK_MAX, type BoxForm, type Shape, type StackDirection } from '../lib/selection';
import {
  AMOUNT_MAX,
  AMOUNT_SIDES,
  LAYERS_MAX,
  THICKNESS_MAX,
  chunkCount,
  LINE_THICKNESS_MAX,
  movedBox,
  PART_THICKNESS_MAX,
  partVolume,
  SHAPE_MAX,
  SHAPE_NAMES,
  type AmountAction,
  type AmountSide,
  type BoxPart,
  type ShapeSettings,
} from '../lib/regions';
import { FORMULA_EXAMPLES, FORMULA_MAX, ORIGIN_WORDS, REVOLVE_MAX, type FormulaSettings } from '../lib/formula';
import type { BackupInfo, BrushShape, ClipboardFit, ClipboardInfo, EditSummary, FeatureKind, FluidChoice, GamePlaceKind, HoleChoice, PaletteEntry, PaletteTab, PlayerInfo, ShapeKind, TreeKind, WorldgenList } from '../shared/api';
import { petOwnerKey, playerLabel } from '../lib/worldData';
import type { Tool } from './WorldView';
import type { IconSheet } from '../view/icons';
import { cancellable, jobShare, progressText, runningLabel, type Job } from '../lib/jobs';
import { BlockIcon, BlockPalette } from './BlockPalette';
import { BiomePicker } from './BiomePicker';
import { biomeLabel } from '../lib/biomes';
import { Icon } from './Icon';
import { STEP_HINT, stepText } from '../lib/number';
import { Choice } from './Choice';
import { NumberField } from './NumberField';
import { ProgressBar } from './ProgressBar';
import { ScriptSection } from './ScriptSection';
import type { Scripts } from './useScripts';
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
  /** What a box selection holds of its box. */
  form: BoxForm;
  onForm(form: BoxForm): void;
  /** How many blocks an inscribed or convex selection holds; null while counted and past the size that is. */
  formBlocks: number | null;
  /** What the lasso's corners make: columns, or their convex hull. */
  lassoMakes: 'lasso' | 'convex';
  onLassoMakes(kind: 'lasso' | 'convex'): void;
  /** How many selections are kept beside the current one, and keeping it to make another. */
  kept: number;
  onAddSelection(): void;
  /** The box that holds every selection. */
  wholeBounds: Box | null;
  onClearSelection(): void;
  wandExact: boolean;
  onWandExact(exact: boolean): void;
  /** What the wand takes: the blocks joined to one, or the air of a hole. */
  wandTakes: 'joined' | 'hole';
  onWandTakes(takes: 'joined' | 'hole'): void;
  hole: HoleChoice;
  onHole(hole: HoleChoice): void;
  brush: BrushSettings;
  onBrush(brush: BrushSettings): void;
  /** The heightmap brush's picture; null until one is chosen. */
  heightmap: HeightmapPicture | null;
  onHeightmap(picture: HeightmapPicture | null): void;
  /** Something is copied: the clipboard brush can stamp it. */
  hasClipboard: boolean;
  /** Whether the copy holds biomes. */
  copyHasBiomes: boolean;
  /** The blocks smoothing takes as ground; empty for every block but air. */
  ground: string;
  onGround(ground: string): void;
  smoothPasses: number;
  onSmoothPasses(n: number): void;
  hollowThickness: number;
  onHollowThickness(n: number): void;
  /** What the open world's editor says of a mask's text. */
  maskCheck: MaskCheck;
  /** The global mask every edit is held to (WorldEdit's //gmask); empty for none. */
  globalMask: string;
  onGlobalMask(text: string): void;
  /** Why edits wait for the global mask, or null. */
  globalProblem: string | null;
  /** The Formula mode's expression and what it does. */
  formula: FormulaSettings;
  onFormula(f: FormulaSettings): void;
  /** How many blocks the formula's shape holds; null while counted, without one and past the size that is. */
  formulaBlocks: number | null;
  /** The expression a biome is held to; empty for none. */
  biomeFormula: Pick<FormulaSettings, 'text' | 'origin'>;
  onBiomeFormula(f: Pick<FormulaSettings, 'text' | 'origin'>): void;
  /** The Script mode: the scripts, the one chosen and what is chosen for it. */
  scripts: Scripts;
  /** Revolve: how many stand around the axis, the selection the first, and the axis, x and z. */
  revolveCount: number;
  onRevolveCount(n: number): void;
  revolveAxis: [number, number] | null;
  /** Asks for a click in the view, and puts the axis there. */
  onPickAxis(): void;
  onRevolveAxis(axis: [number, number]): void;
  /** The camera's block. */
  here: Vec3 | null;
  /** Fluids: draining them to air or settling flowing ones into sources, and which. */
  fluidAction: 'drain' | 'settle';
  onFluidAction(action: 'drain' | 'settle'): void;
  fluids: FluidChoice;
  onFluids(fluids: FluidChoice): void;
  /** Delete chunks: those the selection reaches, or every chunk of the dimension outside it (pruning). */
  deleteOutside: boolean;
  onDeleteOutside(outside: boolean): void;
  /** Pruning: chunks players spent at least this many minutes in are kept too; 0 for none. */
  pruneMinutes: number;
  onPruneMinutes(minutes: number): void;
  /** A Bedrock world: it keeps no time players spent in a chunk. */
  bedrock: boolean;
  /** Restore: the world's backups, newest first; null while they are read. */
  backups: BackupInfo[] | null;
  /** The backup chosen to restore from. */
  restoreBackup: string | null;
  onRestoreBackup(id: string): void;
  /** What the last preview or apply of a restore said about it. */
  restoreNotes: string[];
  /** Restore: from one of the world's backups, or from the seed, as the world's version generates the land. */
  restoreFrom: 'backup' | 'seed';
  onRestoreFrom(from: 'backup' | 'seed'): void;
  /** The world's game version, whose server generates land from the seed; null when unknown. */
  gameVersion: string | null;
  /** The versions whose server can make this world's land, its own first; more than one for a world from before 1.13. */
  seedVersions: readonly string[];
  seedVersion: string | null;
  onSeedVersion(version: string): void;
  /** When the user agreed to the Minecraft EULA; null before, undefined while it is read. */
  eulaAccepted: string | null | undefined;
  onAcceptEula(): void;
  onOpenEula(): void;
  /** Game feature: what kind of thing the game's `place` command puts in, and its id. */
  placeKind: GamePlaceKind;
  onPlaceKind(kind: GamePlaceKind): void;
  placeId: string;
  onPlaceId(id: string): void;
  /** The version's features, structures and templates; null while read or where there are none. */
  worldgen: WorldgenList | null;
  /** Where it is placed: the selection's bottom middle, a template's lowest north-west corner; null without a selection. */
  placeAt: [number, number, number] | null;
  /** Terrain: the brush's terrain action the selection is given. */
  terrainAction: BrushAction;
  onTerrainAction(action: BrushAction): void;
  /** What hollowing fills the inside with; empty for air. */
  hollowInside: string;
  onHollowInside(text: string): void;
  stackCount: number;
  onStackCount(n: number): void;
  stackDirection: StackDirection;
  onStackDirection(d: StackDirection): void;
  stackAir: boolean;
  onStackAir(include: boolean): void;
  /** The ruler's two ends; the second is absent until clicked. */
  measure: Corners | null;
  onMeasure(m: Corners | null): void;
  /** The part of a box selection a fill or replace changes, and how thick its walls or faces are. */
  part: BoxPart;
  onPart(part: BoxPart): void;
  partThickness: number;
  onPartThickness(n: number): void;
  /** Grows, shrinks or shifts the box selection by an amount. */
  onBoxBy(action: AmountAction, side: AmountSide, n: number): void;
  /** Stretches the box selection from the world's lowest height to its highest. */
  onFullHeight(): void;
  /** The whole chunks the box reaches, top to bottom (`//chunk`). */
  onWholeChunks(): void;
  /** The box shrunk to the blocks named, or with none to every block but air (`//trim`). */
  onTrim(blocks: string): void;
  overlayLayers: number;
  onOverlayLayers(n: number): void;
  /** The surface blocks an overlay covers; empty for any. */
  overlayOn: string;
  onOverlayOn(on: string): void;
  moveBy: Vec3;
  onMoveBy(by: Vec3): void;
  moveAir: boolean;
  onMoveAir(include: boolean): void;
  /** What a move leaves behind; empty for air. */
  moveLeave: string;
  onMoveLeave(leave: string): void;
  moveFollow: boolean;
  onMoveFollow(follow: boolean): void;
  shapeSettings: ShapeSettings;
  onShapeSettings(s: ShapeSettings): void;
  /** The block the shape is placed at, once clicked. */
  shapeAt: Vec3 | null;
  onShapeAt(at: Vec3 | null): void;
  /** How many blocks the shape or line placed now holds, when known. */
  placedBlocks: number | null;
  linePoints: Vec3[];
  onLinePoints(points: Vec3[]): void;
  lineThickness: number;
  onLineThickness(n: number): void;
  /** A smooth curve through the points rather than straight segments (WorldEdit's //curve). */
  lineCurved: boolean;
  onLineCurved(curved: boolean): void;
  /** A thick line's outside only (WorldEdit's -h). */
  lineHollow: boolean;
  onLineHollow(hollow: boolean): void;
  /** The biome a biome edit or stroke sets, and the biomes it only replaces (empty for any). */
  biome: string;
  onBiome(biome: string): void;
  biomeOnly: string;
  onBiomeOnly(only: string): void;
  /** The biomes of the world's version. */
  biomes: readonly string[];
  /** What one biome cell covers in this world, in a sentence, and its unit in counts. */
  biomeCellWords: string;
  biomeUnit: 'block' | 'cell' | 'column';
  /** For a world from before 1.13: its Minecraft, such as 1.8, which has fewer blocks and things. */
  era: string | undefined;
  /** Why the biome cannot be set, or null; for a biome stroke, which has no Preview. */
  biomeProblem: string | null;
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
  /** The world's players, whom tamed animals pasted from the other edition can be given to. */
  players: PlayerInfo[];
  /** The one chosen (petOwnerKey), or null for nobody. */
  petOwner: string | null;
  onPetOwner(player: string | null): void;
  /** The kinds of tree the world's version has. */
  treeKinds: TreeKind[];
  /** The natural features of the world's version; empty until read. */
  featureKinds: FeatureKind[];
  /** The open world's game version, such as `1.21.11`, when its files name it. */
  worldVersion: string | null;
  /** The pasted box's lowest corner. */
  pasteAt: Vec3 | null;
  /** Puts the paste where the view looks. */
  onBringPaste(): void;
  onPasteAt(at: Vec3): void;
  quarters: Quarters;
  onTurn(by: 1 | -1): void;
  mirror: MirrorChoice;
  onMirror(mirror: MirrorChoice): void;
  includeAir: boolean;
  onIncludeAir(include: boolean): void;
  /** Whether a paste, stack or move sets the copy's biomes too. */
  withBiomes: boolean;
  onWithBiomes(include: boolean): void;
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
export function editProblem(
  mode: Mode,
  selected: boolean,
  rows: PatternRow[],
  mask: string,
  ground: string,
  on: string,
  leave: string,
  fluids: FluidChoice | undefined,
  check: MaskCheck,
): string | null {
  if (!selected) return 'Select blocks first: a box, a lasso or the magic wand.';
  if (mode === 'smooth') return check(ground);
  if (mode === 'stack' || mode === 'revolve' || mode === 'formula' || mode === 'script' || mode === 'biome' || mode === 'naturalize' || mode === 'delete' || mode === 'restore' || mode === 'place' || mode === 'terrain') return null;
  if (mode === 'fluids') return fluids && !fluids.water && !fluids.lava ? 'Choose water, lava or both.' : null;
  // A move's "Leave behind" and hollowing's "Fill the inside with" are blocks, empty for air.
  if (mode === 'move' || mode === 'hollow') return leave.trim() ? blocksProblem(leave) : null;
  if (mode === 'overlay') return check(on) ?? patternProblem(rows);
  const masked = mode === 'replace' ? (mask.trim() ? check(mask) : 'Name the blocks to replace, such as stone or ##logs.') : null;
  return masked ?? patternProblem(rows);
}

const MODE_TITLE: Record<Mode, [string, string]> = {
  fill: ['Fill', 'Shift F'],
  replace: ['Replace', 'R'],
  smooth: ['Smooth', 'G'],
  overlay: ['Overlay', 'T'],
  hollow: ['Hollow', 'Shift H'],
  naturalize: ['Naturalize', 'Shift N'],
  fluids: ['Fluids', 'Shift L'],
  delete: ['Delete chunks', 'Shift Del'],
  restore: ['Restore', 'Shift R'],
  place: ['Game feature', 'Shift P'],
  terrain: ['Terrain', 'Shift G'],
  biome: ['Biome', 'Y'],
  formula: ['Formula', 'Shift T'],
  script: ['Script', 'Shift Y'],
  stack: ['Stack', 'K'],
  revolve: ['Revolve', 'Shift K'],
  move: ['Move', 'V'],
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
const SIDE_LABEL: Record<AmountSide, string> = {
  all: 'Every side',
  around: 'The four around',
  up: 'Up',
  down: 'Down',
  north: 'North',
  south: 'South',
  west: 'West',
  east: 'East',
};
const SHAPE_KINDS: readonly (readonly [ShapeKind, string, string])[] = (['ellipsoid', 'cylinder', 'cone', 'pyramid'] as const).map(
  (k) => [k, SHAPE_NAMES[k], { ellipsoid: 'A sphere, or an ellipsoid with three radii', cylinder: 'Standing on the block, or hanging down from it', cone: 'Narrowing to a tip', pyramid: 'Narrowing a block a level' }[k]] as const,
);
const SHAPES: [BrushShape, string][] = [
  ['sphere', 'Sphere'],
  ['cylinder', 'Cylinder'],
  ['cube', 'Cube'],
];

/** The inspector: what the tool in hand or the operation on the selection does, with its preview. */
/** What pasting a clipboard made in another game version or edition does: translated, converted, left out, carried over as written. */
function FitNotes({ fit, worldVersion, players, petOwner, onPetOwner }: { fit: ClipboardFit; worldVersion: string | null; players: PlayerInfo[]; petOwner: string | null; onPetOwner(player: string | null): void }) {
  const owners = players.flatMap((p) => {
    const key = petOwnerKey(p, fit.toEdition);
    return key ? [{ key, label: playerLabel(p) }] : [];
  });
  const shown = fit.unknown.slice(0, 6);
  const more = fit.unknown.length - shown.length;
  const edition = (e: ClipboardFit['fromEdition']) => (e === 'bedrock' ? 'Bedrock' : 'Java');
  const otherEdition = fit.fromEdition !== fit.toEdition;
  const made = otherEdition
    ? `a ${edition(fit.fromEdition)} world`
    : fit.legacy
      ? 'a version before 1.13 (an MCEdit schematic, brought into 1.13\'s form as the game brings old worlds)'
      : fit.fromName
      ? `Minecraft ${fit.fromName}`
      : `another game version (data version ${fit.fromVersion})`;
  const here = otherEdition ? `this world is ${edition(fit.toEdition)}${worldVersion ? ` ${worldVersion}` : ''}` : worldVersion ? `this world is ${worldVersion}` : `this world is data version ${fit.toVersion}`;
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
      {fit.dataChanged > 0 && (
        <p className="edit-hint edit-fit">
          {formatCount(fit.dataChanged)} with data (chests and their items, signs, entities) {fit.dataChanged === 1 ? 'takes' : 'take'} this version's form.
        </p>
      )}
      {fit.converted > 0 && (
        <p className="edit-hint edit-fit">
          {formatCount(fit.converted)} {fit.converted === 1 ? 'entity becomes' : 'entities become'} {edition(fit.toEdition)}'s: its type, where it stands and faces, its name, tags and health, its look and age (a coat, wool, markings, a young one), its saddle, chest and what it carries, a villager's profession, level and trades, what it wears and holds, an item's stack, and riders on their mounts.
        </p>
      )}
      {fit.convertedBlocks > 0 && (
        <p className="edit-hint edit-fit">
          {formatCount(fit.convertedBlocks)} {fit.convertedBlocks === 1 ? 'block keeps' : 'blocks keep'} what {fit.convertedBlocks === 1 ? 'it holds' : 'they hold'} in {edition(fit.toEdition)}'s form: chests and other containers with their items, signs, banners, lecterns, jukeboxes, campfires, pots, spawners, beacons and names.
        </p>
      )}
      {fit.tamed > 0 && (
        <div className="edit-fit-owner">
          <label className="edit-meta" htmlFor="edit-pet-owner">
            {formatCount(fit.tamed)} tamed {fit.tamed === 1 ? 'animal belongs' : 'animals belong'} to
          </label>
          <select
            id="edit-pet-owner"
            className="select edit-wide"
            value={petOwner ?? ''}
            title="The worlds do not say which player of one edition is which of the other"
            onChange={(e) => onPetOwner(e.target.value || null)}
          >
            {owners.map((o) => (
              <option key={o.key} value={o.key}>
                {o.label}
              </option>
            ))}
            <option value="">Nobody: wolves, cats and parrots stay wild</option>
          </select>
        </div>
      )}
      {fit.dataLost.length > 0 && (
        <p className="edit-hint edit-fit">
          {otherEdition ? `${edition(fit.toEdition)} cannot hold, or Cubit does not convert yet, so the paste leaves out` : 'This version cannot hold, so the paste leaves out'}: {fit.dataLost.map((l) => `${formatCount(l.count)} x ${l.what}`).join(', ')}.
        </p>
      )}
    </>
  );
}

export function EditPanel(props: Props) {
  const { tool, mode, corners, shape, rows, mask, busy, job, preview, error, note, activeRow, brush } = props;
  const painting = tool === 'pencil' || tool === 'brush';
  const placing = tool === 'shape' || tool === 'line';
  const pencil = tool === 'pencil';
  const ruler = tool === 'ruler';
  const smoothing = tool === 'brush' && brush.action === 'smooth';
  const biomeStroke = tool === 'brush' && brush.action === 'biome';
  const box = corners ? boxOf(corners) : null;
  const bounds = props.wholeBounds;
  const ownBounds = selectionBounds(corners, shape);
  const clip = props.clipboard;
  const share = shares(rows);
  // A stroke has no Preview: what would stop it is said before it is drawn.
  const problem = painting
    ? biomeStroke
      ? props.biomeProblem
      : (props.globalProblem ?? (smoothing ? props.maskCheck(props.ground) : (props.maskCheck(mask) ?? patternProblem(rows))))
    : props.problem;
  /** Moves the axis to a whole or half block; the other coordinate starts at the selection's corner. */
  const setAxis = (i: number, v: number) => {
    const now = props.revolveAxis ?? [bounds?.min[0] ?? 0, bounds?.min[2] ?? 0];
    const half = Math.round(v * 2) / 2;
    props.onRevolveAxis(i === 0 ? [half, now[1]!] : [now[0]!, half]);
  };
  const setCorner = (which: 'min' | 'max', axis: number, v: number) => {
    if (!box) return;
    const next: [Vec3, Vec3] = [[...box.min], [...box.max]];
    next[which === 'min' ? 0 : 1][axis] = v;
    props.onCorners({ a: next[0], b: next[1] });
  };
  const setRow = (i: number, row: Partial<PatternRow>) => props.onRows(rows.map((r, j) => (j === i ? { ...r, ...row } : r)));
  const setBrush = (b: Partial<BrushSettings>) => props.onBrush({ ...brush, ...b });
  const [title, keys] = painting
    ? pencil
      ? ['Pencil', 'P']
      : ['Brush', 'U']
    : ruler
      ? ['Ruler', 'Shift I']
      : tool === 'shape'
        ? ['Shape', 'H']
        : tool === 'line'
          ? ['Line', 'N']
          : MODE_TITLE[mode];
  const [amount, setAmount] = useState(1);
  const [trimTo, setTrimTo] = useState('');
  const trimProblem = props.maskCheck(trimTo);
  const [side, setSide] = useState<AmountSide>('up');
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
            <input className="edit-weight mono" aria-label={`Weight of block ${i + 1}`} value={r.weight} inputMode="numeric" title={`${STEP_HINT}.`} onChange={(e) => setRow(i, { weight: e.target.value })} onKeyDown={(e) => {
              const next = stepText(r.weight, e, { min: 0 });
              if (next === null) return;
              e.preventDefault();
              setRow(i, { weight: next });
            }} />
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
        <h3 id="edit-selection">{shape?.kind === 'lasso' ? 'Lasso' : shape?.kind === 'convex' ? 'Convex hull' : shape?.kind === 'wand' ? 'Magic wand' : 'Selection'}</h3>
        {(corners || shape || props.kept > 0) && (
          <span className="edit-head-links">
            {(corners?.b || shape) && (
              <button
                className="link-button edit-link"
                disabled={shape?.kind === 'wand' || props.kept >= PARTS_MAX - 1}
                title={shape?.kind === 'wand' ? 'A magic wand selection can be the last one added, not one that is kept' : 'Keep this selection and make another: an operation then works on all of them'}
                onClick={props.onAddSelection}
              >
                Add another
              </button>
            )}
            <button className="link-button edit-link" onClick={props.onClearSelection}>
              Clear
            </button>
          </span>
        )}
      </div>
      {props.kept > 0 && bounds && (
        <p className="edit-meta edit-kept">
          {corners || shape ? `This one and ${props.kept} kept` : `${props.kept} kept; select another, or work on ${props.kept === 1 ? 'it' : 'them'}`}, within {boxSize(bounds).join(' x ')}
        </p>
      )}
      {tool === 'lasso' && (
        <Choice
          label="What the corners make"
          className="edit-wide"
          value={props.lassoMakes}
          onChange={props.onLassoMakes}
          options={[
            ['lasso', 'Columns', 'The columns inside the corners, from the lowest block clicked to the highest'],
            ['convex', 'Convex hull', 'The smallest solid without hollows that holds every corner clicked'],
          ]}
        />
      )}
      {shape?.kind === 'convex' && ownBounds ? (
        <p className="edit-meta">
          {shape.points.length} {shape.points.length === 1 ? 'corner' : 'corners'}
          {props.formBlocks !== null && `, ${formatCount(props.formBlocks)} ${props.formBlocks === 1 ? 'block' : 'blocks'}`}, within {boxSize(ownBounds).join(' x ')}
          {shape.points.length < 4 && <span className="edit-note"> - click more corners</span>}
        </p>
      ) : shape?.kind === 'lasso' && ownBounds ? (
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
            {shape.points.length} {shape.points.length === 1 ? 'corner' : 'corners'}, within {boxSize(ownBounds).join(' x ')}
            {shape.points.length < 3 && <span className="edit-note"> - click more corners</span>}
          </p>
        </>
      ) : shape?.kind === 'wand' && shape.hole ? (
        <p className="edit-meta">
          {formatCount(shape.blocks)} {shape.blocks === 1 ? 'block' : 'blocks'} of air from {shape.start.join(' ')} down, within {boxSize(shape.bounds).join(' x ')}
          {!shape.complete && <span className="edit-warning">. The hole goes on past the radius.</span>}
        </p>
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
              <NumberField key={`min${i}`} label={`From ${'XYZ'[i]}`} value={box.min[i]!} onPoint={(p) => props.onCorners({ a: p, b: [...box.max] })} onCommit={(v) => setCorner('min', i, v)} />
            ))}
            <span className="edit-coord-label">To</span>
            {[0, 1, 2].map((i) => (
              <NumberField key={`max${i}`} label={`To ${'XYZ'[i]}`} value={box.max[i]!} onPoint={(p) => props.onCorners({ a: [...box.min], b: p })} onCommit={(v) => setCorner('max', i, v)} />
            ))}
          </div>
          <p className="edit-meta">
            {boxSize(box).join(' x ')}
            {props.form === 'box' || !corners?.b ? ` = ${formatCount(boxVolume(box))} blocks` : props.formBlocks !== null ? `, its ${props.form} ${formatCount(props.formBlocks)} blocks` : `, its ${props.form}`}, {formatCount(boxChunks(box))} {boxChunks(box) === 1 ? 'chunk' : 'chunks'}
            {!corners?.b && <span className="edit-note"> - click a block for the second corner</span>}
          </p>
          {corners?.b && (
            <Choice
              label="What of the box is selected"
              className="edit-wide edit-form"
              value={props.form}
              onChange={props.onForm}
              options={[
                ['box', 'Box', 'Every block of the box'],
                ['ellipsoid', 'Ellipsoid', 'The ellipsoid that touches the sides of the box; a sphere in a cube'],
                ['cylinder', 'Cylinder', 'The upright cylinder that touches the walls of the box, as high as it'],
              ]}
            />
          )}
          {corners?.b && (
            <div className="edit-amount" role="group" aria-label="Change the box by an amount">
              <NumberField label="Amount" value={amount} min={1} max={AMOUNT_MAX} onCommit={setAmount} />
              <select className="select" aria-label="Sides" value={side} onChange={(e) => setSide(e.target.value as AmountSide)}>
                {AMOUNT_SIDES.map((s) => (
                  <option key={s} value={s}>
                    {SIDE_LABEL[s]}
                  </option>
                ))}
              </select>
              <button className="button" title={`Grow the box ${amount} on that side`} onClick={() => props.onBoxBy('expand', side, amount)}>
                Expand
              </button>
              <button className="button" title={`Shrink the box ${amount} on that side`} onClick={() => props.onBoxBy('contract', side, amount)}>
                Contract
              </button>
              <button className="button" title={`Move the box ${amount} that way, not its blocks`} onClick={() => props.onBoxBy('shift', side, amount)}>
                Shift
              </button>
              <span className="edit-links">
                <button className="link-button edit-link" disabled={busy} title="From the lowest height of the world to its highest" onClick={props.onFullHeight}>
                  Full height
                </button>
                <button className="link-button edit-link" disabled={busy} title="The whole chunks the box reaches, from the lowest height of the world to its highest" onClick={props.onWholeChunks}>
                  Whole chunks
                </button>
              </span>
            </div>
          )}
          {corners?.b && (
            <div className="edit-trim" role="group" aria-label="Trim the box">
              <input
                className="mono"
                aria-label="Blocks to keep"
                placeholder="all but air"
                title="Shrinks the box to the blocks named, such as stone, oak_log; with none, to every block but air"
                spellCheck={false}
                value={trimTo}
                onChange={(e) => setTrimTo(e.target.value)}
                onKeyDown={(e) => e.key === 'Enter' && !busy && !trimProblem && props.onTrim(trimTo)}
              />
              <button className="button" disabled={busy || trimProblem !== null} title={trimProblem ?? 'Shrink the box to the smallest that holds these blocks'} onClick={() => props.onTrim(trimTo)}>
                Trim
              </button>
            </div>
          )}
        </>
      ) : (
        <p className="edit-hint">{selectionHint()}</p>
      )}
      {tool === 'wand' && (
        <Choice
          label="What the wand takes"
          className="edit-wide edit-form"
          value={props.wandTakes}
          onChange={props.onWandTakes}
          options={[
            ['joined', 'Joined blocks', 'Every block joined to the one clicked that is the same'],
            ['hole', 'Hole', "The air of a hole, from the face clicked down: what WorldEdit's //fill and //fillr fill"],
          ]}
        />
      )}
      {tool === 'wand' && props.wandTakes === 'hole' && (
        <>
          <div className="edit-field-row" title="How far from where it is clicked the hole may reach">
            <span>Radius</span>
            <NumberField label="Hole radius" value={props.hole.radius} min={0} max={HOLE_RADIUS_MAX} onCommit={(radius) => props.onHole({ ...props.hole, radius })} />
          </div>
          <div className="edit-field-row" title="How many levels down, the one clicked the first">
            <span>Depth</span>
            <NumberField label="Hole depth" value={props.hole.depth} min={1} max={4096} onCommit={(depth) => props.onHole({ ...props.hole, depth })} />
          </div>
          <label className="checkbox edit-option">
            <input type="checkbox" checked={props.hole.around} onChange={(e) => props.onHole({ ...props.hole, around: e.target.checked })} />
            Under overhangs too, not only straight down
          </label>
        </>
      )}
      {tool === 'wand' && props.wandTakes === 'joined' && (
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
        {props.clipboardFit && <FitNotes fit={props.clipboardFit} worldVersion={props.worldVersion} players={props.players} petOwner={props.petOwner} onPetOwner={props.onPetOwner} />}
      </section>
      <section className="edit-section" aria-labelledby="edit-paste-at">
        <div className="edit-section-head">
          <h3 id="edit-paste-at">Paste at</h3>
          <button className="link-button edit-link" title="Puts the paste where the view looks" onClick={props.onBringPaste}>
            Bring here
          </button>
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
                <NumberField key={i} label={`Paste ${'XYZ'[i]}`} value={props.pasteAt![i]!} onPoint={props.onPasteAt} onCommit={(v) => props.onPasteAt(props.pasteAt!.map((c, j) => (j === i ? v : c)) as Vec3)} />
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
        {clip.biomes && (
          <label className="checkbox">
            <input type="checkbox" checked={props.withBiomes} onChange={(e) => props.onWithBiomes(e.target.checked)} />
            Paste the biomes too
          </label>
        )}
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
      <label className="checkbox">
        <input type="checkbox" checked={props.withBiomes} onChange={(e) => props.onWithBiomes(e.target.checked)} />
        Stack the biomes too
      </label>
      {bounds && (
        <p className="edit-meta">
          {props.stackCount} x {boxSize(bounds).join(' x ')}, the amber box
        </p>
      )}
    </section>
  );

  const f = props.formula;
  const originChoice = (value: FormulaSettings['origin'], onChange: (o: FormulaSettings['origin']) => void) => (
    <>
      <Choice
        label="What x, y and z are"
        className="edit-wide edit-form"
        value={value}
        onChange={onChange}
        options={[
          ['scaled', 'Scaled', 'From -1 on one side of the selection to 1 on the other'],
          ['center', 'Center', 'Blocks from the middle of the selection'],
          ['world', 'World', "The world's own coordinates"],
        ]}
      />
      <p className="edit-meta">{ORIGIN_WORDS[value]}</p>
    </>
  );
  const formulaSection = (
    <>
      <section className="edit-section" aria-labelledby="edit-formula">
        <div className="edit-section-head">
          <h3 id="edit-formula">Expression</h3>
        </div>
        <Choice
          label="What the expression does"
          className="edit-wide"
          value={f.action}
          onChange={(action) => props.onFormula({ ...f, action })}
          options={[
            ['generate', 'Generate', "Sets the blocks for which it is above 0: WorldEdit's //generate"],
            ['deform', 'Deform', "Takes each block from where it leaves x, y and z: WorldEdit's //deform"],
          ]}
        />
        <textarea
          className="edit-formula mono"
          aria-labelledby="edit-formula"
          value={f.text}
          rows={4}
          maxLength={FORMULA_MAX}
          spellCheck={false}
          placeholder={f.action === 'generate' ? 'x^2 + y^2 + z^2 < 1' : 'y -= 0.2 * sin(x * 5)'}
          onChange={(e) => props.onFormula({ ...f, text: e.target.value })}
        />
        <select
          className="select edit-formula-example"
          aria-label="Examples"
          value=""
          onChange={(e) => {
            const example = FORMULA_EXAMPLES.find((x) => x.name === e.target.value);
            if (example) props.onFormula({ ...f, text: example.text, origin: example.origin });
          }}
        >
          <option value="" disabled>
            Examples
          </option>
          {FORMULA_EXAMPLES.filter((x) => x.action === f.action).map((x) => (
            <option key={x.name} value={x.name}>
              {x.name}
            </option>
          ))}
        </select>
        {originChoice(f.origin, (origin) => props.onFormula({ ...f, origin }))}
        {f.action === 'generate' ? (
          <label className="checkbox edit-option">
            <input type="checkbox" checked={f.hollow} onChange={(e) => props.onFormula({ ...f, hollow: e.target.checked })} />
            Hollow: only its outermost blocks
          </label>
        ) : (
          <>
            <label className="checkbox edit-option">
              <input type="checkbox" checked={f.fromCopy === true} onChange={(e) => props.onFormula({ ...f, fromCopy: e.target.checked })} />
              Take the blocks from the copy
            </label>
            <p className="edit-meta">{f.fromCopy ? 'The same coordinates laid over the copy; beyond it is air. ' : ''}Blocks bring their data, such as a chest's items. Entities stay.</p>
          </>
        )}
        {f.action === 'generate' && props.formulaBlocks !== null && (
          <p className="edit-meta">
            {formatCount(props.formulaBlocks)} {props.formulaBlocks === 1 ? 'block' : 'blocks'}, outlined in amber
          </p>
        )}
      </section>
    </>
  );

  const axis = props.revolveAxis;
  const revolveSection = (
    <section className="edit-section" aria-labelledby="edit-revolve">
      <div className="edit-section-head">
        <h3 id="edit-revolve">Around an axis</h3>
        <span className="edit-head-links">
          <button
            className="link-button edit-link"
            disabled={!props.here}
            title="Puts the axis through the camera's block"
            onClick={() => props.here && props.onRevolveAxis([props.here[0], props.here[2]])}
          >
            At the camera
          </button>
          <button className="link-button edit-link" title="Puts the axis through a block clicked in the view" onClick={props.onPickAxis}>
            Pick in the view
          </button>
        </span>
      </div>
      <div className="edit-field-row" title="How many stand around the axis, the selection the first">
        <span>Copies</span>
        <NumberField label="Copies around the axis" value={props.revolveCount} min={2} max={REVOLVE_MAX} onCommit={props.onRevolveCount} />
      </div>
      {(['X', 'Z'] as const).map((name, i) => (
        <div key={name} className="edit-field-row" title="A whole number is the middle of that block, a half the border to the next">
          <span>Axis {name}</span>
          <NumberField label={`Axis ${name}`} value={axis?.[i] ?? (bounds ? bounds.min[i * 2]! : 0)} decimals={1} fine={0.5} onCommit={(v) => setAxis(i, v)} />
        </div>
      ))}
      <p className="edit-meta">
        {axis ? 'Each copy is outlined in amber. Their air leaves what is there; entities are not copied.' : 'Say where the axis stands, or take the camera\'s place.'}
        {axis && props.revolveCount % 4 !== 0 && props.revolveCount !== 2 && ' Blocks such as stairs turn to the nearest quarter.'}
      </p>
    </section>
  );

  const partSection = box && corners?.b && !shape && props.form === 'box' && props.kept === 0 && (
    <section className="edit-section" aria-labelledby="edit-part">
      <div className="edit-section-head">
        <h3 id="edit-part">Part of the box</h3>
      </div>
      <Choice
        label="Part of the box"
        className="edit-wide"
        value={props.part}
        onChange={props.onPart}
        options={[
          ['all', 'Whole box', 'Every block of the box'],
          ['walls', 'Walls', 'The four sides, without floor or ceiling'],
          ['faces', 'Faces', 'All six sides: the walls, the floor and the ceiling'],
        ]}
      />
      {props.part !== 'all' && (
        <div className="edit-field-row">
          <span>Thickness</span>
          <NumberField label="Thickness" value={props.partThickness} min={1} max={PART_THICKNESS_MAX} onCommit={props.onPartThickness} />
        </div>
      )}
      {props.part !== 'all' && <p className="edit-meta">{formatCount(partVolume(box, props.part, props.partThickness))} blocks of the box</p>}
    </section>
  );

  const overlaySection = (
    <>
      {blocksField('edit-on', 'Lay on', props.overlayOn, props.onOverlayOn, 'any block but air')}
      <section className="edit-section" aria-labelledby="edit-layers">
        <div className="edit-section-head">
          <h3 id="edit-layers">Layers</h3>
        </div>
        <div className="edit-field-row" title="On top of each column's highest block in the selection; the layers may rise above it.">
          <span>Layers</span>
          <NumberField label="Layers" value={props.overlayLayers} min={1} max={LAYERS_MAX} onCommit={props.onOverlayLayers} />
        </div>
      </section>
    </>
  );

  const hollowSection = (
    <>
      <section className="edit-section" aria-labelledby="edit-shell">
        <div className="edit-section-head">
          <h3 id="edit-shell">Shell</h3>
        </div>
        <div className="edit-field-row" title="What stops movement stays this many blocks thick towards the outside: everything beyond the selection, and what is reached from there through air, water and plants.">
          <span>Thickness</span>
          <NumberField label="Shell thickness" value={props.hollowThickness} min={1} max={THICKNESS_MAX} onCommit={props.onHollowThickness} />
        </div>
      </section>
      {blocksField('edit-inside', 'Fill the inside with', props.hollowInside, props.onHollowInside, 'air')}
    </>
  );

  const naturalizeSection = (
    <section className="edit-section" aria-labelledby="edit-naturalize">
      <div className="edit-section-head">
        <h3 id="edit-naturalize">Ground</h3>
      </div>
      <p className="edit-meta">Below the highest grass, dirt or stone of each column: grass, then three of dirt, then stone. Other blocks stay.</p>
    </section>
  );

  const fl = props.fluids;
  const setFluids = (next: Partial<FluidChoice>) => props.onFluids({ ...fl, ...next });
  const fluidsSection = (
    <section className="edit-section" aria-labelledby="edit-fluids">
      <div className="edit-section-head">
        <h3 id="edit-fluids">Fluids</h3>
      </div>
      <Choice
        label="What happens to the fluids"
        className="edit-wide"
        value={props.fluidAction}
        onChange={(v) => props.onFluidAction(v)}
        options={[
          ['drain', 'Drain', 'The fluids become air: WorldEdit\'s //drain'],
          ['settle', 'Settle', 'Flowing fluids become sources and stay as they are: WorldEdit\'s //fixwater and //fixlava'],
        ]}
      />
      <label className="checkbox edit-option">
        <input type="checkbox" checked={fl.water} onChange={(e) => setFluids({ water: e.target.checked })} />
        Water
      </label>
      <label className="checkbox">
        <input type="checkbox" checked={fl.lava} onChange={(e) => setFluids({ lava: e.target.checked })} />
        Lava
      </label>
      {props.fluidAction === 'drain' && (
        <label className="checkbox" title="Slabs, stairs, fences and the like that hold water keep their shape and lose the water.">
          <input type="checkbox" checked={fl.waterlogged} disabled={!fl.water} onChange={(e) => setFluids({ waterlogged: e.target.checked })} />
          Dry waterlogged blocks
        </label>
      )}
      <p className="edit-meta">
        {props.fluidAction === 'drain'
          ? 'Sources and flowing fluid become air; with water go the bubble columns, kelp and seagrass it holds.'
          : 'Every flowing block becomes a source, so the fluid keeps the shape it has when the game loads it.'}
      </p>
    </section>
  );

  const eulaBlock = (
    <>
      {props.eulaAccepted === null && (
        <>
          <p className="edit-meta">Running Minecraft's server asks for your agreement to the Minecraft End User License Agreement.</p>
          <div className="edit-field-row">
            <button className="button" onClick={props.onOpenEula} title="Opens the Minecraft EULA in your browser">
              Read the EULA
            </button>
            <button className="button primary" onClick={props.onAcceptEula} title="Records that you agree to the Minecraft EULA; asked once">
              I agree to the EULA
            </button>
          </div>
        </>
      )}
      {props.eulaAccepted && <p className="edit-meta">You agreed to the Minecraft EULA on {formatDate(Date.parse(props.eulaAccepted))}.</p>}
    </>
  );

  const placeChoices = props.worldgen ? props.worldgen[`${props.placeKind}s` as const] : [];
  const placeSection = (
    <section className="edit-section" aria-labelledby="edit-place">
      <div className="edit-section-head">
        <h3 id="edit-place">Game feature</h3>
      </div>
      <Choice
        label="What to place"
        className="edit-wide"
        value={props.placeKind}
        onChange={props.onPlaceKind}
        options={[
          ['feature', 'Feature', 'One of the game\'s features: a tree, an ore vein, a lake, a patch of plants, a fossil'],
          ['structure', 'Structure', 'One of the game\'s structures, generated as in a new world: a village, a temple, a shipwreck, a stronghold'],
          ['template', 'Template', 'One structure piece as the game stores it, such as an igloo\'s top or a shipwreck'],
        ]}
      />
      <label className="field">
        <input
          className="mono"
          list="edit-place-ids"
          aria-label={`The ${props.placeKind} to place`}
          placeholder={props.placeKind === 'feature' ? 'minecraft:oak' : props.placeKind === 'structure' ? 'minecraft:village_plains' : 'minecraft:igloo/top'}
          spellCheck={false}
          value={props.placeId}
          onChange={(e) => props.onPlaceId(e.target.value)}
        />
      </label>
      <datalist id="edit-place-ids">
        {placeChoices.map((id) => (
          <option key={id} value={id} />
        ))}
      </datalist>
      {props.worldgen && (
        <p className="edit-meta">
          {formatCount(placeChoices.length)} {props.placeKind === 'feature' ? 'features' : props.placeKind === 'structure' ? 'structures' : 'templates'} in Minecraft {props.gameVersion ?? ''}; type to find one.
        </p>
      )}
      {props.placeAt && (
        <p className="edit-meta">
          Placed at {props.placeAt.join(' ')}, {props.placeKind === 'template' ? "the selection's lowest north-west corner" : "the middle of the selection's floor"}. What it makes inside the selection is kept, as one step you can undo; what would reach beyond it is left out, so select room enough.
        </p>
      )}
      <p className="edit-meta">
        Cubit has the game's own server of this version place it, as the game's <code>/place</code> command does, into the selection's chunks as they are now, in a world of its own: it never opens this one. The first time, Cubit downloads that server and the Java runtime it runs on from Mojang, once.
      </p>
      {eulaBlock}
      {props.restoreNotes.map((n) => (
        <p key={n} className="edit-meta">
          {n}
        </p>
      ))}
    </section>
  );

  const seedSection = (
    <>
      <p className="edit-meta">
        The selection as Minecraft {props.seedVersion ?? ''} generates it from this world's seed: its land, caves, ores, plants, structures and biomes, as one step you can undo. The rest of the world stays as it is.
      </p>
      <p className="edit-meta">
        Cubit runs the game's own server of that version for it, on this computer only, in a world of its own: it never opens this one. The first time, Cubit downloads that server and the Java runtime it runs on from Mojang, once.
      </p>
      {props.seedVersions.length > 1 && (
        <>
          <label className="edit-field-row">
            <span>Made by Minecraft</span>
            <select className="select" aria-label="The Minecraft whose server makes the land" value={props.seedVersion ?? ''} onChange={(e) => props.onSeedVersion(e.target.value)}>
              {props.seedVersions.map((v, i) => (
                <option key={v} value={v}>
                  {i === 0 ? `${v}, this world's` : v}
                </option>
              ))}
            </select>
          </label>
          <p className="edit-meta">Land keeps the form of the Minecraft that first made it. If this world is older than its version, choose the one it was started in: 1.7, for one, made other biomes than 1.6.</p>
        </>
      )}
      {eulaBlock}
      {props.restoreNotes.map((n) => (
        <p key={n} className="edit-meta">
          {n}
        </p>
      ))}
    </>
  );

  const restoreSection = (
    <section className="edit-section" aria-labelledby="edit-restore">
      <div className="edit-section-head">
        <h3 id="edit-restore">{props.restoreFrom === 'seed' ? 'From the seed' : 'Backup'}</h3>
      </div>
      {!props.bedrock && (
        <Choice
          label="Restore from"
          className="edit-wide"
          value={props.restoreFrom}
          onChange={props.onRestoreFrom}
          options={[
            ['backup', 'A backup', 'The selection as one of the world\'s backups holds it'],
            ['seed', 'The seed', 'The selection as the game generates it from the world\'s seed, by the game\'s own server of its version'],
          ]}
        />
      )}
      {props.restoreFrom === 'seed' && !props.bedrock ? (
        seedSection
      ) : props.backups === null ? (
        <p className="edit-meta">Reading the world's backups...</p>
      ) : props.backups.length === 0 ? (
        <p className="edit-meta">This world has no backups yet. Cubit takes one before every save; the library's Back up now takes one at any time.</p>
      ) : (
        <>
          <select
            className="select edit-wide"
            aria-label="Backup to restore from"
            value={props.restoreBackup ?? ''}
            onChange={(e) => props.onRestoreBackup(e.target.value)}
          >
            {props.backups.map((b) => (
              <option key={b.id} value={b.id} title={`${b.label}, ${formatBytes(b.sizeBytes)}`}>
                {formatDate(b.created)}, {b.label}
              </option>
            ))}
          </select>
          {(() => {
            const b = props.backups.find((x) => x.id === props.restoreBackup);
            return b && <p className="edit-meta">Taken {formatRelative(b.created)}, {formatBytes(b.sizeBytes)}.</p>;
          })()}
          <p className="edit-meta">
            The selection as the backup holds it: its blocks, their data and the entities in it, as one step you can undo. The rest of the world stays as it is.
            {!props.bedrock && ' Entities still in the selection keep who they are; one that has left since comes back as a new one.'}
          </p>
          {props.restoreNotes.map((n) => (
            <p key={n} className="edit-meta">
              {n}
            </p>
          ))}
        </>
      )}
    </section>
  );

  const chunkRange = bounds && `${formatCount(chunkCount(bounds))} ${chunkCount(bounds) === 1 ? 'chunk' : 'chunks'}, from chunk ${Math.floor(bounds.min[0] / 16)} ${Math.floor(bounds.min[2] / 16)} to ${Math.floor(bounds.max[0] / 16)} ${Math.floor(bounds.max[2] / 16)}`;
  const deleteSection = bounds && (
    <section className="edit-section" aria-labelledby="edit-delete">
      <div className="edit-section-head">
        <h3 id="edit-delete">Chunks</h3>
      </div>
      <Choice
        label="Chunks to delete"
        className="edit-wide"
        value={props.deleteOutside ? 'outside' : 'reached'}
        onChange={(v) => props.onDeleteOutside(v === 'outside')}
        options={[
          ['reached', 'In the selection', 'The chunks the selection reaches'],
          ['outside', 'Outside it', 'Every chunk of this dimension the selection does not reach: pruning the world down to what is kept'],
        ]}
      />
      {props.deleteOutside ? (
        <>
          <p className="edit-meta">Every chunk of this dimension but these {chunkRange}, the amber box, which stay.</p>
          <div className="edit-field-row" title="What the game counts as a chunk's inhabited time: all players' time in it together.">
            <span>Played in</span>
            <NumberField label="Keep chunks played in for at least, in minutes" value={props.bedrock ? 0 : props.pruneMinutes} min={0} max={100000} readOnly={props.bedrock} onCommit={props.onPruneMinutes} />
          </div>
          <p className="edit-meta">
            {props.bedrock
              ? 'Bedrock worlds do not keep how long players spent in a chunk.'
              : props.pruneMinutes > 0
                ? `Chunks players spent at least ${formatCount(props.pruneMinutes)} ${props.pruneMinutes === 1 ? 'minute' : 'minutes'} in stay too.`
                : 'Minutes: chunks players spent at least this long in stay too; 0 keeps none for it.'}
          </p>
        </>
      ) : (
        <p className="edit-meta">{chunkRange}, whole, from the bottom of the world to the top: the amber box.</p>
      )}
      <p className="edit-meta">The game makes them anew from the world's seed when a player comes near. Their builds, entities and points of interest go with them; saving backs the world up first.</p>
    </section>
  );

  const by = props.moveBy;
  const moveSection = (
    <>
      <section className="edit-section" aria-labelledby="edit-move">
        <div className="edit-section-head">
          <h3 id="edit-move">Move by</h3>
        </div>
        <div className="edit-coords edit-coords-one" role="group" aria-label="Move by">
          <span />
          <span className="edit-axis">X</span>
          <span className="edit-axis">Y</span>
          <span className="edit-axis">Z</span>
          <span className="edit-coord-label">Blocks</span>
          {[0, 1, 2].map((i) => (
            <NumberField key={i} label={`Move by ${'XYZ'[i]}`} value={by[i]!} onCommit={(v) => props.onMoveBy(by.map((c, j) => (j === i ? v : c)) as Vec3)} />
          ))}
        </div>
        {bounds && (
          <p className="edit-meta">
            {by.some((v) => v !== 0) ? (
              <>
                To {movedBox(bounds, by).min.join(' ')}, the amber box.{' '}
                <button className="link-button" onClick={() => props.onMoveBy([0, 0, 0])}>
                  Put it back
                </button>
              </>
            ) : (
              'Drag the selection by a side in the view, or use the arrow keys.'
            )}
          </p>
        )}
        <label className="checkbox edit-option">
          <input type="checkbox" checked={props.moveAir} onChange={(e) => props.onMoveAir(e.target.checked)} />
          Move air too, clearing what is there
        </label>
        <label className="checkbox">
          <input type="checkbox" checked={props.withBiomes} onChange={(e) => props.onWithBiomes(e.target.checked)} />
          Move the biomes too
        </label>
        <label className="checkbox">
          <input type="checkbox" checked={props.moveFollow} onChange={(e) => props.onMoveFollow(e.target.checked)} />
          The selection follows the blocks
        </label>
      </section>
      {blocksField('edit-leave', 'Leave behind', props.moveLeave, props.onMoveLeave, 'air')}
    </>
  );

  const s = props.shapeSettings;
  const setShape = (next: Partial<ShapeSettings>) => props.onShapeSettings({ ...s, ...next });
  const setRadius = (i: number, v: number) => setShape({ radius: s.radius.map((r, j) => (j === i ? v : r)) as Vec3 });
  const radiusAxes = s.kind === 'ellipsoid' ? [0, 1, 2] : s.kind === 'pyramid' ? [] : [0, 2];
  const shapeView = (
    <>
      <section className="edit-section" aria-labelledby="edit-shape">
        <div className="edit-section-head">
          <h3 id="edit-shape">Shape</h3>
        </div>
        <Choice label="Shape" className="edit-wide" value={s.kind} onChange={(kind) => setShape({ kind })} options={SHAPE_KINDS} />
        {radiusAxes.length > 0 && (
          <div className="edit-coords edit-coords-one" role="group" aria-label="Radius">
            <span />
            {[0, 1, 2].map((i) => (
              <span key={i} className="edit-axis">
                {radiusAxes.includes(i) ? 'XYZ'[i] : ''}
              </span>
            ))}
            <span className="edit-coord-label">Radius</span>
            {[0, 1, 2].map((i) =>
              radiusAxes.includes(i) ? <NumberField key={i} label={`Radius ${'XYZ'[i]}`} value={s.radius[i]!} min={0} max={SHAPE_MAX} onCommit={(v) => setRadius(i, v)} /> : <span key={i} />,
            )}
          </div>
        )}
        {s.kind !== 'ellipsoid' && (
          <div className="edit-field-row" title="Negative to go down from the block">
            <span>{s.kind === 'pyramid' ? 'Size' : 'Height'}</span>
            <NumberField label={s.kind === 'pyramid' ? 'Size' : 'Height'} value={s.levels} min={-SHAPE_MAX} max={SHAPE_MAX} onCommit={(levels) => setShape({ levels: levels === 0 ? s.levels : levels })} />
          </div>
        )}
        <label className="checkbox edit-option">
          <input type="checkbox" checked={s.hollow} onChange={(e) => setShape({ hollow: e.target.checked })} />
          Hollow{s.kind === 'cylinder' ? ', open at both ends' : s.kind === 'cone' || s.kind === 'pyramid' ? ', open at the base' : ''}
        </label>
      </section>
      <section className="edit-section" aria-labelledby="edit-placed">
        <div className="edit-section-head">
          <h3 id="edit-placed">Placed at</h3>
          {props.shapeAt && (
            <button className="link-button edit-link" onClick={() => props.onShapeAt(null)}>
              Clear
            </button>
          )}
        </div>
        {props.shapeAt ? (
          <>
            <div className="edit-coords edit-coords-one" role="group" aria-label="Placed at">
              <span />
              <span className="edit-axis">X</span>
              <span className="edit-axis">Y</span>
              <span className="edit-axis">Z</span>
              <span className="edit-coord-label">{s.kind === 'ellipsoid' ? 'Centre' : 'Base'}</span>
              {[0, 1, 2].map((i) => (
                <NumberField key={i} label={`Placed at ${'XYZ'[i]}`} value={props.shapeAt![i]!} onPoint={props.onShapeAt} onCommit={(v) => props.onShapeAt(props.shapeAt!.map((c, j) => (j === i ? v : c)) as Vec3)} />
              ))}
            </div>
            {props.placedBlocks !== null && props.placedBlocks > 0 && <p className="edit-meta">{formatCount(props.placedBlocks)} blocks, the amber outline</p>}
          </>
        ) : (
          <p className="edit-muted">Not placed yet.</p>
        )}
      </section>
      {blocksField('edit-only', 'Only change', mask, props.onMask, 'every block')}
      {patternSection('Make of')}
    </>
  );

  const points = props.linePoints;
  const lineView = (
    <>
      <section className="edit-section" aria-labelledby="edit-line">
        <div className="edit-section-head">
          <h3 id="edit-line">Line</h3>
          {points.length > 0 && (
            <button className="link-button edit-link" onClick={() => props.onLinePoints([])}>
              Clear
            </button>
          )}
        </div>
        {points.length > 0 ? (
          <dl className="edit-facts" aria-label="Line points">
            <dt>From</dt>
            <dd>{points[0]!.join(' ')}</dd>
            <dt>To</dt>
            <dd className={points.length > 1 ? undefined : 'edit-muted'}>{points.length > 1 ? points[points.length - 1]!.join(' ') : 'Click another block'}</dd>
            {points.length > 2 && (
              <>
                <dt>Points</dt>
                <dd>{points.length}</dd>
              </>
            )}
            {props.placedBlocks !== null && props.placedBlocks > 0 && points.length > 1 && (
              <>
                <dt>Blocks</dt>
                <dd>{formatCount(props.placedBlocks)}</dd>
              </>
            )}
          </dl>
        ) : (
          <p className="edit-muted">No points yet.</p>
        )}
        <div className="edit-field-row" title="0 for one block wide; else every block within this many of the line">
          <span>Thickness</span>
          <NumberField label="Thickness" value={props.lineThickness} min={0} max={LINE_THICKNESS_MAX} onCommit={props.onLineThickness} />
        </div>
        <Choice
          label="Through the points"
          className="edit-wide"
          value={props.lineCurved ? 'curved' : 'straight'}
          onChange={(v) => props.onLineCurved(v === 'curved')}
          options={[
            ['straight', 'Straight', 'Straight from point to point: WorldEdit\'s //line'],
            ['curved', 'Curved', 'A smooth curve through every point, in the order they were clicked: WorldEdit\'s //curve'],
          ]}
        />
        <label className="checkbox edit-option" title={props.lineThickness > 0 ? 'Only the outside of the thick line: a tube' : 'A line one block thin has no inside'}>
          <input type="checkbox" checked={props.lineHollow && props.lineThickness > 0} disabled={props.lineThickness === 0} onChange={(e) => props.onLineHollow(e.target.checked)} />
          Hollow: only its outside
        </label>
      </section>
      {blocksField('edit-only', 'Only change', mask, props.onMask, 'every block')}
      {patternSection('Make of')}
    </>
  );

  const biomeSection = (
    <>
      <section className="edit-section" aria-labelledby="edit-biome">
        <div className="edit-section-head">
          <h3 id="edit-biome">Set to</h3>
          <span className="edit-head-note">{props.biome ? biomeLabel(props.biome) : ''}</span>
        </div>
        <BiomePicker biomes={props.biomes} value={props.biome} onChange={props.onBiome} label="Biomes" />
        {!painting && <p className="edit-meta">{props.biomeCellWords}</p>}
      </section>
      {blocksField('edit-biome-only', 'Only where it is', props.biomeOnly, props.onBiomeOnly, 'any biome, or such as plains, forest')}
      {!painting && (
        <>
          {blocksField('edit-biome-formula', 'Only where above 0', props.biomeFormula.text, (text) => props.onBiomeFormula({ ...props.biomeFormula, text }), 'an expression, such as x^2 + z^2 < 1')}
          {props.biomeFormula.text.trim() && <section className="edit-section">{originChoice(props.biomeFormula.origin, (origin) => props.onBiomeFormula({ ...props.biomeFormula, origin }))}</section>}
        </>
      )}
    </>
  );

  const actionSection = (heading: string, body: React.ReactNode) => (
    <section className="edit-section" aria-labelledby="edit-brush-action">
      <div className="edit-section-head">
        <h3 id="edit-brush-action">{heading}</h3>
      </div>
      {body}
    </section>
  );
  const chooseHeightmap = async (file: File | undefined) => {
    if (!file) return;
    try {
      props.onHeightmap(await greyPicture(file));
    } catch {
      props.onHeightmap(null);
    }
  };
  /** The trees of a forest or of one tree: the kinds, and for a forest how thick and which of its arrangements. */
  const treeSection = (forest: boolean) =>
    actionSection(
      forest ? 'Forest' : 'Tree',
      <>
        <div className="edit-rows" role="group" aria-label="Kinds of tree">
          {brush.trees.map((id) => {
            const kind = props.treeKinds.find((k) => k.id === id);
            return (
              <div key={id} className="edit-row edit-tree-row">
                <BlockIcon id={kind?.crown ?? ''} sheet={props.palette?.sheet ?? null} size={22} />
                <span className={kind ? '' : 'edit-muted'}>{kind?.name ?? `${id.replace(/_/g, ' ')}: not in this version`}</span>
                <button className="icon-button" aria-label={`Remove ${kind?.name ?? id}`} title="Remove" disabled={brush.trees.length === 1} onClick={() => setBrush({ trees: brush.trees.filter((t) => t !== id) })}>
                  <Icon name="close" size={14} />
                </button>
              </div>
            );
          })}
        </div>
        <select className="select edit-wide" aria-label="Add a kind of tree" value="" onChange={(e) => e.target.value && setBrush({ trees: [...brush.trees, e.target.value] })}>
          <option value="">Add a kind</option>
          {props.treeKinds
            .filter((k) => !brush.trees.includes(k.id))
            .map((k) => (
              <option key={k.id} value={k.id}>
                {k.name}
              </option>
            ))}
        </select>
        {forest ? (
          <>
            <div className="edit-field-row edit-tree-density" title="How many of 100 columns a tree is tried at. Fewer grow: each needs room.">
              <span>Density, %</span>
              <NumberField label="Forest density in percent" value={brush.treeDensity} min={0} max={100} onCommit={(treeDensity) => setBrush({ treeDensity })} />
            </div>
            <button className="link-button edit-link" title="The same place always grows the same trees; this draws others." onClick={() => setBrush({ treeSeed: brush.treeSeed + 1 })}>
              Draw other trees
            </button>
            <p className="edit-meta">{brush.trees.length > 1 ? 'A place gets one of the kinds that grow on its ground.' : 'Trees grow on the ground the game grows them on.'}</p>
          </>
        ) : (
          <p className="edit-meta">{brush.trees.length > 1 ? 'Each click grows one of these, on any ground with room for it.' : 'Each click grows one, on any ground with room for it.'}</p>
        )}
      </>,
    );
  const groups = [...new Set(props.featureKinds.map((k) => k.group))];
  const featureSection = (scattered: boolean) =>
    actionSection(
      scattered ? 'Features' : 'Feature',
      <>
        <div className="edit-rows" role="group" aria-label="Kinds of feature">
          {brush.features.map((id) => {
            const kind = props.featureKinds.find((k) => k.id === id);
            return (
              <div key={id} className="edit-row edit-tree-row">
                <BlockIcon id={kind?.block ?? ''} sheet={props.palette?.sheet ?? null} size={22} />
                <span className={kind ? '' : 'edit-muted'}>{kind?.name ?? `${id.replace(/_/g, ' ')}: not in this version`}</span>
                <button className="icon-button" aria-label={`Remove ${kind?.name ?? id}`} title="Remove" disabled={brush.features.length === 1} onClick={() => setBrush({ features: brush.features.filter((t) => t !== id) })}>
                  <Icon name="close" size={14} />
                </button>
              </div>
            );
          })}
        </div>
        <select className="select edit-wide" aria-label="Add a kind of feature" value="" onChange={(e) => e.target.value && setBrush({ features: [...brush.features, e.target.value] })}>
          <option value="">Add a kind</option>
          {groups.map((g) => (
            <optgroup key={g} label={g}>
              {props.featureKinds
                .filter((k) => k.group === g && !brush.features.includes(k.id))
                .map((k) => (
                  <option key={k.id} value={k.id}>
                    {k.name}
                  </option>
                ))}
            </optgroup>
          ))}
        </select>
        {scattered ? (
          <>
            <div className="edit-field-row edit-tree-density" title="How many of 100 columns one is tried at. Fewer are made: each needs its place.">
              <span>Density, %</span>
              <NumberField label="Feature density in percent" value={brush.featureDensity} min={0} max={100} onCommit={(featureDensity) => setBrush({ featureDensity })} />
            </div>
            <button className="link-button edit-link" title="The same place always gets the same features; this draws others." onClick={() => setBrush({ featureSeed: brush.featureSeed + 1 })}>
              Draw other features
            </button>
            <p className="edit-meta">Each goes where the game has it: boulders on the ground, veins and geodes inside rock, coral and kelp on the seabed, glowstone under a roof.</p>
          </>
        ) : (
          <p className="edit-meta">Each click makes one: on the block, in it for a vein or a geode, below it for glowstone.</p>
        )}
      </>,
    );
  /** The options of a terrain action, as the brush and the Terrain mode show them; null for one without. */
  const terrainOptions = (action: BrushAction): React.ReactNode =>
    action === 'morph'
        ? actionSection(
            'Morph',
            <>
              <div className="edit-morph" role="group" aria-label="Morph numbers">
                <span />
                <span className="edit-muted">Faces</span>
                <span className="edit-muted">Passes</span>
                <span title="A solid block with at least this many of its six sides open (air or liquid) becomes the most common of them.">Erode</span>
                <NumberField label="Erode faces" value={brush.erodeFaces} min={0} max={6} onCommit={(erodeFaces) => setBrush({ erodeFaces })} />
                <NumberField label="Erode passes" value={brush.erodePasses} min={0} max={20} onCommit={(erodePasses) => setBrush({ erodePasses })} />
                <span title="An open block with at least this many solid sides becomes the most common of them.">Dilate</span>
                <NumberField label="Dilate faces" value={brush.dilateFaces} min={0} max={6} onCommit={(dilateFaces) => setBrush({ dilateFaces })} />
                <NumberField label="Dilate passes" value={brush.dilatePasses} min={0} max={20} onCommit={(dilatePasses) => setBrush({ dilatePasses })} />
              </div>
              <p className="edit-meta">Erode is 2, 1, 5, 1 and dilate 5, 1, 2, 1, as in WorldEdit.</p>
            </>,
          )
        : action === 'snow'
          ? actionSection(
              'Snow',
              <label className="checkbox edit-option">
                <input type="checkbox" checked={brush.stack} onChange={(e) => setBrush({ stack: e.target.checked })} />
                Stack: snow already there grows a layer
              </label>,
            )
          : action === 'green'
          ? actionSection(
              'Green',
              <label className="checkbox edit-option">
                <input type="checkbox" checked={brush.coarse} onChange={(e) => setBrush({ coarse: e.target.checked })} />
                Coarse dirt too
              </label>,
            )
          : action === 'flora'
          ? actionSection(
              'Flora',
              <div className="edit-field-row" title="How many of 100 columns get a plant. The same place always gets the same plants, so going over it again adds none.">
                <span>Density, %</span>
                <NumberField label="Density in percent" value={brush.density} min={0} max={100} onCommit={(density) => setBrush({ density })} />
              </div>,
            )
          : action === 'forest' || action === 'tree'
          ? treeSection(action === 'forest')
          : action === 'features' || action === 'feature'
          ? featureSection(action === 'features')
          : null;
  /** The Terrain mode: one of the brush's terrain actions over the whole selection, with the brush's options. */
  const terrainModeSection = (
    <>
      <section className="edit-section" aria-labelledby="edit-terrain">
        <div className="edit-section-head">
          <h3 id="edit-terrain">Action</h3>
        </div>
        <select
          className="select edit-wide"
          aria-label="Terrain action"
          value={props.terrainAction}
          onChange={(e) => props.onTerrainAction(e.target.value as BrushAction)}
        >
          {BRUSH_ACTIONS.map(([group, actions]) => {
            const shown = actions.filter(([k]) => SELECTION_TERRAIN.includes(k));
            return (
              shown.length > 0 && (
                <optgroup key={group} label={group}>
                  {shown.map(([k, label, detail]) => (
                    <option key={k} value={k} title={SELECTION_TERRAIN_DETAIL[k] ?? detail}>
                      {label}
                    </option>
                  ))}
                </optgroup>
              )
            );
          })}
        </select>
        <p className="edit-meta">{SELECTION_TERRAIN_DETAIL[props.terrainAction]}, as one step. The brush uses the same settings.</p>
      </section>
      {terrainOptions(props.terrainAction)}
    </>
  );

  const terrainSection: React.ReactNode =
    pencil || brush.action === 'paint' || brush.action === 'smooth' || brush.action === 'biome'
      ? null
      : brush.action === 'morph' || brush.action === 'snow' || brush.action === 'green' || brush.action === 'flora' || brush.action === 'forest' || brush.action === 'tree' || brush.action === 'features' || brush.action === 'feature'
        ? terrainOptions(brush.action)
        : brush.action === 'flood'
        ? patternSection('Fill with')
        : brush.action === 'splatter'
            ? (
                <>
                  {actionSection(
                    'Splatter',
                    <div className="edit-field-row" title="0 sets every block under the tip; 10 keeps the pattern near the stroke's line.">
                      <span>Decay</span>
                      <NumberField label="Decay, 0 to 10" value={brush.decay} min={0} max={10} onCommit={(decay) => setBrush({ decay })} />
                    </div>,
                  )}
                  {patternSection('Splatter with')}
                </>
              )
            : brush.action === 'heightmap'
              ? actionSection(
                  'Heightmap',
                  <>
                    <label className="button small edit-file edit-wide">
                      <Icon name="folder" size={12} />
                      {props.heightmap ? 'Another picture' : 'Choose a picture'}
                      <input type="file" accept="image/png,image/jpeg,image/webp,image/bmp,image/gif" aria-label="Heightmap picture" onChange={(e) => void chooseHeightmap(e.target.files?.[0])} />
                    </label>
                    <p className="edit-meta edit-file-name" title={props.heightmap?.name}>
                      {props.heightmap ? `${props.heightmap.name}, ${props.heightmap.width} x ${props.heightmap.height}` : 'No picture yet: white raises most, black not at all.'}
                    </p>
                    <div className="edit-field-row" title="How many blocks white raises (or cuts); grey a share of it.">
                      <span>Intensity</span>
                      <NumberField label="Intensity" value={brush.intensity} min={0} max={256} decimals={1} onCommit={(intensity) => setBrush({ intensity })} />
                    </div>
                    <label className="checkbox edit-option">
                      <input type="checkbox" checked={brush.erase} onChange={(e) => setBrush({ erase: e.target.checked })} />
                      Cut down instead of raising
                    </label>
                    <label className="checkbox edit-option">
                      <input type="checkbox" checked={brush.flatten} onChange={(e) => setBrush({ flatten: e.target.checked })} />
                      Flatten: not above (or below) the block clicked
                    </label>
                    <p className="edit-meta">Stamped once per click, over the square of the radius around the block.</p>
                  </>,
                )
              : brush.action === 'clipboard'
                ? actionSection(
                    'Stamp the copy',
                    <>
                      <p className="edit-meta">
                        {props.hasClipboard
                          ? "Each click pastes the copy centred on the block, standing on it, turned and mirrored as in Paste. [ and ] turn it there."
                          : 'Copy something first (Ctrl+C): the brush stamps the copy.'}
                      </p>
                      <label className="checkbox edit-option">
                        <input type="checkbox" checked={props.includeAir} onChange={(e) => props.onIncludeAir(e.target.checked)} />
                        The copy's air replaces what is there
                      </label>
                      {props.copyHasBiomes && (
                        <label className="checkbox">
                          <input type="checkbox" checked={props.withBiomes} onChange={(e) => props.onWithBiomes(e.target.checked)} />
                          Stamp the biomes too
                        </label>
                      )}
                    </>,
                  )
                : brush.action === 'extinguish'
                  ? actionSection('Extinguish', <p className="edit-meta">Takes fire and soul fire out under the stroke.</p>)
                  : null;

  const brushView = (
    <>
      {!pencil && (
        <section className="edit-section" aria-labelledby="edit-stroke">
          <div className="edit-section-head">
            <h3 id="edit-stroke">A stroke</h3>
          </div>
          <select
            className="select edit-wide"
            aria-label="A stroke"
            value={brush.action}
            title={BRUSH_ACTIONS.flatMap(([, a]) => a).find(([k]) => k === brush.action)?.[2]}
            onChange={(e) => setBrush({ action: e.target.value as BrushSettings['action'] })}
          >
            {BRUSH_ACTIONS.map(([group, actions]) => (
              <optgroup key={group} label={group}>
                {actions.map(([key, name]) => (
                  <option key={key} value={key}>
                    {name}
                  </option>
                ))}
              </optgroup>
            ))}
          </select>
          <p className="edit-meta">{BRUSH_ACTIONS.flatMap(([, a]) => a).find(([k]) => k === brush.action)?.[2]}</p>
        </section>
      )}
      {(pencil || (brush.action !== 'tree' && brush.action !== 'feature')) && (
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
            {brush.action !== 'heightmap' && brush.action !== 'clipboard' && brush.action !== 'flood' && <Choice label="Tip shape" className="edit-wide" value={brush.shape} onChange={(shape) => setBrush({ shape })} options={SHAPES} />}
            {brush.action !== 'clipboard' && (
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
            )}
            {brush.shape === 'cylinder' && brush.action !== 'heightmap' && brush.action !== 'clipboard' && (
              <div className="edit-field-row">
                <span>Height</span>
                <NumberField label="Height" value={brush.height} min={1} max={HEIGHT_MAX} onCommit={(height) => setBrush({ height })} />
              </div>
            )}
          </>
        )}
        {!smoothing && !biomeStroke && (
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
      )}
      {biomeStroke ? (
        biomeSection
      ) : smoothing ? (
        smoothSection(brush.passes, (n) => setBrush({ passes: n }))
      ) : terrainSection ? (
        terrainSection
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

  /** A script that asks for blocks: the palette fills its setting. */
  const scripted = mode === 'script' && !painting && !placing && !ruler && props.scripts.active !== null;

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
      ) : tool === 'shape' ? (
        shapeView
      ) : tool === 'line' ? (
        lineView
      ) : mode === 'paste' && clip ? (
        pasteView
      ) : (
        <>
          {selectionSection}
          {mode === 'replace' && blocksField('edit-mask', 'Replace only', mask, props.onMask, 'stone,andesite or ##logs !oak_log')}
          {(mode === 'fill' || mode === 'replace') && partSection}
          {mode === 'smooth' && smoothSection(props.smoothPasses, props.onSmoothPasses)}
          {mode === 'overlay' && overlaySection}
          {mode === 'hollow' && hollowSection}
          {mode === 'naturalize' && naturalizeSection}
          {mode === 'fluids' && fluidsSection}
          {mode === 'delete' && deleteSection}
          {mode === 'restore' && restoreSection}
          {mode === 'place' && placeSection}
          {mode === 'terrain' && terrainModeSection}
          {mode === 'biome' && biomeSection}
          {mode === 'formula' && formulaSection}
          {mode === 'script' && <ScriptSection scripts={props.scripts} biomes={props.biomes} sheet={props.palette?.sheet ?? null} />}
          {mode === 'revolve' && revolveSection}
          {mode === 'stack' && stackSection}
          {mode === 'move' && moveSection}
          {(mode === 'fill' || mode === 'replace' || mode === 'overlay' || (mode === 'formula' && f.action === 'generate')) && patternSection(mode === 'formula' ? 'Generate with' : mode === 'fill' ? 'Fill with' : mode === 'replace' ? 'Replace with' : 'Lay with')}
        </>
      )}

      {!ruler && (
        <section className="edit-section" aria-labelledby="edit-global-mask">
          <div className="edit-section-head">
            <h3 id="edit-global-mask">Global mask</h3>
          </div>
          <label className="field" title="Every edit changes only the blocks this mask matches: WorldEdit's //gmask. Biomes, entities and whole chunks are not held to it.">
            <input aria-labelledby="edit-global-mask" className="mono" value={props.globalMask} placeholder="none, such as =y<64 or !##logs" spellCheck={false} onChange={(e) => props.onGlobalMask(e.target.value)} />
          </label>
          {props.globalMask.trim() && (
            <p className="edit-meta">{props.maskCheck(props.globalMask) ?? 'Every edit changes only the blocks it matches, as the world is before the edit.'}</p>
          )}
        </section>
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
          ) : preview && !painting && mode === 'delete' && !placing && !ruler ? (
            <span>
              Would delete <strong>{formatCount(preview.deleted)}</strong> {preview.deleted === 1 ? 'chunk' : 'chunks'}
              {preview.kept > 0 && <>; {formatCount(preview.kept)} kept as players spent long enough in them</>}
              {preview.ungenerated > 0 && <>; {formatCount(preview.ungenerated)} not generated are left alone</>}.
            </span>
          ) : preview && !painting ? (
            <span>
              Would change{' '}
              {(preview.biomes > 0 && preview.blocks === 0) || (mode === 'biome' && !placing && !ruler) ? (
                <>
                  <strong>{formatCount(preview.biomes)}</strong> biome {props.biomeUnit}{preview.biomes === 1 ? '' : 's'}
                </>
              ) : (
                <>
                  <strong>{formatCount(preview.blocks)}</strong> {preview.blocks === 1 ? 'block' : 'blocks'}
                  {preview.biomes > 0 && (
                    <>
                      {preview.entities > 0 ? ', ' : ' and '}
                      <strong>{formatCount(preview.biomes)}</strong> biome {props.biomeUnit}{preview.biomes === 1 ? '' : 's'}
                    </>
                  )}
                </>
              )}
              {preview.entities > 0 && (
                <>
                  {' '}
                  and <strong>{formatCount(preview.entities)}</strong> {preview.entities === 1 ? 'entity' : 'entities'}
                </>
              )}{' '}
              in {formatCount(preview.chunks)} {preview.chunks === 1 ? 'chunk' : 'chunks'}
              {preview.ungenerated > 0 && <>; {formatCount(preview.ungenerated)} chunks not generated are left alone</>}
              {preview.awaiting > 0 && <>; nothing below y 0 in {formatCount(preview.awaiting)} {preview.awaiting === 1 ? 'chunk' : 'chunks'}, where the game has still to make the land</>}.
              {preview.absent.length > 0 && (
                <span className="edit-warning" title={absentText(preview.absent)}>
                  {' '}
                  Left out, as Minecraft {props.era ?? 'this old'} does not have it: {absentText(preview.absent, 5)}.
                </span>
              )}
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
      {props.palette && (painting ? pencil || brush.action === 'paint' || brush.action === 'splatter' : placing || (!ruler && (mode === 'fill' || mode === 'replace' || mode === 'overlay' || scripted || (mode === 'formula' && f.action === 'generate')))) && (
        <BlockPalette
          entries={props.palette.entries}
          tabs={props.palette.tabs}
          sheet={props.palette.sheet}
          version={props.era ?? props.palette.version}
          recent={props.recent}
          current={scripted ? props.scripts.values[props.scripts.active!] ?? '' : (rows[activeRow]?.block ?? '')}
          onPick={scripted ? props.scripts.pick : props.onPick}
        />
      )}
    </aside>
  );
}

/** The most a heightmap picture keeps across: a brush square is at most 129 blocks wide. */
const PICTURE_MAX = 512;

/** A picture file as grey brightness, scaled to at most PICTURE_MAX across. */
async function greyPicture(file: File): Promise<HeightmapPicture> {
  const bitmap = await createImageBitmap(file);
  const scale = Math.min(1, PICTURE_MAX / Math.max(bitmap.width, bitmap.height));
  const width = Math.max(1, Math.round(bitmap.width * scale));
  const height = Math.max(1, Math.round(bitmap.height * scale));
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext('2d');
  if (!context) throw new Error('No canvas to read the picture');
  context.drawImage(bitmap, 0, 0, width, height);
  bitmap.close();
  const rgba = context.getImageData(0, 0, width, height).data;
  const grey = new Uint8Array(width * height);
  // Luma as pictures weigh it; transparent counts as black.
  for (let i = 0; i < grey.length; i++) {
    const a = rgba[i * 4 + 3]! / 255;
    grey[i] = Math.round((0.299 * rgba[i * 4]! + 0.587 * rgba[i * 4 + 1]! + 0.114 * rgba[i * 4 + 2]!) * a);
  }
  return { name: file.name, width, height, grey };
}
