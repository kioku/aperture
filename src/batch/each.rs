//! Expand only the value of one declared parameter. Never treat returned
//! strings as command names, flags, headers or additional templates.
use super::BatchOperation;
use crate::cache::models::CachedSpec;
use crate::engine::executor;
use crate::error::Error;
use crate::invocation::{ExecutionContext, ExecutionResult, OperationCall};
use governor::DefaultDirectRateLimiter;
use reqwest::header::{HeaderName, HeaderValue};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
const MAX_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Each {
    from: String,
    param: String,
}

fn invalid() -> Error {
    Error::validation_error("Use foreach with a captured array of up to 50 identifiers and one declared GET path or query parameter")
}

impl Each {
    pub(super) fn parse(
        value: &serde_yaml::Value,
        op: &mut BatchOperation,
        needed: &mut HashSet<String>,
    ) -> Result<Self, Error> {
        let each = Self::deserialize(value).map_err(|_| invalid())?;
        let valid = |s: &str| {
            !s.is_empty()
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
        };
        if !valid(&each.from) || !valid(&each.param) {
            return Err(invalid());
        }
        needed.insert(each.from.clone());
        // Keep the source visible to dependency ordering and cycle detection.
        op.args.push(format!(
            "--{}={{{{{}}}}}",
            crate::utils::to_kebab_case(&each.param),
            each.from
        ));
        Ok(each)
    }

    pub(super) fn check(&self, spec: &CachedSpec, op: &BatchOperation) -> Result<(), Error> {
        let matches = super::batch_operation_matches(spec, op, &[])?;
        let id = crate::cli::translate::matches_to_operation_id(spec, &matches)?;
        let cmd = spec
            .commands
            .iter()
            .find(|c| c.operation_id == id)
            .ok_or_else(invalid)?;
        let param = cmd
            .parameters
            .iter()
            .find(|p| p.name == self.param)
            .ok_or_else(invalid)?;
        if !matches!(param.location.as_str(), "path" | "query")
            || !matches!(
                param.schema_type.as_deref(),
                None | Some("string" | "number" | "integer")
            )
        {
            return Err(invalid());
        }
        Ok(())
    }

    pub(super) fn render(
        &self,
        op: &mut BatchOperation,
        values: &HashMap<String, Value>,
    ) -> Result<(), Error> {
        let items = values
            .get(&self.from)
            .and_then(Value::as_array)
            .filter(|a| a.len() <= 50)
            .ok_or_else(invalid)?;
        let ids = items
            .iter()
            .map(identifier)
            .collect::<Result<Vec<_>, _>>()?;
        *op.args.last_mut().ok_or_else(invalid)? = format!(
            "--{}={}",
            crate::utils::to_kebab_case(&self.param),
            json!(ids)
        );
        Ok(())
    }

    fn identifiers(&self, call: &mut OperationCall) -> Result<Vec<String>, Error> {
        let values = parameter(call, &self.param)?;
        serde_json::from_str(values).map_err(|_| invalid())
    }

    pub(super) async fn execute(
        &self,
        spec: &CachedSpec,
        mut call: OperationCall,
        mut ctx: ExecutionContext,
        headers: Option<Vec<(HeaderName, HeaderValue)>>,
        limiter: Option<&DefaultDirectRateLimiter>,
    ) -> Result<ExecutionResult, Error> {
        let ids = self.identifiers(&mut call)?;
        let mut items = Vec::with_capacity(ids.len());
        let mut remaining = ctx
            .global_config
            .as_ref()
            .map_or(MAX_BYTES, |config| config.max_response_bytes.min(MAX_BYTES));
        for (index, id) in ids.into_iter().enumerate() {
            if let Some(limit) = limiter.filter(|_| index > 0) {
                limit.until_ready().await;
            }
            *parameter(&mut call, &self.param)? = id;
            ctx.max_response_bytes = Some(remaining);
            let result = executor::execute_with_resolved_headers(
                spec,
                call.clone(),
                ctx.clone(),
                headers.clone(),
            )
            .await?;
            if ctx.dry_run {
                return Ok(result);
            }
            let body = complete(result)?;
            remaining = remaining
                .checked_sub(body.len() as u64)
                .ok_or_else(invalid)?;
            items.push(crate::response_json::parse(&body)?);
        }
        Ok(super::collect::collected(items))
    }
}

fn parameter<'a>(call: &'a mut OperationCall, name: &str) -> Result<&'a mut String, Error> {
    call.path_params
        .get_mut(name)
        .or_else(|| call.query_params.get_mut(name))
        .ok_or_else(invalid)
}

fn identifier(value: &Value) -> Result<String, Error> {
    match value {
        Value::Number(number) => Ok(number.to_string()),
        Value::String(s)
            if (1..=1024).contains(&s.len())
                && !matches!(s.as_str(), "." | "..")
                && !s
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '/' | '\\' | '%' | '?' | '#')) =>
        {
            Ok(s.clone())
        }
        _ => Err(invalid()),
    }
}

fn complete(result: ExecutionResult) -> Result<String, Error> {
    match result {
        ExecutionResult::Success {
            body,
            status: 200,
            headers,
            ..
        } if !headers.contains_key("content-range") => Ok(body),
        _ => Err(invalid()),
    }
}
