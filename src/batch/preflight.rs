//! Strict CLI files must fail before dispatch. Keep the public SDK parser permissive.
use super::{guard, BatchFile, BatchOperation, BatchProcessor};
use crate::error::Error;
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

fn parse(content: &str) -> Result<(BatchFile, guard::Guards), Error> {
    // Mapping rejects duplicate keys in both formats, including repeated dependencies.
    let mut doc: Value = serde_json::from_str(content)
        .or_else(|_| serde_yaml::from_str(content))
        .map_err(|_| Error::validation_error("Invalid strict batch or duplicate field"))?;
    check_fields(&doc, &["operations", "metadata"], "batch")?;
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
    serde_yaml::from_value(doc)
        .map(|file| (file, guards))
        .map_err(|_| Error::validation_error("Invalid strict batch field type or missing args"))
}

pub async fn load(path: &Path) -> Result<(BatchFile, guard::Guards), Error> {
    let content = tokio::fs::read_to_string(path)
        .await
        .map_err(|_| Error::io_error("Unable to read strict batch file"))?;
    parse(&content)
}

pub(super) fn validate(operations: &[BatchOperation]) -> Result<(), Error> {
    let providers = super::graph::capture_providers(operations);
    for (index, operation) in operations.iter().enumerate() {
        BatchProcessor::validate_batch_body_file_args(operation)?;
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
