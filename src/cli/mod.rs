pub mod commands;
pub mod errors;
pub mod legacy_execute;
pub mod render;
pub mod tracing_init;
pub mod translate;

use clap::{ArgAction, Args, Parser, Subcommand, ValueEnum};

#[derive(ValueEnum, Clone, Debug)]
pub enum OutputFormat {
    /// Output as JSON (default)
    Json,
    /// Output as YAML
    Yaml,
    /// Output as formatted table
    Table,
}

#[derive(ValueEnum, Clone, Debug)]
pub enum DiscoveryFormat {
    /// Human-readable output (default)
    Text,
    /// Structured JSON output
    Json,
}

#[derive(ValueEnum, Clone, Debug)]
pub enum CompletionShell {
    /// GNU Bash
    Bash,
    /// Z shell
    Zsh,
    /// Fish shell
    Fish,
    /// Nushell
    Nu,
    /// `PowerShell`
    #[value(name = "powershell", alias = "power-shell")]
    PowerShell,
}

/// Flags that are only meaningful for execution-oriented commands (`api`, `run`).
#[derive(Args, Debug, Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct ExecutionFlags {
    /// Output a JSON manifest of all available commands and parameters
    #[arg(
        long,
        help = "Output capability manifest as JSON (can be filtered with --jq)"
    )]
    pub describe_json: bool,

    /// Show the HTTP request that would be made without executing it
    #[arg(long, help = "Show request details without executing")]
    pub dry_run: bool,

    /// Skip declared path, query and header parameter constraint validation
    #[arg(long)]
    pub no_validate_parameters: bool,

    /// Set the Idempotency-Key header for safe retries
    #[arg(
        long,
        value_name = "KEY",
        help = "Set idempotency key for one request. In batches use per-operation headers"
    )]
    pub idempotency_key: Option<String>,

    /// Use a specific HTTP/HTTPS proxy for this invocation
    #[arg(
        long,
        value_name = "URL",
        conflicts_with = "no_proxy",
        help = "Route this request through the specified proxy URL"
    )]
    pub proxy: Option<String>,

    /// Disable environment and config-file proxy routing for this invocation
    #[arg(long, help = "Bypass all proxy configuration for this request")]
    pub no_proxy: bool,

    /// Write a declared binary response to a file, or - for exact stdout bytes
    #[arg(
        long,
        value_name = "PATH",
        help = "Write a binary response to PATH, or - for exact stdout bytes"
    )]
    pub output_file: Option<String>,

    /// Output format for response data
    #[arg(
        long,
        value_enum,
        default_value = "json",
        help = "Output format for response data"
    )]
    pub format: OutputFormat,

    /// Apply JQ filter to response data, describe-json output, or batch results (with --json-errors)
    #[arg(
        long,
        value_name = "FILTER",
        help = "Filter JSON (e.g. .name or .items[0].id). Inspect --describe-json --jq .batch for filter support"
    )]
    pub jq: Option<String>,

    /// Execute operations from a batch file
    #[arg(
        long,
        value_name = "PATH",
        help = "Read JSON or YAML from PATH or - for stdin. Use --batch-strict for preflight. Example: --describe-json --jq .batch.quickstart"
    )]
    pub batch_file: Option<String>,

    /// Require unique operation IDs and include dispatch status in JSON summaries.
    #[arg(long, requires = "batch_file")]
    pub batch_strict: bool,

    /// Collect all cursor GET pages into items and count. Implies strict batch IDs.
    #[arg(long, requires = "batch_file", value_name = "ID=FIELD")]
    pub batch_collect: Vec<String>,

    /// Maximum concurrent requests for batch operations
    #[arg(
        long,
        value_name = "N",
        default_value = "5",
        value_parser = parse_batch_concurrency,
        help = "Maximum number of concurrent requests for batch operations"
    )]
    pub batch_concurrency: usize,

    /// Request timeout in seconds (overrides configured default).
    #[arg(long, global = true, value_name = "SECONDS",
        value_parser = clap::value_parser!(u64).range(1..=crate::config::settings::MAX_TIMEOUT_SECS))]
    pub timeout_secs: Option<u64>,

    /// Maximum ordinary API response bytes (overrides configured default).
    #[arg(long, global = true, value_name = "BYTES",
        value_parser = clap::value_parser!(u64).range(1..=crate::response_limit::MAX_RESPONSE_BYTES))]
    pub max_response_bytes: Option<u64>,

    /// Rate limit for batch operations (requests per second)
    #[arg(
        long,
        value_name = "N",
        help = "Rate limit for batch operations (requests per second)"
    )]
    pub batch_rate_limit: Option<u32>,

    /// Enable response caching
    #[arg(
        long,
        help = "Enable response caching (can speed up repeated requests)"
    )]
    pub cache: bool,

    /// Disable response caching
    #[arg(long, conflicts_with = "cache", help = "Disable response caching")]
    pub no_cache: bool,

    /// TTL for cached responses in seconds
    #[arg(
        long,
        value_name = "SECONDS",
        help = "Cache TTL in seconds (default: 300)"
    )]
    pub cache_ttl: Option<u64>,

    /// Use positional arguments for path parameters (legacy syntax)
    #[arg(
        long,
        help = "Use positional arguments for path parameters (legacy syntax)"
    )]
    pub positional_args: bool,

    /// Automatically paginate through all pages, streaming results as NDJSON
    ///
    /// Detects the pagination strategy from the `OpenAPI` spec (cursor, offset,
    /// or Link header) and loops until the last page, printing each page's
    /// array items as newline-delimited JSON objects.
    #[arg(
        long,
        help = "Stream all pages as NDJSON (auto-detects pagination strategy)"
    )]
    pub auto_paginate: bool,

    /// Maximum number of retry attempts for failed requests
    #[arg(
        long,
        value_name = "N",
        help = "Maximum retry attempts (0 = disabled, overrides config)"
    )]
    pub retry: Option<u32>,

    /// Initial delay between retries (e.g., "500ms", "1s")
    #[arg(
        long,
        value_name = "DURATION",
        help = "Initial retry delay (e.g., '500ms', '1s', '2s')"
    )]
    pub retry_delay: Option<String>,

    /// Maximum delay cap between retries (e.g., "30s", "1m")
    #[arg(
        long,
        value_name = "DURATION",
        help = "Maximum retry delay cap (e.g., '30s', '1m')"
    )]
    pub retry_max_delay: Option<String>,

    /// Force retry on non-idempotent requests without an idempotency key
    #[arg(
        long,
        help = "Allow retrying non-idempotent requests without idempotency key"
    )]
    pub force_retry: bool,
}

#[derive(Parser, Debug)]
#[command(
    author,
    version = crate::build_info::cli_version(),
    about = "Aperture: Dynamic CLI generator for OpenAPI specifications",
    long_about = "Aperture dynamically generates commands from OpenAPI 3.x specifications.\n\
                  It serves as a bridge between autonomous AI agents and APIs by consuming\n\
                  OpenAPI specs and creating a rich command-line interface with built-in\n\
                  security, caching, and agent-friendly features.\n\n\
                  Examples:\n  \
                  aperture config api add myapi api-spec.yaml\n  \
                  aperture api myapi users get-user --id 123\n  \
                  aperture config api list\n\n\
                  Agent-friendly features:\n  \
                  aperture api myapi --describe-json    # Get capability manifest including .batch.quickstart\n  \
                  aperture --json-errors api myapi ...  # Structured error output\n  \
                  aperture api myapi --dry-run ...      # Show request without executing",
    after_help = "Agent handbook (bundled, no download):\n  \
                  aperture skills get core --full\n\n\
                  Discover local workflow skills:\n  \
                  aperture skills list --json"
)]
pub struct Cli {
    /// Output all errors as structured JSON to stderr
    /// When used with batch operations, outputs a clean JSON summary at the end
    #[arg(long, global = true, action = ArgAction::Set, value_parser = clap::value_parser!(bool),
        num_args = 0..=1, require_equals = true, default_missing_value = "true", default_value = "false",
        help = "Output errors in JSON format (use --json-errors=false to override configuration)")]
    pub json_errors: bool,

    /// Suppress non-essential output (success messages, tips, hints)
    /// Only outputs requested data and errors
    #[arg(
        long,
        short = 'q',
        global = true,
        help = "Suppress informational output"
    )]
    pub quiet: bool,

    /// Increase logging verbosity
    #[arg(
        short = 'v',
        global = true,
        action = ArgAction::Count,
        help = "Increase logging verbosity (-v for debug, -vv for trace)"
    )]
    pub verbosity: u8,

    #[command(subcommand)]
    pub command: Commands,
}

impl Cli {
    #[must_use]
    pub const fn execution_flags(&self) -> Option<&ExecutionFlags> {
        match &self.command {
            Commands::Api { execution, .. } | Commands::Exec { execution, .. } => Some(execution),
            _ => None,
        }
    }
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Discover and manage local workflow instructions (never executes content)
    Skills {
        #[command(subcommand)]
        command: Option<crate::skills::SkillsCommand>,
    },
    /// Show embedded package version and source identity without loading configuration
    BuildInfo {
        /// Output machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Generate shell completion scripts
    Completion {
        /// Target shell
        #[arg(value_enum)]
        shell: CompletionShell,
    },
    #[command(name = "__complete", hide = true)]
    Complete {
        /// Target shell
        #[arg(value_enum)]
        shell: CompletionShell,
        /// Zero-based index of the word currently being completed
        cword: usize,
        /// Command words for the current invocation
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        words: Vec<String>,
    },
    /// Manage configuration in domain-specific groups
    #[command(
        long_about = "Manage Aperture configuration using domain-oriented subcommands.\n\n\
                      Domains are organized by administrative area:\n\
                      - api: specification lifecycle (add/list/remove/edit/reinit)\n\
                      - url: base URL overrides and environment URL sets\n\
                      - secret: authentication secret mappings\n\
                      - cache: response cache operations\n\
                      - setting: global CLI settings\n\
                      - mapping: command tree customization\n\n\
                      Legacy flat commands are still accepted for compatibility\n\
                      during migration."
    )]
    Config {
        #[command(subcommand)]
        command: ConfigCommands,
    },
    /// List available commands for an API specification
    #[command(
        name = "commands",
        visible_alias = "list-commands",
        long_about = "Show a terse structural tree of commands for one API.\n\n\
                      Canonical role: quick structure lookup (what exists, grouped by category).\n\
                      This stays intentionally compact and is not full documentation.\n\n\
                      Next steps:\n\
                      - Use `aperture overview <api>` to orient to the API at a high level.\n\
                      - Use `aperture search <term> --api <api>` when you know intent, not path.\n\
                      - Use `aperture docs <api> <tag> <operation>` for deep operation reference.\n\n\
                      Legacy alias: list-commands\n\n\
                      Example:\n  \
                      aperture commands myapi"
    )]
    ListCommands {
        /// Name of the API specification context.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        context: String,
        /// Output format for discovery data
        #[arg(
            long,
            value_enum,
            default_value = "text",
            help = "Output format for discovery data"
        )]
        format: DiscoveryFormat,
    },
    /// Execute API operations for a specific context
    #[command(
        long_about = "Execute operations from a registered API specification.\n\n\
                      The context refers to the name you gave when adding the spec.\n\
                      Commands are dynamically generated based on the OpenAPI specification,\n\
                      organized by tags (e.g., 'users', 'posts', 'orders').\n\n\
                      Running only `aperture api <context>` shows a human-oriented landing\n\
                      overview with discovery and execution next steps.\n\n\
                      Examples:\n  \
                      aperture api myapi                    # Landing overview\n  \
                      aperture api myapi users get-user --id 123\n  \
                      aperture api myapi posts create-post --body '{\"title\":\"Hello\"}'\n  \
                      aperture api myapi --help             # See available operations"
    )]
    Api {
        /// Name of the API specification context.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        context: String,
        /// Flags honored by execution-oriented workflows for this command.
        #[command(flatten)]
        execution: ExecutionFlags,
        /// Remaining arguments will be parsed dynamically based on the `OpenAPI` spec
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Search for API operations across all specifications
    #[command(
        long_about = "Search for operations by intent (keyword, phrase, or regex).\n\n\
                      Canonical role: primary human discovery entry point when you know\n\
                      what you want to do but not where the command lives. Supports\n\
                      both cross-API discovery and per-API filtering.\n\n\
                      Next steps:\n\
                      - Use `aperture docs <api> <tag> <operation>` to inspect details.\n\
                      - Use `aperture api <api> <tag> <operation> ...` to execute.\n\n\
                      Examples:\n  \
                      aperture search 'list users'      # Cross-API intent search\n  \
                      aperture search 'POST create'     # Method + intent\n  \
                      aperture search issues --api sm   # Limit to one API\n  \
                      aperture search 'get.*by.*id'     # Regex pattern search"
    )]
    Search {
        /// Search query (keywords, patterns, or regex)
        query: String,
        /// Limit search to a specific API context.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        #[arg(long, value_name = "API", help = "Search only in specified API")]
        api: Option<String>,
        /// Compact JSON. Include input and response schemas for a unique match. Show up to five candidates otherwise.
        #[arg(long, conflicts_with_all=["verbose","format"])]
        schema: bool,
        /// Show detailed results including paths and parameters
        #[arg(long, help = "Show detailed information for each result")]
        verbose: bool,
        /// Output format for discovery results
        #[arg(long, value_enum, default_value = "text")]
        format: DiscoveryFormat,
    },
    /// Execute API operations using shortcuts or direct operation IDs
    #[command(
        name = "run",
        visible_alias = "exec",
        long_about = "Execute API operations using shortcuts instead of full paths.\n\n\
                      This command attempts to resolve shortcuts to their full command paths:\n\
                      - Direct operation IDs: getUserById --id 123\n\
                      - HTTP method + path: GET /users/123\n\
                      - Tag-based shortcuts: users list\n\n\
                      When multiple matches are found, you'll get suggestions to choose from.\n\n\
                      Legacy alias: exec\n\n\
                      Examples:\n  \
                      aperture run getUserById --id 123\n  \
                      aperture run --api billing getUserById --id 123\n  \
                      aperture run GET /users/123\n  \
                      aperture run users list"
    )]
    Exec {
        /// Limit shortcut resolution to a specific API context.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        #[arg(
            long,
            value_name = "API",
            help = "Resolve shortcuts only within specified API"
        )]
        api: Option<String>,
        /// Flags honored by execution-oriented workflows for this command.
        #[command(flatten)]
        execution: ExecutionFlags,
        /// Shortcut command arguments
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Get detailed documentation for APIs and commands
    #[command(
        long_about = "Show deep reference documentation for APIs and operations.\n\n\
                      Canonical role: inspect exact operation details (parameters, request\n\
                      body, responses, auth, and examples) before execution.\n\n\
                      Next steps:\n\
                      - Start with `aperture overview <api>` for orientation.\n\
                      - Use `aperture search <term>` to find operation paths quickly.\n\
                      - Execute with `aperture api <api> <tag> <operation> ...`.\n\n\
                      Examples:\n  \
                      aperture docs                        # Interactive discovery menu\n  \
                      aperture docs myapi                  # API reference index\n  \
                      aperture docs myapi users get-user  # Detailed operation reference"
    )]
    Docs {
        /// API name (optional, shows interactive menu if omitted).
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        api: Option<String>,
        /// Tag/category name (optional)
        tag: Option<String>,
        /// Operation name (optional)
        operation: Option<String>,
        /// Show enhanced formatting with examples (text format only)
        #[arg(
            long,
            help = "Enhanced formatting with examples and tips (text format only)"
        )]
        enhanced: bool,
        /// Output format for discovery data
        #[arg(
            long,
            value_enum,
            default_value = "text",
            help = "Output format for discovery data"
        )]
        format: DiscoveryFormat,
    },
    /// Show API overview with statistics and quick start guide
    #[command(
        long_about = "Orient yourself to an API before diving into details.\n\n\
                      Canonical role: high-level orientation (shape, scale, categories,\n\
                      and starter paths) for one API or all configured APIs.\n\n\
                      Next steps:\n\
                      - Use `aperture search <term> --api <api>` to find intent-matching operations.\n\
                      - Use `aperture commands <api>` for a terse structural tree.\n\
                      - Use `aperture docs <api> <tag> <operation>` for deep inspection.\n\n\
                      Examples:\n  \
                      aperture overview myapi\n  \
                      aperture overview --all  # Overview of all registered APIs"
    )]
    Overview {
        /// API name (required unless using --all).
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        api: Option<String>,
        /// Show overview for all registered APIs
        #[arg(long, conflicts_with = "api", help = "Show overview for all APIs")]
        all: bool,
        /// Output format for discovery data
        #[arg(
            long,
            value_enum,
            default_value = "text",
            help = "Output format for discovery data"
        )]
        format: DiscoveryFormat,
    },
}

#[derive(Subcommand, Debug, Clone)]
pub enum ConfigApiCommands {
    /// Add or explicitly replace a specification from a file or URL
    #[command(
        long_about = "Register a file or URL; use --force to explicitly download a remote replacement. Fetch authentication is environment-only and independent of API-operation secrets. Authenticated downloads require HTTPS and bounded same-origin redirects. Omitted fetch flags reuse a saved reference only for its bound origin; --fetch-auth none clears it after success. Local-file replacement clears fetch metadata. Reinit is an offline cache rebuild."
    )]
    Add {
        /// Name to identify this API specification (used as context in 'aperture api').
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        name: String,
        /// Path to the `OpenAPI` 3.x specification file (YAML format) or URL
        file_or_url: String,
        /// Overwrite existing specification if it already exists
        #[arg(long, help = "Replace the specification if it already exists")]
        force: bool,
        /// Reject specs with unsupported features instead of skipping endpoints
        #[arg(
            long,
            help = "Reject entire spec if any endpoints have unsupported content types (e.g., multipart/form-data, XML). Default behavior skips unsupported endpoints with warnings."
        )]
        strict: bool,
        #[command(flatten)]
        fetch: crate::config::fetch_auth::FetchAuthArgs,
    },
    /// List all registered API specifications
    List {
        /// Show detailed information including skipped endpoints
        #[arg(long, help = "Show detailed information about each API")]
        verbose: bool,
        /// Output as JSON
        #[arg(long, help = "Output as JSON")]
        json: bool,
    },
    /// Remove an API specification from configuration
    Remove {
        /// Name of the API specification to remove.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        name: String,
    },
    /// Edit an API specification in your default editor
    Edit {
        /// Name of the API specification to edit.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        name: String,
    },
    /// Rebuild caches from local registered files (offline; preserves fetch references)
    Reinit {
        /// Name of the API specification to reinitialize (omit for --all).
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        context: Option<String>,
        /// Reinitialize all cached specifications
        #[arg(long, conflicts_with = "context", help = "Reinitialize all specs")]
        all: bool,
    },
}

#[derive(Subcommand, Debug, Clone)]
pub enum ConfigUrlCommands {
    /// Set base URL for an API specification
    Set {
        /// Name of the API specification.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        name: String,
        /// The base URL to set
        url: String,
        /// Set URL for a specific environment (e.g., dev, staging, prod)
        #[arg(long, value_name = "ENV", help = "Set URL for specific environment")]
        env: Option<String>,
    },
    /// Get base URL configuration for an API specification
    Get {
        /// Name of the API specification.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        name: String,
    },
    /// List all configured base URLs
    List,
}

#[derive(Subcommand, Debug, Clone)]
pub enum ConfigSecretCommands {
    /// Set secret configuration for an API specification security scheme
    Set {
        /// Name of the API specification.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        api_name: String,
        /// Name of the security scheme (omit for interactive mode)
        scheme_name: Option<String>,
        /// Environment variable name containing the secret
        #[arg(long, value_name = "VAR", help = "Environment variable name")]
        env: Option<String>,
        /// Interactive mode to configure all undefined secrets
        #[arg(long, conflicts_with_all = ["scheme_name", "env"], help = "Configure secrets interactively")]
        interactive: bool,
    },
    /// List configured secrets for an API specification
    List {
        /// Name of the API specification.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        api_name: String,
    },
    /// Remove a specific configured secret for an API specification
    Remove {
        /// Name of the API specification.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        api_name: String,
        /// Name of the security scheme to remove
        scheme_name: String,
    },
    /// Clear all configured secrets for an API specification
    Clear {
        /// Name of the API specification.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        api_name: String,
        /// Skip confirmation prompt
        #[arg(long, help = "Skip confirmation prompt")]
        force: bool,
    },
}

#[derive(Subcommand, Debug, Clone)]
pub enum ConfigCacheCommands {
    /// Clear response cache
    Clear {
        /// Name of the API specification to clear cache for (omit for --all).
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        api_name: Option<String>,
        /// Clear all cached responses
        #[arg(long, conflicts_with = "api_name", help = "Clear all response cache")]
        all: bool,
    },
    /// Show response cache statistics
    Stats {
        /// Name of the API specification to show stats for (omit for all APIs).
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        api_name: Option<String>,
    },
}

#[derive(Subcommand, Debug, Clone)]
pub enum ConfigSettingCommands {
    /// Set a global configuration setting
    Set {
        /// Setting key (use `config setting list` to see all available keys)
        key: String,
        /// Value to set (validated against expected type)
        value: String,
    },
    /// Get a global configuration setting value
    Get {
        /// Setting key to retrieve (use `config setting list` to see all available keys)
        key: String,
        /// Output as JSON
        #[arg(long, help = "Output as JSON")]
        json: bool,
    },
    /// List all available configuration settings
    List {
        /// Output as JSON
        #[arg(long, help = "Output as JSON")]
        json: bool,
    },
}

#[derive(Subcommand, Debug, Clone)]
pub enum ConfigMappingCommands {
    /// Set a command mapping for an API specification
    Set {
        /// Name of the API specification.
        api_name: String,
        /// Rename a tag group: `--group <original> <new_name>`
        #[arg(long, num_args = 2, value_names = ["ORIGINAL", "NEW_NAME"], conflicts_with = "operation")]
        group: Option<Vec<String>>,
        /// Target an operation by its operationId
        #[arg(long, value_name = "OPERATION_ID")]
        operation: Option<String>,
        /// Set the subcommand name for an operation
        #[arg(long, requires = "operation", value_name = "NAME")]
        name: Option<String>,
        /// Set the group for an operation (overrides tag)
        #[arg(long = "op-group", requires = "operation", value_name = "GROUP")]
        op_group: Option<String>,
        /// Add an alias for an operation
        #[arg(long, requires = "operation", value_name = "ALIAS")]
        alias: Option<String>,
        /// Remove an alias from an operation
        #[arg(long, requires = "operation", value_name = "ALIAS")]
        remove_alias: Option<String>,
        /// Mark an operation as hidden from help output
        #[arg(long, requires = "operation")]
        hidden: bool,
        /// Mark an operation as visible (unhide)
        #[arg(long, requires = "operation", conflicts_with = "hidden")]
        visible: bool,
    },
    /// List command mappings for an API specification
    List {
        /// Name of the API specification.
        api_name: String,
    },
    /// Remove a command mapping for an API specification
    Remove {
        /// Name of the API specification.
        api_name: String,
        /// Remove a group mapping by original tag name
        #[arg(long, value_name = "ORIGINAL", conflicts_with = "operation")]
        group: Option<String>,
        /// Remove an operation mapping by operationId
        #[arg(long, value_name = "OPERATION_ID")]
        operation: Option<String>,
    },
}

#[derive(Subcommand, Debug, Clone)]
pub enum ConfigCommands {
    /// API specification administration
    Api {
        #[command(subcommand)]
        command: ConfigApiCommands,
    },
    /// Base URL override administration
    Url {
        #[command(subcommand)]
        command: ConfigUrlCommands,
    },
    /// Secret mapping administration
    Secret {
        #[command(subcommand)]
        command: ConfigSecretCommands,
    },
    /// Response cache administration
    Cache {
        #[command(subcommand)]
        command: ConfigCacheCommands,
    },
    /// Global setting administration
    Setting {
        #[command(subcommand)]
        command: ConfigSettingCommands,
    },
    /// Command mapping administration
    Mapping {
        #[command(subcommand)]
        command: ConfigMappingCommands,
    },

    #[command(hide = true)]
    /// Add a new API specification from a file
    #[command(
        long_about = "Add an OpenAPI 3.x specification to your configuration.\n\n\
                      This validates the specification, extracts operations, and creates\n\
                      a cached representation for fast command generation. The spec name\n\
                      becomes the context for executing API operations.\n\n\
                      Supported formats: YAML (.yaml, .yml)\n\
                      Supported auth: API Key, Bearer Token\n\n\
                      Examples:\n  \
                      aperture config add myapi ./openapi.yaml\n  \
                      aperture config add myapi https://api.example.com/openapi.yaml"
    )]
    Add {
        /// Name to identify this API specification (used as context in 'aperture api').
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        name: String,
        /// Path to the `OpenAPI` 3.x specification file (YAML format) or URL
        file_or_url: String,
        /// Overwrite existing specification if it already exists
        #[arg(long, help = "Replace the specification if it already exists")]
        force: bool,
        /// Reject specs with unsupported features instead of skipping endpoints
        #[arg(
            long,
            help = "Reject entire spec if any endpoints have unsupported content types (e.g., multipart/form-data, XML). Default behavior skips unsupported endpoints with warnings."
        )]
        strict: bool,
        #[command(flatten)]
        fetch: crate::config::fetch_auth::FetchAuthArgs,
    },
    #[command(hide = true)]
    /// List all registered API specifications
    #[command(
        long_about = "Display all currently registered API specifications.\n\n\
                      Shows the names you can use as contexts with 'aperture api'.\n\
                      Use this to see what APIs are available for command generation."
    )]
    List {
        /// Show detailed information including skipped endpoints
        #[arg(long, help = "Show detailed information about each API")]
        verbose: bool,
        /// Output as JSON
        #[arg(long, help = "Output as JSON")]
        json: bool,
    },
    #[command(hide = true)]
    /// Remove an API specification from configuration
    #[command(
        long_about = "Remove a registered API specification and its cached data.\n\n\
                      This removes both the original specification file and the\n\
                      generated cache, making the API operations unavailable.\n\
                      Use 'aperture config list' to see available specifications."
    )]
    Remove {
        /// Name of the API specification to remove.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        name: String,
    },
    #[command(hide = true)]
    /// Edit an API specification in your default editor
    #[command(
        long_about = "Open an API specification in your default text editor.\n\n\
                      Uses the $EDITOR environment variable to determine which editor\n\
                      to use. After editing, you may need to re-add the specification\n\
                      to update the cached representation.\n\n\
                      Example:\n  \
                      export EDITOR=vim\n  \
                      aperture config edit myapi"
    )]
    Edit {
        /// Name of the API specification to edit.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        name: String,
    },
    #[command(hide = true)]
    /// Set base URL for an API specification
    #[command(long_about = "Set the base URL for an API specification.\n\n\
                      This overrides the base URL from the OpenAPI spec and the\n\
                      APERTURE_BASE_URL environment variable. You can set a general\n\
                      override or environment-specific URLs.\n\n\
                      Examples:\n  \
                      aperture config set-url myapi https://api.example.com\n  \
                      aperture config set-url myapi --env staging https://staging.example.com\n  \
                      aperture config set-url myapi --env prod https://prod.example.com")]
    SetUrl {
        /// Name of the API specification.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        name: String,
        /// The base URL to set
        url: String,
        /// Set URL for a specific environment (e.g., dev, staging, prod)
        #[arg(long, value_name = "ENV", help = "Set URL for specific environment")]
        env: Option<String>,
    },
    #[command(hide = true)]
    /// Get base URL configuration for an API specification
    #[command(
        long_about = "Display the base URL configuration for an API specification.\n\n\
                      Shows the configured base URL override and any environment-specific\n\
                      URLs. Also displays what URL would be used based on current\n\
                      environment settings.\n\n\
                      Example:\n  \
                      aperture config get-url myapi"
    )]
    GetUrl {
        /// Name of the API specification.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        name: String,
    },
    #[command(hide = true)]
    /// List all configured base URLs
    #[command(
        long_about = "Display all configured base URLs across all API specifications.\n\n\
                      Shows general overrides and environment-specific configurations\n\
                      for each registered API. Useful for reviewing your URL settings\n\
                      at a glance."
    )]
    ListUrls {},
    #[command(hide = true)]
    /// Set secret configuration for an API specification security scheme
    #[command(
        long_about = "Configure authentication secrets for API specifications.\n\n\
                      This allows you to set environment variable mappings for security\n\
                      schemes without modifying the OpenAPI specification file. These\n\
                      settings take precedence over x-aperture-secret extensions.\n\n\
                      Examples:\n  \
                      aperture config set-secret myapi bearerAuth --env API_TOKEN\n  \
                      aperture config set-secret myapi apiKey --env API_KEY\n  \
                      aperture config set-secret myapi --interactive"
    )]
    SetSecret {
        /// Name of the API specification.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        api_name: String,
        /// Name of the security scheme (omit for interactive mode)
        scheme_name: Option<String>,
        /// Environment variable name containing the secret
        #[arg(long, value_name = "VAR", help = "Environment variable name")]
        env: Option<String>,
        /// Interactive mode to configure all undefined secrets
        #[arg(long, conflicts_with_all = ["scheme_name", "env"], help = "Configure secrets interactively")]
        interactive: bool,
    },
    #[command(hide = true)]
    /// List configured secrets for an API specification
    #[command(
        long_about = "Display configured secret mappings for an API specification.\n\n\
                      Shows which security schemes are configured with environment\n\
                      variables and which ones still rely on x-aperture-secret\n\
                      extensions or are undefined.\n\n\
                      Example:\n  \
                      aperture config list-secrets myapi"
    )]
    ListSecrets {
        /// Name of the API specification.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        api_name: String,
    },
    #[command(hide = true)]
    /// Remove a specific configured secret for an API specification
    #[command(
        long_about = "Remove a configured secret mapping for a specific security scheme.\n\n\
                      This will remove the environment variable mapping for the specified\n\
                      security scheme, causing it to fall back to x-aperture-secret\n\
                      extensions or become undefined.\n\n\
                      Examples:\n  \
                      aperture config remove-secret myapi bearerAuth\n  \
                      aperture config remove-secret myapi apiKey"
    )]
    RemoveSecret {
        /// Name of the API specification.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        api_name: String,
        /// Name of the security scheme to remove
        scheme_name: String,
    },
    #[command(hide = true)]
    /// Clear all configured secrets for an API specification
    #[command(
        long_about = "Remove all configured secret mappings for an API specification.\n\n\
                      This will remove all environment variable mappings for the API,\n\
                      causing all security schemes to fall back to x-aperture-secret\n\
                      extensions or become undefined. Use with caution.\n\n\
                      Examples:\n  \
                      aperture config clear-secrets myapi\n  \
                      aperture config clear-secrets myapi --force"
    )]
    ClearSecrets {
        /// Name of the API specification.
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        api_name: String,
        /// Skip confirmation prompt
        #[arg(long, help = "Skip confirmation prompt")]
        force: bool,
    },
    #[command(hide = true)]
    /// Rebuild caches from local registered files (offline; preserves fetch references)
    #[command(
        long_about = "Regenerate binary cache files for API specifications.\n\n\
                      This is useful when cache files become corrupted or when upgrading\n\
                      between versions of Aperture that have incompatible cache formats.\n\
                      You can reinitialize all specs or target a specific one.\n\n\
                      Examples:\n  \
                      aperture config reinit --all     # Reinitialize all specs\n  \
                      aperture config reinit myapi     # Reinitialize specific spec"
    )]
    Reinit {
        /// Name of the API specification to reinitialize (omit for --all).
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        context: Option<String>,
        /// Reinitialize all cached specifications
        #[arg(long, conflicts_with = "context", help = "Reinitialize all specs")]
        all: bool,
    },
    #[command(hide = true)]
    /// Clear response cache
    #[command(long_about = "Clear cached API responses to free up disk space.\n\n\
                      You can clear cache for a specific API or all cached responses.\n\
                      This is useful when you want to ensure fresh data from the API\n\
                      or free up disk space.\n\n\
                      Examples:\n  \
                      aperture config clear-cache myapi     # Clear cache for specific API\n  \
                      aperture config clear-cache --all     # Clear all cached responses")]
    ClearCache {
        /// Name of the API specification to clear cache for (omit for --all).
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        api_name: Option<String>,
        /// Clear all cached responses
        #[arg(long, conflicts_with = "api_name", help = "Clear all response cache")]
        all: bool,
    },
    #[command(hide = true)]
    /// Show response cache statistics
    #[command(long_about = "Display statistics about cached API responses.\n\n\
                      Shows cache size, number of entries, and hit/miss rates.\n\
                      Useful for monitoring cache effectiveness and disk usage.\n\n\
                      Examples:\n  \
                      aperture config cache-stats myapi     # Stats for specific API\n  \
                      aperture config cache-stats           # Stats for all APIs")]
    CacheStats {
        /// Name of the API specification to show stats for (omit for all APIs).
        /// Must start with a letter or digit; may contain letters, digits, dots, hyphens, or underscores (max 64 chars).
        api_name: Option<String>,
    },
    #[command(hide = true)]
    /// Set a global configuration setting
    #[command(long_about = "Set a global configuration setting value.\n\n\
                      Supports dot-notation for nested settings and type-safe validation.\n\
                      The configuration file comments and formatting are preserved.\n\n\
                      Available settings:\n  \
                      skills.directory                  (string)   - User library, relative to config directory\n  \
                      max_response_bytes                (integer)  - Maximum ordinary API response bytes\n  \
                      default_timeout_secs              (integer)  - Default timeout for API requests\n  \
                      agent_defaults.json_errors        (boolean)  - Output errors as JSON by default\n  \
                      retry_defaults.max_attempts       (integer)  - Max retry attempts (0 = disabled)\n  \
                      retry_defaults.initial_delay_ms   (integer)  - Initial retry delay in ms\n  \
                      retry_defaults.max_delay_ms       (integer)  - Maximum retry delay cap in ms\n\n\
                      Examples:\n  \
                      aperture config set default_timeout_secs 60\n  \
                      aperture config set agent_defaults.json_errors true\n  \
                      aperture config set retry_defaults.max_attempts 3")]
    Set {
        /// Setting key (use `config settings` to see all available keys)
        key: String,
        /// Value to set (validated against expected type)
        value: String,
    },
    #[command(hide = true)]
    /// Get a global configuration setting value
    #[command(
        long_about = "Get the current value of a global configuration setting.\n\n\
                      Supports dot-notation for nested settings.\n\
                      Use `config settings` to see all available keys.\n\n\
                      Examples:\n  \
                      aperture config get default_timeout_secs\n  \
                      aperture config get retry_defaults.max_attempts\n  \
                      aperture config get default_timeout_secs --json"
    )]
    Get {
        /// Setting key to retrieve (use `config settings` to see all available keys)
        key: String,
        /// Output as JSON
        #[arg(long, help = "Output as JSON")]
        json: bool,
    },
    #[command(hide = true)]
    /// List all available configuration settings
    #[command(
        long_about = "Display all available configuration settings and their current values.\n\n\
                      Shows the key name, current value, type, and description for each\n\
                      setting. Use this to discover available settings and their defaults.\n\n\
                      Examples:\n  \
                      aperture config settings\n  \
                      aperture config settings --json"
    )]
    Settings {
        /// Output as JSON
        #[arg(long, help = "Output as JSON")]
        json: bool,
    },
    #[command(hide = true)]
    /// Set a command mapping for an API specification
    #[command(
        name = "set-mapping",
        long_about = "Customize the CLI command tree for an API specification.\n\n\
                      Rename tag groups, rename operations, add aliases, or hide commands\n\
                      without modifying the original OpenAPI spec. Changes take effect\n\
                      after `config reinit`.\n\n\
                      Examples:\n  \
                      aperture config set-mapping myapi --group \"User Management\" users\n  \
                      aperture config set-mapping myapi --operation getUserById --name fetch\n  \
                      aperture config set-mapping myapi --operation getUserById --alias get\n  \
                      aperture config set-mapping myapi --operation deleteUser --hidden"
    )]
    SetMapping {
        /// Name of the API specification.
        api_name: String,
        /// Rename a tag group: `--group <original> <new_name>`
        #[arg(long, num_args = 2, value_names = ["ORIGINAL", "NEW_NAME"], conflicts_with = "operation")]
        group: Option<Vec<String>>,
        /// Target an operation by its operationId
        #[arg(long, value_name = "OPERATION_ID")]
        operation: Option<String>,
        /// Set the subcommand name for an operation
        #[arg(long, requires = "operation", value_name = "NAME")]
        name: Option<String>,
        /// Set the group for an operation (overrides tag)
        #[arg(long = "op-group", requires = "operation", value_name = "GROUP")]
        op_group: Option<String>,
        /// Add an alias for an operation
        #[arg(long, requires = "operation", value_name = "ALIAS")]
        alias: Option<String>,
        /// Remove an alias from an operation
        #[arg(long, requires = "operation", value_name = "ALIAS")]
        remove_alias: Option<String>,
        /// Mark an operation as hidden from help output
        #[arg(long, requires = "operation")]
        hidden: bool,
        /// Mark an operation as visible (unhide)
        #[arg(long, requires = "operation", conflicts_with = "hidden")]
        visible: bool,
    },
    #[command(hide = true)]
    /// List command mappings for an API specification
    #[command(
        name = "list-mappings",
        long_about = "Display all custom command mappings for an API specification.\n\n\
                      Shows group renames, operation renames, aliases, and hidden flags.\n\n\
                      Example:\n  \
                      aperture config list-mappings myapi"
    )]
    ListMappings {
        /// Name of the API specification.
        api_name: String,
    },
    #[command(hide = true)]
    /// Remove a command mapping for an API specification
    #[command(
        name = "remove-mapping",
        long_about = "Remove a custom command mapping for an API specification.\n\n\
                      Removes a group rename or an operation mapping. Changes take effect\n\
                      after `config reinit`.\n\n\
                      Examples:\n  \
                      aperture config remove-mapping myapi --group \"User Management\"\n  \
                      aperture config remove-mapping myapi --operation getUserById"
    )]
    RemoveMapping {
        /// Name of the API specification.
        api_name: String,
        /// Remove a group mapping by original tag name
        #[arg(long, value_name = "ORIGINAL", conflicts_with = "operation")]
        group: Option<String>,
        /// Remove an operation mapping by operationId
        #[arg(long, value_name = "OPERATION_ID")]
        operation: Option<String>,
    },
}

/// Zero permits cannot make progress; reject them before entering batch execution.
fn parse_batch_concurrency(value: &str) -> Result<usize, String> {
    let concurrency: usize = value
        .parse()
        .map_err(|_| "Expected a positive integer".to_string())?;
    if concurrency == 0 {
        return Err("Batch concurrency must be greater than zero".to_string());
    }
    if concurrency > tokio::sync::Semaphore::MAX_PERMITS {
        return Err("Batch concurrency exceeds the supported maximum".to_string());
    }
    Ok(concurrency)
}

#[cfg(test)]
mod tests {
    use super::{Cli, Commands, CompletionShell, ConfigCommands, ConfigUrlCommands};
    use clap::{CommandFactory, Parser};

    #[test]
    fn commands_canonical_name_parses() {
        let cli = Cli::try_parse_from(["aperture", "commands", "my-api"]).unwrap();
        match cli.command {
            Commands::ListCommands { context, format } => {
                assert_eq!(context, "my-api");
                assert!(matches!(format, super::DiscoveryFormat::Text));
            }
            other => panic!("expected Commands::ListCommands, got {other:?}"),
        }
    }

    #[test]
    fn list_commands_alias_parses() {
        let cli = Cli::try_parse_from(["aperture", "list-commands", "my-api"]).unwrap();
        match cli.command {
            Commands::ListCommands { context, format } => {
                assert_eq!(context, "my-api");
                assert!(matches!(format, super::DiscoveryFormat::Text));
            }
            other => panic!("expected Commands::ListCommands, got {other:?}"),
        }
    }

    #[test]
    fn run_canonical_name_parses() {
        let cli =
            Cli::try_parse_from(["aperture", "run", "get-user-by-id", "--id", "123"]).unwrap();
        match cli.command {
            Commands::Exec { api, args, .. } => {
                assert!(api.is_none());
                assert_eq!(args, vec!["get-user-by-id", "--id", "123"]);
            }
            other => panic!("expected Commands::Exec, got {other:?}"),
        }
    }

    #[test]
    fn exec_alias_parses() {
        let cli =
            Cli::try_parse_from(["aperture", "exec", "get-user-by-id", "--id", "123"]).unwrap();
        match cli.command {
            Commands::Exec { api, args, .. } => {
                assert!(api.is_none());
                assert_eq!(args, vec!["get-user-by-id", "--id", "123"]);
            }
            other => panic!("expected Commands::Exec, got {other:?}"),
        }
    }

    #[test]
    fn completion_command_parses() {
        let cli = Cli::try_parse_from(["aperture", "completion", "bash"]).unwrap();

        match cli.command {
            Commands::Completion { shell } => {
                assert!(matches!(shell, CompletionShell::Bash));
            }
            other => panic!("expected completion command, got {other:?}"),
        }
    }

    #[test]
    fn completion_command_rejects_unknown_shell_name() {
        let err = Cli::try_parse_from(["aperture", "completion", "invalid-shell"]).unwrap_err();

        assert_eq!(err.kind(), clap::error::ErrorKind::InvalidValue);
    }

    #[test]
    fn hidden_complete_command_parses() {
        let cli = Cli::try_parse_from(["aperture", "__complete", "bash", "2", "aperture", "api"])
            .unwrap();

        match cli.command {
            Commands::Complete {
                shell,
                cword,
                words,
            } => {
                assert!(matches!(shell, CompletionShell::Bash));
                assert_eq!(cword, 2);
                assert_eq!(words, vec!["aperture", "api"]);
            }
            other => panic!("expected hidden complete command, got {other:?}"),
        }
    }

    #[test]
    fn completion_command_accepts_nu_shell_name() {
        let cli = Cli::try_parse_from(["aperture", "completion", "nu"]).unwrap();

        match cli.command {
            Commands::Completion { shell } => {
                assert!(matches!(shell, CompletionShell::Nu));
            }
            other => panic!("expected completion command, got {other:?}"),
        }
    }

    #[test]
    fn hidden_complete_command_accepts_nu_shell_name() {
        let cli = Cli::try_parse_from(["aperture", "__complete", "nu", "2", "aperture"]).unwrap();

        match cli.command {
            Commands::Complete {
                shell,
                cword,
                words,
            } => {
                assert!(matches!(shell, CompletionShell::Nu));
                assert_eq!(cword, 2);
                assert_eq!(words, vec!["aperture"]);
            }
            other => panic!("expected hidden complete command, got {other:?}"),
        }
    }

    #[test]
    fn completion_command_accepts_documented_powershell_name() {
        let cli = Cli::try_parse_from(["aperture", "completion", "powershell"]).unwrap();

        match cli.command {
            Commands::Completion { shell } => {
                assert!(matches!(shell, CompletionShell::PowerShell));
            }
            other => panic!("expected completion command, got {other:?}"),
        }
    }

    #[test]
    fn hidden_complete_command_accepts_documented_powershell_name() {
        let cli =
            Cli::try_parse_from(["aperture", "__complete", "powershell", "2", "aperture"]).unwrap();

        match cli.command {
            Commands::Complete {
                shell,
                cword,
                words,
            } => {
                assert!(matches!(shell, CompletionShell::PowerShell));
                assert_eq!(cword, 2);
                assert_eq!(words, vec!["aperture"]);
            }
            other => panic!("expected hidden complete command, got {other:?}"),
        }
    }

    #[test]
    fn hidden_complete_command_rejects_empty_shell_name() {
        let err = Cli::try_parse_from(["aperture", "__complete", "", "2", "aperture"]).unwrap_err();

        assert_eq!(err.kind(), clap::error::ErrorKind::InvalidValue);
    }

    #[test]
    fn config_nested_url_set_parses() {
        let cli = Cli::try_parse_from([
            "aperture",
            "config",
            "url",
            "set",
            "my-api",
            "https://api.example.com",
        ])
        .unwrap();

        match cli.command {
            Commands::Config {
                command:
                    ConfigCommands::Url {
                        command: ConfigUrlCommands::Set { name, url, env },
                    },
            } => {
                assert_eq!(name, "my-api");
                assert_eq!(url, "https://api.example.com");
                assert!(env.is_none());
            }
            other => panic!("expected nested url set command, got {other:?}"),
        }
    }

    #[test]
    fn config_legacy_set_url_parses_for_compatibility() {
        let cli = Cli::try_parse_from([
            "aperture",
            "config",
            "set-url",
            "my-api",
            "https://api.example.com",
        ])
        .unwrap();

        match cli.command {
            Commands::Config {
                command: ConfigCommands::SetUrl { name, url, env },
            } => {
                assert_eq!(name, "my-api");
                assert_eq!(url, "https://api.example.com");
                assert!(env.is_none());
            }
            other => panic!("expected legacy set-url command, got {other:?}"),
        }
    }

    #[test]
    fn config_help_lists_domain_commands() {
        let mut command = Cli::command();
        let config_command = command
            .find_subcommand_mut("config")
            .expect("config command should exist");
        let mut help = Vec::new();
        config_command
            .write_long_help(&mut help)
            .expect("config help should render");
        let help = String::from_utf8(help).expect("help should be valid UTF-8");

        for domain in ["api", "url", "secret", "cache", "setting", "mapping"] {
            assert!(
                help.contains(domain),
                "config help should include domain '{domain}', got:\n{help}"
            );
        }

        assert!(!help.contains("set-url"));
        assert!(!help.contains("list-urls"));
        assert!(!help.contains("--dry-run"));
        assert!(!help.contains("--batch-file"));
        assert!(!help.contains("--retry"));
    }

    #[test]
    fn api_help_includes_execution_flags() {
        let mut command = Cli::command();
        let api_command = command
            .find_subcommand_mut("api")
            .expect("api command should exist");

        let mut help = Vec::new();
        api_command
            .write_long_help(&mut help)
            .expect("api help should render");
        let help = String::from_utf8(help).expect("help should be valid UTF-8");

        assert!(help.contains("--dry-run"));
        assert!(help.contains("--batch-file"));
        assert!(help.contains("--retry"));
    }

    #[test]
    fn docs_rejects_execution_only_flag() {
        let err = Cli::try_parse_from(["aperture", "docs", "--dry-run"]).unwrap_err();
        let err = err.to_string();

        assert!(err.contains("unexpected argument '--dry-run'"));
    }

    #[test]
    fn config_rejects_unknown_domain() {
        let err = Cli::try_parse_from(["aperture", "config", "unknown-domain"]).unwrap_err();
        let err = err.to_string();

        assert!(err.contains("unrecognized subcommand 'unknown-domain'"));
    }

    #[test]
    fn config_nested_url_set_rejects_extra_argument() {
        let err = Cli::try_parse_from([
            "aperture",
            "config",
            "url",
            "set",
            "my-api",
            "https://api.example.com",
            "extra",
        ])
        .unwrap_err();
        let err = err.to_string();

        assert!(err.contains("unexpected argument 'extra'"));
    }

    #[test]
    fn config_nested_url_set_rejects_duplicate_env_flags() {
        let err = Cli::try_parse_from([
            "aperture",
            "config",
            "url",
            "set",
            "my-api",
            "--env",
            "dev",
            "--env",
            "prod",
            "https://api.example.com",
        ])
        .unwrap_err();
        let err = err.to_string();

        assert!(err.contains("cannot be used multiple times"));
    }
}
