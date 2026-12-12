/** Filtering and sorting of library entries. Pure functions, no React. */
import type { LibraryEntry, WorldInfo } from '../shared/api';
import { baseName } from './format';

export type SortKey = 'name' | 'version' | 'lastPlayed' | 'size' | 'chunks';
export type SortDirection = 'asc' | 'desc';
export interface Sort {
  key: SortKey;
  direction: SortDirection;
}

/** The direction a column sorts in when first clicked: newest and largest first. */
export const DEFAULT_DIRECTION: Record<SortKey, SortDirection> = {
  name: 'asc',
  version: 'desc',
  lastPlayed: 'desc',
  size: 'desc',
  chunks: 'desc',
};

/** A world's game version as the library names it: Bedrock worlds say so. */
export function versionLabel(w: Pick<WorldInfo, 'edition' | 'version'>): string | undefined {
  if (w.edition === 'bedrock') return `Bedrock ${w.version ?? ''}`.trim();
  return w.version;
}

export function entryName(e: LibraryEntry): string {
  return e.world?.name ?? baseName(e.folder);
}

/** Compares "1.21.11" with "1.9" by number, part by part. */
export function compareVersions(a: string | undefined, b: string | undefined): number {
  if (a === b) return 0;
  if (a === undefined) return -1;
  if (b === undefined) return 1;
  const pa = a.split(/[.\-]/);
  const pb = b.split(/[.\-]/);
  for (let i = 0; i < Math.max(pa.length, pb.length); i += 1) {
    const x = pa[i] ?? '';
    const y = pb[i] ?? '';
    const nx = Number(x);
    const ny = Number(y);
    const diff = Number.isNaN(nx) || Number.isNaN(ny) ? x.localeCompare(y) : nx - ny;
    if (diff !== 0) return diff;
  }
  return 0;
}

const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });

function compare(a: LibraryEntry, b: LibraryEntry, key: SortKey): number {
  switch (key) {
    case 'name':
      return collator.compare(entryName(a), entryName(b));
    case 'version':
      return compareVersions(a.world?.version, b.world?.version);
    case 'lastPlayed':
      return (a.world?.lastPlayed ?? 0) - (b.world?.lastPlayed ?? 0);
    case 'size':
      return (a.world?.sizeBytes ?? 0) - (b.world?.sizeBytes ?? 0);
    case 'chunks':
      return (a.world?.chunks ?? 0) - (b.world?.chunks ?? 0);
  }
}

/** Entries from `source` (or all) whose name, folder or version contains every word of `query`. */
export function visibleEntries(entries: LibraryEntry[], source: string | null, query: string, sort: Sort): LibraryEntry[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const filtered = entries.filter((e) => {
    if (source !== null && e.source !== source) return false;
    const haystack = `${entryName(e)} ${e.folder} ${e.world ? (versionLabel(e.world) ?? '') : ''}`.toLowerCase();
    return words.every((w) => haystack.includes(w));
  });
  const sign = sort.direction === 'asc' ? 1 : -1;
  return filtered.sort((a, b) => sign * compare(a, b, sort.key) || collator.compare(entryName(a), entryName(b)));
}
