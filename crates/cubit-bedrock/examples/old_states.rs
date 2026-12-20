//! Block states of older Bedrock versions put into a world for the game to
//! load, and compared with what it makes of them
//! (`tools/gate/bedrock-upgrade.mjs`).
//!
//!   old_states write <world> <states> <cx> <cz>
//!   old_states read  <world> <states> <cx> <cz>
//!
//! `<states>` is `metadata` for every block name and metadata value of
//! before 1.13, or a palette of the game: the NBT documents of a file of the
//! BedrockBlockPaletteArchive, one after another, as the game sends them
//! over the network, fluids left out. `write` puts each state at every other block in chunks
//! of their own from `cx` `cz` on along x, and in the chunks two further
//! along z the state [`cubit_bedrock::upgrade::state`] makes of it; `read`
//! prints each place where the game has something else in the one than in
//! the other. Both have stood in the world for as long, so what a block does
//! by itself is in both. `shifted` compares each with the state after it,
//! as a control.

use cubit_bedrock::key::{ChunkKey, Dimension};
use cubit_bedrock::sub_chunk::{Layer, SubChunk, state_text};
use cubit_bedrock::{World, storage, upgrade};
use cubit_leveldb::Change;
use cubit_nbt::{Compound, NamedTag, Tag};

const PER_SUB_CHUNK: usize = 512;
const SUB_CHUNKS: usize = 16;

/// The game's network NBT, as far as block states use it.
struct Network<'a>(&'a [u8]);

impl Network<'_> {
    fn byte(&mut self) -> u8 {
        let b = self.0[0];
        self.0 = &self.0[1..];
        b
    }
    fn number(&mut self) -> u32 {
        let (mut v, mut shift) = (0, 0);
        loop {
            let b = self.byte();
            v |= u32::from(b & 127) << shift;
            if b < 128 {
                return v;
            }
            shift += 7;
        }
    }
    fn text(&mut self) -> String {
        let n = self.number() as usize;
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        String::from_utf8_lossy(a).into_owned()
    }
    fn compound(&mut self) -> Compound {
        let mut out = Compound::new();
        loop {
            let kind = self.byte();
            if kind == 0 {
                return out;
            }
            let name = self.text();
            let value = match kind {
                1 => Tag::Byte(self.byte().cast_signed()),
                3 => {
                    let n = self.number();
                    Tag::Int((n >> 1).cast_signed() ^ -(n & 1).cast_signed())
                }
                8 => Tag::String(self.text().as_str().into()),
                10 => Tag::Compound(self.compound()),
                other => panic!("tag {other}"),
            };
            out.insert(name.as_str(), value);
        }
    }
}

fn states(from: &str) -> Vec<NamedTag> {
    match from {
        "metadata" => {
            upgrade::with_every_metadata().map(|(name, meta)| upgrade::with_metadata(name, meta)).collect()
        }
        file => {
            let bytes = std::fs::read(file).expect("a palette");
            let mut doc = Network(&bytes);
            let mut out = Vec::new();
            while !doc.0.is_empty() {
                assert_eq!(doc.byte(), 10);
                doc.text();
                let mut state = doc.compound();
                // The network's own tags are no part of a stored state.
                for extra in ["network_id", "name_hash", "block_id", "data", "id"] {
                    state.remove(extra);
                }
                out.push(NamedTag::new(Tag::Compound(state)));
            }
            out
        }
    }
}

/// Where the n-th state goes: its chunk along x, sub-chunk, and place in it.
fn place(n: usize) -> (usize, usize, [usize; 3]) {
    let (sub, i) = (n / PER_SUB_CHUNK, n % PER_SUB_CHUNK);
    (sub / SUB_CHUNKS, sub % SUB_CHUNKS, [2 * (i % 8), 2 * (i / 64), 2 * (i / 8 % 8)])
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [mode, world, from, cx, cz] = args.as_slice() else {
        panic!("old_states write|read <world> <states> <cx> <cz>")
    };
    let (cx, cz): (i32, i32) = (cx.parse().expect("cx"), cz.parse().expect("cz"));
    let mut world = World::open(std::path::Path::new(world)).expect("a Bedrock world");
    let mut all = states(from);
    // Not what flows into its neighbours, nor what becomes water.
    all.retain(|s| {
        let now = state_text(&upgrade::state(s));
        let fluid = [
            "water",
            "flowing_",
            "lava",
            "bubble_column",
            "ice",
            "frosted_ice",
            "kelp",
            "seagrass",
            "sponge",
            "wet_sponge",
            "coral",
            "sea_pickle",
        ];
        !fluid.iter().any(|f| now.starts_with(&format!("minecraft:{f}")))
    });
    let chunk = |n: usize| cx + i32::try_from(n).expect("few chunks");
    if mode == "write" {
        let mut changes = Vec::new();
        let today: Vec<NamedTag> = all.iter().map(|s| upgrade::state(s).into_owned()).collect();
        for (list, cz, version) in [(&all, cz, 8), (&today, cz + 2, 9)] {
            for (i, group) in list.chunks(PER_SUB_CHUNK).enumerate() {
                let (c, sy, _) = place(i * PER_SUB_CHUNK);
                if sy == 0 {
                    changes.extend(cubit_bedrock::fresh::new_chunk(Dimension::OVERWORLD, chunk(c), cz, 1));
                }
                let mut palette =
                    vec![upgrade::state(&upgrade::with_metadata("minecraft:air", 0)).into_owned()];
                let mut indices = vec![0u16; storage::VOLUME];
                for (n, state) in group.iter().enumerate() {
                    let (.., [x, y, z]) = place(n);
                    palette.push(state.clone());
                    indices[storage::index(x, y, z)] = u16::try_from(palette.len() - 1).expect("few states");
                }
                let layer = Layer {
                    bits: storage::bits_for(palette.len()),
                    runtime: false,
                    indices,
                    palette,
                    unused: Vec::new(),
                };
                let sy = i8::try_from(sy).expect("16");
                let sub =
                    SubChunk { version, y: (version == 9).then_some(sy), layers: vec![layer], numbers: None };
                let key = ChunkKey::sub_chunk(Dimension::OVERWORLD, chunk(c), cz, sy);
                changes.push(Change::Put(key.to_bytes(), sub.write().expect("it writes")));
            }
        }
        world.db.write(&changes).expect("written");
        println!("{} states in {} chunks", all.len(), all.len().div_ceil(PER_SUB_CHUNK * SUB_CHUNKS));
        return;
    }
    let (mut same, mut forgotten, mut wrong) = (0, 0, std::collections::BTreeMap::<String, usize>::new());
    let game = |n: usize, cz: i32| -> String {
        let (c, sy, [x, y, z]) = place(n);
        let sub = world
            .sub_chunk(Dimension::OVERWORLD, chunk(c), cz, i8::try_from(sy).expect("16"))
            .expect("it reads")
            .expect("the sub-chunk is there");
        let state = sub.layers[0].state(x, y, z).expect("a state");
        let version = state.tag.as_compound().and_then(|c| c.get_i64("version"));
        if version != Some(i64::from(cubit_bedrock::BLOCK_STATE_VERSION)) {
            // The form today's game writes says it saved it; what it does not know it keeps as it was.
            return format!("{} as it was ({version:?})", state_text(state));
        }
        state_text(state)
    };
    for (n, state) in all.iter().enumerate() {
        // The control compares with another state's.
        let (old, today) =
            (game(n, cz), game(if mode == "shifted" { (n + 1) % all.len() } else { n }, cz + 2));
        if old == today {
            same += 1;
        } else if mode == "read" && old.contains(" as it was (") {
            // A name of one beta or version the game itself has forgotten; Cubit knows the block.
            forgotten += 1;
        } else {
            let meta = state.tag.as_compound().and_then(|c| c.get_i64("val"));
            let meta = meta.map_or_else(String::new, |v| format!(" {v}"));
            *wrong
                .entry(format!("{}{meta} is {old} and Cubit makes it {today}", state_text(state)))
                .or_default() += 1;
        }
    }
    for w in wrong.keys() {
        println!("{w}");
    }
    println!(
        "{} of {} states as the game has them, {forgotten} of them of a name the game forgot",
        same + forgotten,
        all.len()
    );
}
