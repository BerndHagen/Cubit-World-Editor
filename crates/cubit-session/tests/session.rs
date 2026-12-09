use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use cubit_session::hash::digest;
use cubit_session::journal::{self, Base, Change};
use cubit_session::{BackupStore, CommitStep, Session, SessionError, WorldFolders, WorldLock};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("cubit-session-{name}-{}", std::process::id()));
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

fn world(dir: &Path) -> PathBuf {
    let world = dir.join("World");
    std::fs::create_dir_all(world.join("region")).unwrap();
    std::fs::write(world.join("level.dat"), b"level-1").unwrap();
    std::fs::write(world.join("region").join("r.0.0.mca"), vec![7u8; 10_000]).unwrap();
    world
}

#[test]
fn a_world_has_one_editor_at_a_time() {
    let dir = TempDir::new("lock");
    let world = world(&dir.0);
    assert!(!WorldLock::is_held(&world).unwrap());
    let lock = WorldLock::acquire(&world).unwrap();
    assert!(WorldLock::is_held(&world).unwrap());
    assert!(WorldLock::is_held(&world).unwrap(), "probing does not drop the lock");
    assert!(matches!(WorldLock::acquire(&world), Err(SessionError::InUse { .. })));
    assert!(matches!(
        Session::edit(&world, BackupStore::new(dir.0.join("backups"))),
        Err(SessionError::InUse { .. })
    ));
    drop(lock);
    assert!(!WorldLock::is_held(&world).unwrap());
    // Readable once released: on Windows the lock blocks even reading.
    assert_eq!(
        std::fs::read(world.join("session.lock")).unwrap(),
        "\u{2603}".as_bytes(),
        "the game's snowman"
    );
    drop(WorldLock::acquire(&world).unwrap());
}

/// A Java program that holds the lock the way the game does: FileChannel.tryLock on session.lock.
const JAVA_LOCKER: &str = r#"
import java.nio.channels.FileChannel;
import java.nio.file.*;
public class Locker {
    public static void main(String[] args) throws Exception {
        FileChannel ch = FileChannel.open(Paths.get(args[0], "session.lock"), StandardOpenOption.CREATE, StandardOpenOption.WRITE);
        java.nio.channels.FileLock lock = ch.tryLock();
        System.out.println(lock == null ? "busy" : "locked");
        System.out.flush();
        if (lock != null) Thread.sleep(Long.parseLong(args[1]));
    }
}
"#;

fn java() -> Option<PathBuf> {
    let java = std::env::var_os("JAVA_HOME")
        .map_or_else(|| PathBuf::from("java"), |home| PathBuf::from(home).join("bin").join("java"));
    Command::new(&java)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()?
        .success()
        .then_some(java)
}

fn run_locker(java: &Path, dir: &Path, world: &Path, hold_ms: u64) -> (Child, String) {
    let source = dir.join("Locker.java");
    std::fs::write(&source, JAVA_LOCKER).unwrap();
    let mut child = Command::new(java)
        .arg(&source)
        .arg(world)
        .arg(hold_ms.to_string())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(child.stdout.as_mut().unwrap()), &mut line)
        .unwrap();
    (child, line.trim().to_owned())
}

#[test]
fn the_lock_excludes_and_is_excluded_by_java() {
    let Some(java) = java() else {
        // CI sets CUBIT_REQUIRE_JAVA so that this check can never pass by being skipped.
        assert!(
            std::env::var_os("CUBIT_REQUIRE_JAVA").is_none(),
            "no Java runtime, but CUBIT_REQUIRE_JAVA is set"
        );
        eprintln!("skipped: no Java runtime to hold a lock as the game does");
        return;
    };
    let dir = TempDir::new("java");
    let world = world(&dir.0);

    // Java holds the world for three seconds: Cubit must see it and refuse.
    // Java exits on its own; `java` may be a launcher whose real JVM a kill would miss.
    let (mut child, state) = run_locker(&java, &dir.0, &world, 3_000);
    assert_eq!(state, "locked");
    assert!(WorldLock::is_held(&world).unwrap());
    assert!(matches!(WorldLock::acquire(&world), Err(SessionError::InUse { .. })));
    child.wait().unwrap();

    // Once Java is gone the lock is free; then Cubit holds it and Java must fail.
    let deadline = Instant::now() + Duration::from_secs(5);
    let lock = loop {
        match WorldLock::acquire(&world) {
            Ok(lock) => break lock,
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => panic!("the lock stayed taken after Java exited: {e}"),
        }
    };
    let (mut child, state) = run_locker(&java, &dir.0, &world, 0);
    assert_ne!(state, "locked", "Java took a lock Cubit holds");
    let _ = child.wait();
    drop(lock);
}

#[test]
fn a_commit_reports_each_step_up_to_its_total() {
    let dir = TempDir::new("progress");
    let world = world(&dir.0);
    let mut session = Session::edit(&world, BackupStore::new(dir.0.join("backups"))).unwrap();
    let region = std::fs::read(world.join("region/r.0.0.mca")).unwrap();
    let changes = [
        Change::write("level.dat", Base::Is(digest(b"level-1")), b"level-2".to_vec()),
        Change::write("region/r.0.0.mca", Base::Is(digest(&region)), vec![9u8; 12_000]),
        Change::write("data/raids.dat", Base::Absent, b"raids".to_vec()),
    ];
    let mut reports = Vec::new();
    session
        .commit_with(&changes, "First", &mut |step, done, total| reports.push((step, done, total)))
        .unwrap();

    // Steps come in order, each counts up from 0 to its total and never past it.
    let steps: Vec<_> = reports.iter().map(|r| r.0).fold(Vec::new(), |mut v, s| {
        if v.last() != Some(&s) {
            v.push(s);
        }
        v
    });
    assert_eq!(steps, [CommitStep::BackingUp, CommitStep::Writing, CommitStep::Recording]);
    for step in steps {
        let counts: Vec<_> = reports.iter().filter(|r| r.0 == step).map(|r| (r.1, r.2)).collect();
        let total = counts[0].1;
        assert_eq!(counts.first(), Some(&(0, total)), "{step:?} starts at 0");
        assert_eq!(counts.last(), Some(&(total, total)), "{step:?} ends at its total");
        assert!(counts.windows(2).all(|w| w[0].0 <= w[1].0 && w[1].1 == total), "{step:?} counts up");
    }
    let total_of = |step| reports.iter().find(|r| r.0 == step).unwrap().2;
    assert_eq!(total_of(CommitStep::BackingUp), 2, "the world's two files");
    assert_eq!(total_of(CommitStep::Writing), 3);
    assert_eq!(total_of(CommitStep::Recording), 3);

    // A later commit of the session is backed up already: no backup step.
    let mut later = Vec::new();
    let level = Change::write("level.dat", Base::Is(digest(b"level-2")), b"level-3".to_vec());
    session.commit_with(&[level], "Second", &mut |step, _, _| later.push(step)).unwrap();
    assert!(!later.contains(&CommitStep::BackingUp));
}

#[test]
fn a_session_backs_up_before_its_first_change_and_after_each_commit() {
    let dir = TempDir::new("backup");
    let world = world(&dir.0);
    let store = BackupStore::new(dir.0.join("backups"));
    let mut session = Session::edit(&world, store.clone()).unwrap();

    let level = Change::write("level.dat", Base::Is(digest(b"level-1")), b"level-2".to_vec());
    session.commit(&[level], "Changed the level").unwrap();
    let region = std::fs::read(world.join("region/r.0.0.mca")).unwrap();
    let edit = Change::write("region/r.0.0.mca", Base::Is(digest(&region)), vec![9u8; 12_000]);
    let new_file = Change::write("data/raids.dat", Base::Absent, b"raids".to_vec());
    session.commit(&[edit, new_file], "Edited a region").unwrap();

    let snapshots = store.snapshots(&WorldFolders::single(&world)).unwrap();
    let labels: Vec<_> = snapshots.iter().map(|s| s.label.as_str()).collect();
    assert_eq!(labels, ["Before the first change", "Changed the level", "Edited a region"]);
    assert_eq!(snapshots[0].files.len(), 2, "the full backup holds every file");
    assert_eq!(snapshots[2].files.len(), 3);

    // Restoring the first snapshot undoes both commits, including the new file.
    session.restore(&snapshots[0]).unwrap();
    assert_eq!(std::fs::read(world.join("level.dat")).unwrap(), b"level-1");
    assert_eq!(std::fs::read(world.join("region/r.0.0.mca")).unwrap(), region);
    assert!(!world.join("data/raids.dat").exists());
    assert!(!world.join(".cubit").exists());

    // The store holds each content once: two level.dat, two regions, one raids file.
    let world_dir = std::fs::read_dir(store.root()).unwrap().next().unwrap().unwrap().path();
    let objects = walk_count(&world_dir.join("objects"));
    assert_eq!(objects, 5);
}

#[test]
fn a_restore_first_backs_up_the_world_as_it_was_by_name() {
    let dir = TempDir::new("restore-named");
    let world = world(&dir.0);
    let store = BackupStore::new(dir.0.join("backups"));
    let mut session = Session::edit(&world, store.clone()).unwrap();
    session
        .commit(
            &[Change::write("level.dat", Base::Is(digest(b"level-1")), b"level-2".to_vec())],
            "Changed the level",
        )
        .unwrap();
    drop(session);
    let first = store.snapshots(&WorldFolders::single(&world)).unwrap()[0].clone();

    // A new session, as the app opens one for a restore: the world as it is now is kept first.
    let mut session = Session::edit(&world, store.clone()).unwrap();
    session.restore(&first).unwrap();
    drop(session);
    let labels: Vec<_> =
        store.snapshots(&WorldFolders::single(&world)).unwrap().iter().map(|s| s.label.clone()).collect();
    assert_eq!(
        labels[labels.len() - 2..],
        ["Before restoring Before the first change", "Restored Before the first change"]
    );
    let before = &store.snapshots(&WorldFolders::single(&world)).unwrap()[labels.len() - 2];
    assert!(
        before.files.iter().any(|f| f.path == "level.dat" && f.digest == digest(b"level-2")),
        "it holds the world as it was"
    );
    assert_eq!(std::fs::read(world.join("level.dat")).unwrap(), b"level-1");

    // Restoring what is already there changes nothing and keeps no backup for it.
    let count = labels.len();
    assert!(Session::edit(&world, store.clone()).unwrap().restore(&first).unwrap().is_empty());
    assert_eq!(
        store.snapshots(&WorldFolders::single(&world)).unwrap().len(),
        count,
        "no backup for a restore that changes nothing"
    );
}

fn walk_count(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| !p.ends_with("tmp"))
        .map(|p| if p.is_dir() { walk_count(&p) } else { 1 })
        .sum()
}

#[test]
fn commits_refuse_stale_bases_and_bad_paths_without_writing() {
    let dir = TempDir::new("refuse");
    let world = world(&dir.0);
    let stale = Change::write("level.dat", Base::Is(digest(b"something else")), b"x".to_vec());
    assert!(matches!(journal::commit(&world, &[stale]), Err(SessionError::Changed { .. })));
    let exists = Change::write("level.dat", Base::Absent, b"x".to_vec());
    assert!(matches!(journal::commit(&world, &[exists]), Err(SessionError::Changed { .. })));
    for path in ["../outside.dat", "/etc/passwd", "session.lock", ".cubit/journal/x", "region\\r.0.0.mca", ""]
    {
        let change = Change::write(path, Base::Absent, b"x".to_vec());
        assert!(matches!(journal::commit(&world, &[change]), Err(SessionError::BadPath { .. })), "{path}");
    }
    let twice = vec![
        Change::write("data/a.dat", Base::Absent, b"1".to_vec()),
        Change::write("data/a.dat", Base::Absent, b"2".to_vec()),
    ];
    assert!(matches!(journal::commit(&world, &twice), Err(SessionError::BadPath { .. })));
    assert_eq!(std::fs::read(world.join("level.dat")).unwrap(), b"level-1");
    assert!(!world.join("data").exists() && !world.join(".cubit").exists());
}

#[test]
fn read_only_sessions_write_nothing() {
    let dir = TempDir::new("readonly");
    let world = world(&dir.0);
    let mut session = Session::read_only(&world).unwrap();
    assert!(session.is_read_only() && !session.interrupted());
    let change = Change::write("level.dat", Base::Is(digest(b"level-1")), b"x".to_vec());
    assert!(matches!(session.commit(&[change], "x"), Err(SessionError::ReadOnly)));
    assert!(!world.join("session.lock").exists(), "a read-only session takes no lock");

    // An interrupted commit is reported, not completed.
    std::fs::create_dir_all(world.join(".cubit/journal/c1")).unwrap();
    std::fs::write(world.join(".cubit/journal/c1/manifest"), "cubit-journal 1\n").unwrap();
    assert!(Session::read_only(&world).unwrap().interrupted());
    assert!(world.join(".cubit/journal/c1").exists());
    let edit = Session::edit(&world, BackupStore::new(dir.0.join("backups"))).unwrap();
    assert_eq!(edit.recovery().completed, 1);
    assert!(!world.join(".cubit").exists());
}

#[test]
fn later_snapshots_see_every_change_without_rereading_unchanged_files() {
    let dir = TempDir::new("incremental");
    let world = world(&dir.0);
    let store = BackupStore::new(dir.0.join("backups"));
    let first = store.snapshot(&WorldFolders::single(&world), "one").unwrap();
    let second = store.snapshot(&WorldFolders::single(&world), "two").unwrap();
    assert_eq!(first.files, second.files);

    // Same size, different contents, newer time: the snapshot must notice.
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(world.join("level.dat"), b"level-9").unwrap();
    std::fs::write(world.join("new.dat"), b"new").unwrap();
    let third = store.snapshot(&WorldFolders::single(&world), "three").unwrap();
    let level = third.files.iter().find(|f| f.path == "level.dat").unwrap();
    assert_eq!(level.digest, digest(b"level-9"));
    assert!(third.files.iter().any(|f| f.path == "new.dat"));
    let region = |s: &cubit_session::Snapshot| s.files.iter().find(|f| f.path == "region/r.0.0.mca").cloned();
    assert_eq!(region(&third), region(&first));
}

/// A server of the Bukkit family before 26.1: the main world and one world
/// per dimension beside it, each with its own level.dat and lock.
fn server(dir: &Path) -> WorldFolders {
    let root = dir.join("server");
    for (member, region) in
        [("world", "region"), ("world_nether", "DIM-1/region"), ("world_the_end", "DIM1/region")]
    {
        std::fs::create_dir_all(root.join(member).join(region)).unwrap();
        std::fs::write(root.join(member).join("level.dat"), format!("level of {member}")).unwrap();
        std::fs::write(root.join(member).join(region).join("r.0.0.mca"), vec![1u8; 5_000]).unwrap();
    }
    std::fs::write(root.join("server.properties"), b"level-name=world").unwrap();
    std::fs::create_dir_all(root.join("plugins")).unwrap();
    std::fs::write(root.join("plugins").join("Some.jar"), b"plugin").unwrap();
    WorldFolders::split(root, vec!["world".into(), "world_nether".into(), "world_the_end".into()])
}

#[test]
fn a_world_in_several_folders_is_locked_committed_and_backed_up_as_one() {
    let dir = TempDir::new("split");
    let folders = server(&dir.0);
    let root = folders.root().to_owned();
    let store = BackupStore::new(dir.0.join("backups"));
    let mut session = Session::edit_folders(&folders, store.clone()).unwrap();
    assert_eq!(session.world(), root.join("world"));

    // Every member is locked, as the server locks each of its worlds.
    for member in ["world", "world_nether", "world_the_end"] {
        let err = WorldLock::acquire(&root.join(member)).unwrap_err();
        assert!(matches!(err, SessionError::InUse { .. }), "{member} is locked: {err}");
    }

    // One commit across two folders.
    let nether = root.join("world_nether/DIM-1/region/r.0.0.mca");
    let changes = [
        Change::write("world/level.dat", Base::Is(digest(b"level of world")), b"changed".to_vec()),
        Change::write(
            "world_nether/DIM-1/region/r.0.0.mca",
            Base::Is(digest(&[1u8; 5_000])),
            vec![2u8; 6_000],
        ),
    ];
    session.commit(&changes, "Edited two dimensions").unwrap();
    assert_eq!(std::fs::read(&nether).unwrap(), vec![2u8; 6_000]);
    assert!(!root.join(".cubit").exists(), "the journal is gone after the commit");

    // A lock file is never a change, in any member.
    let lock = Change::write("world_nether/session.lock", Base::Absent, b"x".to_vec());
    assert!(matches!(session.commit(&[lock], "Lock").unwrap_err(), SessionError::BadPath { .. }));

    // The backup holds the three worlds and nothing else of the server.
    let snapshots = store.snapshots(&folders).unwrap();
    let first = &snapshots[0];
    assert_eq!(first.folders, ["world", "world_nether", "world_the_end"]);
    let paths: Vec<_> = first.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths.len(), 6, "{paths:?}");
    assert!(
        paths
            .iter()
            .all(|p| !p.starts_with("plugins") && *p != "server.properties" && !p.ends_with("session.lock"))
    );

    // Restoring it puts both folders back.
    session.restore(first).unwrap();
    assert_eq!(std::fs::read(&nether).unwrap(), vec![1u8; 5_000]);
    assert_eq!(std::fs::read(root.join("world/level.dat")).unwrap(), b"level of world");
    assert!(root.join("plugins/Some.jar").is_file(), "the server's own files are left alone");
}

#[test]
fn a_backup_of_the_main_folder_alone_restores_only_that_folder() {
    let dir = TempDir::new("legacy");
    let folders = server(&dir.0);
    let root = folders.root().to_owned();
    let store = BackupStore::new(dir.0.join("backups"));
    // As Cubit backed the main world up before it saw the other folders.
    let old = store.snapshot(&WorldFolders::single(root.join("world")), "Main folder only").unwrap();
    assert_eq!(old.folders, [""]);
    std::fs::write(root.join("world/level.dat"), b"later").unwrap();
    std::fs::write(root.join("world/new.dat"), b"new").unwrap();
    std::fs::write(root.join("world_nether/DIM-1/region/r.0.0.mca"), vec![3u8; 10]).unwrap();

    // The world, seen in all its folders now, lists that backup and restores it into its main folder.
    let listed = store.snapshots(&folders).unwrap();
    assert_eq!(listed.len(), 1);
    let mut session = Session::edit_folders(&folders, store.clone()).unwrap();
    session.restore(&listed[0]).unwrap();
    assert_eq!(std::fs::read(root.join("world/level.dat")).unwrap(), b"level of world");
    assert!(!root.join("world/new.dat").exists());
    assert_eq!(
        std::fs::read(root.join("world_nether/DIM-1/region/r.0.0.mca")).unwrap(),
        vec![3u8; 10],
        "the Nether stays as it is"
    );
    drop(session);

    // A backup of the three folders cannot be restored into a world in one folder.
    let split = store.snapshots(&folders).unwrap().into_iter().find(|s| s.folders.len() == 3).unwrap();
    let mut single = Session::edit(&root.join("world"), store).unwrap();
    assert!(matches!(single.restore(&split).unwrap_err(), SessionError::Corrupt { .. }));
}
