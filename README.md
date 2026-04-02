# bash-exporter

`bash-exporter` runs `.sh` scripts from a directory, reads JSON from their `stdout`, and exposes the result as Prometheus metrics on `/metrics`.

The project is written in Rust with a simple blocking architecture:
- the HTTP server is separate from the collector;
- each script runs in its own child process;
- a slow or stuck script does not block other scripts;
- the exporter serves the last successful metrics snapshot for each script.

## Features

- runs all `*.sh` scripts from `-path`;
- accepts only JSON object or JSON array input from `stdout`;
- renders Prometheus text exposition format itself;
- exposes internal exporter metrics;
- supports `timeout`, `interval`, `prefix`, and `hostname`;
- reads `stdout` and `stderr` in parallel;
- limits `stdout` size and keeps a ring buffer for `stderr`;
- removes user metrics for a script after a failed run.

## Not supported in MVP

- Prometheus text format as script input;
- histograms and summaries;
- timestamps provided by scripts;
- arbitrary injected labels beyond `exporter_hostname` and `exporter_script_name`.

## Script output format

Each script must print:
- one JSON object;
- or a JSON array of objects.

Reserved fields:
- `__name__` — required metric name;
- `__value__` — required metric value;
- `__type__` — optional: `gauge`, `counter`, `untyped`;
- `__help__` — optional help string.

All other fields become labels.

Example:

```json
{
  "__name__": "test_metric",
  "__value__": 80,
  "__type__": "gauge",
  "__help__": "Example metric",
  "job": "test_job",
  "host": "localhost"
}
```

An array example is available in [script_example/example_script_2.sh](script_example/example_script_2.sh).

Validation rules:
- `__value__` accepts only finite JSON numbers;
- `null` in `__value__` is skipped and counted in internal skipped counters;
- label values may be `string | number | boolean | null`;
- `null` in label fields becomes `""`;
- object or array label values make the sample invalid;
- exporter labels override values coming from the script on collision.

## How scripts are executed

- command: `/bin/bash --noprofile --norc <script_path>`;
- `cwd` is the script directory;
- child processes receive only this environment allowlist:
  - `PATH`
  - `HOME`
  - `LANG`
  - `LC_ALL`
  - `LC_CTYPE`
  - `TZ`
- each script runs in its own process group;
- `stdout` and `stderr` are read in parallel;
- `stderr` alone does not make the run fail if `exit code = 0` and `stdout` is valid.

Default limits:
- `stdout`: `5 MiB`
- `stderr` ring buffer: `64 KiB`

HTTP behavior:
- `/metrics` response write timeout: `10s`

If `stdout` exceeds the limit:
- the run is marked as `stdout_too_large`;
- the process group is killed;
- user metrics for that script are removed;
- the internal execution error counter is increased.

## CLI

```text
./bash-exporter --help
Usage of ./bash-exporter:
  -debug
        Debug log level
  -hostname string
        hostname label value; if empty, use system hostname
  -interval int
        Interval for metrics collection in seconds (default 300)
  -labels string
        additional labels (default "exporter_hostname,exporter_script_name")
  -max-stdout-bytes int
        Maximum script stdout size in bytes (default 5242880)
  -path string
        path to directory with bash scripts (default "/scripts")
  -prefix string
        Prefix for metrics (default "")
  -timeout int
        Timeout for script execution in seconds (default = interval)
  -web.listen-address string
        Address on which to expose metrics (default "localhost:9300")
  -web.write-timeout int
        Write timeout for /metrics responses in seconds (default 10)
```

## Quick start

Run from source:

```bash
cargo run -- -path ./script_example -interval 30 -timeout 10 -web.listen-address 127.0.0.1:9300
```

Check metrics:

```bash
curl http://127.0.0.1:9300/metrics
```

If Prometheus scrapes from another host, listen on all interfaces:

```bash
cargo run -- -path ./script_example -web.listen-address 0.0.0.0:9300
```

## Build

Build locally:

```bash
cargo build --release
```

Run tests:

```bash
cargo test
```

## Example Prometheus scrape config

```yaml
scrape_configs:
  - job_name: bash-exporter
    static_configs:
      - targets:
          - your-hostname:9300
```

## Internal metrics

Main internal metrics:

- `bash_exporter_up`
- `bash_exporter_scripts_discovered`
- `bash_exporter_skipped_samples_total`
- `bash_exporter_script_running{exporter_script_name,exporter_hostname}`
- `bash_exporter_script_up{exporter_script_name,exporter_hostname}`
- `bash_exporter_script_duration_seconds{exporter_script_name,exporter_hostname}`
- `bash_exporter_script_last_start_unixtime{exporter_script_name,exporter_hostname}`
- `bash_exporter_script_last_success_unixtime{exporter_script_name,exporter_hostname}`
- `bash_exporter_script_metrics_emitted{exporter_script_name,exporter_hostname}`
- `bash_exporter_script_schedule_skips_total{exporter_script_name,exporter_hostname,reason}`
- `bash_exporter_script_exec_errors_total{exporter_script_name,exporter_hostname,reason}`

`bash_exporter_script_up` semantics:
- `1` if the last completed run succeeded;
- `0` if the last completed run failed;
- absent until the first completed run.

Reasons for `bash_exporter_script_exec_errors_total`:
- `spawn_failed`
- `timeout`
- `stdout_too_large`
- `non_zero_exit`
- `invalid_json`
- `invalid_root`

## Interval and timeout semantics

- by default `timeout = interval`;
- if `timeout > interval`, the exporter logs a warning and continues;
- if the next interval arrives while the previous run of the same script is still active, a second copy is not started;
- in that case `bash_exporter_script_schedule_skips_total{reason="still_running"}` increases;
- other scripts continue updating independently.

## Examples

Example input scripts:
- [example_script_1.sh](script_example/example_script_1.sh)
- [example_script_2.sh](script_example/example_script_2.sh)

Example JSON:
- [example_output_2.json](script_example/example_output_2.json)

## Notes and limitations

- the scripts directory is treated as trusted;
- the exporter does not validate counter monotonicity;
- `TYPE` and `HELP` are fixed when a metric family is first seen;
- if another script emits the same series `metric{same_labels}`, the policy is `first owner keeps`;
- if a script disappears from the directory, new runs are not scheduled, and its state and user metrics are removed after the current run finishes.
