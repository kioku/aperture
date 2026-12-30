//! Strict CLI extensions. Existing argument interpolation remains textual.
use super::{graph, BatchFile, BatchOperation};
use crate::error::Error;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Default)]
pub struct Projection {
    pub(super) reads: std::sync::Arc<super::repeat::Reads>,
    outputs: HashSet<String>,
    bodies: HashMap<String, Value>,
    pub(super) needed: HashSet<String>,
    pub result: OnceLock<Value>,
}

fn invalid_body() -> Error {
    Error::validation_error(
        "Use one JSON body with whole-value {{name}} references and no body flags or body_file",
    )
}

fn variable(text: &str) -> Result<Option<&str>, Error> {
    if !text.contains("{{") {
        return Ok(None);
    }
    text.strip_prefix("{{")
        .and_then(|s| s.strip_suffix("}}"))
        .filter(|s| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
        })
        .map(Some)
        .ok_or_else(invalid_body)
}

// Visit only the authored template. Never interpret captured text a second time.
fn visit(
    value: &mut Value,
    replace: &mut impl FnMut(&str) -> Result<Option<Value>, Error>,
) -> Result<(), Error> {
    match value {
        Value::Array(values) => return values.iter_mut().try_for_each(|v| visit(v, replace)),
        Value::Object(map) => {
            if map.keys().any(|key| key.contains("{{")) {
                return Err(invalid_body());
            }
            return map.values_mut().try_for_each(|v| visit(v, replace));
        }
        Value::String(text) => {
            if let Some(new) = variable(text)?.map(replace).transpose()?.flatten() {
                *value = new;
            }
        }
        _ => {}
    }
    Ok(())
}

impl Projection {
    pub(super) fn from_document(
        doc: &serde_yaml::Value,
        batch: &mut BatchFile,
    ) -> Result<Self, Error> {
        let mut plan = Self::default();
        if let Some(outputs) = doc.get("outputs") {
            plan.select(outputs)?;
        }
        for (index, op) in batch.operations.iter_mut().enumerate() {
            plan.read(&doc["operations"][index], op)?;
            if let Some(body) = doc["operations"][index].get("body") {
                plan.add_body(op, body)?;
            }
        }
        plan.validate(batch)?;
        Ok(plan)
    }

    fn read(&mut self, entry: &serde_yaml::Value, op: &mut BatchOperation) -> Result<(), Error> {
        use super::repeat::Read;
        let mode = match (entry.get("wait"), entry.get("foreach")) {
            (None, None) => return Ok(()),
            (Some(w), None) => Read::Wait(super::repeat::Wait::parse(w)?),
            (None, Some(f)) => Read::Each(super::each::Each::parse(f, op, &mut self.needed)?),
            _ => return Err(Error::validation_error("Choose either wait or foreach")),
        };
        let id = op
            .id
            .clone()
            .ok_or_else(|| Error::validation_error("Missing read operation id"))?;
        std::sync::Arc::get_mut(&mut self.reads)
            .expect("plan is private during parsing")
            .insert(id, mode);
        Ok(())
    }

    fn select(&mut self, outputs: &serde_yaml::Value) -> Result<(), Error> {
        let invalid =
            || Error::validation_error("outputs requires a nonempty array of unique capture names");
        let fields = outputs
            .as_sequence()
            .filter(|v| !v.is_empty())
            .ok_or_else(invalid)?;
        for field in fields {
            let name = field
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(invalid)?;
            if !self.outputs.insert(name.to_owned()) {
                return Err(invalid());
            }
        }
        self.needed.clone_from(&self.outputs);
        Ok(())
    }

    fn add_body(&mut self, op: &mut BatchOperation, body: &serde_yaml::Value) -> Result<(), Error> {
        if op.body_file.is_some()
            || op
                .args
                .iter()
                .any(|a| matches!(a.split('=').next(), Some("--body" | "--body-file" | "--")))
        {
            return Err(invalid_body());
        }
        let mut value = serde_json::to_value(body).map_err(|_| invalid_body())?;
        let mut dynamic = false;
        visit(&mut value, &mut |name| {
            self.needed.insert(name.to_owned());
            dynamic = true;
            Ok(None)
        })?;
        // Expose references to the existing dependency graph. An attached flag
        // keeps the entire JSON document in one argument.
        op.args.push(format!("--body={value}"));
        if dynamic {
            self.bodies
                .insert(op.id.clone().ok_or_else(invalid_body)?, value);
        }
        Ok(())
    }

    fn validate(&self, batch: &BatchFile) -> Result<(), Error> {
        if self.needed.is_empty() {
            return Ok(());
        }
        let providers = graph::capture_providers(&batch.operations);
        for name in &self.needed {
            let sources = providers.get(name.as_str()).ok_or_else(|| {
                Error::validation_error("Unknown output, body or foreach capture")
            })?;
            let scalar = |&i: &usize| {
                batch.operations[i]
                    .capture
                    .as_ref()
                    .is_some_and(|map| map.contains_key(name))
            };
            if sources.len() > 1 && sources.iter().any(scalar) {
                return Err(Error::validation_error(
                    "Multiple sources require capture_append for every provider",
                ));
            }
        }
        Ok(())
    }

    pub(super) fn render(
        &self,
        id: &str,
        op: &mut BatchOperation,
        values: &HashMap<String, Value>,
    ) -> Result<(), Error> {
        if let Some(super::repeat::Read::Each(each)) = self.reads.get(id) {
            return each.render(op, values);
        }
        let Some(mut body) = self.bodies.get(id).cloned() else {
            return Ok(());
        };
        visit(&mut body, &mut |name| {
            values.get(name).cloned().map(Some).ok_or_else(invalid_body)
        })?;
        *op.args.last_mut().ok_or_else(invalid_body)? = format!("--body={body}");
        Ok(())
    }

    pub(super) fn finish(
        &self,
        mut values: HashMap<String, Value>,
        failures: usize,
        dry_run: bool,
    ) {
        if failures == 0 && !dry_run && !self.outputs.is_empty() {
            let selected = self
                .outputs
                .iter()
                .filter_map(|k| values.remove(k).map(|v| (k.clone(), v)))
                .collect();
            let _ = self.result.set(Value::Object(selected));
        }
    }

    pub fn check_mode(&self, json: bool) -> Result<(), Error> {
        if !json && !self.outputs.is_empty() {
            return Err(Error::validation_error(
                "Use --json-errors to select batch outputs",
            ));
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Captured {
    pub text: super::interpolation::VariableStore,
    pub values: HashMap<String, Value>,
}

impl Captured {
    pub fn merge(&mut self, other: Self) {
        for (key, value) in other.values {
            if !other.text.lists.contains_key(&key) {
                self.values.insert(key, value);
                continue;
            }
            let entry = self
                .values
                .entry(key)
                .or_insert_with(|| Value::Array(Vec::new()));
            if let Value::Array(items) = entry {
                items.push(value);
            }
        }
        self.text.merge(other.text);
    }
}
