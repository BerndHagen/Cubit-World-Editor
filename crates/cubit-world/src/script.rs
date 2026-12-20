//! Scripts that edit a world, as WorldEdit's CraftScripts do.
//!
//! [`Stage::run_script`] runs a script ([`cubit_script`]) over a selection.
//! The script reads the world as staged, with its own changes on top, and
//! everything it sets is gathered in a [`Made`]: nothing is staged while it
//! runs. The operation made of it ([`Edit::Script`]) is then previewed or
//! applied as any other, as one step that can be undone, held to the global
//! mask, and written in the form each chunk is kept in. So a script works on
//! every world Cubit edits, and one that fails or is stopped changes nothing.
//!
//! What a script finds beside the language's own names:
//!
//! - `selection`: `min`, `max` and `size` (each `x`, `y`, `z`), `blocks`,
//!   `contains(x, y, z)`; `for (const { x, y, z } of selection)` goes
//!   through its blocks from the bottom up, `selection.columns` through its
//!   columns (`x`, `z`).
//! - `settings`: what the person chose for the script's `@setting`s.
//! - `world`: see [`FUNCTIONS`]. Coordinates are the world's; a fraction
//!   belongs to the block it lies in.
//! - `noise(x, y, z, seed)`, -1 to 1, the same for the same numbers.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use cubit_chunk::{BiomeStorage, BlockState, Chunk};
use cubit_nbt::{Compound, List, Tag};
use cubit_script::{Head, Heap, Host, Kind, ObjectValue, ScriptError, Value};

use crate::clipboard::{Clipboard, is_air};
use crate::item_data::TextLine;
use crate::mask::{Around, Mask};
use crate::objects::{ObjectEdit, Slot};
use crate::region::Region;
use crate::stage::{Edit, Operation, Pattern, Progress, Selection, Stage};
use crate::{Dimension, Error, Result};

/// The most blocks one run of a script changes.
pub const SCRIPT_MAX: usize = 32 << 20;
/// The most lines kept of what a script prints.
pub const LINES_MAX: usize = 2_000;
/// Chunks kept at hand; past these the ones not used for longest go.
const CHUNKS_AT_HAND: usize = 1_024;
/// What a script made may hold of items, signs and entities.
const DATA_MAX: usize = 1 << 20;

const UNSET: u32 = u32::MAX;

/// A chunk section's blocks as a script set them: few by place, many as a whole.
#[derive(Clone, Debug)]
enum Cells {
    Few(HashMap<u16, u32>),
    Many(Box<[u32]>),
}

impl Cells {
    /// Past this many a whole section takes less room.
    const FEW: usize = 400;

    fn get(&self, i: u16) -> u32 {
        match self {
            Self::Few(m) => m.get(&i).copied().unwrap_or(UNSET),
            Self::Many(all) => all[usize::from(i)],
        }
    }

    /// Whether it was not set before.
    fn set(&mut self, i: u16, state: u32) -> bool {
        match self {
            Self::Few(m) => {
                let new = m.insert(i, state).is_none();
                if m.len() > Self::FEW {
                    let mut all = vec![UNSET; 4096].into_boxed_slice();
                    for (i, s) in m.iter() {
                        all[usize::from(*i)] = *s;
                    }
                    *self = Self::Many(all);
                }
                new
            }
            Self::Many(all) => std::mem::replace(&mut all[usize::from(i)], state) == UNSET,
        }
    }
}

/// What a script made of one chunk.
#[derive(Clone, Debug, Default)]
pub(crate) struct MadeChunk {
    /// By section height.
    sections: BTreeMap<i32, Cells>,
    /// Block entity data in the world version's form, and whether the block stays as it was.
    pub data: BTreeMap<[i32; 3], (Compound, bool)>,
    /// Biomes by cell, each with a block in it.
    pub biomes: BTreeMap<[i32; 3], ([i32; 3], u32)>,
}

/// Everything a script made of a world, to be staged as one operation.
#[derive(Clone, Debug, Default)]
pub struct Made {
    states: Vec<BlockState>,
    pub(crate) biome_names: Vec<String>,
    pub(crate) chunks: BTreeMap<(i32, i32), MadeChunk>,
    /// Entities taken out, by UUID.
    pub(crate) removed: HashSet<u128>,
    /// The chunks those stood in.
    removed_in: HashSet<(i32, i32)>,
    /// Entities put in, by the chunk they stand in.
    pub(crate) added: BTreeMap<(i32, i32), Vec<Compound>>,
    /// How many chunks it would have changed that the game has not generated.
    pub(crate) ungenerated: u64,
    /// Every chunk anything of it is in.
    pub(crate) touched: Vec<(i32, i32)>,
}

/// One script's work is another's only where it is the same one.
impl PartialEq for Made {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Made {
    /// The blocks set in a chunk, from the bottom up.
    pub(crate) fn blocks(&self, at: (i32, i32)) -> Vec<([i32; 3], &BlockState)> {
        let mut out = Vec::new();
        for (sy, cells) in self.chunks.get(&at).into_iter().flat_map(|c| &c.sections) {
            for i in 0..4096u16 {
                let s = cells.get(i);
                if s != UNSET {
                    let i = i32::from(i);
                    let p = [at.0 * 16 + (i & 15), sy * 16 + (i >> 8), at.1 * 16 + (i >> 4 & 15)];
                    out.push((p, &self.states[s as usize]));
                }
            }
        }
        out
    }
}

/// What running a script came to.
#[derive(Debug)]
pub struct ScriptRun {
    /// What it would change; `None` where it changes nothing.
    pub operation: Option<Operation>,
    /// What it printed, at most [`LINES_MAX`] lines.
    pub lines: Vec<String>,
    /// Lines printed beyond those.
    pub more_lines: u64,
    /// Chunks it would have changed, but the game has not generated them.
    pub ungenerated: u64,
}

/// Why a script did not run to its end, with what it printed until then.
#[derive(Debug)]
pub enum ScriptFailure {
    /// The script's own fault, with its place in it.
    Script { error: ScriptError, lines: Vec<String> },
    /// The world could not be read, or the run was cancelled.
    World(Error),
}

impl std::fmt::Display for ScriptFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Script { error, .. } => error.fmt(f),
            Self::World(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ScriptFailure {}

impl From<Error> for ScriptFailure {
    fn from(e: Error) -> Self {
        Self::World(e)
    }
}

/// The names a script finds beside the language's own, for checking one without running it.
pub const NAMES: [&str; 4] = ["world", "selection", "settings", "noise"];

/// Why a script does not read as one; `None` when it does.
pub fn problem(source: &str) -> Option<ScriptError> {
    Head::read(source).map(|_| ()).and_then(|()| cubit_script::check(source, &NAMES)).err()
}

/// What to run a script with.
#[derive(Debug)]
pub struct ScriptInput<'a> {
    pub source: &'a str,
    /// Values for its settings by name; those not given are as the script has them at first.
    pub settings: &'a [(String, String)],
    /// Starts `Math.random`.
    pub seed: u64,
    /// The operation's name, where the script has none of its own.
    pub name: &'a str,
}

impl Stage {
    /// Runs a script over a region of the world as staged; see the module
    /// documentation. Stages nothing.
    pub fn run_script(
        &self,
        input: &ScriptInput<'_>,
        dimension: Dimension,
        region: &Region,
        progress: &Progress,
    ) -> std::result::Result<ScriptRun, ScriptFailure> {
        let bounds = region
            .bounds()
            .ok_or_else(|| Error::Edit { reason: "the selection holds no blocks".to_owned() })?;
        let fail = |message: String| ScriptFailure::Script {
            error: ScriptError { message, line: 0, column: 0 },
            lines: Vec::new(),
        };
        let head =
            Head::read(input.source).map_err(|error| ScriptFailure::Script { error, lines: Vec::new() })?;
        for (key, _) in input.settings {
            if !head.settings.iter().any(|s| s.key == *key) {
                return Err(fail(format!("the script has no setting {key}")));
            }
        }
        let mut settings = Vec::new();
        for s in &head.settings {
            let given = input.settings.iter().find(|(k, _)| *k == s.key);
            let value = given.map_or_else(|| s.kind.first(), |(_, v)| v.clone());
            if let Some(why) = s.kind.problem(&value) {
                return Err(fail(format!("{}: {why}", s.label)));
            }
            settings.push((s.key.clone(), s.kind.clone(), value));
        }
        let mut host = Session::new(self, dimension, region, bounds, settings, progress)?;
        let out = cubit_script::run(input.source, &mut host, input.seed, cubit_script::MEMORY);
        if progress.is_cancelled() {
            return Err(Error::Cancelled.into());
        }
        if let Some(e) = host.failed.take() {
            return Err(e.into());
        }
        let lines = std::mem::take(&mut host.lines);
        let more_lines = host.more_lines;
        let ungenerated = host.missed.len() as u64;
        match out {
            Err(error) => Err(ScriptFailure::Script { error, lines }),
            Ok(()) => {
                let name = head.name.unwrap_or_else(|| input.name.to_owned());
                Ok(ScriptRun { operation: host.operation(name), lines, more_lines, ungenerated })
            }
        }
    }
}

/// A chunk as the world has it, its blocks as numbers of the session's states.
struct Loaded {
    chunk: Chunk,
    heights: Option<(i32, i32)>,
    /// By section height: each state of its palette.
    palettes: HashMap<i32, Vec<u32>>,
    /// Data of its blocks in the world version's form, by place.
    data: Option<HashMap<[i32; 3], Compound>>,
    used: u64,
}

struct State {
    state: BlockState,
    /// As a script is given it: without `minecraft:`.
    text: Arc<str>,
    name: Arc<str>,
}

/// The world, as one run of a script finds it.
struct Session<'a> {
    stage: &'a Stage,
    regions: crate::stage::RegionCache,
    dimension: Dimension,
    region: &'a Region,
    bounds: Selection,
    /// The lowest and highest block of the world where the selection is.
    heights: (i32, i32),
    progress: &'a Progress,
    version: i32,
    settings: Vec<(String, Kind, String)>,
    /// Chunks read; `None` for one the game has not made, or not finished.
    chunks: HashMap<(i32, i32), Option<Box<Loaded>>>,
    tests: HashMap<(i32, i32), crate::region::ChunkTest>,
    clock: u64,
    states: Vec<State>,
    numbers: HashMap<BlockState, u32>,
    air: u32,
    patterns: HashMap<String, (Pattern, Vec<u32>)>,
    masks: HashMap<String, (Mask, HashMap<u32, bool>)>,
    biomes: HashMap<String, u32>,
    made: Made,
    /// Chunks something was to be set in that are not there.
    missed: HashSet<(i32, i32)>,
    set: usize,
    data_set: usize,
    lines: Vec<String>,
    more_lines: u64,
    /// The world could not be read: the script ends.
    failed: Option<Error>,
}

/// What a script asks of `world`, with what it takes.
pub const FUNCTIONS: &[(&str, &str)] = &[
    ("get", "x, y, z"),
    ("name", "x, y, z"),
    ("is", "x, y, z, mask"),
    ("set", "x, y, z, blocks"),
    ("property", "x, y, z, name"),
    ("setProperty", "x, y, z, name, value"),
    ("highest", "x, z, mask?"),
    ("biome", "x, y, z"),
    ("setBiome", "x, y, z, biome"),
    ("copy", "x, y, z, toX, toY, toZ"),
    ("data", "x, y, z"),
    ("setData", "x, y, z, text"),
    ("setItem", "x, y, z, slot, item, count?"),
    ("setName", "x, y, z, name"),
    ("setSign", "x, y, z, lines, back?"),
    ("entities", ""),
    ("entityData", "entity"),
    ("removeEntity", "entity"),
    ("summon", "x, y, z, kind, text?"),
];
const CONTAINS: u32 = 100;
const NOISE: u32 = 101;
const BLOCKS: u32 = 0;
const COLUMNS: u32 = 1;

type Answer = std::result::Result<Value, String>;

/// The most one `for` looks for the next block of a selection before the
/// script is asked whether to go on.
const LOOKED: u64 = 1 << 22;

impl<'a> Session<'a> {
    fn new(
        stage: &'a Stage,
        dimension: Dimension,
        region: &'a Region,
        bounds: Selection,
        settings: Vec<(String, Kind, String)>,
        progress: &'a Progress,
    ) -> Result<Self> {
        let mut session = Self {
            stage,
            regions: stage.cache()?,
            dimension,
            region,
            bounds,
            heights: (bounds.min[1], bounds.max[1]),
            progress,
            version: stage.world_version(),
            settings,
            chunks: HashMap::new(),
            tests: HashMap::new(),
            clock: 0,
            states: Vec::new(),
            numbers: HashMap::new(),
            air: 0,
            patterns: HashMap::new(),
            masks: HashMap::new(),
            biomes: HashMap::new(),
            made: Made::default(),
            missed: HashSet::new(),
            set: 0,
            data_set: 0,
            lines: Vec::new(),
            more_lines: 0,
            failed: None,
        };
        session.air = session.number(&BlockState::new("minecraft:air"));
        let middle = [0, 2].map(|i| (bounds.min[i] + bounds.max[i]).div_euclid(2).div_euclid(16));
        if let Some(h) = session.load((middle[0], middle[1])).and_then(|c| c.heights) {
            session.heights = h;
        }
        match session.failed.take() {
            Some(e) => Err(e),
            None => Ok(session),
        }
    }

    // ----- The world

    fn number(&mut self, state: &BlockState) -> u32 {
        if let Some(n) = self.numbers.get(state) {
            return *n;
        }
        let n = u32::try_from(self.states.len()).unwrap_or(UNSET - 1);
        let text = state.to_string();
        let short = |t: &str| Arc::from(t.strip_prefix("minecraft:").unwrap_or(t));
        self.states.push(State { text: short(&text), name: short(&state.name), state: state.clone() });
        self.numbers.insert(state.clone(), n);
        n
    }

    /// Reads a chunk, so that it is at hand; `None` where nothing can be set.
    fn load(&mut self, at: (i32, i32)) -> Option<&mut Loaded> {
        self.clock += 1;
        if !self.chunks.contains_key(&at) {
            if self.chunks.len() >= CHUNKS_AT_HAND {
                let mut used: Vec<u64> =
                    self.chunks.values().map(|c| c.as_ref().map_or(0, |c| c.used)).collect();
                let middle = used.len() / 2;
                let (_, middle, _) = used.select_nth_unstable(middle);
                let middle = *middle;
                self.chunks.retain(|_, c| c.as_ref().is_some_and(|c| c.used > middle));
            }
            let chunk = match self.stage.current_chunk(self.dimension, at.0, at.1, &self.regions) {
                Ok(c) => c.filter(Chunk::is_finished),
                Err(e) => {
                    self.failed.get_or_insert(e);
                    None
                }
            };
            let loaded = chunk.map(|chunk| {
                Box::new(Loaded {
                    heights: crate::stage::chunk_heights(&chunk),
                    chunk,
                    palettes: HashMap::new(),
                    data: None,
                    used: 0,
                })
            });
            self.chunks.insert(at, loaded);
        }
        let clock = self.clock;
        let loaded = self.chunks.get_mut(&at)?.as_deref_mut()?;
        loaded.used = clock;
        Some(loaded)
    }

    /// The block the world has at a place, without what the script made.
    fn stored(&mut self, p: [i32; 3]) -> Option<u32> {
        let air = self.air;
        let version = self.version;
        let sy = p[1].div_euclid(16);
        let loaded = self.load(chunk_of(p))?;
        let (bottom, top) = loaded.heights?;
        if !(bottom..=top).contains(&p[1]) {
            return None;
        }
        let Some(blocks) = loaded.chunk.section(sy).and_then(|s| s.blocks.as_ref()) else {
            return Some(air);
        };
        let i = usize::from(blocks.indices()[usize::from(index(p))]);
        if let Some(n) = loaded.palettes.get(&sy).and_then(|all| all.get(i)) {
            return Some(*n);
        }
        let saved_by = loaded.chunk.data_version();
        let palette: Vec<BlockState> = blocks
            .palette()
            .iter()
            .map(|b| {
                let seen = crate::stage::seen_as(b, saved_by, version);
                cubit_registry::complete(&seen, version).into_owned()
            })
            .collect();
        let all: Vec<u32> = palette.iter().map(|b| self.number(b)).collect();
        let n = all.get(i).copied();
        if let Some(loaded) = self.load(chunk_of(p)) {
            loaded.palettes.insert(sy, all);
        }
        n
    }

    /// The block at a place as the script finds it now.
    fn block(&mut self, p: [i32; 3]) -> Option<u32> {
        let own = self.made.chunks.get(&chunk_of(p)).and_then(|c| c.sections.get(&p[1].div_euclid(16)));
        match own.map(|c| c.get(index(p))) {
            Some(n) if n != UNSET => Some(n),
            _ => self.stored(p),
        }
    }

    /// Whether a section holds one block everywhere, and nothing set by the script.
    fn is_uniform(&mut self, p: [i32; 3]) -> bool {
        let sy = p[1].div_euclid(16);
        let set = self.made.chunks.get(&chunk_of(p)).is_some_and(|c| c.sections.contains_key(&sy));
        !set && self.load(chunk_of(p)).is_some_and(|c| {
            let blocks = c.chunk.section(sy).and_then(|s| s.blocks.as_ref());
            blocks.is_none_or(|b| b.palette().len() == 1)
        })
    }

    /// Sets a block, where there can be one; its data goes with a block of another kind.
    fn put(&mut self, p: [i32; 3], state: u32) -> std::result::Result<bool, String> {
        let Some(now) = self.block(p) else {
            self.miss(p);
            return Ok(false);
        };
        if now == state {
            return Ok(true);
        }
        if self.set >= SCRIPT_MAX {
            return Err(format!("a script changes at most {SCRIPT_MAX} blocks at once"));
        }
        let kind = |n: u32| &self.states[n as usize].name;
        let other = kind(now) != kind(state);
        let chunk = self.made.chunks.entry(chunk_of(p)).or_default();
        let cells = chunk.sections.entry(p[1].div_euclid(16)).or_insert_with(|| Cells::Few(HashMap::new()));
        self.set += usize::from(cells.set(index(p), state));
        if other {
            chunk.data.remove(&p);
        }
        Ok(true)
    }

    /// Notes a place nothing can be set at, where that is for want of its chunk.
    fn miss(&mut self, p: [i32; 3]) {
        if self.load(chunk_of(p)).is_none() {
            self.missed.insert(chunk_of(p));
        }
    }

    /// A block's data as the script finds it now, in the world version's form.
    fn data(&mut self, p: [i32; 3]) -> Option<Compound> {
        let own = self.made.chunks.get(&chunk_of(p));
        if let Some((data, _)) = own.and_then(|c| c.data.get(&p)) {
            return Some(data.clone());
        }
        let (now, stored) = (self.block(p)?, self.stored(p)?);
        let same_kind = self.states[now as usize].name == self.states[stored as usize].name;
        if same_kind {
            let version = self.version;
            let loaded = self.load(chunk_of(p))?;
            if loaded.data.is_none() {
                let chunk = &loaded.chunk;
                let all = chunk
                    .block_entities()
                    .filter_map(|b| Some((b.position()?, crate::stage::seen_data(&b, chunk, version))))
                    .collect();
                loaded.data = Some(all);
            }
            if let Some(data) = loaded.data.as_ref().and_then(|all| all.get(&p)) {
                return Some(data.clone());
            }
        }
        self.fresh_data(p, now)
    }

    /// What the game gives a block as it is placed, where it gives it any data.
    fn fresh_data(&self, p: [i32; 3], block: u32) -> Option<Compound> {
        let state = &self.states[block as usize].state;
        let cubit_registry::PlacedBlockEntity::Of(kind) =
            cubit_registry::placed_block_entity(self.version, &state.name)
        else {
            return None;
        };
        let mut data = Compound::new();
        data.insert("id", Tag::String(kind.into()));
        if self.stage.is_bedrock() {
            return self.bedrock_data(p, state, &data);
        }
        Some(data)
    }

    /// Java data as the record Bedrock keeps for the block, carried for the stage.
    fn bedrock_data(&self, p: [i32; 3], state: &BlockState, java: &Compound) -> Option<Compound> {
        let record = cubit_bedrock::block_entities::bedrock_block_entity(state, java, p, &mut Vec::new())?;
        let mut carried = Compound::new();
        carried.insert("id", Tag::String(cubit_bedrock::BEDROCK_BLOCK_ENTITY.into()));
        carried.insert("bedrock", Tag::Compound(record));
        Some(carried)
    }

    fn put_data(&mut self, p: [i32; 3], data: &Compound) -> std::result::Result<(), String> {
        self.data_set += 1;
        if self.data_set > DATA_MAX {
            return Err("a script changes what at most a million blocks and entities hold".to_owned());
        }
        let data = Clipboard::placed_entity(data, p);
        self.made.chunks.entry(chunk_of(p)).or_default().data.insert(p, (data, false));
        Ok(())
    }

    /// Where a chunk keeps the biome of a place: the cell, or the column.
    fn biome_cell(&mut self, p: [i32; 3]) -> Option<[i32; 3]> {
        let (bedrock, overworld) = (self.stage.is_bedrock(), self.dimension == Dimension::Overworld);
        let loaded = self.load(chunk_of(p))?;
        let (bottom, top) = loaded.heights?;
        if !(bottom..=top).contains(&p[1]) {
            return None;
        }
        let storage = loaded.chunk.biome_storage();
        let by_column =
            bedrock && loaded.chunk.awaits_depths() || storage == Some(BiomeStorage::Cells) && overworld;
        Some(match storage? {
            BiomeStorage::Columns => [p[0], 0, p[2]],
            _ if by_column => [p[0].div_euclid(4), 0, p[2].div_euclid(4)],
            _ => p.map(|v| v.div_euclid(4)),
        })
    }

    fn biome(&mut self, p: [i32; 3]) -> Option<String> {
        let cell = self.biome_cell(p)?;
        if let Some((_, n)) = self.made.chunks.get(&chunk_of(p)).and_then(|c| c.biomes.get(&cell)) {
            return self.made.biome_names.get(*n as usize).cloned();
        }
        let loaded = self.load(chunk_of(p))?;
        // A whole column's biome is that of its lowest cell.
        let at = if cell[1] == 0 && p[1].div_euclid(4) != 0 && loaded.chunk.biome(0, p[1], 0).is_none() {
            [p[0], 0, p[2]]
        } else {
            p
        };
        crate::stage::biome_of(&loaded.chunk, at)
    }

    /// What has been made, as an operation; `None` for nothing.
    fn operation(mut self, name: String) -> Option<Operation> {
        let mut made = std::mem::take(&mut self.made);
        // Blocks set back to what the world has are no change, and a block's
        // data stands alone where its block stays.
        let places: Vec<(i32, i32)> = made.chunks.keys().copied().collect();
        for at in places {
            let mut same: Vec<(i32, u16)> = Vec::new();
            let sections = made.chunks.get(&at).map(|c| &c.sections);
            for (sy, cells) in sections.into_iter().flatten() {
                for i in 0..4096u16 {
                    let s = cells.get(i);
                    let n = i32::from(i);
                    let p = [at.0 * 16 + (n & 15), sy * 16 + (n >> 8), at.1 * 16 + (n >> 4 & 15)];
                    if s != UNSET && self.stored(p) == Some(s) {
                        same.push((*sy, i));
                    }
                }
            }
            let Some(chunk) = made.chunks.get_mut(&at) else { continue };
            for (sy, i) in same {
                if let Some(cells) = chunk.sections.get_mut(&sy) {
                    match cells {
                        Cells::Few(m) => {
                            m.remove(&i);
                        }
                        Cells::Many(all) => all[usize::from(i)] = UNSET,
                    }
                }
            }
            chunk.sections.retain(|_, c| match c {
                Cells::Few(m) => !m.is_empty(),
                Cells::Many(all) => all.iter().any(|s| *s != UNSET),
            });
            let MadeChunk { sections, data, .. } = chunk;
            for (p, (_, stays)) in data {
                let set = sections.get(&p[1].div_euclid(16)).is_some_and(|c| c.get(index(*p)) != UNSET);
                *stays = !set;
            }
        }
        made.chunks.retain(|_, c| !c.sections.is_empty() || !c.data.is_empty() || !c.biomes.is_empty());
        made.states = self.states.into_iter().map(|s| s.state).collect();
        let mut touched: Vec<(i32, i32)> = made.chunks.keys().chain(made.added.keys()).copied().collect();
        // An entity may still be kept in the chunk it walked out of.
        for (x, z) in &made.removed_in {
            touched.extend((-1..=1).flat_map(|dx| (-1..=1).map(move |dz| (x + dx, z + dz))));
        }
        touched.sort_unstable();
        touched.dedup();
        let (first, last) = (touched.first()?, touched.last()?);
        let z = touched.iter().map(|c| c.1);
        let (z0, z1) = (z.clone().min()?, z.max()?);
        // The box of whole chunks all of it is in: entities may stand above the world or below.
        let selection = Selection {
            min: [first.0 * 16, i32::MIN / 4, z0 * 16],
            max: [last.0 * 16 + 15, i32::MAX / 4, z1 * 16 + 15],
        };
        made.touched = touched;
        made.ungenerated = self.missed.len() as u64;
        Some(Operation {
            name,
            dimension: self.dimension,
            selection,
            region: Region::Box(selection),
            edit: Edit::Script(Arc::new(made)),
            global_mask: None,
        })
    }

    // ----- What a script asks

    /// Reads a mask, once; an error in its words where it is none.
    fn mask(&mut self, text: &str) -> std::result::Result<(), String> {
        if !self.masks.contains_key(text) {
            let mask = Mask::parse(text, self.version).map_err(|e| e.to_string())?;
            self.masks.insert(text.to_owned(), (mask, HashMap::new()));
        }
        Ok(())
    }

    /// Whether a mask read before matches at a place.
    fn matches(&mut self, text: &str, p: [i32; 3], block: u32) -> std::result::Result<bool, String> {
        // Taken out while it looks around, as that reads the world.
        let Some((mask, mut known)) = self.masks.remove(text) else { return Ok(false) };
        let state = self.states[block as usize].state.clone();
        let hit = if mask.by_state() {
            *known.entry(block).or_insert_with(|| mask.matches(&state))
        } else {
            let view = View(std::cell::RefCell::new(self));
            mask.matches_at(&view, p, &state)
        };
        self.masks.insert(text.to_owned(), (mask, known));
        Ok(hit)
    }

    /// The numbers of a pattern's blocks, each checked against the world's version.
    fn pattern(&mut self, text: &str) -> std::result::Result<(), String> {
        if self.patterns.contains_key(text) {
            return Ok(());
        }
        let mut entries = Vec::new();
        for item in split_blocks(text) {
            let (weight, block) = match item.split_once('%').or_else(|| item.split_once(' ')) {
                Some((w, b)) if w.trim().bytes().all(|b| b.is_ascii_digit()) => {
                    let w = w.trim().parse::<u32>().map_err(|_| format!("{w} is too large a share"))?;
                    (w, b.trim())
                }
                _ => (1, item),
            };
            let state: BlockState = block.parse().map_err(|e| format!("{block}: {e}"))?;
            if let Some(why) = cubit_registry::state_problem(self.version, &state) {
                return Err(why);
            }
            let state = cubit_registry::complete(&state, self.version).into_owned();
            if self.stage.is_bedrock()
                && !cubit_registry::bedrock::bedrock_state(&state)
                    .is_some_and(|b| cubit_registry::bedrock::in_game(b.name))
            {
                return Err(format!("Bedrock has no {state}"));
            }
            entries.push((state, weight));
        }
        let numbers = entries.iter().filter(|(_, w)| *w > 0).map(|(s, _)| self.number(s)).collect();
        let pattern = Pattern::weighted(entries).map_err(|e| format!("{text:?}: {e}"))?;
        self.patterns.insert(text.to_owned(), (pattern, numbers));
        Ok(())
    }

    /// Changes what a block holds as the Inspect tool does.
    fn edit_data(&mut self, p: [i32; 3], edit: ObjectEdit) -> Answer {
        let Some(block) = self.block(p) else { return Ok(Value::Bool(false)) };
        let Some(mut data) = self.data(p) else {
            let name = &self.states[block as usize].name;
            return Err(format!("{} {} {} is {name}, which holds nothing", p[0], p[1], p[2]));
        };
        crate::objects::apply_edits(&mut data, &[edit], self.version, self.version)
            .map_err(|e| e.to_string())?;
        self.put_data(p, &data)?;
        Ok(Value::Bool(true))
    }

    fn set_data(&mut self, p: [i32; 3], text: &str) -> Answer {
        let tag = cubit_nbt::snbt::parse(text)?;
        let Tag::Compound(new) = tag else { return Err("data is written {name: value, ...}".to_owned()) };
        let Some(block) = self.block(p) else { return Ok(Value::Bool(false)) };
        let Some(mut data) = self.data(p) else {
            let name = &self.states[block as usize].name;
            return Err(format!("{} {} {} is {name}, which holds nothing", p[0], p[1], p[2]));
        };
        if self.stage.is_bedrock() {
            return Err(
                "setData writes Java data; in a Bedrock world setItem, setName and setSign do".to_owned()
            );
        }
        for (k, v) in new.iter() {
            // It stays the block's own.
            if !["id", "x", "y", "z"].iter().any(|own| k.matches(own)) {
                data.insert(k.clone(), v.clone());
            }
        }
        self.put_data(p, &data)?;
        Ok(Value::Bool(true))
    }

    fn entities(&mut self, heap: &Heap) -> Answer {
        let found = match self.stage.objects(self.dimension, self.region, self.progress) {
            Ok(f) => f,
            Err(e) => {
                self.failed.get_or_insert(e);
                return Ok(Value::Undefined);
            }
        };
        let mut out = Vec::new();
        for o in found {
            let crate::objects::ObjectKey::Entity(uuid) = o.key else { continue };
            if self.made.removed.contains(&uuid) {
                continue;
            }
            let e = heap.object();
            e.set(&"type".into(), heap.text(o.id.strip_prefix("minecraft:").unwrap_or(&o.id)));
            for (key, v) in ["x", "y", "z"].into_iter().zip(o.position) {
                e.set(&key.into(), Value::Number(v));
            }
            e.set(&"name".into(), o.name.map_or(Value::Null, |n| heap.text(n)));
            e.set(&"tamed".into(), Value::Bool(o.tamed));
            e.set(&"villager".into(), Value::Bool(o.villager));
            e.set(&"id".into(), heap.text(format!("{uuid:032x}")));
            out.push(Value::Object(e.fixed()));
        }
        Ok(heap.list(out))
    }

    fn entity(&self, v: Option<&Value>) -> std::result::Result<(u128, [i32; 3]), String> {
        let Some(Value::Object(e)) = v else {
            return Err("this takes one of world.entities()".to_owned());
        };
        let id = e.get("id").and_then(|i| u128::from_str_radix(i.as_str()?, 16).ok());
        let at = ["x", "y", "z"].map(|k| e.get(k).and_then(|v| v.as_number()).and_then(floor));
        match (id, at) {
            (Some(id), [Some(x), Some(y), Some(z)]) => Ok((id, [x, y, z])),
            _ => Err("this takes one of world.entities()".to_owned()),
        }
    }

    fn summon(&mut self, at: [f64; 3], kind: &str, text: Option<&str>) -> Answer {
        let id = if kind.contains(':') { kind.to_owned() } else { format!("minecraft:{kind}") };
        let mut e = Compound::new();
        e.insert("id", Tag::String(id.as_str().into()));
        if id.starts_with("minecraft:") && !cubit_registry::has_entity(self.version, &id) {
            return Err(format!("{id} is no entity of this world's game version"));
        }
        if let Some(text) = text {
            let Tag::Compound(more) = cubit_nbt::snbt::parse(text)? else {
                return Err("data is written {name: value, ...}".to_owned());
            };
            for (k, v) in more.iter() {
                if !["id", "Pos", "UUID", "UUIDMost", "UUIDLeast"].iter().any(|own| k.matches(own)) {
                    e.insert(k.clone(), v.clone());
                }
            }
        }
        let cell = at.map(|v| floor(v).unwrap_or(0));
        if self.load(chunk_of(cell)).is_none() {
            self.miss(cell);
            return Ok(Value::Bool(false));
        }
        self.data_set += 1;
        if self.data_set > DATA_MAX {
            return Err("a script changes what at most a million blocks and entities hold".to_owned());
        }
        let list = |v: Vec<Tag>| List::from_items(v).map(Tag::List).map_err(|e| e.to_string());
        e.insert("Pos", list(at.map(Tag::Double).to_vec())?);
        for (key, zero) in [("Motion", vec![Tag::Double(0.0); 3]), ("Rotation", vec![Tag::Float(0.0); 2])] {
            if !e.contains_key(key) {
                e.insert(key, list(zero)?);
            }
        }
        crate::entity::give_uuid(&mut e, self.version);
        let mut all = vec![e];
        if self.stage.is_bedrock() {
            let air = vec![BlockState::new("minecraft:air")];
            let clip = Clipboard::new([1; 3], air, vec![0], Vec::new(), all, cell, self.version);
            let (clip, _) = clip.for_world(self.version, true, None);
            all = clip.entities().to_vec();
            if all.is_empty() {
                return Err(format!("Bedrock has no {id}"));
            }
        }
        self.made.added.entry(chunk_of(cell)).or_default().extend(all);
        Ok(Value::Bool(true))
    }

    /// Which blocks of a chunk the selection holds.
    fn test(&mut self, (cx, cz): (i32, i32)) -> &crate::region::ChunkTest {
        let region = self.region;
        self.tests.entry((cx, cz)).or_insert_with(|| region.chunk_test(cx, cz))
    }

    /// The block of a selection at or after a place of its box, and the place after it.
    fn block_after(&mut self, place: u64) -> Option<(u64, [i32; 3])> {
        let b = self.bounds;
        let [w, _, d] = [0, 1, 2].map(|i| u64::from((b.max[i] - b.min[i] + 1).unsigned_abs()));
        let step = |v: u64| i32::try_from(v).unwrap_or(0);
        let end = b.volume();
        let mut i = place;
        while i < end {
            let p = [b.min[0] + step(i % w), b.min[1] + step(i / w / d), b.min[2] + step(i / w % d)];
            if let Region::Box(_) = self.region {
                return Some((i + 1, p));
            }
            if self.test(chunk_of(p)).contains(p) {
                return Some((i + 1, p));
            }
            i += 1;
            if i.is_multiple_of(LOOKED) && self.progress.is_cancelled() {
                return None;
            }
        }
        None
    }

    fn column_after(&mut self, place: u64) -> Option<(u64, [i32; 2])> {
        let b = self.bounds;
        let [w, _, d] = [0, 1, 2].map(|i| u64::from((b.max[i] - b.min[i] + 1).unsigned_abs()));
        let step = |v: u64| i32::try_from(v).unwrap_or(0);
        for i in place..w * d {
            let (x, z) = (b.min[0] + step(i % w), b.min[2] + step(i / w));
            let test = self.test((x.div_euclid(16), z.div_euclid(16)));
            if (b.min[1]..=b.max[1]).any(|y| test.contains([x, y, z])) {
                return Some((i + 1, [x, z]));
            }
            if self.progress.is_cancelled() {
                return None;
            }
        }
        None
    }
}

/// The world around a block, for masks that look there.
struct View<'s, 'a>(std::cell::RefCell<&'s mut Session<'a>>);

impl Around for View<'_, '_> {
    fn block(&self, at: [i32; 3]) -> Option<BlockState> {
        let mut s = self.0.borrow_mut();
        let n = s.block(at)?;
        Some(s.states[n as usize].state.clone())
    }

    fn biome(&self, at: [i32; 3]) -> Option<String> {
        self.0.borrow_mut().biome(at)
    }
}

fn chunk_of(p: [i32; 3]) -> (i32, i32) {
    (p[0].div_euclid(16), p[2].div_euclid(16))
}

/// A block's place in its section: y, then z, then x.
fn index([x, y, z]: [i32; 3]) -> u16 {
    let part = |v: i32| u16::try_from(v.rem_euclid(16)).unwrap_or(0);
    (part(y) << 8) | (part(z) << 4) | part(x)
}

/// The block a coordinate lies in; `None` beyond any world and for what is no number.
fn floor(n: f64) -> Option<i32> {
    let n = n.floor();
    #[allow(clippy::cast_possible_truncation)] // Within the bound tested.
    (n.abs() <= 40_000_000.0).then_some(n as i32)
}

/// Splits on commas outside square brackets.
fn split_blocks(text: &str) -> Vec<&str> {
    let mut depth = 0;
    let parts = text.split(move |c: char| {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            _ => {}
        }
        c == ',' && depth == 0
    });
    parts.map(str::trim).filter(|s| !s.is_empty()).collect()
}

/// Data as a script reads it. Whole numbers past 2^53 are not exact.
fn value_of(heap: &Heap, tag: &Tag) -> Value {
    #[allow(clippy::cast_precision_loss)]
    let whole = |v: i64| Value::Number(v as f64);
    match tag {
        Tag::Byte(v) => whole(i64::from(*v)),
        Tag::Short(v) => whole(i64::from(*v)),
        Tag::Int(v) => whole(i64::from(*v)),
        Tag::Long(v) => whole(*v),
        Tag::Float(v) => Value::Number(f64::from(*v)),
        Tag::Double(v) => Value::Number(*v),
        Tag::String(s) => heap.text(s.to_string_lossy().into_owned()),
        Tag::ByteArray(v) => heap.list(v.iter().map(|v| whole(i64::from(*v))).collect()),
        Tag::IntArray(v) => heap.list(v.iter().map(|v| whole(i64::from(*v))).collect()),
        Tag::LongArray(v) => heap.list(v.iter().map(|v| whole(*v)).collect()),
        Tag::List(l) => heap.list(l.iter().map(|t| value_of(heap, t)).collect()),
        Tag::Compound(c) => Value::Object(object_of(heap, c)),
    }
}

fn object_of(heap: &Heap, c: &Compound) -> ObjectValue {
    let o = heap.object();
    for (k, v) in c.iter() {
        o.set(&Rc::from(&*k.to_string_lossy()), value_of(heap, v));
    }
    o
}

/// Ken Perlin's improved noise (2002), its table shuffled by the seed.
fn noise([x, y, z]: [f64; 3], seed: u32) -> f64 {
    let cell = [x, y, z].map(f64::floor);
    let [x, y, z] = [x - cell[0], y - cell[1], z - cell[2]];
    let fade = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let corner = |d: [f64; 3]| {
        // One of twelve directions for each corner of the cell.
        let mut h = u64::from(seed).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        for i in 0..3 {
            h = (h ^ (cell[i] + d[i]).to_bits()).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            h ^= h >> 31;
        }
        let (x, y, z) = (x - d[0], y - d[1], z - d[2]);
        let (u, v) = match h % 12 {
            0..4 => (x, y),
            4..8 => (x, z),
            _ => (y, z),
        };
        (if h & 1 == 0 { u } else { -u }) + (if h & 2 == 0 { v } else { -v })
    };
    let mix = |t: f64, a: f64, b: f64| a + t * (b - a);
    let (u, v, w) = (fade(x), fade(y), fade(z));
    let along = |dy: f64, dz: f64| mix(u, corner([0.0, dy, dz]), corner([1.0, dy, dz]));
    mix(w, mix(v, along(0.0, 0.0), along(1.0, 0.0)), mix(v, along(0.0, 1.0), along(1.0, 1.0)))
}

/// What a function was given, with its names for the errors.
struct Given<'v> {
    function: &'static str,
    names: &'static str,
    args: &'v [Value],
}

impl Given<'_> {
    fn fail(&self, i: usize, what: &str) -> String {
        let name = self.names.split(", ").nth(i).unwrap_or("").trim_end_matches('?');
        let got = self.args.get(i).map_or("nothing", Value::kind);
        format!("{}({}): {name} is {what}, not {got}", self.function, self.names)
    }

    fn real(&self, i: usize) -> std::result::Result<f64, String> {
        let n = self.args.get(i).and_then(Value::as_number).filter(|n| floor(*n).is_some());
        n.ok_or_else(|| self.fail(i, "a number within the world"))
    }

    fn int(&self, i: usize) -> std::result::Result<i32, String> {
        self.real(i).map(|n| floor(n).unwrap_or(0))
    }

    fn at(&self, i: usize) -> std::result::Result<[i32; 3], String> {
        Ok([self.int(i)?, self.int(i + 1)?, self.int(i + 2)?])
    }

    fn text(&self, i: usize) -> std::result::Result<&str, String> {
        self.args.get(i).and_then(Value::as_str).ok_or_else(|| self.fail(i, "a text"))
    }

    fn given(&self, i: usize) -> bool {
        self.args.get(i).is_some_and(|v| !matches!(v, Value::Undefined))
    }
}

impl Host for Session<'_> {
    fn globals(&mut self, heap: &Heap) -> Vec<(&'static str, Value)> {
        let put = |o: &ObjectValue, key: &str, v: Value| o.set(&key.into(), v);
        let triple = |v: [i32; 3]| {
            let o = heap.object();
            for (key, v) in ["x", "y", "z"].into_iter().zip(v) {
                put(&o, key, Value::Number(f64::from(v)));
            }
            Value::Object(o.fixed())
        };
        let b = self.bounds;
        let selection = heap.object();
        put(&selection, "min", triple(b.min));
        put(&selection, "max", triple(b.max));
        put(&selection, "size", triple([0, 1, 2].map(|i| b.max[i] - b.min[i] + 1)));
        #[allow(clippy::cast_precision_loss)]
        put(&selection, "blocks", Value::Number(b.volume() as f64));
        put(&selection, "contains", heap.host_function("contains", CONTAINS));
        put(&selection, "columns", Value::Object(heap.object().goes_through(COLUMNS).fixed()));

        let settings = heap.object();
        for (key, kind, value) in &self.settings {
            let v = match kind {
                Kind::Number { .. } => Value::Number(value.trim().parse().unwrap_or(f64::NAN)),
                Kind::YesNo(_) => Value::Bool(value == "yes"),
                _ => heap.text(value.as_str()),
            };
            put(&settings, key, v);
        }

        let world = heap.object();
        for (i, (name, _)) in FUNCTIONS.iter().enumerate() {
            put(&world, name, heap.host_function(name, u32::try_from(i).unwrap_or(u32::MAX)));
        }
        let version = cubit_registry::version_name(self.version).unwrap_or("");
        let version = self.stage.era().map_or(version.to_owned(), |e| e.name().to_owned());
        put(&world, "version", heap.text(if self.stage.is_bedrock() { String::new() } else { version }));
        put(&world, "edition", heap.text(if self.stage.is_bedrock() { "bedrock" } else { "java" }));
        put(&world, "dimension", heap.text(self.dimension.name()));
        put(&world, "bottom", Value::Number(f64::from(self.heights.0)));
        put(&world, "top", Value::Number(f64::from(self.heights.1)));
        vec![
            ("world", Value::Object(world.fixed())),
            ("selection", Value::Object(selection.goes_through(BLOCKS).fixed())),
            ("settings", Value::Object(settings.fixed())),
            ("noise", heap.host_function("noise", NOISE)),
        ]
    }

    fn call(&mut self, heap: &Heap, function: u32, args: &[Value]) -> Answer {
        let nothing = || Ok(Value::Null);
        let told = |t: &Arc<str>| Ok(heap.text(&**t));
        if function == CONTAINS {
            let p = Given { function: "contains", names: "x, y, z", args }.at(0)?;
            return Ok(Value::Bool(self.test(chunk_of(p)).contains(p)));
        }
        if function == NOISE {
            let g = Given { function: "noise", names: "x, y, z, seed", args };
            let real = |i: usize| {
                if i > 0 && !g.given(i) {
                    return Ok(0.0);
                }
                let n = args.get(i).and_then(Value::as_number).filter(|n| n.is_finite());
                n.ok_or_else(|| g.fail(i, "a number"))
            };
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Any number will do.
            let seed = real(3)? as i64 as u32;
            return Ok(Value::Number(noise([real(0)?, real(1)?, real(2)?], seed)));
        }
        let Some((name, names)) = FUNCTIONS.get(function as usize) else { return Ok(Value::Undefined) };
        let g = Given { function: name, names, args };
        match *name {
            "get" => self.block(g.at(0)?).map_or_else(nothing, |n| told(&self.states[n as usize].text)),
            "name" => self.block(g.at(0)?).map_or_else(nothing, |n| told(&self.states[n as usize].name)),
            "is" => {
                let (p, mask) = (g.at(0)?, g.text(3)?);
                self.mask(mask)?;
                let Some(n) = self.block(p) else { return Ok(Value::Bool(false)) };
                self.matches(mask, p, n).map(Value::Bool)
            }
            "set" => {
                let (p, text) = (g.at(0)?, g.text(3)?);
                self.pattern(text)?;
                let Some((pattern, numbers)) = self.patterns.get(text) else { return Ok(Value::Bool(false)) };
                let state = numbers[pattern.pick_place(p)];
                self.put(p, state).map(Value::Bool)
            }
            "property" => {
                let (p, key) = (g.at(0)?, g.text(3)?);
                let state = self.block(p).map(|n| &self.states[n as usize].state);
                Ok(state.and_then(|s| s.property(key)).map_or(Value::Undefined, |v| heap.text(v)))
            }
            "setProperty" => {
                let (p, key) = (g.at(0)?, g.text(3)?);
                let value = match args.get(4) {
                    Some(Value::Text(t)) => t.as_str().to_owned(),
                    Some(Value::Bool(b)) => b.to_string(),
                    Some(Value::Number(n)) => n.to_string(),
                    _ => return Err(g.fail(4, "a text, a number or true or false")),
                };
                let Some(n) = self.block(p) else { return Ok(Value::Bool(false)) };
                let mut state = self.states[n as usize].state.clone();
                match state.properties.iter_mut().find(|(k, _)| k == key) {
                    Some((_, v)) => *v = value,
                    None => state.properties.push((key.to_owned(), value)),
                }
                if let Some(why) = cubit_registry::state_problem(self.version, &state) {
                    return Err(why);
                }
                let n = self.number(&state);
                self.put(p, n).map(Value::Bool)
            }
            "highest" => {
                let (x, z) = (g.int(0)?, g.int(1)?);
                let mask = if g.given(2) { Some(g.text(2)?) } else { None };
                mask.map_or(Ok(()), |m| self.mask(m))?;
                let Some((bottom, top)) = self.load(chunk_of([x, 0, z])).and_then(|c| c.heights) else {
                    return nothing();
                };
                let mut next = top;
                while next >= bottom {
                    let y = next;
                    next -= 1;
                    let Some(n) = self.block([x, y, z]) else { continue };
                    let hit = match mask {
                        Some(m) => self.matches(m, [x, y, z], n)?,
                        None => !is_air(&self.states[n as usize].state),
                    };
                    if hit {
                        return Ok(Value::Number(f64::from(y)));
                    }
                    // All of a section of one block is like this one, but to a mask that looks around.
                    let alone = mask.is_none_or(|m| self.masks.get(m).is_some_and(|(m, _)| m.by_state()));
                    if y.rem_euclid(16) == 15 && alone && self.is_uniform([x, y, z]) {
                        next = y - 16;
                    }
                }
                nothing()
            }
            "biome" => {
                let biome = self.biome(g.at(0)?);
                Ok(biome.map_or(Value::Null, |b| heap.text(b.strip_prefix("minecraft:").unwrap_or(&b))))
            }
            "setBiome" => {
                let (p, text) = (g.at(0)?, g.text(3)?);
                let biome = crate::stage::biome_name(text);
                let n = match self.biomes.get(&biome) {
                    Some(n) => *n,
                    None => {
                        self.stage.check_biome(&biome).map_err(|e| e.to_string())?;
                        let n = u32::try_from(self.made.biome_names.len()).unwrap_or(0);
                        self.made.biome_names.push(biome.clone());
                        self.biomes.insert(biome, n);
                        n
                    }
                };
                let Some(cell) = self.biome_cell(p) else {
                    self.miss(p);
                    return Ok(Value::Bool(false));
                };
                self.made.chunks.entry(chunk_of(p)).or_default().biomes.insert(cell, (p, n));
                Ok(Value::Bool(true))
            }
            "copy" => {
                let (from, to) = (g.at(0)?, g.at(3)?);
                let Some(n) = self.block(from) else { return Ok(Value::Bool(false)) };
                let data = self.data(from);
                if !self.put(to, n)? {
                    return Ok(Value::Bool(false));
                }
                if let Some(data) = data.filter(|_| from != to) {
                    self.put_data(to, &data)?;
                }
                Ok(Value::Bool(true))
            }
            "data" => {
                let data = self.data(g.at(0)?);
                Ok(data.map_or(Value::Null, |d| {
                    Value::Object(object_of(heap, crate::objects::bedrock_record(&d).unwrap_or(&d)))
                }))
            }
            "setData" => self.set_data(g.at(0)?, g.text(3)?),
            "setItem" => {
                let (p, slot) = (g.at(0)?, g.int(3)?);
                let slot = u8::try_from(slot).map(Slot::Container).map_err(|_| g.fail(3, "0 to 255"))?;
                if matches!(args.get(4), Some(Value::Null)) {
                    return self.edit_data(p, ObjectEdit::RemoveItem { slot });
                }
                let item = g.text(4)?;
                let id = if item.contains(':') { item.to_owned() } else { format!("minecraft:{item}") };
                let count = if g.given(5) { g.int(5)? } else { 1 };
                let count = u8::try_from(count).map_err(|_| g.fail(5, "1 to 99"))?;
                self.edit_data(p, ObjectEdit::SetItem { slot, id, count })
            }
            "setName" => {
                let p = g.at(0)?;
                let name = if matches!(args.get(3), Some(Value::Null)) { "" } else { g.text(3)? };
                self.edit_data(
                    p,
                    ObjectEdit::Name(Some(TextLine::plain(name)).filter(|l| !l.text.is_empty())),
                )
            }
            "setSign" => {
                let p = g.at(0)?;
                let Some(Value::List(lines)) = args.get(3) else { return Err(g.fail(3, "a list of texts")) };
                if lines.len() > 4 {
                    return Err("a sign has four lines".to_owned());
                }
                let mut texts = Vec::new();
                for i in 0..4 {
                    texts.push(TextLine::plain(match lines.get(i) {
                        Value::Text(t) => t.as_str().to_owned(),
                        Value::Number(n) => n.to_string(),
                        Value::Undefined | Value::Null => String::new(),
                        _ => return Err(g.fail(3, "a list of texts")),
                    }));
                }
                let back = args.get(4).is_some_and(Value::truthy);
                self.edit_data(p, ObjectEdit::SignLines { back, lines: texts })
            }
            "entities" => self.entities(heap),
            "entityData" => {
                let (id, near) = self.entity(args.first())?;
                match self.stage.object(self.dimension, crate::objects::ObjectKey::Entity(id), near) {
                    Ok(Some((data, _))) => {
                        let data = crate::objects::bedrock_record(&data).unwrap_or(&data);
                        Ok(Value::Object(object_of(heap, data)))
                    }
                    Ok(None) => nothing(),
                    Err(e) => {
                        self.failed.get_or_insert(e);
                        nothing()
                    }
                }
            }
            "removeEntity" => {
                let (id, near) = self.entity(args.first())?;
                self.made.removed_in.insert(chunk_of(near));
                Ok(Value::Bool(self.made.removed.insert(id)))
            }
            "summon" => {
                let at = [g.real(0)?, g.real(1)?, g.real(2)?];
                let text = if g.given(4) { Some(g.text(4)?) } else { None };
                self.summon(at, g.text(3)?, text)
            }
            _ => Ok(Value::Undefined),
        }
    }

    fn next(&mut self, heap: &Heap, what: u32, place: u64) -> Option<(u64, Value)> {
        let o = heap.object();
        let put = |key: &str, v: i32| o.set(&key.into(), Value::Number(f64::from(v)));
        let after = if what == COLUMNS {
            let (after, [x, z]) = self.column_after(place)?;
            put("x", x);
            put("z", z);
            after
        } else {
            let (after, [x, y, z]) = self.block_after(place)?;
            put("x", x);
            put("y", y);
            put("z", z);
            after
        };
        Some((after, Value::Object(o)))
    }

    fn print(&mut self, line: &str) {
        if self.lines.len() < LINES_MAX {
            self.lines.push(line.to_owned());
        } else {
            self.more_lines += 1;
        }
    }

    fn stopped(&self) -> bool {
        self.progress.is_cancelled()
    }

    fn tick(&mut self) -> std::result::Result<(), String> {
        if self.progress.is_cancelled() {
            return Err("stopped".to_owned());
        }
        match &self.failed {
            Some(e) => Err(e.to_string()),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_smooth_and_its_own_for_each_seed() {
        let mut far: f64 = 0.0;
        for i in 0..4000 {
            let p = [f64::from(i) * 0.173, f64::from(i % 37) * 0.31, f64::from(i % 11) * -0.77];
            let n = noise(p, 5);
            assert!((-1.1..=1.1).contains(&n));
            far = far.max(n.abs());
            let near = noise([p[0] + 1e-4, p[1], p[2]], 5);
            assert!((n - near).abs() < 1e-2, "{p:?}: {n} {near}");
        }
        assert!(far > 0.5, "{far}");
        assert!((noise([0.4, 0.3, 0.2], 1) - noise([0.4, 0.3, 0.2], 2)).abs() > 1e-9);
        assert!(noise([3.0, 4.0, 5.0], 1).abs() < 1e-12, "0 at every corner");
    }

    #[test]
    fn blocks_are_split_outside_their_properties() {
        assert_eq!(split_blocks("a[x=1,y=2], 3 b,,c"), ["a[x=1,y=2]", "3 b", "c"]);
    }
}
