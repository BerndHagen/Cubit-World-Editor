/** Formatting for numbers, sizes and dates shown in the interface. */

// Numbers and dates follow the system's regional format, as Explorer and
// Finder do. Relative times are words, so they use the interface language.
const numberFormat = new Intl.NumberFormat();
const oneDecimal = new Intl.NumberFormat(undefined, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
const noDecimals = new Intl.NumberFormat(undefined, { maximumFractionDigits: 0 });
const relativeFormat = new Intl.RelativeTimeFormat('en', { numeric: 'auto' });
const dateFormat = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' });

export function formatCount(n: number): string {
  return numberFormat.format(n);
}

export function formatBytes(bytes: number): string {
  if (bytes < 1000) return `${noDecimals.format(bytes)} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let value = bytes / 1000;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  return `${(value >= 100 ? noDecimals : oneDecimal).format(value)} ${units[unit]}`;
}

const STEPS: [Intl.RelativeTimeFormatUnit, number][] = [
  ['year', 365 * 24 * 3600],
  ['month', 30 * 24 * 3600],
  ['week', 7 * 24 * 3600],
  ['day', 24 * 3600],
  ['hour', 3600],
  ['minute', 60],
];

/** "2 days ago", "yesterday", "just now". */
export function formatRelative(ms: number, now = Date.now()): string {
  const seconds = (ms - now) / 1000;
  for (const [unit, size] of STEPS) {
    if (Math.abs(seconds) >= size) return relativeFormat.format(Math.round(seconds / size), unit);
  }
  return 'just now';
}

export function formatDate(ms: number): string {
  return dateFormat.format(new Date(ms));
}

export function formatDuration(ms: number): string {
  return ms < 1000 ? `${noDecimals.format(ms)} ms` : `${oneDecimal.format(ms / 1000)} s`;
}

/** "1 world", "2 worlds": a count with the noun in singular or plural. */
export function formatQuantity(n: number, singular: string, plural = `${singular}s`): string {
  return `${formatCount(n)} ${n === 1 ? singular : plural}`;
}

/** The last part of a path, for labels. */
export function baseName(p: string): string {
  const parts = p.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? p;
}
