import type { Hotbar as HotbarState } from '../lib/hotbar';
import type { IconSheet } from '../view/icons';
import { BlockIcon } from './BlockPalette';
import './Hotbar.css';

/** A block's name for people, such as "oak log (axis=x)". */
function blockName(block: string): string {
  const [id, state] = block.split('[');
  const name = (id ?? block).replace(/^minecraft:/, '').replace(/_/g, ' ');
  return state ? `${name} (${state.replace(/\]$/, '')})` : name;
}

interface Props {
  hotbar: HotbarState;
  /** The block the active pattern row holds; its slot shows as selected. */
  current: string;
  sheet: IconSheet | null;
  onSelect(slot: number): void;
}

/** Nine slots of blocks along the bottom of the view; keys 1 to 9 pick them. */
export function Hotbar({ hotbar, current, sheet, onSelect }: Props) {
  return (
    <div className="hotbar" role="toolbar" aria-label="Hotbar: blocks for keys 1 to 9">
      {hotbar.slots.map((block, i) => {
        const on = block !== null && i === hotbar.selected && block === current;
        const label = block ? `${blockName(block)}, key ${i + 1}` : `Empty slot, key ${i + 1}`;
        return (
          <button key={i} className={`hotbar-slot${on ? ' on' : ''}`} aria-pressed={on} aria-label={label} title={label} onClick={() => onSelect(i)}>
            {block && <BlockIcon id={`minecraft:${block.replace(/^minecraft:/, '').replace(/\[.*$/, '')}`} sheet={sheet} size={28} />}
            <span className="hotbar-key" aria-hidden="true">
              {i + 1}
            </span>
          </button>
        );
      })}
    </div>
  );
}
