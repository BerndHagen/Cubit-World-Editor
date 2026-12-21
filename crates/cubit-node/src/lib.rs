//! Node-API bindings for the Cubit desktop app.
//!
//! Every function that touches the disk runs on a worker thread and returns a
//! promise, so the Electron main process never blocks. Names follow
//! JavaScript conventions on the JavaScript side.

pub mod convert;
pub mod editor;
pub mod viewer;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use napi::bindgen_prelude::*;
use napi_derive::napi;

/// A world as the library shows it.
#[napi(object)]
#[derive(Debug)]
pub struct WorldInfo {
    pub folder: String,
    /// `java` or `bedrock`.
    pub edition: String,
    /// The Java version whose blocks and game files a world is read and drawn
    /// as when not its own: a Bedrock world's, 1.13.2 for a Java world of
    /// before the flattening (1.12 and older), read as that upgrade leaves it.
    pub drawn_as: Option<String>,
    pub name: String,
    pub version: Option<String>,
    pub data_version: Option<i32>,
    /// For a world of before 1.13 that Cubit edits, which Minecraft it writes it for, such as `1.8`.
    pub era: Option<String>,
    /// `Survival`, `Creative`, `Adventure` or `Spectator`.
    pub game_mode: Option<String>,
    pub hardcore: bool,
    /// Milliseconds since the Unix epoch.
    pub last_played: Option<f64>,
    /// A string, because seeds exceed JavaScript's safe integer range.
    pub seed: Option<String>,
    /// The world spawn as block coordinates x, y, z.
    pub spawn: Option<Vec<i32>>,
    pub icon: Option<String>,
    pub size_bytes: f64,
    pub block_files: u32,
    pub entity_files: u32,
    pub poi_files: u32,
    pub chunks: u32,
    pub overworld_chunks: u32,
    pub nether_chunks: u32,
    pub end_chunks: u32,
    /// A server world's folders beside it that hold its Nether and End.
    pub dimension_folders: Vec<String>,
}

impl From<cubit_world::WorldSummary> for WorldInfo {
    #[allow(clippy::cast_precision_loss)] // Sizes and times stay far below 2^53.
    fn from(s: cubit_world::WorldSummary) -> Self {
        Self {
            folder: s.folder.display().to_string(),
            edition: "java".to_owned(),
            drawn_as: s
                .data_version
                .filter(|v| *v < cubit_chunk::FLATTENING)
                .map(|_| cubit_datafix::legacy::FLATTENED_VERSION.to_owned()),
            name: s.name,
            version: s.version,
            data_version: s.data_version,
            era: s.era,
            game_mode: s.game_mode.map(|m| m.label().to_owned()),
            hardcore: s.hardcore,
            last_played: s.last_played.map(|v| v as f64),
            seed: s.seed.map(|v| v.to_string()),
            spawn: s.spawn.map(|p| p.to_vec()),
            icon: s.icon.map(|p| p.display().to_string()),
            size_bytes: s.size_bytes as f64,
            block_files: s.regions.block_files,
            entity_files: s.regions.entity_files,
            poi_files: s.regions.poi_files,
            chunks: s.regions.chunks,
            overworld_chunks: s.regions.overworld_chunks,
            nether_chunks: s.regions.nether_chunks,
            end_chunks: s.regions.end_chunks,
            dimension_folders: s.dimension_folders.iter().map(|p| p.display().to_string()).collect(),
        }
    }
}

/// A Bedrock world's summary. Its blocks are read as Java [`cubit_registry::bedrock::JAVA_VERSION`]'s.
fn bedrock_info(folder: &std::path::Path) -> std::result::Result<WorldInfo, String> {
    let world = cubit_bedrock::World::open(folder).map_err(|e| e.to_string())?;
    let s = world.summary();
    let chunks = |d| u32::try_from(s.chunks.get(&d).copied().unwrap_or(0)).unwrap_or(u32::MAX);
    #[allow(clippy::cast_precision_loss)] // Sizes and times stay far below 2^53.
    Ok(WorldInfo {
        folder: folder.display().to_string(),
        edition: "bedrock".to_owned(),
        drawn_as: Some(cubit_registry::bedrock::JAVA_VERSION.to_owned()),
        name: s.name,
        // Such as 1.26.70: the release, without the build numbers after it.
        version: s.version.map(|v| v.split('.').take(3).collect::<Vec<_>>().join(".")),
        data_version: None,
        era: None,
        game_mode: s.game_mode.and_then(cubit_bedrock::game_mode_label).map(str::to_owned),
        hardcore: s.hardcore,
        last_played: s.last_played.map(|t| t as f64 * 1000.0),
        seed: s.seed.map(|v| v.to_string()),
        // Bedrock's y 32767 means "on the ground there": the ground the spawn's chunk stores, if it exists.
        spawn: world.spawn().map(|p| p.to_vec()),
        icon: s.icon.map(|p| p.display().to_string()),
        size_bytes: s.size_bytes as f64,
        block_files: 0,
        entity_files: 0,
        poi_files: 0,
        chunks: s.chunks.values().map(|&n| u32::try_from(n).unwrap_or(u32::MAX)).sum(),
        overworld_chunks: chunks(cubit_bedrock::Dimension::OVERWORLD),
        nether_chunks: chunks(cubit_bedrock::Dimension::NETHER),
        end_chunks: chunks(cubit_bedrock::Dimension::END),
        dimension_folders: Vec::new(),
    })
}

/// Whether the game has a world open, Java or Bedrock.
fn in_use(folder: &std::path::Path) -> std::result::Result<bool, String> {
    if cubit_bedrock::is_bedrock_world(folder) {
        cubit_bedrock::in_use(folder).map_err(|e| e.to_string())
    } else {
        cubit_session::WorldLock::is_held(folder).map_err(|e| e.to_string())
    }
}

/// One world found by a scan: its summary, or why it could not be read.
#[napi(object)]
#[derive(Debug)]
pub struct ScanEntry {
    pub folder: String,
    pub world: Option<WorldInfo>,
    pub error: Option<String>,
    /// True while the game, a server or another Cubit has the world open.
    pub in_use: bool,
    /// Edits staged in Cubit that the world does not have yet.
    pub staged: Option<StagedInfo>,
    /// What became of a save that had been interrupted, for the log.
    pub interrupted: Option<String>,
}

/// Edits staged for a world and not saved: what the library says about them.
#[napi(object)]
#[derive(Debug)]
pub struct StagedInfo {
    /// The operations in effect, oldest first.
    pub names: Vec<String>,
    /// When the stage last changed, in milliseconds since the Unix epoch.
    pub modified: Option<f64>,
}

/// What is staged for `world`, read without opening its stage.
fn staged_info(world: &std::path::Path) -> Option<StagedInfo> {
    let dir = cubit_world::stage::Stage::location_for(world).ok()?;
    let s = cubit_world::stage::staged_changes_in(&dir, world)?;
    let modified = s
        .modified
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64() * 1000.0);
    Some(StagedInfo { names: s.names, modified })
}

fn io_error(e: impl std::fmt::Display) -> Error {
    Error::new(Status::GenericFailure, e.to_string())
}

#[derive(Debug)]
pub struct ScanTask(PathBuf);

impl Task for ScanTask {
    type Output = Vec<ScanEntry>;
    type JsValue = Vec<ScanEntry>;

    fn compute(&mut self) -> Result<Self::Output> {
        let entries = cubit_world::scan_folder(&self.0).map_err(io_error)?;
        Ok(entries
            .into_iter()
            .map(|(path, result)| {
                let folder = path.display().to_string();
                let in_use = in_use(&path).unwrap_or(false);
                if cubit_bedrock::is_bedrock_world(&path) {
                    return match bedrock_info(&path) {
                        Ok(info) => {
                            ScanEntry { folder, world: Some(info), error: None, in_use, staged: None, interrupted: None }
                        }
                        Err(e) => ScanEntry { folder, world: None, error: Some(e), in_use, staged: None, interrupted: None },
                    };
                }
                // A save a power cut stopped is finished as soon as the world is seen again.
                let finished =
                    if in_use { Ok(None) } else { cubit_world::stage::finish_interrupted_save(&path) };
                let interrupted = match finished {
                    Ok(None) => None,
                    Ok(Some(r)) if r.superseded > 0 => Some(
                        "a save was interrupted and the world played since: the rest of that save was dropped".to_owned(),
                    ),
                    Ok(Some(_)) => Some("an interrupted save was finished".to_owned()),
                    Err(e) => Some(format!("an interrupted save could not be finished: {e}")),
                };
                let staged = staged_info(&path);
                match result {
                    Ok(summary) => {
                        ScanEntry { folder, world: Some(summary.into()), error: None, in_use, staged, interrupted }
                    }
                    Err(e) => ScanEntry { folder, world: None, error: Some(e.to_string()), in_use, staged, interrupted },
                }
            })
            .collect())
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// Lists the worlds directly inside `folder`, such as a `saves` folder.
#[napi]
pub fn scan_worlds(folder: String) -> AsyncTask<ScanTask> {
    AsyncTask::new(ScanTask(PathBuf::from(folder)))
}

#[derive(Debug)]
pub struct SummaryTask(PathBuf);

impl Task for SummaryTask {
    type Output = WorldInfo;
    type JsValue = WorldInfo;

    fn compute(&mut self) -> Result<Self::Output> {
        if cubit_bedrock::is_bedrock_world(&self.0) {
            return bedrock_info(&self.0).map_err(io_error);
        }
        cubit_world::read_summary(&self.0).map(Into::into).map_err(io_error)
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// Drops the edits staged for a world, which the world on disk never had.
#[derive(Debug)]
pub struct DiscardTask(PathBuf);

impl Task for DiscardTask {
    type Output = ();
    type JsValue = ();

    fn compute(&mut self) -> Result<Self::Output> {
        let dir = cubit_world::stage::Stage::location_for(&self.0).map_err(io_error)?;
        if !dir.join("stage.dat").is_file() {
            return Ok(());
        }
        cubit_world::stage::Stage::open(&dir, &self.0)
            .and_then(cubit_world::stage::Stage::close)
            .map_err(io_error)
    }

    fn resolve(&mut self, _env: Env, (): Self::Output) -> Result<Self::JsValue> {
        Ok(())
    }
}

/// Discards the edits staged for the world in `folder` without opening it
/// in an editor. The world itself is not touched.
#[napi]
pub fn discard_staged(folder: String) -> AsyncTask<DiscardTask> {
    AsyncTask::new(DiscardTask(PathBuf::from(folder)))
}

/// Reads one world's summary.
#[napi]
pub fn read_world(folder: String) -> AsyncTask<SummaryTask> {
    AsyncTask::new(SummaryTask(PathBuf::from(folder)))
}

/// A player the world has saved.
#[napi(object)]
#[derive(Debug)]
pub struct PlayerInfo {
    /// Such as `7c0b1e5a-2d3f-4a6b-8c9d-0e1f2a3b4c55`; none only for a host
    /// whose data carries no UUID.
    pub uuid: Option<String>,
    /// The player whose singleplayer world this is.
    pub host: bool,
    /// The name a Paper or Spigot server stored with the player.
    pub name: Option<String>,
    /// Where they last stood: x, y, z in blocks.
    pub position: Option<Vec<f64>>,
    /// Yaw and pitch in degrees as the game counts them: yaw 0 faces south
    /// and grows towards the west, pitch grows downwards.
    pub rotation: Option<Vec<f64>>,
    /// Such as `minecraft:the_nether`.
    pub dimension: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub last_seen: Option<f64>,
    /// The file the game loads them from, relative to the world: how World
    /// data names them.
    pub file: String,
}

/// The players of a world, most recently seen first.
#[napi(object)]
#[derive(Debug)]
pub struct PlayerList {
    pub players: Vec<PlayerInfo>,
    /// Player files, relative to the world, that could not be read.
    pub unreadable: Vec<String>,
}

#[derive(Debug)]
pub struct PlayersTask(PathBuf);

impl Task for PlayersTask {
    type Output = PlayerList;
    type JsValue = PlayerList;

    #[allow(clippy::cast_precision_loss)] // Times stay far below 2^53.
    fn compute(&mut self) -> Result<Self::Output> {
        let found = if cubit_bedrock::is_bedrock_world(&self.0) {
            cubit_world::bedrock_data::read_players(&self.0)
        } else {
            cubit_world::players::read_players(&self.0)
        }
        .map_err(io_error)?;
        Ok(PlayerList {
            players: found
                .players
                .into_iter()
                .map(|p| PlayerInfo {
                    uuid: p.uuid.map(cubit_world::players::format_uuid),
                    host: p.host,
                    name: p.name,
                    position: p.position.map(|v| v.to_vec()),
                    rotation: p.rotation.map(|r| r.iter().map(|&v| f64::from(v)).collect()),
                    dimension: p.dimension,
                    last_seen: p.last_seen.map(|v| v as f64),
                    file: p.file,
                })
                .collect(),
            unreadable: found.unreadable,
        })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// Reads the players a world has saved, read-only.
#[napi]
pub fn read_players(folder: String) -> AsyncTask<PlayersTask> {
    AsyncTask::new(PlayersTask(PathBuf::from(folder)))
}

/// Counts for one kind of file in a verify report.
#[napi(object)]
#[derive(Debug)]
pub struct VerifyTally {
    pub label: String,
    pub files: u32,
    pub items: u32,
    pub bytes: f64,
}

/// One warning or failure of a world check.
#[napi(object)]
#[derive(Debug)]
pub struct VerifyFinding {
    /// The file, relative to the world folder.
    pub file: String,
    /// World chunk coordinates, when the finding is about one chunk.
    pub chunk_x: Option<i32>,
    pub chunk_z: Option<i32>,
    pub message: String,
}

impl From<cubit_world::Finding> for VerifyFinding {
    fn from(f: cubit_world::Finding) -> Self {
        Self {
            file: f.file,
            chunk_x: f.chunk.map(|c| c.0),
            chunk_z: f.chunk.map(|c| c.1),
            message: f.message,
        }
    }
}

/// The result of a world check.
#[napi(object)]
#[derive(Debug)]
pub struct VerifyResult {
    /// `java`, or `bedrock`: then the tallies count records of the world's
    /// database by kind, with no files or bytes, and `decoded_chunks` counts
    /// sub-chunks.
    pub edition: String,
    pub duration_ms: f64,
    /// True when the check was stopped before every file was read.
    pub cancelled: bool,
    pub tallies: Vec<VerifyTally>,
    pub empty_regions: u32,
    /// Block and entity chunks the chunk model decoded exactly.
    pub decoded_chunks: u32,
    pub warnings: Vec<VerifyFinding>,
    pub failures: Vec<VerifyFinding>,
}

/// The Bedrock world check ([`cubit_bedrock::verify`]): its records by kind as tallies.
fn verify_bedrock(folder: &std::path::Path) -> Result<VerifyResult> {
    let started = std::time::Instant::now();
    let world = cubit_bedrock::World::open(folder).map_err(io_error)?;
    let report = cubit_bedrock::verify(&world);
    let finding =
        |message: String| VerifyFinding { file: "db".to_owned(), chunk_x: None, chunk_z: None, message };
    Ok(VerifyResult {
        edition: "bedrock".to_owned(),
        duration_ms: started.elapsed().as_secs_f64() * 1000.0,
        cancelled: false,
        tallies: report
            .checked
            .iter()
            .map(|(label, n)| VerifyTally {
                label: (*label).to_owned(),
                files: 0,
                items: to_u32(*n),
                bytes: 0.0,
            })
            .collect(),
        empty_regions: 0,
        decoded_chunks: to_u32(report.checked.get(cubit_bedrock::verify::SUB_CHUNKS).copied().unwrap_or(0)),
        warnings: Vec::new(),
        failures: report.failures.into_iter().map(finding).collect(),
    })
}

/// How far a check has come, in files.
#[napi(object)]
#[derive(Debug)]
pub struct VerifyProgress {
    pub done: u32,
    pub total: u32,
}

#[derive(Debug, Default)]
struct Shared {
    done: AtomicUsize,
    total: AtomicUsize,
    cancel: AtomicBool,
}

#[derive(Debug)]
pub struct VerifyTask {
    folder: PathBuf,
    shared: Arc<Shared>,
}

fn to_u32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl Task for VerifyTask {
    type Output = VerifyResult;
    type JsValue = VerifyResult;

    #[allow(clippy::cast_precision_loss)]
    fn compute(&mut self) -> Result<Self::Output> {
        if cubit_bedrock::is_bedrock_world(&self.folder) {
            return verify_bedrock(&self.folder);
        }
        let shared = Arc::clone(&self.shared);
        let report = cubit_world::verify_world(&self.folder, |p| {
            shared.total.store(p.total, Ordering::Relaxed);
            shared.done.store(p.done, Ordering::Relaxed);
            !shared.cancel.load(Ordering::Relaxed)
        })
        .map_err(io_error)?;
        Ok(VerifyResult {
            edition: "java".to_owned(),
            duration_ms: report.duration.as_secs_f64() * 1000.0,
            cancelled: report.stopped,
            tallies: report
                .tallies
                .iter()
                .map(|t| VerifyTally {
                    label: t.label.to_owned(),
                    files: to_u32(t.files),
                    items: to_u32(t.items),
                    bytes: t.bytes as f64,
                })
                .collect(),
            empty_regions: to_u32(report.empty_regions),
            decoded_chunks: to_u32(report.decoded_chunks),
            warnings: report.warnings.into_iter().map(Into::into).collect(),
            failures: report.failures.into_iter().map(Into::into).collect(),
        })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// A world check that runs in the background and reports progress.
///
/// ```js
/// const job = new VerifyJob(folder);
/// const done = job.run();          // Promise<VerifyResult>
/// job.progress();                  // { done, total }
/// job.cancel();                    // stops after the current file
/// ```
#[napi]
#[derive(Debug)]
pub struct VerifyJob {
    folder: PathBuf,
    shared: Arc<Shared>,
    started: AtomicBool,
}

#[napi]
impl VerifyJob {
    #[napi(constructor)]
    pub fn new(folder: String) -> Self {
        Self { folder: PathBuf::from(folder), shared: Arc::default(), started: AtomicBool::new(false) }
    }

    /// Starts the check. A job runs once.
    #[napi]
    pub fn run(&self) -> Result<AsyncTask<VerifyTask>> {
        if self.started.swap(true, Ordering::SeqCst) {
            return Err(Error::new(Status::InvalidArg, "this check has already been started"));
        }
        Ok(AsyncTask::new(VerifyTask { folder: self.folder.clone(), shared: Arc::clone(&self.shared) }))
    }

    /// Files checked so far and the total.
    #[napi]
    pub fn progress(&self) -> VerifyProgress {
        VerifyProgress {
            done: to_u32(self.shared.done.load(Ordering::Relaxed)),
            total: to_u32(self.shared.total.load(Ordering::Relaxed)),
        }
    }

    /// Asks the check to stop after the current file.
    #[napi]
    pub fn cancel(&self) {
        self.shared.cancel.store(true, Ordering::Relaxed);
    }
}

/// One backup of a world.
#[napi(object)]
#[derive(Debug)]
pub struct BackupInfo {
    pub id: String,
    /// Milliseconds since the Unix epoch.
    pub created: f64,
    pub label: String,
    /// The world's size in this backup, in bytes.
    pub size_bytes: f64,
    pub files: u32,
}

impl From<&cubit_session::Snapshot> for BackupInfo {
    #[allow(clippy::cast_precision_loss)] // Times and sizes stay far below 2^53.
    fn from(s: &cubit_session::Snapshot) -> Self {
        Self {
            id: s.id.clone(),
            created: s.created as f64,
            label: s.label.clone(),
            size_bytes: s.size() as f64,
            files: to_u32(s.files.len()),
        }
    }
}

pub(crate) fn store() -> cubit_session::BackupStore {
    cubit_session::BackupStore::new(cubit_session::BackupStore::default_location())
}

/// The folders a world's backups cover: a server world's Nether and End
/// folders too, a Bedrock world's one folder (its saves back it up).
pub(crate) fn backup_folders(world: &std::path::Path) -> Result<cubit_session::WorldFolders> {
    if cubit_bedrock::is_bedrock_world(world) {
        return Ok(cubit_session::WorldFolders::single(world));
    }
    Ok(cubit_world::Layout::of(world).map_err(io_error)?.folders().clone())
}

/// The world's folders: a server world's Nether and End folders too.
fn folders_of(world: &std::path::Path) -> Result<cubit_session::WorldFolders> {
    if cubit_bedrock::is_bedrock_world(world) {
        return Err(io_error(
            "Cubit does not back up or restore Bedrock worlds yet; it does not change them either",
        ));
    }
    Ok(cubit_world::Layout::of(world).map_err(io_error)?.folders().clone())
}

#[derive(Debug)]
pub struct BackupsTask {
    folder: PathBuf,
    /// Take a new backup first.
    back_up: bool,
}

impl Task for BackupsTask {
    type Output = Vec<BackupInfo>;
    type JsValue = Vec<BackupInfo>;

    fn compute(&mut self) -> Result<Self::Output> {
        let store = store();
        let folders = folders_of(&self.folder)?;
        if self.back_up {
            // Holding the locks keeps the game from opening the world halfway through.
            let _locks = folders
                .members()
                .iter()
                .map(|m| cubit_session::WorldLock::acquire(&folders.member_dir(m)))
                .collect::<cubit_session::Result<Vec<_>>>()
                .map_err(io_error)?;
            store.snapshot(&folders, "Backed up by hand").map_err(io_error)?;
        }
        let snapshots = store.snapshots(&folders).map_err(io_error)?;
        Ok(snapshots.iter().rev().map(BackupInfo::from).collect())
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// The world's backups, newest first.
#[napi]
pub fn list_backups(folder: String) -> AsyncTask<BackupsTask> {
    AsyncTask::new(BackupsTask { folder: PathBuf::from(folder), back_up: false })
}

/// Backs the world up now and returns its backups, newest first. Fails while
/// the game has the world open.
#[napi]
pub fn back_up(folder: String) -> AsyncTask<BackupsTask> {
    AsyncTask::new(BackupsTask { folder: PathBuf::from(folder), back_up: true })
}

/// What restoring a backup did.
#[napi(object)]
#[derive(Debug)]
pub struct RestoreResult {
    /// The world's backups after it, newest first: the state before the
    /// restore is among them, so the restore can be taken back.
    pub backups: Vec<BackupInfo>,
    /// Files written or removed to make the world as it was.
    pub changed: u32,
    /// True when edits staged in Cubit were dropped: they were made on the
    /// world as it was before.
    pub dropped_staged: bool,
}

#[derive(Debug)]
pub struct RestoreTask {
    folder: PathBuf,
    id: String,
}

impl Task for RestoreTask {
    type Output = RestoreResult;
    type JsValue = RestoreResult;

    fn compute(&mut self) -> Result<Self::Output> {
        let store = store();
        let folders = folders_of(&self.folder)?;
        let snapshot = store
            .snapshots(&folders)
            .map_err(io_error)?
            .into_iter()
            .find(|s| s.id == self.id)
            .ok_or_else(|| io_error("that backup is not one of this world's"))?;
        // A session holds the world's lock and keeps the state before as a backup.
        let mut session = cubit_session::Session::edit_folders(&folders, store).map_err(io_error)?;
        let written = session.restore(&snapshot).map_err(io_error)?;
        drop(session);
        let mut dropped_staged = false;
        if !written.is_empty() {
            let dir = cubit_world::stage::Stage::location_for(&self.folder).map_err(io_error)?;
            if cubit_world::stage::staged_changes_in(&dir, &self.folder).is_some() {
                cubit_world::stage::Stage::open(&dir, &self.folder)
                    .and_then(cubit_world::stage::Stage::close)
                    .map_err(io_error)?;
                dropped_staged = true;
            }
        }
        let snapshots = self::store().snapshots(&folders).map_err(io_error)?;
        Ok(RestoreResult {
            backups: snapshots.iter().rev().map(BackupInfo::from).collect(),
            changed: to_u32(written.len()),
            dropped_staged,
        })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// Puts the world back to one of its backups, as one commit. Fails while
/// the game has the world open. The world as it was before is backed up
/// first, and edits staged in Cubit for it are dropped.
#[napi]
pub fn restore_backup(folder: String, id: String) -> AsyncTask<RestoreTask> {
    AsyncTask::new(RestoreTask { folder: PathBuf::from(folder), id })
}

#[derive(Debug)]
pub struct InUseTask(PathBuf);

impl Task for InUseTask {
    type Output = bool;
    type JsValue = bool;

    fn compute(&mut self) -> Result<Self::Output> {
        in_use(&self.0).map_err(io_error)
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// True while the game, a server or another Cubit has the world open.
#[napi]
pub fn world_in_use(folder: String) -> AsyncTask<InUseTask> {
    AsyncTask::new(InUseTask(PathBuf::from(folder)))
}

// ----- World data: settings and game rules

/// A value of the world's data, as text with its kind, because seeds and
/// times can be larger than JavaScript's safe whole numbers.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct DataValue {
    /// `bool`, `int`, `float` or `text`.
    pub kind: String,
    /// `true` or `false`, a number, or the text.
    pub value: String,
}

impl From<&cubit_world::world_data::Value> for DataValue {
    fn from(v: &cubit_world::world_data::Value) -> Self {
        use cubit_world::world_data::Value;
        let (kind, value) = match v {
            Value::Bool(b) => ("bool", b.to_string()),
            Value::Int(n) => ("int", n.to_string()),
            Value::Float(f) => ("float", f.to_string()),
            Value::Text(t) => ("text", t.clone()),
        };
        Self { kind: kind.to_owned(), value }
    }
}

fn data_value(v: &DataValue) -> Result<cubit_world::world_data::Value> {
    use cubit_world::world_data::Value;
    let bad = || io_error(format!("{:?} is not a {}", v.value, v.kind));
    Ok(match v.kind.as_str() {
        "bool" => Value::Bool(match v.value.as_str() {
            "true" => true,
            "false" => false,
            _ => return Err(bad()),
        }),
        "int" => Value::Int(v.value.trim().parse().map_err(|_| bad())?),
        "float" => Value::Float(v.value.trim().parse().map_err(|_| bad())?),
        "text" => Value::Text(v.value.clone()),
        _ => return Err(bad()),
    })
}

/// One of the world's settings.
#[napi(object)]
#[derive(Debug)]
pub struct DataSetting {
    /// Such as `game_mode` or `day_time`.
    pub key: String,
    pub value: DataValue,
    /// The file it is kept in, relative to the world folder.
    pub file: String,
    /// False for what is shown only, such as the seed.
    pub editable: bool,
}

/// One game rule, with what the world's version says about it.
#[napi(object)]
#[derive(Debug)]
pub struct DataRule {
    /// As the world stores it, such as `keepInventory` or `minecraft:keep_inventory`.
    pub id: String,
    pub value: DataValue,
    /// False for a rule the world's file does not hold yet: it has its default.
    pub stored: bool,
    /// The group of the game's Edit Game Rules screen; empty before 1.16
    /// and for rules of data packs or mods.
    pub group: String,
    /// The game's name and description; empty for rules of data packs or mods.
    pub name: String,
    pub description: String,
    /// As the rule writes it; absent for rules the version does not know.
    pub default_value: Option<String>,
    /// False for a rule Cubit shows only: one Bedrock keeps nowhere in level.dat.
    pub editable: bool,
}

/// A group of game rules.
#[napi(object)]
#[derive(Debug)]
pub struct DataGroup {
    pub key: String,
    pub name: String,
}

/// What a world's data holds.
#[napi(object)]
#[derive(Debug)]
pub struct WorldDataInfo {
    pub data_version: i32,
    pub settings: Vec<DataSetting>,
    pub rules: Vec<DataRule>,
    pub rules_file: String,
    pub groups: Vec<DataGroup>,
    /// False where Cubit reads the world's data only.
    pub editable: bool,
}

#[derive(Debug)]
pub struct ReadDataTask(PathBuf);

impl Task for ReadDataTask {
    type Output = WorldDataInfo;
    type JsValue = WorldDataInfo;

    fn compute(&mut self) -> Result<Self::Output> {
        let bedrock = cubit_bedrock::is_bedrock_world(&self.0);
        let data = if bedrock {
            cubit_world::bedrock_data::read_world_data(&self.0)
        } else {
            cubit_world::world_data::read_world_data(&self.0)
        }
        .map_err(io_error)?;
        let editable: std::collections::HashMap<&str, bool> =
            cubit_world::world_data::setting_keys().collect();
        // Bedrock's rules have no groups.
        let groups: &[(&str, &str)] =
            if bedrock { &[] } else { &cubit_registry::game_rules(data.data_version).groups };
        Ok(WorldDataInfo {
            data_version: data.data_version,
            settings: data
                .settings
                .iter()
                .map(|s| DataSetting {
                    key: s.key.to_owned(),
                    value: DataValue::from(&s.value),
                    file: s.file.clone(),
                    editable: data.editable
                        && if bedrock {
                            cubit_world::bedrock_data::setting_editable(s.key)
                        } else {
                            editable.get(s.key).copied().unwrap_or(false)
                        },
                })
                .collect(),
            rules: data
                .rules
                .iter()
                .map(|r| DataRule {
                    id: r.id.clone(),
                    value: DataValue::from(&r.value),
                    stored: r.stored,
                    group: r.info.map_or("", |i| i.group).to_owned(),
                    name: r.info.map_or("", |i| i.name).to_owned(),
                    description: r.info.map_or("", |i| i.description).to_owned(),
                    default_value: r.info.map(|i| i.default.to_owned()),
                    editable: data.editable
                        && (!bedrock
                            || cubit_registry::bedrock::game_rules()
                                .iter()
                                .any(|b| b.info.id == r.id && b.key.is_some())),
                })
                .collect(),
            rules_file: data.rules_file,
            groups: groups
                .iter()
                .map(|(k, n)| DataGroup { key: (*k).to_owned(), name: (*n).to_owned() })
                .collect(),
            editable: data.editable,
        })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// Reads the world's settings and game rules.
#[napi]
pub fn read_world_data(folder: String) -> AsyncTask<ReadDataTask> {
    AsyncTask::new(ReadDataTask(PathBuf::from(folder)))
}

/// A change to the world's data: a setting by its key, a rule by its id,
/// a player's value by its key, or an item taken out of a player's slot.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct DataEditSpec {
    /// `setting`, `rule`, `player`, `remove_item`, `set_item`, `item_count`
    /// or `item_details`.
    pub target: String,
    /// The setting's key, the rule's id, the player's value, or for an
    /// item edit the slot.
    pub key: String,
    /// Unused by `remove_item`.
    pub value: DataValue,
    /// For `player` and `remove_item`: the player's file.
    pub file: Option<String>,
    /// For `remove_item`, `set_item` and `item_count`: `inventory` or
    /// `ender_chest`.
    pub container: Option<String>,
    /// For `set_item` and `item_count`: the stack's count. `set_item`'s
    /// item id is its value.
    pub count: Option<u32>,
    /// For `item_details`: what to change of the stack's extra data.
    pub details: Option<DetailsSpec>,
    /// For `respawn`: the player's new respawn point; absent clears it.
    pub respawn: Option<RespawnInfo>,
    /// For `raw_set`, `raw_add` and `raw_remove`: the tag's path from the
    /// file's root (for `raw_add`, the compound's or list's). The file is
    /// `file`; the value, in the game's notation, is `value.value`.
    pub path: Option<Vec<String>>,
    /// For `raw_add` into a compound: the new tag's name; absent appends to a list.
    pub raw_key: Option<String>,
}

/// A player's respawn point.
#[napi(object)]
#[derive(Debug, Clone)]
pub struct RespawnInfo {
    /// The block, x, y and z.
    pub pos: Vec<i32>,
    pub dimension: String,
    pub yaw: f64,
    /// From 1.21.9; 0 before.
    pub pitch: f64,
    /// Holds without a bed or charged anchor there, as `/spawnpoint` sets it.
    pub forced: bool,
}

impl From<&cubit_world::respawn::Respawn> for RespawnInfo {
    fn from(r: &cubit_world::respawn::Respawn) -> Self {
        Self {
            pos: r.pos.to_vec(),
            dimension: r.dimension.clone(),
            yaw: f64::from(r.yaw),
            pitch: f64::from(r.pitch),
            forced: r.forced,
        }
    }
}

impl TryFrom<&RespawnInfo> for cubit_world::respawn::Respawn {
    type Error = napi::Error;

    #[allow(clippy::cast_possible_truncation)] // Angles are kept as floats by the game.
    fn try_from(r: &RespawnInfo) -> Result<Self> {
        let [x, y, z] = r.pos.as_slice() else { return Err(io_error("a respawn point has x, y and z")) };
        Ok(Self {
            pos: [*x, *y, *z],
            dimension: r.dimension.clone(),
            yaw: r.yaw as f32,
            pitch: r.pitch as f32,
            forced: r.forced,
        })
    }
}

/// A line of text with one style, as a custom name or a lore line.
#[napi(object)]
#[derive(Debug, Clone)]
pub struct TextLineSpec {
    pub text: String,
    /// A colour name or `#rrggbb`; none for the game's own.
    pub color: Option<String>,
    pub bold: bool,
    pub italic: bool,
}

impl From<TextLineSpec> for cubit_world::item_data::TextLine {
    fn from(t: TextLineSpec) -> Self {
        Self { text: t.text, color: t.color, bold: t.bold, italic: t.italic }
    }
}

impl From<&cubit_world::item_data::TextLine> for TextLineSpec {
    fn from(t: &cubit_world::item_data::TextLine) -> Self {
        Self { text: t.text.clone(), color: t.color.clone(), bold: t.bold, italic: t.italic }
    }
}

/// An enchantment and its level.
#[napi(object)]
#[derive(Debug, Clone)]
pub struct EnchantmentLevel {
    pub id: String,
    pub level: i32,
}

/// What to change of a stack's extra data; what is absent stays as it is.
#[napi(object)]
#[derive(Debug, Clone)]
pub struct DetailsSpec {
    /// The new custom name.
    pub name: Option<TextLineSpec>,
    /// True takes the custom name away.
    pub remove_name: Option<bool>,
    /// The whole lore, line by line; empty takes it away.
    pub lore: Option<Vec<TextLineSpec>>,
    /// The whole list of enchantments (an enchanted book's to give).
    pub enchantments: Option<Vec<EnchantmentLevel>>,
    pub damage: Option<u32>,
    pub unbreakable: Option<bool>,
}

/// What to change of a stack's extra data, as the core takes it.
pub(crate) fn details_edit(d: &DetailsSpec) -> Result<cubit_world::item_data::DetailsEdit> {
    let name = match (&d.name, d.remove_name) {
        (Some(_), Some(true)) => return Err(io_error("a name is either set or taken away")),
        (Some(n), _) => Some(Some(n.clone().into())),
        (None, Some(true)) => Some(None),
        (None, _) => None,
    };
    let enchantments = d
        .enchantments
        .as_ref()
        .map(|list| {
            list.iter()
                .map(|x| {
                    u8::try_from(x.level)
                        .map(|l| (x.id.clone(), l))
                        .map_err(|_| io_error(format!("{} takes a level from 1 to 255", x.id)))
                })
                .collect::<Result<Vec<_>>>()
        })
        .transpose()?;
    Ok(cubit_world::item_data::DetailsEdit {
        name,
        lore: d.lore.as_ref().map(|l| l.iter().cloned().map(Into::into).collect()),
        enchantments,
        damage: d.damage,
        unbreakable: d.unbreakable,
    })
}

/// What saving the world's data did.
#[napi(object)]
#[derive(Debug)]
pub struct DataSaved {
    pub edits: u32,
    pub files: u32,
}

#[derive(Debug)]
pub struct SaveDataTask {
    folder: PathBuf,
    edits: Vec<cubit_world::world_data::DataEdit>,
}

impl Task for SaveDataTask {
    type Output = DataSaved;
    type JsValue = DataSaved;

    fn compute(&mut self) -> Result<Self::Output> {
        if cubit_bedrock::is_bedrock_world(&self.folder) {
            // Refuses while the game has the world open; backs it up before writing.
            let saved =
                cubit_world::bedrock_data::save(&self.folder, &self.edits, &store()).map_err(io_error)?;
            return Ok(DataSaved {
                edits: to_u32(self.edits.len()),
                files: to_u32(usize::from(saved.level) + saved.players),
            });
        }
        let changes =
            cubit_world::world_data::world_data_changes(&self.folder, &self.edits).map_err(io_error)?;
        // Refuses while the game has the world open; backs it up before the first change.
        let mut session =
            cubit_session::Session::edit_folders(&folders_of(&self.folder)?, store()).map_err(io_error)?;
        let n = self.edits.len();
        session
            .commit(
                &changes,
                &format!("Changed {n} world data value{} in Cubit", if n == 1 { "" } else { "s" }),
            )
            .map_err(io_error)?;
        Ok(DataSaved { edits: to_u32(n), files: to_u32(changes.len()) })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// Writes changes to the world's settings and game rules, as one commit,
/// backed up first. Fails while the game has the world open.
#[napi]
pub fn save_world_data(folder: String, edits: Vec<DataEditSpec>) -> Result<AsyncTask<SaveDataTask>> {
    use cubit_world::world_data::DataEdit;
    let edits = edits
        .iter()
        .map(|e| {
            let value = data_value(&e.value)?;
            let file = || e.file.clone().ok_or_else(|| io_error("a player's edit names their file"));
            let container = || {
                e.container
                    .as_deref()
                    .and_then(cubit_world::player_data::Container::parse)
                    .ok_or_else(|| io_error("an item is in the inventory or the ender chest"))
            };
            let count = || {
                e.count
                    .and_then(|c| u8::try_from(c).ok())
                    .ok_or_else(|| io_error("an item edit names a count up to 99"))
            };
            Ok(match e.target.as_str() {
                "setting" => DataEdit::Setting { key: e.key.clone(), value },
                "rule" => DataEdit::Rule { id: e.key.clone(), value },
                "player" => DataEdit::PlayerValue { file: file()?, key: e.key.clone(), value },
                "remove_item" => {
                    DataEdit::PlayerRemoveItem { file: file()?, container: container()?, slot: e.key.clone() }
                }
                "set_item" => DataEdit::PlayerSetItem {
                    file: file()?,
                    container: container()?,
                    slot: e.key.clone(),
                    id: e.value.value.clone(),
                    count: count()?,
                },
                "item_count" => DataEdit::PlayerItemCount {
                    file: file()?,
                    container: container()?,
                    slot: e.key.clone(),
                    count: count()?,
                },
                "raw_set" | "raw_add" | "raw_remove" => {
                    use cubit_world::raw_data::RawEdit;
                    let file = e.file.clone().ok_or_else(|| io_error("a raw change names its file"))?;
                    let path = e.path.clone().ok_or_else(|| io_error("a raw change names its tag"))?;
                    let parsed = || {
                        cubit_nbt::snbt::parse(&e.value.value)
                            .map_err(|why| io_error(format!("{}: {why}", e.value.value)))
                    };
                    DataEdit::Raw(match e.target.as_str() {
                        "raw_set" => RawEdit::Set { file, path, value: parsed()? },
                        "raw_add" => RawEdit::Add { file, path, key: e.raw_key.clone(), value: parsed()? },
                        _ => RawEdit::Remove { file, path },
                    })
                }
                "respawn" => DataEdit::PlayerRespawn {
                    file: file()?,
                    respawn: e.respawn.as_ref().map(TryInto::try_into).transpose()?,
                },
                "item_details" => {
                    let d = e
                        .details
                        .as_ref()
                        .ok_or_else(|| io_error("an item details edit says what changes"))?;
                    DataEdit::PlayerItemDetails {
                        file: file()?,
                        container: container()?,
                        slot: e.key.clone(),
                        details: details_edit(d)?,
                    }
                }
                other => return Err(io_error(format!("{other} is not a kind of world data edit"))),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    if edits.is_empty() {
        return Err(io_error("there is nothing to save"));
    }
    Ok(AsyncTask::new(SaveDataTask { folder: PathBuf::from(folder), edits }))
}

// ----- World data: one player

/// A player's value, such as `health`.
#[napi(object)]
#[derive(Debug)]
pub struct PlayerValueInfo {
    pub key: String,
    pub value: DataValue,
    pub editable: bool,
}

/// An item stack in a player's slot.
#[napi(object)]
#[derive(Debug)]
pub struct ItemStackInfo {
    /// `inventory` or `ender_chest`.
    pub container: String,
    /// `0` to `35` (`26` in the ender chest), or `head`, `chest`, `legs`,
    /// `feet`, `offhand`.
    pub slot: String,
    pub id: String,
    pub count: f64,
    /// The keys of its extra data: components since 1.20.5, its tag before.
    pub extra: Vec<String>,
    pub details: ItemDetailsInfo,
}

/// What Cubit shows and changes of a stack's extra data.
#[napi(object)]
#[derive(Debug)]
pub struct ItemDetailsInfo {
    pub name: Option<TextLineSpec>,
    /// The name holds more than one style or text that is not plain: `name`
    /// is its plain text.
    pub name_rich: bool,
    pub lore: Vec<TextLineSpec>,
    pub lore_rich: bool,
    pub enchantments: Vec<EnchantmentLevel>,
    pub damage: Option<i32>,
    /// The stack's own most damage (since 1.20.5), in place of the item's.
    pub max_damage: Option<i32>,
    pub unbreakable: bool,
    /// Everything else it holds, kept as it is.
    pub other: Vec<String>,
}

impl From<&cubit_world::item_data::ItemDetails> for ItemDetailsInfo {
    fn from(d: &cubit_world::item_data::ItemDetails) -> Self {
        Self {
            name: d.name.as_ref().map(Into::into),
            name_rich: d.name_rich,
            lore: d.lore.iter().map(Into::into).collect(),
            lore_rich: d.lore_rich,
            enchantments: d
                .enchantments
                .iter()
                .map(|(id, level)| EnchantmentLevel { id: id.clone(), level: *level })
                .collect(),
            damage: d.damage,
            max_damage: d.max_damage,
            unbreakable: d.unbreakable,
            other: d.other.clone(),
        }
    }
}

/// One player's values and items.
#[napi(object)]
#[derive(Debug)]
pub struct PlayerDataInfo {
    pub file: String,
    pub values: Vec<PlayerValueInfo>,
    pub items: Vec<ItemStackInfo>,
    /// True when armour and the off hand are kept in `equipment` (1.21.5 on).
    pub equipment_compound: bool,
    /// None: they come back at the world spawn.
    pub respawn: Option<RespawnInfo>,
    /// False where Cubit reads the player only.
    pub editable: bool,
}

#[derive(Debug)]
pub struct ReadPlayerTask {
    folder: PathBuf,
    file: String,
}

impl Task for ReadPlayerTask {
    type Output = PlayerDataInfo;
    type JsValue = PlayerDataInfo;

    #[allow(clippy::cast_precision_loss)] // Item counts are at most 99.
    fn compute(&mut self) -> Result<Self::Output> {
        let p = if cubit_bedrock::is_bedrock_world(&self.folder) {
            cubit_world::bedrock_data::read_player(&self.folder, &self.file)
        } else {
            cubit_world::player_data::read_player(&self.folder, &self.file)
        }
        .map_err(io_error)?;
        Ok(PlayerDataInfo {
            file: p.file,
            values: p
                .values
                .iter()
                .map(|v| PlayerValueInfo {
                    key: v.key.to_owned(),
                    value: DataValue::from(&v.value),
                    editable: v.editable,
                })
                .collect(),
            items: p
                .items
                .into_iter()
                .map(|i| ItemStackInfo {
                    container: i.container.name().to_owned(),
                    slot: i.slot,
                    id: i.id,
                    count: i.count as f64,
                    details: ItemDetailsInfo::from(&i.details),
                    extra: i.extra,
                })
                .collect(),
            equipment_compound: p.equipment_compound,
            respawn: p.respawn.as_ref().map(RespawnInfo::from),
            editable: p.editable,
        })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

// ----- World data: raw data

/// A data file of the world.
#[napi(object)]
#[derive(Debug)]
pub struct RawFileInfo {
    pub file: String,
    pub bytes: f64,
}

/// The world's data files: level.dat, the player files, the saved data.
#[napi]
pub fn raw_files(folder: String) -> Result<Vec<RawFileInfo>> {
    #[allow(clippy::cast_precision_loss)] // File sizes are far below 2^53.
    Ok(cubit_world::raw_data::raw_files(&PathBuf::from(folder))
        .map_err(io_error)?
        .into_iter()
        .map(|f| RawFileInfo { file: f.file, bytes: f.bytes as f64 })
        .collect())
}

/// One tag of a data file, with those in it.
#[napi(object)]
#[derive(Debug)]
pub struct RawNodeInfo {
    pub name: String,
    /// As Cubit names kinds: Byte, Int, Text, Compound, Int array...
    pub kind: String,
    /// In the game's notation; absent for compounds, lists and long arrays.
    pub value: Option<String>,
    pub len: u32,
    pub children: Vec<RawNodeInfo>,
    /// What Cubit's pages call it, as `setting:difficulty`, `rule:<id>`, `player:health`, `items`, `respawn`.
    pub known: Option<String>,
}

pub(crate) fn raw_node_info(n: cubit_world::raw_data::RawNode) -> RawNodeInfo {
    RawNodeInfo {
        name: n.name,
        kind: cubit_nbt::snbt::kind_name(n.kind).to_owned(),
        value: n.value,
        len: to_u32(n.len),
        known: n.known.map(|k| k.code()),
        children: n.children.into_iter().map(raw_node_info).collect(),
    }
}

#[derive(Debug)]
pub struct ReadRawTask {
    folder: PathBuf,
    file: String,
}

impl Task for ReadRawTask {
    type Output = cubit_world::raw_data::RawNode;
    type JsValue = RawNodeInfo;

    fn compute(&mut self) -> Result<Self::Output> {
        cubit_world::raw_data::read_raw(&self.folder, &self.file).map_err(io_error)
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(raw_node_info(output))
    }
}

/// Reads every tag of one of the world's data files.
#[napi]
pub fn read_raw(folder: String, file: String) -> AsyncTask<ReadRawTask> {
    AsyncTask::new(ReadRawTask { folder: PathBuf::from(folder), file })
}

/// A value read from the game's notation: its kind and how the game writes
/// it, or why it is not one.
#[napi(object)]
#[derive(Debug)]
pub struct SnbtValue {
    pub kind: Option<String>,
    pub text: Option<String>,
    pub error: Option<String>,
}

/// Reads a value in the game's notation, such as `5b` or `{a: 1}`.
#[napi]
pub fn parse_snbt(text: String) -> SnbtValue {
    match cubit_nbt::snbt::parse(&text) {
        Ok(tag) => SnbtValue {
            kind: Some(cubit_nbt::snbt::kind_name(tag.kind()).to_owned()),
            text: Some(cubit_nbt::snbt::to_snbt(&tag)),
            error: None,
        },
        Err(why) => SnbtValue { kind: None, text: None, error: Some(why) },
    }
}

/// Reads one player: `file` as the world's player list names them.
#[napi]
pub fn read_player_data(folder: String, file: String) -> AsyncTask<ReadPlayerTask> {
    AsyncTask::new(ReadPlayerTask { folder: PathBuf::from(folder), file })
}

/// An item of a game version, for a picker.
#[napi(object)]
#[derive(Debug)]
pub struct ItemTableEntry {
    /// Such as `minecraft:ender_pearl`.
    pub id: String,
    /// The most a stack of it holds.
    pub max_stack: u32,
    /// How much damage it takes before it breaks; 0 when it does not wear.
    pub max_damage: u32,
    /// As the game names it in English.
    pub name: String,
}

/// The items of a world at `data_version`, with their stack sizes and
/// names, from the game's code or data report.
#[napi]
pub fn item_table(data_version: i32) -> Vec<ItemTableEntry> {
    cubit_registry::items_of_world(data_version)
        .into_iter()
        .map(|i| ItemTableEntry {
            id: i.id.to_owned(),
            max_stack: u32::from(i.max_stack),
            max_damage: u32::from(i.max_damage),
            name: i.name.to_owned(),
        })
        .collect()
}

/// The items a Minecraft of before 1.13 has, such as `1.7`, by their names since.
#[napi]
pub fn old_item_table(era: String) -> napi::Result<Vec<ItemTableEntry>> {
    let era = era_named(&era)?;
    Ok(item_table(cubit_datafix::legacy::FLATTENED).into_iter().filter(|i| era.has_item(&i.id)).collect())
}

/// The enchantments a Minecraft of before 1.13 has, on the items it has.
#[napi]
pub fn old_enchantment_table(era: String) -> napi::Result<Vec<EnchantmentTableEntry>> {
    let era = era_named(&era)?;
    let mut table = enchantment_table(cubit_datafix::legacy::FLATTENED);
    table.retain(|e| era.has_enchantment(&e.id));
    let has: Vec<String> = table.iter().map(|e| e.id.clone()).collect();
    for e in &mut table {
        e.items.retain(|i| era.has_item(i));
        e.exclusive.retain(|x| has.contains(x));
    }
    Ok(table)
}

fn era_named(era: &str) -> napi::Result<cubit_datafix::numeric::Era> {
    cubit_datafix::numeric::Era::named(era)
        .ok_or_else(|| napi::Error::from_reason(format!("{era} is no Minecraft from 1.2 to 1.12")))
}

/// The items Cubit can put in a Bedrock player's slots, as the page names
/// them: by the Java item each is (its name Java's), one Java has not by
/// its Bedrock id and English name; stack sizes and wear the game's.
#[napi]
pub fn bedrock_item_table() -> Vec<ItemTableEntry> {
    use cubit_registry::bedrock as table;
    table::items()
        .iter()
        .map(|i| ItemTableEntry {
            id: i.shown_id().to_owned(),
            max_stack: u32::from(i.max_stack),
            max_damage: u32::from(i.max_damage),
            name: i
                .java
                .and_then(|j| cubit_registry::item(table::JAVA_DATA_VERSION, j))
                .map(|j| j.name)
                .or(i.name)
                .unwrap_or(i.id)
                .to_owned(),
        })
        .collect()
}

/// An entity type a spawner can make, for a picker.
#[napi(object)]
#[derive(Debug)]
pub struct MobTableEntry {
    /// Such as `minecraft:zombie`: Java's id, or Bedrock's where Java has none.
    pub id: String,
    /// As the game names it in English.
    pub name: String,
    /// A living one (a mob), listed first.
    pub living: bool,
}

/// The entity types `/summon`, and so a spawner, makes in a world at
/// `data_version`, from the game's code.
#[napi]
pub fn mob_table(data_version: i32) -> Vec<MobTableEntry> {
    cubit_registry::entities_of_world(data_version)
        .into_iter()
        .filter(|e| e.summoned)
        .map(|e| MobTableEntry { id: e.id.to_owned(), name: e.name.to_owned(), living: e.living })
        .collect()
}

/// The entity types Bedrock's game makes, by the Java type each is (its
/// name Java's), one Java has not by its Bedrock identifier.
#[napi]
pub fn bedrock_mob_table() -> Vec<MobTableEntry> {
    use cubit_registry::bedrock as table;
    let java = table::JAVA_DATA_VERSION;
    let mut out: Vec<MobTableEntry> = Vec::new();
    for t in table::entity_types().iter().filter(|t| t.bedrock.is_some() && t.record.is_some()) {
        let id = t.java.or(t.bedrock).unwrap_or_default();
        if out.iter().any(|e| e.id == id) {
            continue;
        }
        let known = t.java.and_then(|j| cubit_registry::entity(java, j));
        out.push(MobTableEntry {
            id: id.to_owned(),
            name: known
                .map_or_else(|| id.trim_start_matches("minecraft:").replace('_', " "), |k| k.name.to_owned()),
            living: known.is_none_or(|k| k.living),
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// Bedrock's enchantments as the page names them: by Java's names, each
/// with the items the game puts it on and those it clashes with there.
#[napi]
pub fn bedrock_enchantment_table() -> Vec<EnchantmentTableEntry> {
    use cubit_registry::bedrock as table;
    table::enchantments()
        .iter()
        .map(|e| {
            let id = table::java_enchantment(e);
            EnchantmentTableEntry {
                name: cubit_registry::enchantment(table::JAVA_DATA_VERSION, &id)
                    .map_or_else(|| e.name.replace('_', " "), |j| j.name.to_owned()),
                max_level: u32::from(e.max_level),
                items: table::items()
                    .iter()
                    .filter(|i| i.enchantments.contains(&e.name))
                    .map(|i| i.shown_id().to_owned())
                    .collect(),
                exclusive: table::enchantments()
                    .iter()
                    .filter(|o| table::enchantments_clash(e.name, o.name))
                    .map(table::java_enchantment)
                    .collect(),
                id,
            }
        })
        .collect()
}

/// An enchantment of a game version, for choosing one.
#[napi(object)]
#[derive(Debug)]
pub struct EnchantmentTableEntry {
    /// Such as `minecraft:sharpness`.
    pub id: String,
    /// The highest level the game gives.
    pub max_level: u32,
    /// As the game names it in English.
    pub name: String,
    /// The items it goes on, as the anvil and `/enchant` decide.
    pub items: Vec<String>,
    /// The enchantments it cannot be combined with.
    pub exclusive: Vec<String>,
}

/// The enchantments of a world at `data_version`, from the game's code or
/// data.
#[napi]
pub fn enchantment_table(data_version: i32) -> Vec<EnchantmentTableEntry> {
    cubit_registry::enchantments_of_world(data_version)
        .into_iter()
        .map(|e| EnchantmentTableEntry {
            id: e.id.to_owned(),
            max_level: u32::from(e.max_level),
            name: e.name.to_owned(),
            items: e.items.iter().map(|&i| i.to_owned()).collect(),
            exclusive: e.exclusive.iter().map(|&i| i.to_owned()).collect(),
        })
        .collect()
}

/// How many of `chunks` (x, z pairs) the game's server has not yet saved
/// whole in `world`, a world Cubit made for it ([`cubit_world::game_world`]).
#[derive(Debug)]
pub struct GameChunksWaitingTask {
    world: PathBuf,
    dimension: String,
    chunks: Vec<i32>,
}

impl Task for GameChunksWaitingTask {
    type Output = u32;
    type JsValue = u32;

    fn compute(&mut self) -> Result<Self::Output> {
        let version =
            cubit_world::data_version(&self.world).map_err(|e| Error::from_reason(e.to_string()))?;
        let dimension = cubit_world::Dimension::from_name(&self.dimension)
            .ok_or_else(|| Error::from_reason(format!("{} is not a dimension", self.dimension)))?;
        let pairs: Vec<(i32, i32)> = self.chunks.as_chunks::<2>().0.iter().map(|&[x, z]| (x, z)).collect();
        let waiting = cubit_world::game_world::chunks_waiting(&self.world, version, dimension, &pairs);
        Ok(u32::try_from(waiting.len()).unwrap_or(u32::MAX))
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

#[napi]
pub fn game_chunks_waiting(
    world: String,
    dimension: String,
    chunks: Vec<i32>,
) -> AsyncTask<GameChunksWaitingTask> {
    AsyncTask::new(GameChunksWaitingTask { world: PathBuf::from(world), dimension, chunks })
}
