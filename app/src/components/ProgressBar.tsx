/**
 * The one progress bar of the app. `value` runs from 0 to 1; null shows
 * work going on whose length is not known.
 */
export function ProgressBar({ value, label }: { value: number | null; label: string }) {
  if (value === null) {
    return (
      <div className="progress-bar indeterminate" role="progressbar" aria-label={label}>
        <span />
      </div>
    );
  }
  const share = Math.min(1, Math.max(0, value));
  return (
    <div className="progress-bar" role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(share * 100)}>
      <span style={{ width: `${share * 100}%` }} />
    </div>
  );
}
