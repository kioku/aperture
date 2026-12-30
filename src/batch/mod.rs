pub mod capture;
mod collect;
mod each;
pub mod graph;
mod guard;
pub(crate) use guard::Guards;
mod header_provenance;
pub mod interpolation;
pub(crate) mod preflight;
mod projection;
mod repeat;
mod strict;
use projection::Captured;
pub(crate) use projection::Projection;

use crate::cache::models::CachedSpec;
use crate::config::models::GlobalConfig;
use crate::duration::parse_retry_delay_ms;
use crate::engine::executor::RetryContext;
use crate::engine::generator;
use crate::error::Error;
use crate::invocation::ProxyOverride;
use futures_util::{stream, StreamExt};
use governor::{DefaultDirectRateLimiter, Quota, RateLimiter};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::Semaphore;

/// Keep the execution values and their original capture provenance together.
/// References remain private to dependent execution; SDK input structs are unchanged.
struct DependentInvocation<'a> {
    operation: &'a BatchOperation,
    authored: &'a BatchOperation,
    store: &'a interpolation::VariableStore,
}

struct BatchCall {
    call: crate::invocation::OperationCall,
    server_var_args: Vec<String>,
    resolved_headers: Option<Vec<(reqwest::header::HeaderName, reqwest::header::HeaderValue)>>,
}

/// Batch arguments, parser messages, and captured values can contain arbitrary
/// secrets. Retain only a locally defined category and numeric HTTP status.
fn safe_batch_error(error: &Error) -> String {
    match error {
        Error::Internal { kind, context, .. } => {
            let status = batch_http_status(context.as_ref());
            status.map_or_else(
                || format!("Batch operation failed ({kind})"),
                |status| format!("Batch operation failed ({kind}, HTTP {status})"),
            )
        }
        Error::Network(error) => error.status().map_or_else(
            || "Batch network operation failed".to_string(),
            |status| format!("Batch network operation failed (HTTP {})", status.as_u16()),
        ),
        _ => "Batch operation failed".to_string(),
    }
}

fn batch_http_status(context: Option<&crate::error::ErrorContext>) -> Option<u64> {
    context
        .and_then(|context| context.details.as_ref())
        .and_then(|details| details.get("status").or_else(|| details.get("status_code")))
        .and_then(serde_json::Value::as_u64)
}

/// Configuration for batch processing operations
#[derive(Debug, Clone)]
pub struct BatchConfig {
    /// Maximum number of concurrent requests
    pub max_concurrency: usize,
    /// Rate limit: requests per second
    pub rate_limit: Option<u32>,
    /// Admit new independent operations after failure. Already admitted calls finish.
    pub continue_on_error: bool,
    /// Whether to show progress during processing
    pub show_progress: bool,
    /// Whether to suppress individual operation outputs
    pub suppress_output: bool,
}

impl Default for BatchConfig {
    fn default() -> Self {
        Self {
            max_concurrency: 5,
            rate_limit: None,
            continue_on_error: true,
            show_progress: true,
            suppress_output: false,
        }
    }
}

/// A single batch operation definition
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BatchOperation {
    /// Unique identifier for this operation (optional for independent ops, required when
    /// using `capture`, `capture_append`, or `depends_on`)
    pub id: Option<String>,
    /// The command arguments to execute (e.g., `["users", "get", "--user-id", "123"]`)
    pub args: Vec<String>,
    /// Optional description for this operation
    pub description: Option<String>,
    /// Custom headers for this specific operation
    #[serde(default)]
    pub headers: std::collections::HashMap<String, String>,
    /// Whether to use cache for this operation (overrides global cache setting)
    pub use_cache: Option<bool>,
    /// Maximum number of retry attempts for this operation (overrides global retry setting)
    #[serde(default)]
    pub retry: Option<u32>,
    /// Initial delay between retries (e.g., "500ms", "1s")
    #[serde(default)]
    pub retry_delay: Option<String>,
    /// Maximum delay cap between retries (e.g., "30s", "1m")
    #[serde(default)]
    pub retry_max_delay: Option<String>,
    /// Force retry on non-idempotent requests without an idempotency key
    #[serde(default)]
    pub force_retry: bool,

    /// Capture scalar values from the response using JQ syntax.
    /// Maps variable name → JQ query (e.g., `{"user_id": ".id"}`).
    /// Captured values are available for `{{variable}}` interpolation in subsequent operations.
    #[serde(default)]
    pub capture: Option<std::collections::HashMap<String, String>>,

    /// Append extracted values to a named list using JQ syntax.
    /// Maps list name → JQ query. The list interpolates as a JSON array literal.
    /// Enables fan-out/aggregate patterns where N operations feed into a terminal call.
    #[serde(default)]
    pub capture_append: Option<std::collections::HashMap<String, String>>,

    /// Explicit dependency on other operations by their `id`.
    /// This operation will not execute until all dependencies have completed.
    /// Dependencies can also be inferred from `{{variable}}` usage in `args`.
    #[serde(default)]
    pub depends_on: Option<Vec<String>>,

    /// Read the request body from this file path instead of embedding it in
    /// `args`. Equivalent to passing `--body-file <path>` in `args`, but
    /// avoids quoting issues with long or prose-heavy JSON payloads.
    /// Mutually exclusive with a `--body` or `--body-file` entry in `args`.
    #[serde(default)]
    pub body_file: Option<String>,
}

/// Batch file format containing multiple operations
#[derive(Debug, Serialize, Deserialize)]
pub struct BatchFile {
    /// Metadata about this batch
    pub metadata: Option<BatchMetadata>,
    /// List of operations to execute
    pub operations: Vec<BatchOperation>,
}

/// Metadata for a batch file
#[derive(Debug, Serialize, Deserialize)]
pub struct BatchMetadata {
    /// Name/description of this batch
    pub name: Option<String>,
    /// Version of the batch file format
    pub version: Option<String>,
    /// Description of what this batch does
    pub description: Option<String>,
    /// Default configuration for all operations in this batch
    pub defaults: Option<BatchDefaults>,
}

/// Default configuration for batch operations
#[derive(Debug, Serialize, Deserialize)]
pub struct BatchDefaults {
    /// Default headers to apply to all operations
    #[serde(default)]
    pub headers: std::collections::HashMap<String, String>,
    /// Default cache setting for all operations
    pub use_cache: Option<bool>,
}

/// Result of a single batch operation
#[derive(Debug)]
pub struct BatchOperationResult {
    /// The operation that was executed
    pub operation: BatchOperation,
    /// Whether the operation succeeded
    pub success: bool,
    /// Error message if the operation failed
    pub error: Option<String>,
    /// Response body if the operation succeeded
    pub response: Option<String>,
    /// Time taken to execute this operation
    pub duration: std::time::Duration,
}

/// Result of an entire batch execution
#[derive(Debug)]
pub struct BatchResult {
    /// Results for each operation
    pub results: Vec<BatchOperationResult>,
    /// Total time taken for the entire batch
    pub total_duration: std::time::Duration,
    /// Number of successful operations
    pub success_count: usize,
    /// Number of failed operations
    pub failure_count: usize,
}

/// Request policy shared by dependent and concurrent batch execution.
#[derive(Clone)]
struct BatchRequestPolicy {
    reads: Arc<repeat::Reads>,
    summary_only: bool,
    reads_only: bool,
    collections: Arc<std::collections::HashMap<String, String>>,
    limiter: Option<Arc<DefaultDirectRateLimiter>>,
    proxy_override: ProxyOverride,
    no_validate_parameters: bool,
}

/// Batch processor for executing multiple API operations
pub struct BatchProcessor {
    pub(crate) guards: Guards,
    pub(crate) projection: Projection,
    summary_only: bool,
    collections: Arc<std::collections::HashMap<String, String>>,
    receipts: Vec<strict::Receipt>,
    config: BatchConfig,
    proxy_override: ProxyOverride,
    no_validate_parameters: bool,
    http_clients: crate::engine::executor::HttpClientPool,
    rate_limiter: Option<Arc<DefaultDirectRateLimiter>>,
    semaphore: Arc<Semaphore>,
}

impl BatchProcessor {
    /// Creates a new batch processor with the given configuration
    ///
    /// # Panics
    ///
    /// Panics if the rate limit is configured as 0 (which would be invalid)
    #[must_use]
    pub fn new(config: BatchConfig) -> Self {
        Self::new_with_proxy_override(config, ProxyOverride::Default)
    }

    /// Creates a new batch processor with a shared proxy override for every operation.
    ///
    /// # Panics
    ///
    /// Panics if the rate limit is configured as 0 (which would be invalid).
    #[must_use]
    pub fn new_with_proxy_override(config: BatchConfig, proxy_override: ProxyOverride) -> Self {
        let rate_limiter = config.rate_limit.map(|limit| {
            Arc::new(RateLimiter::direct(Quota::per_second(
                NonZeroU32::new(limit).unwrap_or(NonZeroU32::new(1).expect("1 is non-zero")),
            )))
        });

        // Construction remains infallible for SDK compatibility; execution reports
        // invalid limits before polling work instead of panicking in Tokio.
        let semaphore = Arc::new(Semaphore::new(
            config.max_concurrency.min(Semaphore::MAX_PERMITS),
        ));

        Self {
            config,
            receipts: Vec::new(),
            guards: Guards::new(),
            projection: Projection::default(),
            summary_only: false,
            collections: Arc::default(),
            http_clients: crate::engine::executor::HttpClientPool::default(),
            proxy_override,
            no_validate_parameters: false,
            rate_limiter,
            semaphore,
        }
    }

    /// Opt out of declared parameter validation for every operation in this batch.
    #[must_use]
    pub const fn with_no_validate_parameters(mut self, disabled: bool) -> Self {
        self.no_validate_parameters = disabled;
        self
    }

    /// Parses a JSON or YAML batch file using the legacy CLI/SDK contract.
    /// Strict CLI extensions require the CLI planner and are rejected here.
    /// Use this entry point for documents. Direct Serde decoding of input
    /// structs only reads their declared fields.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - The file cannot be read
    /// - The file is not valid JSON or YAML
    /// - The file structure doesn't match the expected `BatchFile` format
    pub async fn parse_batch_file(path: &Path) -> Result<BatchFile, Error> {
        let content = tokio::fs::read_to_string(path)
            .await
            .map_err(|e| Error::io_error(format!("Failed to read batch file: {e}")))?;

        preflight::legacy_document(&content)?;
        // Decode from the original text to preserve YAML scalar coercions.
        let batch = serde_json::from_str(&content)
            .or_else(|_| serde_yaml::from_str(&content))
            .map_err(|_| Error::validation_error("Failed to parse batch file as JSON or YAML"))?;
        preflight::check_defaults(&batch)?;
        Ok(batch)
    }

    /// Executes a batch of operations.
    ///
    /// If the batch uses dependency features (`capture`, `capture_append`, or
    /// `depends_on`), ready GETs may overlap. Writes run alone in topological
    /// order, and a failed group stops the remaining plan.
    ///
    /// Otherwise, operations are executed concurrently using the original
    /// parallel execution strategy.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - The dependency graph is invalid (cycles, missing refs)
    /// - Any operation fails and `continue_on_error` is false in concurrent mode
    ///
    /// Dependent failures instead return a report with skipped operations.
    ///
    /// # Panics
    ///
    /// Panics if the semaphore is poisoned (should not happen in normal operation)
    #[allow(clippy::too_many_arguments)]
    pub async fn execute_batch(
        &self,
        spec: &CachedSpec,
        mut batch_file: BatchFile,
        global_config: Option<&GlobalConfig>,
        base_url: Option<&str>,
        dry_run: bool,
        output_format: &crate::cli::OutputFormat,
        jq_filter: Option<&str>,
    ) -> Result<BatchResult, Error> {
        if self.config.max_concurrency == 0 {
            return Err(Error::validation_error(
                "Batch concurrency must be greater than zero",
            ));
        }
        if self.config.max_concurrency > Semaphore::MAX_PERMITS {
            return Err(Error::validation_error(
                "Batch concurrency exceeds the supported maximum",
            ));
        }
        let policy = BatchRequestPolicy {
            reads: self.projection.reads.clone(),
            summary_only: self.summary_only,
            reads_only: false,
            collections: self.collections.clone(),
            limiter: self.rate_limiter.clone(),
            proxy_override: self.proxy_override.clone(),
            no_validate_parameters: self.no_validate_parameters,
        };
        preflight::check_execution(&batch_file)?;
        apply_batch_header_defaults(&mut batch_file);
        if !self.receipts.is_empty() {
            preflight::validate(spec, &batch_file.operations)?;
            self.validate_repeated_reads(spec, &batch_file.operations)?;
            self.disable_guard_cache(&mut batch_file.operations);
        }
        if graph::has_dependencies(&batch_file.operations) {
            self.execute_dependent_batch(
                spec,
                batch_file,
                global_config,
                base_url,
                dry_run,
                output_format,
                jq_filter,
                policy,
                self.http_clients.clone(),
            )
            .await
        } else {
            self.execute_concurrent_batch(
                spec,
                batch_file,
                global_config,
                base_url,
                dry_run,
                output_format,
                jq_filter,
                policy,
                self.http_clients.clone(),
            )
            .await
        }
    }

    fn validate_repeated_reads(
        &self,
        spec: &CachedSpec,
        operations: &[BatchOperation],
    ) -> Result<(), Error> {
        if self.projection.reads.is_empty() && self.collections.is_empty() {
            return Ok(());
        }
        for op in operations {
            let id = op.id.as_deref().unwrap_or_default();
            let collect = self.collections.contains_key(id);
            if let Some(read) = self.projection.reads.get(id) {
                read.validate(spec, op, collect)?;
            } else if collect {
                collect::validate(spec, op)?;
            }
        }
        Ok(())
    }

    /// Execute bounded groups of ready reads without crossing a write or dependency.
    #[allow(clippy::too_many_arguments)]
    async fn execute_dependent_batch(
        &self,
        spec: &CachedSpec,
        batch_file: BatchFile,
        global_config: Option<&GlobalConfig>,
        base_url: Option<&str>,
        dry_run: bool,
        _output_format: &crate::cli::OutputFormat,
        _jq_filter: Option<&str>,
        request_policy: BatchRequestPolicy,
        http_clients: crate::engine::executor::HttpClientPool,
    ) -> Result<BatchResult, Error> {
        let start_time = std::time::Instant::now();
        let operations = batch_file.operations;
        let total_operations = operations.len();

        let (order, ready_after) = graph::execution_plan(&operations).map_err(|error| {
            if self.receipts.is_empty() {
                error
            } else {
                Error::validation_error("Invalid batch dependencies. Check missing IDs and cycles")
            }
        })?;

        if self.config.show_progress {
            // ast-grep-ignore: no-println
            crate::stdoutln!("Starting dependent batch execution: {total_operations} operations");
        }

        let mut store = Captured::default();
        let mut results: Vec<Option<BatchOperationResult>> =
            (0..total_operations).map(|_| None).collect();

        let mut cursor = 0;
        while cursor < order.len() {
            let idx = order[cursor];
            if !dry_run && self.blocked(idx) {
                results[idx] = Some(Self::failed_batch_operation_result(
                    operations[idx].clone(),
                    guard::FAILED.into(),
                    None,
                    std::time::Duration::ZERO,
                ));
                break;
            }
            if let Some(limiter) = &self.rate_limiter {
                limiter.until_ready().await;
            }
            let width = self.read_width(
                spec,
                &operations,
                &order[cursor..],
                &ready_after,
                cursor,
                dry_run,
            );
            let group = &order[cursor..cursor + width];
            let mut policy = request_policy.clone();
            policy.reads_only = width > 1;
            let completed = self
                .run_group(
                    spec,
                    &operations,
                    group,
                    &store,
                    global_config,
                    base_url,
                    dry_run,
                    &policy,
                    &http_clients,
                )
                .await;
            let mut failed = false;
            for (&index, (result, captures)) in group.iter().zip(completed) {
                failed |= !result.success;
                results[index] = Some(result);
                store.merge(captures);
            }
            if failed {
                break;
            }
            cursor += width;
        }

        let final_results = Self::fill_skipped_results(results, &operations);
        let total_duration = start_time.elapsed();
        let success_count = final_results.iter().filter(|r| r.success).count();
        let failure_count = final_results.len() - success_count;

        self.projection.finish(store.values, failure_count, dry_run);
        if self.config.show_progress {
            // ast-grep-ignore: no-println
            crate::stdoutln!(
                "Dependent batch completed: {success_count}/{total_operations} operations successful in {:.2}s",
                total_duration.as_secs_f64()
            );
        }

        Ok(BatchResult {
            results: final_results,
            total_duration,
            success_count,
            failure_count,
        })
    }

    fn read_width(
        &self,
        spec: &CachedSpec,
        operations: &[BatchOperation],
        pending: &[usize],
        ready_after: &[usize],
        cursor: usize,
        dry_run: bool,
    ) -> usize {
        if dry_run || self.rate_limiter.is_some() || self.config.max_concurrency == 1 {
            return 1;
        }
        pending
            .iter()
            .take(self.config.max_concurrency)
            .take_while(|&&i| {
                ready_after[i] <= cursor
                    && !self.blocked(i)
                    && crate::cli::translate::static_batch_read(spec, &operations[i].args)
            })
            .count()
            .max(1)
    }

    /// Keep a shared immutable input store. Each future extracts just its own
    /// captures before summary mode drops the response. Drain in plan order.
    #[allow(clippy::too_many_arguments)]
    async fn run_group(
        &self,
        spec: &CachedSpec,
        operations: &[BatchOperation],
        group: &[usize],
        store: &Captured,
        global_config: Option<&GlobalConfig>,
        base_url: Option<&str>,
        dry_run: bool,
        policy: &BatchRequestPolicy,
        http_clients: &crate::engine::executor::HttpClientPool,
    ) -> Vec<(BatchOperationResult, Captured)> {
        let run = |idx: usize| async move {
            let mut captures = Captured::default();
            let result = self
                .record_operation(
                    idx,
                    self.run_dependent_operation(
                        spec,
                        &operations[idx],
                        store,
                        &mut captures,
                        global_config,
                        base_url,
                        dry_run,
                        self.config.show_progress,
                        policy.clone(),
                        http_clients.clone(),
                    ),
                )
                .await;
            (result, captures)
        };
        if let [only] = group {
            return vec![run(*only).await];
        }
        stream::iter(group.iter().copied())
            .map(run)
            .buffered(group.len())
            .collect()
            .await
    }

    /// Executes a single operation in the dependent pipeline: interpolate args,
    /// call the API, and extract captures. Returns a `BatchOperationResult`
    /// regardless of success or failure (capture failures are recorded as
    /// operation failures, not propagated).
    #[allow(clippy::too_many_arguments)]
    async fn run_dependent_operation(
        &self,
        spec: &CachedSpec,
        operation: &BatchOperation,
        store: &Captured,
        captures: &mut Captured,
        global_config: Option<&GlobalConfig>,
        base_url: Option<&str>,
        dry_run: bool,
        show_progress: bool,
        request_policy: BatchRequestPolicy,
        http_clients: crate::engine::executor::HttpClientPool,
    ) -> BatchOperationResult {
        let op_id = operation
            .id
            .as_deref()
            .unwrap_or(crate::constants::DEFAULT_OPERATION_NAME);

        let exec_op = match Self::interpolate_batch_operation(operation, &store.text, op_id)
            .and_then(|mut op| {
                self.projection.render(op_id, &mut op, &store.values)?;
                Ok(op)
            }) {
            Ok(operation) => operation,
            Err(e) => {
                return Self::failed_batch_operation_result(
                    operation.clone(),
                    safe_batch_error(&e),
                    None,
                    std::time::Duration::ZERO,
                );
            }
        };

        let operation_start = std::time::Instant::now();
        let response = match Self::execute_dependent_operation(
            spec,
            DependentInvocation {
                operation: &exec_op,
                authored: operation,
                store: &store.text,
            },
            global_config,
            base_url,
            dry_run,
            request_policy,
            http_clients,
        )
        .await
        {
            Ok(resp) => resp,
            Err(e) => {
                let duration = operation_start.elapsed();
                Self::log_progress(show_progress, || {
                    format!("Operation '{op_id}' failed: {}", safe_batch_error(&e))
                });
                return Self::failed_batch_operation_result(
                    exec_op,
                    safe_batch_error(&e),
                    None,
                    duration,
                );
            }
        };

        let duration = operation_start.elapsed();
        self.finalize_dependent_operation_result(
            operation,
            captures,
            exec_op,
            response,
            duration,
            op_id,
            show_progress,
        )
    }

    async fn execute_dependent_operation(
        spec: &CachedSpec,
        invocation: DependentInvocation<'_>,
        global_config: Option<&GlobalConfig>,
        base_url: Option<&str>,
        dry_run: bool,
        request_policy: BatchRequestPolicy,
        http_clients: crate::engine::executor::HttpClientPool,
    ) -> Result<String, Error> {
        // Suppress output and skip jq_filter: capture needs JSON text that
        // preserves the raw response structure regardless of caller formatting.
        Self::execute_single_operation(
            spec,
            invocation.operation,
            global_config,
            base_url,
            dry_run,
            &crate::cli::OutputFormat::Json,
            None,
            true,
            request_policy,
            http_clients,
            Some((invocation.authored, invocation.store)),
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    fn finalize_dependent_operation_result(
        &self,
        operation: &BatchOperation,
        store: &mut Captured,
        exec_op: BatchOperation,
        response: String,
        duration: std::time::Duration,
        op_id: &str,
        show_progress: bool,
    ) -> BatchOperationResult {
        let captured =
            capture::extract_selected(operation, &response, &mut store.text, |name, json| {
                if self.projection.needed.contains(name) {
                    let value = serde_json::from_str(json)
                        .map_err(|_| Error::validation_error("Invalid capture"))?;
                    store.values.insert(name.to_owned(), value);
                }
                Ok(())
            });
        if captured.is_ok() {
            Self::log_progress(show_progress, || format!("Operation '{op_id}' completed"));
            Self::successful_batch_operation_result(exec_op, response, duration)
        } else {
            Self::log_progress(show_progress, || {
                format!("Operation '{op_id}' capture failed")
            });
            Self::failed_batch_operation_result(
                exec_op,
                "Batch capture failed".to_string(),
                Some(response),
                duration,
            )
        }
    }

    fn interpolate_batch_operation(
        operation: &BatchOperation,
        store: &interpolation::VariableStore,
        op_id: &str,
    ) -> Result<BatchOperation, Error> {
        let mut exec_op = operation.clone();
        exec_op.args = interpolation::interpolate_args(&operation.args, store, op_id)?;
        exec_op.headers = operation
            .headers
            .iter()
            .map(|(name, value)| {
                interpolation::interpolate_string(value, store, op_id)
                    .map(|value| (name.clone(), value))
            })
            .collect::<Result<_, _>>()?;
        exec_op.body_file = operation
            .body_file
            .as_deref()
            .map(|path| interpolation::interpolate_string(path, store, op_id))
            .transpose()?;
        Ok(exec_op)
    }

    #[allow(clippy::missing_const_for_fn)]
    fn failed_batch_operation_result(
        operation: BatchOperation,
        error: String,
        response: Option<String>,
        duration: std::time::Duration,
    ) -> BatchOperationResult {
        BatchOperationResult {
            operation,
            success: false,
            error: Some(error),
            response,
            duration,
        }
    }

    #[allow(clippy::missing_const_for_fn)]
    fn successful_batch_operation_result(
        operation: BatchOperation,
        response: String,
        duration: std::time::Duration,
    ) -> BatchOperationResult {
        BatchOperationResult {
            operation,
            success: true,
            error: None,
            response: Some(response),
            duration,
        }
    }

    /// Conditionally prints a progress message.
    fn log_progress(show_progress: bool, msg: impl FnOnce() -> String) {
        if show_progress {
            // ast-grep-ignore: no-println
            crate::stdoutln!("{}", msg());
        }
    }

    /// Fills `None` slots (skipped operations) with "Skipped due to prior failure".
    fn fill_skipped_results(
        results: Vec<Option<BatchOperationResult>>,
        operations: &[BatchOperation],
    ) -> Vec<BatchOperationResult> {
        results
            .into_iter()
            .enumerate()
            .map(|(i, r)| {
                r.unwrap_or_else(|| BatchOperationResult {
                    operation: operations[i].clone(),
                    success: false,
                    error: Some("Skipped due to prior failure".into()),
                    response: None,
                    duration: std::time::Duration::ZERO,
                })
            })
            .collect()
    }

    /// Original concurrent execution strategy for independent operations.
    #[allow(clippy::too_many_arguments)]
    async fn execute_concurrent_batch(
        &self,
        spec: &CachedSpec,
        batch_file: BatchFile,
        global_config: Option<&GlobalConfig>,
        base_url: Option<&str>,
        dry_run: bool,
        output_format: &crate::cli::OutputFormat,
        jq_filter: Option<&str>,
        request_policy: BatchRequestPolicy,
        http_clients: crate::engine::executor::HttpClientPool,
    ) -> Result<BatchResult, Error> {
        let start_time = std::time::Instant::now();
        let total_operations = batch_file.operations.len();
        Self::log_batch_start(self.config.show_progress, total_operations);

        // Futures borrow one immutable spec. Poll at most N operations and refill
        // as any operation finishes, then restore the input order for callers.
        // Queued operations own no cloned spec, clap tree, or spawned task.
        let request_policy = &request_policy;
        let http_clients = &http_clients;
        let stopped = &std::sync::atomic::AtomicBool::new(false);
        let mut indexed_results = stream::iter(batch_file.operations.into_iter().enumerate())
            .take_while(|_| std::future::ready(!stopped.load(std::sync::atomic::Ordering::Relaxed)))
            .map(|(index, operation)| async move {
                let result = self
                    .record_operation(
                        index,
                        Self::execute_batch_operation_task(
                            spec,
                            operation,
                            global_config,
                            base_url,
                            dry_run,
                            output_format,
                            jq_filter,
                            &self.semaphore,
                            self.rate_limiter.as_ref(),
                            self.config.show_progress,
                            self.config.suppress_output,
                            index,
                            request_policy.clone(),
                            http_clients.clone(),
                        ),
                    )
                    .await;
                if !result.success && !self.config.continue_on_error {
                    stopped.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                (index, result)
            })
            .buffer_unordered(self.config.max_concurrency)
            .collect::<Vec<_>>()
            .await;
        if stopped.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(Error::validation_error("Batch stopped after failure. Admitted operations may have completed. Reconcile before retrying"));
        }
        indexed_results.sort_by_key(|(index, _)| *index);
        let results: Vec<_> = indexed_results
            .into_iter()
            .map(|(_, result)| result)
            .collect();

        let total_duration = start_time.elapsed();
        let success_count = results.iter().filter(|r| r.success).count();
        let failure_count = results.len() - success_count;

        Self::log_batch_completion(
            self.config.show_progress,
            success_count,
            total_operations,
            total_duration,
        );

        Ok(BatchResult {
            results,
            total_duration,
            success_count,
            failure_count,
        })
    }

    fn log_batch_start(show_progress: bool, total_operations: usize) {
        if show_progress {
            // ast-grep-ignore: no-println
            crate::stdoutln!("Starting batch execution: {total_operations} operations");
        }
    }

    fn log_batch_completion(
        show_progress: bool,
        success_count: usize,
        total_operations: usize,
        total_duration: std::time::Duration,
    ) {
        if show_progress {
            // ast-grep-ignore: no-println
            crate::stdoutln!(
                "Batch execution completed: {}/{} operations successful in {:.2}s",
                success_count,
                total_operations,
                total_duration.as_secs_f64()
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn execute_batch_operation_task(
        spec: &CachedSpec,
        operation: BatchOperation,
        global_config: Option<&GlobalConfig>,
        base_url: Option<&str>,
        dry_run: bool,
        output_format: &crate::cli::OutputFormat,
        jq_filter: Option<&str>,
        semaphore: &Semaphore,
        rate_limiter: Option<&Arc<DefaultDirectRateLimiter>>,
        show_progress: bool,
        suppress_output: bool,
        index: usize,
        request_policy: BatchRequestPolicy,
        http_clients: crate::engine::executor::HttpClientPool,
    ) -> BatchOperationResult {
        let _permit = semaphore
            .acquire()
            .await
            .expect("semaphore should not be closed");

        if let Some(limiter) = rate_limiter {
            limiter.until_ready().await;
        }

        let operation_start = std::time::Instant::now();
        let result = Self::execute_single_operation(
            spec,
            &operation,
            global_config,
            base_url,
            dry_run,
            output_format,
            jq_filter,
            suppress_output,
            request_policy,
            http_clients,
            None,
        )
        .await;
        let duration = operation_start.elapsed();

        let (success, error, response) = match result {
            Ok(resp) => {
                if show_progress {
                    // ast-grep-ignore: no-println
                    crate::stdoutln!("Operation {} completed", index + 1);
                }
                (true, None, Some(resp))
            }
            Err(e) => {
                if show_progress {
                    // ast-grep-ignore: no-println
                    crate::stdoutln!("Operation {} failed: {}", index + 1, safe_batch_error(&e));
                }
                (false, Some(safe_batch_error(&e)), None)
            }
        };

        BatchOperationResult {
            operation,
            success,
            error,
            response,
            duration,
        }
    }

    fn validate_batch_body_file_args(operation: &BatchOperation) -> Result<(), Error> {
        let body_field_conflicts_with_args = operation.body_file.is_some()
            && operation.args.iter().any(|a| {
                a == "--body-file"
                    || a.starts_with("--body-file=")
                    || a == "--body"
                    || a.starts_with("--body=")
            });

        if body_field_conflicts_with_args {
            return Err(Error::invalid_config(
                "body_file field conflicts with --body or --body-file in args; use one or the other",
            ));
        }

        Ok(())
    }

    fn build_batch_cache_config(
        use_cache: Option<bool>,
    ) -> Result<Option<crate::response_cache::CacheConfig>, Error> {
        if !use_cache.unwrap_or(false) {
            return Ok(None);
        }

        let config_dir = if let Ok(dir) = std::env::var(crate::constants::ENV_APERTURE_CONFIG_DIR) {
            std::path::PathBuf::from(dir)
        } else {
            crate::config::manager::get_config_dir()?
        };

        Ok(Some(crate::response_cache::CacheConfig {
            cache_dir: config_dir
                .join(crate::constants::DIR_CACHE)
                .join(crate::constants::DIR_RESPONSES),
            default_ttl: std::time::Duration::from_mins(5),
            max_entries: 1000,
            enabled: true,
            allow_authenticated: false,
        }))
    }

    fn validate_batch_response_type(
        spec: &CachedSpec,
        operation_id: &str,
        reads_only: bool,
    ) -> Result<(), Error> {
        let target = spec
            .commands
            .iter()
            .find(|command| command.operation_id == operation_id)
            .ok_or_else(|| Error::validation_error("Batch operation was not found"))?;
        if reads_only && !target.method.eq_ignore_ascii_case("GET") {
            return Err(Error::validation_error(
                "Parallel batch reads require a GET",
            ));
        }
        if target.has_binary_response() {
            return Err(Error::validation_error(
                "Binary response operations are not supported in batch mode; no byte-safe per-operation output destination is available",
            ));
        }
        Ok(())
    }

    fn build_batch_call(
        spec: &CachedSpec,
        operation: &BatchOperation,
        provenance: Option<(&BatchOperation, &interpolation::VariableStore)>,
    ) -> Result<BatchCall, Error> {
        Self::validate_batch_body_file_args(operation)?;
        let extra_body_file = batch_body_file_arguments(operation);
        let matches = batch_operation_matches(spec, operation, &extra_body_file)?;
        // Legacy interpolation can supply a token after plan validation.
        if crate::cli::translate::has_show_examples_flag(&matches) {
            return Err(Error::validation_error(
                "--show-examples cannot execute a batch operation",
            ));
        }
        let mut resolved_headers = provenance
            .map(|(authored, store)| {
                header_provenance::resolve_headers(authored, store, &extra_body_file, &matches)
            })
            .transpose()?;
        let mut call = crate::cli::translate::matches_to_operation_call(spec, &matches)?;
        // Map headers precede explicit argument headers; translation sees both
        // before body preparation and the final overlay follows actual values.
        call.custom_headers.rotate_right(operation.headers.len());
        header_provenance::overlay_map_headers(&mut resolved_headers, operation.headers.len());

        let server_vars = crate::cli::translate::extract_server_var_args(&matches);
        Ok(BatchCall {
            call,
            server_var_args: server_vars,
            resolved_headers,
        })
    }

    /// Executes a single operation from a batch
    #[allow(clippy::too_many_arguments)]
    async fn execute_single_operation(
        spec: &CachedSpec,
        operation: &BatchOperation,
        global_config: Option<&GlobalConfig>,
        base_url: Option<&str>,
        dry_run: bool,
        output_format: &crate::cli::OutputFormat,
        jq_filter: Option<&str>,
        suppress_output: bool,
        request_policy: BatchRequestPolicy,
        http_clients: crate::engine::executor::HttpClientPool,
        provenance: Option<(&BatchOperation, &interpolation::VariableStore)>,
    ) -> Result<String, Error> {
        let summary = request_policy.summary_only
            && matches!(output_format, crate::cli::OutputFormat::Json)
            && jq_filter.is_none();
        let aggregates = !request_policy.collections.is_empty() || !request_policy.reads.is_empty();
        let result = Self::execute_batch_call(
            spec,
            operation,
            global_config,
            base_url,
            dry_run,
            request_policy,
            http_clients,
            provenance,
        )
        .await?;
        // The transport and cache check decoded keys before returning success.
        // Recheck synthesized results, which may add nesting around response data.
        let result = match result {
            crate::invocation::ExecutionResult::Success { body, .. }
            | crate::invocation::ExecutionResult::Cached { body, .. }
                if summary =>
            {
                if aggregates {
                    crate::response_json::parse_optional(&body)?;
                }
                return Ok(body);
            }
            other => other,
        };
        crate::cli::render::render_batch_execution_result(
            &result,
            output_format,
            jq_filter,
            suppress_output,
            operation,
        )
    }

    /// Executes a single operation from a batch
    #[allow(clippy::too_many_arguments)]
    async fn execute_batch_call(
        spec: &CachedSpec,
        operation: &BatchOperation,
        global_config: Option<&GlobalConfig>,
        base_url: Option<&str>,
        dry_run: bool,
        request_policy: BatchRequestPolicy,
        http_clients: crate::engine::executor::HttpClientPool,
        provenance: Option<(&BatchOperation, &interpolation::VariableStore)>,
    ) -> Result<crate::invocation::ExecutionResult, Error> {
        use crate::invocation::ExecutionContext;

        let BatchCall {
            call,
            server_var_args,
            resolved_headers,
        } = Self::build_batch_call(spec, operation, provenance)?;
        let repeated = operation
            .id
            .as_ref()
            .and_then(|id| request_policy.reads.get(id));
        Self::validate_batch_response_type(
            spec,
            &call.operation_id,
            request_policy.reads_only || repeated.is_some(),
        )?;
        let cache_config = Self::build_batch_cache_config(operation.use_cache)?;
        let retry_context = build_batch_retry_context(operation, global_config)?;

        let ctx = ExecutionContext {
            max_response_bytes: None,
            dry_run,
            idempotency_key: None,
            cache_config,
            retry_context,
            base_url: base_url.map(String::from),
            proxy_override: request_policy.proxy_override,
            no_validate_parameters: request_policy.no_validate_parameters,
            http_clients,
            global_config: global_config.cloned(),
            server_var_args,
            auto_paginate: false,
        };

        if let Some(read) = repeated {
            return Box::pin(read.execute(
                spec,
                call,
                ctx,
                resolved_headers,
                request_policy.limiter.as_deref(),
            ))
            .await;
        }
        let collect = operation
            .id
            .as_ref()
            .and_then(|id| request_policy.collections.get(id));
        if let Some(field) = collect {
            Box::pin(collect::execute(
                spec,
                call,
                ctx,
                resolved_headers,
                field,
                request_policy.limiter.as_deref(),
            ))
            .await
        } else {
            crate::engine::executor::execute_with_resolved_headers(
                spec,
                call,
                ctx,
                resolved_headers,
            )
            .await
        }
    }
}

fn batch_operation_matches(
    spec: &CachedSpec,
    operation: &BatchOperation,
    extra_body_file: &[String],
) -> Result<clap::ArgMatches, Error> {
    let command = generator::generate_batch_command_tree(spec, &operation.args)?;
    let extra_headers = batch_header_arguments(&operation.headers)?;
    command
        .try_get_matches_from(
            std::iter::once(crate::constants::CLI_ROOT_COMMAND.to_string())
                .chain(operation.args.clone())
                .chain(extra_body_file.iter().cloned())
                .chain(extra_headers),
        )
        .map_err(|_| {
            Error::invalid_command(
                crate::constants::CONTEXT_BATCH,
                "Invalid batch operation arguments",
            )
        })
}

fn batch_body_file_arguments(operation: &BatchOperation) -> Vec<String> {
    operation
        .body_file
        .as_deref()
        .map(|path| vec!["--body-file".to_string(), path.to_string()])
        .unwrap_or_default()
}

/// Validate map names and emit a stable overlay order before CLI translation.
fn batch_header_arguments(
    headers: &std::collections::HashMap<String, String>,
) -> Result<Vec<String>, Error> {
    let mut sorted: Vec<_> = headers.iter().collect();
    sorted.sort_by_key(|(name, _)| *name);
    let mut arguments = Vec::new();
    for (name, value) in sorted {
        reqwest::header::HeaderName::from_bytes(name.as_bytes())
            .map_err(|error| Error::invalid_header_name(name, error.to_string()))?;
        arguments.extend(["--header".to_string(), format!("{name}: {value}")]);
    }
    Ok(arguments)
}

/// Apply metadata defaults before graph resolution/interpolation. Operation maps
/// override defaults case-insensitively; explicit header arguments overlay both.
fn apply_batch_header_defaults(batch: &mut BatchFile) {
    let Some(defaults) = batch
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.defaults.as_ref())
    else {
        return;
    };
    let mut headers: Vec<_> = defaults.headers.iter().collect();
    headers.sort_by_key(|(name, _)| *name);
    for operation in &mut batch.operations {
        apply_operation_header_defaults(operation, &headers, defaults.use_cache);
    }
}

fn apply_operation_header_defaults(
    operation: &mut BatchOperation,
    headers: &[(&String, &String)],
    use_cache: Option<bool>,
) {
    for (name, value) in headers {
        if !operation
            .headers
            .keys()
            .any(|key| key.eq_ignore_ascii_case(name))
        {
            operation.headers.insert((*name).clone(), (*value).clone());
        }
    }
    operation.use_cache = operation.use_cache.or(use_cache);
}

/// Builds a `RetryContext` from batch operation settings and global configuration.
/// Operation-level settings take precedence over global config defaults.
#[allow(clippy::cast_possible_truncation)]
fn build_batch_retry_context(
    operation: &BatchOperation,
    global_config: Option<&GlobalConfig>,
) -> Result<Option<RetryContext>, Error> {
    let defaults = global_config.map(|c| &c.retry_defaults);
    let max_attempts = operation
        .retry
        .or_else(|| defaults.map(|d| d.max_attempts))
        .unwrap_or(0);

    if max_attempts == 0 {
        return Ok(None);
    }

    let initial_delay_ms = resolve_retry_delay_ms(
        operation.retry_delay.as_deref(),
        defaults.map_or(500, |d| d.initial_delay_ms),
    )?;
    let max_delay_ms = resolve_retry_delay_ms(
        operation.retry_max_delay.as_deref(),
        defaults.map_or(30_000, |d| d.max_delay_ms),
    )?;

    Ok(Some(RetryContext {
        max_attempts,
        initial_delay_ms,
        max_delay_ms,
        force_retry: operation.force_retry,
        method: None,               // Will be determined in executor
        has_idempotency_key: false, // The executor checks the final request headers
    }))
}

fn resolve_retry_delay_ms(delay: Option<&str>, default_ms: u64) -> Result<u64, Error> {
    delay.map_or_else(|| Ok(default_ms), parse_retry_delay_ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retry_delay_rejects_millisecond_overflow() {
        assert!(resolve_retry_delay_ms(Some("18446744073709552s"), 500).is_err());
        assert!(resolve_retry_delay_ms(Some("307445734561826m"), 30_000).is_err());
        assert_eq!(
            resolve_retry_delay_ms(Some("18446744073709551615ms"), 500).unwrap(),
            u64::MAX
        );
        assert_eq!(resolve_retry_delay_ms(None, 500).unwrap(), 500);
    }

    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn batch_environment_header_defaults_and_capture_precedence() {
        let mut batch: BatchFile = serde_json::from_value(serde_json::json!({
            "metadata": {"defaults": {"headers": {"X-Unknown": "${DEFAULT}", "X-Default": "${OTHER}"}, "use_cache": true}},
            "operations": [{"id": "consumer", "args": ["users", "list"], "headers": {"x-unknown": "{{reference}}"}}]
        })).unwrap();
        apply_batch_header_defaults(&mut batch);
        let operation = &batch.operations[0];
        assert_eq!(operation.headers.len(), 2);
        assert_eq!(operation.headers["x-unknown"], "{{reference}}");
        assert_eq!(operation.use_cache, Some(true));
        let mut store = interpolation::VariableStore::default();
        store
            .scalars
            .insert("reference".into(), "${CAPTURED}".into());
        let resolved =
            BatchProcessor::interpolate_batch_operation(operation, &store, "consumer").unwrap();
        assert_eq!(resolved.headers["x-unknown"], "${CAPTURED}");
    }

    #[test]
    fn batch_header_map_names_are_validated_without_inputs() {
        for name in ["", "X:Injected", "X\nName", "X Name"] {
            let headers = std::collections::HashMap::from([(
                name.to_string(),
                "synthetic-private".to_string(),
            )]);
            let error = batch_header_arguments(&headers).unwrap_err();
            assert!(!format!("{error:?} {error}").contains("synthetic-private"));
        }
    }

    #[tokio::test]
    async fn test_parse_batch_file_json() {
        let batch_content = r#"{
            "metadata": {
                "name": "Test batch",
                "description": "A test batch file"
            },
            "operations": [
                {
                    "id": "op1",
                    "args": ["users", "list"],
                    "description": "List all users"
                },
                {
                    "id": "op2", 
                    "args": ["users", "get", "--user-id", "123"],
                    "description": "Get user 123"
                }
            ]
        }"#;

        let mut temp_file = NamedTempFile::new().unwrap();
        temp_file.write_all(batch_content.as_bytes()).unwrap();

        let batch_file = BatchProcessor::parse_batch_file(temp_file.path())
            .await
            .unwrap();

        assert_eq!(batch_file.operations.len(), 2);
        assert_eq!(batch_file.operations[0].args, vec!["users", "list"]);
        assert_eq!(
            batch_file.operations[1].args,
            vec!["users", "get", "--user-id", "123"]
        );
    }

    #[tokio::test]
    async fn test_parse_batch_file_yaml() {
        let batch_content = r#"
metadata:
  name: Test batch
  description: A test batch file
operations:
  - id: op1
    args: [users, list]
    description: List all users
  - id: op2
    args: [users, get, --user-id, "123"]
    description: Get user 123
"#;

        let mut temp_file = NamedTempFile::new().unwrap();
        temp_file.write_all(batch_content.as_bytes()).unwrap();

        let batch_file = BatchProcessor::parse_batch_file(temp_file.path())
            .await
            .unwrap();

        assert_eq!(batch_file.operations.len(), 2);
        assert_eq!(batch_file.operations[0].args, vec!["users", "list"]);
        assert_eq!(
            batch_file.operations[1].args,
            vec!["users", "get", "--user-id", "123"]
        );
    }

    #[test]
    fn test_batch_config_default() {
        let config = BatchConfig::default();
        assert_eq!(config.max_concurrency, 5);
        assert_eq!(config.rate_limit, None);
        assert!(config.continue_on_error);
        assert!(config.show_progress);
    }

    #[test]
    fn test_batch_processor_creation() {
        let config = BatchConfig {
            max_concurrency: 10,
            rate_limit: Some(5),
            continue_on_error: false,
            show_progress: false,
            suppress_output: false,
        };

        let processor = BatchProcessor::new(config);
        assert_eq!(processor.semaphore.available_permits(), 10);
        assert!(processor.rate_limiter.is_some());
    }

    #[test]
    fn test_build_batch_retry_context_prefers_operation_values() {
        let operation = BatchOperation {
            retry: Some(3),
            retry_delay: Some("2s".to_string()),
            retry_max_delay: Some("5s".to_string()),
            force_retry: true,
            ..Default::default()
        };

        let mut global_config = GlobalConfig::default();
        global_config.retry_defaults.max_attempts = 7;
        global_config.retry_defaults.initial_delay_ms = 1_000;
        global_config.retry_defaults.max_delay_ms = 10_000;

        let retry_context = build_batch_retry_context(&operation, Some(&global_config))
            .expect("retry context should build")
            .expect("retry should be enabled");

        assert_eq!(retry_context.max_attempts, 3);
        assert_eq!(retry_context.initial_delay_ms, 2_000);
        assert_eq!(retry_context.max_delay_ms, 5_000);
        assert!(retry_context.force_retry);
        assert!(!retry_context.has_idempotency_key);
    }

    #[test]
    fn test_build_batch_retry_context_uses_global_defaults() {
        let operation = BatchOperation {
            retry: None,
            retry_delay: None,
            retry_max_delay: None,
            force_retry: false,
            ..Default::default()
        };

        let mut global_config = GlobalConfig::default();
        global_config.retry_defaults.max_attempts = 4;
        global_config.retry_defaults.initial_delay_ms = 750;
        global_config.retry_defaults.max_delay_ms = 5_500;

        let retry_context = build_batch_retry_context(&operation, Some(&global_config))
            .expect("retry context should build")
            .expect("retry should be enabled");

        assert_eq!(retry_context.max_attempts, 4);
        assert_eq!(retry_context.initial_delay_ms, 750);
        assert_eq!(retry_context.max_delay_ms, 5_500);
        assert!(!retry_context.force_retry);
        assert!(!retry_context.has_idempotency_key);
    }

    #[test]
    fn test_build_batch_retry_context_disables_when_attempts_are_zero() {
        let operation = BatchOperation::default();
        let global_config = GlobalConfig::default();

        assert!(build_batch_retry_context(&operation, Some(&global_config))
            .expect("retry context should build")
            .is_none());
    }
}
