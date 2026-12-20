//! Blocks written into a Bedrock world, given as the Java states Cubit's
//! tools work on.
//!
//! [`World::set_blocks`] turns blocks to set into the database changes that
//! set them, as the game itself would store them:
//!
//! - A position that already reads as the Java state asked for is left as
//!   it is, so a Bedrock state Java has no exact form for is never touched
//!   by an edit that does not change it.
//! - Any other is written as the Bedrock state the game has for the Java
//!   state ([`cubit_registry::bedrock::bedrock_state`]; refused for the few
//!   the game does not have, [`cubit_registry::bedrock::in_game`]), its properties
//!   sorted, with the block state version the game writes
//!   ([`BLOCK_STATE_VERSION`]). A waterlogged Java state, and a block Java
//!   keeps in water without saying so (kelp, seagrass, a bubble column),
//!   puts water in the second layer, where Bedrock keeps it. So does a
//!   block that replaces water, where the game keeps the water it is placed
//!   in ([`cubit_registry::bedrock::holds_water`]: a skull does, stone does
//!   not) and its Java state has no `waterlogged` to say otherwise; it reads
//!   back as the same Java state. Any other write clears the second layer.
//! - Sub-chunks are written as version 9, each layer with the fewest bits
//!   its palette needs and no palette entry it does not use; a second layer
//!   left with nothing but air is dropped. A sub-chunk not stored yet (all
//!   air) is made where a block is set in it.
//! - The height of each column changed is worked out again from its
//!   blocks, passing over those the game passes over
//!   ([`cubit_registry::bedrock::counts_for_height`]); water in the second
//!   layer counts, as the game counts it.
//! - A block entity at a position whose block changed is removed: it
//!   belonged to the block that was there. Where Bedrock keeps part of the
//!   new block's Java state in a block entity (a bed's colour, a chest's
//!   half: [`crate::block_data`]), the block gets the one the game makes for
//!   it, that part set; one carried along by a copy or a move keeps what
//!   else it holds and gets that part. A chest is written as half of a
//!   double chest only where its other half is there after the edit, and a
//!   piston as extended only where its head is in front of it, as the game
//!   keeps neither without the other part (it does away with a piston
//!   extended without its head).
//!
//! [`World::edit`] also sets biomes, each box of blocks to a Java biome
//! written as the Bedrock biome number read back as it
//! ([`cubit_registry::bedrock::bedrock_biome`]; refused for a biome Bedrock
//! does not have). Bedrock keeps a biome for every block, so a box sets
//! exactly its blocks. Each changed sub-chunk's biomes are stored as the
//! game stores them ([`crate::Biomes::of_values`]), and one above it stored
//! as 'the same as below' is stored as its own, so it keeps its biomes.
//!
//! Only chunks the game has generated are written. Light, entities and
//! pending ticks are left for the game, as it works them out or checks them
//! when it loads the chunk.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, HashMap};

use cubit_chunk::BlockState;
use cubit_leveldb::Change;
use cubit_nbt::{Compound, Flavor, NamedTag, Tag};
use cubit_registry::bedrock::{self as table, Value};

use crate::block_data;
use crate::data_3d::Data3d;
use crate::java::{is_water, java_at, state_parts};
use crate::key::{ChunkKey, Dimension, tag};
use crate::storage;
use crate::sub_chunk::{Layer, SubChunk};
use crate::world::{BlockEntities, Error, Result, World, highest_sub_chunk, lowest_sub_chunk, position_of};

/// The block state version Bedrock 1.26.70 writes with every block state.
pub const BLOCK_STATE_VERSION: i32 = 18_168_865;

/// A Bedrock block entity to put at a block, replacing the one there: its
/// Bedrock data, as a world stores it; its `x`, `y` and `z` are set to the
/// block's.
#[derive(Clone, Debug, PartialEq)]
pub struct PutBlockEntity {
    pub dimension: Dimension,
    pub at: [i32; 3],
    pub data: Compound,
}

/// A block to set: where, and the Java state.
#[derive(Clone, Debug, PartialEq)]
pub struct SetBlock {
    pub dimension: Dimension,
    pub at: [i32; 3],
    pub state: BlockState,
}

/// Blocks from `from` to `to` (both included) set to a Java biome, such as
/// `minecraft:desert`.
#[derive(Clone, Debug, PartialEq)]
pub struct SetBiome {
    pub dimension: Dimension,
    pub from: [i32; 3],
    pub to: [i32; 3],
    pub biome: String,
}

/// What one save writes: blocks, Bedrock block entities put at their
/// blocks after the blocks are set (such as a chest's, carried to where a
/// move put the chest), and biomes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edits {
    pub blocks: Vec<SetBlock>,
    pub block_entities: Vec<PutBlockEntity>,
    /// Blocks that lose their data though they stay, such as a chest emptied:
    /// they get what a new one has.
    pub emptied: Vec<(Dimension, [i32; 3])>,
    pub biomes: Vec<SetBiome>,
}

/// One chunk's part of [`Edits`]: biome boxes clipped to the chunk, with
/// the Bedrock biome number.
#[derive(Default)]
struct ChunkEdits<'a> {
    blocks: Vec<&'a SetBlock>,
    block_entities: Vec<&'a PutBlockEntity>,
    emptied: Vec<[i32; 3]>,
    biomes: Vec<([i32; 3], [i32; 3], u32)>,
}

fn refused(reason: impl Into<String>) -> Error {
    Error::Refused { reason: reason.into() }
}

/// Sets each box of `biomes` (within one chunk) to its biome number in
/// `data`; whether anything changed.
fn set_biomes(data: &mut Data3d, dimension: Dimension, biomes: &[([i32; 3], [i32; 3], u32)]) -> Result<bool> {
    let low = i32::from(lowest_sub_chunk(dimension));
    let mut subs: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
    let local = |v: i32| v.rem_euclid(16).unsigned_abs() as usize;
    for &(from, to, id) in biomes {
        for sy in from[1].div_euclid(16)..=to[1].div_euclid(16) {
            let sub = usize::try_from(sy - low)
                .map_err(|_| refused(format!("sub-chunk {sy} is below the world")))?;
            let values = match subs.entry(sub) {
                Entry::Occupied(e) => e.into_mut(),
                Entry::Vacant(e) => e.insert(
                    data.biome_values(sub)
                        .ok_or_else(|| refused(format!("no biomes stored for sub-chunk {sy}")))?,
                ),
            };
            for y in from[1].max(sy * 16)..=to[1].min(sy * 16 + 15) {
                for x in from[0]..=to[0] {
                    for z in from[2]..=to[2] {
                        values[storage::index(local(x), local(y), local(z))] = id;
                    }
                }
            }
        }
    }
    let mut changed = false;
    for (sub, values) in subs {
        changed |= data.set_biome_values(sub, &values).map_err(refused)?;
    }
    Ok(changed)
}

/// A Bedrock block state as the game stores it: `name`, `states` with its
/// properties sorted, `version`.
fn bedrock_tag(name: &str, properties: &[(&str, Value)]) -> NamedTag {
    let mut states = Compound::new();
    let mut sorted: Vec<&(&str, Value)> = properties.iter().collect();
    sorted.sort_by_key(|(k, _)| *k);
    for (k, v) in sorted {
        let value = match v {
            Value::Byte(b) => Tag::Byte(*b),
            Value::Int(i) => Tag::Int(*i),
            Value::String(s) => Tag::String((*s).into()),
        };
        states.insert(*k, value);
    }
    let mut root = Compound::new();
    root.insert("name", Tag::String(name.into()));
    root.insert("states", Tag::Compound(states));
    root.insert("version", Tag::Int(BLOCK_STATE_VERSION));
    NamedTag::new(Tag::Compound(root))
}

fn air() -> NamedTag {
    bedrock_tag("minecraft:air", &[])
}

/// Still water, as the game keeps it in the second layer.
fn water() -> NamedTag {
    bedrock_tag("minecraft:water", &[("liquid_depth", Value::Int(0))])
}

/// Still water, as the game keeps it in the second layer.
pub(crate) fn water_tag() -> NamedTag {
    water()
}

/// The Bedrock state a complete Java state is written as; `None` where
/// Cubit knows no Bedrock form, or the form is a block the game has not.
pub(crate) fn bedrock_tag_of(java: &BlockState) -> Option<NamedTag> {
    let bedrock = table::bedrock_state(java)?;
    table::in_game(bedrock.name).then(|| bedrock_tag(bedrock.name, &bedrock.properties))
}

/// Whether a Java state stands in water: waterlogged, or a block Java keeps
/// in water without saying so (kelp, seagrass, a bubble column), which
/// Bedrock keeps with water in the second layer.
pub(crate) fn in_water(state: &BlockState) -> bool {
    state.property("waterlogged") == Some("true")
        || matches!(
            state.name.as_str(),
            "minecraft:kelp"
                | "minecraft:kelp_plant"
                | "minecraft:seagrass"
                | "minecraft:tall_seagrass"
                | "minecraft:bubble_column"
        )
}

/// The second layer of a position written with `wanted` (Bedrock block
/// `name`) where `first` and `second` were: water for a state in water, and
/// where a block that holds water replaces water and its Java state cannot
/// say it is dry; air otherwise.
fn second_layer(wanted: &BlockState, name: &str, first: &NamedTag, second: &NamedTag) -> NamedTag {
    let was_wet = is_water(first) || is_water(second);
    let keeps_water = was_wet && wanted.property("waterlogged").is_none() && table::holds_water(name);
    if in_water(wanted) || keeps_water { water() } else { air() }
}

fn is_air(state: &NamedTag) -> bool {
    state_parts(state).0 == "minecraft:air"
}

/// A sub-chunk being edited: each state it holds once, and each layer as
/// the state of every position.
struct Blocks {
    states: Vec<NamedTag>,
    /// The place in `states` of each, by its bytes.
    places: HashMap<Vec<u8>, u16>,
    layers: [Vec<u16>; 2],
}

impl Blocks {
    fn of(sub: Option<&SubChunk>) -> Self {
        let mut blocks =
            Self { states: Vec::new(), places: HashMap::new(), layers: [Vec::new(), Vec::new()] };
        let air = blocks.place(&air());
        for n in 0..2 {
            blocks.layers[n] = match sub.and_then(|s| s.layers.get(n)) {
                Some(l) => {
                    let places: Vec<u16> = l.palette.iter().map(|s| blocks.place(s)).collect();
                    l.indices.iter().map(|&i| places[usize::from(i)]).collect()
                }
                None => vec![air; storage::VOLUME],
            };
        }
        blocks
    }

    /// The place of a state, added where it is new. A sub-chunk has 4096
    /// positions in each layer, so places fit.
    fn place(&mut self, state: &NamedTag) -> u16 {
        let key = cubit_nbt::to_vec(state, Flavor::Bedrock).unwrap_or_default();
        let next = u16::try_from(self.states.len()).unwrap_or(u16::MAX);
        *self.places.entry(key).or_insert_with(|| {
            self.states.push(state.clone());
            next
        })
    }

    fn state(&self, layer: usize, i: usize) -> &NamedTag {
        &self.states[usize::from(self.layers[layer][i])]
    }

    /// The sub-chunk, version 9, or 8 in a chunk of before 1.18: each layer
    /// with only the states it uses, in the order first used, and the fewest
    /// bits; an all-air second layer left out.
    fn to_sub_chunk(&self, y: i8, shallow: bool) -> SubChunk {
        let layer = |cells: &[u16]| {
            let mut palette: Vec<NamedTag> = Vec::new();
            let mut seen: Vec<Option<u16>> = vec![None; self.states.len()];
            let indices = cells
                .iter()
                .map(|&c| {
                    let c = usize::from(c);
                    *seen[c].get_or_insert_with(|| {
                        palette.push(self.states[c].clone());
                        u16::try_from(palette.len() - 1).unwrap_or(u16::MAX)
                    })
                })
                .collect();
            Layer {
                bits: storage::bits_for(palette.len()),
                runtime: false,
                indices,
                palette,
                unused: Vec::new(),
            }
        };
        let air: Vec<bool> = self.states.iter().map(is_air).collect();
        let mut layers = vec![layer(&self.layers[0])];
        if !self.layers[1].iter().all(|&c| air[usize::from(c)]) {
            layers.push(layer(&self.layers[1]));
        }
        let (version, y) = if shallow { (8, None) } else { (9, Some(y)) };
        SubChunk { version, y, layers, numbers: None }
    }
}

/// Which positions of a sub-chunk count for a column's height: by the
/// block, or by water in its second layer, as the game counts them.
fn counted(layers: [(&[NamedTag], &[u16]); 2]) -> Vec<bool> {
    let verdicts = |states: &[NamedTag], test: &dyn Fn(&NamedTag) -> bool| -> Vec<bool> {
        states.iter().map(test).collect()
    };
    let solid = verdicts(layers[0].0, &|s| table::counts_for_height(&state_parts(s).0));
    let wet = verdicts(layers[1].0, &is_water);
    let hit = |of: &[bool], cells: &[u16], i: usize| cells.get(i).is_some_and(|&c| of[usize::from(c)]);
    (0..storage::VOLUME).map(|i| hit(&solid, layers[0].1, i) || hit(&wet, layers[1].1, i)).collect()
}

/// A sub-chunk and what both its layers hold at a position, as places in [`Blocks::states`].
type Cell = (i8, u16, u16);

/// A Java state to set, made ready once however many blocks are set to it.
struct Ready {
    wanted: BlockState,
    /// Whether Bedrock keeps part of it in a block entity.
    in_entity: bool,
}

impl World {
    /// The database changes that set `blocks`, in one write batch's worth;
    /// none where every block is already as asked. Refused, with nothing
    /// changed, where a block lies outside its dimension's heights or in a
    /// chunk the game has not generated, or where a state has no Bedrock form.
    pub fn set_blocks(&self, blocks: &[SetBlock]) -> Result<Vec<Change>> {
        self.edit(&Edits { blocks: blocks.to_vec(), ..Edits::default() })
    }

    /// [`World::set_blocks`] for `edits.blocks`, then each of
    /// `edits.block_entities` put at its block (a changed block whose
    /// position gets none loses the one it had), and `edits.biomes` set.
    /// Refused, with nothing changed, as [`World::set_blocks`] is, and for a
    /// biome Bedrock does not have or a chunk with no `Data3D` record.
    pub fn edit(&self, edits: &Edits) -> Result<Vec<Change>> {
        self.edit_with(edits, &|_, _| None)
    }

    /// [`World::edit`] while other chunks are still to be written:
    /// `elsewhere` gives the Java state that will be at a block outside the
    /// edits, for a chest there to be the other half of one here; where it
    /// gives none, the world's own counts.
    pub fn edit_with(
        &self,
        edits: &Edits,
        elsewhere: &dyn Fn(Dimension, [i32; 3]) -> Option<BlockState>,
    ) -> Result<Vec<Change>> {
        let mut by_chunk: BTreeMap<(i32, i32, i32), ChunkEdits<'_>> = BTreeMap::new();
        let check = |dimension: Dimension, y: i32| -> Result<()> {
            let (low, high) = (
                i32::from(lowest_sub_chunk(dimension)) * 16,
                i32::from(highest_sub_chunk(dimension)) * 16 + 15,
            );
            if (low..=high).contains(&y) {
                Ok(())
            } else {
                Err(refused(format!("y {y} is outside the {} (y {low} to {high})", dimension.name())))
            }
        };
        for b in &edits.blocks {
            let [x, y, z] = b.at;
            check(b.dimension, y)?;
            by_chunk.entry((b.dimension.0, x.div_euclid(16), z.div_euclid(16))).or_default().blocks.push(b);
        }
        for e in &edits.block_entities {
            let [x, y, z] = e.at;
            check(e.dimension, y)?;
            by_chunk
                .entry((e.dimension.0, x.div_euclid(16), z.div_euclid(16)))
                .or_default()
                .block_entities
                .push(e);
        }
        for &(dimension, at) in &edits.emptied {
            by_chunk
                .entry((dimension.0, at[0].div_euclid(16), at[2].div_euclid(16)))
                .or_default()
                .emptied
                .push(at);
        }
        for b in &edits.biomes {
            let id = table::bedrock_biome(&b.biome).ok_or_else(|| {
                refused(format!(
                    "Bedrock has no biome {}: its End has one biome, minecraft:the_end, and it has no void",
                    b.biome
                ))
            })?;
            let (from, to) =
                ([0, 1, 2].map(|i| b.from[i].min(b.to[i])), [0, 1, 2].map(|i| b.from[i].max(b.to[i])));
            check(b.dimension, from[1])?;
            check(b.dimension, to[1])?;
            for cx in from[0].div_euclid(16)..=to[0].div_euclid(16) {
                for cz in from[2].div_euclid(16)..=to[2].div_euclid(16) {
                    let low = [from[0].max(cx * 16), from[1], from[2].max(cz * 16)];
                    let high = [to[0].min(cx * 16 + 15), to[1], to[2].min(cz * 16 + 15)];
                    by_chunk.entry((b.dimension.0, cx, cz)).or_default().biomes.push((low, high, id));
                }
            }
        }
        // Each block as it will be, for a chest to find its other half.
        let finally: HashMap<(i32, [i32; 3]), BlockState> = edits
            .blocks
            .iter()
            // A half and a piston's head, for `paired` to find: the rest is never asked for.
            .filter(|b| block_data::may_complete(&b.state))
            .map(|b| {
                (
                    (b.dimension.0, b.at),
                    cubit_registry::complete(&b.state, table::JAVA_DATA_VERSION).into_owned(),
                )
            })
            .collect();
        // A block edited to something else is no other half, whatever the world holds there.
        // Gathered when first asked for: most edits hold no block with another half.
        let edited: std::cell::OnceCell<std::collections::HashSet<(i32, [i32; 3])>> =
            std::cell::OnceCell::new();
        let is_edited = |dimension: Dimension, p: [i32; 3]| {
            edited
                .get_or_init(|| edits.blocks.iter().map(|b| (b.dimension.0, b.at)).collect())
                .contains(&(dimension.0, p))
        };
        let paired = |dimension: Dimension, at: [i32; 3], java: &BlockState| -> bool {
            block_data::other_part(java, at).is_some_and(|p| match finally.get(&(dimension.0, p)) {
                Some(other) => block_data::completes(java, other),
                None if is_edited(dimension, p) => false,
                None => elsewhere(dimension, p)
                    .or_else(|| self.java_block_at(dimension, p).ok().flatten())
                    .is_some_and(|other| block_data::completes(java, &other)),
            })
        };
        let mut changes = Vec::new();
        for ((dim, cx, cz), chunk) in by_chunk {
            changes.extend(self.set_in_chunk(Dimension(dim), cx, cz, &chunk, &paired)?);
        }
        Ok(changes)
    }

    fn set_in_chunk(
        &self,
        dimension: Dimension,
        cx: i32,
        cz: i32,
        edits: &ChunkEdits<'_>,
        paired: &dyn Fn(Dimension, [i32; 3], &BlockState) -> bool,
    ) -> Result<Vec<Change>> {
        let list = &edits.blocks;
        // What the world's block entities say of their blocks' Java states.
        let entities = self.state_entities(dimension, cx, cz)?;
        let entity_at = |at: [i32; 3]| entities.iter().find(|(p, _)| *p == at).map(|(_, e)| e);
        if !self.has_chunk(dimension, cx, cz) {
            return Err(refused(format!(
                "chunk {cx} {cz} of the {} has not been generated by the game",
                dimension.name()
            )));
        }
        let shallow = self.is_shallow(dimension, cx, cz);
        if shallow && dimension == Dimension::OVERWORLD && list.iter().any(|b| b.at[1] < 0) {
            return Err(refused(format!(
                "chunk {cx} {cz} is from before 1.18: the game has its land below y 0 still to make"
            )));
        }
        let mut subs: BTreeMap<i8, (Blocks, bool)> = BTreeMap::new();
        let mut columns: std::collections::BTreeSet<(usize, usize)> = std::collections::BTreeSet::new();
        let mut changed_at: Vec<[i32; 3]> = Vec::new();
        // The changed blocks a block entity goes with: those whose state is in one, and those given one.
        let mut changed_to: HashMap<[i32; 3], BlockState> = HashMap::new();
        let given: std::collections::HashSet<[i32; 3]> = edits.block_entities.iter().map(|p| p.at).collect();
        let mut ready: Vec<Ready> = Vec::new();
        let mut ready_at: HashMap<&BlockState, usize> = HashMap::new();
        // What each pair of layers reads as, by sub-chunk: most of a chunk is the same few states.
        let mut reads: HashMap<Cell, BlockState> = HashMap::new();
        // And what each state set over such a pair is written as.
        let mut written: HashMap<(usize, Cell), (u16, u16)> = HashMap::new();
        for b in list.iter() {
            let [x, y, z] = b.at;
            let sy = i8::try_from(y.div_euclid(16)).map_err(|_| refused(format!("y {y} is out of range")))?;
            let (blocks, dirty) = match subs.entry(sy) {
                Entry::Occupied(e) => e.into_mut(),
                Entry::Vacant(e) => {
                    e.insert((Blocks::of(self.sub_chunk(dimension, cx, cz, sy)?.as_ref()), false))
                }
            };
            let local = |v: i32| v.rem_euclid(16).unsigned_abs() as usize;
            let i = storage::index(local(x), local(y), local(z));
            let n = *ready_at.entry(&b.state).or_insert_with(|| {
                let wanted = cubit_registry::complete(&b.state, table::JAVA_DATA_VERSION).into_owned();
                let in_entity = block_data::block_entity(&wanted, b.at, None, false).is_some();
                ready.push(Ready { wanted, in_entity });
                ready.len() - 1
            });
            let Ready { wanted, in_entity } = &ready[n];
            let cell = (sy, blocks.layers[0][i], blocks.layers[1][i]);
            let mut note = || {
                columns.insert((local(x), local(z)));
                changed_at.push(b.at);
                if *in_entity || given.contains(&b.at) {
                    changed_to.insert(b.at, wanted.clone());
                }
            };
            let entity = entity_at(b.at);
            if entity.is_none()
                && let Some(&(first, second)) = written.get(&(n, cell))
            {
                (blocks.layers[0][i], blocks.layers[1][i]) = (first, second);
                *dirty = true;
                note();
                continue;
            }
            let read =
                reads.entry(cell).or_insert_with(|| java_at(blocks.state(0, i), Some(blocks.state(1, i))));
            let with_entity = entity.map(|e| block_data::java_with_entity(read.clone(), e, b.at));
            let read = with_entity.as_ref().unwrap_or(read);
            if read == wanted {
                continue;
            }
            let bedrock = table::bedrock_state(wanted)
                .ok_or_else(|| refused(format!("{wanted} has no Bedrock form Cubit knows")))?;
            if !table::in_game(bedrock.name) {
                return Err(refused(format!(
                    "{wanted} would be {}, which Bedrock {} does not have",
                    bedrock.name,
                    table::BEDROCK_VERSION
                )));
            }
            let second = second_layer(wanted, bedrock.name, blocks.state(0, i), blocks.state(1, i));
            blocks.layers[1][i] = blocks.place(&second);
            blocks.layers[0][i] = blocks.place(&bedrock_tag(bedrock.name, &bedrock.properties));
            if entity.is_none() {
                written.insert((n, cell), (blocks.layers[0][i], blocks.layers[1][i]));
            }
            *dirty = true;
            note();
        }
        let mut changes = Vec::new();
        for (sy, (blocks, dirty)) in &subs {
            if *dirty {
                let bytes = blocks
                    .to_sub_chunk(*sy, shallow)
                    .write()
                    .map_err(|e| refused(format!("a block state: {e}")))?;
                changes.push(Change::Put(ChunkKey::sub_chunk(dimension, cx, cz, *sy).to_bytes(), bytes));
            }
        }
        // Heights and biomes share the chunk's one Data3D record.
        let mut data = self.data_3d(dimension, cx, cz)?;
        let mut data_changed = false;
        if !changes.is_empty()
            && let Some(data) = data.as_mut()
        {
            data_changed |= self.heights_into(data, dimension, cx, cz, &subs, &columns)?;
        }
        if !edits.biomes.is_empty() {
            let data = data.as_mut().ok_or_else(|| {
                refused(format!("chunk {cx} {cz} keeps no biomes Cubit can write (no Data3D record)"))
            })?;
            data_changed |= set_biomes(data, dimension, &edits.biomes)?;
        }
        if data_changed && let Some(data) = data {
            let (t, record) = if shallow {
                (tag::DATA_2D, self.shallow_data(dimension, cx, cz, &data)?)
            } else {
                (tag::DATA_3D, data.write())
            };
            changes.push(Change::Put(ChunkKey::new(dimension, cx, cz, t).to_bytes(), record));
        }
        if !changes.is_empty() {
            changes.extend(self.out_of_terrain(dimension, cx, cz, &changes)?);
        }
        // The block entities to put: those carried along, and those the new blocks' states decide part of.
        let mut puts: Vec<PutBlockEntity> = edits.block_entities.iter().map(|p| (*p).clone()).collect();
        for put in &mut puts {
            let state = match changed_to.get(&put.at) {
                Some(s) => Some(s.clone()),
                None => self.java_block_at(dimension, put.at)?,
            };
            if let Some(data) = state.and_then(|s| {
                block_data::block_entity(&s, put.at, Some(&put.data), paired(dimension, put.at, &s))
            }) {
                put.data = data;
            }
        }
        for &at in edits.emptied.iter().filter(|at| !changed_to.contains_key(*at)) {
            if puts.iter().any(|p| p.at == at) {
                continue;
            }
            changed_at.push(at);
            // What the block's own state says of it stays.
            let state = self.java_block_at(dimension, at)?;
            if let Some(data) =
                state.and_then(|s| block_data::block_entity(&s, at, None, paired(dimension, at, &s)))
            {
                puts.push(PutBlockEntity { dimension, at, data });
            }
        }
        for (at, state) in &changed_to {
            if puts.iter().any(|p| p.at == *at) {
                continue;
            }
            if let Some(data) = block_data::block_entity(state, *at, None, paired(dimension, *at, state)) {
                puts.push(PutBlockEntity { dimension, at: *at, data });
            }
        }
        // In position order, so the record does not depend on the order of the edits.
        puts.sort_by_key(|p| (p.at[1], p.at[2], p.at[0]));
        changes.extend(self.block_entities_after(dimension, cx, cz, &changed_at, &puts)?);
        Ok(changes)
    }

    /// The `Data2D` record of a chunk of before 1.18 with the heights and biomes of `data`.
    fn shallow_data(&self, dimension: Dimension, cx: i32, cz: i32, data: &Data3d) -> Result<Vec<u8>> {
        let was = self.data_2d(dimension, cx, cz)?;
        let mut record = was.ok_or_else(|| refused(format!("chunk {cx} {cz} keeps no heights")))?;
        record.set(data, dimension);
        Ok(record.without_colours().write())
    }

    /// A chunk of before 1.0 as sub-chunks, where `changes` edit it: its one
    /// record goes, and what they do not write of it is written beside them.
    fn out_of_terrain(
        &self,
        dimension: Dimension,
        cx: i32,
        cz: i32,
        changes: &[Change],
    ) -> Result<Vec<Change>> {
        if self.terrain(dimension, cx, cz)?.is_none() {
            return Ok(Vec::new());
        }
        let key = |t| ChunkKey::new(dimension, cx, cz, t).to_bytes();
        let mut out = vec![Change::Delete(key(tag::LEGACY_TERRAIN))];
        let mut add = |key: Vec<u8>, bytes: Vec<u8>| {
            if !changes.iter().any(|c| matches!(c, Change::Put(k, _) if *k == key)) {
                out.push(Change::Put(key, bytes));
            }
        };
        for sy in 0..8 {
            if let Some(sub) = self.sub_chunk(dimension, cx, cz, sy)? {
                let bytes = sub.write().map_err(|e| refused(format!("a block state: {e}")))?;
                add(ChunkKey::sub_chunk(dimension, cx, cz, sy).to_bytes(), bytes);
            }
        }
        if let Some(data) = self.data_3d(dimension, cx, cz)? {
            add(key(tag::DATA_2D), self.shallow_data(dimension, cx, cz, &data)?);
        }
        Ok(out)
    }

    /// Works out again the heights of `columns` in `data` from their blocks
    /// as edited; whether any came out other than stored.
    fn heights_into(
        &self,
        data: &mut Data3d,
        dimension: Dimension,
        cx: i32,
        cz: i32,
        edited: &BTreeMap<i8, (Blocks, bool)>,
        columns: &std::collections::BTreeSet<(usize, usize)>,
    ) -> Result<bool> {
        let (low, high) = (lowest_sub_chunk(dimension), highest_sub_chunk(dimension));
        // The first layer of each sub-chunk, top down: as edited, else as stored.
        let mut stored: BTreeMap<i8, SubChunk> = BTreeMap::new();
        for sy in low..=high {
            if !edited.contains_key(&sy)
                && let Some(sub) = self.sub_chunk(dimension, cx, cz, sy)?
            {
                stored.insert(sy, sub);
            }
        }
        let subs: Vec<(i8, Vec<bool>)> = (low..=high)
            .rev()
            .filter_map(|sy| match edited.get(&sy) {
                Some((b, _)) => Some((sy, counted([(&b.states, &b.layers[0]), (&b.states, &b.layers[1])]))),
                None => stored.get(&sy).map(|s| {
                    let layer = |n: usize| {
                        s.layers.get(n).map_or((&[][..], &[][..]), |l| (&l.palette[..], &l.indices[..]))
                    };
                    (sy, counted([layer(0), layer(1)]))
                }),
            })
            .collect();
        let before = data.heights;
        for &(x, z) in columns {
            let top = subs.iter().find_map(|(sy, counts)| {
                (0..16usize).rev().find(|&y| counts[storage::index(x, y, z)]).map(|y| (*sy, y))
            });
            data.heights[z * 16 + x] =
                top.map_or(0, |(sy, y)| i16::from(sy - low) * 16 + i16::try_from(y).unwrap_or(0) + 1);
        }
        Ok(before != data.heights)
    }

    /// The chunk's block entity record without those at `positions`, as a
    /// changed block's block entity belonged to the block that was there,
    /// and with `puts` in place of any at theirs. None where it comes out
    /// unchanged; a deletion where none is left.
    fn block_entities_after(
        &self,
        dimension: Dimension,
        cx: i32,
        cz: i32,
        positions: &[[i32; 3]],
        puts: &[PutBlockEntity],
    ) -> Result<Option<Change>> {
        let (bytes, entities) = match self.block_entities(dimension, cx, cz)? {
            Some(BlockEntities { bytes, entities }) => (bytes, entities),
            None => (Vec::new(), Vec::new()),
        };
        let gone = |e: &NamedTag| {
            position_of(e).is_some_and(|p| {
                positions.iter().chain(puts.iter().map(|put| &put.at)).any(|q| q.map(i64::from) == p)
            })
        };
        let removed = entities.iter().filter(|(e, _)| gone(e)).count();
        if removed == 0 && puts.is_empty() {
            return Ok(None);
        }
        let key = ChunkKey::new(dimension, cx, cz, tag::BLOCK_ENTITY).to_bytes();
        let mut kept: Vec<u8> = entities
            .iter()
            .filter(|(e, _)| !gone(e))
            .flat_map(|(_, span)| bytes[span.clone()].iter().copied())
            .collect();
        for put in puts {
            let mut data = put.data.clone();
            for (k, v) in ["x", "y", "z"].into_iter().zip(put.at) {
                data.insert(k, Tag::Int(v));
            }
            cubit_nbt::write_into(&mut kept, &NamedTag::new(Tag::Compound(data)), Flavor::Bedrock)
                .map_err(|e| refused(format!("a block entity: {e}")))?;
        }
        if kept == bytes {
            return Ok(None);
        }
        Ok(Some(if kept.is_empty() { Change::Delete(key) } else { Change::Put(key, kept) }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A state the game wrote (Bedrock 1.26.70, in a world of the corpus): Cubit's form of it is the same bytes.
    #[test]
    fn a_state_is_written_as_the_game_writes_it() {
        let ours = bedrock_tag("minecraft:oak_log", &[("pillar_axis", Value::String("y"))]);
        let mut states = Compound::new();
        states.insert("pillar_axis", Tag::String("y".into()));
        let mut root = Compound::new();
        root.insert("name", Tag::String("minecraft:oak_log".into()));
        root.insert("states", Tag::Compound(states));
        root.insert("version", Tag::Int(18_168_865));
        let game = NamedTag::new(Tag::Compound(root));
        assert_eq!(
            cubit_nbt::to_vec(&ours, Flavor::Bedrock).unwrap(),
            cubit_nbt::to_vec(&game, Flavor::Bedrock).unwrap()
        );
        // Properties are sorted, whatever order they come in.
        let button = bedrock_tag(
            "minecraft:acacia_button",
            &[("facing_direction", Value::Int(1)), ("button_pressed_bit", Value::Byte(0))],
        );
        let keys: Vec<String> = button
            .tag
            .as_compound()
            .unwrap()
            .get_compound("states")
            .unwrap()
            .iter()
            .map(|(k, _)| k.to_string_lossy().into_owned())
            .collect();
        assert_eq!(keys, ["button_pressed_bit", "facing_direction"]);
    }

    #[test]
    fn layers_keep_only_what_they_use_with_the_fewest_bits() {
        let stone = bedrock_tag("minecraft:stone", &[]);
        // A sub-chunk of air and stone with water in its second layer at one position.
        let mut blocks = Blocks::of(None);
        let stone_at = blocks.place(&stone);
        blocks.layers[0][storage::index(1, 2, 3)] = stone_at;
        blocks.layers[1][storage::index(1, 2, 3)] = blocks.place(&water());
        let sub = blocks.to_sub_chunk(-2, false);
        assert_eq!((sub.version, sub.y, sub.layers.len()), (9, Some(-2), 2));
        assert_eq!((sub.layers[0].bits, sub.layers[0].palette.len()), (1, 2));
        assert_eq!(sub.layers[0].state(1, 2, 3), Some(&stone));
        assert_eq!(sub.layers[1].state(1, 2, 3), Some(&water()));
        // It reads back as written.
        assert_eq!(SubChunk::read(&sub.write().unwrap()).unwrap(), sub);
        // The water gone, the second layer is left out; all stone takes no bits.
        blocks.layers[1][storage::index(1, 2, 3)] = blocks.place(&air());
        blocks.layers[0] = vec![stone_at; storage::VOLUME];
        let sub = blocks.to_sub_chunk(0, false);
        assert_eq!(sub.layers.len(), 1);
        assert_eq!((sub.layers[0].bits, sub.layers[0].palette.len()), (0, 1));
        assert_eq!(SubChunk::read(&sub.write().unwrap()).unwrap(), sub);
    }

    #[test]
    fn water_stays_where_the_game_would_keep_it() {
        let state = |t: &str| -> BlockState { t.parse().unwrap() };
        let stone = bedrock_tag("minecraft:stone", &[]);
        // Into water: a skull keeps it, stone does not.
        assert_eq!(
            second_layer(
                &state("minecraft:skeleton_skull[powered=false,rotation=0]"),
                "minecraft:skeleton_skull",
                &water(),
                &air()
            ),
            water()
        );
        assert_eq!(second_layer(&state("minecraft:stone"), "minecraft:stone", &water(), &air()), air());
        // A Java state that says it is dry is dry, even in water.
        let fence = "minecraft:oak_fence[east=false,north=false,south=false,waterlogged=false,west=false]";
        assert_eq!(second_layer(&state(fence), "minecraft:oak_fence", &water(), &air()), air());
        // Waterlogged, and kelp, have water wherever they go.
        assert_eq!(
            second_layer(
                &state(&fence.replace("waterlogged=false", "waterlogged=true")),
                "minecraft:oak_fence",
                &stone,
                &air()
            ),
            water()
        );
        assert_eq!(second_layer(&state("minecraft:kelp[age=0]"), "minecraft:kelp", &stone, &air()), water());
        // Out of the dry: a skull stays dry.
        assert_eq!(
            second_layer(
                &state("minecraft:skeleton_skull[powered=false,rotation=0]"),
                "minecraft:skeleton_skull",
                &stone,
                &air()
            ),
            air()
        );
    }

    #[test]
    fn water_in_the_second_layer_reads_as_waterlogged() {
        let fence = bedrock_tag(
            "minecraft:oak_fence",
            &[
                ("minecraft:connection_east", Value::Byte(0)),
                ("minecraft:connection_north", Value::Byte(0)),
                ("minecraft:connection_south", Value::Byte(0)),
                ("minecraft:connection_west", Value::Byte(0)),
            ],
        );
        assert_eq!(java_at(&fence, Some(&water())).property("waterlogged"), Some("true"));
        assert_eq!(java_at(&fence, Some(&air())).property("waterlogged"), Some("false"));
        assert_eq!(java_at(&fence, None).property("waterlogged"), Some("false"));
    }
}
