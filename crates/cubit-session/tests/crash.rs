//! The M2 gate: a world survives the process being killed at any point of a
//! commit. The test binary runs itself as a child that commits and is
//! stopped, either at each named step (the `fault-injection` crash points)
//! or by a hard kill at a random moment. The parent then recovers the world
//! and requires every file to match one whole state, before or after a
//! commit, never a mix.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use cubit_session::hash::digest;
use cubit_session::journal::{self, Base, Change};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("cubit-crash-{name}-{}", std::process::id()));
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

/// Deterministic contents: `len` bytes from a seed, starting with the seed.
/// A 4 KiB pseudo-random block, repeated, keeps this fast in test builds.
fn contents(seed: u64, len: usize) -> Vec<u8> {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let block: Vec<u8> = (0..4096)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state.to_le_bytes()[0]
        })
        .collect();
    let mut out = seed.to_le_bytes().to_vec();
    while out.len() < len {
        let take = (len - out.len()).min(block.len());
        out.extend_from_slice(&block[..take]);
    }
    out.truncate(len.max(8));
    out
}

/// Every file of a world folder with its contents, ignoring the lock file.
fn read_world(world: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(dir: &Path, prefix: &str, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            if entry.file_type().unwrap().is_dir() {
                walk(&entry.path(), &path, out);
            } else if path != "session.lock" {
                out.insert(path, std::fs::read(entry.path()).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(world, "", &mut out);
    out
}

fn write_world(world: &Path, files: &BTreeMap<String, Vec<u8>>) {
    for (path, bytes) in files {
        let target = world.join(path);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(target, bytes).unwrap();
    }
}

// --- One commit, stopped at each step -------------------------------------

fn before() -> BTreeMap<String, Vec<u8>> {
    [
        ("level.dat", contents(1, 3_000)),
        ("region/r.0.0.mca", contents(2, 1_500_000)),
        ("region/r.1.0.mca", contents(3, 800_000)),
        ("data/old.dat", contents(4, 500)),
    ]
    .into_iter()
    .map(|(p, b)| (p.to_owned(), b))
    .collect()
}

/// Modifies two files, adds one in a known folder and one in a new folder, deletes one.
fn changes() -> Vec<Change> {
    let base = |seed, len| Base::Is(digest(&contents(seed, len)));
    vec![
        Change::write("region/r.0.0.mca", base(2, 1_500_000), contents(20, 1_600_000)),
        Change::write("region/r.2.0.mca", Base::Absent, contents(21, 900_000)),
        Change::write("entities/r.0.0.mca", Base::Absent, contents(22, 40_000)),
        Change::delete("data/old.dat", base(4, 500)),
        Change::write("level.dat", base(1, 3_000), contents(23, 3_100)),
    ]
}

fn after() -> BTreeMap<String, Vec<u8>> {
    let mut files = before();
    files.remove("data/old.dat");
    files.insert("region/r.0.0.mca".into(), contents(20, 1_600_000));
    files.insert("region/r.2.0.mca".into(), contents(21, 900_000));
    files.insert("entities/r.0.0.mca".into(), contents(22, 40_000));
    files.insert("level.dat".into(), contents(23, 3_100));
    files
}

/// Runs one of this binary's child entry points with the given environment.
fn run_child(entry: &str, env: &[(&str, &str)]) -> std::process::ExitStatus {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args([entry, "--exact", "--nocapture", "--test-threads=1"]);
    for (k, v) in env {
        command.env(k, v);
    }
    command.status().unwrap()
}

/// Child: commits the changes to `CUBIT_CRASH_WORLD`, or recovers it.
#[test]
fn child_commit() {
    let Ok(world) = std::env::var("CUBIT_CRASH_WORLD") else { return };
    let world = PathBuf::from(world);
    if std::env::var("CUBIT_CRASH_MODE").is_ok_and(|m| m == "recover") {
        journal::recover(&world).unwrap();
    } else {
        journal::commit(&world, &changes()).unwrap();
    }
}

#[test]
fn every_step_of_a_commit_survives_a_crash() {
    let steps = [
        "staged",
        "prepared",
        "committed",
        "applied-0",
        "applied-1",
        "applied-2",
        "applied-3",
        "applied-4",
        "finished",
        "cleaned",
    ];
    let committed_from = 2;
    for (i, step) in steps.iter().enumerate() {
        let dir = TempDir::new(step);
        write_world(&dir.0, &before());
        let world = dir.0.to_string_lossy().into_owned();
        let status = run_child("child_commit", &[("CUBIT_CRASH_WORLD", &world), ("CUBIT_CRASH_AT", step)]);
        assert!(!status.success(), "the child should have stopped at {step}");

        let recovery = journal::recover(&dir.0).unwrap();
        let expected = if i >= committed_from { after() } else { before() };
        let label = if i >= committed_from { "after" } else { "before" };
        assert!(
            read_world(&dir.0) == expected,
            "crash at {step}: the world is not exactly as {label} the commit"
        );
        assert!(!dir.0.join(".cubit").exists(), "crash at {step}: the journal folder is left behind");
        assert_eq!(journal::recover(&dir.0).unwrap(), journal::Recovery::default(), "recovery runs once");
        let _ = recovery;
    }
}

#[test]
fn recovery_itself_survives_a_crash() {
    let dir = TempDir::new("recover");
    write_world(&dir.0, &before());
    let world = dir.0.to_string_lossy().into_owned();
    assert!(
        !run_child("child_commit", &[("CUBIT_CRASH_WORLD", &world), ("CUBIT_CRASH_AT", "applied-1")])
            .success()
    );
    // Recovery is interrupted after its third file, then run again.
    assert!(
        !run_child(
            "child_commit",
            &[
                ("CUBIT_CRASH_WORLD", &world),
                ("CUBIT_CRASH_MODE", "recover"),
                ("CUBIT_CRASH_AT", "applied-2")
            ]
        )
        .success()
    );
    let recovery = journal::recover(&dir.0).unwrap();
    assert_eq!(recovery.completed, 1);
    assert!(read_world(&dir.0) == after());
}

#[test]
fn a_commit_that_finishes_leaves_only_the_new_state() {
    let dir = TempDir::new("plain");
    write_world(&dir.0, &before());
    let written = journal::commit(&dir.0, &changes()).unwrap();
    assert_eq!(written.len(), 5);
    assert!(read_world(&dir.0) == after());
    assert!(!dir.0.join(".cubit").exists());
}

// --- Many commits, killed at random moments --------------------------------

const FILES: u64 = 4;

fn generation(file: u64, generation: u64) -> Vec<u8> {
    // Sizes differ per file and generation, around 1 to 2 MB.
    let len = 1_000_000 + usize::try_from((file * 131 + generation * 977) % 1_000_000).unwrap();
    contents(file * 1_000_000 + generation, len)
}

/// Child: commits generation after generation to every file until killed.
#[test]
fn child_generations() {
    let Ok(world) = std::env::var("CUBIT_GENERATIONS_WORLD") else { return };
    let world = PathBuf::from(world);
    journal::recover(&world).unwrap();
    // Continue from the generation the files are at.
    let mut current =
        u64::from_le_bytes(std::fs::read(world.join("f0")).unwrap()[..8].try_into().unwrap()) % 1_000_000;
    loop {
        let next = current + 1;
        let changes: Vec<Change> = (0..FILES)
            .map(|f| {
                Change::write(format!("f{f}"), Base::Is(digest(&generation(f, current))), generation(f, next))
            })
            .collect();
        journal::commit(&world, &changes).unwrap();
        current = next;
    }
}

#[test]
fn hard_kills_at_random_moments_never_mix_states() {
    let dir = TempDir::new("kills");
    for f in 0..FILES {
        std::fs::write(dir.0.join(format!("f{f}")), generation(f, 0)).unwrap();
    }
    let world = dir.0.to_string_lossy().into_owned();
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut generations = Vec::new();
    let mut interrupted = 0;
    for round in 0..40 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let delay = Duration::from_millis(150 + seed % 900);
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["child_generations", "--exact", "--nocapture", "--test-threads=1"])
            .env("CUBIT_GENERATIONS_WORLD", &world)
            .stdout(std::process::Stdio::null())
            .stderr(std::fs::File::create(dir.0.with_extension("stderr")).unwrap())
            .spawn()
            .unwrap();
        std::thread::sleep(delay);
        child.kill().unwrap();
        child.wait().unwrap();

        if journal::needs_recovery(&dir.0).unwrap() {
            interrupted += 1;
        }
        journal::recover(&dir.0).unwrap();
        let f0 = std::fs::read(dir.0.join("f0")).unwrap();
        let g = u64::from_le_bytes(f0[..8].try_into().unwrap()) % 1_000_000;
        for f in 0..FILES {
            let bytes = std::fs::read(dir.0.join(format!("f{f}"))).unwrap();
            assert!(bytes == generation(f, g), "round {round}: f{f} is not at generation {g} like f0");
        }
        assert!(!dir.0.join(".cubit").exists(), "round {round}: journal left behind");
        generations.push(g);
    }
    // The kills must have landed while commits were in flight, and the files kept advancing.
    assert!(
        interrupted >= 10,
        "only {interrupted} of 40 kills interrupted a commit; generations {generations:?}"
    );
    assert!(generations.windows(2).all(|w| w[1] >= w[0]));
    eprintln!(
        "40 hard kills, {interrupted} during a commit, reached generation {}",
        generations.last().unwrap()
    );
}

/// The power fails while a save replaces the world's files; the game is then
/// played before Cubit comes back. What it wrote since is kept.
#[test]
fn an_interrupted_commit_is_not_completed_over_what_the_game_wrote_since() {
    for (path, played) in [("region/r.2.0.mca", contents(90, 700_000)), ("level.dat", contents(91, 3_200))] {
        let dir = TempDir::new("superseded");
        write_world(&dir.0, &before());
        let status = run_child(
            "child_commit",
            &[("CUBIT_CRASH_WORLD", dir.0.to_str().unwrap()), ("CUBIT_CRASH_AT", "applied-0")],
        );
        assert!(!status.success());
        assert!(journal::needs_recovery(&dir.0).unwrap());
        std::fs::write(dir.0.join(path), &played).unwrap();
        let now = read_world(&dir.0);

        let recovery = journal::recover(&dir.0).unwrap();
        assert_eq!((recovery.completed, recovery.superseded), (0, 1), "{path}");
        let kept = read_world(&dir.0);
        assert_eq!(kept[path], played);
        let of_world = |m: &BTreeMap<String, Vec<u8>>| -> BTreeMap<String, Vec<u8>> {
            m.iter().filter(|(p, _)| !p.starts_with(".cubit")).map(|(p, b)| (p.clone(), b.clone())).collect()
        };
        assert_eq!(of_world(&kept), of_world(&now), "nothing else is touched");
        assert!(!journal::needs_recovery(&dir.0).unwrap());
    }
}

/// A file the power cut left as zeros is no change of the game's: the save is completed over it.
#[test]
fn a_file_a_power_cut_emptied_is_restored() {
    let dir = TempDir::new("zeroed");
    write_world(&dir.0, &before());
    run_child(
        "child_commit",
        &[("CUBIT_CRASH_WORLD", dir.0.to_str().unwrap()), ("CUBIT_CRASH_AT", "applied-0")],
    );
    std::fs::write(dir.0.join("level.dat"), vec![0u8; 3_000]).unwrap();
    assert_eq!(journal::recover(&dir.0).unwrap().completed, 1);
    assert_eq!(read_world(&dir.0), after());
}
