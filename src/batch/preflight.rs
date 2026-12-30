//! Strict CLI plans and the shared legacy CLI/SDK batch file contract.
use super::{guard, BatchFile, BatchOperation, BatchProcessor, Projection};
use crate::error::Error;
use serde::Deserialize;
use serde_yaml::Value;
use std::path::Path;

const FIELDS: &[&str] = &[
    "id",
    "args",
    "description",
    "headers",
    "use_cache",
    "retry",
    "retry_delay",
    "retry_max_delay",
    "force_retry",
    "capture",
    "capture_append",
    "depends_on",
    "body_file",
    "body",
    "wait",
    "foreach",
];

fn check_fields(value: &Value, allowed: &[&str], location: &str) -> Result<(), Error> {
    let Some(map) = value.as_mapping() else {
        return Err(Error::validation_error(format!(
            "Expected mapping at {location}"
        )));
    };
    for key in map.keys() {
        if !key.as_str().is_some_and(|s| allowed.contains(&s)) {
            return Err(Error::validation_error(format!(
                "Unknown field at {location}. Check the batch schema"
            )));
        }
    }
    Ok(())
}

fn check_metadata(metadata: &Value) -> Result<(), Error> {
    if metadata.is_null() {
        return Ok(());
    }
    check_fields(
        metadata,
        &["name", "description", "version", "defaults"],
        "metadata",
    )?;
    if !metadata["defaults"].is_null() {
        check_fields(
            &metadata["defaults"],
            &["headers", "use_cache"],
            "metadata.defaults",
        )?;
    }
    Ok(())
}

fn parse(content: &str) -> Result<(BatchFile, guard::Guards, Projection), Error> {
    // Mapping rejects duplicate keys in both formats, including repeated dependencies.
    let mut doc: Value = serde_json::from_str(content)
        .or_else(|_| serde_yaml::from_str(content))
        .map_err(|_| Error::validation_error("Invalid strict batch or duplicate field"))?;
    check_fields(&doc, &["operations", "metadata", "outputs"], "batch")?;
    check_metadata(&doc["metadata"])?;
    let mut guards = guard::Guards::new();
    let entries = doc
        .get_mut("operations")
        .and_then(Value::as_sequence_mut)
        .ok_or_else(|| Error::validation_error("Expected operations array"))?;
    for (index, entry) in entries.iter_mut().enumerate() {
        check_fields(entry, FIELDS, &format!("operations[{index}]"))?;
        guard::extract(entry, index, &mut guards)?;
    }
    let mut file = strict_file(&doc)?;
    let projection = Projection::from_document(&doc, &mut file)?;
    Ok((file, guards, projection))
}

fn strict_file(doc: &Value) -> Result<BatchFile, Error> {
    let mut file = BatchFile::deserialize(doc)
        .map_err(|_| Error::validation_error("Invalid strict batch field type or missing args"))?;
    for (index, operation) in file.operations.iter_mut().enumerate() {
        bind_values(&mut operation.args, index)?;
    }
    Ok(file)
}

// Keep capture values in the same clap argument through both parses. In
// particular, a boolean accepts a missing value, so a separate token that
// happens to look like an option could otherwise change the command shape.
fn bind_values(args: &mut Vec<String>, index: usize) -> Result<(), Error> {
    let mut bound: Vec<String> = Vec::with_capacity(args.len());
    for arg in std::mem::take(args) {
        let separate = arg.split_once("{{").is_some_and(|(prefix, _)| {
            !(prefix.starts_with("-H") || (prefix.starts_with("--") && prefix.contains('=')))
        });
        if !separate {
            bound.push(arg);
            continue;
        }
        let flag = bound.last_mut().filter(|previous| {
            previous.as_str() == "-H"
                || (previous.starts_with("--") && previous.len() > 2 && !previous.contains('='))
        });
        let Some(flag) = flag.filter(|_| !arg.starts_with('-')) else {
            return Err(Error::validation_error(format!(
                "Expected a fixed option for a capture at operations[{index}]"
            )));
        };
        flag.push('=');
        flag.push_str(&arg);
    }
    *args = bound;
    Ok(())
}

pub(super) fn legacy_document(content: &str) -> Result<Value, Error> {
    let invalid = || Error::validation_error("Failed to parse batch file as JSON or YAML");
    let doc: Value = serde_json::from_str(content)
        .or_else(|_| serde_yaml::from_str(content))
        .map_err(|_| invalid())?;
    let extensions = doc["operations"].as_sequence().is_some_and(|operations| {
        operations.iter().any(|op| {
            ["body", "wait", "foreach"]
                .iter()
                .any(|key| op.get(*key).is_some())
                || op["depends_on"]
                    .as_sequence()
                    .is_some_and(|edges| edges.iter().any(Value::is_mapping))
        })
    });
    if extensions || doc.get("outputs").is_some() {
        return Err(Error::validation_error(
            "Use the CLI with --batch-strict for body, wait, foreach, guarded dependencies and outputs",
        ));
    }
    Ok(doc)
}

fn legacy(content: &str) -> Result<BatchFile, Error> {
    serde_yaml::from_value(legacy_document(content)?)
        .map_err(|_| Error::validation_error("Failed to parse batch file as JSON or YAML"))
}

fn competing_input(op: &BatchOperation) -> bool {
    let conflicts = |path: &str| path == "-" || path.contains("{{");
    op.body_file.as_deref().is_some_and(conflicts)
        || op
            .args
            .windows(2)
            .any(|pair| pair[0] == "--body-file" && conflicts(&pair[1]))
        || op
            .args
            .iter()
            .any(|arg| arg.strip_prefix("--body-file=").is_some_and(conflicts))
}

fn read_stdin() -> Result<String, Error> {
    use std::io::{IsTerminal, Read};
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Err(Error::validation_error(
            "Pipe JSON or YAML to --batch-file -",
        ));
    }
    let mut text = String::new();
    stdin
        .lock()
        .read_to_string(&mut text)
        .map_err(|_| Error::io_error("Unable to read batch from stdin"))?;
    Ok(text)
}

pub async fn load(
    path: &Path,
    strict: bool,
) -> Result<(BatchFile, guard::Guards, Projection), Error> {
    let piped = path == Path::new("-");
    let content = if piped {
        read_stdin()?
    } else {
        tokio::fs::read_to_string(path)
            .await
            .map_err(|_| Error::io_error("Unable to read batch file"))?
    };
    let plan = if strict {
        parse(&content)?
    } else {
        let file = legacy(&content)?;
        (file, guard::Guards::new(), Projection::default())
    };
    check_defaults(&plan.0)?;
    if piped && plan.0.operations.iter().any(competing_input) {
        return Err(Error::validation_error("With --batch-file - use inline bodies or fixed body file paths. Stdin is already consumed"));
    }
    Ok(plan)
}

pub fn reject_discovery(args: &[String]) -> Result<(), Error> {
    if args.iter().any(|arg| {
        matches!(
            arg.split('=').next(),
            Some("--show-examples" | "--describe-json")
        )
    }) {
        return Err(Error::validation_error(
            "Use --show-examples or --describe-json separately from batch execution",
        ));
    }
    Ok(())
}

pub(super) fn check_execution(batch: &BatchFile) -> Result<(), Error> {
    check_defaults(batch)?;
    for op in &batch.operations {
        reject_discovery(&op.args)?;
    }
    Ok(())
}

pub(super) fn check_defaults(batch: &BatchFile) -> Result<(), Error> {
    let defaults = batch
        .metadata
        .as_ref()
        .and_then(|meta| meta.defaults.as_ref());
    if defaults.is_some_and(|d| {
        d.headers
            .keys()
            .any(|k| k.eq_ignore_ascii_case("idempotency-key"))
    }) {
        return Err(Error::validation_error(
            "Set Idempotency-Key on individual writes, outside metadata.defaults.headers",
        ));
    }
    Ok(())
}

pub fn check_filters(batch: &BatchFile, summary: Option<&str>) -> Result<(), Error> {
    let mut seen = std::collections::HashSet::new();
    let mut valid =
        |filter| !seen.insert(filter) || crate::engine::executor::valid_batch_filter(filter);
    if summary.is_some_and(|filter| !valid(filter)) {
        return Err(Error::validation_error(
            "Invalid or unsupported batch summary filter. Check --describe-json --jq .batch",
        ));
    }
    for (index, op) in batch.operations.iter().enumerate() {
        let filters = op
            .capture
            .iter()
            .chain(&op.capture_append)
            .flat_map(|map| map.values());
        if filters.into_iter().any(|filter| !valid(filter.as_str())) {
            return Err(Error::validation_error(format!("Invalid or unsupported capture filter at operations[{index}]. Check --describe-json --jq .batch")));
        }
    }
    Ok(())
}

// Parse the command shape without translating matches into a request. Translation
// can read body files, consume stdin or require values from earlier responses.
pub(super) fn command(
    spec: &crate::cache::models::CachedSpec,
    op: &BatchOperation,
) -> Result<clap::ArgMatches, Error> {
    let extra = super::batch_body_file_arguments(op);
    let parsed = super::batch_operation_matches(spec, op, &extra);
    if parsed.is_ok() || !op.args.iter().any(|arg| arg.contains("{{")) {
        return parsed;
    }
    // A boolean option cannot parse an unresolved capture. Check the grammar
    // using a boolean value and leave validation of the real value to execution.
    let mut sample = op.clone();
    for arg in &mut sample.args {
        if let Some((flag, _)) = arg
            .split_once('=')
            .filter(|(flag, value)| flag.starts_with("--") && value.starts_with("{{"))
        {
            *arg = format!("{flag}=true");
        }
    }
    super::batch_operation_matches(spec, &sample, &extra)
}

pub(super) fn validate(
    spec: &crate::cache::models::CachedSpec,
    operations: &[BatchOperation],
) -> Result<(), Error> {
    let providers = super::graph::capture_providers(operations);
    let mut checked = std::collections::HashSet::new();
    for (index, operation) in operations.iter().enumerate() {
        BatchProcessor::validate_batch_body_file_args(operation)?;
        if !operation.headers.is_empty() || checked.insert((&operation.args, &operation.body_file))
        {
            command(spec,operation).map_err(|_| Error::validation_error(format!(
                "Invalid command or arguments at operations[{index}]. Check the operation and flags with --describe-json"
            )))?;
        }
        let unresolved = super::graph::references(operation).any(|name| {
            providers
                .get(name)
                .is_none_or(|sources| sources == &[index])
        });
        if unresolved {
            return Err(Error::validation_error(format!(
                "Unresolved capture reference at operations[{index}]"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_all_mapping_levels_and_rejects_duplicate_fields() {
        for input in [
            "operations: []\nextra: false",
            "operations: []\nmetadata: {unknown: true}",
            "operations: []\nmetadata: {defaults: {header: {}}}",
            r#"{"operations":[{"args":[],"depends_on":["a"],"depends_on":[]}]}"#,
            "operations: [{args: [], extra: true}]",
        ] {
            assert!(parse(input).is_err(), "{input}");
        }
        assert!(parse("operations: [{id: first, args: [items, read]}]").is_ok());
    }
}
