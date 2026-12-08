use std::io::Write;
use std::path::{Path, PathBuf};

use cubit_nbt::{Compound, Flavor, List, NamedTag, Tag};
use cubit_world::players::{format_uuid, parse_uuid, read_players};
use flate2::Compression;
use flate2::write::GzEncoder;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("cubit-players-{name}-{}", std::process::id()));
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

fn write_nbt(path: &Path, root: Compound) {
    let bytes = cubit_nbt::to_vec(&NamedTag::new(Tag::Compound(root)), Flavor::Java).unwrap();
    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    gz.write_all(&bytes).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, gz.finish().unwrap()).unwrap();
}

fn write_level(world: &Path, data: Compound) {
    let mut root = Compound::new();
    root.insert("Data", Tag::Compound(data));
    write_nbt(&world.join("level.dat"), root);
}

fn ints(uuid: u128) -> Tag {
    Tag::IntArray(
        (0..4)
            .rev()
            .map(|i| u32::try_from((uuid >> (i * 32)) & 0xFFFF_FFFF).unwrap().cast_signed())
            .collect(),
    )
}

fn player(pos: [f64; 3], dimension: Tag) -> Compound {
    let mut c = Compound::new();
    c.insert("Pos", Tag::List(List::from_items(pos.iter().map(|&v| Tag::Double(v)).collect()).unwrap()));
    c.insert("Dimension", dimension);
    c.insert("Rotation", Tag::List(List::from_items(vec![Tag::Float(90.0), Tag::Float(-15.0)]).unwrap()));
    c
}

const A: &str = "7c0b1e5a-2d3f-4a6b-8c9d-0e1f2a3b4c55";
const B: &str = "0f6e1c3a-1111-4abc-8def-0123456789ab";

#[test]
fn singleplayer_before_26_1_reads_the_host_from_level_dat() {
    let dir = TempDir::new("sp");
    let a = parse_uuid(A).unwrap();
    let mut host = player([1.5, 64.0, -3.5], Tag::String("minecraft:overworld".into()));
    host.insert("UUID", ints(a));
    let mut data = Compound::new();
    data.insert("LastPlayed", Tag::Long(1_700_000_000_000));
    data.insert("Player", Tag::Compound(host));
    write_level(&dir.0, data);
    // The game also writes the host to playerdata; level.dat's copy wins.
    write_nbt(&dir.0.join(format!("playerdata/{A}.dat")), player([9.0, 9.0, 9.0], Tag::Int(-1)));
    std::fs::write(dir.0.join("playerdata/notes.txt"), b"x").unwrap();
    std::fs::write(dir.0.join(format!("playerdata/{A}.dat_old")), b"x").unwrap();

    let found = read_players(&dir.0).unwrap();
    assert_eq!(found.players.len(), 1);
    let p = &found.players[0];
    assert!(p.host);
    assert_eq!(p.uuid, Some(a));
    assert_eq!(p.position, Some([1.5, 64.0, -3.5]));
    assert_eq!(p.rotation, Some([90.0, -15.0]));
    assert_eq!(p.dimension.as_deref(), Some("minecraft:overworld"));
    assert_eq!(p.last_seen, Some(1_700_000_000_000));
    assert!(found.unreadable.is_empty());
}

#[test]
fn since_26_1_the_host_is_in_players_data() {
    let dir = TempDir::new("26");
    let (a, b) = (parse_uuid(A).unwrap(), parse_uuid(B).unwrap());
    let mut data = Compound::new();
    data.insert("LastPlayed", Tag::Long(2_000));
    data.insert("singleplayer_uuid", ints(a));
    write_level(&dir.0, data);
    write_nbt(
        &dir.0.join(format!("players/data/{A}.dat")),
        player([0.0, 70.0, 0.0], Tag::String("minecraft:the_end".into())),
    );
    write_nbt(
        &dir.0.join(format!("players/data/{B}.dat")),
        player([5.0, 6.0, 7.0], Tag::String("minecraft:overworld".into())),
    );
    std::fs::write(dir.0.join("players/data/00000000-0000-0000-0000-000000000001.dat"), b"not nbt").unwrap();

    let found = read_players(&dir.0).unwrap();
    let host = found.players.iter().find(|p| p.host).unwrap();
    assert_eq!(host.uuid, Some(a));
    assert_eq!(host.dimension.as_deref(), Some("minecraft:the_end"));
    assert_eq!(host.last_seen, Some(2_000));
    let guest = found.players.iter().find(|p| p.uuid == Some(b)).unwrap();
    assert!(!guest.host);
    assert!(guest.last_seen.is_some(), "a guest is seen when their file changed");
    assert_eq!(found.unreadable, vec!["players/data/00000000-0000-0000-0000-000000000001.dat".to_owned()]);
    // Most recently seen first: the guest's file is newer than 2 000 ms after 1970.
    assert_eq!(found.players[0].uuid, Some(b));
}

#[test]
fn servers_give_names_and_old_worlds_number_dimensions() {
    let dir = TempDir::new("server");
    write_level(&dir.0, Compound::new());
    let mut p = player([10.0, 20.0, 30.0], Tag::Int(-1));
    let mut bukkit = Compound::new();
    bukkit.insert("lastKnownName", Tag::String("kestrel42".into()));
    bukkit.insert("lastPlayed", Tag::Long(1_234));
    p.insert("bukkit", Tag::Compound(bukkit));
    write_nbt(&dir.0.join(format!("playerdata/{B}.dat")), p);

    let found = read_players(&dir.0).unwrap();
    assert_eq!(found.players.len(), 1);
    let p = &found.players[0];
    assert_eq!(p.name.as_deref(), Some("kestrel42"));
    assert_eq!(p.dimension.as_deref(), Some("minecraft:the_nether"));
    assert_eq!(p.last_seen, Some(1_234));
    assert_eq!(format_uuid(p.uuid.unwrap()), B);
}

#[test]
fn old_hosts_carry_uuid_most_and_least() {
    let dir = TempDir::new("old");
    let a = parse_uuid(A).unwrap();
    let mut host = player([0.0, 0.0, 0.0], Tag::Int(0));
    host.insert("UUIDMost", Tag::Long(u64::try_from(a >> 64).unwrap().cast_signed()));
    host.insert("UUIDLeast", Tag::Long(u64::try_from(a & u128::from(u64::MAX)).unwrap().cast_signed()));
    let mut data = Compound::new();
    data.insert("Player", Tag::Compound(host));
    write_level(&dir.0, data);
    let found = read_players(&dir.0).unwrap();
    assert_eq!(found.players[0].uuid, Some(a));
    assert_eq!(found.players[0].dimension.as_deref(), Some("minecraft:overworld"));
}
