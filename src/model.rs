use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

pub type ScriptId = String;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum MetricType {
    Gauge,
    Counter,
    Untyped,
}

impl MetricType {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "gauge" => Some(Self::Gauge),
            "counter" => Some(Self::Counter),
            "untyped" => Some(Self::Untyped),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Gauge => "gauge",
            Self::Counter => "counter",
            Self::Untyped => "untyped",
        }
    }
}

#[derive(Clone, Debug)]
pub struct NormalizedSample {
    pub metric_name: String,
    pub labels: BTreeMap<String, String>,
    pub value_repr: String,
    pub metric_type: Option<MetricType>,
    pub help: Option<String>,
    pub fingerprint: String,
}

#[derive(Clone, Debug, Default)]
pub struct ParsedSnapshot {
    pub samples: Vec<NormalizedSample>,
    pub family_names: BTreeSet<String>,
    pub series_fingerprints: BTreeSet<String>,
    pub emitted_samples: usize,
}

impl ParsedSnapshot {
    pub fn from_samples(samples: Vec<NormalizedSample>) -> Self {
        let emitted_samples = samples.len();
        let family_names = samples
            .iter()
            .map(|sample| sample.metric_name.clone())
            .collect();
        let series_fingerprints = samples
            .iter()
            .map(|sample| sample.fingerprint.clone())
            .collect();
        Self {
            samples,
            family_names,
            series_fingerprints,
            emitted_samples,
        }
    }
}

#[derive(Clone, Debug)]
pub struct FamilyMeta {
    pub metric_type: Option<MetricType>,
    pub help: Option<String>,
    pub first_seen_script: String,
}

#[derive(Clone, Debug)]
pub struct ScriptState {
    pub script_name: String,
    pub path: PathBuf,
    pub running: bool,
    pub pending_removal: bool,
    pub next_due_epoch: u64,
    pub last_start_epoch: Option<u64>,
    pub last_finish_epoch: Option<u64>,
    pub last_success_epoch: Option<u64>,
    pub last_duration_seconds: Option<f64>,
    pub last_exit_code: Option<i32>,
    pub last_error_reason: Option<String>,
    pub last_stderr_ring: Vec<u8>,
    pub last_successful_parsed_snapshot: Option<ParsedSnapshot>,
    pub has_completed: bool,
    pub last_completed_successful: bool,
    pub last_metrics_emitted: usize,
    pub schedule_skip_counters: BTreeMap<String, u64>,
    pub exec_error_counters: BTreeMap<String, u64>,
}

impl ScriptState {
    pub fn new(script_name: String, path: PathBuf, next_due_epoch: u64) -> Self {
        Self {
            script_name,
            path,
            running: false,
            pending_removal: false,
            next_due_epoch,
            last_start_epoch: None,
            last_finish_epoch: None,
            last_success_epoch: None,
            last_duration_seconds: None,
            last_exit_code: None,
            last_error_reason: None,
            last_stderr_ring: Vec::new(),
            last_successful_parsed_snapshot: None,
            has_completed: false,
            last_completed_successful: false,
            last_metrics_emitted: 0,
            schedule_skip_counters: BTreeMap::new(),
            exec_error_counters: BTreeMap::new(),
        }
    }
}

#[derive(Debug)]
pub struct AppState {
    pub scripts: BTreeMap<ScriptId, ScriptState>,
    pub families: BTreeMap<String, FamilyMeta>,
    pub series_owner: HashMap<String, ScriptId>,
    pub family_conflict_logged: HashSet<(String, String)>,
    pub global_skipped_samples_total: u64,
    pub generation: u64,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            scripts: BTreeMap::new(),
            families: BTreeMap::new(),
            series_owner: HashMap::new(),
            family_conflict_logged: HashSet::new(),
            global_skipped_samples_total: 0,
            generation: 0,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RenderCache {
    pub rendered_text: String,
    pub rendered_generation: u64,
}

#[derive(Clone, Debug)]
pub struct RenderInput {
    pub hostname: String,
    pub scripts: Vec<ScriptState>,
    pub families: BTreeMap<String, FamilyMeta>,
    pub global_skipped_samples_total: u64,
    pub generation: u64,
}

#[derive(Clone, Debug)]
pub enum ExecutionErrorReason {
    SpawnFailed,
    Timeout,
    StdoutTooLarge,
    NonZeroExit,
    InvalidJson,
    InvalidRoot,
}

impl ExecutionErrorReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SpawnFailed => "spawn_failed",
            Self::Timeout => "timeout",
            Self::StdoutTooLarge => "stdout_too_large",
            Self::NonZeroExit => "non_zero_exit",
            Self::InvalidJson => "invalid_json",
            Self::InvalidRoot => "invalid_root",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ScriptSpec {
    pub script_id: ScriptId,
    pub script_name: String,
    pub path: PathBuf,
}
