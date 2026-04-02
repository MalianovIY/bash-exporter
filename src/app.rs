use crate::config::Config;
use crate::model::{
    AppState, ExecutionErrorReason, FamilyMeta, ParsedSnapshot, RenderCache, RenderInput, ScriptId,
    ScriptSpec, ScriptState,
};
use crate::parser::{ParseFailure, parse_stdout};
use crate::renderer::render_metrics;
use crate::runner::{ExecutionFailure, execute_script};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub struct SharedState {
    pub config: Config,
    pub state: RwLock<AppState>,
    pub cache: RwLock<RenderCache>,
}

impl SharedState {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            state: RwLock::new(AppState::default()),
            cache: RwLock::new(RenderCache::default()),
        }
    }
}

pub fn run(config: Config) -> Result<(), String> {
    if config.timeout > config.interval {
        log_warn(&format!(
            "timeout {}s is greater than interval {}s; slow scripts may run nearly continuously",
            config.timeout.as_secs(),
            config.interval.as_secs()
        ));
    }

    let shared = Arc::new(SharedState::new(config.clone()));
    let scheduler_state = Arc::clone(&shared);
    thread::Builder::new()
        .name("scheduler".to_string())
        .spawn(move || scheduler_loop(scheduler_state))
        .map_err(|error| format!("failed to spawn scheduler thread: {error}"))?;

    run_http_server(shared)
}

fn scheduler_loop(shared: Arc<SharedState>) {
    loop {
        let now_epoch = unix_now();
        let discovered = discover_scripts(&shared.config.scripts_path);
        match discovered {
            Ok(discovered) => {
                let due = sync_registry(&shared, discovered, now_epoch);
                for spec in due {
                    let runner_state = Arc::clone(&shared);
                    let runner_spec = spec.clone();
                    let builder =
                        thread::Builder::new().name(format!("runner-{}", spec.script_name));
                    if let Err(error) =
                        builder.spawn(move || run_script_once(runner_state, runner_spec))
                    {
                        log_error(&format!(
                            "failed to spawn runner thread for {}: {error}",
                            spec.script_name
                        ));
                        let mut state = shared.state.write().expect("state lock poisoned");
                        let mut should_remove = false;
                        let old_snapshot = state
                            .scripts
                            .get_mut(&spec.script_id)
                            .and_then(|script| script.last_successful_parsed_snapshot.take());
                        release_snapshot_ownership(
                            &mut state,
                            &spec.script_id,
                            old_snapshot.as_ref(),
                            None,
                        );
                        if let Some(script) = state.scripts.get_mut(&spec.script_id) {
                            script.running = false;
                            script.has_completed = true;
                            script.last_completed_successful = false;
                            script.last_error_reason =
                                Some(ExecutionErrorReason::SpawnFailed.as_str().to_string());
                            script.last_finish_epoch = Some(unix_now());
                            increment_counter(
                                &mut script.exec_error_counters,
                                ExecutionErrorReason::SpawnFailed.as_str(),
                            );
                            script.last_metrics_emitted = 0;
                            should_remove = script.pending_removal;
                        }
                        if should_remove {
                            remove_script_locked(&mut state, &spec.script_id);
                        }
                        bump_generation(&mut state);
                    }
                }
            }
            Err(error) => {
                log_error(&format!(
                    "failed to scan scripts directory {}: {error}",
                    shared.config.scripts_path.display()
                ));
            }
        }

        thread::sleep(shared.config.scheduler_tick);
    }
}

fn discover_scripts(path: &Path) -> Result<Vec<ScriptSpec>, String> {
    let mut scripts = Vec::new();
    let entries = fs::read_dir(path).map_err(|error| error.to_string())?;
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let entry_path = entry.path();
        let metadata = entry.metadata().map_err(|error| error.to_string())?;
        if metadata.is_file()
            && entry_path.extension().and_then(|value| value.to_str()) == Some("sh")
        {
            let script_name = entry.file_name().to_string_lossy().to_string();
            scripts.push(ScriptSpec {
                script_id: script_name.clone(),
                script_name,
                path: entry_path,
            });
        }
    }
    scripts.sort_by(|left, right| left.script_name.cmp(&right.script_name));
    Ok(scripts)
}

fn sync_registry(
    shared: &Arc<SharedState>,
    discovered: Vec<ScriptSpec>,
    now_epoch: u64,
) -> Vec<ScriptSpec> {
    let mut due = Vec::new();
    let mut state = shared.state.write().expect("state lock poisoned");
    let mut state_changed = false;
    let discovered_ids: BTreeSet<_> = discovered
        .iter()
        .map(|script| script.script_id.clone())
        .collect();

    let existing_ids: Vec<_> = state.scripts.keys().cloned().collect();
    for script_id in existing_ids {
        if !discovered_ids.contains(&script_id) {
            let mut remove_now = false;
            if let Some(script) = state.scripts.get_mut(&script_id) {
                if script.running {
                    script.pending_removal = true;
                    state_changed = true;
                } else {
                    remove_now = true;
                }
            }
            if remove_now {
                log_warn(&format!(
                    "script {script_id} disappeared from directory; removing state"
                ));
                remove_script_locked(&mut state, &script_id);
                state_changed = true;
            }
        }
    }

    for script in discovered {
        if let std::collections::btree_map::Entry::Vacant(entry) =
            state.scripts.entry(script.script_id.clone())
        {
            entry.insert(ScriptState::new(
                script.script_name.clone(),
                script.path.clone(),
                now_epoch,
            ));
            state_changed = true;
        }
    }

    let mut launched_any = false;
    for script in discovered_scripts_in_order(&state.scripts) {
        let mut add_due = None;
        if let Some(script_state) = state.scripts.get_mut(&script.script_id) {
            if script_state.pending_removal {
                continue;
            }

            if script_state.running {
                while now_epoch >= script_state.next_due_epoch {
                    increment_counter(&mut script_state.schedule_skip_counters, "still_running");
                    script_state.next_due_epoch = script_state
                        .next_due_epoch
                        .saturating_add(shared.config.interval.as_secs());
                    launched_any = true;
                }
                continue;
            }

            if now_epoch >= script_state.next_due_epoch {
                script_state.running = true;
                script_state.last_start_epoch = Some(now_epoch);
                script_state.last_finish_epoch = None;
                script_state.last_error_reason = None;
                script_state.next_due_epoch =
                    now_epoch.saturating_add(shared.config.interval.as_secs());
                launched_any = true;
                add_due = Some(script.clone());
            }
        }

        if let Some(script) = add_due {
            due.push(script);
        }
    }

    if launched_any {
        state_changed = true;
    }

    if state_changed {
        bump_generation(&mut state);
    }

    due
}

fn discovered_scripts_in_order(scripts: &BTreeMap<ScriptId, ScriptState>) -> Vec<ScriptSpec> {
    scripts
        .values()
        .map(|script| ScriptSpec {
            script_id: script.script_name.clone(),
            script_name: script.script_name.clone(),
            path: script.path.clone(),
        })
        .collect()
}

fn run_script_once(shared: Arc<SharedState>, spec: ScriptSpec) {
    if shared.config.debug {
        log_debug(&format!("running script {}", spec.path.display()));
    }

    match execute_script(&spec.path, &shared.config) {
        Ok(execution) => match parse_stdout(&shared.config, &spec.script_name, &execution.stdout) {
            Ok(parsed) => {
                for warning in parsed.warnings {
                    log_warn(&format!("{}: {warning}", spec.script_name));
                }
                let stderr_text = String::from_utf8_lossy(&execution.stderr_ring);
                if shared.config.debug && !stderr_text.trim().is_empty() {
                    log_debug(&format!(
                        "{} stderr: {}",
                        spec.script_name,
                        stderr_text.trim()
                    ));
                }
                apply_success(
                    &shared,
                    &spec.script_id,
                    execution.duration,
                    execution.exit_code,
                    execution.stderr_ring,
                    parsed.snapshot,
                    parsed.skipped_samples,
                );
            }
            Err(ParseFailure::InvalidJson(detail)) => {
                apply_failure(
                    &shared,
                    &spec.script_id,
                    ExecutionFailure {
                        reason: ExecutionErrorReason::InvalidJson,
                        stderr_ring: execution.stderr_ring,
                        duration: execution.duration,
                        exit_code: execution.exit_code,
                        detail,
                    },
                );
            }
            Err(ParseFailure::InvalidRoot) => {
                apply_failure(
                    &shared,
                    &spec.script_id,
                    ExecutionFailure {
                        reason: ExecutionErrorReason::InvalidRoot,
                        stderr_ring: execution.stderr_ring,
                        duration: execution.duration,
                        exit_code: execution.exit_code,
                        detail: "stdout root must be an object or array".to_string(),
                    },
                );
            }
        },
        Err(error) => apply_failure(&shared, &spec.script_id, error),
    }
}

fn apply_success(
    shared: &Arc<SharedState>,
    script_id: &str,
    duration: Duration,
    exit_code: Option<i32>,
    stderr_ring: Vec<u8>,
    parsed_snapshot: ParsedSnapshot,
    local_skipped_samples: u64,
) {
    let now_epoch = unix_now();
    let mut state = shared.state.write().expect("state lock poisoned");
    state.global_skipped_samples_total = state
        .global_skipped_samples_total
        .saturating_add(local_skipped_samples);

    if state
        .scripts
        .get(script_id)
        .map(|script| script.pending_removal)
        .unwrap_or(false)
    {
        log_warn(&format!(
            "script {script_id} finished after disappearing from directory; dropping state"
        ));
        remove_script_locked(&mut state, script_id);
        bump_generation(&mut state);
        return;
    }

    let script_name = match state.scripts.get(script_id) {
        Some(script) => script.script_name.clone(),
        None => return,
    };

    let mut accepted_samples = Vec::new();
    let mut skipped_samples = 0u64;
    for sample in parsed_snapshot.samples {
        if !validate_family(
            &mut state,
            &script_name,
            &sample.metric_name,
            sample.metric_type.as_ref(),
            sample.help.as_deref(),
        ) {
            skipped_samples = skipped_samples.saturating_add(1);
            continue;
        }

        if let Some(owner) = state.series_owner.get(&sample.fingerprint) {
            if owner != script_id {
                skipped_samples = skipped_samples.saturating_add(1);
                if shared.config.debug {
                    log_debug(&format!(
                        "script {} rejected duplicate series owned by {}",
                        script_name, owner
                    ));
                }
                continue;
            }
        }

        accepted_samples.push(sample);
    }

    state.global_skipped_samples_total = state
        .global_skipped_samples_total
        .saturating_add(skipped_samples);
    let new_snapshot = ParsedSnapshot::from_samples(accepted_samples);
    let old_snapshot = state
        .scripts
        .get_mut(script_id)
        .and_then(|script| script.last_successful_parsed_snapshot.take());
    release_snapshot_ownership(
        &mut state,
        script_id,
        old_snapshot.as_ref(),
        Some(&new_snapshot.series_fingerprints),
    );
    for fingerprint in &new_snapshot.series_fingerprints {
        state
            .series_owner
            .insert(fingerprint.clone(), script_id.to_string());
    }

    if let Some(script) = state.scripts.get_mut(script_id) {
        script.running = false;
        script.has_completed = true;
        script.last_completed_successful = true;
        script.last_finish_epoch = Some(now_epoch);
        script.last_success_epoch = Some(now_epoch);
        script.last_duration_seconds = Some(duration.as_secs_f64());
        script.last_exit_code = exit_code;
        script.last_error_reason = None;
        script.last_stderr_ring = stderr_ring;
        script.last_metrics_emitted = new_snapshot.emitted_samples;
        script.last_successful_parsed_snapshot = Some(new_snapshot);
    }
    bump_generation(&mut state);
}

fn apply_failure(shared: &Arc<SharedState>, script_id: &str, failure: ExecutionFailure) {
    let now_epoch = unix_now();
    let stderr_text = String::from_utf8_lossy(&failure.stderr_ring);
    log_error(&format!(
        "script {script_id} failed: {} ({}){}",
        failure.reason.as_str(),
        failure.detail,
        if stderr_text.trim().is_empty() {
            String::new()
        } else {
            format!(" stderr: {}", stderr_text.trim())
        }
    ));

    let mut state = shared.state.write().expect("state lock poisoned");
    if state
        .scripts
        .get(script_id)
        .map(|script| script.pending_removal)
        .unwrap_or(false)
    {
        remove_script_locked(&mut state, script_id);
        bump_generation(&mut state);
        return;
    }

    let old_snapshot = state
        .scripts
        .get_mut(script_id)
        .and_then(|script| script.last_successful_parsed_snapshot.take());
    release_snapshot_ownership(&mut state, script_id, old_snapshot.as_ref(), None);

    if let Some(script) = state.scripts.get_mut(script_id) {
        script.running = false;
        script.has_completed = true;
        script.last_completed_successful = false;
        script.last_finish_epoch = Some(now_epoch);
        script.last_duration_seconds = Some(failure.duration.as_secs_f64());
        script.last_exit_code = failure.exit_code;
        script.last_error_reason = Some(failure.reason.as_str().to_string());
        script.last_stderr_ring = failure.stderr_ring;
        script.last_metrics_emitted = 0;
        increment_counter(&mut script.exec_error_counters, failure.reason.as_str());
    }
    bump_generation(&mut state);
}

fn validate_family(
    state: &mut AppState,
    script_name: &str,
    family_name: &str,
    metric_type: Option<&crate::model::MetricType>,
    help: Option<&str>,
) -> bool {
    match state.families.get_mut(family_name) {
        Some(meta) => {
            let type_conflict = match (&meta.metric_type, metric_type) {
                (Some(existing), Some(incoming)) => existing != incoming,
                (None, Some(_)) => true,
                _ => false,
            };
            let help_conflict = match (&meta.help, help) {
                (Some(existing), Some(incoming)) => existing != incoming,
                (None, Some(_)) => true,
                _ => false,
            };
            if type_conflict || help_conflict {
                if state
                    .family_conflict_logged
                    .insert((family_name.to_string(), script_name.to_string()))
                {
                    log_warn(&format!(
                        "family metadata conflict for {family_name} from script {script_name}; incoming sample rejected"
                    ));
                }
                return false;
            }
            true
        }
        None => {
            state.families.insert(
                family_name.to_string(),
                FamilyMeta {
                    metric_type: metric_type.cloned(),
                    help: help.map(str::to_string),
                    first_seen_script: script_name.to_string(),
                },
            );
            true
        }
    }
}

fn release_snapshot_ownership(
    state: &mut AppState,
    script_id: &str,
    snapshot: Option<&ParsedSnapshot>,
    keep: Option<&BTreeSet<String>>,
) {
    if let Some(snapshot) = snapshot {
        for fingerprint in &snapshot.series_fingerprints {
            if keep.map(|keep| keep.contains(fingerprint)).unwrap_or(false) {
                continue;
            }
            let should_remove = state
                .series_owner
                .get(fingerprint)
                .map(|owner| owner == script_id)
                .unwrap_or(false);
            if should_remove {
                state.series_owner.remove(fingerprint);
            }
        }
    }
}

fn remove_script_locked(state: &mut AppState, script_id: &str) {
    if let Some(script) = state.scripts.remove(script_id) {
        release_snapshot_ownership(
            state,
            script_id,
            script.last_successful_parsed_snapshot.as_ref(),
            None,
        );
    }
}

fn bump_generation(state: &mut AppState) {
    state.generation = state.generation.saturating_add(1);
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn run_http_server(shared: Arc<SharedState>) -> Result<(), String> {
    let listener = TcpListener::bind(&shared.config.listen_address)
        .map_err(|error| format!("failed to bind {}: {error}", shared.config.listen_address))?;
    log_info(&format!(
        "listening on http://{}/metrics",
        shared.config.listen_address
    ));

    for connection in listener.incoming() {
        match connection {
            Ok(stream) => handle_connection(stream, &shared),
            Err(error) => log_error(&format!("failed to accept connection: {error}")),
        }
    }

    Ok(())
}

fn handle_connection(mut stream: TcpStream, shared: &Arc<SharedState>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(shared.config.web_write_timeout));

    let mut request = [0u8; 8192];
    let bytes_read = match stream.read(&mut request) {
        Ok(bytes_read) if bytes_read > 0 => bytes_read,
        _ => return,
    };
    let request_line = String::from_utf8_lossy(&request[..bytes_read]);
    let first_line = request_line.lines().next().unwrap_or_default();

    if first_line.starts_with("GET /metrics ") || first_line == "GET /metrics" {
        let body = get_metrics_payload(shared);
        let response = format!(
            "HTTP/1.0 200 OK\r\nContent-Type: text/plain; version=0.0.4; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = stream.write_all(response.as_bytes());
    } else {
        let body = "not found\n";
        let response = format!(
            "HTTP/1.0 404 Not Found\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = stream.write_all(response.as_bytes());
    }
}

fn get_metrics_payload(shared: &Arc<SharedState>) -> String {
    let generation = {
        let state = shared.state.read().expect("state lock poisoned");
        state.generation
    };

    {
        let cache = shared.cache.read().expect("cache lock poisoned");
        if cache.rendered_generation == generation {
            return cache.rendered_text.clone();
        }
    }

    let render_input = {
        let state = shared.state.read().expect("state lock poisoned");
        RenderInput {
            hostname: shared.config.hostname.clone(),
            scripts: state.scripts.values().cloned().collect(),
            families: state.families.clone(),
            global_skipped_samples_total: state.global_skipped_samples_total,
            generation: state.generation,
        }
    };

    let rendered = render_metrics(&render_input);
    let mut cache = shared.cache.write().expect("cache lock poisoned");
    cache.rendered_generation = render_input.generation;
    cache.rendered_text = rendered.clone();
    rendered
}

fn increment_counter(counters: &mut BTreeMap<String, u64>, reason: &str) {
    let entry = counters.entry(reason.to_string()).or_insert(0);
    *entry = entry.saturating_add(1);
}

fn log_info(message: &str) {
    eprintln!("[INFO] {message}");
}

fn log_warn(message: &str) {
    eprintln!("[WARN] {message}");
}

fn log_error(message: &str) {
    eprintln!("[ERROR] {message}");
}

fn log_debug(message: &str) {
    eprintln!("[DEBUG] {message}");
}

#[cfg(test)]
mod tests {
    use super::{SharedState, apply_success};
    use crate::config::{Config, ExporterLabel};
    use crate::model::{MetricType, NormalizedSample, ParsedSnapshot, ScriptState};
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Duration;

    fn config() -> Config {
        Config {
            debug: false,
            hostname: "node1".to_string(),
            interval: Duration::from_secs(5),
            labels: vec![ExporterLabel::Hostname, ExporterLabel::ScriptName],
            scripts_path: PathBuf::from("/tmp"),
            prefix: String::new(),
            timeout: Duration::from_secs(5),
            listen_address: "localhost:9300".to_string(),
            web_write_timeout: Duration::from_secs(10),
            scheduler_tick: Duration::from_secs(1),
            max_stdout_bytes: 1024,
            stderr_ring_bytes: 1024,
        }
    }

    #[test]
    fn success_replaces_previous_snapshot_and_preserves_owner() {
        let shared = Arc::new(SharedState::new(config()));
        {
            let mut state = shared.state.write().unwrap();
            state.scripts.insert(
                "a.sh".to_string(),
                ScriptState::new("a.sh".to_string(), PathBuf::from("/tmp/a.sh"), 0),
            );
        }

        let labels = BTreeMap::from([
            ("exporter_hostname".to_string(), "node1".to_string()),
            ("exporter_script_name".to_string(), "a.sh".to_string()),
        ]);
        let sample = NormalizedSample {
            metric_name: "metric".to_string(),
            labels,
            value_repr: "1".to_string(),
            metric_type: Some(MetricType::Gauge),
            help: Some("help".to_string()),
            fingerprint: "metric|a".to_string(),
        };

        apply_success(
            &shared,
            "a.sh",
            Duration::from_secs(1),
            Some(0),
            Vec::new(),
            ParsedSnapshot::from_samples(vec![sample]),
            0,
        );

        let state = shared.state.read().unwrap();
        let script = state.scripts.get("a.sh").unwrap();
        assert!(script.last_completed_successful);
        assert_eq!(script.last_metrics_emitted, 1);
        assert_eq!(state.series_owner.get("metric|a").unwrap(), "a.sh");
    }
}
