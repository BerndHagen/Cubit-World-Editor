//! Copied blocks: a box of block states with their block entities and the
//! entities in it, as
//! [`crate::stage::Stage::copy`] reads them, for pasting elsewhere, turned
//! or mirrored ([`crate::transform`]).

use std::collections::HashMap;

use cubit_chunk::BlockState;
use cubit_nbt::{Compound, Tag};
use cubit_registry::PlacedBlockEntity;

use crate::map_items::{MapNumbers, settle};
use crate::transform::Transform;

/// A position of the box the world had no block for: a chunk the game had
/// not generated, or a height outside the world. Pasting leaves it alone.
pub(crate) const NOTHING: u16 = u16::MAX;

/// The most blocks one copy may hold: about 270 MB of block indices.
pub const MAX_BLOCKS: u64 = 1 << 27;

/// The biomes of a copy, by name as its version has them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CopiedBiomes {
    names: Vec<String>,
    /// Per position, y then z then x, an index into the names, or NOTHING;
    /// empty where every position has the one biome there is.
    indices: Vec<u16>,
}

impl CopiedBiomes {
    /// `None` where no position has a biome.
    pub(crate) fn new(names: Vec<String>, indices: Vec<u16>) -> Option<Self> {
        let first = *indices.iter().find(|&&i| i != NOTHING)?;
        if indices.iter().all(|&i| i == first) {
            return Some(Self { names: vec![names.get(usize::from(first))?.clone()], indices: Vec::new() });
        }
        Some(Self { names, indices })
    }

    fn at(&self, index: usize) -> Option<&str> {
        let i = if self.indices.is_empty() { 0 } else { *self.indices.get(index)? };
        self.names.get(usize::from(i)).map(String::as_str)
    }
}

/// A copied box of blocks. Positions are local, from 0 to the size minus 1
/// on each axis, from the box's lowest corner.
#[derive(Clone, Debug, PartialEq)]
pub struct Clipboard {
    size: [u32; 3],
    /// Each state with every property, as the world's version has them.
    palette: Vec<BlockState>,
    /// Per position, y then z then x, an index into the palette, or NOTHING.
    indices: Vec<u16>,
    /// Block entities by local position, as stored (x, y and z are set anew on paste).
    block_entities: Vec<([i32; 3], Compound)>,
    /// Entities whose position is in the box, as stored, positions in world coordinates.
    entities: Vec<Compound>,
    /// The box's lowest corner in the world it was copied from.
    origin: [i32; 3],
    data_version: i32,
    /// Read from a file of before the flattening (an MCEdit schematic) and
    /// brought into 1.13.2's form: its data version says the form, not where
    /// it was made.
    legacy: bool,
    /// The biomes, where they were copied too or the file holds them.
    biomes: Option<CopiedBiomes>,
}

impl Clipboard {
    pub(crate) fn new(
        size: [u32; 3],
        palette: Vec<BlockState>,
        indices: Vec<u16>,
        block_entities: Vec<([i32; 3], Compound)>,
        entities: Vec<Compound>,
        origin: [i32; 3],
        data_version: i32,
    ) -> Self {
        Self {
            size,
            palette,
            indices,
            block_entities,
            entities,
            origin,
            data_version,
            legacy: false,
            biomes: None,
        }
    }

    /// The same with the biomes of its positions.
    pub(crate) fn with_biomes(mut self, biomes: Option<CopiedBiomes>) -> Self {
        self.biomes = biomes;
        self
    }

    /// Whether it holds biomes, which a paste can set.
    pub fn has_biomes(&self) -> bool {
        self.biomes.is_some()
    }

    /// The biome at a local position, by name as the copy's version has it;
    /// `None` outside the box and where the copy holds none.
    pub fn biome(&self, local: [i32; 3]) -> Option<&str> {
        self.biomes.as_ref()?.at(self.index(local)?)
    }

    /// The biomes' names, which [`Clipboard::raw_biome`] indexes.
    pub(crate) fn biome_names(&self) -> &[String] {
        self.biomes.as_ref().map_or(&[], |b| &b.names)
    }

    /// The index into the names of a position's biome, by its place in the box.
    pub(crate) fn raw_biome(&self, index: usize) -> Option<u16> {
        let b = self.biomes.as_ref()?;
        let i = if b.indices.is_empty() { 0 } else { *b.indices.get(index)? };
        (i != NOTHING).then_some(i)
    }

    /// The same, marked as made before the flattening ([`Clipboard::legacy`]).
    pub(crate) fn made_before_flattening(mut self) -> Self {
        self.legacy = true;
        self
    }

    /// Whether it was made before 1.13 (an MCEdit schematic) and brought
    /// into 1.13.2's form when read.
    pub fn legacy(&self) -> bool {
        self.legacy
    }

    /// Entities copied with the blocks.
    pub fn entity_count(&self) -> usize {
        self.entities.len()
    }

    pub fn entities(&self) -> &[Compound] {
        &self.entities
    }

    /// Each entity's id and position relative to the box's lowest corner.
    pub fn entity_positions(&self) -> Vec<(String, [f64; 3])> {
        self.entities
            .iter()
            .map(|e| {
                let id = e.get_str("id").unwrap_or_default().to_owned();
                let pos = match e.get("Pos") {
                    Some(Tag::List(l)) => {
                        let v: Vec<f64> = l
                            .iter()
                            .filter_map(|t| if let Tag::Double(d) = t { Some(*d) } else { None })
                            .collect();
                        if v.len() == 3 {
                            [0, 1, 2].map(|i| v[i] - f64::from(self.origin[i]))
                        } else {
                            [f64::NAN; 3]
                        }
                    }
                    _ => [f64::NAN; 3],
                };
                (id, pos)
            })
            .collect()
    }

    /// The palette index of every position, y then z then x; NOTHING where the copy has no block.
    pub(crate) fn raw_indices(&self) -> &[u16] {
        &self.indices
    }

    /// The block entities with their local positions, in the order copied.
    pub fn block_entity_list(&self) -> &[([i32; 3], Compound)] {
        &self.block_entities
    }

    pub(crate) fn origin(&self) -> [i32; 3] {
        self.origin
    }

    /// The box's size in blocks along x, y and z.
    pub fn size(&self) -> [u32; 3] {
        self.size
    }

    /// The data version of the world the blocks were copied from.
    pub fn data_version(&self) -> i32 {
        self.data_version
    }

    /// Blocks other than air, and positions the world had a block for.
    pub fn counts(&self) -> (u64, u64) {
        let air: Vec<bool> = self.palette.iter().map(is_air).collect();
        let mut solid = 0;
        let mut known = 0;
        for &i in &self.indices {
            if i != NOTHING {
                known += 1;
                if !air[usize::from(i)] {
                    solid += 1;
                }
            }
        }
        (solid, known)
    }

    pub fn block_entity_count(&self) -> usize {
        self.block_entities.len()
    }

    fn index(&self, local: [i32; 3]) -> Option<usize> {
        index_in(self.size, local)
    }

    /// The block at a local position; `None` outside the box and where the
    /// world had no block.
    pub fn block(&self, local: [i32; 3]) -> Option<&BlockState> {
        let i = *self.indices.get(self.index(local)?)?;
        (i != NOTHING).then(|| &self.palette[usize::from(i)])
    }

    /// The palette index at a local position, for a paste that transforms
    /// the palette once; `None` where [`Clipboard::block`] is.
    pub fn palette_index(&self, local: [i32; 3]) -> Option<usize> {
        let i = *self.indices.get(self.index(local)?)?;
        (i != NOTHING).then_some(usize::from(i))
    }

    /// How many of each block the copy holds; the positions it left out
    /// (outside a region copied by its bounds) are its empty ones.
    pub fn distribution(&self) -> crate::distribution::Distribution {
        let mut per_index = vec![0u64; self.palette.len()];
        let mut empty = 0u64;
        for &i in &self.indices {
            match per_index.get_mut(usize::from(i)) {
                Some(n) if i != NOTHING => *n += 1,
                _ => empty += 1,
            }
        }
        let counts = self.palette.iter().cloned().zip(per_index).filter(|(_, n)| *n > 0).collect();
        crate::distribution::Distribution::from_tallies([(counts, empty)])
    }

    /// A copy `factor` times smaller along each axis, to draw a picture of
    /// a copy too large to mesh whole: each cube of `factor`³ positions
    /// becomes the block other than air it holds most of, when at least a
    /// quarter of the positions it has are such blocks, and air otherwise.
    /// Walls and floors a block thick stay; lone blocks and thin lines may
    /// go. Holds no block entities or entities: it is for looking at only.
    #[must_use]
    pub fn reduced(&self, factor: u32) -> Clipboard {
        let factor = factor.max(1);
        if factor == 1 {
            return self.clone();
        }
        let size = self.size.map(|s| s.div_ceil(factor));
        let air: Vec<bool> = self.palette.iter().map(is_air).collect();
        // Air in the reduced copy: the first air of the palette, or one added.
        let mut palette = self.palette.clone();
        let air_index = air.iter().position(|&a| a).unwrap_or_else(|| {
            palette.push(BlockState::new("minecraft:air"));
            palette.len() - 1
        });
        let air_index = u16::try_from(air_index).unwrap_or(NOTHING);
        let [sx, sy, sz] = self.size.map(|s| s as usize);
        let f = factor as usize;
        let mut indices = Vec::with_capacity(size.iter().map(|&s| s as usize).product());
        let mut tally: Vec<(u16, u32)> = Vec::new();
        for oy in 0..size[1] as usize {
            for oz in 0..size[2] as usize {
                for ox in 0..size[0] as usize {
                    tally.clear();
                    let (mut known, mut solid) = (0u32, 0u32);
                    for y in oy * f..((oy + 1) * f).min(sy) {
                        for z in oz * f..((oz + 1) * f).min(sz) {
                            let row = (y * sz + z) * sx;
                            for x in ox * f..((ox + 1) * f).min(sx) {
                                let i = self.indices[row + x];
                                if i == NOTHING {
                                    continue;
                                }
                                known += 1;
                                if air[usize::from(i)] {
                                    continue;
                                }
                                solid += 1;
                                match tally.iter_mut().find(|(k, _)| *k == i) {
                                    Some((_, n)) => *n += 1,
                                    None => tally.push((i, 1)),
                                }
                            }
                        }
                    }
                    indices.push(if known == 0 {
                        NOTHING
                    } else if solid * 4 >= known {
                        // Most of one kind; the first met where two tie, so the result does not depend on hashing.
                        tally
                            .iter()
                            .fold((NOTHING, 0), |best, &(k, n)| if n > best.1 { (k, n) } else { best })
                            .0
                    } else {
                        air_index
                    });
                }
            }
        }
        Clipboard {
            size,
            palette,
            indices,
            block_entities: Vec::new(),
            entities: Vec::new(),
            origin: self.origin,
            data_version: self.data_version,
            legacy: self.legacy,
            biomes: None,
        }
    }

    /// The distinct states copied, which [`Clipboard::palette_index`] indexes.
    pub fn palette(&self) -> &[BlockState] {
        &self.palette
    }

    /// The block entities by local position.
    pub(crate) fn block_entities(&self) -> HashMap<[i32; 3], &Compound> {
        self.block_entities.iter().map(|(p, c)| (*p, c)).collect()
    }

    /// The block entity as it is to be placed at world position `at`:
    /// its data with x, y and z set there.
    pub(crate) fn placed_entity(data: &Compound, [x, y, z]: [i32; 3]) -> Compound {
        let mut c = data.clone();
        c.insert("x", Tag::Int(x));
        c.insert("y", Tag::Int(y));
        c.insert("z", Tag::Int(z));
        c
    }

    /// The size of the box a paste with this transform covers.
    pub fn pasted_size(&self, transform: Transform) -> [u32; 3] {
        transform.size(self.size)
    }
}

/// A local position's place in a box of `size`; `None` outside it.
fn index_in(size: [u32; 3], [x, y, z]: [i32; 3]) -> Option<usize> {
    let [sx, sy, sz] = size.map(|s| i32::try_from(s).unwrap_or(i32::MAX));
    if !(0..sx).contains(&x) || !(0..sy).contains(&y) || !(0..sz).contains(&z) {
        return None;
    }
    usize::try_from((i64::from(y) * i64::from(sz) + i64::from(z)) * i64::from(sx) + i64::from(x)).ok()
}

/// Air of any kind, which a paste can leave out.
pub fn is_air(state: &BlockState) -> bool {
    matches!(state.name.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air")
}

/// What translating a copy to another game version did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Translation {
    /// Blocks the target version does not have, with how many positions
    /// held them; a paste leaves the world as it is there.
    pub unknown: Vec<(String, u64)>,
    /// Distinct states that changed form: a rename or properties fitted.
    pub changed: usize,
    /// Block entities and entities whose data was brought into the target's
    /// form ([`cubit_datafix`]): the game upgrades data only in chunks saved
    /// by an older version, never in a chunk already at its own, so a paste
    /// must write it as the target version stores it.
    pub data_changed: usize,
    /// Entities converted from the other edition ([`Clipboard::for_world`]).
    pub converted: usize,
    /// Of those, tamed animals: given to the player the conversion names,
    /// else left wild where they need an owner.
    pub tamed: usize,
    /// Block entities converted from the other edition (a chest with its
    /// items, a sign with its text).
    pub converted_blocks: usize,
    /// What the target version cannot hold, with how often: parts of
    /// newer data dropped when going to an older version, and item data
    /// whose upgrade Cubit does not know, kept where the game will not read it.
    pub data_lost: Vec<(String, u64)>,
}

/// A block saved by the game at `from` as the game at `target` has it
/// ([`state_for_version`]), with what one reading of the same properties
/// means in the other: before 1.16 a redstone wire joined to nothing, or on
/// one side only, ran straight on; since, it says so, and one that says
/// nothing is a dot that powers nothing beside it. And 1.13's stone slab is
/// the smooth one since 1.14, whose stone slab is another.
pub fn state_between(state: &BlockState, from: i32, target: i32) -> Option<BlockState> {
    const SMOOTH: i32 = 1952;
    const CROSS: i32 = 2566;
    if state.name == "minecraft:stone_slab" && from < SMOOTH && target >= SMOOTH {
        let smooth = BlockState { name: "minecraft:smooth_stone_slab".into(), ..state.clone() };
        return state_for_version(&smooth, target);
    }
    if state.name == "minecraft:smooth_stone_slab" && from >= SMOOTH && target < SMOOTH {
        let slab = BlockState { name: "minecraft:stone_slab".into(), ..state.clone() };
        return state_for_version(&slab, target);
    }
    // 1.13's snapshots named some blocks otherwise; the game renames them as it upgrades.
    let renamed;
    let state = match cubit_registry::snapshot_renamed(&state.name, from, target) {
        Some(name) => {
            renamed = BlockState { name: name.to_owned(), ..state.clone() };
            &renamed
        }
        None => state,
    };
    let mut s = state_for_version(state, target)?;
    if s.name == "minecraft:redstone_wire" && from < CROSS && target >= CROSS {
        let joined = |side: &str| s.property(side).is_some_and(|v| v != "none");
        let (across, along) = (joined("east") || joined("west"), joined("north") || joined("south"));
        for (key, value) in &mut s.properties {
            let straight = match key.as_str() {
                "east" | "west" => !along,
                "north" | "south" => !across,
                _ => false,
            };
            if straight && value == "none" {
                "side".clone_into(value);
            }
        }
    }
    Some(s)
}

/// The state in the form the game at `target` has it; `None` when that
/// version has no such block. Renames go whichever way the target needs;
/// the 1.16 wall sides, the 1.16 jigsaw orientation and the 1.17 water
/// cauldron are mapped; other properties keep a value the target allows and
/// take its default otherwise, and properties it lacks are dropped.
pub fn state_for_version(state: &BlockState, target: i32) -> Option<BlockState> {
    let knows = |id: &str| cubit_registry::knows(target, id);
    let mut s = state.clone();
    for (old, new) in cubit_registry::RENAMES {
        if s.name == old && !knows(old) && knows(new) {
            s.name = new.to_owned();
        } else if s.name == new && !knows(new) && knows(old) {
            s.name = old.to_owned();
        }
    }
    let blocks = cubit_registry::blocks(target);
    // The 1.17 split: a filled cauldron became a water cauldron.
    if s.name == "minecraft:cauldron"
        && !blocks.get("minecraft:cauldron").is_some_and(|b| b.default_of("level").is_some())
    {
        if let Some(level) = s.property("level").filter(|l| *l != "0").map(str::to_owned) {
            s = BlockState {
                name: "minecraft:water_cauldron".into(),
                properties: vec![("level".into(), level)],
            };
        }
    } else if s.name == "minecraft:water_cauldron" && !knows("minecraft:water_cauldron") {
        let level = s.property("level").unwrap_or("3").to_owned();
        s = BlockState { name: "minecraft:cauldron".into(), properties: vec![("level".into(), level)] };
    }
    let info = blocks.get(s.name.as_str())?;
    let old_jigsaw = s.property("facing").map(str::to_owned);
    let properties = info
        .properties
        .iter()
        .map(|(key, _)| {
            let given = s.property(key).map(str::to_owned);
            let value = match (given, *key) {
                (Some(v), k) if info.allows(k, &v) => v,
                // Wall sides: true / false before 1.16, low / none / tall after.
                (Some(v), k) if v == "true" && info.allows(k, "low") => "low".into(),
                (Some(v), k) if v == "false" && info.allows(k, "none") => "none".into(),
                (Some(v), k) if (v == "low" || v == "tall") && info.allows(k, "true") => "true".into(),
                (Some(v), k) if v == "none" && info.allows(k, "false") => "false".into(),
                // The jigsaw's facing became an orientation in 1.16.
                (None, "orientation") if old_jigsaw.is_some() => {
                    let f = old_jigsaw.clone().unwrap_or_default();
                    let o = match f.as_str() {
                        "up" => "up_north".to_owned(),
                        "down" => "down_north".to_owned(),
                        h => format!("{h}_up"),
                    };
                    if info.allows("orientation", &o) {
                        o
                    } else {
                        info.default_of(key).unwrap_or_default().to_owned()
                    }
                }
                _ => info.default_of(key).unwrap_or_default().to_owned(),
            };
            ((*key).to_owned(), value)
        })
        .collect();
    Some(BlockState { name: s.name, properties })
}

impl Clipboard {
    /// The copy with each entity (`true`) and block entity passed through
    /// `f`, left out where that gives none.
    pub(crate) fn with_things(mut self, mut f: impl FnMut(Compound, bool) -> Option<Compound>) -> Self {
        self.entities = self.entities.into_iter().filter_map(|c| f(c, true)).collect();
        self.block_entities =
            self.block_entities.into_iter().filter_map(|(p, c)| Some((p, f(c, false)?))).collect();
        self
    }

    /// The copy with more entities, each in the copy's version's form, where
    /// its `Pos` says.
    pub(crate) fn and_entities(mut self, entities: &[Compound]) -> Self {
        self.entities.extend_from_slice(entities);
        self
    }

    /// The copy with each state of its palette replaced by the one at its
    /// place in `palette`, which is as long.
    pub(crate) fn with_palette(mut self, palette: Vec<BlockState>) -> Self {
        debug_assert_eq!(palette.len(), self.palette.len());
        self.palette = palette;
        self
    }

    /// The copy for pasting into a world of version `target`, a Bedrock
    /// world where `bedrock` is true, and what changed: entities converted
    /// between the editions where the copy comes from the other one
    /// ([`cubit_bedrock::convert`]), then everything brought into the
    /// target version's form ([`Clipboard::for_version`]). Into a Bedrock
    /// world, Java entities are brought to Java 26.4.1's form first, then
    /// made Bedrock entities, each rider of a Java entity's `Passengers` an
    /// entity of its own its vehicle links. Into a Java world, Bedrock
    /// entities become Java entities of 26.4.1's form, each rider in its
    /// vehicle's `Passengers`, then that version's form. What does not
    /// convert is counted in [`Translation::data_lost`].
    pub fn for_world(
        &self,
        target: i32,
        bedrock: bool,
        owner: Option<cubit_bedrock::states::Owner>,
    ) -> (Clipboard, Translation) {
        self.for_world_with(target, bedrock, owner, None)
    }

    /// The same, the maps its map items show going along where `maps` are given.
    pub(crate) fn for_world_with(
        &self,
        target: i32,
        bedrock: bool,
        owner: Option<cubit_bedrock::states::Owner>,
        maps: Option<&MapNumbers>,
    ) -> (Clipboard, Translation) {
        let mut pets = cubit_bedrock::convert::Pets { owner, tamed: 0 };
        let carried = |e: &Compound| e.get_str("id") == Some(cubit_bedrock::BEDROCK_ENTITY);
        let carried_block = |e: &Compound| e.get_str("id") == Some(cubit_bedrock::BEDROCK_BLOCK_ENTITY);
        let mut lost: Vec<String> = Vec::new();
        if bedrock {
            // Since that form items only gained kinds, which Bedrock may have.
            let (mut clip, mut t) = self.for_version_with_data(target, self.data_version.min(target), true);
            if clip.entities.iter().all(carried) && clip.block_entities.iter().all(|(_, c)| carried_block(c))
            {
                return (clip, t);
            }
            t.converted_blocks = clip.block_entities_to_bedrock(&mut lost);
            let frames = clip.frames_to_bedrock(&mut lost);
            let mut out = Vec::new();
            let mut converted = 0;
            for e in &clip.entities {
                if carried(e) {
                    out.push(e.clone());
                } else {
                    converted += to_bedrock(e, &mut out, &mut pets, &mut lost);
                }
            }
            clip.entities = out;
            clip.settle_maps(maps, &mut lost);
            t.converted = converted + frames;
            t.tamed = pets.tamed;
            add_lost(&mut t, lost);
            return (clip, t);
        }
        let framed = self.palette.iter().any(cubit_bedrock::frames::is_bedrock_frame);
        if !framed
            && !self.entities.iter().any(carried)
            && !self.block_entities.iter().any(|(_, c)| carried_block(c))
        {
            return self.for_version(target);
        }
        let mut java = self.clone();
        let frames = java.frames_to_java(&mut lost);
        let entities = std::mem::take(&mut java.entities);
        let converted = frames + to_java(&entities, &mut java.entities, &mut pets, &mut lost);
        let converted_blocks = java.block_entities_to_java(&mut lost);
        java.settle_maps(maps, &mut lost);
        java.without_newer_kinds(target, &mut lost);
        let (clip, mut t) = java.for_version(target);
        t.converted = converted;
        t.converted_blocks = converted_blocks;
        t.tamed = pets.tamed;
        add_lost(&mut t, lost);
        (clip, t)
    }

    /// Its Java item frames (of Java 26.4.1's form) as Bedrock's blocks with
    /// what they hold; one in a place Bedrock has no room for a frame is
    /// named. Returns how many became blocks.
    fn frames_to_bedrock(&mut self, lost: &mut Vec<String>) -> usize {
        let (frames, others): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.entities).into_iter().partition(cubit_bedrock::frames::is_java_frame);
        self.entities = others;
        let mut converted = 0;
        for frame in &frames {
            let place = cubit_bedrock::frames::place_of(frame);
            let local = place.map(|p| [0, 1, 2].map(|i| p[i] - self.origin[i]));
            let room = local
                .and_then(|l| self.index(l))
                .filter(|_| local.is_some_and(|l| self.block(l).is_none_or(is_air)));
            let (Some(at), Some(local), Some(index)) = (place, local, room) else {
                lost.push(
                    "item frame in a block or beside another, where Bedrock has room for none".to_owned(),
                );
                continue;
            };
            let (state, record) = cubit_bedrock::frames::bedrock_frame(frame, lost);
            let Some(slot) = self.slot_of(state) else { continue };
            self.indices[index] = slot;
            let mut w = Compound::new();
            w.insert("id", Tag::String(cubit_bedrock::BEDROCK_BLOCK_ENTITY.into()));
            for (k, v) in ["x", "y", "z"].into_iter().zip(at) {
                w.insert(k, Tag::Int(v));
            }
            w.insert("bedrock", Tag::Compound(record));
            self.block_entities.push((local, w));
            converted += 1;
        }
        converted
    }

    /// Its Bedrock item frames as Java's entities (of Java 26.4.1's form), air
    /// where they were. Returns how many there were.
    pub(crate) fn frames_to_java(&mut self, lost: &mut Vec<String>) -> usize {
        let frames: Vec<bool> = self.palette.iter().map(cubit_bedrock::frames::is_bedrock_frame).collect();
        if !frames.contains(&true) {
            return 0;
        }
        let Some(air) = self.slot_of(BlockState::new("minecraft:air")) else { return 0 };
        let mut records: HashMap<[i32; 3], Compound> = HashMap::new();
        self.block_entities.retain(|(local, c)| {
            let frame = self
                .indices
                .get(index_in(self.size, *local).unwrap_or(usize::MAX))
                .is_some_and(|i| frames.get(usize::from(*i)) == Some(&true));
            if frame && let Some(b) = c.get_compound("bedrock") {
                records.insert(*local, b.clone());
            }
            !frame
        });
        let [sx, _, sz] = self.size.map(|s| s as usize);
        let mut converted = 0;
        for i in 0..self.indices.len() {
            let slot = usize::from(self.indices[i]);
            if frames.get(slot) != Some(&true) {
                continue;
            }
            let local = [i % sx, i / sx / sz, i / sx % sz].map(|v| i32::try_from(v).unwrap_or(0));
            let at = [0, 1, 2].map(|n| self.origin[n] + local[n]);
            let mut frame =
                cubit_bedrock::frames::java_frame(&self.palette[slot], records.get(&local), at, lost);
            crate::entity::give_uuid(&mut frame, cubit_bedrock::JAVA_DOCUMENT_VERSION);
            self.entities.push(frame);
            self.indices[i] = air;
            converted += 1;
        }
        converted
    }

    /// A state's place in the palette, added where it is new; `None` where
    /// the palette is full.
    fn slot_of(&mut self, state: BlockState) -> Option<u16> {
        let at = self.palette.iter().position(|s| *s == state).unwrap_or_else(|| {
            self.palette.push(state);
            self.palette.len() - 1
        });
        u16::try_from(at).ok().filter(|i| *i != NOTHING)
    }

    /// Bedrock's items may be of kinds newer than Java 26.4.1, whose form a
    /// conversion passes through: an older target does not get them.
    fn without_newer_kinds(&mut self, target: i32, lost: &mut Vec<String>) {
        for c in &mut self.entities {
            without_newer_kinds(c, true, target, lost);
        }
        for (_, c) in &mut self.block_entities {
            without_newer_kinds(c, false, target, lost);
        }
    }

    fn settle_maps(&mut self, maps: Option<&MapNumbers>, lost: &mut Vec<String>) {
        for c in self.entities.iter_mut().chain(self.block_entities.iter_mut().map(|(_, c)| c)) {
            settle(c, maps, lost);
        }
    }

    /// Its Java block entities (of Java 26.4.1's form) as Bedrock records
    /// carried for the stage ([`cubit_bedrock::BEDROCK_BLOCK_ENTITY`]): each
    /// the record Bedrock makes for its block with what it holds
    /// ([`cubit_bedrock::block_entities`]); one Bedrock keeps none for goes,
    /// named where it held something. Returns how many converted.
    fn block_entities_to_bedrock(&mut self, lost: &mut Vec<String>) -> usize {
        let mut converted = 0;
        let mut out = Vec::with_capacity(self.block_entities.len());
        for (local, c) in std::mem::take(&mut self.block_entities) {
            if c.get_str("id") == Some(cubit_bedrock::BEDROCK_BLOCK_ENTITY) {
                out.push((local, c));
                continue;
            }
            let at = self.stored_position(local, &c);
            let Some(state) = self.block(local).cloned() else { continue };
            // None: a bed's, which Bedrock makes from the block; or one Bedrock has not (named).
            if let Some(record) = cubit_bedrock::block_entities::bedrock_block_entity(&state, &c, at, lost) {
                let mut w = Compound::new();
                w.insert("id", Tag::String(cubit_bedrock::BEDROCK_BLOCK_ENTITY.into()));
                for (k, v) in ["x", "y", "z"].into_iter().zip(at) {
                    w.insert(k, Tag::Int(v));
                }
                w.insert("bedrock", Tag::Compound(record));
                out.push((local, w));
                converted += 1;
            }
        }
        self.block_entities = out;
        converted
    }

    /// Its Bedrock block entities carried along as Java block entities of
    /// Java 26.4.1's form ([`cubit_bedrock::block_entities`]); one Java keeps
    /// none for goes. Returns how many converted.
    fn block_entities_to_java(&mut self, lost: &mut Vec<String>) -> usize {
        let mut converted = 0;
        let mut out = Vec::with_capacity(self.block_entities.len());
        for (local, c) in std::mem::take(&mut self.block_entities) {
            if c.get_str("id") != Some(cubit_bedrock::BEDROCK_BLOCK_ENTITY) {
                out.push((local, c));
                continue;
            }
            let at = self.stored_position(local, &c);
            let (Some(state), Some(record)) = (self.block(local).cloned(), c.get_compound("bedrock")) else {
                continue;
            };
            if let Some(j) = cubit_bedrock::block_entities::java_block_entity(&state, record, at, lost) {
                out.push((local, j));
                converted += 1;
            }
        }
        self.block_entities = out;
        converted
    }

    /// Where a block entity says it stands, else where its place in the box is.
    fn stored_position(&self, local: [i32; 3], c: &Compound) -> [i32; 3] {
        match (c.get_i64("x"), c.get_i64("y"), c.get_i64("z")) {
            (Some(x), Some(y), Some(z)) => [x, y, z].map(|v| i32::try_from(v).unwrap_or(0)),
            _ => [0, 1, 2].map(|i| self.origin[i] + local[i]),
        }
    }

    /// Its biomes by the names of version `target`; a position whose biome
    /// that version does not have has none, so a paste leaves the world's.
    fn biomes_for(&self, target: i32) -> Option<CopiedBiomes> {
        let biomes = self.biomes.as_ref()?;
        let found: Vec<Option<String>> = biomes
            .names
            .iter()
            .map(|n| crate::substitutes::same_biome(n, self.data_version, target))
            .collect();
        if found.iter().all(Option::is_some) {
            return Some(CopiedBiomes {
                names: found.into_iter().flatten().collect(),
                indices: biomes.indices.clone(),
            });
        }
        if biomes.indices.is_empty() {
            return None;
        }
        let kept = |i: u16| found.get(usize::from(i)).is_some_and(Option::is_some);
        let indices = biomes.indices.iter().map(|&i| if kept(i) { i } else { NOTHING }).collect();
        CopiedBiomes::new(found.into_iter().map(Option::unwrap_or_default).collect(), indices)
    }

    /// The copy in the form the game at `target` has its blocks, for pasting
    /// into a world of that version, and what changed. Positions holding a
    /// block the target lacks become positions the paste leaves alone; their
    /// block entities go with them. Block entity and entity data, and the
    /// items in them, are converted to the target's form; data of a block
    /// that has none at the target is dropped, as the game's upgrade drops
    /// it (beds since 26.2).
    pub fn for_version(&self, target: i32) -> (Clipboard, Translation) {
        self.for_version_with_data(target, self.data_version, false)
    }

    /// [`Clipboard::for_version`], its entities, block entities and items
    /// taken for data of version `from`.
    fn for_version_with_data(&self, target: i32, from: i32, bedrock: bool) -> (Clipboard, Translation) {
        let mut translation = Translation::default();
        let mut palette: Vec<BlockState> = Vec::with_capacity(self.palette.len());
        let mut remap: Vec<u16> = Vec::with_capacity(self.palette.len());
        let mut unknown_slots: Vec<bool> = Vec::with_capacity(self.palette.len());
        for state in &self.palette {
            let has = |s: &BlockState| !bedrock || cubit_registry::bedrock::has_block(s);
            match state_between(state, self.data_version, target).filter(has) {
                Some(s) => {
                    if &s != state {
                        translation.changed += 1;
                    }
                    let at = palette.iter().position(|p| *p == s).unwrap_or_else(|| {
                        palette.push(s);
                        palette.len() - 1
                    });
                    remap.push(u16::try_from(at).unwrap_or(NOTHING));
                    unknown_slots.push(false);
                }
                None => {
                    remap.push(NOTHING);
                    unknown_slots.push(true);
                }
            }
        }
        let mut counts: HashMap<usize, u64> = HashMap::new();
        let indices: Vec<u16> = self
            .indices
            .iter()
            .map(|&i| {
                if i == NOTHING {
                    return NOTHING;
                }
                let i = usize::from(i);
                if unknown_slots[i] {
                    *counts.entry(i).or_default() += 1;
                }
                remap[i]
            })
            .collect();
        let mut unknown: Vec<(String, u64)> =
            counts.into_iter().map(|(i, n)| (self.palette[i].name.clone(), n)).collect();
        unknown.sort();
        unknown.dedup_by(|a, b| {
            if a.0 == b.0 {
                b.1 += a.1;
                true
            } else {
                false
            }
        });
        translation.unknown = unknown;
        let index_of = |p: [i32; 3]| -> Option<usize> { self.index(p) };
        let mut report = cubit_datafix::Report::default();
        let block_entities: Vec<([i32; 3], Compound)> = self
            .block_entities
            .iter()
            .filter(|(p, _)| {
                let Some(&v) = index_of(*p).and_then(|i| indices.get(i)) else { return false };
                v != NOTHING
                    && cubit_registry::placed_block_entity(target, &palette[usize::from(v)].name)
                        != PlacedBlockEntity::None
            })
            .map(|(p, data)| {
                let mut data = data.clone();
                cubit_datafix::block_entity(&mut data, from, target, &mut report);
                (*p, data)
            })
            .collect();
        let entities = self
            .entities
            .iter()
            .map(|e| {
                let mut e = e.clone();
                cubit_datafix::entity(&mut e, from, target, &mut report);
                e
            })
            .collect();
        translation.data_changed = report.changed;
        translation.data_lost = report.lost.into_iter().collect();
        let clip = Clipboard {
            size: self.size,
            palette,
            indices,
            block_entities,
            entities,
            origin: self.origin,
            data_version: target,
            legacy: self.legacy,
            biomes: self.biomes_for(target),
        };
        (clip, translation)
    }
}

/// [`Clipboard::without_newer_kinds`] of one entity or block entity.
pub(crate) fn without_newer_kinds(c: &mut Compound, entity: bool, target: i32, lost: &mut Vec<String>) {
    let newer = cubit_chunk::BLOCK_BIOMES;
    if target >= newer {
        return;
    }
    let mut report = cubit_datafix::Report::default();
    let form = cubit_bedrock::JAVA_DOCUMENT_VERSION;
    if entity {
        cubit_datafix::entity(c, newer, form, &mut report);
    } else {
        cubit_datafix::block_entity(c, newer, form, &mut report);
    }
    lost.extend(report.lost.into_iter().flat_map(|(what, n)| vec![what; usize::try_from(n).unwrap_or(1)]));
}

/// Counts each thing left out into the translation's list.
fn add_lost(t: &mut Translation, lost: Vec<String>) {
    for what in lost {
        match t.data_lost.iter_mut().find(|(w, _)| *w == what) {
            Some((_, n)) => *n += 1,
            None => t.data_lost.push((what, 1)),
        }
    }
    t.data_lost.sort();
}

/// A Java entity and its riders as Bedrock entities carried for the stage,
/// into `out`: each rider an entity of its own, linked by its vehicle.
/// Returns how many converted; a rider of an entity Bedrock has not stays
/// where it is, alone.
fn to_bedrock(
    e: &Compound,
    out: &mut Vec<Compound>,
    pets: &mut cubit_bedrock::convert::Pets,
    lost: &mut Vec<String>,
) -> usize {
    fn walk(
        e: &Compound,
        out: &mut Vec<Compound>,
        pets: &mut cubit_bedrock::convert::Pets,
        lost: &mut Vec<String>,
        n: &mut usize,
    ) -> Option<Vec<i32>> {
        let mut own = e.clone();
        // Old versions gave mobs none, and one must be told from the other.
        if crate::entity::uuid_of(&own).is_none() {
            crate::entity::give_uuid(&mut own, cubit_bedrock::JAVA_DOCUMENT_VERSION);
        }
        // A rider without a place of its own is where its vehicle is: the game seats it.
        let passengers: Vec<Compound> = match own.remove("Passengers") {
            Some(Tag::List(l)) => l
                .iter()
                .filter_map(Tag::as_compound)
                .map(|p| {
                    let mut p = p.clone();
                    if !p.contains_key("Pos")
                        && let Some(pos) = own.get("Pos")
                    {
                        p.insert("Pos", pos.clone());
                    }
                    p
                })
                .collect(),
            _ => Vec::new(),
        };
        let riders: Vec<Vec<i32>> = passengers.iter().filter_map(|p| walk(p, out, pets, lost, n)).collect();
        let mut w = cubit_bedrock::convert::bedrock_entity_for(&own, pets, lost)?;
        let carried: Vec<&Compound> = riders
            .iter()
            .filter_map(|u| out.iter().find(|r| matches!(r.get("UUID"), Some(Tag::IntArray(x)) if x == u)))
            .collect();
        lost.extend(cubit_bedrock::convert::unseated(&w, &carried));
        cubit_bedrock::convert::set_riders(&mut w, &riders);
        let uuid = match w.get("UUID") {
            Some(Tag::IntArray(u)) => u.clone(),
            _ => return None,
        };
        out.push(w);
        *n += 1;
        Some(uuid)
    }
    let mut n = 0;
    walk(e, out, pets, lost, &mut n);
    n
}

/// Bedrock entities carried for the stage as Java entities, into `out`
/// (which holds the copy's entities and is rebuilt): each rider nested in
/// its vehicle's `Passengers`, in its links' order. Returns how many
/// converted.
fn to_java(
    entities: &[Compound],
    out: &mut Vec<Compound>,
    pets: &mut cubit_bedrock::convert::Pets,
    lost: &mut Vec<String>,
) -> usize {
    use std::collections::{HashMap, HashSet};
    let carried = |e: &Compound| e.get_str("id") == Some(cubit_bedrock::BEDROCK_ENTITY);
    let uuid = |e: &Compound| match e.get("UUID") {
        Some(Tag::IntArray(u)) => Some(u.clone()),
        _ => None,
    };
    let mut converted: HashMap<Vec<i32>, (Compound, Vec<Vec<i32>>)> = HashMap::new();
    let mut order: Vec<Vec<i32>> = Vec::new();
    for e in entities.iter().filter(|e| carried(e)) {
        let (Some(u), Some(j)) = (uuid(e), cubit_bedrock::convert::java_entity_for(e, pets, lost)) else {
            continue;
        };
        order.push(u.clone());
        converted.insert(u, (j, cubit_bedrock::convert::rider_uuids(e)));
    }
    let riding: HashSet<Vec<i32>> = converted
        .values()
        .flat_map(|(_, r)| r.iter().filter(|u| converted.contains_key(*u)).cloned())
        .collect();
    fn nest(
        u: &[i32],
        converted: &HashMap<Vec<i32>, (Compound, Vec<Vec<i32>>)>,
        seen: &mut HashSet<Vec<i32>>,
    ) -> Option<Compound> {
        if !seen.insert(u.to_vec()) {
            return None;
        }
        let (j, riders) = converted.get(u)?;
        let mut j = j.clone();
        let passengers: Vec<Tag> =
            riders.iter().filter_map(|r| nest(r, converted, seen)).map(Tag::Compound).collect();
        if !passengers.is_empty()
            && let Ok(l) = cubit_nbt::List::from_items(passengers)
        {
            j.insert("Passengers", Tag::List(l));
        }
        Some(j)
    }
    let mut seen = HashSet::new();
    let mut rebuilt: Vec<Compound> = entities.iter().filter(|e| !carried(e)).cloned().collect();
    for u in order.iter().filter(|u| !riding.contains(*u)) {
        if let Some(j) = nest(u, &converted, &mut seen) {
            rebuilt.push(j);
        }
    }
    *out = rebuilt;
    converted.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(s: &str) -> BlockState {
        s.parse().unwrap()
    }

    #[test]
    fn a_potion_of_freezing_reaches_bedrock_and_only_the_java_that_has_it() {
        let v = cubit_bedrock::JAVA_DOCUMENT_VERSION;
        let newest = cubit_chunk::BLOCK_BIOMES;
        let barrel = r#"{id: "minecraft:barrel", x: 0, y: 70, z: 0, Items: [{Slot: 3b, id: "minecraft:potion", count: 1, components: {"minecraft:potion_contents": {potion: "minecraft:freezing"}}}]}"#;
        let Ok(Tag::Compound(barrel)) = cubit_nbt::snbt::parse(barrel) else { unreachable!() };
        let palette = vec![BlockState::new("minecraft:barrel")];
        let clip =
            Clipboard::new([1; 3], palette, vec![0], vec![([0; 3], barrel)], vec![], [0, 70, 0], newest);
        let (bedrock, t) = clip.for_world(v, true, None);
        assert!(t.data_lost.is_empty(), "{:?}", t.data_lost);
        let text = |c: &Clipboard| format!("{:?}", c.block_entity_list());
        assert!(text(&bedrock).contains("Short(47)"), "{}", text(&bedrock));
        assert!(text(&bedrock.for_world(newest, false, None).0).contains("minecraft:freezing"));
        let (older, t) = bedrock.for_world(5023, false, None);
        assert!(!text(&older).contains("freezing"));
        assert_eq!(t.data_lost, [("potion minecraft:freezing".to_owned(), 1)]);
    }

    #[test]
    fn item_frames_are_entities_in_java_and_blocks_in_bedrock() {
        let v = cubit_bedrock::JAVA_DOCUMENT_VERSION;
        let frame = |x: i32, item: &str| {
            let Ok(Tag::Compound(c)) = cubit_nbt::snbt::parse(&format!(
                r#"{{id: "minecraft:item_frame", UUID: [I; {x}, 2, 3, 4], Pos: [{x}.5d, 70.5d, 9.03d], block_pos: [I; {x}, 70, 9], Facing: 3b, ItemRotation: 2b, Item: {{id: "minecraft:{item}", count: 1}}}}"#
            )) else {
                unreachable!()
            };
            c
        };
        let palette = ["minecraft:air", "minecraft:stone"].map(BlockState::new).into();
        // A place of stone, where Bedrock has no room for a frame.
        let clip = Clipboard::new(
            [3, 1, 1],
            palette,
            vec![0, 1, 0],
            Vec::new(),
            vec![frame(100, "clock"), frame(101, "apple")],
            [100, 70, 9],
            v,
        );
        let (bedrock, t) = clip.for_world(v, true, None);
        assert_eq!(bedrock.block([0, 0, 0]).unwrap().name, "minecraft:frame");
        assert_eq!(bedrock.block([1, 0, 0]).unwrap().name, "minecraft:stone");
        assert_eq!((bedrock.entities().len(), bedrock.block_entity_list().len(), t.converted), (0, 1, 1));
        assert!(t.data_lost.iter().any(|(w, n)| w.starts_with("item frame in a block") && *n == 1));
        let (java, t) = bedrock.for_world(v, false, None);
        assert_eq!(java.block([0, 0, 0]).unwrap().name, "minecraft:air");
        assert!(java.block_entity_list().is_empty() && t.data_lost.is_empty(), "{:?}", t.data_lost);
        let [back] = java.entities() else { panic!("{} entities", java.entities().len()) };
        for key in ["block_pos", "Facing", "ItemRotation", "Item"] {
            assert_eq!(back.get(key), frame(100, "clock").get(key), "{key}");
        }
    }

    /// A 4 x 2 x 2 copy halved: the left cube a stone floor (a quarter of
    /// it, kept), the right cube a single glass block (an eighth, air).
    #[test]
    fn a_reduced_copy_keeps_what_fills_a_quarter_of_each_cube() {
        let palette = vec![state("minecraft:air"), state("minecraft:stone"), state("minecraft:glass")];
        // y then z then x; x fastest.
        let mut indices = vec![0u16; 16];
        indices[0] = 1; // (0, 0, 0)
        indices[4] = 1; // (0, 0, 1)
        indices[3] = 2; // (3, 0, 0)
        let clip = Clipboard::new([4, 2, 2], palette, indices, vec![], vec![], [0, 0, 0], 4671);
        let small = clip.reduced(2);
        assert_eq!(small.size(), [2, 1, 1]);
        assert_eq!(small.block([0, 0, 0]).map(ToString::to_string).as_deref(), Some("minecraft:stone"));
        assert_eq!(small.block([1, 0, 0]).map(ToString::to_string).as_deref(), Some("minecraft:air"));
        assert_eq!(clip.reduced(1), clip, "a factor of 1 is the copy itself");
    }

    #[test]
    fn states_translate_between_versions() {
        let v = |s: &str, target: i32| state_for_version(&state(s), target).map(|b| b.to_string());
        // Renames both ways.
        assert_eq!(v("minecraft:grass", 4671).as_deref(), Some("minecraft:short_grass"));
        assert_eq!(v("minecraft:short_grass", 2586).as_deref(), Some("minecraft:grass"));
        assert_eq!(
            v("minecraft:sign[rotation=4,waterlogged=false]", 2586).as_deref(),
            Some("minecraft:oak_sign[rotation=4,waterlogged=false]")
        );
        // Wall sides change their values in 1.16.
        let old = v("minecraft:cobblestone_wall[east=true,north=false,south=false,up=true,waterlogged=false,west=true]", 4671).unwrap();
        assert!(old.contains("east=low") && old.contains("north=none") && old.contains("west=low"), "{old}");
        let new = v(
            "minecraft:cobblestone_wall[east=tall,north=none,south=low,up=true,waterlogged=false,west=none]",
            2230,
        )
        .unwrap();
        assert!(
            new.contains("east=true") && new.contains("north=false") && new.contains("south=true"),
            "{new}"
        );
        // The water cauldron of 1.17 and the old cauldron's level.
        assert_eq!(
            v("minecraft:cauldron[level=2]", 4671).as_deref(),
            Some("minecraft:water_cauldron[level=2]")
        );
        assert_eq!(
            v("minecraft:water_cauldron[level=1]", 2586).as_deref(),
            Some("minecraft:cauldron[level=1]")
        );
        assert_eq!(v("minecraft:cauldron[level=0]", 4671).as_deref(), Some("minecraft:cauldron"));
        // A property the target lacks goes; a missing one takes its default.
        assert_eq!(v("minecraft:oak_log", 2586).as_deref(), Some("minecraft:oak_log[axis=y]"));
        // A block the version does not have is reported, not guessed.
        assert_eq!(v("minecraft:pale_oak_log[axis=y]", 2586), None);
    }

    #[test]
    fn a_copy_translates_and_names_what_the_target_lacks() {
        let clip = Clipboard::new(
            [3, 1, 1],
            vec![
                state("minecraft:grass"),
                state("minecraft:copper_golem_statue[facing=north]"),
                state("minecraft:stone"),
            ],
            vec![0, 1, 1],
            vec![([1, 0, 0], Compound::new())],
            Vec::new(),
            [0, 0, 0],
            4671,
        );
        let (out, t) = clip.for_version(2586);
        assert_eq!(out.data_version(), 2586);
        assert_eq!(out.block([0, 0, 0]).map(ToString::to_string).as_deref(), Some("minecraft:grass"));
        assert_eq!(out.block([1, 0, 0]), None);
        assert_eq!(t.unknown, vec![("minecraft:copper_golem_statue".to_owned(), 2)]);
        assert_eq!(out.block_entity_count(), 0, "the unknown block's data goes with it");
        assert_eq!(t.data_changed, 0, "no data came along");
        // An armor stand's equipment, from 1.21.4 (4189) to 1.21.5 and back.
        let mut stand = Compound::new();
        stand.insert("id", Tag::String("minecraft:armor_stand".into()));
        let mut stick = Compound::new();
        stick.insert("id", Tag::String("minecraft:stick".into()));
        stick.insert("count", Tag::Int(1));
        stand.insert(
            "HandItems",
            Tag::List(
                cubit_nbt::List::from_items(vec![Tag::Compound(stick), Tag::Compound(Compound::new())])
                    .unwrap(),
            ),
        );
        let old = Clipboard { entities: vec![stand], data_version: 4189, ..clip.clone() };
        let (new, t) = old.for_version(4325);
        assert_eq!(t.data_changed, 1);
        let e = &new.entities()[0];
        assert!(!e.contains_key("HandItems"));
        assert_eq!(
            e.get_compound("equipment")
                .and_then(|q| q.get_compound("mainhand"))
                .and_then(|m| m.get_str("id")),
            Some("minecraft:stick")
        );
        let (back, _) = new.for_version(4189);
        assert_eq!(back.entities()[0].get_list("HandItems").map(cubit_nbt::List::len), Some(2));
        assert_eq!(old.for_version(4189).1.data_changed, 0, "the same version changes nothing");
    }

    /// 18w22a (Amulet's 1.13 test world) named wood bark and a wall fan a
    /// fan; the game's upgrade renames them, and only in chunks that old.
    #[test]
    fn a_1_13_snapshot_s_blocks_take_the_names_the_game_gives_them() {
        let up = |s: &str, from: i32| state_between(&state(s), from, 5023).map(|b| b.name);
        assert_eq!(up("minecraft:spruce_bark[axis=y]", 1497).as_deref(), Some("minecraft:spruce_wood"));
        assert_eq!(
            up("minecraft:tube_coral_fan[facing=east,waterlogged=true]", 1497).as_deref(),
            Some("minecraft:tube_coral_wall_fan")
        );
        assert_eq!(
            up("minecraft:tube_coral_fan[waterlogged=true]", 1631).as_deref(),
            Some("minecraft:tube_coral_fan"),
            "1.13's own fan on the floor"
        );
    }

    /// WorldPainter gives grass a property it never had: it is renamed all the
    /// same, the property left out, as the game reads it.
    #[test]
    fn a_state_with_a_property_its_block_lacks_is_still_renamed() {
        let grass = state("minecraft:grass[waterlogged=false]");
        let seen = state_between(&cubit_registry::complete(&grass, 1976), 1976, 5023);
        assert_eq!(seen.map(|s| s.name), Some("minecraft:short_grass".to_owned()));
    }

    /// Since 26.2 a bed has no block entity: the game's upgrade drops it,
    /// and 26.3 logs an error for each it finds.
    #[test]
    fn a_bed_leaves_its_block_entity_behind_from_26_2() {
        let mut bed = Compound::new();
        bed.insert("id", Tag::String("minecraft:bed".into()));
        let mut chest = Compound::new();
        chest.insert("id", Tag::String("minecraft:chest".into()));
        let clip = Clipboard::new(
            [2, 1, 1],
            vec![state("minecraft:red_bed[facing=north,occupied=false,part=head]"), state("minecraft:chest")],
            vec![0, 1],
            vec![([0, 0, 0], bed), ([1, 0, 0], chest)],
            Vec::new(),
            [0, 0, 0],
            2230,
        );
        let ids = |c: &Clipboard| {
            c.block_entity_list()
                .iter()
                .filter_map(|(_, d)| d.get_str("id").map(str::to_owned))
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&clip.for_version(4790).0), ["minecraft:bed", "minecraft:chest"], "26.1 still has it");
        assert_eq!(ids(&clip.for_version(5023).0), ["minecraft:chest"]);
    }

    /// The same read from an older chunk of a newer world: a chunk of 1.16.5
    /// in a world of 26.3 that nobody has loaded since.
    #[test]
    fn a_bed_in_an_older_chunk_has_no_data_in_a_world_of_26_2() {
        // Bits of 4, 16 to a long: the bed (palette 1) at x 0, y 64, z 0, the chest (2) at x 1.
        let longs = format!("33L{}", ", 0L".repeat(255));
        let snbt = format!(
            "{{DataVersion: 2586, Level: {{xPos: 0, zPos: 0, Status: \"full\", Sections: [{{Y: 4b, Palette: [\
             {{Name: \"minecraft:stone\"}}, {{Name: \"minecraft:red_bed\", Properties: {{facing: \"north\", \
             occupied: \"false\", part: \"head\"}}}}, {{Name: \"minecraft:chest\"}}], BlockStates: [L; {longs}]}}], \
             TileEntities: [{{id: \"minecraft:bed\", x: 0, y: 64, z: 0}}, {{id: \"minecraft:chest\", x: 1, y: 64, z: 0}}]}}}}"
        );
        let Tag::Compound(root) = cubit_nbt::snbt::parse(&snbt).unwrap() else { panic!() };
        let chunk = cubit_chunk::Chunk::from_nbt(cubit_nbt::NamedTag::new(Tag::Compound(root))).unwrap();
        assert_eq!(chunk.block(0, 64, 0).map(|s| s.name.as_str()), Some("minecraft:red_bed"));
        let seen = |version| {
            chunk
                .block_entities()
                .filter_map(|b| crate::stage::seen_data(&b, &chunk, version))
                .filter_map(|(_, d)| d.get_str("id").map(str::to_owned))
                .collect::<Vec<_>>()
        };
        assert_eq!(seen(4790), ["minecraft:bed", "minecraft:chest"]);
        assert_eq!(seen(5023), ["minecraft:chest"]);
    }

    /// Before 1.4 nothing had a UUID: a Beta world's mobs all became one.
    #[test]
    fn mobs_without_a_uuid_are_told_apart() {
        let cow = cubit_nbt::snbt::parse("{id:\"minecraft:cow\",Pos:[0.5d,64.0d,0.5d]}").unwrap();
        let cow = cow.as_compound().unwrap().clone();
        let air = vec![BlockState::new("minecraft:air")];
        let version = cubit_bedrock::JAVA_DOCUMENT_VERSION;
        let clip = Clipboard::new([1; 3], air, vec![0], Vec::new(), vec![cow.clone(), cow], [0; 3], version);
        let (clip, t) = clip.for_world(version, true, None);
        let ids: Vec<_> = clip.entities().iter().map(crate::entity::uuid_of).collect();
        assert_eq!((t.converted, ids.len()), (2, 2));
        assert!(ids[0].is_some() && ids[0] != ids[1]);
    }
}
