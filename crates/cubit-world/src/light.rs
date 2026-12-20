//! Light and height maps of chunks of before 1.13, made anew after an edit:
//! Minecraft up to 1.12 takes what a chunk has stored for what it is, and
//! does not look again.
//!
//! The rules are the old game's: a block lets through all light, some
//! (water, leaves) or none, by its number alone; light loses one for every
//! block it goes, or what the block takes when that is more; sky light falls
//! straight down at full strength through what lets all of it through. A
//! chunk's light depends on the chunks around it, as light goes 14 blocks
//! at most beyond its source's own, so a chunk is lit from the 3 x 3 around
//! it. `examples/light_check.rs` compares it with what real worlds have
//! stored.

use cubit_nbt::{Compound, List, NamedTag, Tag};

/// What a block takes of the light through it, 0 to 15 (15: all of it).
fn opacity(id: u8) -> u8 {
    match id {
        // Nothing solid, or glass and the like.
        0
        | 6
        | 20
        | 26..=28
        | 31
        | 32
        | 34
        | 36..=40
        | 50
        | 51
        | 52
        | 54
        | 55
        | 59
        | 63..=66
        | 68..=72
        | 75..=78
        | 81
        | 83
        | 85
        | 90
        | 92..=94
        | 95
        | 96
        | 101
        | 102
        | 104..=107
        | 111
        | 113
        | 115..=120
        | 122
        | 127
        | 130..=132
        | 138..=151
        | 154
        | 157
        | 160
        | 165..=167
        | 171
        | 175..=178
        | 183..=200
        | 207
        | 209
        | 217
        | 219..=234 => 0,
        // A piston's base and a moving one let light by.
        29 | 33 => 0,
        18 | 30 | 161 => 1,
        8 | 9 | 79 | 212 => 3,
        _ => 15,
    }
}

/// What a block shines.
fn emission(id: u8) -> u8 {
    match id {
        10 | 11 | 51 | 89 | 91 | 119 | 124 | 138 | 169 | 209 => 15,
        50 | 198 => 14,
        62 => 13,
        90 => 11,
        74 | 94 | 149 | 150 => 9,
        76 | 130 => 7,
        213 => 3,
        39 | 117 | 120 | 122 => 1,
        _ => 0,
    }
}

/// The numbers of a chunk's blocks, 256 high, y then z then x; air where a
/// section is not stored.
fn numbers(level: &Compound) -> Box<[u8]> {
    let mut out = vec![0u8; 65536].into_boxed_slice();
    for s in level.get_list("Sections").map(List::items).unwrap_or_default() {
        let Some(c) = s.as_compound() else { continue };
        let Some(y) = c.get_i64("Y").and_then(|y| usize::try_from(y).ok()).filter(|y| *y < 16) else {
            continue;
        };
        let Some(Tag::ByteArray(blocks)) = c.get("Blocks") else { continue };
        let add = match c.get("Add") {
            Some(Tag::ByteArray(a)) if a.len() == 2048 => Some(a),
            _ => None,
        };
        for (i, b) in blocks.iter().take(4096).enumerate() {
            let high = add.map_or(0, |a| a[i >> 1].cast_unsigned() >> (4 * (i & 1)) & 15);
            // A mod's block: unknown, so taken for a whole one that does not shine.
            out[y * 4096 + i] = if high == 0 { b.cast_unsigned() } else { 1 };
        }
    }
    out
}

/// The blocks of a chunk and the eight around it; `None` where the game has
/// made none, which light does not come from and is dark.
pub type Around<'a> = [[Option<&'a Compound>; 3]; 3];

/// The side of the 3 x 3 chunks, in blocks.
const SIDE: usize = 48;

/// Light of the 3 x 3 chunks around one, exact for the one in the middle.
struct Field {
    ids: Vec<u8>,
    light: Vec<u8>,
}

fn at(x: usize, y: usize, z: usize) -> usize {
    (y * SIDE + z) * SIDE + x
}

impl Field {
    fn new(around: &Around<'_>) -> Self {
        let mut ids = vec![0u8; SIDE * SIDE * 256];
        for (cz, row) in around.iter().enumerate() {
            for (cx, chunk) in row.iter().enumerate() {
                // Land not made yet lets nothing in.
                let blocks = chunk.map(numbers);
                for y in 0..256 {
                    for z in 0..16 {
                        let from = (y * 16 + z) * 16;
                        let to = at(cx * 16, y, cz * 16 + z);
                        match &blocks {
                            Some(b) => ids[to..to + 16].copy_from_slice(&b[from..from + 16]),
                            None => ids[to..to + 16].fill(1),
                        }
                    }
                }
            }
        }
        Self { light: vec![0; ids.len()], ids }
    }

    /// Spreads what is lit until nothing gets brighter.
    fn spread(&mut self, from: Vec<usize>) {
        let mut by_level: Vec<Vec<usize>> = vec![Vec::new(); 16];
        for i in from {
            by_level[usize::from(self.light[i])].push(i);
        }
        for level in (2..16u8).rev() {
            // Cells join their own level as others of it are done.
            let mut next = 0;
            let mut cells = std::mem::take(&mut by_level[usize::from(level)]);
            while next < cells.len() {
                let i = cells[next];
                next += 1;
                if self.light[i] != level {
                    continue;
                }
                let (x, z, y) = (i % SIDE, i / SIDE % SIDE, i / (SIDE * SIDE));
                let near = [
                    (x > 0).then(|| i - 1),
                    (x + 1 < SIDE).then(|| i + 1),
                    (z > 0).then(|| i - SIDE),
                    (z + 1 < SIDE).then(|| i + SIDE),
                    (y > 0).then(|| i - SIDE * SIDE),
                    (y < 255).then(|| i + SIDE * SIDE),
                ];
                for n in near.into_iter().flatten() {
                    let to = level.saturating_sub(opacity(self.ids[n]).max(1));
                    if to > self.light[n] {
                        self.light[n] = to;
                        if to == level {
                            cells.push(n);
                        } else {
                            by_level[usize::from(to)].push(n);
                        }
                    }
                }
            }
        }
    }

    fn blocks(&mut self) {
        self.light.fill(0);
        let mut from = Vec::new();
        for (i, id) in self.ids.iter().enumerate() {
            let shines = emission(*id);
            if shines > 0 {
                self.light[i] = shines;
                from.push(i);
            }
        }
        self.spread(from);
    }

    fn sky(&mut self) {
        self.light.fill(0);
        let mut from = Vec::new();
        for z in 0..SIDE {
            for x in 0..SIDE {
                let mut light = 15u8;
                for y in (0..256).rev() {
                    let i = at(x, y, z);
                    // At full strength through what takes nothing; what takes some takes it here.
                    let takes = opacity(self.ids[i]);
                    light = light.saturating_sub(takes);
                    if light == 0 {
                        break;
                    }
                    self.light[i] = light;
                    from.push(i);
                }
            }
        }
        self.spread(from);
    }

    /// The middle chunk's section `sy` as a nibble array.
    fn section(&self, sy: usize) -> Vec<i8> {
        let mut out = vec![0u8; 2048];
        for i in 0..4096 {
            let v = self.light[at(16 + (i & 15), sy * 16 + (i >> 8), 16 + (i >> 4 & 15))];
            out[i >> 1] |= v << (4 * (i & 1));
        }
        out.into_iter().map(u8::cast_signed).collect()
    }

    /// How high the light reaches down in each column of the middle chunk:
    /// the height above its highest block that takes any.
    fn heights(&self) -> Vec<i32> {
        (0..256)
            .map(|i| {
                let (x, z) = (16 + (i & 15), 16 + (i >> 4));
                let top = (0..256).rev().find(|&y| opacity(self.ids[at(x, y, z)]) > 0);
                top.map_or(0, |y| i32::try_from(y).unwrap_or(0) + 1)
            })
            .collect()
    }
}

fn level_of(doc: &NamedTag) -> Option<&Compound> {
    doc.tag.as_compound()?.get_compound("Level")
}

/// Makes the light and the height map of a chunk anew, from itself and the
/// eight chunks around it (`around`, rows from north to south, the chunk's
/// own place in the middle left out). The Nether and the End have no sky.
/// True where anything stored changed.
pub fn relight(doc: &mut NamedTag, around: &[[Option<&NamedTag>; 3]; 3], sky: bool) -> bool {
    let Some(own) = level_of(doc).cloned() else { return false };
    let mut levels: Around<'_> = [[None; 3]; 3];
    for (z, row) in around.iter().enumerate() {
        for (x, chunk) in row.iter().enumerate() {
            levels[z][x] = chunk.and_then(level_of);
        }
    }
    levels[1][1] = Some(&own);
    let mut field = Field::new(&levels);
    let heights = field.heights();
    let stored: Vec<usize> = own
        .get_list("Sections")
        .map(List::items)
        .unwrap_or_default()
        .iter()
        .filter_map(|s| usize::try_from(s.as_compound()?.get_i64("Y")?).ok().filter(|y| *y < 16))
        .collect();
    field.blocks();
    let by_blocks: Vec<Vec<i8>> = stored.iter().map(|&sy| field.section(sy)).collect();
    let by_sky: Option<Vec<Vec<i8>>> = sky.then(|| {
        field.sky();
        stored.iter().map(|&sy| field.section(sy)).collect()
    });
    let Some(Tag::Compound(level)) = doc.tag.as_compound_mut().and_then(|r| r.get_mut("Level")) else {
        return false;
    };
    let mut changed = false;
    let mut put = |c: &mut Compound, key: &str, to: Tag| {
        if c.get(key) != Some(&to) {
            c.insert(key, to);
            changed = true;
        }
    };
    put(level, "HeightMap", Tag::IntArray(heights));
    if let Some(Tag::List(sections)) = level.get("Sections").cloned() {
        let mut n = 0;
        let lit = sections.iter().map(|s| {
            let mut s = s.clone();
            if let Tag::Compound(c) = &mut s
                && c.get_i64("Y").is_some_and(|y| (0..16).contains(&y))
            {
                put(c, "BlockLight", Tag::ByteArray(by_blocks[n].clone()));
                if let Some(sky) = &by_sky {
                    put(c, "SkyLight", Tag::ByteArray(sky[n].clone()));
                }
                n += 1;
            }
            s
        });
        let lit: Vec<Tag> = lit.collect();
        if let Ok(lit) = List::from_items(lit) {
            level.insert("Sections", Tag::List(lit));
        }
    }
    changed
}
