/**
 * Block entities and entities as the Inspect tool and the Objects tab show
 * them: their outlines in the view, which one a click hits, and the
 * changes waiting to be applied to the one picked.
 */
import type { BlockStateView, ObjectEdit, ObjectEntry, ObjectKey, ObjectSlot, ObjectView, SlotStack, TextLine } from '../shared/api.ts';
import { itemName } from './worldData.ts';
import type { Vec3 } from './edit.ts';
import table from './entitySizes.json' with { type: 'json' };

const SIZES: Record<string, readonly number[]> = table.sizes;

/** The key as text, to compare and to name rows. */
export const keyText = (k: ObjectKey): string => (k.block ? `b:${k.block.join(',')}` : `e:${k.uuid ?? ''}`);
export const sameKey = (a: ObjectKey | null | undefined, b: ObjectKey | null | undefined) => !!a && !!b && keyText(a) === keyText(b);

/** The kind as the game names it: Chest, Zombie, Oak sign. */
export function kindName(id: string): string {
  return itemName(id);
}

/** A block where the object is now, which the core looks for it from. */
export function nearOf(position: readonly number[]): Vec3 {
  return [Math.floor(position[0] ?? 0), Math.floor(position[1] ?? 0), Math.floor(position[2] ?? 0)];
}

/** The box an entity takes up, from the game's sizes (a block where the table lacks its kind); a block entity's block. */
export function objectBox(o: Pick<ObjectEntry, 'id' | 'position' | 'key'>): { min: Vec3; max: Vec3 } {
  const [x, y, z] = o.position;
  if (o.key.block) return { min: [x, y, z], max: [x + 1, y + 1, z + 1] };
  const [w = 1, h = 1] = SIZES[o.id] ?? [];
  return { min: [x - w / 2, y, z - w / 2], max: [x + w / 2, y + h, z + w / 2] };
}

/** The twelve edges of a box, as pairs of points. */
export function boxLines({ min, max }: { min: Vec3; max: Vec3 }): Vec3[] {
  const c: Vec3[] = [
    [min[0], min[1], min[2]], [max[0], min[1], min[2]], [max[0], min[1], max[2]], [min[0], min[1], max[2]],
    [min[0], max[1], min[2]], [max[0], max[1], min[2]], [max[0], max[1], max[2]], [min[0], max[1], max[2]],
  ];
  const edges = [[0, 1], [1, 2], [2, 3], [3, 0], [4, 5], [5, 6], [6, 7], [7, 4], [0, 4], [1, 5], [2, 6], [3, 7]];
  return edges.flatMap(([a, b]) => [c[a!]!, c[b!]!]);
}

/** How far along the ray it enters the box (a slab test); null when it misses or the box is behind. */
export function rayHits(origin: readonly number[], dir: readonly number[], { min, max }: { min: Vec3; max: Vec3 }): number | null {
  let near = -Infinity;
  let far = Infinity;
  for (let a = 0; a < 3; a++) {
    const o = origin[a]!;
    const d = dir[a]!;
    if (Math.abs(d) < 1e-12) {
      if (o < min[a]! || o > max[a]!) return null;
      continue;
    }
    let t1 = (min[a]! - o) / d;
    let t2 = (max[a]! - o) / d;
    if (t1 > t2) [t1, t2] = [t2, t1];
    near = Math.max(near, t1);
    far = Math.min(far, t2);
    if (near > far) return null;
  }
  return far < 0 ? null : Math.max(near, 0);
}

/** The entity a ray hits first, of those listed; with how far along it. */
export function entityAt(origin: readonly number[], dir: readonly number[], entities: readonly ObjectEntry[]): { entry: ObjectEntry; t: number } | null {
  let best: { entry: ObjectEntry; t: number } | null = null;
  for (const e of entities) {
    if (!e.key.uuid) continue;
    const t = rayHits(origin, dir, objectBox(e));
    if (t !== null && (!best || t < best.t)) best = { entry: e, t };
  }
  return best;
}

/** What identifies a change: a later one of the same identity replaces it. */
function identity(e: ObjectEdit): string {
  switch (e.kind) {
    case 'set_item':
    case 'item_count':
    case 'item_details':
    case 'remove_item':
      return `slot:${e.slot}:${e.kind}`;
    case 'sign_lines':
    case 'sign_color':
    case 'sign_glowing':
      return `${e.kind}:${e.back}`;
    case 'spawner_value':
      return `${e.kind}:${e.key}`;
    default:
      return e.kind;
  }
}

/**
 * The draft with one more change: one of the same kind and place is
 * replaced; putting an item in a slot or taking it out drops that slot's
 * earlier changes, which it makes moot; the whole notation replaces all.
 */
export function withEdit(draft: readonly ObjectEdit[], e: ObjectEdit): ObjectEdit[] {
  if (e.kind === 'raw_set') return [e];
  const id = identity(e);
  let kept = draft.filter((d) => identity(d) !== id && d.kind !== 'raw_set');
  if (e.kind === 'set_item' || e.kind === 'remove_item') kept = kept.filter((d) => !('slot' in d) || d.slot !== e.slot);
  if (e.kind === 'item_count') {
    // A count after a new stack is that stack's count.
    const set = kept.find((d) => d.kind === 'set_item' && d.slot === e.slot);
    if (set && set.kind === 'set_item') return kept.map((d) => (d === set ? { ...set, count: e.count } : d));
  }
  return [...kept, e];
}

const plainDetails = { name: null, nameRich: false, lore: [], loreRich: false, enchantments: [], damage: null, maxDamage: null, unbreakable: false, other: [] };

/** The container's stacks as they will be with the draft, and what each slot's change is. */
export function draftSlots(view: ObjectView, draft: readonly ObjectEdit[]): { stacks: Map<ObjectSlot, SlotStack>; changed: Map<ObjectSlot, 'set' | 'count' | 'removed' | 'changed'> } {
  const stacks = new Map<ObjectSlot, SlotStack>(view.items.map((i) => [i.slot, i]));
  const changed = new Map<ObjectSlot, 'set' | 'count' | 'removed' | 'changed'>();
  for (const e of draft) {
    if (e.kind === 'set_item') {
      stacks.set(e.slot, { slot: e.slot, id: e.id, count: e.count, extra: [], details: plainDetails });
      changed.set(e.slot, 'set');
    } else if (e.kind === 'item_count') {
      const s = stacks.get(e.slot);
      if (s) stacks.set(e.slot, { ...s, count: e.count });
      if (changed.get(e.slot) !== 'set') changed.set(e.slot, 'count');
    } else if (e.kind === 'remove_item') {
      stacks.delete(e.slot);
      changed.set(e.slot, 'removed');
    } else if (e.kind === 'item_details') {
      const s = stacks.get(e.slot);
      if (s) {
        const d = e.details;
        stacks.set(e.slot, {
          ...s,
          details: {
            ...s.details,
            ...(d.name !== undefined ? { name: d.name } : {}),
            ...(d.lore ? { lore: d.lore } : {}),
            ...(d.enchantments ? { enchantments: d.enchantments } : {}),
            ...(d.damage !== undefined ? { damage: d.damage } : {}),
            ...(d.unbreakable !== undefined ? { unbreakable: d.unbreakable } : {}),
          },
        });
      }
      if (!changed.has(e.slot)) changed.set(e.slot, 'changed');
    }
  }
  return { stacks, changed };
}

/** The value a field shows with the draft: the last change of its kind, else the object's own. */
export function draftValue<K extends ObjectEdit['kind']>(draft: readonly ObjectEdit[], kind: K, match: (e: Extract<ObjectEdit, { kind: K }>) => boolean = () => true): Extract<ObjectEdit, { kind: K }> | null {
  for (let i = draft.length - 1; i >= 0; i--) {
    const e = draft[i]!;
    if (e.kind === kind && match(e as Extract<ObjectEdit, { kind: K }>)) return e as Extract<ObjectEdit, { kind: K }>;
  }
  return null;
}

/** A line of plain text. */
export const plainLine = (text: string): TextLine => ({ text, color: null, bold: false, italic: true });

/**
 * The operation's name in the history: "Edit chest Armory at -207 65 320",
 * the object named as the step leaves it (a name given shows, a name taken
 * away does not), at the place it was picked.
 */
export function editName(view: ObjectView, position: readonly number[], draft: readonly ObjectEdit[] = []): string {
  const where = view.key.block ? view.key.block.join(' ') : position.map((v) => Math.round(v * 10) / 10).join(' ');
  const renamed = draftValue(draft, 'name');
  const name = renamed ? renamed.text?.text : view.name?.text;
  return `Edit ${kindName(view.id).toLowerCase()}${name ? ` ${name}` : ''} at ${where}`;
}

/** The dye colours a sign takes, as the game names them. */
export const DYES = ['black', 'white', 'orange', 'magenta', 'light_blue', 'yellow', 'lime', 'pink', 'gray', 'light_gray', 'cyan', 'purple', 'blue', 'brown', 'green', 'red'] as const;

/** A block's state with one property changed, such as `minecraft:chest[facing=west,type=single,waterlogged=false]`. */
export function stateWith(block: BlockStateView, name: string, value: string): string {
  const properties = block.properties.map((p) => `${p.name}=${p.name === name ? value : p.value}`);
  return properties.length > 0 ? `${block.id}[${properties.join(',')}]` : block.id;
}
