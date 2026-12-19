//! Converting a whole world for the app: what it can become, and a job that
//! makes it.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use cubit_world::convert::{Options, Report, Target, convert_world, java_targets, refusal};
use cubit_world::stage::Progress;
use napi::bindgen_prelude::AsyncTask;
use napi::{Env, Error, Result, Status, Task};
use napi_derive::napi;

use crate::VerifyProgress;

/// What a world can be converted to.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct ConvertTarget {
    /// `bedrock` or the data version of a Java version.
    pub id: String,
    /// Such as `Java 1.20.6`.
    pub name: String,
}

/// The targets a world of this kind is converted to: the other edition
/// first, then Java versions, newest first.
#[napi]
pub fn convert_targets(data_version: i32, bedrock: bool) -> Vec<ConvertTarget> {
    let mut all: Vec<Target> = java_targets().map(Target::Java).collect();
    all.push(Target::Bedrock);
    all.into_iter()
        .rev()
        .filter(|t| refusal(data_version, bedrock, *t).is_none())
        .map(|t| {
            let id = match t {
                Target::Bedrock => "bedrock".to_owned(),
                Target::Java(v) => v.to_string(),
            };
            ConvertTarget { id, name: t.name() }
        })
        .collect()
}

/// A block or biome the target does not have, and what stands in for it.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct Replacement {
    pub from: String,
    pub to: String,
    /// How many blocks; 0 for a biome.
    pub count: f64,
}

#[napi(object)]
#[derive(Clone, Debug)]
pub struct LeftOut {
    pub what: String,
    pub count: f64,
}

/// What a conversion made, and what it could not bring along.
#[napi(object)]
#[derive(Clone, Debug)]
pub struct ConvertReport {
    /// Stopped by [`ConvertJob::cancel`]; nothing was made.
    pub cancelled: bool,
    pub chunks: f64,
    /// Players brought along.
    pub players: f64,
    pub unfinished: f64,
    /// Chunks whose land below y 0 the source's game had still to make: the new world has none there.
    pub shallow: f64,
    pub entities: f64,
    pub block_entities: f64,
    pub outside: f64,
    pub blocks: Vec<Replacement>,
    pub biomes: Vec<Replacement>,
    pub left_out: Vec<LeftOut>,
    pub notes: Vec<String>,
}

#[allow(clippy::cast_precision_loss)]
fn report(made: Option<Report>) -> ConvertReport {
    let cancelled = made.is_none();
    let r = made.unwrap_or_default();
    let blocks = r.replaced.into_iter().map(|(from, to, n)| Replacement { from, to, count: n as f64 });
    let biomes = r.biomes.into_iter().map(|(from, to)| Replacement { from, to, count: 0.0 });
    ConvertReport {
        cancelled,
        chunks: r.chunks as f64,
        players: r.players as f64,
        unfinished: r.unfinished as f64,
        shallow: r.shallow as f64,
        entities: r.entities as f64,
        block_entities: r.block_entities as f64,
        outside: r.outside as f64,
        blocks: blocks.collect(),
        biomes: biomes.collect(),
        left_out: r.lost.into_iter().map(|(what, n)| LeftOut { what, count: n as f64 }).collect(),
        notes: r.notes,
    }
}

#[derive(Clone, Debug)]
pub struct ConvertTask {
    source: PathBuf,
    out: PathBuf,
    target: Target,
    name: String,
    player: Option<String>,
    progress: Arc<Progress>,
}

impl Task for ConvertTask {
    type Output = ConvertReport;
    type JsValue = ConvertReport;

    fn compute(&mut self) -> Result<Self::Output> {
        let options = Options { name: Some(&self.name), player: self.player.as_deref(), account: None };
        match convert_world(&self.source, &self.out, self.target, &options, &self.progress) {
            Ok(made) => Ok(report(Some(made))),
            Err(cubit_world::Error::Cancelled) => Ok(report(None)),
            Err(e) => Err(Error::new(Status::GenericFailure, e.to_string())),
        }
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(output)
    }
}

/// A conversion that runs in the background and reports progress, as
/// [`crate::VerifyJob`] does a check.
#[napi]
#[derive(Debug)]
pub struct ConvertJob {
    task: ConvertTask,
    started: AtomicBool,
}

#[napi]
impl ConvertJob {
    /// `target` as [`ConvertTarget::id`]; `out` a folder that does not
    /// exist; `player` who becomes the host of a world of the other edition
    /// ([`Options::player`]).
    #[napi(constructor)]
    pub fn new(
        source: String,
        out: String,
        target: String,
        name: String,
        player: Option<String>,
    ) -> Result<Self> {
        let target = match target.as_str() {
            "bedrock" => Some(Target::Bedrock),
            v => v.parse().ok().and_then(|v: i32| java_targets().find(|t| *t == v)).map(Target::Java),
        };
        let target = target
            .ok_or_else(|| Error::new(Status::InvalidArg, "that is not a version Cubit converts to"))?;
        let progress = Arc::new(Progress::new());
        let task = ConvertTask { source: source.into(), out: out.into(), target, name, player, progress };
        Ok(Self { task, started: AtomicBool::new(false) })
    }

    /// Starts the conversion. A job runs once.
    #[napi]
    pub fn run(&self) -> Result<AsyncTask<ConvertTask>> {
        if self.started.swap(true, Ordering::SeqCst) {
            return Err(Error::new(Status::InvalidArg, "this conversion has already been started"));
        }
        Ok(AsyncTask::new(self.task.clone()))
    }

    /// Chunks converted so far and the total.
    #[napi]
    pub fn progress(&self) -> VerifyProgress {
        let n = |v: u64| u32::try_from(v).unwrap_or(u32::MAX);
        VerifyProgress { done: n(self.task.progress.done()), total: n(self.task.progress.total()) }
    }

    /// Asks it to stop; what it made so far is removed.
    #[napi]
    pub fn cancel(&self) {
        self.task.progress.cancel();
    }
}
