use crate::config::Config;
use crate::model::{MetricType, NormalizedSample, ParsedSnapshot};
use serde_json::{Map, Number, Value};
use std::collections::{BTreeMap, HashSet};

pub struct ParseOutput {
    pub snapshot: ParsedSnapshot,
    pub skipped_samples: u64,
    pub warnings: Vec<String>,
}

#[derive(Debug)]
pub enum ParseFailure {
    InvalidJson(String),
    InvalidRoot,
}

pub fn parse_stdout(
    config: &Config,
    script_name: &str,
    stdout: &[u8],
) -> Result<ParseOutput, ParseFailure> {
    let root: Value = serde_json::from_slice(stdout)
        .map_err(|error| ParseFailure::InvalidJson(error.to_string()))?;

    let exporter_labels = exporter_labels(config, script_name);
    let mut warnings = Vec::new();
    let mut skipped_samples = 0u64;
    let mut seen = HashSet::new();
    let mut accepted = Vec::new();

    match root {
        Value::Object(object) => {
            if let Some(sample) = parse_object(
                &config.prefix,
                &exporter_labels,
                object,
                &mut seen,
                &mut warnings,
            ) {
                accepted.push(sample);
            } else {
                skipped_samples += 1;
            }
        }
        Value::Array(items) => {
            for item in items {
                match item {
                    Value::Object(object) => {
                        if let Some(sample) = parse_object(
                            &config.prefix,
                            &exporter_labels,
                            object,
                            &mut seen,
                            &mut warnings,
                        ) {
                            accepted.push(sample);
                        } else {
                            skipped_samples += 1;
                        }
                    }
                    _ => {
                        skipped_samples += 1;
                    }
                }
            }
        }
        _ => return Err(ParseFailure::InvalidRoot),
    }

    Ok(ParseOutput {
        snapshot: ParsedSnapshot::from_samples(accepted),
        skipped_samples,
        warnings,
    })
}

fn parse_object(
    prefix: &str,
    exporter_labels: &BTreeMap<String, String>,
    object: Map<String, Value>,
    seen: &mut HashSet<String>,
    warnings: &mut Vec<String>,
) -> Option<NormalizedSample> {
    let metric_name = object.get("__name__")?.as_str()?.to_string();
    let metric_name = format!("{prefix}{metric_name}");
    if !is_valid_metric_name(&metric_name) {
        return None;
    }

    let value_repr = match object.get("__value__") {
        Some(Value::Number(number)) => render_number(number)?,
        Some(Value::Null) => return None,
        _ => return None,
    };

    let metric_type = match object.get("__type__") {
        Some(Value::String(value)) => MetricType::parse(value),
        Some(Value::Null) | None => None,
        _ => return None,
    };
    if object.get("__type__").is_some() && metric_type.is_none() {
        return None;
    }

    let help = match object.get("__help__") {
        Some(Value::String(value)) => Some(value.to_string()),
        Some(Value::Null) | None => None,
        _ => return None,
    };

    let mut labels = BTreeMap::new();
    for (key, value) in object {
        if key.starts_with("__") {
            continue;
        }
        if !is_valid_label_name(&key) {
            return None;
        }
        let rendered = match render_label_value(&value) {
            Some(rendered) => rendered,
            None => return None,
        };
        labels.insert(key, rendered);
    }

    for (key, value) in exporter_labels {
        if labels.insert(key.clone(), value.clone()).is_some() {
            warnings.push(format!(
                "sample exporter label collision on {key}; exporter value overrides script value"
            ));
        }
    }

    let fingerprint = build_fingerprint(&metric_name, &labels);
    if !seen.insert(fingerprint.clone()) {
        return None;
    }

    Some(NormalizedSample {
        metric_name,
        labels,
        value_repr,
        metric_type,
        help,
        fingerprint,
    })
}

fn exporter_labels(config: &Config, script_name: &str) -> BTreeMap<String, String> {
    let mut labels = BTreeMap::new();
    if config.inject_hostname_label() {
        labels.insert("exporter_hostname".to_string(), config.hostname.clone());
    }
    if config.inject_script_name_label() {
        labels.insert("exporter_script_name".to_string(), script_name.to_string());
    }
    labels
}

fn render_number(number: &Number) -> Option<String> {
    if let Some(value) = number.as_f64() {
        if !value.is_finite() {
            return None;
        }
    }
    Some(number.to_string())
}

fn render_label_value(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.to_string()),
        Value::Number(number) => render_number(number),
        Value::Bool(value) => Some(value.to_string()),
        Value::Null => Some(String::new()),
        Value::Array(_) | Value::Object(_) => None,
    }
}

pub fn build_fingerprint(metric_name: &str, labels: &BTreeMap<String, String>) -> String {
    let mut fingerprint = String::from(metric_name);
    fingerprint.push('|');
    for (key, value) in labels {
        fingerprint.push_str(key);
        fingerprint.push('=');
        fingerprint.push_str(value);
        fingerprint.push('|');
    }
    fingerprint
}

pub fn is_valid_metric_name(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() || first == '_' || first == ':' => {}
        _ => return false,
    }
    chars.all(|char| char.is_ascii_alphanumeric() || char == '_' || char == ':')
}

pub fn is_valid_label_name(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() || first == '_' => {}
        _ => return false,
    }
    chars.all(|char| char.is_ascii_alphanumeric() || char == '_')
}

#[cfg(test)]
mod tests {
    use super::{ParseFailure, parse_stdout};
    use crate::config::{Config, ExporterLabel};
    use std::path::PathBuf;
    use std::time::Duration;

    fn config() -> Config {
        Config {
            debug: false,
            hostname: "node1".to_string(),
            interval: Duration::from_secs(300),
            labels: vec![ExporterLabel::Hostname, ExporterLabel::ScriptName],
            scripts_path: PathBuf::from("/scripts"),
            prefix: "demo_".to_string(),
            timeout: Duration::from_secs(300),
            listen_address: "localhost:9300".to_string(),
            web_write_timeout: Duration::from_secs(10),
            scheduler_tick: Duration::from_secs(1),
            max_stdout_bytes: 5 * 1024 * 1024,
            stderr_ring_bytes: 64 * 1024,
        }
    }

    #[test]
    fn parses_single_object() {
        let output = parse_stdout(
            &config(),
            "sample.sh",
            br#"{ "__name__": "metric", "__value__": 10, "host": "localhost" }"#,
        )
        .unwrap();

        assert_eq!(output.snapshot.samples.len(), 1);
        let sample = &output.snapshot.samples[0];
        assert_eq!(sample.metric_name, "demo_metric");
        assert_eq!(sample.labels.get("host").unwrap(), "localhost");
        assert_eq!(sample.labels.get("exporter_hostname").unwrap(), "node1");
        assert_eq!(
            sample.labels.get("exporter_script_name").unwrap(),
            "sample.sh"
        );
    }

    #[test]
    fn skips_null_and_invalid_label_object() {
        let output = parse_stdout(
            &config(),
            "sample.sh",
            br#"[
                { "__name__": "metric", "__value__": null, "host": "localhost" },
                { "__name__": "metric", "__value__": 1, "bad": {"nested": true} }
            ]"#,
        )
        .unwrap();

        assert_eq!(output.snapshot.samples.len(), 0);
        assert_eq!(output.skipped_samples, 2);
    }

    #[test]
    fn fails_on_invalid_root() {
        let output = parse_stdout(&config(), "sample.sh", br#""plain text""#);
        assert!(matches!(output, Err(ParseFailure::InvalidRoot)));
    }
}
