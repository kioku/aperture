//! Explicit cursor inventories. Publish only a complete result to captures.
use super::{BatchFile, BatchOperation, BatchProcessor};
use crate::cache::models::{CachedSpec, PaginationStrategy};
use crate::engine::executor;
use crate::error::Error;
use crate::invocation::{ExecutionContext, ExecutionResult, OperationCall};
use governor::DefaultDirectRateLimiter;
use reqwest::header::{HeaderName, HeaderValue};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

const MAX_PAGES: usize = 100;
const MAX_ITEMS: usize = 10_000;
const MAX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_TIME: Duration = Duration::from_secs(30);

impl BatchProcessor {
    pub(crate) fn configure_collection(
        &mut self,
        batch: &BatchFile,
        requests: &[String],
    ) -> Result<(), Error> {
        let ids = batch
            .operations
            .iter()
            .filter_map(|op| op.id.as_deref())
            .collect::<HashSet<_>>();
        let mut fields = HashMap::new();
        for request in requests {
            let (id, field) = request
                .split_once('=')
                .ok_or_else(|| Error::validation_error("Use --batch-collect ID=FIELD"))?;
            if !ids.contains(id)
                || field.trim().is_empty()
                || fields.insert(id.to_owned(), field.to_owned()).is_some()
            {
                return Err(Error::validation_error(
                    "Expected one item field per selected batch ID",
                ));
            }
        }
        self.collections = fields.into();
        Ok(())
    }
}

fn incomplete() -> Error {
    Error::validation_error(
        "Incomplete cursor collection. Check the GET, item field, cursor and limits",
    )
}

// Inspect the parsed options without translating a body or opening a file.
pub(super) fn validate(spec: &CachedSpec, op: &BatchOperation) -> Result<(), Error> {
    let matches = super::preflight::command(spec, op)?;
    let id = crate::cli::translate::matches_to_operation_id(spec, &matches)?;
    let (_, param) = cursor(spec, &id)?;
    let mut leaf = &matches;
    while let Some((_, child)) = leaf.subcommand() {
        leaf = child;
    }
    if ["body", "body-file", param]
        .iter()
        .any(|name| leaf.try_contains_id(name).unwrap_or(false))
    {
        return Err(Error::validation_error(
            "Start a batch collection without a body or initial cursor",
        ));
    }
    Ok(())
}

fn cursor<'a>(spec: &'a CachedSpec, id: &str) -> Result<(&'a str, &'a str), Error> {
    let command = spec
        .commands
        .iter()
        .find(|c| c.operation_id == id)
        .ok_or_else(incomplete)?;
    let page = &command.pagination;
    if !command.method.eq_ignore_ascii_case("get")
        || command.has_binary_response()
        || page.strategy != PaginationStrategy::Cursor
    {
        return Err(incomplete());
    }
    let field = page.cursor_field.as_deref().ok_or_else(incomplete)?;
    let param = page.cursor_param.as_deref().ok_or_else(incomplete)?;
    if field.split('.').any(str::is_empty)
        || param.is_empty()
        || !command
            .parameters
            .iter()
            .any(|p| p.location == "query" && p.name == param)
    {
        return Err(incomplete());
    }
    Ok((field, param))
}

fn initial_cursor<'a>(
    spec: &'a CachedSpec,
    call: &OperationCall,
) -> Result<(&'a str, &'a str), Error> {
    let (next, param) = cursor(spec, &call.operation_id)?;
    if call.body.is_some() || call.query_params.contains_key(param) {
        return Err(incomplete());
    }
    Ok((next, param))
}

#[derive(Default)]
struct Inventory {
    items: Vec<Value>,
    visited: HashSet<String>,
}

impl Inventory {
    fn append(
        &mut self,
        mut page: Value,
        field: &str,
        next: &str,
    ) -> Result<Option<String>, Error> {
        let items = page
            .get_mut(field)
            .and_then(Value::as_array_mut)
            .ok_or_else(incomplete)?;
        if items.len() > MAX_ITEMS - self.items.len() {
            return Err(incomplete());
        }
        self.items.append(items);
        let cursor = next
            .split('.')
            .try_fold(&page, |value, key| value.get(key))
            .ok_or_else(incomplete)?;
        match cursor {
            Value::Null => Ok(None),
            Value::String(token) if !token.trim().is_empty() => Ok(Some(token.clone())),
            Value::Number(n) if n.is_u64() => Ok(Some(n.to_string())),
            _ => Err(incomplete()),
        }
    }

    fn finish(self) -> ExecutionResult {
        collected(self.items)
    }
}

pub(super) fn collected(items: Vec<Value>) -> ExecutionResult {
    let mut result = json!({"count": items.len()});
    result["items"] = Value::Array(items);
    ExecutionResult::Success {
        body: result.to_string(),
        status: 200,
        headers: HashMap::new(),
        diagnostics_sensitive: true,
    }
}

fn check_page(
    spec: &CachedSpec,
    call: &OperationCall,
    ctx: &ExecutionContext,
    param: &str,
    inventory: &mut Inventory,
) -> Result<(), Error> {
    let url = executor::pagination_request_url(spec, call, ctx)?;
    let mut actual = url
        .query_pairs()
        .filter(|(key, _)| key == param)
        .map(|(_, value)| value);
    if actual.next().as_deref() != call.query_params.get(param).map(String::as_str)
        || actual.next().is_some()
    {
        return Err(incomplete());
    }
    if !inventory.visited.insert(url.to_string()) {
        return Err(incomplete());
    }
    Ok(())
}

pub(super) async fn execute(
    spec: &CachedSpec,
    mut call: OperationCall,
    mut ctx: ExecutionContext,
    headers: Option<Vec<(HeaderName, HeaderValue)>>,
    field: &str,
    limiter: Option<&DefaultDirectRateLimiter>,
) -> Result<ExecutionResult, Error> {
    let (next, param) = initial_cursor(spec, &call)?;
    ctx.auto_paginate = true;
    ctx.cache_config = None;
    ctx.retry_context = None;
    let mut remaining = ctx
        .global_config
        .as_ref()
        .map_or(MAX_BYTES, |config| config.max_response_bytes.min(MAX_BYTES));
    let mut inventory = Inventory::default();
    let deadline = tokio::time::Instant::now() + MAX_TIME;
    for index in 0..MAX_PAGES {
        check_page(spec, &call, &ctx, param, &mut inventory)?;
        ctx.max_response_bytes = Some(remaining);
        let result = fetch_page(
            spec,
            &call,
            &ctx,
            headers.as_deref(),
            deadline,
            limiter.filter(|_| index > 0),
        )
        .await?;
        if ctx.dry_run {
            return Ok(result);
        }
        let (bytes, next_token) = read_page(result, &mut inventory, field, next)?;
        if tokio::time::Instant::now() >= deadline {
            return Err(incomplete());
        }
        let Some(token) = next_token else {
            return Ok(inventory.finish());
        };
        remaining = remaining
            .checked_sub(bytes)
            .filter(|n| *n > 0)
            .ok_or_else(incomplete)?;
        call.query_params.insert(param.to_owned(), token);
    }
    Err(incomplete())
}

async fn fetch_page(
    spec: &CachedSpec,
    call: &OperationCall,
    ctx: &ExecutionContext,
    headers: Option<&[(HeaderName, HeaderValue)]>,
    deadline: tokio::time::Instant,
    limiter: Option<&DefaultDirectRateLimiter>,
) -> Result<ExecutionResult, Error> {
    tokio::time::timeout_at(deadline, async {
        if let Some(limit) = limiter {
            limit.until_ready().await;
        }
        executor::execute_with_resolved_headers(
            spec,
            call.clone(),
            ctx.clone(),
            headers.map(<[_]>::to_vec),
        )
        .await
    })
    .await
    .map_err(|_| incomplete())?
}

fn read_page(
    result: ExecutionResult,
    inventory: &mut Inventory,
    field: &str,
    next: &str,
) -> Result<(u64, Option<String>), Error> {
    let ExecutionResult::Success {
        body,
        headers,
        status: 200,
        ..
    } = result
    else {
        return Err(incomplete());
    };
    if headers.contains_key(crate::constants::HEADER_LINK) || headers.contains_key("content-range")
    {
        return Err(incomplete());
    }
    let value = crate::response_json::parse(&body)?;
    Ok((body.len() as u64, inventory.append(value, field, next)?))
}
