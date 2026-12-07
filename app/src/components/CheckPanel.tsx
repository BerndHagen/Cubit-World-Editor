import { useEffect, useState } from 'react';

import { chunkLabel, groupFindings, itemsChecked, reportText, type CheckState } from '../lib/check';
import { formatBytes, formatCount, formatDuration, formatQuantity } from '../lib/format';
import type { VerifyFinding } from '../shared/api';
import { api } from '../api';
import { Icon } from './Icon';
import './CheckPanel.css';

/** Rows drawn per section; the copied report always holds every finding. */
const MAX_SHOWN = 500;

interface FindingsProps {
  title: string;
  /** One sentence on what these findings mean for the world. */
  note: string;
  findings: VerifyFinding[];
  tone: 'warning' | 'danger';
}

/** A section of findings, grouped by message, with the file and chunk of each. */
function Findings({ title, note, findings, tone }: FindingsProps) {
  const [open, setOpen] = useState(tone === 'danger');
  if (findings.length === 0) return null;
  let budget = MAX_SHOWN;
  return (
    <div className={`findings ${tone}`}>
      <button className="findings-toggle" aria-expanded={open} onClick={() => setOpen(!open)}>
        <Icon name="chevron" size={12} />
        <Icon name="warning" />
        <span>
          {formatCount(findings.length)} {title}
        </span>
      </button>
      {open && (
        <div className="findings-body">
          <p className="findings-note">{note}</p>
          {groupFindings(findings).map((group) => {
            const shown = group.findings.slice(0, Math.max(budget, 0));
            budget -= shown.length;
            const hidden = group.findings.length - shown.length;
            return (
              <section key={group.message} className="findings-group">
                <h4 className="selectable">
                  <span className="findings-message">{group.message}</span>
                  {group.findings.length > 1 && <span className="findings-count">{formatCount(group.findings.length)}</span>}
                </h4>
                {shown.length > 0 && (
                  <table className="findings-table selectable">
                    <thead>
                      <tr>
                        <th scope="col">File</th>
                        <th scope="col">Chunk</th>
                      </tr>
                    </thead>
                    <tbody>
                      {shown.map((f, i) => (
                        <tr key={`${f.file}|${chunkLabel(f)}|${i}`}>
                          <td className="mono" title={f.file}>
                            {f.file}
                          </td>
                          <td className="mono">{chunkLabel(f) || 'Whole file'}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                )}
                {hidden > 0 && <p className="findings-more">{formatCount(hidden)} more in the copied report.</p>}
              </section>
            );
          })}
        </div>
      )}
    </div>
  );
}

function CopyReport({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(timer);
  }, [copied]);
  return (
    <button className="button quiet" onClick={() => void api.copyText(text).then(() => setCopied(true))}>
      <Icon name={copied ? 'check' : 'copy'} />
      {copied ? 'Copied' : 'Copy report'}
    </button>
  );
}

interface Props {
  folder: string;
  check: CheckState | undefined;
  onCancel(): void;
}

/** What "Check world" does, its progress and its result. */
export function CheckPanel({ folder, check, onCancel }: Props) {
  if (!check) {
    return (
      <p className="check-intro">
        Check world reads every chunk and data file and confirms that Cubit writes each one back exactly as it was.
        The world itself is not changed.
      </p>
    );
  }

  if (check.status === 'running') {
    const share = check.total > 0 ? check.done / check.total : 0;
    return (
      <section className="check" aria-live="polite">
        <div className="check-progress-row">
          <span>
            Checking file {formatCount(check.done)} of {check.total > 0 ? formatCount(check.total) : '...'}
          </span>
          <button className="button quiet" onClick={onCancel}>
            Cancel
          </button>
        </div>
        <div className="check-bar" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(share * 100)}>
          <span style={{ width: `${share * 100}%` }} />
        </div>
      </section>
    );
  }

  if (check.status === 'error') {
    return (
      <section className="check check-failed" role="alert">
        <strong>The check could not run.</strong>
        <span className="selectable">{check.message}</span>
      </section>
    );
  }

  const r = check.result;
  const exact = r.failures.length === 0;
  return (
    <section className={`check ${exact ? 'check-passed' : 'check-failed'}`} aria-live="polite">
      <div className="check-headline">
        <p className="check-count">
          <span className="check-number">{formatCount(itemsChecked(r))}</span>
          {r.cancelled ? 'checked before you stopped the check' : 'chunks and files checked'}
        </p>
        <strong className="check-verdict">
          <Icon name={exact ? 'check' : 'warning'} />
          {exact ? 'Every one comes back exactly.' : `${formatCount(r.failures.length)} can't be written back exactly.`}
        </strong>
      </div>
      <table className="check-tallies">
        <thead>
          <tr>
            <th scope="col">Kind</th>
            <th scope="col">Files</th>
            <th scope="col">Items</th>
            <th scope="col">Data</th>
          </tr>
        </thead>
        <tbody>
          {r.tallies.map((t) => (
            <tr key={t.label}>
              <th scope="row">{t.label}</th>
              <td>{formatCount(t.files)}</td>
              <td>{formatCount(t.items)}</td>
              <td>{formatBytes(t.bytes)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="check-meta">
        {formatQuantity(r.decodedChunks, 'chunk')} decoded into blocks, biomes and entities.
        Took {formatDuration(r.durationMs)}
        {r.emptyRegions > 0 && `. ${formatQuantity(r.emptyRegions, 'empty region file')}, as the game leaves them`}.
      </p>
      <div className="check-footer">
        <CopyReport text={reportText(folder, r)} />
      </div>
      <Findings
        title={r.failures.length === 1 ? 'failure' : 'failures'}
        note="Cubit can't read these, or can't write them back exactly as they are stored."
        findings={r.failures}
        tone="danger"
      />
      <Findings
        title={r.warnings.length === 1 ? 'warning' : 'warnings'}
        note="The game reads these the same way Cubit does, and Cubit keeps them unchanged."
        findings={r.warnings}
        tone="warning"
      />
    </section>
  );
}
