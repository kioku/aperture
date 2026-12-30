//! Handlers for `aperture api`, `aperture run`, and batch operations.

use crate::batch::{BatchConfig, BatchProcessor};
use crate::cache::models::CachedSpec;
use crate::cli::{Cli, ExecutionFlags};
use crate::config::manager::{get_config_dir, ConfigManager};
use crate::config::models::GlobalConfig;
use crate::constants;
use crate::discovery_style::DiscoveryStyle;
use crate::engine::{executor, generator, loader};
use crate::error::Error;
use crate::fs::OsFileSystem;
use crate::output::{write_stdout_line, Output};
use crate::shortcuts::{ResolutionResult, ShortcutResolver};
use std::fmt::Write as _;
use std::path::PathBuf;

/// Writes a structured JSON error as the final NDJSON line when `--json-errors` is active.
fn emit_pagination_error_ndjson(cli: &Cli, writer: &mut impl std::io::Write, error: &Error) {
    if !cli.json_errors {
        return;
    }
    let Ok(json) = serde_json::to_string(&error.to_json()) else {
        return;
    };
    let _ = writeln!(writer, "{json}");
}

fn require_execution_flags(cli: &Cli) -> Result<&ExecutionFlags, Error> {
    cli.execution_flags().ok_or_else(|| {
        Error::invalid_command(
            "cli",
            "execution flags are only available for the 'api' and 'run' commands",
        )
    })
}

/// Resolves the output format from dynamic matches vs CLI global flag.
fn resolve_output_format(
    matches: &clap::ArgMatches,
    cli_format: &crate::cli::OutputFormat,
) -> crate::cli::OutputFormat {
    use clap::parser::ValueSource;

    let Some(format_str) = matches.get_one::<String>("format") else {
        return cli_format.clone();
    };

    // The dynamic command tree always sets a default of "json".
    // If clap reports this value came from a default (not user input),
    // preserve the top-level CLI format parsed by `Cli`.
    if matches.value_source("format") == Some(ValueSource::DefaultValue) {
        return cli_format.clone();
    }

    match format_str.as_str() {
        "json" => crate::cli::OutputFormat::Json,
        "yaml" => crate::cli::OutputFormat::Yaml,
        "table" => crate::cli::OutputFormat::Table,
        _ => cli_format.clone(),
    }
}

struct ApiCommandContext {
    config_dir: PathBuf,
    spec: CachedSpec,
    global_config: Option<GlobalConfig>,
}

fn load_api_command_context(
    context: &str,
    config: Option<&GlobalConfig>,
) -> Result<ApiCommandContext, Error> {
    let config_dir = if let Ok(dir) = std::env::var(constants::ENV_APERTURE_CONFIG_DIR) {
        PathBuf::from(dir)
    } else {
        get_config_dir()?
    };
    let cache_dir = config_dir.join(constants::DIR_CACHE);

    let global_config = config.cloned().or_else(|| {
        ConfigManager::with_fs(OsFileSystem, config_dir.clone())
            .load_global_config()
            .ok()
    });

    let spec = loader::load_cached_spec(&cache_dir, context).map_err(|e| match e {
        Error::Io(_) => Error::spec_not_found(context),
        _ => e,
    })?;

    Ok(ApiCommandContext {
        config_dir,
        spec,
        global_config,
    })
}

fn handle_describe_json_command(
    context: &str,
    command_context: &ApiCommandContext,
    execution: &ExecutionFlags,
) -> Result<(), Error> {
    let specs_dir = command_context.config_dir.join(constants::DIR_SPECS);
    let spec_path = specs_dir.join(format!("{context}.yaml"));
    if !spec_path.exists() {
        return Err(Error::spec_not_found(context));
    }
    let spec_content = std::fs::read_to_string(&spec_path)?;
    let openapi_spec = crate::spec::parse_openapi(&spec_content)
        .map_err(|e| Error::invalid_config(format!("Failed to parse OpenAPI spec: {e}")))?;
    let manifest = crate::agent::generate_capability_manifest_from_openapi(
        context,
        &openapi_spec,
        &command_context.spec,
        command_context.global_config.as_ref(),
    )?;
    let output = match &execution.jq {
        Some(jq_filter) => executor::apply_jq_filter(&manifest, jq_filter)?,
        None => manifest,
    };
    write_stdout_line(&output)
}

async fn handle_batch_file_command(
    context: &str,
    batch_file_path: &str,
    command_context: &ApiCommandContext,
    cli: &Cli,
    execution: &ExecutionFlags,
) -> Result<(), Error> {
    execute_batch_operations(
        context,
        batch_file_path,
        &command_context.spec,
        command_context.global_config.as_ref(),
        cli,
        execution,
    )
    .await
}

fn handle_show_examples_command(
    context: &str,
    matches: &clap::ArgMatches,
    command_context: &ApiCommandContext,
) -> Result<(), Error> {
    let operation_id =
        crate::cli::translate::matches_to_operation_id(&command_context.spec, matches)?;
    let operation = command_context
        .spec
        .commands
        .iter()
        .find(|cmd| cmd.operation_id == operation_id)
        .ok_or_else(|| Error::spec_not_found(context))?;
    crate::cli::render::render_examples(context, operation)
}

fn render_api_context_landing(context: &str, spec: &CachedSpec) -> Result<(), Error> {
    let style = DiscoveryStyle::for_stdout();
    let mut specs = std::collections::BTreeMap::new();
    specs.insert(context.to_string(), spec.clone());

    let doc_gen = crate::docs::DocumentationGenerator::new(specs);
    let mut overview = doc_gen.generate_api_overview_styled(context, style)?;

    writeln!(overview, "## {}\n", style.heading("Next Steps")).ok();
    writeln!(
        overview,
        "- {} `aperture search \"<keyword>\" --api {context}`",
        style.next_label("Discover by intent:")
    )
    .ok();
    writeln!(
        overview,
        "- {} `aperture commands {context}`",
        style.next_label("Inspect command paths:")
    )
    .ok();
    writeln!(
        overview,
        "- {} `aperture docs {context} <tag> <operation>`",
        style.next_label("Read operation docs:")
    )
    .ok();
    writeln!(
        overview,
        "- {} `aperture api {context} <tag> <operation> ...`",
        style.next_label("Execute an operation:")
    )
    .ok();
    writeln!(
        overview,
        "- {} `aperture api {context} --describe-json`",
        style.next_label("Machine manifest:")
    )
    .ok();

    write_stdout_line(&overview)
}

const LANDING_INCOMPATIBLE_GLOBAL_FLAGS: &[&str] = &[
    "--json-errors",
    "--dry-run",
    "--no-validate-parameters",
    "--idempotency-key",
    "--proxy",
    "--no-proxy",
    "--format",
    "--output-file",
    "--jq",
    "--batch-file",
    "--batch-strict",
    "--batch-collect",
    "--batch-concurrency",
    "--batch-rate-limit",
    "--cache",
    "--no-cache",
    "--cache-ttl",
    "--positional-args",
    "--auto-paginate",
    "--retry",
    "--retry-delay",
    "--retry-max-delay",
    "--force-retry",
];

fn has_explicit_flag(argv: &[String], flag: &str) -> bool {
    argv.iter()
        .any(|arg| arg == flag || arg.starts_with(&format!("{flag}=")))
}

fn has_explicit_landing_incompatible_global_flags(argv: &[String]) -> bool {
    LANDING_INCOMPATIBLE_GLOBAL_FLAGS
        .iter()
        .any(|flag| has_explicit_flag(argv, flag))
}

fn should_render_api_context_landing(args: &[String]) -> bool {
    if !args.is_empty() {
        return false;
    }

    let raw_argv: Vec<String> = std::env::args().collect();
    !has_explicit_landing_incompatible_global_flags(&raw_argv)
}

async fn execute_api_runtime(
    spec: &CachedSpec,
    matches: &clap::ArgMatches,
    cli: &Cli,
    execution: &ExecutionFlags,
    global_config: Option<GlobalConfig>,
) -> Result<(), Error> {
    let jq_filter = matches
        .get_one::<String>("jq")
        .map(String::as_str)
        .or(execution.jq.as_deref());
    let output_format = resolve_output_format(matches, &execution.format);
    let mut ctx = crate::cli::translate::cli_to_execution_context(execution, global_config)?;
    ctx.no_validate_parameters |= matches.get_flag("no-validate-parameters");
    ctx.server_var_args = crate::cli::translate::extract_server_var_args(matches);
    let call =
        crate::cli::translate::matches_to_operation_call_with_context(spec, matches, Some(&ctx))?;

    let operation = spec
        .commands
        .iter()
        .find(|operation| operation.operation_id == call.operation_id)
        .ok_or_else(|| Error::operation_not_found(call.operation_id.clone()))?;
    validate_binary_execution_options(
        operation,
        execution,
        jq_filter,
        &output_format,
        ctx.auto_paginate,
    )?;

    if ctx.auto_paginate {
        return execute_paginated_api_runtime(spec, call, ctx, cli, jq_filter, output_format).await;
    }

    execute_standard_api_runtime(
        spec,
        call,
        ctx,
        output_format,
        jq_filter,
        execution.output_file.as_deref(),
    )
    .await
}

fn validate_binary_execution_options(
    operation: &crate::cache::models::CachedCommand,
    execution: &ExecutionFlags,
    jq_filter: Option<&str>,
    output_format: &crate::cli::OutputFormat,
    auto_paginate: bool,
) -> Result<(), Error> {
    if operation.has_ambiguous_binary_response() {
        return Err(Error::validation_error(
            "Operation mixes binary and non-binary successful responses; execution is blocked before network access",
        ));
    }
    let binary_response = operation.has_binary_response();
    if !binary_response {
        return if execution.output_file.is_some() {
            Err(Error::validation_error(
                "--output-file is only supported for declared binary responses",
            ))
        } else {
            Ok(())
        };
    }
    if execution.output_file.is_none() {
        return Err(Error::validation_error(
            "Binary responses require --output-file PATH or --output-file -",
        ));
    }
    if jq_filter.is_some() {
        return Err(Error::validation_error(
            "--jq cannot be used with a binary response; use --output-file instead",
        ));
    }
    if !matches!(output_format, crate::cli::OutputFormat::Json) {
        return Err(Error::validation_error(
            "--format cannot be used with a binary response; bytes are written exactly",
        ));
    }
    if auto_paginate {
        return Err(Error::validation_error(
            "--auto-paginate cannot be used with a binary response",
        ));
    }
    Ok(())
}

async fn execute_paginated_api_runtime(
    spec: &CachedSpec,
    call: crate::invocation::OperationCall,
    ctx: crate::invocation::ExecutionContext,
    cli: &Cli,
    jq_filter: Option<&str>,
    output_format: crate::cli::OutputFormat,
) -> Result<(), Error> {
    if jq_filter.is_some() {
        tracing::warn!(name: "aperture.pagination_ignores_jq", "--jq is ignored with --auto-paginate; \
             pipe NDJSON output through an external jq process instead"
        );
    }
    if !matches!(output_format, crate::cli::OutputFormat::Json) {
        tracing::warn!(name: "aperture.pagination_ignores_format", "--format is ignored with --auto-paginate; output is always NDJSON");
    }

    let mut stdout = std::io::stdout();
    let result = crate::pagination::execute_paginated(spec, call, ctx, &mut stdout).await;
    match result {
        Ok(_) => Ok(()),
        Err(e) => {
            // When --json-errors is active, emit the error as the final NDJSON
            // line on stdout so pipeline consumers can detect mid-stream failure
            // without inspecting stderr.
            emit_pagination_error_ndjson(cli, &mut stdout, &e);
            Err(e)
        }
    }
}

async fn execute_standard_api_runtime(
    spec: &CachedSpec,
    call: crate::invocation::OperationCall,
    ctx: crate::invocation::ExecutionContext,
    output_format: crate::cli::OutputFormat,
    jq_filter: Option<&str>,
    output_file: Option<&str>,
) -> Result<(), Error> {
    let result = executor::execute(spec, call, ctx).await?;

    crate::cli::render::render_result_with_binary_destination(
        &result,
        &output_format,
        jq_filter,
        output_file,
    )?;
    Ok(())
}

fn parse_dynamic_matches(
    context: &str,
    spec: &CachedSpec,
    args: &[String],
    use_positional_args: bool,
) -> Result<clap::ArgMatches, clap::Error> {
    generator::generate_invocation_command_tree(spec, context, args, use_positional_args)
        .try_get_matches_from(
            std::iter::once(constants::CLI_ROOT_COMMAND.to_string()).chain(args.iter().cloned()),
        )
}

fn parse_dynamic_matches_relaxed(
    context: &str,
    spec: &CachedSpec,
    args: &[String],
    use_positional_args: bool,
) -> Result<clap::ArgMatches, clap::Error> {
    generator::generate_invocation_command_tree(spec, context, args, use_positional_args)
        .ignore_errors(true)
        .try_get_matches_from(
            std::iter::once(constants::CLI_ROOT_COMMAND.to_string()).chain(args.iter().cloned()),
        )
}

fn is_help_control_flow(error: &clap::Error) -> bool {
    matches!(
        error.kind(),
        clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
    )
}

fn should_attempt_examples_fallback(args: &[String], parse_error: &clap::Error) -> bool {
    args.iter().any(|arg| arg == "--show-examples")
        && parse_error.kind() == clap::error::ErrorKind::MissingRequiredArgument
}

const RESERVED_EXECUTION_FLAGS: &[(&str, bool)] = &[
    ("--api", true),
    ("--describe-json", false),
    ("--dry-run", false),
    ("--no-validate-parameters", false),
    ("--idempotency-key", true),
    ("--proxy", true),
    ("--no-proxy", false),
    ("--format", true),
    ("--output-file", true),
    ("--jq", true),
    ("--batch-file", true),
    ("--batch-strict", false),
    ("--batch-collect", true),
    ("--batch-concurrency", true),
    ("--timeout-secs", true),
    ("--max-response-bytes", true),
    ("--batch-rate-limit", true),
    ("--cache", false),
    ("--no-cache", false),
    ("--cache-ttl", true),
    ("--positional-args", false),
    ("--auto-paginate", false),
    ("--retry", true),
    ("--retry-delay", true),
    ("--retry-max-delay", true),
    ("--force-retry", false),
    ("--json-errors", false),
    ("--quiet", false),
];

fn parse_long_flag(arg: &str) -> Option<(&str, bool)> {
    if !arg.starts_with("--") {
        return None;
    }

    match arg.split_once('=') {
        Some((flag, _)) => Some((flag, true)),
        None => Some((arg, false)),
    }
}

fn reserved_execution_flag(flag: &str) -> Option<(&'static str, bool)> {
    RESERVED_EXECUTION_FLAGS
        .iter()
        .find(|(name, _)| *name == flag)
        .copied()
}

fn find_misplaced_execution_flag_after_operation_path_started(
    args: &[String],
) -> Option<&'static str> {
    let mut operation_path_started = false;
    let mut index = 0;

    while index < args.len() {
        let arg = &args[index];

        let Some((flag, has_inline_value)) = parse_long_flag(arg) else {
            if !arg.starts_with('-') {
                operation_path_started = true;
            }
            index += 1;
            continue;
        };

        let Some((canonical_flag, takes_value)) = reserved_execution_flag(flag) else {
            index += 1;
            continue;
        };

        if operation_path_started {
            return Some(canonical_flag);
        }

        if takes_value && !has_inline_value && index + 1 < args.len() {
            index += 1;
        }

        index += 1;
    }

    None
}

fn misplaced_execution_flag_hint_for_flag(context: &str, flag: &str) -> String {
    if flag == "--api" {
        return format!(
            "Detected `--api` after shortcut arguments. Place it before the shortcut, for example: `aperture run --api {context} <shortcut> ...`"
        );
    }

    let example_flag = if reserved_execution_flag(flag).is_some_and(|(_, takes_value)| takes_value)
    {
        format!("{flag} <value>")
    } else {
        flag.to_string()
    };

    format!(
        "Detected `{flag}` after the operation path. Place execution flags before `<tag> <operation>`, for example: `aperture api {context} {example_flag} <tag> <operation> ...`"
    )
}

fn build_misplaced_execution_flag_hint(context: &str, args: &[String]) -> Option<String> {
    find_misplaced_execution_flag_after_operation_path_started(args)
        .map(|flag| misplaced_execution_flag_hint_for_flag(context, flag))
}

fn invalid_dynamic_parse_error(context: &str, args: &[String], parse_error: &clap::Error) -> Error {
    let parse_error_text = parse_error.to_string();
    // clap renders untrusted values, argument names and suggestions. Before
    // operation selection there is no credential context, so retain only its
    // finite error category, plus our existing static placement guidance.
    let reason = match parse_error.kind() {
        clap::error::ErrorKind::ArgumentConflict => {
            "Operation arguments conflict or cannot be used multiple times (input omitted)"
                .to_string()
        }
        kind => format!("Invalid operation arguments ({kind:?}; input omitted)"),
    };
    let base_error = Error::invalid_command(context, reason);

    if parse_error.kind() != clap::error::ErrorKind::UnknownArgument {
        return base_error;
    }

    let Some(flag) = find_misplaced_execution_flag_after_operation_path_started(args) else {
        return base_error;
    };

    if !parse_error_text.contains(flag) {
        return base_error;
    }

    let Some(hint) = build_misplaced_execution_flag_hint(context, args) else {
        return base_error;
    };

    base_error.with_suggestion(&hint)
}

fn render_clap_control_flow_output(parse_error: &clap::Error) -> Result<(), Error> {
    parse_error
        .print()
        .map_err(|e| Error::io_error(format!("Failed to print command help: {e}")))
}

fn parse_matches_with_examples_fallback(
    context: &str,
    spec: &CachedSpec,
    args: &[String],
    use_positional_args: bool,
) -> Result<Option<clap::ArgMatches>, Error> {
    match parse_dynamic_matches(context, spec, args, use_positional_args) {
        Ok(matches) => Ok(Some(matches)),
        Err(parse_error) => handle_parse_error_with_examples_fallback(
            context,
            spec,
            args,
            use_positional_args,
            &parse_error,
        ),
    }
}

fn handle_parse_error_with_examples_fallback(
    context: &str,
    spec: &CachedSpec,
    args: &[String],
    use_positional_args: bool,
    parse_error: &clap::Error,
) -> Result<Option<clap::ArgMatches>, Error> {
    if is_help_control_flow(parse_error) {
        render_clap_control_flow_output(parse_error)?;
        return Ok(None);
    }

    if !should_attempt_examples_fallback(args, parse_error) {
        let error = invalid_dynamic_parse_error(context, args, parse_error);
        let None = find_misplaced_execution_flag_after_operation_path_started(args) else {
            return Err(error);
        };
        let Some(hint) = generator::operation_help_hint(spec, context, args) else {
            return Err(error);
        };
        return Err(error.with_suggestion(&hint));
    }

    let relaxed_matches = parse_dynamic_matches_relaxed(context, spec, args, use_positional_args)
        .map_err(|e| invalid_dynamic_parse_error(context, args, &e))?;

    if crate::cli::translate::has_show_examples_flag(&relaxed_matches) {
        return Ok(Some(relaxed_matches));
    }

    Err(invalid_dynamic_parse_error(context, args, parse_error))
}

pub async fn execute_api_command(context: &str, args: Vec<String>, cli: &Cli) -> Result<(), Error> {
    execute_api_command_with_config(context, args, cli, None).await
}

/// Execute using the configuration already loaded by the dispatcher.
///
/// # Errors
/// Returns the same errors as [`execute_api_command`].
pub async fn execute_api_command_with_config(
    context: &str,
    args: Vec<String>,
    cli: &Cli,
    config: Option<&GlobalConfig>,
) -> Result<(), Error> {
    let command_context = load_api_command_context(context, config)?;
    let execution = require_execution_flags(cli)?;

    if execution.describe_json {
        return handle_describe_json_command(context, &command_context, execution);
    }

    if let Some(batch_file_path) = &execution.batch_file {
        crate::batch::preflight::reject_discovery(&args)?;
        return handle_batch_file_command(
            context,
            batch_file_path,
            &command_context,
            cli,
            execution,
        )
        .await;
    }

    if should_render_api_context_landing(&args) {
        return render_api_context_landing(context, &command_context.spec);
    }

    let Some(matches) = parse_matches_with_examples_fallback(
        context,
        &command_context.spec,
        &args,
        execution.positional_args,
    )?
    else {
        return Ok(());
    };

    if crate::cli::translate::has_show_examples_flag(&matches) {
        handle_show_examples_command(context, &matches, &command_context)?;
        return Ok(());
    }

    execute_api_runtime(
        &command_context.spec,
        &matches,
        cli,
        execution,
        command_context.global_config,
    )
    .await
}

/// Executes batch operations from a batch file
#[allow(clippy::too_many_lines)]
pub async fn execute_batch_operations(
    _context: &str,
    batch_file_path: &str,
    spec: &CachedSpec,
    global_config: Option<&GlobalConfig>,
    cli: &Cli,
    execution: &ExecutionFlags,
) -> Result<(), Error> {
    let global_config =
        crate::cli::translate::resolve_execution_defaults(execution, global_config.cloned());
    let (mut batch_file, guards, projection) = load_batch(batch_file_path, execution).await?;
    // Explicit operation policy wins over invocation flags, then persisted
    // defaults. Never opt a whole batch into forced non-idempotent retries.
    for operation in &mut batch_file.operations {
        operation.retry = operation.retry.or(execution.retry);
        operation.retry_delay = operation
            .retry_delay
            .take()
            .or_else(|| execution.retry_delay.clone());
        operation.retry_max_delay = operation
            .retry_max_delay
            .take()
            .or_else(|| execution.retry_max_delay.clone());
    }
    let batch_config = BatchConfig {
        max_concurrency: execution.batch_concurrency,
        rate_limit: execution.batch_rate_limit,
        continue_on_error: true,
        show_progress: !cli.quiet && !cli.json_errors,
        suppress_output: cli.json_errors,
    };
    let proxy_override = crate::cli::translate::proxy_override_from_execution_flags(execution);
    let mut processor = BatchProcessor::new_with_proxy_override(batch_config, proxy_override)
        .with_no_validate_parameters(execution.no_validate_parameters)
        .summary_only(cli.json_errors);
    projection.check_mode(cli.json_errors)?;
    processor.guards = guards;
    processor.projection = projection;
    configure_batch(&mut processor, &batch_file, execution)?;
    let result = processor
        .execute_batch(
            spec,
            batch_file,
            global_config.as_ref(),
            None,
            execution.dry_run,
            &execution.format,
            None,
        )
        .await?;

    processor.check_coverage(&result)?;
    let output = Output::new(cli.quiet, cli.json_errors);
    if cli.json_errors {
        render_batch_json_summary(&result, execution, &mut processor)?;
        return Ok(());
    }

    render_batch_text_summary(&result, &output)
}

async fn load_batch(
    path: &str,
    execution: &ExecutionFlags,
) -> Result<
    (
        crate::batch::BatchFile,
        crate::batch::Guards,
        crate::batch::Projection,
    ),
    Error,
> {
    if execution.idempotency_key.is_some() {
        return Err(Error::validation_error(
            "Do not share --idempotency-key across a batch. Set an Idempotency-Key header on each supported write",
        ));
    }
    crate::batch::preflight::load(
        std::path::Path::new(path),
        execution.batch_strict || !execution.batch_collect.is_empty(),
    )
    .await
}

fn configure_batch(
    processor: &mut BatchProcessor,
    batch: &crate::batch::BatchFile,
    execution: &ExecutionFlags,
) -> Result<(), Error> {
    if execution.auto_paginate {
        return Err(Error::validation_error("--auto-paginate does not apply to batch operations. Use --batch-collect ID=FIELD for cursor GETs"));
    }
    if execution.batch_strict || !execution.batch_collect.is_empty() {
        processor.require_ids(batch)?;
        crate::batch::preflight::check_filters(batch, execution.jq.as_deref())?;
        processor.configure_collection(batch, &execution.batch_collect)?;
    }
    Ok(())
}

#[derive(Debug, thiserror::Error)]
#[error("Batch failed. See the operation summary.")]
struct ReportedFailure;

/// The command already emitted its failure summary. Avoid a second diagnostic.
#[must_use]
pub fn is_reported_failure(error: &Error) -> bool {
    matches!(error, Error::Anyhow(inner) if inner.is::<ReportedFailure>())
}

fn render_batch_json_summary(
    result: &crate::batch::BatchResult,
    execution: &ExecutionFlags,
    processor: &mut BatchProcessor,
) -> Result<(), Error> {
    let operations = result
        .results
        .iter()
        .enumerate()
        .map(|(index, r)| {
            let mut row = serde_json::json!({
                "operation_id": r.operation.id,
                "success": r.success,
                "duration_seconds": r.duration.as_secs_f64(),
                "error": r.error
            });
            processor.add_receipt(index, r, &mut row);
            row
        })
        .collect::<Vec<_>>();
    let mut summary = serde_json::json!({
        "batch_execution_summary": {
            "total_operations": result.results.len(),
            "successful_operations": result.success_count,
            "failed_operations": result.failure_count,
            "total_duration_seconds": result.total_duration.as_secs_f64(),
            "operations": operations
        }
    });
    if let Some(outputs) = processor.projection.result.take() {
        summary["outputs"] = outputs;
    }
    let json_output = match &execution.jq {
        Some(jq_filter) => {
            let summary_json = serde_json::to_string(&summary)
                .expect("JSON serialization of valid structure cannot fail");
            let Ok(projected) =
                executor::apply_jq_filter_with_diagnostics(&summary_json, jq_filter, true)
            else {
                // A failed projection must neither hide completed writes nor
                // disclose captured outputs the filter might have excluded.
                if let Some(fields) = summary.as_object_mut() {
                    fields.remove("outputs");
                }
                write_stdout_line(&summary.to_string())?;
                return Err(Error::validation_error(
                    "Batch summary filter failed after execution. Check the receipt before retrying",
                ));
            };
            projected
        }
        None => serde_json::to_string_pretty(&summary)
            .expect("JSON serialization of valid structure cannot fail"),
    };
    write_stdout_line(&json_output)?;
    if result.failure_count > 0 {
        crate::cli::errors::print_json_warnings();
        return Err(Error::Anyhow(ReportedFailure.into()));
    }
    Ok(())
}

fn render_batch_text_summary(
    result: &crate::batch::BatchResult,
    output: &Output,
) -> Result<(), Error> {
    output.info("\n=== Batch Execution Summary ===");
    write_stdout_line(&format!("Total operations: {}", result.results.len()))?;
    write_stdout_line(&format!("Successful: {}", result.success_count))?;
    write_stdout_line(&format!("Failed: {}", result.failure_count))?;
    write_stdout_line(&format!(
        "Total time: {:.2}s",
        result.total_duration.as_secs_f64()
    ))?;

    if result.failure_count == 0 {
        return Ok(());
    }

    output.info("\nFailed operations:");
    for (i, op_result) in result.results.iter().enumerate() {
        if op_result.success {
            continue;
        }
        write_stdout_line(&format!(
            "  {} - {}: {}",
            i + 1,
            op_result.operation.id.as_deref().unwrap_or("<unnamed>"),
            op_result.error.as_deref().unwrap_or("Unknown error")
        ))?;
    }

    Err(Error::Anyhow(ReportedFailure.into()))
}

/// Execute a command using shortcut resolution
pub async fn execute_shortcut_command(
    manager: &ConfigManager<OsFileSystem>,
    args: Vec<String>,
    api_filter: Option<&str>,
    cli: &Cli,
) -> Result<(), Error> {
    execute_shortcut_command_with_config(None, manager, args, api_filter, cli).await
}

/// Resolve a shortcut using an existing configuration snapshot.
///
/// # Errors
/// Returns the same errors as [`execute_shortcut_command`].
pub async fn execute_shortcut_command_with_config(
    config: Option<&GlobalConfig>,
    manager: &ConfigManager<OsFileSystem>,
    args: Vec<String>,
    api_filter: Option<&str>,
    cli: &Cli,
) -> Result<(), Error> {
    let output = Output::new(cli.quiet, cli.json_errors);

    if args.is_empty() {
        return Err(Error::validation_error(
            "No command specified\nUsage: aperture run <shortcut> [args...]",
        ));
    }

    let specs = manager.list_specs()?;
    if specs.is_empty() {
        output.info("No API specifications found. Use 'aperture config api add' to register APIs.");
        return Ok(());
    }

    let all_specs = load_shortcut_specs(manager, &specs, api_filter)?;
    if all_specs.is_empty() {
        output.info("No valid API specifications found.");
        return Ok(());
    }

    let mut resolver = ShortcutResolver::new();
    resolver.index_specs(&all_specs);
    handle_shortcut_resolution(config, &resolver, args, cli, &output).await
}

fn load_shortcut_specs(
    manager: &ConfigManager<OsFileSystem>,
    specs: &[String],
    api_filter: Option<&str>,
) -> Result<std::collections::BTreeMap<String, crate::cache::models::CachedSpec>, Error> {
    let selected_specs: Vec<&String> = match api_filter {
        Some(api_name) => {
            let Some(spec_name) = specs.iter().find(|spec| spec.as_str() == api_name) else {
                return Err(Error::spec_not_found(api_name));
            };
            vec![spec_name]
        }
        None => specs.iter().collect(),
    };

    let cache_dir = manager.config_dir().join(constants::DIR_CACHE);
    let mut all_specs = std::collections::BTreeMap::new();
    for spec_name in selected_specs {
        match loader::load_cached_spec(&cache_dir, spec_name) {
            Ok(spec) => {
                all_specs.insert(spec_name.clone(), spec);
            }
            Err(e) => {
                tracing::warn!(name: "aperture.spec_load_failed", spec = spec_name, error = %e, "could not load spec");
            }
        }
    }
    Ok(all_specs)
}

async fn handle_shortcut_resolution(
    config: Option<&GlobalConfig>,
    resolver: &ShortcutResolver,
    args: Vec<String>,
    cli: &Cli,
    output: &Output,
) -> Result<(), Error> {
    match resolver.resolve_shortcut(&args) {
        ResolutionResult::Resolved(shortcut) => {
            output.diagnostic(format!(
                "Resolved shortcut to: aperture {}",
                shortcut.full_command.join(" ")
            ))?;
            let context = &shortcut.full_command[1];
            let operation_args = shortcut.full_command[2..].to_vec();
            let user_args = if args.len() > count_shortcut_args(&args) {
                args[count_shortcut_args(&args)..].to_vec()
            } else {
                Vec::new()
            };
            let final_args = [operation_args, user_args].concat();
            execute_api_command_with_config(context, final_args, cli,config).await
        }
        ResolutionResult::Ambiguous(matches) => Err(Error::validation_error(
            resolver.format_ambiguous_suggestions(&matches),
        )),
        ResolutionResult::NotFound => Err(Error::validation_error(format!(
            "No command found for shortcut: {}\nTry 'aperture search' to explore available commands",
            args.join(" "),
        ))),
    }
}

fn count_shortcut_args(args: &[String]) -> usize {
    for (i, arg) in args.iter().enumerate() {
        if arg.starts_with('-') || arg.contains('=') {
            return i;
        }
    }
    std::cmp::min(args.len(), 3)
}

#[cfg(test)]
mod tests {
    use super::{
        build_misplaced_execution_flag_hint,
        find_misplaced_execution_flag_after_operation_path_started,
        has_explicit_landing_incompatible_global_flags, invalid_dynamic_parse_error,
        resolve_output_format, should_render_api_context_landing,
        LANDING_INCOMPATIBLE_GLOBAL_FLAGS,
    };
    use crate::cli::OutputFormat;
    use clap::{Arg, Command};

    #[test]
    fn dynamic_parse_errors_omit_untrusted_values_and_names() {
        for args in [
            vec!["sdk", "--462-terces-kds-4c"],
            vec!["sdk", "--format", "c4-sdk-secret-264"],
        ] {
            let error = Command::new("sdk")
                .arg(Arg::new("format").long("format").value_parser(["json"]))
                .try_get_matches_from(args.clone())
                .unwrap_err();
            let projected = invalid_dynamic_parse_error("sdk", &[], &error);
            let output = format!("{projected} {projected:?} {:?}", projected.to_json());
            assert!(!output.contains("c4-sdk-secret-264"), "{output}");
            assert!(!output.contains("462-terces-kds-4c"), "{output}");
            assert_eq!(projected.to_json().error_type, "Validation");
            assert!(projected.to_json().context.is_some());
        }
    }

    fn matches_from(args: &[&str]) -> clap::ArgMatches {
        Command::new("api")
            .arg(
                Arg::new("format")
                    .long("format")
                    .value_parser(["json", "yaml", "table"])
                    .default_value("json"),
            )
            .get_matches_from(args)
    }

    #[test]
    fn resolve_output_format_prefers_cli_value_when_dynamic_match_is_default() {
        let matches = matches_from(&["api"]);
        let resolved = resolve_output_format(&matches, &OutputFormat::Yaml);

        assert!(matches!(resolved, OutputFormat::Yaml));
    }

    #[test]
    fn resolve_output_format_honors_explicit_json_override() {
        let matches = matches_from(&["api", "--format", "json"]);
        let resolved = resolve_output_format(&matches, &OutputFormat::Yaml);

        assert!(matches!(resolved, OutputFormat::Json));
    }

    #[test]
    fn landing_incompatible_global_flags_are_detected() {
        for flag in LANDING_INCOMPATIBLE_GLOBAL_FLAGS {
            let argv = vec![
                "aperture".to_string(),
                "api".to_string(),
                "test-api".to_string(),
                (*flag).to_string(),
            ];

            assert!(
                has_explicit_landing_incompatible_global_flags(&argv),
                "expected {flag} to block landing output"
            );
        }
    }

    #[test]
    fn landing_incompatible_global_flags_support_equals_syntax() {
        let argv = vec![
            "aperture".to_string(),
            "--format=yaml".to_string(),
            "api".to_string(),
            "test-api".to_string(),
        ];

        assert!(has_explicit_landing_incompatible_global_flags(&argv));
    }

    #[test]
    fn landing_only_renders_without_operation_args() {
        assert!(!should_render_api_context_landing(&["users".to_string()]));
    }

    #[test]
    fn detects_misplaced_api_execution_flag_after_operation_path() {
        let args = vec![
            "users".to_string(),
            "get-user-by-id".to_string(),
            "--id".to_string(),
            "123".to_string(),
            "--dry-run".to_string(),
        ];

        let detected = find_misplaced_execution_flag_after_operation_path_started(&args);
        assert_eq!(detected, Some("--dry-run"));
    }

    #[test]
    fn does_not_flag_execution_option_before_operation_path() {
        let args = vec![
            "--dry-run".to_string(),
            "users".to_string(),
            "get-user-by-id".to_string(),
            "--id".to_string(),
            "123".to_string(),
        ];

        let detected = find_misplaced_execution_flag_after_operation_path_started(&args);
        assert_eq!(detected, None);
    }

    #[test]
    fn misplaced_run_api_flag_hint_uses_run_guidance() {
        let args = vec![
            "users".to_string(),
            "get-user-by-id".to_string(),
            "--api".to_string(),
            "test-api".to_string(),
        ];

        let hint = build_misplaced_execution_flag_hint("test-api", &args)
            .expect("misplaced --api should generate a hint");

        assert!(hint.contains("aperture run --api test-api <shortcut> ..."));
    }

    #[test]
    fn detects_misplaced_proxy_execution_flags_after_operation_path() {
        let args = vec![
            "users".to_string(),
            "get-user-by-id".to_string(),
            "--proxy".to_string(),
            "http://proxy.example:8080".to_string(),
        ];
        assert_eq!(
            find_misplaced_execution_flag_after_operation_path_started(&args),
            Some("--proxy")
        );

        let args = vec![
            "users".to_string(),
            "get-user-by-id".to_string(),
            "--no-proxy".to_string(),
        ];
        assert_eq!(
            find_misplaced_execution_flag_after_operation_path_started(&args),
            Some("--no-proxy")
        );
    }
}
