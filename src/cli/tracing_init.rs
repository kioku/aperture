//! Tracing/logging initialization for the CLI.

use std::{collections::BTreeSet, sync::Mutex};
use tracing_subscriber::EnvFilter;

// One invocation per process. Keep only static warning codes, never trace
// fields, which may contain URLs or user input. Repeated retries coalesce.
static WARNINGS: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());

fn record_warning(code: &'static str) {
    if let Ok(mut warnings) = WARNINGS.lock() {
        warnings.insert(code);
    }
}

pub(crate) fn take_warnings() -> BTreeSet<&'static str> {
    WARNINGS
        .lock()
        .map(|mut codes| std::mem::take(&mut *codes))
        .unwrap_or_default()
}

struct JsonWarnings;

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for JsonWarnings {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        if let Some(code) = event.metadata().name().strip_prefix("aperture.") {
            record_warning(code);
        }
    }
}

/// Wrapper type to write logs to file or stderr.
struct FileOrStderr {
    file: Option<std::fs::File>,
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for FileOrStderr {
    type Writer = Box<dyn std::io::Write + 'a>;

    fn make_writer(&'a self) -> Self::Writer {
        match &self.file {
            Some(file) => Box::new(file),
            None => Box::new(std::io::stderr()),
        }
    }
}

fn resolve_log_level(verbosity: u8) -> String {
    if verbosity > 0 {
        return match verbosity {
            1 => "debug".to_string(),
            _ => "trace".to_string(),
        };
    }

    std::env::var("APERTURE_LOG").unwrap_or_else(|_| "warn".to_string())
}

fn resolve_log_format() -> String {
    std::env::var("APERTURE_LOG_FORMAT").map_or_else(|_| "text".to_string(), |s| s.to_lowercase())
}

fn resolve_writer(json_errors: bool) -> FileOrStderr {
    use std::fs::OpenOptions;

    std::env::var("APERTURE_LOG_FILE").ok().map_or_else(
        || FileOrStderr { file: None },
        |path| match OpenOptions::new().create(true).append(true).open(&path) {
            Ok(file) => FileOrStderr { file: Some(file) },
            Err(_) if json_errors => {
                record_warning("log_file_unavailable");
                FileOrStderr { file: None }
            }
            Err(e) => {
                // Tracing is not yet initialized; eprintln! is the only output channel available.
                // ast-grep-ignore: no-println
                eprintln!("Warning: Could not open log file '{path}': {e}. Using stderr.");
                FileOrStderr { file: None }
            }
        },
    )
}

fn diagnostic_registry(
    env_filter: EnvFilter,
) -> impl tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a> {
    use tracing_subscriber::layer::SubscriberExt;
    // Dependency transport events expose raw proxy/origin hosts, bypass lists
    // and protocol data outside the executor's omission boundary. Apply this
    // independently of user level directives, including explicit target levels.
    tracing_subscriber::registry()
        .with(env_filter)
        .with(tracing_subscriber::filter::filter_fn(|metadata| {
            matches!(
                metadata.target().split("::").next(),
                Some("aperture" | "aperture_cli")
            )
        }))
}

fn init_json_subscriber(env_filter: EnvFilter, writer: FileOrStderr) {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;

    let json_layer = tracing_subscriber::fmt::layer()
        .json()
        .with_span_list(false)
        .with_target(true)
        .with_thread_ids(false)
        .with_line_number(true)
        .with_writer(writer);
    diagnostic_registry(env_filter).with(json_layer).init();
}

fn init_text_subscriber(env_filter: EnvFilter, writer: FileOrStderr) {
    use tracing_subscriber::fmt::format::FmtSpan;
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;

    let fmt_layer = tracing_subscriber::fmt::layer()
        .pretty()
        .with_span_events(FmtSpan::CLOSE)
        .with_target(false)
        .with_thread_ids(false)
        .with_line_number(false)
        .with_writer(writer);
    diagnostic_registry(env_filter).with(fmt_layer).init();
}

/// Initialize tracing-subscriber for request/response logging.
pub fn init_tracing(verbosity: u8) {
    init_cli_tracing(verbosity, false);
}

/// Reserve stderr for a single structured document in JSON error mode.
pub fn init_cli_tracing(verbosity: u8, json_errors: bool) {
    let log_level_str = resolve_log_level(verbosity);
    let env_filter = EnvFilter::try_new(&log_level_str)
        .or_else(|_| EnvFilter::try_new("error"))
        .unwrap_or_else(|_| EnvFilter::new("error"));

    let log_format = resolve_log_format();
    match log_format.as_str() {
        "json" | "text" => {}
        _ if json_errors => record_warning("invalid_log_format"),
        _ => {
            // ast-grep-ignore: no-println
            eprintln!(
                "Warning: Unrecognized APERTURE_LOG_FORMAT '{log_format}'. Valid values: 'json', 'text'. Using 'text'."
            );
        }
    }

    let writer = resolve_writer(json_errors);
    if json_errors && writer.file.is_none() {
        use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
        diagnostic_registry(env_filter).with(JsonWarnings).init();
        return;
    }
    match log_format.as_str() {
        "json" => init_json_subscriber(env_filter, writer),
        _ => init_text_subscriber(env_filter, writer),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tracing_subscriber::layer::SubscriberExt;

    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for Capture {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Capture {
        type Writer = Self;
        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    #[test]
    fn cli_trace_omits_dependency_routes_even_with_explicit_directives() {
        let capture = Capture::default();
        let subscriber =
            diagnostic_registry(EnvFilter::new("trace,reqwest=trace,hyper_util=trace")).with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(capture.clone()),
            );
        tracing::subscriber::with_default(subscriber, || {
            tracing::debug!(target: "reqwest::connect", "proxy http://localhost:8080/secret");
            tracing::trace!(target: "hyper_util::client::pool", "route secret.example");
            tracing::warn!(target: "rustls::connection", "reflected-secret");
            tracing::debug!(target: "aperture_rogue::transport", "prefix-secret");
            tracing::debug!(target: "aperture::executor", source = "cli", "Proxy configuration selected");
            tracing::info!(target: "aperture_cli::spec", "spec parsed");
        });
        let output = String::from_utf8(capture.0.lock().unwrap().clone()).unwrap();
        assert!(!output.contains("localhost"), "{output}");
        assert!(!output.contains("secret"), "{output}");
        assert!(output.contains("Proxy configuration selected"));
        assert!(output.contains("spec parsed"));
    }
}
