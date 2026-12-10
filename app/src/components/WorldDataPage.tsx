/**
 * World data: everything in a world that is not blocks, as one page of its
 * own. Sections down the left, the section in the middle, and on the right
 * every edit waiting to be saved, each with Undo. Nothing is written until
 * Save, which backs the world up first and refuses while the game has the
 * world open.
 */
import { useCallback, useEffect, useMemo, useState } from 'react';

import { api } from '../api';
import { baseName, formatDate } from '../lib/format';
import {
  clockOf,
  DIFFICULTIES,
  editKey,
  facingOf,
  GAME_MODES,
  offDefault,
  ruleGroups,
  ruleName,
  ruleValue,
  sameValue,
  settingValue,
  spawnOf,
  ticksText,
  withEdit,
  withoutEdit,
  type Pending,
  type PendingEdit,
  type Spawn,
} from '../lib/worldData';
import type { DataRule, DataValue, WorldData, WorldInfo } from '../shared/api';
import { ConfirmDialog } from './ConfirmDialog';
import { Icon } from './Icon';
import { NumberField } from './NumberField';
import './WorldDataPage.css';

type Section = 'general' | 'rules';

interface Props {
  folder: string;
  world: WorldInfo;
  /** What Back returns to, such as "Library" or "World". */
  backLabel: string;
  onClose(): void;
  /** Shows the world spawn in the 3D view; absent when the page was opened from the library. */
  onShowSpawn?(spawn: Spawn): void;
  /**
   * Set when the page lives over the world view: Back only hides it and the
   * changes stay for later, the view's toolbar counting them. Hidden, it
   * takes no keys.
   */
  hidden?: boolean;
  /** The number of changes not saved, after each change. */
  onPendingChange?(count: number): void;
  /** The world's data changed on disk. */
  onSaved?(): void;
  /** The world's data as read, after each read: the world view marks the spawn from it. */
  onData?(data: WorldData): void;
}

const SETTING_LABEL: Record<string, string> = {
  name: 'Name',
  game_mode: 'Game mode',
  allow_commands: 'Commands',
  difficulty: 'Difficulty',
  hardcore: 'Hardcore',
  difficulty_locked: 'Difficulty locked',
  spawn_x: 'Spawn X',
  spawn_y: 'Spawn Y',
  spawn_z: 'Spawn Z',
  spawn_angle: 'Spawn facing',
  day_time: 'Time of day',
  raining: 'Raining',
  thundering: 'Thundering',
  rain_time: 'Rain starts in',
  thunder_time: 'Thunder starts in',
  clear_weather_time: 'Clear for',
  trader_chance: 'Wandering trader chance',
  trader_delay: 'Wandering trader next try',
};

const title = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/** A value as the list of changes names it. */
function shown(key: string, v: DataValue): string {
  if (key === 'game_mode') return GAME_MODES[Number(v.value)] ?? v.value;
  if (key === 'difficulty') return title(v.value);
  if (key === 'day_time') return `${clockOf(Number(v.value)).text} (${v.value})`;
  if (v.kind === 'bool') return v.value === 'true' ? 'On' : 'Off';
  return v.value;
}

export function WorldDataPage({ folder, world, backLabel, onClose, onShowSpawn, onSaved, onData, hidden = false, onPendingChange }: Props) {
  const [data, setData] = useState<WorldData | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [section, setSection] = useState<Section>('general');
  const [pending, setPending] = useState<Pending>({});
  const [filter, setFilter] = useState('');
  const [changedOnly, setChangedOnly] = useState(false);
  const [saving, setSaving] = useState(false);
  const [notice, setNotice] = useState<{ text: string; error: boolean } | null>(null);
  const [confirmLeave, setConfirmLeave] = useState(false);

  const load = useCallback(() => {
    setLoadError(null);
    api.world.data(folder).then(
      (d) => {
        setData(d);
        onData?.(d);
      },
      (e: Error) => setLoadError(e.message),
    );
    // onData is the caller's; reading again when it changes would loop.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [folder]);
  useEffect(load, [load]);

  const edits = Object.values(pending);
  const count = edits.length;
  useEffect(() => onPendingChange?.(count), [count, onPendingChange]);
  // Over the world view, Back keeps the changes; on its own, it asks first.
  const keeps = onPendingChange !== undefined;

  const setSetting = (key: string, value: DataValue) => {
    if (!data) return;
    const s = data.settings.find((x) => x.key === key);
    if (!s || !s.editable) return;
    setNotice(null);
    setPending((p) => withEdit(p, { target: 'setting', key, value, from: s.value, label: SETTING_LABEL[key] ?? key, section: 'general', file: s.file }));
  };
  const setRule = (rule: DataRule, value: DataValue) => {
    if (!data) return;
    setNotice(null);
    setPending((p) => withEdit(p, { target: 'rule', key: rule.id, value, from: rule.value, label: ruleName(rule), section: 'rules', file: data.rulesFile }));
  };

  const save = async () => {
    if (count === 0 || saving) return;
    setSaving(true);
    setNotice(null);
    try {
      const r = await api.world.saveData(
        folder,
        edits.map((e) => ({ target: e.target, key: e.key, value: e.value })),
      );
      setPending({});
      load();
      onSaved?.();
      setNotice({ text: `Saved ${r.edits} ${r.edits === 1 ? 'change' : 'changes'} into the world. A backup was taken first.`, error: false });
    } catch (e) {
      setNotice({ text: `Not saved: ${(e as Error).message}`, error: true });
    } finally {
      setSaving(false);
    }
  };

  const leave = () => (count > 0 && !keeps ? setConfirmLeave(true) : onClose());

  // Ctrl+S saves while the page is shown.
  useEffect(() => {
    if (hidden) return;
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
        e.preventDefault();
        void save();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  const changedIn = (s: Section) => edits.filter((e) => e.section === s).length;

  return (
    <div className="world-data" hidden={hidden}>
      <div className="world-data-toolbar">
        <button className="button quiet" onClick={leave}>
          <Icon name="arrowLeft" />
          {backLabel}
        </button>
        <span className="world-data-name" title={world.name}>
          {world.name}
        </span>
        {world.version && <span className="badge">{world.version}</span>}
        <span className="world-data-spacer" />
        {count > 0 && <span className="badge warning">{count === 1 ? '1 change not saved' : `${count} changes not saved`}</span>}
        <button className="button" disabled={count === 0 || saving} onClick={() => setPending({})}>
          <Icon name="trash" />
          Discard
        </button>
        <button className="button primary" disabled={count === 0 || saving} onClick={() => void save()} title="Ctrl+S">
          <Icon name="save" />
          {saving ? 'Saving...' : 'Save'}
        </button>
      </div>
      <div className="world-data-body">
        <nav className="world-data-rail" aria-label="World data">
          <div className="world-data-group">World</div>
          {(['general', 'rules'] as const).map((s) => (
            <button key={s} className={`world-data-link${section === s ? ' active' : ''}`} aria-current={section === s ? 'page' : undefined} onClick={() => setSection(s)}>
              <span>{s === 'general' ? 'General' : 'Game rules'}</span>
              {changedIn(s) > 0 ? (
                <span className="world-data-changed">{changedIn(s) === 1 ? '1 change' : `${changedIn(s)} changes`}</span>
              ) : s === 'rules' && data ? (
                <span className="world-data-count">{data.rules.length}</span>
              ) : null}
            </button>
          ))}
        </nav>
        <main className="world-data-content">
          {loadError ? (
            <p className="world-data-error" role="alert">
              The world's data could not be read: {loadError}
            </p>
          ) : !data ? (
            <p className="world-data-muted">Reading the world's data...</p>
          ) : section === 'general' ? (
            <General data={data} world={world} folder={folder} pending={pending} onSet={setSetting} onShowSpawn={onShowSpawn} />
          ) : (
            <Rules data={data} pending={pending} filter={filter} onFilter={setFilter} changedOnly={changedOnly} onChangedOnly={setChangedOnly} onSet={setRule} />
          )}
        </main>
        <aside className="world-data-changes" aria-label="Changes not saved">
          <h2>Changes not saved</h2>
          <p className="world-data-muted">Written into the world when you save, after a backup.</p>
          {count === 0 ? (
            <p className="world-data-none">Nothing changed yet.</p>
          ) : (
            <ul className="world-data-list">
              {edits.map((e) => (
                <li key={editKey(e.target, e.key)}>
                  <div>
                    <span className="world-data-what">{e.label}</span>
                    <span className="world-data-from">
                      {shown(e.key, e.from)} to <b>{shown(e.key, e.value)}</b>
                    </span>
                    <span className="world-data-file">
                      {e.section === 'general' ? 'General' : 'Game rules'}, {e.file}
                    </span>
                  </div>
                  <button className="link-button" aria-label={`Undo ${e.label}`} onClick={() => setPending((p) => withoutEdit(p, e.target, e.key))}>
                    Undo
                  </button>
                </li>
              ))}
            </ul>
          )}
          {notice && (
            <p className={notice.error ? 'world-data-error' : 'world-data-saved'} role={notice.error ? 'alert' : 'status'}>
              {notice.text}
            </p>
          )}
          <div className="world-data-foot">
            <span>Saving waits while the game has the world open.</span>
            <span>The backup keeps the world as it was; the world's backups in the library can put it back.</span>
          </div>
        </aside>
      </div>
      {confirmLeave && (
        <ConfirmDialog title="Discard the changes?" confirm="Discard and go back" danger onConfirm={onClose} onCancel={() => setConfirmLeave(false)}>
          {count === 1 ? 'One change to the world data is' : `${count} changes to the world data are`} not saved. Going back drops {count === 1 ? 'it' : 'them'}; the world stays as it is.
        </ConfirmDialog>
      )}
    </div>
  );
}

// ----- General -----------------------------------------------------------------

interface GeneralProps {
  data: WorldData;
  world: WorldInfo;
  folder: string;
  pending: Pending;
  onSet(key: string, value: DataValue): void;
  onShowSpawn?: ((spawn: Spawn) => void) | undefined;
}

function General({ data, world, folder, pending, onSet, onShowSpawn }: GeneralProps) {
  const value = (key: string) => settingValue(data, pending, key);
  const has = (key: string) => data.settings.some((s) => s.key === key);
  const changed = (key: string) => !!pending[editKey('setting', key)];
  const was = (key: string) => {
    const e: PendingEdit | undefined = pending[editKey('setting', key)];
    return e ? <span className="world-data-was">was {shown(key, e.from)}</span> : null;
  };
  const num = (key: string) => Number(value(key)?.value ?? 0);
  const int = (key: string, v: number) => onSet(key, { kind: value(key)?.kind === 'float' ? 'float' : 'int', value: String(v) });
  const bool = (key: string, on: boolean) => onSet(key, { kind: 'bool', value: on ? 'true' : 'false' });
  const check = (key: string, label: string) =>
    has(key) && (
      <>
        <span className="world-data-k">{SETTING_LABEL[key]}</span>
        <label className={`checkbox${changed(key) ? ' world-data-changed-field' : ''}`}>
          <input type="checkbox" checked={value(key)?.value === 'true'} onChange={(e) => bool(key, e.target.checked)} />
          {label}
          {was(key)}
        </label>
      </>
    );
  const field = (key: string, unit: string, min = 0, max = 2_000_000_000) =>
    has(key) && (
      <>
        <span className="world-data-k">{SETTING_LABEL[key]}</span>
        <div className="world-data-inline">
          <span className={changed(key) ? 'world-data-changed-field' : ''}>
            <NumberField label={SETTING_LABEL[key] ?? key} value={num(key)} min={min} max={max} onCommit={(v) => int(key, v)} />
          </span>
          <span className="world-data-muted">{unit}</span>
          {was(key)}
        </div>
      </>
    );

  const raining = value('raining')?.value === 'true';
  const thundering = value('thundering')?.value === 'true';
  const weather = thundering && raining ? 'thunder' : raining ? 'rain' : 'clear';
  const setWeather = (w: 'clear' | 'rain' | 'thunder') => {
    bool('raining', w !== 'clear');
    if (has('thundering')) bool('thundering', w === 'thunder');
  };
  const advance = data.rules.find((r) => r.id === 'doDaylightCycle' || r.id === 'minecraft:advance_time');
  const seed = data.settings.find((s) => s.key === 'seed');
  const lastPlayed = Number(data.settings.find((s) => s.key === 'last_played')?.value.value ?? 0);
  const gameTime = data.settings.find((s) => s.key === 'game_time');
  const spawn = spawnOf(data, pending);

  const playing = (
    <section className="world-data-card" aria-labelledby="wd-play">
      <h2 id="wd-play">Playing</h2>
      <div className="world-data-rows">
        {has('game_mode') && (
          <>
            <span className="world-data-k">Game mode</span>
            <div className="world-data-inline">
              <div className={`segmented${changed('game_mode') ? ' world-data-changed-field' : ''}`} role="radiogroup" aria-label="Game mode">
                {GAME_MODES.map((m, i) => (
                  <button key={m} role="radio" aria-checked={num('game_mode') === i} className={num('game_mode') === i ? 'active' : ''} onClick={() => onSet('game_mode', { kind: 'int', value: String(i) })}>
                    {m}
                  </button>
                ))}
              </div>
              {was('game_mode')}
            </div>
          </>
        )}
        {has('difficulty') && (
          <>
            <span className="world-data-k">Difficulty</span>
            <div className="world-data-inline">
              <div className={`segmented${changed('difficulty') ? ' world-data-changed-field' : ''}`} role="radiogroup" aria-label="Difficulty">
                {DIFFICULTIES.map((d) => (
                  <button key={d} role="radio" aria-checked={value('difficulty')?.value === d} className={value('difficulty')?.value === d ? 'active' : ''} onClick={() => onSet('difficulty', { kind: 'text', value: d })}>
                    {title(d)}
                  </button>
                ))}
              </div>
              {was('difficulty')}
            </div>
          </>
        )}
        {check('hardcore', 'Players have one life')}
        {check('difficulty_locked', 'Players cannot change it')}
        {check('allow_commands', 'Allowed (cheats)')}
      </div>
      {has('difficulty') && <p className="world-data-note">A server takes its game mode and difficulty from server.properties instead.</p>}
    </section>
  );

  const trader = (has('trader_chance') || has('trader_delay')) && (
    <section className="world-data-card" aria-labelledby="wd-trader">
      <h2 id="wd-trader">Wandering trader</h2>
      <div className="world-data-rows">
        {field('trader_delay', `ticks, ${ticksText(num('trader_delay'))} of play`)}
        {field('trader_chance', 'percent, up by 25 after each miss, to 75', 0, 100)}
      </div>
    </section>
  );

  const theWorld = (
    <section className="world-data-card" aria-labelledby="wd-world">
      <h2 id="wd-world">The world</h2>
      <div className="world-data-rows">
        {has('name') && (
          <>
            <label className="world-data-k" htmlFor="wd-name">
              Name
            </label>
            <div className="world-data-inline">
              <div className={`field world-data-name-field${changed('name') ? ' world-data-changed-field' : ''}`}>
                <input id="wd-name" value={value('name')?.value ?? ''} maxLength={100} onChange={(e) => onSet('name', { kind: 'text', value: e.target.value })} />
              </div>
              {was('name')}
            </div>
          </>
        )}
        <span className="world-data-k">Folder</span>
        <span className="mono world-data-soft" title={folder}>
          {baseName(folder)}
        </span>
        <span className="world-data-k">Saved by</span>
        <span>
          {world.version ? `Minecraft ${world.version}` : 'Unknown version'}, data version {data.dataVersion}
        </span>
        {lastPlayed > 0 && (
          <>
            <span className="world-data-k">Last played</span>
            <span>{formatDate(lastPlayed)}</span>
          </>
        )}
        {gameTime && (
          <>
            <span className="world-data-k">Played for</span>
            <span>
              {ticksText(Number(gameTime.value.value))} <span className="world-data-muted">({gameTime.value.value} ticks)</span>
            </span>
          </>
        )}
        {seed && (
          <>
            <span className="world-data-k">Seed</span>
            <div className="world-data-stack">
              <span className="mono world-data-soft">{seed.value.value}</span>
              <span className="world-data-note">Shown only: a new seed would make new chunks that meet the old ones at a seam.</span>
            </div>
          </>
        )}
      </div>
    </section>
  );

  const spawnCard = has('spawn_x') && (
    <section className="world-data-card" aria-labelledby="wd-spawn">
      <h2 id="wd-spawn">
        World spawn
        {onShowSpawn && spawn && (
          <button className="link-button" onClick={() => onShowSpawn(spawn)} title="Closes this page and marks the spawn in the view; the changes stay">
            Show in view
          </button>
        )}
      </h2>
      <div className="world-data-rows">
        <span className="world-data-k">Position</span>
        <div className="world-data-inline">
          {(['spawn_x', 'spawn_y', 'spawn_z'] as const).map((k, i) => (
            <span key={k} className="world-data-inline">
              <span className="world-data-muted">{'XYZ'[i]}</span>
              <span className={changed(k) ? 'world-data-changed-field' : ''}>
                <NumberField label={SETTING_LABEL[k]!} value={num(k)} min={-30_000_000} max={30_000_000} onCommit={(v) => int(k, v)} />
              </span>
            </span>
          ))}
        </div>
        {has('spawn_angle') && (
          <>
            <span className="world-data-k">Facing</span>
            <div className="world-data-inline">
              <span className={changed('spawn_angle') ? 'world-data-changed-field' : ''}>
                <NumberField label="Spawn facing" value={Math.round(num('spawn_angle'))} min={-360} max={360} onCommit={(v) => onSet('spawn_angle', { kind: 'float', value: String(v) })} />
              </span>
              <span className="world-data-muted">degrees, {facingOf(num('spawn_angle'))}</span>
            </div>
          </>
        )}
        {has('spawn_dimension') && (
          <>
            <span className="world-data-k">Dimension</span>
            <span>{(value('spawn_dimension')?.value ?? '').replace(/^minecraft:/, '').replace(/_/g, ' ')}</span>
          </>
        )}
      </div>
    </section>
  );

  const clock = clockOf(num('day_time'));
  const time = (has('day_time') || has('raining')) && (
    <section className="world-data-card" aria-labelledby="wd-time">
      <h2 id="wd-time">Time and weather</h2>
      <div className="world-data-rows world-data-rows-two">
        {has('day_time') && (
          <>
            <span className="world-data-k">Time of day</span>
            <div className="world-data-inline">
              <span className={changed('day_time') ? 'world-data-changed-field' : ''}>
                <NumberField label="Time of day" value={num('day_time')} min={0} max={Number.MAX_SAFE_INTEGER} onCommit={(v) => int('day_time', v)} />
              </span>
              <span className="world-data-muted">
                {clock.text} on day {clock.day}; noon is 6000
              </span>
            </div>
          </>
        )}
        {has('raining') && (
          <>
            <span className="world-data-k">Weather</span>
            <div className={`segmented${changed('raining') || changed('thundering') ? ' world-data-changed-field' : ''}`} role="radiogroup" aria-label="Weather">
              {(['clear', 'rain', 'thunder'] as const).map((w) => (
                <button key={w} role="radio" aria-checked={weather === w} className={weather === w ? 'active' : ''} onClick={() => setWeather(w)}>
                  {title(w)}
                </button>
              ))}
            </div>
          </>
        )}
        {advance && (
          <>
            <span className="world-data-k">Time runs</span>
            <span className="world-data-muted">{ruleValue(advance, pending).value === 'true' ? 'Yes' : 'No'}: the game rule {ruleName(advance)} is {ruleValue(advance, pending).value === 'true' ? 'on' : 'off'}</span>
          </>
        )}
        {field('rain_time', `ticks, ${ticksText(num('rain_time'))} of play`)}
        {field('thunder_time', `ticks, ${ticksText(num('thunder_time'))} of play`)}
      </div>
    </section>
  );

  return (
    <>
      <div className="world-data-head">
        <h1>General</h1>
        <p className="world-data-muted">How the world is played, the world itself, its spawn, its time and weather.</p>
      </div>
      {/* Two columns that stack on their own, their bottoms level: no hole under a shorter card. */}
      <div className="world-data-columns">
        <div className="world-data-stack-col">
          {playing}
          {trader}
        </div>
        <div className="world-data-stack-col">
          {theWorld}
          {spawnCard}
        </div>
      </div>
      {time}
    </>
  );
}

// ----- Game rules --------------------------------------------------------------

interface RulesProps {
  data: WorldData;
  pending: Pending;
  filter: string;
  onFilter(text: string): void;
  changedOnly: boolean;
  onChangedOnly(on: boolean): void;
  onSet(rule: DataRule, value: DataValue): void;
}

function Rules({ data, pending, filter, onFilter, changedOnly, onChangedOnly, onSet }: RulesProps) {
  const groups = useMemo(() => ruleGroups(data, pending, filter, changedOnly), [data, pending, filter, changedOnly]);
  const offCount = data.rules.filter((r) => offDefault(r, ruleValue(r, pending))).length;
  return (
    <>
      <div className="world-data-head">
        <h1>Game rules</h1>
        <p className="world-data-muted">
          The {data.rules.length} rules of this version, in the game's own groups. Kept in {data.rulesFile}.
        </p>
      </div>
      <div className="world-data-inline world-data-filters">
        <label className="field world-data-filter">
          <Icon name="search" />
          <input value={filter} placeholder="Filter rules: name, id or what they do" aria-label="Filter rules" onChange={(e) => onFilter(e.target.value)} />
        </label>
        <div className="segmented" role="radiogroup" aria-label="Show rules">
          <button role="radio" aria-checked={!changedOnly} className={!changedOnly ? 'active' : ''} onClick={() => onChangedOnly(false)}>
            All {data.rules.length}
          </button>
          <button role="radio" aria-checked={changedOnly} className={changedOnly ? 'active' : ''} onClick={() => onChangedOnly(true)}>
            Changed from default {offCount}
          </button>
        </div>
      </div>
      <div className="world-data-table-wrap">
        <table className="world-data-table">
          <thead>
            <tr>
              <th>Rule</th>
              <th>Id</th>
              <th>Value</th>
              <th>Default</th>
            </tr>
          </thead>
          {groups.length === 0 ? (
            <tbody>
              <tr>
                <td colSpan={4} className="world-data-muted">
                  {changedOnly ? 'Every rule has its default.' : 'No rule matches.'}
                </td>
              </tr>
            </tbody>
          ) : (
            groups.map((g) => (
              <tbody key={g.key}>
                <tr className="world-data-grouprow">
                  <td colSpan={4}>{g.name}</td>
                </tr>
                {g.rules.map((r) => {
                  const v = ruleValue(r, pending);
                  const edit = pending[editKey('rule', r.id)];
                  return (
                    <tr key={r.id} className={edit ? 'changed' : undefined}>
                      <td title={r.description || undefined}>{ruleName(r)}</td>
                      <td className="mono world-data-id">{r.id}</td>
                      <td>
                        <div className="world-data-inline">
                          {v.kind === 'bool' ? (
                            <label className="checkbox">
                              <input type="checkbox" aria-label={ruleName(r)} checked={v.value === 'true'} onChange={(e) => onSet(r, { kind: 'bool', value: e.target.checked ? 'true' : 'false' })} />
                              {v.value === 'true' ? 'On' : 'Off'}
                            </label>
                          ) : v.kind === 'int' ? (
                            <NumberField label={ruleName(r)} value={Number(v.value)} min={-2_147_483_648} max={2_147_483_647} onCommit={(n) => onSet(r, { kind: 'int', value: String(n) })} />
                          ) : (
                            <span className="mono">{v.value}</span>
                          )}
                          {edit && !sameValue(edit.from, v) && <span className="world-data-was">was {shown('', edit.from)}</span>}
                          {!r.stored && !edit && <span className="world-data-muted">not in the file yet</span>}
                        </div>
                      </td>
                      <td className="world-data-muted">{r.defaultValue === null ? '' : r.defaultValue === 'true' ? 'On' : r.defaultValue === 'false' ? 'Off' : r.defaultValue}</td>
                    </tr>
                  );
                })}
              </tbody>
            ))
          )}
        </table>
      </div>
    </>
  );
}
