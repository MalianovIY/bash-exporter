use std::env;
use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

pub const DEFAULT_INTERVAL_SECS: u64 = 300;
pub const DEFAULT_LISTEN_ADDRESS: &str = "localhost:9300";
pub const DEFAULT_SCRIPTS_PATH: &str = "/scripts";
pub const DEFAULT_LABELS: &str = "exporter_hostname,exporter_script_name";
pub const SCHEDULER_TICK_SECS: u64 = 1;
pub const MAX_STDOUT_BYTES: usize = 5 * 1024 * 1024;
pub const STDERR_RING_BYTES: usize = 64 * 1024;
pub const DEFAULT_WEB_WRITE_TIMEOUT_SECS: u64 = 10;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExporterLabel {
    Hostname,
    ScriptName,
}

impl ExporterLabel {
    pub fn from_token(value: &str) -> Option<Self> {
        match value {
            "exporter_hostname" => Some(Self::Hostname),
            "exporter_script_name" => Some(Self::ScriptName),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hostname => "exporter_hostname",
            Self::ScriptName => "exporter_script_name",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub debug: bool,
    pub hostname: String,
    pub interval: Duration,
    pub labels: Vec<ExporterLabel>,
    pub scripts_path: PathBuf,
    pub prefix: String,
    pub timeout: Duration,
    pub listen_address: String,
    pub web_write_timeout: Duration,
    pub scheduler_tick: Duration,
    pub max_stdout_bytes: usize,
    pub stderr_ring_bytes: usize,
}

#[derive(Debug)]
pub enum ParseResult {
    Config(Config),
    Help(String),
}

#[derive(Debug)]
pub struct ConfigError {
    message: String,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    pub fn from_env() -> Result<ParseResult, ConfigError> {
        let args: Vec<OsString> = env::args_os().collect();
        Self::parse_args(args)
    }

    pub fn parse_args<I>(args: I) -> Result<ParseResult, ConfigError>
    where
        I: IntoIterator<Item = OsString>,
    {
        let args: Vec<OsString> = args.into_iter().collect();
        let program_name = args
            .first()
            .and_then(|value| value.to_str())
            .unwrap_or("./bash-exporter")
            .to_string();

        let mut debug = false;
        let mut hostname = String::new();
        let mut interval_secs = DEFAULT_INTERVAL_SECS;
        let mut labels = parse_labels(DEFAULT_LABELS)?;
        let mut scripts_path = PathBuf::from(DEFAULT_SCRIPTS_PATH);
        let mut prefix = String::new();
        let mut timeout_secs: Option<u64> = None;
        let mut listen_address = DEFAULT_LISTEN_ADDRESS.to_string();
        let mut web_write_timeout_secs = DEFAULT_WEB_WRITE_TIMEOUT_SECS;
        let mut max_stdout_bytes = MAX_STDOUT_BYTES;

        let mut index = 1usize;
        while index < args.len() {
            let arg = args[index].to_str().ok_or_else(|| {
                ConfigError::new("non-utf8 CLI argument is not supported".to_string())
            })?;

            match arg {
                "--help" | "-help" | "-h" => {
                    return Ok(ParseResult::Help(Self::help_text(&program_name)));
                }
                "--debug" | "-debug" => {
                    debug = true;
                    index += 1;
                }
                "--hostname" | "-hostname" => {
                    hostname = next_string_value(&args, &mut index, "hostname")?;
                }
                "--interval" | "-interval" => {
                    interval_secs = next_u64_value(&args, &mut index, "interval")?;
                }
                "--labels" | "-labels" => {
                    labels = parse_labels(&next_string_value(&args, &mut index, "labels")?)?;
                }
                "--path" | "-path" => {
                    scripts_path = PathBuf::from(next_string_value(&args, &mut index, "path")?);
                }
                "--prefix" | "-prefix" => {
                    prefix = next_string_value(&args, &mut index, "prefix")?;
                }
                "--timeout" | "-timeout" => {
                    timeout_secs = Some(next_u64_value(&args, &mut index, "timeout")?);
                }
                "--max-stdout-bytes" | "-max-stdout-bytes" => {
                    max_stdout_bytes = next_usize_value(&args, &mut index, "max-stdout-bytes")?;
                }
                "--web.listen-address" | "-web.listen-address" => {
                    listen_address = next_string_value(&args, &mut index, "web.listen-address")?;
                }
                "--web.write-timeout" | "-web.write-timeout" => {
                    web_write_timeout_secs =
                        next_u64_value(&args, &mut index, "web.write-timeout")?;
                }
                unknown if unknown.starts_with('-') => {
                    return Err(ConfigError::new(format!(
                        "unknown flag: {unknown}\n\n{}",
                        Self::help_text(&program_name)
                    )));
                }
                value => {
                    return Err(ConfigError::new(format!(
                        "unexpected positional argument: {value}\n\n{}",
                        Self::help_text(&program_name)
                    )));
                }
            }
        }

        if interval_secs == 0 {
            return Err(ConfigError::new(
                "interval must be greater than 0".to_string(),
            ));
        }

        let timeout_secs = timeout_secs.unwrap_or(interval_secs);
        if timeout_secs == 0 {
            return Err(ConfigError::new(
                "timeout must be greater than 0".to_string(),
            ));
        }

        if max_stdout_bytes == 0 {
            return Err(ConfigError::new(
                "max-stdout-bytes must be greater than 0".to_string(),
            ));
        }

        if web_write_timeout_secs == 0 {
            return Err(ConfigError::new(
                "web.write-timeout must be greater than 0".to_string(),
            ));
        }

        if hostname.is_empty() {
            hostname = system_hostname()?;
        }

        Ok(ParseResult::Config(Config {
            debug,
            hostname,
            interval: Duration::from_secs(interval_secs),
            labels,
            scripts_path,
            prefix,
            timeout: Duration::from_secs(timeout_secs),
            listen_address,
            web_write_timeout: Duration::from_secs(web_write_timeout_secs),
            scheduler_tick: Duration::from_secs(SCHEDULER_TICK_SECS),
            max_stdout_bytes,
            stderr_ring_bytes: STDERR_RING_BYTES,
        }))
    }

    pub fn help_text(program_name: &str) -> String {
        format!(
            "Usage of {program_name}:\n  -debug\n    \tDebug log level\n  -hostname string\n    \thostname label value; if empty, use system hostname\n  -interval int\n    \tInterval for metrics collection in seconds (default {DEFAULT_INTERVAL_SECS})\n  -labels string\n    \tadditional labels (default \"{DEFAULT_LABELS}\")\n  -max-stdout-bytes int\n    \tMaximum script stdout size in bytes (default {MAX_STDOUT_BYTES})\n  -path string\n    \tpath to directory with bash scripts (default \"{DEFAULT_SCRIPTS_PATH}\")\n  -prefix string\n    \tPrefix for metrics (default \"\")\n  -timeout int\n    \tTimeout for script execution in seconds (default = interval)\n  -web.listen-address string\n    \tAddress on which to expose metrics (default \"{DEFAULT_LISTEN_ADDRESS}\")\n  -web.write-timeout int\n    \tWrite timeout for /metrics responses in seconds (default {DEFAULT_WEB_WRITE_TIMEOUT_SECS})"
        )
    }

    pub fn inject_hostname_label(&self) -> bool {
        self.labels.contains(&ExporterLabel::Hostname)
    }

    pub fn inject_script_name_label(&self) -> bool {
        self.labels.contains(&ExporterLabel::ScriptName)
    }
}

impl ConfigError {
    fn new(message: String) -> Self {
        Self { message }
    }
}

fn next_string_value(
    args: &[OsString],
    index: &mut usize,
    flag: &str,
) -> Result<String, ConfigError> {
    *index += 1;
    args.get(*index)
        .and_then(|value| value.to_str())
        .map(|value| {
            *index += 1;
            value.to_string()
        })
        .ok_or_else(|| ConfigError::new(format!("missing value for flag: {flag}")))
}

fn next_u64_value(args: &[OsString], index: &mut usize, flag: &str) -> Result<u64, ConfigError> {
    let value = next_string_value(args, index, flag)?;
    value
        .parse::<u64>()
        .map_err(|_| ConfigError::new(format!("invalid integer for flag {flag}: {value}")))
}

fn next_usize_value(
    args: &[OsString],
    index: &mut usize,
    flag: &str,
) -> Result<usize, ConfigError> {
    let value = next_string_value(args, index, flag)?;
    value
        .parse::<usize>()
        .map_err(|_| ConfigError::new(format!("invalid integer for flag {flag}: {value}")))
}

fn parse_labels(value: &str) -> Result<Vec<ExporterLabel>, ConfigError> {
    if value.trim().is_empty() {
        return Ok(Vec::new());
    }

    let mut labels = Vec::new();
    for token in value.split(',') {
        let token = token.trim();
        let label = ExporterLabel::from_token(token).ok_or_else(|| {
            ConfigError::new(format!(
                "unsupported label {token}; supported labels: exporter_hostname, exporter_script_name"
            ))
        })?;
        if !labels.contains(&label) {
            labels.push(label);
        }
    }
    Ok(labels)
}

fn system_hostname() -> Result<String, ConfigError> {
    let mut buffer = [0u8; 256];
    let result = unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) };
    if result != 0 {
        return Err(ConfigError::new(
            "failed to resolve system hostname".to_string(),
        ));
    }

    let len = buffer
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(buffer.len());
    String::from_utf8(buffer[..len].to_vec())
        .map_err(|_| ConfigError::new("system hostname is not valid UTF-8".to_string()))
}

#[cfg(test)]
mod tests {
    use super::{Config, ParseResult};
    use std::ffi::OsString;

    #[test]
    fn parses_defaults() {
        let args = vec![OsString::from("./bash-exporter")];
        let result = Config::parse_args(args).unwrap();
        let config = match result {
            ParseResult::Config(config) => config,
            ParseResult::Help(_) => panic!("unexpected help result"),
        };

        assert_eq!(config.interval.as_secs(), 300);
        assert_eq!(config.timeout.as_secs(), 300);
        assert_eq!(config.listen_address, "localhost:9300");
        assert_eq!(config.web_write_timeout.as_secs(), 10);
        assert_eq!(config.max_stdout_bytes, 5 * 1024 * 1024);
        assert!(config.inject_hostname_label());
        assert!(config.inject_script_name_label());
    }

    #[test]
    fn parses_single_dash_flags() {
        let args = vec![
            OsString::from("./bash-exporter"),
            OsString::from("-debug"),
            OsString::from("-interval"),
            OsString::from("15"),
            OsString::from("-timeout"),
            OsString::from("20"),
            OsString::from("-labels"),
            OsString::from("exporter_hostname"),
            OsString::from("-max-stdout-bytes"),
            OsString::from("4096"),
            OsString::from("-web.write-timeout"),
            OsString::from("12"),
        ];
        let result = Config::parse_args(args).unwrap();
        let config = match result {
            ParseResult::Config(config) => config,
            ParseResult::Help(_) => panic!("unexpected help result"),
        };

        assert!(config.debug);
        assert_eq!(config.interval.as_secs(), 15);
        assert_eq!(config.timeout.as_secs(), 20);
        assert_eq!(config.max_stdout_bytes, 4096);
        assert_eq!(config.web_write_timeout.as_secs(), 12);
        assert!(config.inject_hostname_label());
        assert!(!config.inject_script_name_label());
    }
}
