//! CLI translation layer: converts clap `ArgMatches` into domain types.
//!
//! This module bridges the clap-specific parsing world with the
//! CLI-agnostic [`OperationCall`] and [`ExecutionContext`] types used
//! by the execution engine.

use crate::cache::models::{CachedCommand, CachedParameter, CachedSpec};
use crate::cli::ExecutionFlags;
use crate::config::models::GlobalConfig;
use crate::constants;
use crate::duration::parse_retry_delay_ms;
use crate::engine::executor::RetryContext;
use crate::error::Error;
use crate::invocation::{ExecutionContext, OperationCall, ProxyOverride, RequestBody};
use crate::response_cache::CacheConfig;
use crate::utils::to_kebab_case;
use clap::ArgMatches;
use std::collections::HashMap;
use std::io::Read as _;
use std::path::PathBuf;
use std::time::Duration;

fn operation_translation_is_sensitive(
    spec: &CachedSpec,
    operation: &CachedCommand,
    ctx: Option<&ExecutionContext>,
    header_params: &HashMap<String, String>,
    custom_headers: &[String],
) -> bool {
    crate::logging::custom_headers_reference_environment(custom_headers)
        || ctx.is_some_and(|ctx| {
            crate::engine::executor::preparation_transport_is_sensitive(spec, ctx)
        })
        || crate::logging::operation_preparation_is_sensitive(
            spec,
            operation,
            header_params.keys().map(String::as_str).chain(
                custom_headers.iter().filter_map(|header: &String| {
                    header.split_once(':').map(|(name, _)| name.trim())
                }),
            ),
        )
}

/// Converts clap `ArgMatches` (from a dynamically generated command tree)
/// into a CLI-agnostic [`OperationCall`].
///
/// Walks the subcommand hierarchy to identify the operation, then extracts
/// path, query, and header parameters, the request body, and any custom
/// headers.
///
/// # Errors
///
/// Returns an error if the operation cannot be found in the spec.
pub fn matches_to_operation_call(
    spec: &CachedSpec,
    matches: &ArgMatches,
) -> Result<OperationCall, Error> {
    matches_to_operation_call_with_context(spec, matches, None)
}

/// Operation adapter with selected transport sensitivity for early body errors.
/// The public context-free adapter remains compatible for SDK/legacy callers.
pub(crate) fn matches_to_operation_call_with_context(
    spec: &CachedSpec,
    matches: &ArgMatches,
    ctx: Option<&ExecutionContext>,
) -> Result<OperationCall, Error> {
    let (operation, current_matches) = find_operation_from_matches(spec, matches)?;

    // Extract parameters by location
    let mut path_params = HashMap::new();
    let mut query_params = HashMap::new();
    let mut header_params = HashMap::new();

    for param in &operation.parameters {
        extract_param(
            param,
            current_matches,
            &mut path_params,
            &mut query_params,
            &mut header_params,
        );
    }

    // Extract custom headers from --header/-H flags
    let custom_headers: Vec<String> = current_matches
        .try_get_many::<String>("header")
        .ok()
        .flatten()
        .map(|values| values.cloned().collect())
        .unwrap_or_default();

    let sensitive =
        operation_translation_is_sensitive(spec, operation, ctx, &header_params, &custom_headers);
    let body = extract_operation_body(operation, current_matches, sensitive)?;

    Ok(OperationCall {
        pagination_url: None,
        operation_id: operation.operation_id.clone(),
        path_params,
        query_params,
        header_params,
        body,
        custom_headers,
    })
}

/// Resolves the matched operation and returns its `operation_id`.
///
/// Unlike [`matches_to_operation_call`], this does not attempt to parse or
/// validate request body content, making it suitable for purely metadata-driven
/// flows like `--show-examples`.
///
/// # Errors
///
/// Returns an error if no matching operation can be resolved from the
/// subcommand hierarchy.
pub fn matches_to_operation_id(spec: &CachedSpec, matches: &ArgMatches) -> Result<String, Error> {
    let (operation, _) = find_operation_from_matches(spec, matches)?;
    Ok(operation.operation_id.clone())
}

/// Walks the clap hierarchy and resolves the target operation plus deepest matches.
fn find_operation_from_matches<'a>(
    spec: &'a CachedSpec,
    matches: &'a ArgMatches,
) -> Result<(&'a CachedCommand, &'a ArgMatches), Error> {
    let (subcommand_path, current_matches) = collect_subcommand_path(matches);

    let operation_name = subcommand_path
        .last()
        .ok_or_else(|| operation_not_found_error(spec, "unknown"))?;
    let group_name = group_name_from_subcommand_path(&subcommand_path);

    let operation = resolve_operation_from_path(spec, group_name, operation_name)
        .ok_or_else(|| operation_not_found_error(spec, operation_name))?;

    Ok((operation, current_matches))
}

fn collect_subcommand_path(matches: &ArgMatches) -> (Vec<String>, &ArgMatches) {
    let mut current_matches = matches;
    let mut subcommand_path = Vec::new();

    while let Some((name, sub_matches)) = current_matches.subcommand() {
        subcommand_path.push(name.to_string());
        current_matches = sub_matches;
    }

    (subcommand_path, current_matches)
}

fn group_name_from_subcommand_path(subcommand_path: &[String]) -> Option<&String> {
    // Dynamic tree shape is: <group> <operation>.
    subcommand_path
        .len()
        .checked_sub(2)
        .and_then(|idx| subcommand_path.get(idx))
}

/// A scheduling hint only. The resolved request method is checked again before dispatch.
pub(crate) fn static_batch_read(spec: &CachedSpec, args: &[String]) -> bool {
    let [group, name, ..] = args else {
        return false;
    };
    let literal = |s: &str| !s.starts_with('-') && !s.contains("{{");
    literal(group)
        && literal(name)
        && resolve_operation_from_path(spec, Some(group), name)
            .is_some_and(|command| command.method.eq_ignore_ascii_case("GET"))
}

fn resolve_operation_from_path<'a>(
    spec: &'a CachedSpec,
    group_name: Option<&String>,
    operation_name: &str,
) -> Option<&'a CachedCommand> {
    spec.commands
        .iter()
        .find(|cmd| matches_effective_command_path(cmd, group_name, operation_name))
        // Backward-compatible fallback: resolve by operation name only.
        // This supports existing tests and any callers that manually construct
        // `ArgMatches` without a generator-consistent group segment.
        .or_else(|| {
            spec.commands
                .iter()
                .find(|cmd| matches_effective_command_path(cmd, None, operation_name))
        })
}

fn operation_not_found_error(spec: &CachedSpec, operation_name: &str) -> Error {
    let suggestions = crate::suggestions::suggest_similar_operations(spec, operation_name);
    Error::operation_not_found_with_suggestions(operation_name.to_string(), &suggestions)
}

/// Returns true when a command matches a parsed group/operation subcommand path.
fn matches_effective_command_path(
    command: &CachedCommand,
    group_name: Option<&String>,
    operation_name: &str,
) -> bool {
    let operation_matches = effective_operation_name(command) == operation_name
        || command
            .aliases
            .iter()
            .any(|alias| to_kebab_case(alias) == operation_name);

    if !operation_matches {
        return false;
    }

    group_name.is_none_or(|group| effective_group_name(command) == *group)
}

/// Computes the effective group name used by the command tree generator.
fn effective_group_name(command: &CachedCommand) -> String {
    command.display_group.as_ref().map_or_else(
        || {
            if command.name.is_empty() {
                constants::DEFAULT_GROUP.to_string()
            } else {
                to_kebab_case(&command.name)
            }
        },
        |group| to_kebab_case(group),
    )
}

/// Computes the effective operation name used by the command tree generator.
fn effective_operation_name(command: &CachedCommand) -> String {
    command.display_name.as_ref().map_or_else(
        || {
            if command.operation_id.is_empty() {
                command.method.to_lowercase()
            } else {
                to_kebab_case(&command.operation_id)
            }
        },
        |name| to_kebab_case(name),
    )
}

/// Extracts a single parameter value from matches and inserts it into the
/// appropriate map based on its `OpenAPI` location.
fn extract_param(
    param: &CachedParameter,
    matches: &ArgMatches,
    path_params: &mut HashMap<String, String>,
    query_params: &mut HashMap<String, String>,
    header_params: &mut HashMap<String, String>,
) {
    let target = match param.location.as_str() {
        "path" => path_params,
        "query" => query_params,
        "header" => header_params,
        _ => return,
    };

    let is_boolean = param.schema_type.as_ref().is_some_and(|t| t == "boolean");

    if !is_boolean {
        // Non-boolean: extract string value (must be checked first to avoid
        // get_flag panic on non-boolean args)
        let Some(value) = matches.try_get_one::<String>(&param.name).ok().flatten() else {
            return;
        };
        target.insert(param.name.clone(), value.clone());
        return;
    }

    if param.location == "path" {
        target.insert(
            param.name.clone(),
            matches.get_flag(&param.name).to_string(),
        );
    } else if let Some(value) = matches.get_one::<bool>(&param.name) {
        target.insert(param.name.clone(), value.to_string());
    }
}

/// Keep anonymous body diagnostics useful, but bound errors that precede active
/// operation/transport authentication. File paths and parser text are untrusted.
fn extract_operation_body(
    operation: &CachedCommand,
    matches: &ArgMatches,
    sensitive: bool,
) -> Result<Option<RequestBody>, Error> {
    extract_body(operation.request_body.as_ref(), matches).map_err(|error| {
        if sensitive {
            error.omit_diagnostic_inputs(
                "Request body preparation failed (input omitted)",
                "Check the body format and that the body file or stdin is readable.",
            )
        } else {
            error
        }
    })
}

/// Extracts a JSON or binary request body without changing its wire representation.
fn extract_body(
    request_body: Option<&crate::cache::models::CachedRequestBody>,
    matches: &ArgMatches,
) -> Result<Option<RequestBody>, Error> {
    let Some(request_body) = request_body else {
        return Ok(None);
    };

    let inline_body = matches.try_get_one::<String>("body").ok().flatten();
    if request_body.is_binary() && inline_body.is_some() {
        return Err(Error::validation_error(
            "Binary request bodies require --body-file PATH or --body-file -; --body accepts JSON only",
        ));
    }
    if request_body.is_binary() {
        return matches
            .try_get_one::<String>("body-file")
            .ok()
            .flatten()
            .map(|path| read_binary_body_file(path).map(RequestBody::Binary))
            .transpose();
    }

    if let Some(path) = matches.try_get_one::<String>("body-file").ok().flatten() {
        return read_json_body_file(path).map(RequestBody::Json).map(Some);
    }

    matches
        .get_one::<String>("body")
        .map(|body_value| validate_inline_body(body_value).map(RequestBody::Json))
        .transpose()
}

fn read_binary_body_file(path: &str) -> Result<Vec<u8>, Error> {
    if path == "-" {
        let mut bytes = Vec::new();
        std::io::stdin()
            .read_to_end(&mut bytes)
            .map_err(|e| Error::io_error(format!("Failed to read body from stdin: {e}")))?;
        return Ok(bytes);
    }
    std::fs::read(path)
        .map_err(|e| Error::io_error(format!("Failed to read body file '{path}': {e}")))
}

fn read_json_body_file(path: &str) -> Result<String, Error> {
    let raw = if path == "-" {
        let mut buf = String::new();
        std::io::stdin()
            .read_to_string(&mut buf)
            .map_err(|e| Error::io_error(format!("Failed to read body from stdin: {e}")))?;
        buf
    } else {
        std::fs::read_to_string(path)
            .map_err(|e| Error::io_error(format!("Failed to read body file '{path}': {e}")))?
    };

    let content = raw.trim_end();
    validate_json_body(content)?;
    Ok(content.to_owned())
}

fn validate_inline_body(body_value: &str) -> Result<String, Error> {
    validate_json_body(body_value)?;
    Ok(body_value.to_owned())
}

fn validate_json_body(body: &str) -> Result<(), Error> {
    let _: serde_json::Value =
        serde_json::from_str(body).map_err(|e| Error::invalid_json_body(e.to_string()))?;
    Ok(())
}

/// Extracts server variable arguments from CLI matches.
#[must_use]
pub fn extract_server_var_args(matches: &ArgMatches) -> Vec<String> {
    matches
        .try_get_many::<String>("server-var")
        .ok()
        .flatten()
        .map(|values| values.cloned().collect())
        .unwrap_or_default()
}

/// Returns true if the `--show-examples` flag is set in the operation's matches.
#[must_use]
pub fn has_show_examples_flag(matches: &ArgMatches) -> bool {
    // Walk to the deepest subcommand
    let mut current = matches;
    while let Some((_name, sub)) = current.subcommand() {
        current = sub;
    }

    current.try_contains_id("show-examples").unwrap_or(false) && current.get_flag("show-examples")
}

/// Builds an [`ExecutionContext`] from CLI flags and optional global config.
///
/// # Errors
///
/// Returns an error if duration parsing fails for retry delay values.
#[allow(clippy::cast_possible_truncation)]
pub fn cli_to_execution_context(
    execution: &ExecutionFlags,
    global_config: Option<GlobalConfig>,
) -> Result<ExecutionContext, Error> {
    let config_dir = if let Ok(dir) = std::env::var(crate::constants::ENV_APERTURE_CONFIG_DIR) {
        PathBuf::from(dir)
    } else {
        crate::config::manager::get_config_dir()?
    };

    // Build cache config from CLI flags
    let cache_config = if execution.no_cache {
        None
    } else {
        Some(CacheConfig {
            cache_dir: config_dir
                .join(crate::constants::DIR_CACHE)
                .join(crate::constants::DIR_RESPONSES),
            default_ttl: Duration::from_secs(execution.cache_ttl.unwrap_or(300)),
            max_entries: 1000,
            enabled: execution.cache || execution.cache_ttl.is_some(),
            allow_authenticated: false,
        })
    };

    let global_config = resolve_execution_defaults(execution, global_config);

    // Build retry context
    let retry_context = build_retry_context(execution, global_config.as_ref())?;

    let proxy_override = proxy_override_from_execution_flags(execution);

    Ok(ExecutionContext {
        max_response_bytes: None,
        http_clients: crate::engine::executor::HttpClientPool::default(),
        dry_run: execution.dry_run,
        no_validate_parameters: execution.no_validate_parameters,
        idempotency_key: execution.idempotency_key.clone(),
        cache_config,
        retry_context,
        base_url: None, // Resolved by BaseUrlResolver
        proxy_override,
        global_config,
        server_var_args: Vec::new(), // Populated from dynamic matches in the caller
        auto_paginate: execution.auto_paginate,
    })
}

/// Resolves per-invocation proxy behavior from CLI flags.
#[must_use]
pub fn proxy_override_from_execution_flags(execution: &ExecutionFlags) -> ProxyOverride {
    if execution.no_proxy {
        ProxyOverride::Disable
    } else if let Some(proxy) = &execution.proxy {
        ProxyOverride::Use(proxy.clone())
    } else {
        ProxyOverride::Default
    }
}

/// Builds a [`RetryContext`] from CLI flags and global configuration.
///
/// CLI flags take precedence over global config defaults.
#[allow(clippy::cast_possible_truncation)]
fn build_retry_context(
    execution: &ExecutionFlags,
    global_config: Option<&GlobalConfig>,
) -> Result<Option<RetryContext>, Error> {
    let defaults = global_config.map(|c| &c.retry_defaults);
    let max_attempts = resolve_retry_attempts(execution.retry, defaults.map(|d| d.max_attempts));

    if max_attempts == 0 {
        return Ok(None);
    }

    let initial_delay_ms = resolve_retry_delay_ms(
        execution.retry_delay.as_deref(),
        defaults.map_or(500, |d| d.initial_delay_ms),
    )?;
    let max_delay_ms = resolve_retry_delay_ms(
        execution.retry_max_delay.as_deref(),
        defaults.map_or(30_000, |d| d.max_delay_ms),
    )?;

    Ok(Some(RetryContext {
        max_attempts,
        initial_delay_ms,
        max_delay_ms,
        force_retry: execution.force_retry,
        method: None, // Determined by executor at execution time
        has_idempotency_key: execution.idempotency_key.is_some(),
    }))
}

fn resolve_retry_attempts(explicit: Option<u32>, default: Option<u32>) -> u32 {
    explicit.or(default).unwrap_or(0)
}

fn resolve_retry_delay_ms(delay: Option<&str>, default_ms: u64) -> Result<u64, Error> {
    delay.map_or_else(
        || Ok(default_ms),
        |delay_str| {
            parse_retry_delay_ms(delay_str).map_err(|error| {
                error.omit_diagnostic_inputs(
                    "Invalid retry delay (input omitted)",
                    "Use a duration such as 500ms, 1s, 30s or 1m.",
                )
            })
        },
    )
}

/// Explicit execution flags take precedence over persisted defaults.
pub(crate) fn resolve_execution_defaults(
    execution: &ExecutionFlags,
    global_config: Option<GlobalConfig>,
) -> Option<GlobalConfig> {
    if execution.timeout_secs.is_none() && execution.max_response_bytes.is_none() {
        return global_config;
    }
    let mut config = global_config.unwrap_or_default();
    config.default_timeout_secs = execution
        .timeout_secs
        .unwrap_or(config.default_timeout_secs);
    config.max_response_bytes = execution
        .max_response_bytes
        .unwrap_or(config.max_response_bytes);
    Some(config)
}

#[cfg(test)]
mod response_limit_tests {
    use super::*;
    use clap::Parser;

    fn flags(limit: Option<&str>) -> ExecutionFlags {
        let mut args = vec!["aperture", "api", "test"];
        if let Some(limit) = limit {
            args.extend(["--max-response-bytes", limit]);
        }
        let crate::cli::Commands::Api { execution, .. } = crate::cli::Cli::parse_from(args).command
        else {
            panic!("expected API command")
        };
        execution
    }

    #[test]
    fn response_limit_override_preserves_other_defaults() {
        let config = GlobalConfig {
            max_response_bytes: 8,
            default_timeout_secs: 71,
            ..Default::default()
        };
        let resolved = resolve_execution_defaults(&flags(Some("9")), Some(config.clone())).unwrap();
        assert_eq!(resolved.max_response_bytes, 9);
        assert_eq!(resolved.default_timeout_secs, 71);
        assert_eq!(
            resolve_execution_defaults(&flags(None), Some(config))
                .unwrap()
                .max_response_bytes,
            8
        );
        assert_eq!(
            resolve_execution_defaults(&flags(Some("9")), None)
                .unwrap()
                .max_response_bytes,
            9
        );
        assert!(resolve_execution_defaults(&flags(None), None).is_none());
    }
}

#[cfg(test)]
mod retry_duration_tests {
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
}
