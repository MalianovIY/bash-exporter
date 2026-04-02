use crate::model::{FamilyMeta, RenderInput, ScriptState};
use std::collections::BTreeMap;

pub fn render_metrics(input: &RenderInput) -> String {
    let mut output = String::new();

    render_global_internal_metrics(&mut output, input);
    render_script_internal_metrics(&mut output, input);
    render_user_metrics(&mut output, input);

    output
}

fn render_global_internal_metrics(output: &mut String, input: &RenderInput) {
    render_internal_family_header(
        output,
        "bash_exporter_up",
        Some("gauge"),
        Some("bash exporter process health"),
    );
    render_sample(
        output,
        "bash_exporter_up",
        &[("exporter_hostname", input.hostname.as_str())],
        "1",
    );

    render_internal_family_header(
        output,
        "bash_exporter_scripts_discovered",
        Some("gauge"),
        Some("currently tracked scripts"),
    );
    render_sample(
        output,
        "bash_exporter_scripts_discovered",
        &[("exporter_hostname", input.hostname.as_str())],
        &input.scripts.len().to_string(),
    );

    render_internal_family_header(
        output,
        "bash_exporter_skipped_samples_total",
        Some("counter"),
        Some("total skipped user samples"),
    );
    render_sample(
        output,
        "bash_exporter_skipped_samples_total",
        &[("exporter_hostname", input.hostname.as_str())],
        &input.global_skipped_samples_total.to_string(),
    );
}

fn render_script_internal_metrics(output: &mut String, input: &RenderInput) {
    render_internal_family_header(
        output,
        "bash_exporter_script_running",
        Some("gauge"),
        Some("script execution currently running"),
    );
    render_internal_family_header(
        output,
        "bash_exporter_script_up",
        Some("gauge"),
        Some("1 if last completed execution succeeded"),
    );
    render_internal_family_header(
        output,
        "bash_exporter_script_duration_seconds",
        Some("gauge"),
        Some("duration of last completed execution"),
    );
    render_internal_family_header(
        output,
        "bash_exporter_script_last_start_unixtime",
        Some("gauge"),
        Some("unix timestamp of last script start"),
    );
    render_internal_family_header(
        output,
        "bash_exporter_script_last_success_unixtime",
        Some("gauge"),
        Some("unix timestamp of last successful completion"),
    );
    render_internal_family_header(
        output,
        "bash_exporter_script_metrics_emitted",
        Some("gauge"),
        Some("number of currently published user samples from last successful parse"),
    );
    render_internal_family_header(
        output,
        "bash_exporter_script_schedule_skips_total",
        Some("counter"),
        Some("scheduler skips because script was still running"),
    );
    render_internal_family_header(
        output,
        "bash_exporter_script_exec_errors_total",
        Some("counter"),
        Some("script execution errors grouped by reason"),
    );

    let mut scripts = input.scripts.clone();
    scripts.sort_by(|left, right| left.script_name.cmp(&right.script_name));
    for script in &scripts {
        let base_labels = script_labels(input, script);

        render_sample(
            output,
            "bash_exporter_script_running",
            &base_labels,
            if script.running { "1" } else { "0" },
        );

        if script.has_completed {
            render_sample(
                output,
                "bash_exporter_script_up",
                &base_labels,
                if script.last_completed_successful {
                    "1"
                } else {
                    "0"
                },
            );
        }

        if let Some(duration) = script.last_duration_seconds {
            render_sample(
                output,
                "bash_exporter_script_duration_seconds",
                &base_labels,
                &duration.to_string(),
            );
        }

        if let Some(timestamp) = script.last_start_epoch {
            render_sample(
                output,
                "bash_exporter_script_last_start_unixtime",
                &base_labels,
                &timestamp.to_string(),
            );
        }

        if let Some(timestamp) = script.last_success_epoch {
            render_sample(
                output,
                "bash_exporter_script_last_success_unixtime",
                &base_labels,
                &timestamp.to_string(),
            );
        }

        render_sample(
            output,
            "bash_exporter_script_metrics_emitted",
            &base_labels,
            &script.last_metrics_emitted.to_string(),
        );

        for (reason, count) in &script.schedule_skip_counters {
            let mut labels = base_labels.clone();
            labels.push(("reason", reason.as_str()));
            render_sample(
                output,
                "bash_exporter_script_schedule_skips_total",
                &labels,
                &count.to_string(),
            );
        }

        for (reason, count) in &script.exec_error_counters {
            let mut labels = base_labels.clone();
            labels.push(("reason", reason.as_str()));
            render_sample(
                output,
                "bash_exporter_script_exec_errors_total",
                &labels,
                &count.to_string(),
            );
        }
    }
}

fn render_user_metrics(output: &mut String, input: &RenderInput) {
    let mut families: BTreeMap<String, Vec<_>> = BTreeMap::new();
    for script in &input.scripts {
        if let Some(snapshot) = &script.last_successful_parsed_snapshot {
            for sample in &snapshot.samples {
                families
                    .entry(sample.metric_name.clone())
                    .or_default()
                    .push(sample.clone());
            }
        }
    }

    for (family_name, mut samples) in families {
        if let Some(meta) = input.families.get(&family_name) {
            render_family_header(output, &family_name, meta);
        }
        samples.sort_by(|left, right| left.fingerprint.cmp(&right.fingerprint));
        for sample in &samples {
            let labels: Vec<_> = sample
                .labels
                .iter()
                .map(|(key, value)| (key.as_str(), value.as_str()))
                .collect();
            render_sample(output, &sample.metric_name, &labels, &sample.value_repr);
        }
    }
}

fn render_internal_family_header(
    output: &mut String,
    family_name: &str,
    metric_type: Option<&str>,
    help: Option<&str>,
) {
    if let Some(help) = help {
        output.push_str("# HELP ");
        output.push_str(family_name);
        output.push(' ');
        output.push_str(&escape_help(help));
        output.push('\n');
    }
    if let Some(metric_type) = metric_type {
        output.push_str("# TYPE ");
        output.push_str(family_name);
        output.push(' ');
        output.push_str(metric_type);
        output.push('\n');
    }
}

fn render_family_header(output: &mut String, family_name: &str, meta: &FamilyMeta) {
    if let Some(help) = &meta.help {
        output.push_str("# HELP ");
        output.push_str(family_name);
        output.push(' ');
        output.push_str(&escape_help(help));
        output.push('\n');
    }
    if let Some(metric_type) = &meta.metric_type {
        output.push_str("# TYPE ");
        output.push_str(family_name);
        output.push(' ');
        output.push_str(metric_type.as_str());
        output.push('\n');
    }
}

fn render_sample(output: &mut String, metric_name: &str, labels: &[(&str, &str)], value: &str) {
    output.push_str(metric_name);
    if !labels.is_empty() {
        output.push('{');
        for (index, (key, label_value)) in labels.iter().enumerate() {
            if index > 0 {
                output.push(',');
            }
            output.push_str(key);
            output.push_str("=\"");
            output.push_str(&escape_label_value(label_value));
            output.push('"');
        }
        output.push('}');
    }
    output.push(' ');
    output.push_str(value);
    output.push('\n');
}

fn script_labels<'a>(input: &'a RenderInput, script: &'a ScriptState) -> Vec<(&'a str, &'a str)> {
    vec![
        ("exporter_hostname", input.hostname.as_str()),
        ("exporter_script_name", script.script_name.as_str()),
    ]
}

fn escape_help(value: &str) -> String {
    value.replace('\\', r"\\").replace('\n', r"\n")
}

fn escape_label_value(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for char in value.chars() {
        match char {
            '\\' => escaped.push_str(r"\\"),
            '"' => escaped.push_str("\\\""),
            '\n' => escaped.push_str(r"\n"),
            _ => escaped.push(char),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::render_metrics;
    use crate::model::{
        AppState, FamilyMeta, MetricType, ParsedSnapshot, RenderInput, ScriptState,
    };
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    #[test]
    fn renders_internal_and_user_metrics() {
        let mut state = AppState::default();
        state.families.insert(
            "demo_metric".to_string(),
            FamilyMeta {
                metric_type: Some(MetricType::Gauge),
                help: Some("demo help".to_string()),
                first_seen_script: "sample.sh".to_string(),
            },
        );

        let sample = crate::model::NormalizedSample {
            metric_name: "demo_metric".to_string(),
            labels: BTreeMap::from([
                ("exporter_hostname".to_string(), "node1".to_string()),
                ("exporter_script_name".to_string(), "sample.sh".to_string()),
                ("value".to_string(), "x\"y".to_string()),
            ]),
            value_repr: "1".to_string(),
            metric_type: Some(MetricType::Gauge),
            help: Some("demo help".to_string()),
            fingerprint: "demo".to_string(),
        };

        let mut script =
            ScriptState::new("sample.sh".to_string(), PathBuf::from("/tmp/sample.sh"), 0);
        script.has_completed = true;
        script.last_completed_successful = true;
        script.last_metrics_emitted = 1;
        script.last_successful_parsed_snapshot = Some(ParsedSnapshot::from_samples(vec![sample]));

        let input = RenderInput {
            hostname: "node1".to_string(),
            scripts: vec![script],
            families: state.families,
            global_skipped_samples_total: 2,
            generation: 1,
        };

        let rendered = render_metrics(&input);
        assert!(rendered.contains("bash_exporter_up{exporter_hostname=\"node1\"} 1"));
        assert!(rendered.contains("# TYPE demo_metric gauge"));
        assert!(rendered.contains("value=\"x\\\"y\""));
    }
}
