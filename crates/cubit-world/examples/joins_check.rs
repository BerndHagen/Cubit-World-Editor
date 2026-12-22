//! Compares the shapes Cubit gives blocks that join
//! ([`cubit_registry::joins`]) with those the game gave them:
//!
//! ```text
//! joins_check <world as stored> <its copy the game loaded and saved> <cx1> <cz1> <cx2> <cz2> [flattened] [only=<block>]
//! ```
//!
//! With `only=` just that block is compared, read from the first world as if it said nothing of its shape.
//!
//! Each block of the chunks named that joins, settled from the first world,
//! must be as it is in the second; blocks that became others there are left
//! out, and redstone's power and what opens by it are not compared.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use cubit_anvil::{ChunkIndex, Region};
use cubit_chunk::{BlockState, Chunk};
use cubit_nbt::Flavor;

type Chunks = HashMap<(i32, i32), Chunk>;

/// Where a Bedrock world leaves joins unsaid; `None` for a Java world, which says none before 1.13.
type Unsaid = Option<std::collections::HashSet<[i32; 3]>>;

fn read(world: &Path, [x1, z1, x2, z2]: [i32; 4]) -> (Chunks, Unsaid) {
    let wanted = || (z1 - 1..=z2 + 1).flat_map(|z| (x1 - 1..=x2 + 1).map(move |x| (x, z)));
    if cubit_bedrock::is_bedrock_world(world) {
        let world = cubit_bedrock::World::open(world).expect("a world");
        let overworld = cubit_bedrock::Dimension::OVERWORLD;
        let doc = |(x, z)| world.java_chunk_document(overworld, x, z).ok()?;
        let mut unsaid = std::collections::HashSet::new();
        for (cx, cz) in wanted() {
            for s in world.java_sections(overworld, cx, cz).ok().flatten().unwrap_or_default() {
                for (i, _) in s.indices.iter().enumerate().filter(|(_, p)| s.unsaid[usize::from(**p)]) {
                    let n = i32::try_from(i).unwrap_or(0);
                    unsaid.insert([cx * 16 + (n & 15), s.y * 16 + (n >> 8), cz * 16 + (n >> 4 & 15)]);
                }
            }
        }
        return (wanted().filter_map(|p| Some((p, Chunk::from_nbt(doc(p)?).ok()?))).collect(), Some(unsaid));
    }
    let folder = [world.join("region"), world.join("dimensions/minecraft/overworld/region")];
    let folder = folder.iter().find(|f| f.is_dir()).expect("a region folder");
    let mut regions: HashMap<(i32, i32), Option<Region>> = HashMap::new();
    let mut out = Chunks::new();
    for (x, z) in wanted() {
        let at = (x.div_euclid(32), z.div_euclid(32));
        let region = regions
            .entry(at)
            .or_insert_with(|| Region::open(&folder.join(format!("r.{}.{}.mca", at.0, at.1))).ok());
        let local = |v: i32| usize::try_from(v.rem_euclid(32)).unwrap_or(0);
        let index = ChunkIndex::new(local(x), local(z)).expect("below 32");
        let Some(Ok(Some(stored))) = region.as_ref().map(|r| r.chunk(index)) else { continue };
        let raw = stored.decompress().expect("a chunk");
        let doc = cubit_nbt::from_slice_prefix(&raw, Flavor::Java).expect("a chunk").0;
        if let Ok(chunk) = cubit_datafix::legacy::readable_chunk(doc) {
            out.insert((x, z), chunk);
        }
    }
    (out, None)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize| args[i].parse::<i32>().expect("a chunk coordinate");
    let area = [number(2), number(3), number(4), number(5)];
    let flattened = args.iter().any(|a| a == "flattened");
    let only = args.iter().find_map(|a| a.strip_prefix("only=")).map(|b| format!("minecraft:{b}"));
    let ((before, unsaid), (after, _)) = (read(Path::new(&args[0]), area), read(Path::new(&args[1]), area));
    // Every state with all its properties, as the rules read them.
    let version = before.values().map(Chunk::data_version).max().expect("chunks");
    let mut whole: HashMap<BlockState, BlockState> = HashMap::new();
    for s in
        before.values().flat_map(|c| c.sections()).filter_map(|s| s.blocks.as_ref()).flat_map(|b| b.palette())
    {
        whole.entry(s.clone()).or_insert_with(|| {
            let bare = BlockState::new(s.name.clone());
            let said = if only.as_ref() == Some(&s.name) { &bare } else { s };
            cubit_registry::complete(said, version).into_owned()
        });
    }
    let local = |v: i32| usize::try_from(v.rem_euclid(16)).unwrap_or(0);
    let block = |[x, y, z]: [i32; 3]| {
        let chunk = before.get(&(x.div_euclid(16), z.div_euclid(16)))?;
        whole.get(chunk.block(local(x), y, local(z))?)
    };
    let shape = |s: &BlockState| -> Vec<(String, String)> {
        let live = ["power", "powered", "open", "waterlogged", "attached", "distance", "age"];
        let mut p: Vec<_> =
            s.properties.iter().filter(|(k, _)| !live.contains(&k.as_str())).cloned().collect();
        p.sort();
        p
    };
    let (mut compared, mut changed, mut was_wrong) = (0u64, 0u64, 0u64);
    let mut kinds: BTreeMap<String, u64> = BTreeMap::new();
    let mut differ: BTreeMap<String, (u64, [i32; 3])> = BTreeMap::new();
    for (&(cx, cz), chunk) in &before {
        if !(area[0]..=area[2]).contains(&cx) || !(area[1]..=area[3]).contains(&cz) {
            continue;
        }
        let Some(game) = after.get(&(cx, cz)) else { continue };
        for section in chunk.sections() {
            let Some(blocks) = &section.blocks else { continue };
            let joins: Vec<bool> = blocks
                .palette()
                .iter()
                .map(|s| cubit_registry::joins::joins(&s.name) && only.as_ref().is_none_or(|o| *o == s.name))
                .collect();
            for (i, _) in blocks.indices().iter().enumerate().filter(|(_, p)| joins[usize::from(**p)]) {
                let n = i32::try_from(i).unwrap_or(0);
                let at = [cx * 16 + (n & 15), section.y * 16 + (n >> 8), cz * 16 + (n >> 4 & 15)];
                if unsaid.as_ref().is_some_and(|u| !u.contains(&at)) {
                    continue;
                }
                let (Some(own), Some(now)) = (block(at), game.block(local(at[0]), at[1], local(at[2])))
                else {
                    continue;
                };
                let now = cubit_registry::complete(now, game.data_version());
                let made = cubit_registry::joins::settled(
                    &block,
                    at,
                    cubit_registry::joins::Rules { version, flattened, bedrock: unsaid.is_some() },
                );
                let made = made.as_ref().unwrap_or(own);
                if made.name != now.name {
                    changed += 1;
                    continue;
                }
                compared += 1;
                let kind = own.name.rsplit('_').next().unwrap_or_default().to_owned();
                *kinds.entry(kind).or_default() += 1;
                was_wrong += u64::from(shape(own) != shape(&now));
                if shape(made) != shape(&now) {
                    let e = differ.entry(format!("{made}  game: {now}")).or_insert((0, at));
                    e.0 += 1;
                }
            }
        }
    }
    let mut list: Vec<_> = differ.into_iter().collect();
    list.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
    let wrong: u64 = list.iter().map(|(_, (n, _))| n).sum();
    for (what, (n, at)) in list.iter().take(40) {
        println!("{n}\t{what}\t(such as {} {} {})", at[0], at[1], at[2]);
    }
    println!(
        "{compared} blocks that join compared, {was_wrong} of them not stored as the game has them, {changed} became others; {wrong} differences"
    );
}
