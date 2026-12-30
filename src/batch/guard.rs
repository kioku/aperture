//! Compile strict dependency objects to ordinary graph edges plus response checks.
use super::BatchProcessor;
use crate::error::Error;
use serde_json::Value;
use std::collections::HashMap;

pub(super) const FAILED: &str = "Batch dependency condition failed";

pub type Guards = HashMap<String, Vec<Guard>>;

pub struct Guard {
    target: usize,
    path: String,
    expected: Value,
}

pub(super) fn valid_pointer(path: &str) -> bool {
    (path.is_empty() || path.starts_with('/'))
        && path
            .split('~')
            .skip(1)
            .all(|part| part.starts_with(['0', '1']))
}

fn invalid(target: usize) -> Error {
    Error::validation_error(format!(
        "Invalid dependency at operations[{target}]. Expected an ID or id, JSON Pointer path and scalar equals"
    ))
}

fn decode(edge: &serde_yaml::Value, target: usize) -> Result<(String, Guard), Error> {
    let Some(fields) = edge.as_mapping() else {
        return Err(invalid(target));
    };
    let (Some(id), Some(path), Some(value)) = (
        edge["id"].as_str(),
        edge["path"].as_str(),
        fields.get("equals"),
    ) else {
        return Err(invalid(target));
    };
    if fields.len() != 3 || !valid_pointer(path) {
        return Err(invalid(target));
    }
    let expected = match value {
        serde_yaml::Value::Null => Value::Null,
        serde_yaml::Value::Bool(b) => Value::Bool(*b),
        serde_yaml::Value::Number(n) => n
            .to_string()
            .parse::<serde_json::Number>()
            .map(Value::Number)
            .map_err(|_| invalid(target))?,
        serde_yaml::Value::String(s) => Value::String(s.clone()),
        _ => return Err(invalid(target)),
    };
    Ok((
        id.to_owned(),
        Guard {
            target,
            path: path.to_owned(),
            expected,
        },
    ))
}

pub(super) fn extract(
    entry: &mut serde_yaml::Value,
    target: usize,
    guards: &mut Guards,
) -> Result<(), Error> {
    let Some(edges) = entry
        .get_mut("depends_on")
        .and_then(serde_yaml::Value::as_sequence_mut)
    else {
        return Ok(());
    };
    for edge in edges.iter_mut().filter(|e| !e.is_string()) {
        let (id, guard) = decode(edge, target)?;
        *edge = serde_yaml::Value::String(id.clone());
        guards.entry(id).or_default().push(guard);
    }
    Ok(())
}

impl BatchProcessor {
    pub(super) fn disable_guard_cache(&self, operations: &mut [super::BatchOperation]) {
        if self.guards.is_empty() {
            return;
        }
        for op in operations {
            if op
                .id
                .as_ref()
                .is_some_and(|id| self.guards.contains_key(id))
            {
                op.use_cache = Some(false);
            }
        }
    }

    pub(super) fn check_guards(&self, source: &str, body: Option<&str>) {
        let Some(checks) = self.guards.get(source) else {
            return;
        };
        // One decoded value per producer, released with the summary response.
        let json = body.and_then(|s| crate::response_json::parse_optional(s).ok().flatten());
        for check in checks {
            let actual = json.as_ref().and_then(|v| v.pointer(&check.path));
            if actual != Some(&check.expected) {
                let _ = self.receipts[check.target].blocked.set(());
            }
        }
    }

    pub(super) fn blocked(&self, index: usize) -> bool {
        self.receipts
            .get(index)
            .is_some_and(|r| r.blocked.get().is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::batch::{BatchConfig, BatchFile};

    #[test]
    fn yaml_guards_bypass_cache_only_for_the_source() {
        let mut doc: serde_yaml::Value = serde_yaml::from_str(
            r"
operations:
  - {id: inspect, args: [items, inspect], use_cache: true}
  - id: apply
    args: [items, apply]
    use_cache: true
    depends_on: [{id: inspect, path: /ready, equals: true}]
",
        )
        .unwrap();
        let mut processor = BatchProcessor::new(BatchConfig::default());
        extract(&mut doc["operations"][1], 1, &mut processor.guards).unwrap();
        let mut file: BatchFile = serde_yaml::from_value(doc).unwrap();
        processor.disable_guard_cache(&mut file.operations);
        assert_eq!(file.operations[0].use_cache, Some(false));
        assert_eq!(file.operations[1].use_cache, Some(true));
        assert_eq!(processor.guards["inspect"][0].expected, Value::Bool(true));
    }
}
