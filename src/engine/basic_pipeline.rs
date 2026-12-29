//! A small subset of jq pipelines. No expression evaluation or user-defined code.
use super::{basic_jq_filter_value, get_nested_field, valid_path_segment};
use crate::error::Error;
use serde_json::Value;

#[derive(Clone, Copy)]
enum Step<'a> {
    Count,
    Sum,
    Map(&'a str),
    Keep(&'a str),
}

fn parse(stage: &str) -> Option<Step<'_>> {
    match stage.trim() {
        "length" => Some(Step::Count),
        "add" => Some(Step::Sum),
        stage => {
            let argument = stage.strip_prefix("map(")?.strip_suffix(')')?.trim();
            let selected = argument
                .strip_prefix("select(")
                .and_then(|s| s.strip_suffix(')'));
            let field = selected.unwrap_or(argument).trim().strip_prefix('.')?;
            if !field.split('.').all(valid_path_segment) {
                return None;
            }
            Some(if selected.is_some() {
                Step::Keep(field)
            } else {
                Step::Map(field)
            })
        }
    }
}

pub(super) fn valid(filter: &str) -> bool {
    let mut segments = filter.split('|');
    let first = segments.next().unwrap_or_default().trim();
    super::valid_path(first) && segments.all(|stage| parse(stage).is_some())
}

fn invalid() -> Error {
    Error::jq_filter_error(
        "basic filter",
        "Check the filter syntax and array element types",
    )
}

fn sum(values: &[Value]) -> Result<Value, Error> {
    if values.is_empty() {
        return Ok(Value::Null);
    }
    if !values.iter().any(Value::is_f64) {
        let number = |v: &Value| {
            v.as_i64()
                .map(i128::from)
                .or_else(|| v.as_u64().map(i128::from))
        };
        return values
            .iter()
            .try_fold(0i128, |acc, v| acc.checked_add(number(v)?))
            .and_then(serde_json::Number::from_i128)
            .map(Value::Number)
            .ok_or_else(invalid);
    }
    let total = values
        .iter()
        .try_fold(0f64, |acc, v| Some(acc + v.as_f64()?))
        .ok_or_else(invalid)?;
    if !total.is_finite() {
        return Err(invalid());
    }
    Ok(Value::from(total))
}

fn apply(value: Value, stage: Step<'_>) -> Result<Value, Error> {
    let Value::Array(mut values) = value else {
        return Err(invalid());
    };
    match stage {
        Step::Count => Ok(Value::from(values.len())),
        Step::Sum => sum(&values),
        Step::Map(field) => Ok(Value::Array(
            values.iter().map(|v| get_nested_field(v, field)).collect(),
        )),
        Step::Keep(field) => {
            values.retain(|v| {
                !matches!(get_nested_field(v, field), Value::Null | Value::Bool(false))
            });
            Ok(Value::Array(values))
        }
    }
}

pub(super) fn evaluate(input: &Value, filter: &str) -> Result<Value, Error> {
    let mut parts = filter.split('|');
    let initial = basic_jq_filter_value(input, parts.next().unwrap_or_default().trim())?;
    parts.try_fold(initial, |value, stage| {
        apply(value, parse(stage).ok_or_else(invalid)?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sums_keep_integers_exact_and_fail_closed_on_bad_inputs() {
        for values in [
            json!([u64::MAX, 1]),
            json!(["1", 2]),
            json!([null]),
            json!(true),
        ] {
            assert!(evaluate(&values, ". | add").is_err());
        }
        assert_eq!(
            evaluate(&json!([u64::MAX, 0]), ". | add").unwrap(),
            json!(u64::MAX)
        );
        assert_eq!(
            evaluate(&json!([1.5, 0.25]), ". | add").unwrap(),
            json!(1.75)
        );
        assert!(evaluate(&json!([]), ". | add").unwrap().is_null());
    }
}
