import type { ConvertReport, ConvertResult } from '../shared/api';
import { formatCount } from './format.ts';

/** The state of a world's conversion, kept per world folder. */
export type ConvertState =
  | { status: 'running'; done: number; total: number; target: string }
  | { status: 'done'; result: ConvertResult; target: string }
  | { status: 'error'; message: string };

/** A block or biome as words: `minecraft:oak_log` is `oak log`. */
export const words = (id: string) => id.replace(/minecraft:/g, '').replace(/_/g, ' ');

/** The name offered for a converted world, such as "Home (Bedrock)" or "Home (1.20.6)"; what an earlier conversion added is replaced. */
export function convertedName(name: string, target: string): string {
  const plain = name.replace(/ \((Bedrock|\d+(\.\d+)+)\)$/, '');
  return `${plain} (${target.startsWith('Bedrock') ? 'Bedrock' : target.replace(/^Java /, '')})`;
}

/** What was made, in a sentence. */
export function madeText(r: ConvertReport): string {
  const of = (n: number, one: string, many: string) => `${formatCount(n)} ${n === 1 ? one : many}`;
  return `${of(r.chunks, 'chunk', 'chunks')}, ${of(r.blockEntities, 'block with data, such as a chest', 'blocks with data, such as chests')}, and ${of(r.entities, 'entity', 'entities')}.`;
}

/** The whole report as plain text, for the clipboard. */
export function convertReportText(from: string, result: ConvertResult, target: string): string {
  const r = result.report;
  const lines = [`Cubit conversion: ${from}`, `To ${target}: ${result.folder ?? ''}`, '', madeText(r)];
  if (r.unfinished > 0) lines.push(`Chunks the game had not finished, left for the new one: ${r.unfinished}`);
  if (r.outside > 0) lines.push(`Blocks above or below what it can hold, left out: ${r.outside}`);
  const part = (title: string, items: string[]) => {
    if (items.length > 0) lines.push('', `${title}:`, ...items);
  };
  part('Blocks replaced', r.blocks.map((b) => `${b.count}\t${b.from}\t${b.to}`));
  part('Biomes replaced', r.biomes.map((b) => `${b.from}\t${b.to}`));
  part('Left out', r.leftOut.map((l) => `${l.count}\t${l.what}`));
  part('Notes', r.notes);
  return lines.join('\n');
}
