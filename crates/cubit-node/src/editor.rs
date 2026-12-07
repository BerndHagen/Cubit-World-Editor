//! Staged editing for the app: a world's [`Stage`] behind Node-API. Every
//! call runs on a worker thread; one stage lock keeps them in order. The
//! step running can be followed and, for an operation or a preview,
//! stopped: see [`Editor::progress`] and [`Editor::cancel`].

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use cubit_chunk::BlockState;
use cubit_session::{BackupStore, Session};
use cubit_world::Dimension;
use cubit_world::stage::{Mask, Operation, Pattern, Progress, Selection, Stage, Summary};
use napi::bindgen_prelude::*;
use napi_derive::napi;

fn error(e: impl std::fmt::Display) -> Error {
    Error::new(Status::GenericFailure, e.to_string())
}

fn to_f64(n: u64) -> f64 {
    // Counts stay far below 2^53.
    #[allow(clippy::cast_precision_loss)]
    let v = n as f64;
    v
}

/// A block of a pattern and its weight.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct PatternEntry {
    /// Such as `stone_bricks` or `oak_stairs[facing=east]`.
    pub block: String,
    pub weight: u32,
}

/// A fill: the blocks of a box set to a pattern, only where the mask matches
/// when there is one.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct EditOperation {
    /// Shown in the history.
    pub name: String,
    /// `overworld`, `nether` or `end`.
    pub dimension: String,
    /// One corner of the box, x, y, z; both corners are included.
    pub from: Vec<i32>,
    pub to: Vec<i32>,
    pub pattern: Vec<PatternEntry>,
    /// Blocks to change, such as `stone` or `oak_log[axis=y]`; every block without.
    pub mask: Option<Vec<String>>,
}

/// What an operation changed, or would change.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct EditSummary {
    pub name: String,
    pub blocks: f64,
    pub chunks: f64,
    /// Chunks of the box the game has not generated; left alone.
    pub ungenerated: f64,
    pub millis: f64,
}

/// A chunk an edit changed.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct ChangedChunk {
    pub dimension: String,
    pub x: i32,
    pub z: i32,
}

/// The result of applying, undoing or redoing: what it did, and the chunks
/// that changed, which a view must draw again. `summary` is absent when
/// there was nothing to undo or redo, and when the step was cancelled.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct EditResult {
    pub summary: Option<EditSummary>,
    pub changed: Vec<ChangedChunk>,
    /// Stopped by [`Editor::cancel`] before it finished; it changed nothing.
    pub cancelled: bool,
}

/// How far the running step has come, in chunks.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct EditProgress {
    pub done: f64,
    /// 0 until the step knows how many chunks it has.
    pub total: f64,
}

/// One operation of the history.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct HistoryEntry {
    pub name: String,
    pub blocks: f64,
    pub chunks: f64,
    pub millis: f64,
    /// False for an operation undone and waiting to be redone.
    pub applied: bool,
}

/// What saving wrote.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct SaveResult {
    pub operations: u32,
    pub files: u32,
}

impl From<&Summary> for EditSummary {
    fn from(s: &Summary) -> Self {
        Self {
            name: s.name.clone(),
            blocks: to_f64(s.blocks),
            chunks: to_f64(s.chunks),
            ungenerated: to_f64(s.ungenerated),
            millis: to_f64(s.millis),
        }
    }
}

fn dimension(name: &str) -> Result<Dimension> {
    Dimension::from_name(name).ok_or_else(|| error(format!("{name:?} is not overworld, nether or end")))
}

fn corner(v: &[i32], which: &str) -> Result<[i32; 3]> {
    <[i32; 3]>::try_from(v).map_err(|_| error(format!("{which} needs x, y and z")))
}

fn parse_state(text: &str) -> Result<BlockState> {
    text.trim().parse::<BlockState>().map_err(|e| error(format!("{text}: {e}")))
}

fn operation(op: &EditOperation) -> Result<Operation> {
    let entries =
        op.pattern.iter().map(|e| Ok((parse_state(&e.block)?, e.weight))).collect::<Result<Vec<_>>>()?;
    let mask = match &op.mask {
        Some(states) => Some(Mask::new(states.iter().map(|s| parse_state(s)).collect::<Result<_>>()?)),
        None => None,
    };
    Ok(Operation {
        name: op.name.clone(),
        dimension: dimension(&op.dimension)?,
        selection: Selection::between(corner(&op.from, "from")?, corner(&op.to, "to")?),
        pattern: Pattern::weighted(entries).map_err(error)?,
        mask,
    })
}

fn changed(chunks: &[(Dimension, i32, i32)]) -> Vec<ChangedChunk> {
    chunks.iter().map(|&(d, x, z)| ChangedChunk { dimension: d.name().to_owned(), x, z }).collect()
}

/// The progress of the step running, if any.
type Running = Arc<Mutex<Option<Arc<Progress>>>>;

/// A world's stage, kept open while the world is edited.
#[napi]
#[derive(Debug)]
pub struct Editor {
    world: PathBuf,
    stage: Arc<Mutex<Stage>>,
    running: Running,
}

#[derive(Debug)]
pub struct OpenEditorTask(PathBuf);

impl Task for OpenEditorTask {
    type Output = Editor;
    type JsValue = Editor;

    fn compute(&mut self) -> Result<Self::Output> {
        let dir = Stage::location_for(&self.0).map_err(error)?;
        let stage = Stage::open(&dir, &self.0).map_err(error)?;
        Ok(Editor { world: self.0.clone(), stage: Arc::new(Mutex::new(stage)), running: Running::default() })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// Opens a world's stage for editing, with whatever an earlier session staged.
#[napi]
pub fn open_editor(world: String) -> AsyncTask<OpenEditorTask> {
    AsyncTask::new(OpenEditorTask(PathBuf::from(world)))
}

/// What an [`EditTask`] does.
#[derive(Debug)]
enum Step {
    Preview(Operation),
    Apply(Operation),
    Undo,
    Redo,
}

#[derive(Debug)]
pub struct EditTask {
    stage: Arc<Mutex<Stage>>,
    step: Option<Step>,
    running: Running,
}

/// Marks a step as the one running while it lives.
struct RunningGuard(Running);

impl RunningGuard {
    fn start(running: &Running) -> (Self, Arc<Progress>) {
        let progress = Arc::new(Progress::new());
        *running.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::clone(&progress));
        (Self(Arc::clone(running)), progress)
    }
}

impl Drop for RunningGuard {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }
}

impl Task for EditTask {
    type Output = EditResult;
    type JsValue = EditResult;

    fn compute(&mut self) -> Result<Self::Output> {
        let mut stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let step = self.step.take().ok_or_else(|| error("this edit ran already"))?;
        let (_guard, progress) = RunningGuard::start(&self.running);
        let none = || EditResult { summary: None, changed: Vec::new(), cancelled: false };
        let result = (|| -> cubit_world::Result<EditResult> {
            Ok(match step {
                Step::Preview(op) => EditResult {
                    summary: Some((&stage.preview_with(&op, &progress)?).into()),
                    changed: Vec::new(),
                    cancelled: false,
                },
                Step::Apply(op) => {
                    let before = stage.applied();
                    let summary = stage.apply_with(&op, &progress)?;
                    // An operation that changed nothing is not recorded.
                    let chunks = if stage.applied() > before {
                        changed(&stage.history()[stage.applied() - 1].chunks)
                    } else {
                        Vec::new()
                    };
                    EditResult { summary: Some((&summary).into()), changed: chunks, cancelled: false }
                }
                Step::Undo => match stage.undo_with(&progress)? {
                    Some(s) => EditResult {
                        summary: Some((&s).into()),
                        changed: changed(&stage.history()[stage.applied()].chunks),
                        cancelled: false,
                    },
                    None => none(),
                },
                Step::Redo => match stage.redo_with(&progress)? {
                    Some(s) => EditResult {
                        summary: Some((&s).into()),
                        changed: changed(&stage.history()[stage.applied() - 1].chunks),
                        cancelled: false,
                    },
                    None => none(),
                },
            })
        })();
        match result {
            Ok(r) => Ok(r),
            Err(cubit_world::Error::Cancelled) => Ok(EditResult { cancelled: true, ..none() }),
            Err(e) => Err(error(e)),
        }
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

#[derive(Debug)]
pub struct SaveTask {
    world: PathBuf,
    stage: Arc<Mutex<Stage>>,
    /// Save when true; discard when false.
    save: bool,
}

impl Task for SaveTask {
    type Output = SaveResult;
    type JsValue = SaveResult;

    fn compute(&mut self) -> Result<Self::Output> {
        let mut stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let operations = u32::try_from(stage.applied()).unwrap_or(u32::MAX);
        let mut files = 0;
        if self.save && stage.has_changes() {
            let changes = stage.changes().map_err(error)?;
            // Refuses while the game has the world open, and backs it up first.
            let store = BackupStore::new(BackupStore::default_location());
            let mut session = Session::edit(&self.world, store).map_err(error)?;
            session.commit(&changes, &format!("Saved {operations} edit(s) from Cubit")).map_err(error)?;
            files = u32::try_from(changes.len()).unwrap_or(u32::MAX);
        }
        stage.reset().map_err(error)?;
        Ok(SaveResult { operations: if self.save { operations } else { 0 }, files })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

impl Editor {
    fn task(&self, step: Step) -> AsyncTask<EditTask> {
        AsyncTask::new(EditTask {
            stage: self.stage.clone(),
            step: Some(step),
            running: self.running.clone(),
        })
    }
}

#[napi]
impl Editor {
    /// How far the step running has come; absent when none runs.
    #[napi]
    pub fn progress(&self) -> Option<EditProgress> {
        let running = self.running.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        running.as_ref().map(|p| EditProgress { done: to_f64(p.done()), total: to_f64(p.total()) })
    }

    /// Asks the operation or preview running to stop before its next chunk;
    /// it then resolves as cancelled, having changed nothing. Undo and redo
    /// always finish.
    #[napi]
    pub fn cancel(&self) {
        if let Some(p) = self.running.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref() {
            p.cancel();
        }
    }

    /// Counts what an operation would change, staging nothing.
    #[napi]
    pub fn preview(&self, op: EditOperation) -> Result<AsyncTask<EditTask>> {
        Ok(self.task(Step::Preview(operation(&op)?)))
    }

    /// Stages an operation and records it in the history.
    #[napi]
    pub fn apply(&self, op: EditOperation) -> Result<AsyncTask<EditTask>> {
        Ok(self.task(Step::Apply(operation(&op)?)))
    }

    #[napi]
    pub fn undo(&self) -> AsyncTask<EditTask> {
        self.task(Step::Undo)
    }

    #[napi]
    pub fn redo(&self) -> AsyncTask<EditTask> {
        self.task(Step::Redo)
    }

    /// The history, oldest first.
    #[napi]
    pub fn history(&self) -> Vec<HistoryEntry> {
        let stage = self.stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        stage
            .history()
            .iter()
            .enumerate()
            .map(|(i, r)| HistoryEntry {
                name: r.summary.name.clone(),
                blocks: to_f64(r.summary.blocks),
                chunks: to_f64(r.summary.chunks),
                millis: to_f64(r.summary.millis),
                applied: i < stage.applied(),
            })
            .collect()
    }

    /// Writes the staged edits into the world, backed up first, and starts a
    /// new, empty stage. Fails while the game has the world open, and when
    /// the game changed a region file since its chunks were staged.
    #[napi]
    pub fn save(&self) -> AsyncTask<SaveTask> {
        AsyncTask::new(SaveTask { world: self.world.clone(), stage: self.stage.clone(), save: true })
    }

    /// Drops the staged edits and starts a new, empty stage.
    #[napi]
    pub fn discard(&self) -> AsyncTask<SaveTask> {
        AsyncTask::new(SaveTask { world: self.world.clone(), stage: self.stage.clone(), save: false })
    }
}
