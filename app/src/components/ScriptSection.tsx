import { useState } from 'react';

import { api } from '../api';
import { NEW_SCRIPT, scriptTitle, settingDecimals, settingValue } from '../lib/scripts';
import type { ScriptSetting } from '../shared/api';
import type { IconSheet } from '../view/icons';
import { BlockIcon } from './BlockPalette';
import { NumberField } from './NumberField';
import { ScriptEditor, type ScriptDraft } from './ScriptEditor';
import type { Scripts } from './useScripts';
import './ScriptSection.css';

interface Props {
  scripts: Scripts;
  biomes: readonly string[];
  sheet: IconSheet | null;
}

const blockId = (text: string) => {
  const name = text.split(',')[0]!.trim().replace(/^\d+(%|\s+)/, '').replace(/\[.*$/, '');
  return !name || name.includes(':') ? name : `minecraft:${name}`;
};

/** The Script mode: which script, what it asks for, and what it printed. */
export function ScriptSection({ scripts, biomes, sheet }: Props) {
  const [draft, setDraft] = useState<ScriptDraft | null>(null);
  const { chosen, values } = scripts;
  const random = chosen !== null && /\bMath\s*\.\s*random\b/.test(chosen.source);
  const edit = (line: number | null) => {
    if (chosen) setDraft({ name: chosen.own ? chosen.file : scripts.freeName(chosen.file), source: chosen.source, file: chosen.own ? chosen.file : null, line });
  };

  const field = (s: ScriptSetting) => {
    const value = settingValue(s, values);
    const set = (v: string) => scripts.setValue(s.key, v);
    if (s.kind === 'yesno') {
      return (
        <label key={s.key} className="checkbox">
          <input type="checkbox" checked={value === 'yes'} onChange={(e) => set(e.target.checked ? 'yes' : 'no')} />
          {s.label}
        </label>
      );
    }
    if (s.kind === 'number' || s.kind === 'integer') {
      return (
        <div key={s.key} className="edit-field-row">
          <span>{s.label}</span>
          <NumberField label={s.label} value={Number(value)} decimals={settingDecimals(s)} {...(s.least !== null ? { min: s.least } : {})} {...(s.most !== null ? { max: s.most } : {})} onCommit={(n) => set(String(n))} />
        </div>
      );
    }
    const id = `script-setting-${s.key}`;
    const blocks = s.kind === 'block' || s.kind === 'blocks';
    return (
      <div key={s.key} className="script-field">
        <label htmlFor={id}>{s.label}</label>
        {s.kind === 'choice' ? (
          <select id={id} className="select" value={value} onChange={(e) => set(e.target.value)}>
            {s.choices.map((c) => (
              <option key={c} value={c}>
                {c}
              </option>
            ))}
          </select>
        ) : (
          <div className={`script-text${blocks && scripts.active === s.key ? ' active' : ''}${blocks ? ' blocks' : ''}`}>
            {blocks && <BlockIcon id={blockId(value)} sheet={sheet} size={22} />}
            <input id={id} className="edit-block mono" value={value} spellCheck={false} list={s.kind === 'biome' ? 'script-biomes' : undefined} onFocus={() => blocks && scripts.setActive(s.key)} onChange={(e) => set(e.target.value)} />
          </div>
        )}
      </div>
    );
  };

  return (
    <>
      <section className="edit-section" aria-labelledby="edit-script">
        <div className="edit-section-head">
          <h3 id="edit-script">Script</h3>
          <button className="link-button edit-link" onClick={() => setDraft({ name: scripts.freeName('my script'), source: NEW_SCRIPT, file: null, line: null })}>
            New
          </button>
        </div>
        <select className="select edit-wide" aria-labelledby="edit-script" value={chosen?.id ?? ''} onChange={(e) => scripts.choose(e.target.value)}>
          <optgroup label="With Cubit">
            {scripts.samples.map((s) => (
              <option key={s.id} value={s.id}>
                {scriptTitle(s)}
              </option>
            ))}
          </optgroup>
          {scripts.own.length > 0 && (
            <optgroup label="Yours">
              {scripts.own.map((s) => (
                <option key={s.id} value={s.id}>
                  {scriptTitle(s)}
                </option>
              ))}
            </optgroup>
          )}
        </select>
        {chosen?.info.about && <p className="edit-meta">{chosen.info.about}</p>}
        <div className="script-links">
          <button className="link-button" disabled={!chosen} onClick={() => edit(null)} title={chosen && !chosen.own ? "Opens a copy: the scripts that come with Cubit stay as they are" : 'Opens the script to change it'}>
            {chosen && !chosen.own ? 'Edit a copy' : 'Edit'}
          </button>
          <button className="link-button" onClick={() => void api.scripts.openFolder().catch(() => {})} title="Where your scripts are kept: put .js files for Cubit in it and they are listed here">
            Open folder
          </button>
          <button className="link-button" onClick={() => void api.scripts.help()} title="What a script can ask of the world, in the browser">
            Guide
          </button>
        </div>
        {scripts.failedLine !== null && (
          <button className="link-button edit-link script-again" onClick={() => edit(scripts.failedLine)}>
            Go to line {scripts.failedLine}, where it stopped
          </button>
        )}
        {scripts.folderProblem && <p className="edit-error">{scripts.folderProblem}</p>}
      </section>
      {chosen && (chosen.info.settings.length > 0 || random) && (
        <section className="edit-section" aria-labelledby="edit-script-settings">
          <div className="edit-section-head">
            <h3 id="edit-script-settings">Settings</h3>
          </div>
          <div className="script-fields">{chosen.info.settings.map(field)}</div>
          <datalist id="script-biomes">
            {biomes.map((b) => (
              <option key={b} value={b.replace(/^minecraft:/, '')} />
            ))}
          </datalist>
          {random && (
            <button className="link-button edit-link script-again" title="A script run again makes the same, so Apply does what Preview counted. This gives it other random numbers." onClick={scripts.drawAgain}>
              Draw other random numbers
            </button>
          )}
        </section>
      )}
      {scripts.printed && scripts.printed.length > 0 && (
        <section className="edit-section" aria-labelledby="edit-script-printed">
          <div className="edit-section-head">
            <h3 id="edit-script-printed">Printed</h3>
            <span className="edit-head-links">
              <button className="link-button edit-link" onClick={() => void api.copyText(scripts.printed!.join('\n'))}>
                Copy
              </button>
            </span>
          </div>
          <pre className="script-printed mono" tabIndex={0}>
            {scripts.printed.join('\n')}
          </pre>
        </section>
      )}
      {draft && <ScriptEditor draft={draft} onSave={scripts.save} onClose={() => setDraft(null)} />}
    </>
  );
}
