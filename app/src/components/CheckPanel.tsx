import { useEffect, useState } from 'react';

import { chunkLabel, groupFindings, itemsChecked, reportText, type CheckState } from '../lib/check';
import { formatBytes, formatCount, formatDuration, formatQuantity } from '../lib/format';
import type { VerifyFinding } from '../shared/api';
import { api } from '../api';
import { Icon } from './Icon';
import { ProgressBar } from './ProgressBar';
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
                          <td>{chunkLabel(f) || 'Whole file'}</td>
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
  if (!check) return null;

  if (check.status === 'running') {
    const share = check.total > 0 ? check.done / check.total : 0;
    return (
      <section className="check" aria-labelledby="check-heading" aria-live="polite">
        <div className="check-head">
          <h3 id="check-heading">Check</h3>
          <button className="button quiet" onClick={onCancel}>
            Cancel
          </button>
        </div>
        <span>
          Checking file {formatCount(check.done)} of {check.total > 0 ? formatCount(check.total) : '...'}
        </span>
        <ProgressBar value={share} label="Checking" />
      </section>
    );
  }

  if (check.status === 'error') {
    return (
      <section className="check" aria-labelledby="check-heading">
        <div className="check-head">
          <h3 id="check-heading">Check</h3>
        </div>
        <p className="check-verdict failed selectable" role="alert">
          <Icon name="warning" />
          <span>The check could not run: {check.message}</span>
        </p>
      </section>
    );
  }

  const r = check.result;
  const bedrock = r.edition === 'bedrock';
  const exact = r.failures.length === 0;
  const checked = formatCount(itemsChecked(r));
  return (
    <section className="check" aria-labelledby="check-heading" aria-live="polite">
      <div className="check-head">
        <h3 id="check-heading">Check</h3>
        <CopyReport text={reportText(folder, r)} />
      </div>
      <p className={`check-verdict ${exact ? 'passed' : 'failed'}`}>
        <Icon name={exact ? 'check' : 'warning'} />
        <span>
          {r.cancelled ? `${checked} checked before you stopped the check. ` : bedrock ? `${checked} records of the world's database checked. ` : `${checked} chunks and files checked. `}
          {exact ? 'Every one comes back exactly.' : `${formatCount(r.failures.length)} can't be written back exactly.`}
        </span>
      </p>
      <table className="check-tallies">
        <thead>
          <tr>
            <th scope="col">Kind</th>
            {!bedrock && <th scope="col">Files</th>}
            <th scope="col">{bedrock ? 'Records' : 'Items'}</th>
            {!bedrock && <th scope="col">Data</th>}
          </tr>
        </thead>
        <tbody>
          {r.tallies.map((t) => (
            <tr key={t.label}>
              <th scope="row">{t.label}</th>
              {!bedrock && <td>{formatCount(t.files)}</td>}
              <td>{formatCount(t.items)}</td>
              {!bedrock && <td>{formatBytes(t.bytes)}</td>}
            </tr>
          ))}
        </tbody>
      </table>
      <p className="check-meta">
        {bedrock
          ? `${formatQuantity(r.decodedChunks, 'sub-chunk')} decoded into blocks and encoded again from Cubit's model alone.`
          : `${formatQuantity(r.decodedChunks, 'chunk')} decoded into blocks, biomes and entities.`}
        Took {formatDuration(r.durationMs)}
        {r.emptyRegions > 0 && `. ${formatQuantity(r.emptyRegions, 'empty region file')}, as the game leaves them`}.
      </p>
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
