//! Strict GET repetition uses the normal transport with one shared deadline.
use super::BatchOperation;
use crate::cache::models::CachedSpec;
use crate::engine::executor;
use crate::error::Error;
use crate::invocation::{ExecutionContext, ExecutionResult, OperationCall};
use governor::DefaultDirectRateLimiter;
use reqwest::header::{HeaderName, HeaderValue};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;

pub(super) type Reads = HashMap<String, Read>;

pub(super) enum Read {
    Wait(Wait),
    Each(super::each::Each),
}

impl Read {
    pub(super) fn validate(
        &self,
        spec: &CachedSpec,
        op: &BatchOperation,
        collect: bool,
    ) -> Result<(), Error> {
        if collect
            || !crate::cli::translate::static_batch_read(spec, &op.args)
            || op.body_file.is_some()
            || op
                .args
                .iter()
                .any(|a| matches!(a.split('=').next(), Some("--body" | "--body-file")))
        {
            return Err(Error::validation_error(
                "Use a fixed GET without a body or collection for wait and foreach",
            ));
        }
        if let Self::Each(each) = self {
            each.check(spec, op)?;
        }
        Ok(())
    }

    pub(super) async fn execute(
        &self,
        spec: &CachedSpec,
        call: OperationCall,
        mut ctx: ExecutionContext,
        headers: Option<Vec<(HeaderName, HeaderValue)>>,
        limiter: Option<&DefaultDirectRateLimiter>,
    ) -> Result<ExecutionResult, Error> {
        if call.body.is_some() {
            return Err(Error::validation_error(
                "Repeated reads require a bodyless GET",
            ));
        }
        ctx.cache_config = None;
        ctx.retry_context = None;
        // Match strict cursor reads. Never follow redirects during repeated reads.
        ctx.auto_paginate = true;
        match self {
            Self::Wait(wait) => wait.execute(spec, call, ctx, headers, limiter).await,
            Self::Each(each) => tokio::time::timeout(
                Duration::from_secs(30),
                each.execute(spec, call, ctx, headers, limiter),
            )
            .await
            .map_err(|_| Error::validation_error("Incomplete foreach reads"))?,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Wait {
    path: String,
    equals: Value,
    attempts: u32,
    interval_ms: u64,
    timeout_ms: u64,
}

fn invalid() -> Error {
    Error::validation_error("Use wait on a fixed GET with a JSON Pointer path, scalar equals, attempts (1-60), interval_ms (50-60000) and timeout_ms (1-60000)")
}

impl Wait {
    pub(super) fn parse(value: &serde_yaml::Value) -> Result<Self, Error> {
        let w = Self::deserialize(value).map_err(|_| invalid())?;
        if !super::guard::valid_pointer(&w.path)
            || w.equals.is_array()
            || w.equals.is_object()
            || !(1..=60).contains(&w.attempts)
            || !(50..=60_000).contains(&w.interval_ms)
            || !(1..=60_000).contains(&w.timeout_ms)
        {
            return Err(invalid());
        }
        Ok(w)
    }

    async fn execute(
        &self,
        spec: &CachedSpec,
        call: OperationCall,
        ctx: ExecutionContext,
        headers: Option<Vec<(HeaderName, HeaderValue)>>,
        limiter: Option<&DefaultDirectRateLimiter>,
    ) -> Result<ExecutionResult, Error> {
        tokio::time::timeout(Duration::from_millis(self.timeout_ms), async {
            for attempt in 0..self.attempts {
                if attempt > 0 {
                    tokio::time::sleep(Duration::from_millis(self.interval_ms)).await;
                }
                if let Some(limit) = limiter.filter(|_| attempt > 0) {
                    limit.until_ready().await;
                }
                let response = executor::execute_with_resolved_headers(
                    spec,
                    call.clone(),
                    ctx.clone(),
                    headers.clone(),
                )
                .await?;
                if self.complete(&response)? {
                    return Ok(response);
                }
            }
            Err(invalid())
        })
        .await
        .map_err(|_| invalid())?
    }

    fn complete(&self, result: &ExecutionResult) -> Result<bool, Error> {
        match result {
            ExecutionResult::DryRun { .. } => Ok(true),
            ExecutionResult::Success { body, .. } => {
                let value = crate::response_json::parse(body)?;
                Ok(value.pointer(&self.path).ok_or_else(invalid)? == &self.equals)
            }
            _ => Err(invalid()),
        }
    }
}
