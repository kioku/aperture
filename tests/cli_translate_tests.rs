use aperture_cli::cache::models::{
    CachedCommand, CachedParameter, CachedRequestBody, CachedResponse, CachedSpec, PaginationInfo,
    ParameterSerialization,
};
use aperture_cli::cli::translate::{
    cli_to_execution_context, extract_server_var_args, has_show_examples_flag,
    matches_to_operation_call, matches_to_operation_id,
};
use aperture_cli::cli::{ExecutionFlags, OutputFormat};
use aperture_cli::config::models::GlobalConfig;
use aperture_cli::engine::generator::generate_command_tree_with_flags;
use aperture_cli::invocation::ProxyOverride;
use clap::{Arg, ArgAction, Command};
use std::collections::HashMap;

fn cached_parameter(
    name: &str,
    location: &str,
    schema_type: &str,
    required: bool,
) -> CachedParameter {
    CachedParameter {
        serialization: ParameterSerialization::default(),
        name: name.to_string(),
        location: location.to_string(),
        required,
        description: None,
        schema: Some(format!("{{\"type\":\"{schema_type}\"}}")),
        schema_type: Some(schema_type.to_string()),
        format: None,
        default_value: None,
        enum_values: vec![],
        example: None,
    }
}

fn build_spec(parameters: Vec<CachedParameter>, with_body: bool) -> CachedSpec {
    CachedSpec {
        cache_format_version: aperture_cli::cache::models::CACHE_FORMAT_VERSION,
        name: "test-api".to_string(),
        version: "1.0.0".to_string(),
        commands: vec![CachedCommand {
            name: "users".to_string(),
            description: None,
            summary: None,
            operation_id: "getUserById".to_string(),
            method: "GET".to_string(),
            path: "/users/{id}".to_string(),
            parameters,
            request_body: with_body.then_some(CachedRequestBody {
                content_type: "application/json".to_string(),
                schema: "{\"type\":\"object\"}".to_string(),
                required: false,
                description: None,
                example: None,
            }),
            responses: vec![CachedResponse {
                status_code: "200".to_string(),
                description: Some("ok".to_string()),
                content_type: Some("application/json".to_string()),
                schema: None,
                example: None,
            }],
            security_scopes: Vec::new(),
            security_requirements: vec![],
            tags: vec!["users".to_string()],
            deprecated: false,
            external_docs_url: None,
            examples: vec![],
            display_group: None,
            display_name: None,
            aliases: vec![],
            hidden: false,
            pagination: PaginationInfo::default(),
        }],
        base_url: Some("https://api.example.com".to_string()),
        servers: vec!["https://api.example.com".to_string()],
        security_schemes: HashMap::new(),
        skipped_endpoints: vec![],
        server_variables: HashMap::new(),
    }
}

fn build_matches(include_show_examples: bool) -> clap::ArgMatches {
    let mut operation_cmd = Command::new("get-user-by-id")
        .arg(Arg::new("id").required(true))
        .arg(Arg::new("limit").long("limit"))
        .arg(
            Arg::new("verbose")
                .long("verbose")
                .action(ArgAction::SetTrue),
        )
        .arg(Arg::new("request_id").long("request-id"))
        .arg(Arg::new("body").long("body"))
        .arg(
            Arg::new("header")
                .short('H')
                .long("header")
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("server-var")
                .long("server-var")
                .action(ArgAction::Append),
        );

    if include_show_examples {
        operation_cmd = operation_cmd.arg(
            Arg::new("show-examples")
                .long("show-examples")
                .action(ArgAction::SetTrue),
        );
    }

    Command::new("aperture")
        .subcommand(Command::new("users").subcommand(operation_cmd))
        .get_matches_from(vec![
            "aperture",
            "users",
            "get-user-by-id",
            "123",
            "--limit",
            "10",
            "--verbose",
            "--request-id",
            "req-1",
            "-H",
            "X-Custom: abc",
            "--server-var",
            "region=us",
            "--show-examples",
        ])
}

#[allow(clippy::missing_const_for_fn)]
fn base_execution_flags() -> ExecutionFlags {
    ExecutionFlags {
        max_response_bytes: None,
        describe_json: false,
        dry_run: false,
        no_validate_parameters: false,
        idempotency_key: None,
        proxy: None,
        no_proxy: false,
        output_file: None,
        format: OutputFormat::Json,
        jq: None,
        batch_file: None,
        batch_strict: false,
        batch_collect: vec![],
        batch_concurrency: 5,
        timeout_secs: None,
        batch_rate_limit: None,
        cache: false,
        no_cache: false,
        cache_ttl: None,
        positional_args: false,
        auto_paginate: false,
        retry: None,
        retry_delay: None,
        retry_max_delay: None,
        force_retry: false,
    }
}

#[test]
fn matches_to_operation_call_extracts_all_parameter_types() {
    let spec = build_spec(
        vec![
            cached_parameter("id", "path", "string", true),
            cached_parameter("limit", "query", "string", false),
            cached_parameter("verbose", "query", "boolean", false),
            cached_parameter("request_id", "header", "string", false),
        ],
        false,
    );

    let matches = build_matches(true);
    let call = matches_to_operation_call(&spec, &matches).expect("translation should succeed");

    assert_eq!(call.operation_id, "getUserById");
    assert_eq!(call.path_params.get("id"), Some(&"123".to_string()));
    assert_eq!(call.query_params.get("limit"), Some(&"10".to_string()));
    assert_eq!(call.query_params.get("verbose"), Some(&"true".to_string()));
    assert_eq!(
        call.header_params.get("request_id"),
        Some(&"req-1".to_string())
    );
    assert_eq!(call.custom_headers, vec!["X-Custom: abc".to_string()]);
}

#[test]
fn matches_to_operation_call_does_not_panic_on_non_boolean_parameters() {
    let spec = build_spec(
        vec![cached_parameter("limit", "query", "string", false)],
        false,
    );

    let matches = Command::new("aperture")
        .subcommand(
            Command::new("users")
                .subcommand(Command::new("get-user-by-id").arg(Arg::new("limit").long("limit"))),
        )
        .get_matches_from(vec!["aperture", "users", "get-user-by-id", "--limit", "25"]);

    let call = matches_to_operation_call(&spec, &matches).expect("translation should succeed");
    assert_eq!(call.query_params.get("limit"), Some(&"25".to_string()));
}

#[test]
fn matches_to_operation_call_rejects_invalid_json_body() {
    let spec = build_spec(vec![cached_parameter("id", "path", "string", true)], true);

    let matches = Command::new("aperture")
        .subcommand(
            Command::new("users").subcommand(
                Command::new("get-user-by-id")
                    .arg(Arg::new("id").required(true))
                    .arg(Arg::new("body").long("body")),
            ),
        )
        .get_matches_from(vec![
            "aperture",
            "users",
            "get-user-by-id",
            "123",
            "--body",
            "{not-json}",
        ]);

    let err = matches_to_operation_call(&spec, &matches).expect_err("invalid JSON should fail");
    assert!(err.to_string().contains("Invalid JSON body"));
}

#[test]
fn extract_server_var_args_reads_repeated_flags() {
    let matches = Command::new("aperture")
        .subcommand(
            Command::new("users").subcommand(
                Command::new("get-user-by-id").arg(
                    Arg::new("server-var")
                        .long("server-var")
                        .global(true)
                        .action(ArgAction::Append),
                ),
            ),
        )
        .get_matches_from(vec![
            "aperture",
            "users",
            "get-user-by-id",
            "--server-var",
            "region=us",
            "--server-var",
            "env=prod",
        ]);

    let (_, users_matches) = matches.subcommand().expect("users subcommand should exist");
    let (_, operation_matches) = users_matches
        .subcommand()
        .expect("operation subcommand should exist");

    let args = extract_server_var_args(operation_matches);
    assert_eq!(args, vec!["region=us".to_string(), "env=prod".to_string()]);
}

#[test]
fn has_show_examples_flag_checks_deepest_subcommand() {
    let matches = build_matches(true);
    assert!(has_show_examples_flag(&matches));
}

#[test]
fn matches_to_operation_id_does_not_validate_body_json() {
    let spec = build_spec(vec![cached_parameter("id", "path", "string", true)], true);

    let matches = Command::new("aperture")
        .subcommand(
            Command::new("users").subcommand(
                Command::new("get-user-by-id")
                    .arg(Arg::new("id").required(true))
                    .arg(Arg::new("body").long("body"))
                    .arg(
                        Arg::new("show-examples")
                            .long("show-examples")
                            .action(ArgAction::SetTrue),
                    ),
            ),
        )
        .get_matches_from(vec![
            "aperture",
            "users",
            "get-user-by-id",
            "123",
            "--show-examples",
            "--body",
            "{not-json}",
        ]);

    let operation_id =
        matches_to_operation_id(&spec, &matches).expect("operation resolution should succeed");
    assert_eq!(operation_id, "getUserById");
}

#[test]
fn cli_to_execution_context_builds_retry_and_cache_settings() {
    let mut execution = base_execution_flags();
    execution.dry_run = true;
    execution.idempotency_key = Some("idem-1".to_string());
    execution.cache = true;
    execution.cache_ttl = Some(42);
    execution.retry = Some(3);
    execution.retry_delay = Some("750ms".to_string());
    execution.retry_max_delay = Some("5s".to_string());
    execution.force_retry = true;

    let ctx = cli_to_execution_context(&execution, Some(GlobalConfig::default()))
        .expect("context construction should succeed");

    assert!(ctx.dry_run);
    assert_eq!(ctx.idempotency_key.as_deref(), Some("idem-1"));

    let cache = ctx.cache_config.expect("cache config should be present");
    assert!(cache.enabled);
    assert_eq!(cache.default_ttl.as_secs(), 42);

    let retry = ctx.retry_context.expect("retry should be enabled");
    assert_eq!(retry.max_attempts, 3);
    assert_eq!(retry.initial_delay_ms, 750);
    assert_eq!(retry.max_delay_ms, 5000);
    assert!(retry.force_retry);
    assert!(retry.has_idempotency_key);

    assert_eq!(ctx.proxy_override, ProxyOverride::Default);
    assert!(ctx.global_config.is_some());
    assert!(ctx.server_var_args.is_empty());
}

#[test]
fn cli_to_execution_context_sets_proxy_override() {
    let mut execution = base_execution_flags();
    execution.proxy = Some("http://proxy.example:8080".to_string());

    let ctx =
        cli_to_execution_context(&execution, None).expect("context construction should succeed");
    assert_eq!(
        ctx.proxy_override,
        ProxyOverride::Use("http://proxy.example:8080".to_string())
    );
}

#[test]
fn cli_to_execution_context_sets_no_proxy_override() {
    let mut execution = base_execution_flags();
    execution.no_proxy = true;

    let ctx =
        cli_to_execution_context(&execution, None).expect("context construction should succeed");
    assert_eq!(ctx.proxy_override, ProxyOverride::Disable);
}

#[test]
fn cli_to_execution_context_disables_cache_when_no_cache_flag_is_set() {
    let mut execution = base_execution_flags();
    execution.cache = true;
    execution.no_cache = true;

    let ctx =
        cli_to_execution_context(&execution, None).expect("context construction should succeed");
    assert!(ctx.cache_config.is_none());
}

#[test]
fn matches_to_operation_id_resolves_mapped_group_and_operation_names() {
    let mut spec = build_spec(vec![cached_parameter("id", "path", "string", true)], false);
    spec.commands[0].display_group = Some("Accounts".to_string());
    spec.commands[0].display_name = Some("Fetch".to_string());

    let matches = Command::new("aperture")
        .subcommand(Command::new("accounts").subcommand(Command::new("fetch").arg(Arg::new("id"))))
        .get_matches_from(vec!["aperture", "accounts", "fetch", "123"]);

    let operation_id =
        matches_to_operation_id(&spec, &matches).expect("operation resolution should succeed");
    assert_eq!(operation_id, "getUserById");

    let call = matches_to_operation_call(&spec, &matches).expect("translation should succeed");
    assert_eq!(call.operation_id, "getUserById");
    assert_eq!(call.path_params.get("id"), Some(&"123".to_string()));
}

#[test]
fn matches_to_operation_id_resolves_operation_aliases() {
    let mut spec = build_spec(vec![], false);
    spec.commands[0].display_group = Some("Accounts".to_string());
    spec.commands[0].display_name = Some("Fetch".to_string());
    spec.commands[0].aliases = vec!["get".to_string()];

    let matches = Command::new("aperture")
        .subcommand(Command::new("accounts").subcommand(Command::new("get")))
        .get_matches_from(vec!["aperture", "accounts", "get"]);

    let operation_id =
        matches_to_operation_id(&spec, &matches).expect("operation resolution should succeed");
    assert_eq!(operation_id, "getUserById");
}

// ── --body-file tests ────────────────────────────────────────────────────────

/// Build a minimal `ArgMatches` tree with `--body-file` for `extract_body` exercising.
fn build_matches_with_body_file(path: &str) -> clap::ArgMatches {
    Command::new("aperture")
        .subcommand(
            Command::new("users").subcommand(
                Command::new("get-user-by-id")
                    .arg(Arg::new("id").required(true))
                    .arg(
                        Arg::new("body")
                            .long("body")
                            .conflicts_with("body-file")
                            .action(ArgAction::Set),
                    )
                    .arg(
                        Arg::new("body-file")
                            .long("body-file")
                            .conflicts_with("body")
                            .action(ArgAction::Set),
                    ),
            ),
        )
        .get_matches_from(vec![
            "aperture",
            "users",
            "get-user-by-id",
            "123",
            "--body-file",
            path,
        ])
}

#[test]
fn body_file_reads_json_from_file_path() {
    let tmp = tempfile::NamedTempFile::new().expect("temp file");
    std::fs::write(tmp.path(), r#"{"key":"value"}"#).unwrap();
    let path = tmp.path().to_str().unwrap().to_string();

    let spec = build_spec(vec![cached_parameter("id", "path", "string", true)], true);
    let matches = build_matches_with_body_file(&path);

    let call = matches_to_operation_call(&spec, &matches).expect("body-file should resolve");
    assert_eq!(
        call.body
            .as_ref()
            .and_then(aperture_cli::invocation::RequestBody::as_json),
        Some(r#"{"key":"value"}"#)
    );
}

#[test]
fn body_file_rejects_invalid_json() {
    let tmp = tempfile::NamedTempFile::new().expect("temp file");
    std::fs::write(tmp.path(), "not-json").unwrap();
    let path = tmp.path().to_str().unwrap().to_string();

    let spec = build_spec(vec![cached_parameter("id", "path", "string", true)], true);
    let matches = build_matches_with_body_file(&path);

    let err =
        matches_to_operation_call(&spec, &matches).expect_err("invalid JSON should be rejected");
    assert!(
        err.to_string().contains("Invalid JSON body"),
        "unexpected error: {err}"
    );
}

#[test]
fn body_file_returns_descriptive_error_for_missing_file() {
    let spec = build_spec(vec![cached_parameter("id", "path", "string", true)], true);
    let matches = build_matches_with_body_file("/nonexistent/path/body.json");

    let err = matches_to_operation_call(&spec, &matches)
        .expect_err("missing file should produce an error");
    let msg = err.to_string();
    assert!(
        msg.contains("/nonexistent/path/body.json"),
        "error should name the missing file; got: {msg}"
    );
}

// ── Generator-level required-body regression ─────────────────────────────────

/// Build a spec where the request body is required (`required: true`).
fn build_spec_with_required_body() -> CachedSpec {
    CachedSpec {
        cache_format_version: aperture_cli::cache::models::CACHE_FORMAT_VERSION,
        name: "test-api".to_string(),
        version: "1.0.0".to_string(),
        commands: vec![CachedCommand {
            name: "events".to_string(),
            description: None,
            summary: None,
            operation_id: "createEvent".to_string(),
            method: "POST".to_string(),
            path: "/events".to_string(),
            parameters: vec![],
            request_body: Some(CachedRequestBody {
                content_type: "application/json".to_string(),
                schema: "{\"type\":\"object\"}".to_string(),
                required: true,
                description: None,
                example: None,
            }),
            responses: vec![],
            security_scopes: Vec::new(),
            security_requirements: vec![],
            tags: vec!["events".to_string()],
            deprecated: false,
            external_docs_url: None,
            examples: vec![],
            display_group: None,
            display_name: None,
            aliases: vec![],
            hidden: false,
            pagination: PaginationInfo::default(),
        }],
        base_url: Some("https://api.example.com".to_string()),
        servers: vec!["https://api.example.com".to_string()],
        security_schemes: HashMap::new(),
        skipped_endpoints: vec![],
        server_variables: HashMap::new(),
    }
}

#[test]
fn body_file_accepted_when_body_is_required_in_spec() {
    // Regression: when required=true, add_body_args used .required(true) on --body,
    // causing clap to reject --body-file-only invocations even though the flag was
    // present and valid. Fix uses required_unless_present("body-file").
    let tmp = tempfile::NamedTempFile::new().expect("temp file");
    std::fs::write(tmp.path(), r#"{"event":"created"}"#).unwrap();
    let path = tmp.path().to_str().unwrap();

    let spec = build_spec_with_required_body();
    let command = generate_command_tree_with_flags(&spec, false);

    let matches = command
        .try_get_matches_from(vec![
            aperture_cli::constants::CLI_ROOT_COMMAND,
            "events",
            "create-event",
            "--body-file",
            path,
        ])
        .expect("--body-file should be accepted when body is required");

    let call = matches_to_operation_call(&spec, &matches)
        .expect("operation call should resolve with --body-file");
    assert_eq!(
        call.body
            .as_ref()
            .and_then(aperture_cli::invocation::RequestBody::as_json),
        Some(r#"{"event":"created"}"#)
    );
}

#[test]
fn required_body_rejected_when_neither_body_nor_body_file_provided() {
    // Neither --body nor --body-file: clap should require at least one.
    let spec = build_spec_with_required_body();
    let command = generate_command_tree_with_flags(&spec, false);

    let err = command
        .try_get_matches_from(vec![
            aperture_cli::constants::CLI_ROOT_COMMAND,
            "events",
            "create-event",
        ])
        .expect_err("missing required body should be rejected by clap");
    assert!(
        err.to_string().contains("body"),
        "error should mention the missing body arg; got: {err}"
    );
}

#[test]
fn body_file_trims_trailing_newline() {
    // Text editors commonly write a trailing newline. The extracted body must
    // equal the equivalent --body inline string (no trailing whitespace).
    let tmp = tempfile::NamedTempFile::new().expect("temp file");
    std::fs::write(tmp.path(), "{\"key\":\"value\"}\n").unwrap();
    let path = tmp.path().to_str().unwrap().to_string();

    let spec = build_spec(vec![cached_parameter("id", "path", "string", true)], true);
    let matches = build_matches_with_body_file(&path);

    let call =
        matches_to_operation_call(&spec, &matches).expect("trailing newline should be accepted");
    assert_eq!(
        call.body
            .as_ref()
            .and_then(aperture_cli::invocation::RequestBody::as_json),
        Some(r#"{"key":"value"}"#),
        "body should have trailing whitespace stripped"
    );
}

#[test]
fn retry_delay_errors_omit_untrusted_input() {
    let mut execution = base_execution_flags();
    execution.retry = Some(1);
    for value in ["c4-sdk-secret-264", "462-terces-kds-4c", "none", "", " "] {
        execution.retry_delay = Some(value.into());
        let error = cli_to_execution_context(&execution, None).unwrap_err();
        let output = format!("{error} {error:?} {:?}", error.to_json());
        assert!(!output.contains("c4-sdk-secret-264"));
        assert!(!output.contains("462-terces-kds-4c"));
        assert!(error.to_json().context.is_some());
    }
}
