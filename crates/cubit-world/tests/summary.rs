use std::io::Write;
use std::path::{Path, PathBuf};

use cubit_nbt::{Compound, Flavor, NamedTag, Tag};
use cubit_world::{Error, GameMode, read_summary, scan_folder, verify_world};
use flate2::Compression;
use flate2::write::GzEncoder;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("cubit-world-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_level(world: &Path, data: Compound) {
    let mut root = Compound::new();
    root.insert("Data", Tag::Compound(data));
    let bytes = cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(root)), Flavor::Java).unwrap();
    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    gz.write_all(&bytes).unwrap();
    std::fs::create_dir_all(world).unwrap();
    std::fs::write(world.join("level.dat"), gz.finish().unwrap()).unwrap();
}

fn modern_level() -> Compound {
    let mut version = Compound::new();
    version.insert("Name", Tag::String("1.21.11".into()));
    let mut world_gen = Compound::new();
    world_gen.insert("seed", Tag::Long(-42));
    let mut data = Compound::new();
    data.insert("LevelName", Tag::String("Museum".into()));
    data.insert("Version", Tag::Compound(version));
    data.insert("DataVersion", Tag::Int(4671));
    data.insert("GameType", Tag::Int(1));
    data.insert("hardcore", Tag::Byte(0));
    data.insert("LastPlayed", Tag::Long(1_765_000_000_000));
    data.insert("WorldGenSettings", Tag::Compound(world_gen));
    let mut spawn = Compound::new();
    spawn.insert("pos", Tag::IntArray(vec![-240, 68, -32]));
    data.insert("spawn", Tag::Compound(spawn));
    data
}

#[test]
fn summary_reads_level_fields() {
    let dir = TempDir::new("summary");
    let world = dir.0.join("Museum");
    write_level(&world, modern_level());
    std::fs::write(world.join("icon.png"), b"png").unwrap();
    std::fs::create_dir_all(world.join("poi")).unwrap();
    std::fs::write(world.join("poi").join("r.0.0.mca"), b"").unwrap();

    let s = read_summary(&world).unwrap();
    assert_eq!(s.name, "Museum");
    assert_eq!(s.version.as_deref(), Some("1.21.11"));
    assert_eq!(s.data_version, Some(4671));
    assert_eq!(s.game_mode, Some(GameMode::Creative));
    assert!(!s.hardcore);
    assert_eq!(s.seed, Some(-42));
    assert_eq!(s.spawn, Some([-240, 68, -32]), "1.21.9 and later");
    assert_eq!(s.last_played, Some(1_765_000_000_000));
    assert_eq!(s.icon, Some(world.join("icon.png")));
    assert_eq!(s.regions.poi_files, 1);
    assert!(s.size_bytes > 0);
}

#[test]
fn old_worlds_use_random_seed_and_folder_name() {
    let dir = TempDir::new("old");
    let world = dir.0.join("Beta Save");
    let mut data = Compound::new();
    data.insert("RandomSeed", Tag::Long(7));
    data.insert("SpawnX", Tag::Int(5));
    data.insert("SpawnY", Tag::Int(70));
    data.insert("SpawnZ", Tag::Int(-6));
    data.insert("LevelName", Tag::String("  ".into()));
    write_level(&world, data);
    let s = read_summary(&world).unwrap();
    assert_eq!((s.name.as_str(), s.seed), ("Beta Save", Some(7)));
    assert_eq!((s.version.as_deref(), s.data_version), (Some("1.8 or older"), Some(0)));
    assert_eq!(s.spawn, Some([5, 70, -6]), "before 1.21.9");
}

#[test]
fn scan_lists_worlds_and_reports_broken_ones() {
    let dir = TempDir::new("scan");
    write_level(&dir.0.join("A"), modern_level());
    std::fs::create_dir_all(dir.0.join("B")).unwrap();
    std::fs::write(dir.0.join("B").join("level.dat"), b"not nbt").unwrap();
    std::fs::create_dir_all(dir.0.join("not a world")).unwrap();

    let results = scan_folder(&dir.0).unwrap();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].1.as_ref().unwrap().name, "Museum");
    assert_eq!(results[1].0, dir.0.join("B"));
    assert!(matches!(results[1].1, Err(Error::Nbt { .. })));

    // A world folder given on its own is that one world, not the folders inside it.
    std::fs::create_dir_all(dir.0.join("A").join("datapacks")).unwrap();
    let alone = scan_folder(&dir.0.join("A")).unwrap();
    assert_eq!(alone.len(), 1);
    assert_eq!(alone[0].0, dir.0.join("A"));
    assert_eq!(alone[0].1.as_ref().unwrap().name, "Museum");
}

#[test]
fn verify_checks_level_data_and_can_stop_early() {
    let dir = TempDir::new("verify");
    let world = dir.0.join("W");
    write_level(&world, modern_level());
    let report = verify_world(&world, |_| true).unwrap();
    assert!(report.passed());
    assert_eq!(report.tallies[0].label, "Data files");
    assert_eq!(report.tallies[0].files, 1);

    let mut calls = 0;
    verify_world(&world, |_| {
        calls += 1;
        false
    })
    .unwrap();
    assert_eq!(calls, 1);
    assert!(matches!(verify_world(&dir.0, |_| true), Err(Error::NotAWorld { .. })));
}

/// Writes a region holding one chunk, in local slot 30, 31, that says it is
/// at `position` and whose NBT is followed by `trailing` stray bytes.
fn write_region(world: &Path, name: &str, position: (i32, i32), trailing: usize) {
    // The smallest chunk the chunk model accepts: a 1.21 chunk without sections.
    let mut root = Compound::new();
    root.insert("DataVersion", Tag::Int(4671));
    root.insert("xPos", Tag::Int(position.0));
    root.insert("zPos", Tag::Int(position.1));
    let mut nbt = cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(root)), Flavor::Java).unwrap();
    nbt.extend(std::iter::repeat_n(0u8, trailing));
    let chunk = cubit_anvil::StoredChunk {
        compression: cubit_anvil::Compression::Zlib,
        data: cubit_anvil::Compression::Zlib.compress(&nbt).unwrap().into(),
        timestamp: 0,
        external: false,
    };
    let mut builder = cubit_anvil::RegionBuilder::new();
    builder.insert(cubit_anvil::ChunkIndex::new(30, 31).unwrap(), chunk);
    let folder = world.join("region");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(name), builder.build().unwrap().region).unwrap();
}

#[test]
fn stopping_after_the_last_data_file_skips_the_regions() {
    let dir = TempDir::new("stop");
    let world = dir.0.join("W");
    write_level(&world, modern_level());
    write_region(&world, "r.0.0.mca", (30, 31), 0);

    let mut calls = 0;
    let report = verify_world(&world, |_| {
        calls += 1;
        false
    })
    .unwrap();
    assert_eq!(calls, 1);
    assert!(report.stopped);
    assert_eq!(report.tallies.len(), 1, "no region was read");

    let report = verify_world(&world, |_| true).unwrap();
    assert!(!report.stopped);
    assert_eq!(report.tallies.len(), 2);
}

#[test]
fn a_chunk_in_the_wrong_place_is_a_warning() {
    let dir = TempDir::new("misplaced");
    let world = dir.0.join("W");
    write_level(&world, modern_level());
    // Slot 30, 31 of region -1, -1 is chunk -2, -1.
    write_region(&world, "r.-1.-1.mca", (0, 0), 0);
    let report = verify_world(&world, |_| true).unwrap();
    assert!(report.passed());
    assert_eq!(report.decoded_chunks, 1);
    assert_eq!(report.warnings.len(), 1);
    assert_eq!(report.warnings[0].chunk, Some((-2, -1)));
    assert_eq!(report.warnings[0].message, "the chunk says it is at 0, 0");
}

#[test]
fn trailing_bytes_are_a_warning_at_world_chunk_coordinates() {
    let dir = TempDir::new("trailing");
    let world = dir.0.join("W");
    write_level(&world, modern_level());
    write_region(&world, "r.-1.-1.mca", (-2, -1), 72);

    let report = verify_world(&world, |_| true).unwrap();
    assert!(report.passed());
    assert_eq!(report.warnings.len(), 1);
    let w = &report.warnings[0];
    assert_eq!(w.file, Path::new("region").join("r.-1.-1.mca").display().to_string());
    assert_eq!(w.chunk, Some((-2, -1)));
    assert_eq!(w.message, "72 bytes after the root tag");
}

/// A region whose header lists `chunks` chunks; the summary reads only headers.
fn write_header_only(folder: &Path, chunks: usize) {
    let mut header = vec![0u8; 8192];
    for entry in header.chunks_mut(4).take(chunks) {
        entry.copy_from_slice(&[0, 0, 2, 1]);
    }
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(folder.join("r.0.0.mca"), header).unwrap();
}

#[test]
fn chunks_are_counted_per_dimension() {
    let dir = TempDir::new("dimensions");
    let world = dir.0.join("W");
    write_level(&world, modern_level());
    write_header_only(&world.join("region"), 5);
    write_header_only(&world.join("DIM-1").join("region"), 3);
    write_header_only(&world.join("DIM1").join("region"), 2);
    write_header_only(&world.join("dimensions").join("pack").join("moon").join("region"), 7);
    // Entity regions are not block chunks.
    write_header_only(&world.join("DIM-1").join("entities"), 4);

    let r = read_summary(&world).unwrap().regions;
    assert_eq!((r.overworld_chunks, r.nether_chunks, r.end_chunks), (5, 3, 2));
    assert_eq!(r.chunks, 17, "the data pack dimension counts in the total");
}

fn write_nbt(path: &Path, root: Compound) {
    let bytes = cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(root)), Flavor::Java).unwrap();
    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    gz.write_all(&bytes).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, gz.finish().unwrap()).unwrap();
}

/// A level.dat as 26.1 and later write it: no seed, hardcore under difficulty_settings.
fn level_26() -> Compound {
    let mut data = modern_level();
    data.remove("WorldGenSettings");
    data.remove("hardcore");
    data.insert("DataVersion", Tag::Int(5023));
    let mut difficulty = Compound::new();
    difficulty.insert("difficulty", Tag::String("hard".into()));
    difficulty.insert("hardcore", Tag::Byte(1));
    data.insert("difficulty_settings", Tag::Compound(difficulty));
    data
}

#[test]
fn worlds_since_26_1_keep_dimensions_seed_and_players_in_their_new_places() {
    let dir = TempDir::new("layout-26");
    let world = dir.0.join("W");
    write_level(&world, level_26());
    let mut settings = Compound::new();
    settings.insert("seed", Tag::Long(1_747_564_154));
    let mut root = Compound::new();
    root.insert("data", Tag::Compound(settings));
    write_nbt(&world.join("data/minecraft/world_gen_settings.dat"), root);
    let dims = world.join("dimensions/minecraft");
    write_header_only(&dims.join("overworld/region"), 5);
    write_header_only(&dims.join("the_nether/region"), 3);
    write_header_only(&dims.join("the_end/region"), 2);
    write_header_only(&world.join("dimensions/pack/moon/region"), 7);
    for file in [
        "players/data/0a0b.dat",
        "data/minecraft/maps/1.dat",
        "dimensions/minecraft/the_end/data/minecraft/ender_dragon_fight.dat",
    ] {
        write_nbt(&world.join(file), Compound::new());
    }
    // Data packs are not saved data.
    write_nbt(&world.join("datapacks/pack/data/x.dat"), Compound::new());

    let s = read_summary(&world).unwrap();
    assert_eq!((s.seed, s.hardcore), (Some(1_747_564_154), true));
    let r = s.regions;
    assert_eq!((r.overworld_chunks, r.nether_chunks, r.end_chunks, r.chunks), (5, 3, 2, 17));
    let files: Vec<String> = cubit_world::data_files(&world)
        .unwrap()
        .iter()
        .map(|p| {
            p.strip_prefix(&world)
                .unwrap()
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        })
        .collect();
    assert_eq!(
        files,
        [
            "level.dat",
            "players/data/0a0b.dat",
            "data/minecraft/maps/1.dat",
            "data/minecraft/world_gen_settings.dat",
            "dimensions/minecraft/the_end/data/minecraft/ender_dragon_fight.dat",
        ]
    );
}

/// World Downloader writes a `level.dat` that names no version, whatever its
/// chunks are of (a server saved in 2026 with chunks of 1.21.10).
#[test]
fn a_world_whose_level_names_no_version_has_its_chunks_version() {
    use cubit_nbt::{Compound, Flavor, NamedTag, Tag};
    let dir = std::env::temp_dir().join(format!("cubit-no-version-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("region")).unwrap();
    let write = |c: Compound| cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(c)), Flavor::Java).unwrap();
    let mut root = Compound::new();
    root.insert("Data", Tag::Compound(Compound::new()));
    std::fs::write(dir.join("level.dat"), write(root)).unwrap();
    assert_eq!(cubit_world::data_version(&dir).unwrap(), 0, "no chunk to ask either");
    // One chunk, uncompressed (3), in the third sector of its region file.
    let mut chunk = Compound::new();
    chunk.insert("DataVersion", Tag::Int(4556));
    let nbt = write(chunk);
    let mut region = vec![0u8; 3 * 4096];
    region[2..4].copy_from_slice(&[2, 1]);
    region[8192..8196].copy_from_slice(&u32::try_from(nbt.len() + 1).unwrap().to_be_bytes());
    region[8196] = 3;
    region[8197..8197 + nbt.len()].copy_from_slice(&nbt);
    std::fs::write(dir.join("region/r.0.0.mca"), region).unwrap();
    assert_eq!(cubit_world::data_version(&dir).unwrap(), 4556);
    let summary = cubit_world::read_summary(&dir).unwrap();
    assert_eq!(
        (summary.data_version, summary.version.as_deref(), summary.era),
        (Some(4556), Some("1.21.10"), None)
    );
    std::fs::remove_dir_all(dir).unwrap();
}
