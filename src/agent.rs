use crate::cache::models::{
    CachedApertureSecret, CachedCommand, CachedParameter, CachedRequestBody, CachedSpec,
};
use crate::config::models::GlobalConfig;
use crate::config::url_resolver::BaseUrlResolver;
use crate::constants;
use crate::error::Error;
pub use crate::parameter_metadata::ParameterConstraints;
use crate::parameter_metadata::ParameterMetadata;
use crate::spec::{resolve_parameter_reference, resolve_schema_reference};
use crate::utils::to_kebab_case;
use openapiv3::{OpenAPI, Operation, Parameter as OpenApiParameter, ReferenceOr, SecurityScheme};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// JSON manifest describing all available commands and parameters for an API context.
/// This is output when the `--describe-json` flag is used.
#[derive(Debug, Serialize, Deserialize)]
pub struct ApiCapabilityManifest {
    /// Basic API metadata
    pub api: ApiInfo,
    /// Endpoint availability statistics
    pub endpoints: EndpointStatistics,
    /// Available command groups organized by tags
    pub commands: HashMap<String, Vec<CommandInfo>>,
    /// Security schemes available for this API
    pub security_schemes: HashMap<String, SecuritySchemeInfo>,
    /// Batch processing capabilities
    #[serde(serialize_with = "serialize_batch")]
    pub batch: BatchCapabilityInfo,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ApiInfo {
    /// API name
    pub name: String,
    /// API version
    pub version: String,
    /// API description
    pub description: Option<String>,
    /// Base URL for the API
    pub base_url: String,
}

/// Statistics about endpoint availability
#[derive(Debug, Serialize, Deserialize)]
pub struct EndpointStatistics {
    /// Total number of endpoints in the `OpenAPI` spec
    pub total: usize,
    /// Number of endpoints available for use
    pub available: usize,
    /// Number of endpoints skipped due to unsupported features
    pub skipped: usize,
}

/// Describes the batch processing capabilities available via `--batch-file`.
///
/// This section enables agents to auto-discover the batch file schema and
/// dependent workflow features without consulting external documentation.
#[derive(Debug, Serialize, Deserialize)]
pub struct BatchCapabilityInfo {
    /// Accepted batch file formats
    pub file_formats: Vec<String>,
    /// Schema for a single batch operation entry
    pub operation_schema: BatchOperationSchema,
    /// Dependent workflow capabilities (variable capture, interpolation, ordering)
    pub dependent_workflows: DependentWorkflowInfo,
}

/// Schema description for a single operation within a batch file.
#[derive(Debug, Serialize, Deserialize)]
pub struct BatchOperationSchema {
    /// Field descriptions for batch operations
    pub fields: Vec<BatchFieldInfo>,
}

/// A single field in the batch operation schema.
#[derive(Debug, Serialize, Deserialize)]
pub struct BatchFieldInfo {
    /// Field name as it appears in the batch file
    pub name: String,
    /// Type description (e.g., "string", "string[]", "map<string, string>")
    #[serde(rename = "type")]
    pub field_type: String,
    /// Whether the field is required
    pub required: bool,
    /// Human/agent-readable description
    pub description: String,
}

/// Describes the dependent workflow system: capture, interpolation, and ordering.
#[derive(Debug, Serialize, Deserialize)]
pub struct DependentWorkflowInfo {
    /// Interpolation syntax for referencing captured variables
    pub interpolation_syntax: String,
    /// How the execution path is selected
    pub execution_modes: ExecutionModeInfo,
    /// Details about the dependent execution path
    pub dependent_execution: DependentExecutionInfo,
}

/// Describes the two execution modes and when each is selected.
#[derive(Debug, Serialize, Deserialize)]
pub struct ExecutionModeInfo {
    /// When the concurrent (parallel) path is used
    pub concurrent: String,
    /// When the dependent path is used
    pub dependent: String,
}

/// Details about dependent execution behavior.
#[derive(Debug, Serialize, Deserialize)]
pub struct DependentExecutionInfo {
    /// Ordering algorithm used
    pub ordering: String,
    /// What happens when an operation fails
    pub failure_mode: String,
    /// Whether `{{variable}}` references infer dependencies automatically
    pub implicit_dependencies: bool,
    /// Variable types supported by the capture/interpolation system
    pub variable_types: VariableTypeInfo,
}

/// Describes the two variable types in the capture system.
#[derive(Debug, Serialize, Deserialize)]
pub struct VariableTypeInfo {
    /// How scalar variables (from `capture`) behave
    pub scalar: String,
    /// How list variables (from `capture_append`) behave
    pub list: String,
}

/// Returns the field descriptors for the batch operation schema.
fn batch_operation_fields() -> Vec<BatchFieldInfo> {
    vec![
        BatchFieldInfo {
            name: "id".into(),
            field_type: "string".into(),
            required: false,
            description: "Unique identifier. Required when using capture, capture_append, or depends_on.".into(),
        },
        BatchFieldInfo {
            name: "args".into(),
            field_type: "string[]".into(),
            required: true,
            description: "Command arguments (e.g. [\"users\", \"create-user\", \"--body\", \"{...}\"] or [\"users\", \"create-user\", \"--body-file\", \"/path/to/body.json\"]).".into(),
        },
        BatchFieldInfo {
            name: "description".into(),
            field_type: "string".into(),
            required: false,
            description: "Human-readable description of this operation.".into(),
        },
        BatchFieldInfo {
            name: "headers".into(),
            field_type: "map<string, string>".into(),
            required: false,
            description: "Custom HTTP headers for this operation.".into(),
        },
        BatchFieldInfo {
            name: "capture".into(),
            field_type: "map<string, string>".into(),
            required: false,
            description: "Extract scalar values from the response via the supported filters. Maps variable_name → jq_query (e.g. {\"user_id\": \".id\"}). Captured values are available as {{variable_name}} in subsequent operations.".into(),
        },
        BatchFieldInfo {
            name: "capture_append".into(),
            field_type: "map<string, string>".into(),
            required: false,
            description: "Append extracted values to a named list via the supported filters. Multiple operations can append to the same list. The list interpolates as a JSON array literal (e.g. [\"a\",\"b\"]).".into(),
        },
        BatchFieldInfo {
            name: "depends_on".into(),
            field_type: "(string | {id, path, equals})[]".into(),
            required: false,
            description: "Wait for every listed operation. In strict mode a dependency object also requires a JSON Pointer path to match a scalar equals value in that response. Dependencies can also be inferred from {{variable}} usage.".into(),
        },
        BatchFieldInfo {
            name: "use_cache".into(),
            field_type: "boolean".into(),
            required: false,
            description: "Enable response caching for this operation.".into(),
        },
        BatchFieldInfo {
            name: "retry".into(),
            field_type: "integer".into(),
            required: false,
            description: "Maximum retry attempts for this operation.".into(),
        },
        BatchFieldInfo {
            name: "retry_delay".into(),
            field_type: "string".into(),
            required: false,
            description: "Initial retry delay (e.g. \"500ms\", \"1s\").".into(),
        },
        BatchFieldInfo {
            name: "retry_max_delay".into(),
            field_type: "string".into(),
            required: false,
            description: "Maximum retry delay cap (e.g. \"30s\", \"1m\").".into(),
        },
        BatchFieldInfo {
            name: "force_retry".into(),
            field_type: "boolean".into(),
            required: false,
            description: "Allow retrying non-idempotent requests without an idempotency key.".into(),
        },
        BatchFieldInfo {
            name:"body".into(), field_type:"JSON".into(),required:false,
            description:"Strict mode. Whole-value {{name}} references preserve JSON types and escaping. Conflicts with body flags and body_file.".into(),
        },
        BatchFieldInfo {
            name: "wait".into(),
            field_type: "object".into(),
            required: false,
            description: r#"Strict GET only. Repeat without cache or retries until a scalar matches. Example {"path":"/done","equals":true,"attempts":10,"interval_ms":500,"timeout_ms":10000}. Limits 60 attempts, 50 ms minimum interval and 60 s total."#.into(),
        },
        BatchFieldInfo {
            name: "foreach".into(),
            field_type: "object".into(),
            required: false,
            description: r#"Strict GET only. Example {"from":"ids","param":"id"} uses a captured array for one path or query parameter. Returns items and count in input order. Limits 50 IDs, 30 seconds and 8 MiB."#.into(),
        },
        BatchFieldInfo {
            name: "body_file".into(),
            field_type: "string".into(),
            required: false,
            description: "Read the request body from this file path instead of embedding JSON in args. Equivalent to --body-file in args; avoids quoting issues with large or complex JSON payloads. Mutually exclusive with --body or --body-file entries in args.".into(),
        },
    ]
}

// Keep SDK struct literals compatible while exposing build-specific CLI capabilities.
fn serialize_batch<S: serde::Serializer>(
    batch: &BatchCapabilityInfo,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeStruct;
    let mut info = serializer.serialize_struct("BatchCapabilityInfo", 7)?;
    info.serialize_field("file_formats", &batch.file_formats)?;
    info.serialize_field("stdin", "--batch-file -")?;
    info.serialize_field("quickstart", &serde_json::json!({
        "flags":["--json-errors","api","--batch-strict","--retry","0","--batch-file","-","<api>"],
        "example":{"operations":[{"id":"read","args":["items","list-items"],"capture":{"first":".items[0].id"}}],"outputs":["first"]},
        "hint":"Replace sample args with discovered commands. Pipe JSON on stdin. Use --jq .outputs for selected values only."
    }))?;
    info.serialize_field("outputs", "Optional top-level array of capture names. Requires strict mode and --json-errors. Returns typed values only on success. Omit sensitive fields.")?;
    info.serialize_field(
        "filters",
        if cfg!(feature = "jq") {
            "jq (jaq)"
        } else {
            "basic: .field, .items[0].id, .[], .[].field. Array pipelines: length, map(.field), map(select(.flag)), numeric add"
        },
    )?;
    info.serialize_field("operation_schema", &batch.operation_schema)?;
    info.serialize_field("dependent_workflows", &batch.dependent_workflows)?;
    info.end()
}

/// Builds the static `BatchCapabilityInfo` included in every capability manifest.
fn build_batch_capability_info() -> BatchCapabilityInfo {
    BatchCapabilityInfo {
        file_formats: vec!["json".into(), "yaml".into()],
        operation_schema: BatchOperationSchema {
            fields: batch_operation_fields(),
        },
        dependent_workflows: DependentWorkflowInfo {
            interpolation_syntax: "{{variable_name}}".into(),
            execution_modes: ExecutionModeInfo {
                concurrent: "Used when no operation has capture, capture_append, or depends_on. Operations run in parallel with concurrency and rate-limit controls.".into(),
                dependent: "Used when any operation has capture, capture_append, or depends_on. Adjacent ready GETs may overlap in topological order. Writes run alone. Use --batch-concurrency 1 for serial execution.".into(),
            },
            dependent_execution: DependentExecutionInfo {
                ordering: "Topological sort via Kahn's algorithm. Operations without dependencies preserve original file order.".into(),
                failure_mode: "Reads in the current group may finish after a failure. Later groups are skipped. No rollback.".into(),
                implicit_dependencies: true,
                variable_types: VariableTypeInfo {
                    scalar: "From capture — {{name}} interpolates as the extracted string value.".into(),
                    list: "From capture_append — {{name}} interpolates as a JSON array literal (e.g. [\"a\",\"b\"]).".into(),
                },
            },
        },
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CommandInfo {
    /// Command name (kebab-case operation ID)
    pub name: String,
    /// HTTP method
    pub method: String,
    /// API path with parameters
    pub path: String,
    /// Operation description
    pub description: Option<String>,
    /// Operation summary
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Operation ID from the `OpenAPI` spec
    pub operation_id: String,
    /// Parameters for this operation
    pub parameters: Vec<ParameterInfo>,
    /// Request body information if applicable
    pub request_body: Option<RequestBodyInfo>,
    /// Security requirements for this operation
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub security_requirements: Vec<Vec<String>>,
    /// Declared requirements, not verified token grants.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub security_scopes: Vec<HashMap<String, Vec<String>>>,
    /// Tags associated with this operation (kebab-case)
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub tags: Vec<String>,
    /// Original tag names from the `OpenAPI` spec (before kebab-case conversion)
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub original_tags: Vec<String>,
    /// Whether this operation is deprecated
    #[serde(skip_serializing_if = "std::ops::Not::not", default)]
    pub deprecated: bool,
    /// External documentation URL
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external_docs_url: Option<String>,
    /// Response schema for successful responses (200/201/204)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_schema: Option<ResponseSchemaInfo>,
    /// Display name override for the command group (from command mapping)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_group: Option<String>,
    /// Display name override for the subcommand (from command mapping)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Additional subcommand aliases (from command mapping)
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub aliases: Vec<String>,
    /// Whether this command is hidden from help output (from command mapping)
    #[serde(skip_serializing_if = "std::ops::Not::not", default)]
    pub hidden: bool,
    /// Pagination capability for this operation
    pub pagination: PaginationManifestInfo,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ParameterInfo {
    /// Parameter name
    pub name: String,
    /// Parameter location (path, query, header)
    pub location: String,
    /// Whether the parameter is required
    pub required: bool,
    /// Parameter type
    pub param_type: String,
    /// Parameter description
    pub description: Option<String>,
    /// Parameter format (e.g., int32, int64, date-time)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// Default value if specified
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_value: Option<String>,
    /// Enumeration of valid values
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub enum_values: Vec<serde_json::Value>,
    /// Example value
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example: Option<String>,
    /// Declared scalar constraints, omitted when absent.
    #[serde(flatten, default)]
    pub constraints: ParameterConstraints,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct RequestBodyInfo {
    /// Whether the request body is required
    pub required: bool,
    /// Content type (e.g., "application/json")
    pub content_type: String,
    /// Whether `--body-file PATH` / `--body-file -` supplies raw bytes.
    #[serde(default)]
    pub binary: bool,
    /// Description of the request body
    pub description: Option<String>,
    /// Example of the request body
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example: Option<String>,
}

/// Pagination capability description for a single command in the manifest.
///
/// Agents use this to know whether `--auto-paginate` will work on this
/// operation and how it will iterate.
#[derive(Debug, Serialize, Deserialize)]
pub struct PaginationManifestInfo {
    /// Whether pagination is supported for this operation.
    pub supported: bool,
    /// The detected strategy: `"cursor"`, `"offset"`, `"link-header"`, or `"none"`.
    pub strategy: String,
    /// Response body field carrying the next cursor (cursor strategy only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor_field: Option<String>,
    /// Query parameter injected with the cursor value (cursor strategy only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor_param: Option<String>,
    /// Query parameter incremented per page (offset strategy only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_param: Option<String>,
    /// Query parameter holding the page size (offset strategy only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit_param: Option<String>,
}

impl Default for PaginationManifestInfo {
    fn default() -> Self {
        Self {
            supported: false,
            strategy: crate::constants::PAGINATION_STRATEGY_NONE.to_string(),
            cursor_field: None,
            cursor_param: None,
            page_param: None,
            limit_param: None,
        }
    }
}

impl PaginationManifestInfo {
    /// Converts a cached `PaginationInfo` into manifest form.
    fn from_cached(info: &crate::cache::models::PaginationInfo) -> Self {
        use crate::cache::models::PaginationStrategy;
        use crate::constants;

        let (supported, strategy) = match info.strategy {
            PaginationStrategy::None => (false, constants::PAGINATION_STRATEGY_NONE),
            PaginationStrategy::Cursor => (true, constants::PAGINATION_STRATEGY_CURSOR),
            PaginationStrategy::Offset => (true, constants::PAGINATION_STRATEGY_OFFSET),
            PaginationStrategy::LinkHeader => (true, constants::PAGINATION_STRATEGY_LINK_HEADER),
        };

        Self {
            supported,
            strategy: strategy.to_string(),
            cursor_field: info.cursor_field.clone(),
            cursor_param: info.cursor_param.clone(),
            page_param: info.page_param.clone(),
            limit_param: info.limit_param.clone(),
        }
    }
}

/// Response schema information for successful responses (200/201/204)
///
/// This struct provides schema information extracted from `OpenAPI` response definitions,
/// enabling AI agents to understand the expected response structure before execution.
///
/// # Current Limitations
///
/// 1. **Response references not resolved**: If a response is defined as a reference
///    (e.g., `$ref: '#/components/responses/UserResponse'`), the schema will not be
///    extracted. Only inline response definitions are processed.
///
/// 2. **Nested schema references not resolved**: While top-level schema references
///    (e.g., `$ref: '#/components/schemas/User'`) are resolved, nested references
///    within object properties remain as `$ref` objects in the output. For example:
///    ```json
///    {
///      "type": "object",
///      "properties": {
///        "user": { "$ref": "#/components/schemas/User" }  // Not resolved
///      }
///    }
///    ```
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResponseSchemaInfo {
    /// Content type (e.g., "application/json")
    pub content_type: String,
    /// Whether `--output-file PATH` / `--output-file -` is required for exact bytes.
    #[serde(default)]
    pub binary: bool,
    /// Whether successful declarations mix binary and non-binary bodies and cannot execute safely.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ambiguous_binary: bool,
    /// JSON Schema representation of the response body
    ///
    /// Note: This schema may contain unresolved `$ref` objects for nested references.
    /// Only the top-level schema reference is resolved.
    pub schema: serde_json::Value,
    /// Example response if available from the spec
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example: Option<serde_json::Value>,
}

/// Detailed, parsable security scheme description
#[derive(Debug, Serialize, Deserialize)]
pub struct SecuritySchemeInfo {
    /// Type of security scheme (http, apiKey, oauth2)
    #[serde(rename = "type")]
    pub scheme_type: String,
    /// Optional description of the security scheme
    pub description: Option<String>,
    /// Detailed scheme configuration
    #[serde(flatten)]
    pub details: SecuritySchemeDetails,
    /// Aperture-specific secret mapping
    #[serde(rename = "x-aperture-secret", skip_serializing_if = "Option::is_none")]
    pub aperture_secret: Option<CachedApertureSecret>,
}

/// Detailed security scheme configuration
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "scheme", rename_all = "camelCase")]
pub enum SecuritySchemeDetails {
    /// External bearer execution; flow URLs are discovery metadata only.
    #[serde(rename = "oauth2")]
    OAuth2 {
        flows: serde_json::Value,
        execution_mode: String,
        token_grants_verified: bool,
    },
    /// HTTP authentication scheme (e.g., bearer, basic)
    #[serde(rename = "bearer")]
    HttpBearer {
        /// Optional bearer token format
        #[serde(skip_serializing_if = "Option::is_none")]
        bearer_format: Option<String>,
    },
    /// HTTP basic authentication
    #[serde(rename = "basic")]
    HttpBasic,
    /// API Key authentication
    #[serde(rename = "apiKey")]
    ApiKey {
        /// Location of the API key (header, query, cookie)
        #[serde(rename = "in")]
        location: String,
        /// Name of the parameter/header
        name: String,
    },
}

fn build_openapi_temp_cached_spec(api_name: &str, spec: &OpenAPI) -> CachedSpec {
    let base_url = spec.servers.first().map(|s| s.url.clone());
    let servers: Vec<String> = spec.servers.iter().map(|s| s.url.clone()).collect();

    CachedSpec {
        cache_format_version: crate::cache::models::CACHE_FORMAT_VERSION,
        name: api_name.to_string(),
        version: spec.info.version.clone(),
        commands: vec![],
        base_url,
        servers,
        security_schemes: HashMap::new(),
        skipped_endpoints: vec![],
        server_variables: HashMap::new(),
    }
}

fn collect_openapi_command_groups(
    spec: &OpenAPI,
    cached_spec: &CachedSpec,
) -> HashMap<String, Vec<CommandInfo>> {
    let skipped_set: std::collections::HashSet<(&str, &str)> = cached_spec
        .skipped_endpoints
        .iter()
        .map(|ep| (ep.path.as_str(), ep.method.as_str()))
        .collect();

    let mut command_groups: HashMap<String, Vec<CommandInfo>> = HashMap::new();

    for (path, path_item) in &spec.paths.paths {
        let ReferenceOr::Item(item) = path_item else {
            continue;
        };

        for (method, operation) in crate::spec::http_methods_iter(item) {
            let Some(op) = operation else {
                continue;
            };

            if skipped_set.contains(&(path.as_str(), method.to_uppercase().as_str())) {
                continue;
            }

            let command_info =
                convert_openapi_operation_to_info(method, path, op, spec, spec.security.as_ref());
            let group_name = op.tags.first().map_or_else(
                || constants::DEFAULT_GROUP.to_string(),
                |tag| to_kebab_case(tag),
            );

            command_groups
                .entry(group_name)
                .or_default()
                .push(command_info);
        }
    }

    command_groups
}

fn overlay_cached_command_metadata(
    command_groups: HashMap<String, Vec<CommandInfo>>,
    cached_spec: &CachedSpec,
) -> HashMap<String, Vec<CommandInfo>> {
    let mapping_index: HashMap<(&str, &str), &CachedCommand> = cached_spec
        .commands
        .iter()
        .map(|c| ((c.method.as_str(), c.path.as_str()), c))
        .collect();

    let mut regrouped: HashMap<String, Vec<CommandInfo>> = HashMap::new();
    for (_group, commands) in command_groups {
        for mut cmd_info in commands {
            if let Some(cached_cmd) =
                mapping_index.get(&(cmd_info.method.as_str(), cmd_info.path.as_str()))
            {
                cmd_info.display_group.clone_from(&cached_cmd.display_group);
                cmd_info.display_name.clone_from(&cached_cmd.display_name);
                cmd_info.aliases.clone_from(&cached_cmd.aliases);
                cmd_info.hidden = cached_cmd.hidden;
                cmd_info
                    .security_requirements
                    .clone_from(&cached_cmd.security_requirements);
                cmd_info
                    .security_scopes
                    .clone_from(&cached_cmd.security_scopes);
                cmd_info.pagination = PaginationManifestInfo::from_cached(&cached_cmd.pagination);
            }

            let effective_group = effective_group_key(&cmd_info);
            regrouped.entry(effective_group).or_default().push(cmd_info);
        }
    }

    regrouped
}

/// Generates a capability manifest from an `OpenAPI` specification.
///
/// This function creates a comprehensive JSON description of all available commands,
/// parameters, and security requirements directly from the original `OpenAPI` spec,
/// preserving all metadata that might be lost in the cached representation.
///
/// # Arguments
/// * `api_name` - The name of the API context
/// * `spec` - The original `OpenAPI` specification
/// * `global_config` - Optional global configuration for URL resolution
///
/// # Returns
/// * `Ok(String)` - JSON-formatted capability manifest
/// * `Err(Error)` - If JSON serialization fails
///
/// # Errors
/// Returns an error if JSON serialization fails
pub fn generate_capability_manifest_from_openapi(
    api_name: &str,
    spec: &OpenAPI,
    cached_spec: &CachedSpec,
    global_config: Option<&GlobalConfig>,
) -> Result<String, Error> {
    let temp_cached_spec = build_openapi_temp_cached_spec(api_name, spec);
    let resolver = BaseUrlResolver::new(&temp_cached_spec);
    let resolver = if let Some(config) = global_config {
        resolver.with_global_config(config)
    } else {
        resolver
    };
    let resolved_base_url = resolver.resolve(None);

    let command_groups = collect_openapi_command_groups(spec, cached_spec);
    let regrouped = overlay_cached_command_metadata(command_groups, cached_spec);
    let security_schemes = extract_security_schemes_from_openapi(spec);

    let skipped = cached_spec.skipped_endpoints.len();
    let available = cached_spec.commands.len();
    let total = available + skipped;

    let manifest = ApiCapabilityManifest {
        api: ApiInfo {
            name: spec.info.title.clone(),
            version: spec.info.version.clone(),
            description: spec.info.description.clone(),
            base_url: resolved_base_url,
        },
        endpoints: EndpointStatistics {
            total,
            available,
            skipped,
        },
        commands: regrouped,
        security_schemes,
        batch: build_batch_capability_info(),
    };

    serde_json::to_string_pretty(&manifest)
        .map_err(|e| Error::serialization_error(format!("Failed to serialize agent manifest: {e}")))
}

/// Generates a capability manifest from a cached API specification.
///
/// This function creates a comprehensive JSON description of all available commands,
/// parameters, and security requirements for the given API context.
///
/// # Arguments
/// * `spec` - The cached API specification
/// * `global_config` - Optional global configuration for URL resolution
///
/// # Returns
/// * `Ok(String)` - JSON-formatted capability manifest
/// * `Err(Error)` - If JSON serialization fails
///
/// # Errors
/// Returns an error if JSON serialization fails
pub fn generate_capability_manifest(
    spec: &CachedSpec,
    global_config: Option<&GlobalConfig>,
) -> Result<String, Error> {
    let mut command_groups: HashMap<String, Vec<CommandInfo>> = HashMap::new();

    // Group commands by their tag (namespace) and convert to CommandInfo
    for cached_command in &spec.commands {
        let group_name = if cached_command.name.is_empty() {
            constants::DEFAULT_GROUP.to_string()
        } else {
            to_kebab_case(&cached_command.name)
        };

        let command_info = convert_cached_command_to_info(cached_command);
        command_groups
            .entry(group_name)
            .or_default()
            .push(command_info);
    }

    // Resolve base URL using the same priority hierarchy as executor
    let resolver = BaseUrlResolver::new(spec);
    let resolver = if let Some(config) = global_config {
        resolver.with_global_config(config)
    } else {
        resolver
    };
    let base_url = resolver.resolve(None);

    // Compute endpoint statistics
    let skipped = spec.skipped_endpoints.len();
    let available = spec.commands.len();
    let total = available + skipped;

    // Create the manifest
    let manifest = ApiCapabilityManifest {
        api: ApiInfo {
            name: spec.name.clone(),
            version: spec.version.clone(),
            description: None, // Not available in cached spec
            base_url,
        },
        endpoints: EndpointStatistics {
            total,
            available,
            skipped,
        },
        commands: command_groups,
        security_schemes: extract_security_schemes(spec),
        batch: build_batch_capability_info(),
    };

    // Serialize to JSON
    serde_json::to_string_pretty(&manifest)
        .map_err(|e| Error::serialization_error(format!("Failed to serialize agent manifest: {e}")))
}

/// Converts a `CachedCommand` to `CommandInfo` for the manifest
fn convert_cached_command_to_info(cached_command: &CachedCommand) -> CommandInfo {
    let command_name = if cached_command.operation_id.is_empty() {
        cached_command.method.to_lowercase()
    } else {
        to_kebab_case(&cached_command.operation_id)
    };

    let parameters: Vec<ParameterInfo> = cached_command
        .parameters
        .iter()
        .map(convert_cached_parameter_to_info)
        .collect();

    let request_body = cached_command
        .request_body
        .as_ref()
        .map(convert_cached_request_body_to_info);

    // Extract response schema from cached responses
    let response_schema = extract_response_schema_from_cached(cached_command);

    CommandInfo {
        name: command_name,
        method: cached_command.method.clone(),
        path: cached_command.path.clone(),
        description: cached_command.description.clone(),
        summary: cached_command.summary.clone(),
        operation_id: cached_command.operation_id.clone(),
        parameters,
        request_body,
        security_requirements: cached_command.security_requirements.clone(),
        security_scopes: cached_command.security_scopes.clone(),
        tags: cached_command
            .tags
            .iter()
            .map(|t| to_kebab_case(t))
            .collect(),
        original_tags: cached_command.tags.clone(),
        deprecated: cached_command.deprecated,
        external_docs_url: cached_command.external_docs_url.clone(),
        response_schema,
        display_group: cached_command.display_group.clone(),
        display_name: cached_command.display_name.clone(),
        aliases: cached_command.aliases.clone(),
        hidden: cached_command.hidden,
        pagination: PaginationManifestInfo::from_cached(&cached_command.pagination),
    }
}

/// Converts a `CachedParameter` to `ParameterInfo` for the manifest
fn convert_cached_parameter_to_info(cached_param: &CachedParameter) -> ParameterInfo {
    let metadata = ParameterMetadata::from_schema(cached_param.schema.as_deref());
    let numeric_format = matches!(
        cached_param.schema_type.as_deref(),
        Some("integer" | "number")
    );
    ParameterInfo {
        name: cached_param.name.clone(),
        location: cached_param.location.clone(),
        required: cached_param.required,
        param_type: cached_param
            .schema_type
            .clone()
            .unwrap_or_else(|| constants::SCHEMA_TYPE_STRING.to_string()),
        description: cached_param.description.clone().or(metadata.description),
        format: if numeric_format {
            metadata.format.or_else(|| cached_param.format.clone())
        } else {
            cached_param.format.clone()
        },
        default_value: cached_param
            .default_value
            .clone()
            .or_else(|| metadata.default.as_ref().map(serde_json::Value::to_string)),
        enum_values: metadata.enum_values,
        example: cached_param.example.clone(),
        constraints: metadata.constraints,
    }
}

/// Converts a `CachedRequestBody` to `RequestBodyInfo` for the manifest
fn convert_cached_request_body_to_info(cached_body: &CachedRequestBody) -> RequestBodyInfo {
    RequestBodyInfo {
        required: cached_body.required,
        content_type: cached_body.content_type.clone(),
        binary: cached_body.is_binary(),
        description: cached_body.description.clone(),
        example: cached_body.example.clone(),
    }
}

/// Selects a representative non-binary response without limiting valid statuses.
fn preferred_text_response<'a>(
    responses: &[&'a crate::cache::models::CachedResponse],
) -> Option<&'a crate::cache::models::CachedResponse> {
    responses
        .iter()
        .find(|response| response.is_json())
        .copied()
        .or_else(|| responses.first().copied())
}

fn cached_successful_responses(
    command: &CachedCommand,
) -> Vec<&crate::cache::models::CachedResponse> {
    command
        .responses
        .iter()
        .filter(|response| response.may_be_successful_body() && response.schema.is_some())
        .collect()
}

fn extract_response_schema_from_cached(command: &CachedCommand) -> Option<ResponseSchemaInfo> {
    let successful = cached_successful_responses(command);
    let preferred = if command.has_binary_response() {
        successful
            .iter()
            .find(|response| response.is_binary())
            .copied()
    } else {
        preferred_text_response(&successful)
    }?;
    let content_type = preferred.content_type.as_ref()?;
    let schema = serde_json::from_str(preferred.schema.as_ref()?).ok()?;
    let example = preferred
        .example
        .as_ref()
        .and_then(|example| serde_json::from_str(example).ok());

    Some(ResponseSchemaInfo {
        content_type: content_type.clone(),
        binary: command.has_binary_response(),
        ambiguous_binary: command.has_ambiguous_binary_response(),
        schema,
        example,
    })
}

/// Resolves the manifest group key: `display_group` > first tag > default.
fn effective_group_key(cmd: &CommandInfo) -> String {
    cmd.display_group
        .as_ref()
        .or_else(|| cmd.original_tags.first())
        .map_or_else(
            || constants::DEFAULT_GROUP.to_string(),
            |s| to_kebab_case(s),
        )
}

/// Extracts security schemes from the cached spec for the capability manifest
fn extract_security_schemes(spec: &CachedSpec) -> HashMap<String, SecuritySchemeInfo> {
    let mut security_schemes = HashMap::new();

    for (name, scheme) in &spec.security_schemes {
        let scheme_info = SecuritySchemeInfo {
            scheme_type: scheme.scheme_type.clone(),
            description: scheme.description.clone(),
            details: cached_security_scheme_details(scheme),
            aperture_secret: scheme.aperture_secret.clone(),
        };

        security_schemes.insert(name.clone(), scheme_info);
    }

    security_schemes
}

fn cached_security_scheme_details(
    scheme: &crate::cache::models::CachedSecurityScheme,
) -> SecuritySchemeDetails {
    match scheme.scheme_type.as_str() {
        "oauth2" => SecuritySchemeDetails::OAuth2 {
            flows: scheme
                .oauth2_flows
                .as_deref()
                .and_then(|flows| serde_json::from_str(flows).ok())
                .unwrap_or_default(),
            execution_mode: "externalBearerToken".to_string(),
            token_grants_verified: false,
        },
        constants::SECURITY_TYPE_HTTP => cached_http_security_details(scheme),
        constants::AUTH_SCHEME_APIKEY => SecuritySchemeDetails::ApiKey {
            location: scheme
                .location
                .clone()
                .unwrap_or_else(|| constants::LOCATION_HEADER.to_string()),
            name: scheme
                .parameter_name
                .clone()
                .unwrap_or_else(|| constants::HEADER_AUTHORIZATION.to_string()),
        },
        // Default to bearer for unknown types.
        _ => SecuritySchemeDetails::HttpBearer {
            bearer_format: None,
        },
    }
}

fn cached_http_security_details(
    scheme: &crate::cache::models::CachedSecurityScheme,
) -> SecuritySchemeDetails {
    match scheme.scheme.as_deref() {
        Some(constants::AUTH_SCHEME_BEARER) => SecuritySchemeDetails::HttpBearer {
            bearer_format: scheme.bearer_format.clone(),
        },
        Some(constants::AUTH_SCHEME_BASIC) => SecuritySchemeDetails::HttpBasic,
        _ => SecuritySchemeDetails::HttpBearer {
            bearer_format: None,
        },
    }
}

fn operation_command_name(operation: &Operation, method: &str) -> String {
    operation
        .operation_id
        .as_ref()
        .map_or_else(|| method.to_lowercase(), |op_id| to_kebab_case(op_id))
}

fn extract_operation_parameters(operation: &Operation, spec: &OpenAPI) -> Vec<ParameterInfo> {
    operation
        .parameters
        .iter()
        .filter_map(|param_ref| match param_ref {
            ReferenceOr::Item(param) => Some(convert_openapi_parameter_to_info(param, spec)),
            ReferenceOr::Reference { reference } => resolve_parameter_reference(spec, reference)
                .ok()
                .map(|param| convert_openapi_parameter_to_info(&param, spec)),
        })
        .collect()
}

fn is_json_media_type(content_type: &str) -> bool {
    let normalized = content_type
        .split(';')
        .next()
        .unwrap_or(content_type)
        .trim()
        .to_ascii_lowercase();
    normalized == constants::CONTENT_TYPE_JSON || normalized.ends_with("+json")
}

fn inline_media_is_binary(content_type: &str, media_type: &openapiv3::MediaType) -> bool {
    let Some(ReferenceOr::Item(schema)) = media_type.schema.as_ref() else {
        return false;
    };
    serde_json::to_string(schema).is_ok_and(|schema| {
        crate::cache::models::is_supported_binary_media_schema(content_type, &schema)
    })
}

fn preferred_request_body_media(
    body: &openapiv3::RequestBody,
) -> Option<(&str, &openapiv3::MediaType)> {
    body.content
        .iter()
        .find(|(content_type, _)| is_json_media_type(content_type))
        .or_else(|| {
            body.content
                .iter()
                .find(|(content_type, media_type)| inline_media_is_binary(content_type, media_type))
        })
        .map(|(content_type, media_type)| (content_type.as_str(), media_type))
}

fn extract_request_body_info(operation: &Operation) -> Option<RequestBodyInfo> {
    let Some(ReferenceOr::Item(body)) = operation.request_body.as_ref() else {
        return None;
    };
    let (content_type, media_type) = preferred_request_body_media(body)?;
    let example = media_type
        .example
        .as_ref()
        .map(|ex| serde_json::to_string(ex).unwrap_or_else(|_| ex.to_string()));

    let binary = inline_media_is_binary(content_type, media_type);
    Some(RequestBodyInfo {
        required: body.required,
        content_type: content_type.to_string(),
        binary,
        description: body.description.clone(),
        example,
    })
}

fn extract_security_requirements(
    operation: &Operation,
    global_security: Option<&[openapiv3::SecurityRequirement]>,
) -> Vec<Vec<String>> {
    operation
        .security
        .as_deref()
        .or(global_security)
        .map_or_else(Vec::new, |reqs| {
            reqs.iter()
                .map(|req| req.keys().cloned().collect())
                .collect()
        })
}

/// Converts an `OpenAPI` operation to `CommandInfo` with full metadata
fn convert_openapi_operation_to_info(
    method: &str,
    path: &str,
    operation: &Operation,
    spec: &OpenAPI,
    global_security: Option<&Vec<openapiv3::SecurityRequirement>>,
) -> CommandInfo {
    let command_name = operation_command_name(operation, method);
    let parameters = extract_operation_parameters(operation, spec);
    let request_body = extract_request_body_info(operation);
    let security_requirements =
        extract_security_requirements(operation, global_security.map(std::vec::Vec::as_slice));
    let response_schema = extract_response_schema_from_operation(operation, spec);

    CommandInfo {
        name: command_name,
        method: method.to_uppercase(),
        path: path.to_string(),
        description: operation.description.clone(),
        summary: operation.summary.clone(),
        operation_id: operation.operation_id.clone().unwrap_or_default(),
        parameters,
        request_body,
        security_requirements,
        security_scopes: operation
            .security
            .as_ref()
            .or(global_security)
            .map(|groups| {
                groups
                    .iter()
                    .map(|group| {
                        group
                            .iter()
                            .map(|(name, scopes)| (name.clone(), scopes.clone()))
                            .collect()
                    })
                    .collect()
            })
            .unwrap_or_default(),
        tags: operation.tags.iter().map(|t| to_kebab_case(t)).collect(),
        original_tags: operation.tags.clone(),
        deprecated: operation.deprecated,
        external_docs_url: operation
            .external_docs
            .as_ref()
            .map(|docs| docs.url.clone()),
        response_schema,
        // Command mapping fields start as None/empty/false here; they are
        // overlaid from the cached spec in generate_capability_manifest_from_openapi().
        display_group: None,
        display_name: None,
        aliases: vec![],
        hidden: false,
        pagination: PaginationManifestInfo::default(),
    }
}

/// Collects media from every explicit, range, and default response that can succeed.
fn successful_response_media(
    operation: &Operation,
    spec: &OpenAPI,
) -> Vec<(String, openapiv3::MediaType)> {
    crate::spec::project_response_declarations(spec, &operation.responses)
        .into_iter()
        .filter(|(status, _)| crate::spec::response_status_may_be_successful(status))
        .filter_map(|(_, response)| response)
        .flat_map(|response| response.content.into_iter())
        .collect()
}

fn preferred_response_media<'a>(
    media: &'a [(String, openapiv3::MediaType)],
    spec: &OpenAPI,
    has_binary: bool,
) -> Option<(&'a str, &'a openapiv3::MediaType)> {
    if has_binary {
        return media
            .iter()
            .find(|(content_type, media_type)| {
                response_media_is_binary(content_type, media_type, spec)
            })
            .map(|(content_type, media_type)| (content_type.as_str(), media_type));
    }
    media
        .iter()
        .find(|(content_type, _)| is_json_media_type(content_type))
        .or_else(|| media.first())
        .map(|(content_type, media_type)| (content_type.as_str(), media_type))
}

fn extract_response_schema_from_operation(
    operation: &Operation,
    spec: &OpenAPI,
) -> Option<ResponseSchemaInfo> {
    let media = successful_response_media(operation, spec);
    let has_binary = media
        .iter()
        .any(|(content_type, media_type)| response_media_is_binary(content_type, media_type, spec));
    let has_text = media.iter().any(|(content_type, media_type)| {
        !response_media_is_binary(content_type, media_type, spec)
    });
    let (content_type, media_type) = preferred_response_media(&media, spec, has_binary)?;
    extract_response_schema_from_media(content_type, media_type, spec, has_binary && has_text)
}

/// Classifies one projected response medium using the shared schema rules.
fn response_media_is_binary(
    content_type: &str,
    media_type: &openapiv3::MediaType,
    spec: &OpenAPI,
) -> bool {
    extract_schema_value(media_type, spec).is_some_and(|schema| {
        serde_json::to_string(&schema).is_ok_and(|schema| {
            crate::cache::models::is_supported_binary_media_schema(content_type, &schema)
        })
    })
}

fn extract_response_schema_from_media(
    content_type: &str,
    media_type: &openapiv3::MediaType,
    spec: &OpenAPI,
    ambiguous_binary: bool,
) -> Option<ResponseSchemaInfo> {
    let schema = extract_schema_value(media_type, spec)?;
    Some(ResponseSchemaInfo {
        content_type: content_type.to_string(),
        binary: response_media_is_binary(content_type, media_type, spec),
        ambiguous_binary,
        schema,
        example: extract_response_example(media_type),
    })
}

fn extract_schema_value(
    media_type: &openapiv3::MediaType,
    spec: &OpenAPI,
) -> Option<serde_json::Value> {
    let schema_ref = media_type.schema.as_ref()?;

    match schema_ref {
        ReferenceOr::Item(schema) => serde_json::to_value(schema).ok(),
        ReferenceOr::Reference { reference } => {
            let resolved = resolve_schema_reference(spec, reference).ok()?;
            serde_json::to_value(&resolved).ok()
        }
    }
}

fn extract_response_example(media_type: &openapiv3::MediaType) -> Option<serde_json::Value> {
    media_type
        .example
        .as_ref()
        .and_then(|ex| serde_json::to_value(ex).ok())
}

/// Converts an `OpenAPI` parameter to `ParameterInfo` with full metadata
fn convert_openapi_parameter_to_info(param: &OpenApiParameter, spec: &OpenAPI) -> ParameterInfo {
    let (param_data, location_str) = match param {
        OpenApiParameter::Query { parameter_data, .. } => {
            (parameter_data, constants::PARAM_LOCATION_QUERY)
        }
        OpenApiParameter::Header { parameter_data, .. } => {
            (parameter_data, constants::PARAM_LOCATION_HEADER)
        }
        OpenApiParameter::Path { parameter_data, .. } => {
            (parameter_data, constants::PARAM_LOCATION_PATH)
        }
        OpenApiParameter::Cookie { parameter_data, .. } => {
            (parameter_data, constants::PARAM_LOCATION_COOKIE)
        }
    };

    let schema = parameter_schema_json(&param_data.format, spec);
    let metadata = ParameterMetadata::from_schema(schema.as_deref());
    let schema_type = metadata
        .schema_type
        .unwrap_or_else(|| constants::SCHEMA_TYPE_STRING.to_string());
    let numeric_format = matches!(schema_type.as_str(), "integer" | "number");
    let example = param_data
        .example
        .as_ref()
        .map(serde_json::Value::to_string);
    let default_value = metadata.default.as_ref().map(serde_json::Value::to_string);

    ParameterInfo {
        name: param_data.name.clone(),
        location: location_str.to_string(),
        required: param_data.required,
        param_type: schema_type,
        description: param_data.description.clone().or(metadata.description),
        format: numeric_format.then_some(metadata.format).flatten(),
        default_value,
        enum_values: metadata.enum_values,
        example,
        constraints: metadata.constraints,
    }
}

/// Resolve the same schema positions used by the cached manifest path.
fn parameter_schema_json(
    format: &openapiv3::ParameterSchemaOrContent,
    spec: &OpenAPI,
) -> Option<String> {
    let openapiv3::ParameterSchemaOrContent::Schema(schema) = format else {
        return None;
    };
    let schema = serde_json::to_value(schema).ok()?;
    let schema = crate::spec::parameter_schema::resolve(spec, schema).ok()?;
    serde_json::to_string(&schema).ok()
}

/// Extracts security schemes directly from `OpenAPI` spec
fn extract_security_schemes_from_openapi(spec: &OpenAPI) -> HashMap<String, SecuritySchemeInfo> {
    let mut security_schemes = HashMap::new();

    let Some(components) = &spec.components else {
        return security_schemes;
    };

    for (name, scheme_ref) in &components.security_schemes {
        let ReferenceOr::Item(scheme) = scheme_ref else {
            continue;
        };

        let Some(scheme_info) = convert_openapi_security_scheme(name, scheme) else {
            continue;
        };

        security_schemes.insert(name.clone(), scheme_info);
    }

    security_schemes
}

/// Converts an `OpenAPI` security scheme to `SecuritySchemeInfo`
fn convert_openapi_security_scheme(
    _name: &str,
    scheme: &SecurityScheme,
) -> Option<SecuritySchemeInfo> {
    match scheme {
        SecurityScheme::APIKey {
            location,
            name: param_name,
            description,
            ..
        } => Some(convert_openapi_api_key_security_scheme(
            location,
            param_name,
            description.as_ref(),
            extract_aperture_secret_from_extensions(scheme),
        )),
        SecurityScheme::HTTP {
            scheme: http_scheme,
            bearer_format,
            description,
            ..
        } => Some(convert_openapi_http_security_scheme(
            http_scheme,
            bearer_format.as_ref(),
            description.as_ref(),
            extract_aperture_secret_from_extensions(scheme),
        )),
        SecurityScheme::OAuth2 {
            flows, description, ..
        } => Some(SecuritySchemeInfo {
            scheme_type: "oauth2".to_string(),
            description: description.clone(),
            details: SecuritySchemeDetails::OAuth2 {
                flows: serde_json::to_value(flows).expect("OAuth2 flows are serializable"),
                execution_mode: "externalBearerToken".to_string(),
                token_grants_verified: false,
            },
            aperture_secret: extract_aperture_secret_from_extensions(scheme),
        }),
        SecurityScheme::OpenIDConnect { .. } => None,
    }
}

fn convert_openapi_api_key_security_scheme(
    location: &openapiv3::APIKeyLocation,
    parameter_name: &str,
    description: Option<&String>,
    aperture_secret: Option<CachedApertureSecret>,
) -> SecuritySchemeInfo {
    let location_str = match location {
        openapiv3::APIKeyLocation::Query => constants::PARAM_LOCATION_QUERY,
        openapiv3::APIKeyLocation::Header => constants::PARAM_LOCATION_HEADER,
        openapiv3::APIKeyLocation::Cookie => constants::PARAM_LOCATION_COOKIE,
    };

    SecuritySchemeInfo {
        scheme_type: constants::AUTH_SCHEME_APIKEY.to_string(),
        description: description.cloned(),
        details: SecuritySchemeDetails::ApiKey {
            location: location_str.to_string(),
            name: parameter_name.to_string(),
        },
        aperture_secret,
    }
}

fn convert_openapi_http_security_scheme(
    http_scheme: &str,
    bearer_format: Option<&String>,
    description: Option<&String>,
    aperture_secret: Option<CachedApertureSecret>,
) -> SecuritySchemeInfo {
    let details = match http_scheme {
        constants::AUTH_SCHEME_BEARER => SecuritySchemeDetails::HttpBearer {
            bearer_format: bearer_format.cloned(),
        },
        constants::AUTH_SCHEME_BASIC => SecuritySchemeDetails::HttpBasic,
        _ => SecuritySchemeDetails::HttpBearer {
            bearer_format: None,
        },
    };

    SecuritySchemeInfo {
        scheme_type: constants::SECURITY_TYPE_HTTP.to_string(),
        description: description.cloned(),
        details,
        aperture_secret,
    }
}

/// Extracts x-aperture-secret extension from a security scheme's extensions
fn extract_aperture_secret_from_extensions(
    scheme: &SecurityScheme,
) -> Option<CachedApertureSecret> {
    security_scheme_extensions(scheme)
        .and_then(|extensions| extensions.get(constants::EXT_APERTURE_SECRET))
        .and_then(parse_aperture_secret_extension)
}

const fn security_scheme_extensions(
    scheme: &SecurityScheme,
) -> Option<&indexmap::IndexMap<String, serde_json::Value>> {
    match scheme {
        SecurityScheme::APIKey { extensions, .. }
        | SecurityScheme::HTTP { extensions, .. }
        | SecurityScheme::OAuth2 { extensions, .. } => Some(extensions),
        SecurityScheme::OpenIDConnect { .. } => None,
    }
}

fn parse_aperture_secret_extension(value: &serde_json::Value) -> Option<CachedApertureSecret> {
    let obj = value.as_object()?;
    let source = obj.get(constants::EXT_KEY_SOURCE)?.as_str()?;
    let name = obj.get(constants::EXT_KEY_NAME)?.as_str()?;

    if source != constants::SOURCE_ENV {
        return None;
    }

    Some(CachedApertureSecret {
        source: source.to_string(),
        name: name.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::models::{
        CachedApertureSecret, CachedCommand, CachedParameter, CachedSecurityScheme, CachedSpec,
        PaginationInfo,
    };

    #[test]
    fn test_command_name_conversion() {
        // Test that command names are properly converted
        assert_eq!(to_kebab_case("getUserById"), "get-user-by-id");
        assert_eq!(to_kebab_case("createUser"), "create-user");
        assert_eq!(to_kebab_case("list"), "list");
        assert_eq!(to_kebab_case("GET"), "get");
        assert_eq!(
            to_kebab_case("List an Organization's Issues"),
            "list-an-organizations-issues"
        );
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn test_generate_capability_manifest() {
        let mut security_schemes = HashMap::new();
        security_schemes.insert(
            "bearerAuth".to_string(),
            CachedSecurityScheme {
                name: "bearerAuth".to_string(),
                scheme_type: constants::SECURITY_TYPE_HTTP.to_string(),
                scheme: Some(constants::AUTH_SCHEME_BEARER.to_string()),
                location: Some(constants::LOCATION_HEADER.to_string()),
                parameter_name: Some(constants::HEADER_AUTHORIZATION.to_string()),
                description: None,
                oauth2_flows: None,
                bearer_format: None,
                aperture_secret: Some(CachedApertureSecret {
                    source: constants::SOURCE_ENV.to_string(),
                    name: "API_TOKEN".to_string(),
                }),
            },
        );

        let spec = CachedSpec {
            cache_format_version: crate::cache::models::CACHE_FORMAT_VERSION,
            name: "Test API".to_string(),
            version: "1.0.0".to_string(),
            commands: vec![CachedCommand {
                name: "users".to_string(),
                description: Some("Get user by ID".to_string()),
                summary: None,
                operation_id: "getUserById".to_string(),
                method: constants::HTTP_METHOD_GET.to_string(),
                path: "/users/{id}".to_string(),
                parameters: vec![CachedParameter {
                    serialization: crate::cache::models::ParameterSerialization::default(),
                    name: "id".to_string(),
                    location: constants::PARAM_LOCATION_PATH.to_string(),
                    required: true,
                    description: None,
                    schema: Some(constants::SCHEMA_TYPE_STRING.to_string()),
                    schema_type: Some(constants::SCHEMA_TYPE_STRING.to_string()),
                    format: None,
                    default_value: None,
                    enum_values: vec![],
                    example: None,
                }],
                request_body: None,
                responses: vec![],
                security_scopes: Vec::new(),
                security_requirements: vec![vec!["bearerAuth".to_string()]],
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
            base_url: Some("https://test-api.example.com".to_string()),
            servers: vec!["https://test-api.example.com".to_string()],
            security_schemes,
            skipped_endpoints: vec![],
            server_variables: HashMap::new(),
        };

        let manifest_json = generate_capability_manifest(&spec, None).unwrap();
        let manifest: ApiCapabilityManifest = serde_json::from_str(&manifest_json).unwrap();

        assert_eq!(manifest.api.name, "Test API");
        assert_eq!(manifest.api.version, "1.0.0");
        assert!(manifest.commands.contains_key("users"));

        let users_commands = &manifest.commands["users"];
        assert_eq!(users_commands.len(), 1);
        assert_eq!(users_commands[0].name, "get-user-by-id");
        assert_eq!(users_commands[0].method, constants::HTTP_METHOD_GET);
        assert_eq!(users_commands[0].parameters.len(), 1);
        assert_eq!(users_commands[0].parameters[0].name, "id");

        // Test security information extraction
        assert!(!manifest.security_schemes.is_empty());
        assert!(manifest.security_schemes.contains_key("bearerAuth"));
        let bearer_auth = &manifest.security_schemes["bearerAuth"];
        assert_eq!(bearer_auth.scheme_type, constants::SECURITY_TYPE_HTTP);
        assert!(matches!(
            &bearer_auth.details,
            SecuritySchemeDetails::HttpBearer { .. }
        ));
        assert!(bearer_auth.aperture_secret.is_some());
        let aperture_secret = bearer_auth.aperture_secret.as_ref().unwrap();
        assert_eq!(aperture_secret.name, "API_TOKEN");
        assert_eq!(aperture_secret.source, constants::SOURCE_ENV);

        let wire: serde_json::Value = serde_json::from_str(&manifest_json).unwrap();
        let batch = &wire["batch"];
        assert_eq!(batch["stdin"], "--batch-file -");
        assert_eq!(batch["quickstart"]["example"]["outputs"][0], "first");
        assert!(batch["filters"]
            .as_str()
            .unwrap()
            .starts_with(if cfg!(feature = "jq") { "jq" } else { "basic" }));
        // Test batch capability info
        assert_eq!(manifest.batch.file_formats, vec!["json", "yaml"]);
        let field_names: Vec<&str> = manifest
            .batch
            .operation_schema
            .fields
            .iter()
            .map(|f| f.name.as_str())
            .collect();
        assert!(field_names.contains(&"capture"));
        assert!(field_names.contains(&"capture_append"));
        assert!(field_names.contains(&"depends_on"));
        assert!(field_names.contains(&"args"));
        assert_eq!(
            manifest.batch.dependent_workflows.interpolation_syntax,
            "{{variable_name}}"
        );
        assert!(
            manifest
                .batch
                .dependent_workflows
                .dependent_execution
                .implicit_dependencies
        );
    }
}
