import type { VerifyFinding, VerifyResult } from '../shared/api';

/** The state of a world check, kept per world folder. */
export type CheckState =
  | { status: 'running'; done: number; total: number }
  | { status: 'done'; result: VerifyResult }
  | { status: 'error'; message: string };

/** Chunks and files read by a check. */
export function itemsChecked(result: VerifyResult): number {
  return result.tallies.reduce((sum, t) => sum + t.items, 0);
}

/** Findings that share one message, such as ten chunks with the same stray bytes. */
export interface FindingGroup {
  message: string;
  findings: VerifyFinding[];
}

/** Groups findings by message, keeping the order in which each message first appeared. */
export function groupFindings(findings: VerifyFinding[]): FindingGroup[] {
  const groups = new Map<string, VerifyFinding[]>();
  for (const f of findings) {
    const group = groups.get(f.message);
    if (group) group.push(f);
    else groups.set(f.message, [f]);
  }
  return [...groups].map(([message, items]) => ({ message, findings: items }));
}

/** "-2, -1", or an empty string when the finding is about a whole file. */
export function chunkLabel(f: VerifyFinding): string {
  return f.chunkX === undefined || f.chunkZ === undefined ? '' : `${f.chunkX}, ${f.chunkZ}`;
}

function findingLine(f: VerifyFinding): string {
  const chunk = chunkLabel(f);
  return chunk ? `${f.file} chunk ${chunk}: ${f.message}` : `${f.file}: ${f.message}`;
}

/** The whole result as plain text, for the clipboard or a bug report. */
export function reportText(folder: string, result: VerifyResult): string {
  const lines = [`Cubit world check: ${folder}`, ''];
  const bedrock = result.edition === 'bedrock';
  for (const t of result.tallies) lines.push(bedrock ? `${t.label}: ${t.items} records` : `${t.label}: ${t.files} files, ${t.items} items, ${t.bytes} bytes`);
  if (result.emptyRegions > 0) lines.push(`Empty region files: ${result.emptyRegions}`);
  lines.push(bedrock ? `Sub-chunks decoded and encoded again: ${result.decodedChunks}` : `Chunks decoded by the chunk model: ${result.decodedChunks}`);
  lines.push(`Duration: ${Math.round(result.durationMs)} ms${result.cancelled ? ' (stopped before the end)' : ''}`);
  for (const [title, items] of [
    ['Failures', result.failures],
    ['Warnings', result.warnings],
  ] as const) {
    if (items.length === 0) continue;
    lines.push('', `${title} (${items.length}):`, ...items.map((f) => `  ${findingLine(f)}`));
  }
  lines.push('', result.failures.length === 0 ? 'Every item read and wrote back byte for byte.' : 'Some items cannot be read or written back exactly.');
  return lines.join('\n');
}
