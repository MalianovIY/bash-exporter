use crate::config::Config;
use crate::model::ExecutionErrorReason;
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::fs;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct ExecutionSuccess {
    pub stdout: Vec<u8>,
    pub stderr_ring: Vec<u8>,
    pub duration: Duration,
    pub exit_code: Option<i32>,
}

#[derive(Debug)]
pub struct ExecutionFailure {
    pub reason: ExecutionErrorReason,
    pub stderr_ring: Vec<u8>,
    pub duration: Duration,
    pub exit_code: Option<i32>,
    pub detail: String,
}

pub fn execute_script(path: &Path, config: &Config) -> Result<ExecutionSuccess, ExecutionFailure> {
    let start = Instant::now();
    let script_directory = path.parent().unwrap_or_else(|| Path::new("."));
    let script_arg = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let max_stdout_bytes = config.max_stdout_bytes;
    let stderr_ring_bytes = config.stderr_ring_bytes;
    let timeout = config.timeout;

    let mut command = Command::new("/bin/bash");
    command
        .arg("--noprofile")
        .arg("--norc")
        .arg(script_arg.as_os_str())
        .current_dir(script_directory)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_clear();

    copy_env("PATH", &mut command);
    copy_env("HOME", &mut command);
    copy_env("LANG", &mut command);
    copy_env("LC_ALL", &mut command);
    copy_env("LC_CTYPE", &mut command);
    copy_env("TZ", &mut command);

    unsafe {
        command.pre_exec(|| {
            if libc::setpgid(0, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }

    let mut child = command.spawn().map_err(|error| ExecutionFailure {
        reason: ExecutionErrorReason::SpawnFailed,
        stderr_ring: Vec::new(),
        duration: start.elapsed(),
        exit_code: None,
        detail: error.to_string(),
    })?;

    let child_pid = child.id() as i32;
    let stdout = child.stdout.take().expect("stdout must be piped");
    let stderr = child.stderr.take().expect("stderr must be piped");

    let stdout_too_large = Arc::new(AtomicBool::new(false));
    let stdout_too_large_flag = Arc::clone(&stdout_too_large);
    let stdout_handle = thread::spawn(move || {
        read_stdout(stdout, max_stdout_bytes, stdout_too_large_flag, child_pid)
    });
    let stderr_handle = thread::spawn(move || read_stderr_ring(stderr, stderr_ring_bytes));

    let mut timed_out = false;
    let exit_status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if start.elapsed() >= timeout {
                    timed_out = true;
                    kill_process_group(child_pid);
                    break child.wait().unwrap_or_default();
                }
                thread::sleep(Duration::from_millis(50));
            }
            Err(error) => {
                kill_process_group(child_pid);
                let _stdout_result = stdout_handle
                    .join()
                    .unwrap_or_else(|_| StdoutReadResult::default());
                let stderr_ring = stderr_handle.join().unwrap_or_default();
                return Err(ExecutionFailure {
                    reason: ExecutionErrorReason::SpawnFailed,
                    stderr_ring,
                    duration: start.elapsed(),
                    exit_code: None,
                    detail: error.to_string(),
                });
            }
        }
    };

    let stdout_result = stdout_handle
        .join()
        .unwrap_or_else(|_| StdoutReadResult::default());
    let stderr_ring = stderr_handle.join().unwrap_or_default();
    let duration = start.elapsed();

    if stdout_result.too_large || stdout_too_large.load(Ordering::Relaxed) {
        return Err(ExecutionFailure {
            reason: ExecutionErrorReason::StdoutTooLarge,
            stderr_ring,
            duration,
            exit_code: exit_status.code(),
            detail: format!(
                "stdout exceeded {} bytes for script {}",
                config.max_stdout_bytes,
                path.display()
            ),
        });
    }

    if timed_out {
        return Err(ExecutionFailure {
            reason: ExecutionErrorReason::Timeout,
            stderr_ring,
            duration,
            exit_code: exit_status.code(),
            detail: format!(
                "script {} exceeded timeout of {} seconds",
                path.display(),
                config.timeout.as_secs()
            ),
        });
    }

    if !exit_status.success() {
        return Err(ExecutionFailure {
            reason: ExecutionErrorReason::NonZeroExit,
            stderr_ring,
            duration,
            exit_code: exit_status.code(),
            detail: format!(
                "script {} exited with status {:?}",
                path.display(),
                exit_status.code()
            ),
        });
    }

    Ok(ExecutionSuccess {
        stdout: stdout_result.buffer,
        stderr_ring,
        duration,
        exit_code: exit_status.code(),
    })
}

fn copy_env(key: &str, command: &mut Command) {
    if let Some(value) = std::env::var_os(key) {
        command.env(OsStr::new(key), value);
    }
}

fn kill_process_group(process_id: i32) {
    unsafe {
        libc::kill(-(process_id as libc::pid_t), libc::SIGKILL);
    }
}

#[derive(Default)]
struct StdoutReadResult {
    buffer: Vec<u8>,
    too_large: bool,
}

fn read_stdout<R: Read>(
    mut reader: R,
    max_bytes: usize,
    too_large_flag: Arc<AtomicBool>,
    process_id: i32,
) -> StdoutReadResult {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(read_bytes) => {
                let new_len = buffer.len().saturating_add(read_bytes);
                if new_len > max_bytes {
                    let allowed = max_bytes.saturating_sub(buffer.len());
                    buffer.extend_from_slice(&chunk[..allowed]);
                    too_large_flag.store(true, Ordering::Relaxed);
                    kill_process_group(process_id);
                    return StdoutReadResult {
                        buffer,
                        too_large: true,
                    };
                }
                buffer.extend_from_slice(&chunk[..read_bytes]);
            }
            Err(_) => break,
        }
    }

    StdoutReadResult {
        buffer,
        too_large: false,
    }
}

fn read_stderr_ring<R: Read>(mut reader: R, limit: usize) -> Vec<u8> {
    let mut ring = VecDeque::with_capacity(limit.min(4096));
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(read_bytes) => {
                for byte in &chunk[..read_bytes] {
                    if ring.len() == limit {
                        ring.pop_front();
                    }
                    ring.push_back(*byte);
                }
            }
            Err(_) => break,
        }
    }
    ring.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::execute_script;
    use crate::config::{Config, ExporterLabel};
    use crate::model::ExecutionErrorReason;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn make_config(timeout_secs: u64, max_stdout_bytes: usize) -> Config {
        Config {
            debug: false,
            hostname: "node1".to_string(),
            interval: Duration::from_secs(10),
            labels: vec![ExporterLabel::Hostname, ExporterLabel::ScriptName],
            scripts_path: PathBuf::from("/scripts"),
            prefix: String::new(),
            timeout: Duration::from_secs(timeout_secs),
            listen_address: "localhost:9300".to_string(),
            web_write_timeout: Duration::from_secs(10),
            scheduler_tick: Duration::from_secs(1),
            max_stdout_bytes,
            stderr_ring_bytes: 1024,
        }
    }

    fn temp_script(content: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = PathBuf::from(format!("/tmp/bash-exporter-tests-{unique}"));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("script.sh");
        fs::write(&path, content).unwrap();
        path
    }

    #[test]
    fn times_out_script() {
        let path = temp_script("#!/bin/bash\nsleep 2\necho '{}'\n");
        let error = execute_script(&path, &make_config(1, 1024)).unwrap_err();
        assert!(matches!(error.reason, ExecutionErrorReason::Timeout));
    }

    #[test]
    fn detects_stdout_limit() {
        let path = temp_script("#!/bin/bash\npython3 - <<'PY'\nprint('x' * 5000)\nPY\n");
        let error = execute_script(&path, &make_config(10, 256)).unwrap_err();
        assert!(matches!(error.reason, ExecutionErrorReason::StdoutTooLarge));
    }
}
