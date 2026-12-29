use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct GlobalConfig {
    #[serde(default)]
    pub skills: SkillsConfig,
    #[serde(default = "default_timeout_secs_value")]
    pub default_timeout_secs: u64,
    /// Maximum ordinary API response bytes, before parsing or diagnostics.
    #[serde(default = "default_max_response_bytes_value")]
    pub max_response_bytes: u64,
    #[serde(default)]
    pub agent_defaults: AgentDefaults,
    /// Default retry configuration for transient failures
    #[serde(default)]
    pub retry_defaults: RetryDefaults,
    /// Default proxy configuration for API requests.
    #[serde(default)]
    pub proxy: ProxyConfig,
    /// Per-API configuration overrides
    #[serde(default)]
    pub api_configs: HashMap<String, ApiConfig>,
}

const fn default_max_response_bytes_value() -> u64 {
    crate::response_limit::DEFAULT_MAX_RESPONSE_BYTES
}

const fn default_timeout_secs_value() -> u64 {
    30
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct AgentDefaults {
    #[serde(default)]
    pub json_errors: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default, PartialEq, Eq)]
pub struct ProxyConfig {
    /// Proxy URL for HTTP requests.
    #[serde(default)]
    pub http: Option<String>,
    /// Proxy URL for HTTPS requests.
    #[serde(default)]
    pub https: Option<String>,
    /// Hosts or domains that should bypass the configured proxy.
    #[serde(default)]
    pub no_proxy: Vec<String>,
    /// Optional proxy username; the password should come from `password_env`.
    #[serde(default)]
    pub username: Option<String>,
    /// Environment variable containing the proxy password.
    #[serde(default)]
    pub password_env: Option<String>,
}

/// Default retry configuration for API requests.
///
/// These settings control automatic retry behavior for transient failures.
/// Set `max_attempts` to 0 to disable retries (the default).
///
/// Retryable status codes are determined by the `is_retryable_status` function
/// in the resilience module (408, 429, 500-504 excluding 501/505).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RetryDefaults {
    /// Maximum number of retry attempts (0 = disabled, 1-10 recommended)
    #[serde(default)]
    pub max_attempts: u32,
    /// Initial delay between retries in milliseconds (default: 500ms)
    #[serde(default = "default_initial_delay_ms")]
    pub initial_delay_ms: u64,
    /// Maximum delay cap in milliseconds (default: 30000ms = 30s)
    #[serde(default = "default_max_delay_ms")]
    pub max_delay_ms: u64,
}

const fn default_initial_delay_ms() -> u64 {
    500
}

const fn default_max_delay_ms() -> u64 {
    30_000
}

impl Default for RetryDefaults {
    fn default() -> Self {
        Self {
            max_attempts: 0, // Disabled by default
            initial_delay_ms: default_initial_delay_ms(),
            max_delay_ms: default_max_delay_ms(),
        }
    }
}

impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
            skills: SkillsConfig::default(),
            default_timeout_secs: 30,
            max_response_bytes: default_max_response_bytes_value(),
            agent_defaults: AgentDefaults::default(),
            retry_defaults: RetryDefaults::default(),
            proxy: ProxyConfig::default(),
            api_configs: HashMap::new(),
        }
    }
}

/// A local allowlist for one authenticated JSON error contract.
#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct ErrorReasonContract {
    pub origin: String,
    pub operation_id: String,
    pub status: u16,
    pub pointer: String,
    pub codes: HashMap<String, String>,
}

/// Per-API configuration for base URLs and environment-specific settings
#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct ApiConfig {
    /// Local configuration only. API descriptions cannot authorize diagnostics.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub error_reasons: Vec<ErrorReasonContract>,
    /// Origin-bound environment reference used only for specification downloads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetch_auth: Option<super::fetch_auth::FetchAuth>,
    /// Override base URL for this API
    pub base_url_override: Option<String>,
    /// Environment-specific base URLs (e.g., "dev", "staging", "prod")
    #[serde(default)]
    pub environment_urls: HashMap<String, String>,
    /// Whether this spec was added with --strict flag (preserved for reinit)
    #[serde(default)]
    pub strict_mode: bool,
    /// Secret configurations for security schemes (overrides x-aperture-secret extensions)
    #[serde(default)]
    pub secrets: HashMap<String, ApertureSecret>,
    /// Custom command tree mapping (rename groups, operations, add aliases, hide commands)
    #[serde(default)]
    pub command_mapping: Option<CommandMapping>,
}

impl ApiConfig {
    /// Returns true if this config entry has no meaningful user-configured data
    /// and can safely be removed from the global config.
    ///
    /// `strict_mode` is not considered because it is only meaningful when other
    /// config (like the spec itself) exists.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.error_reasons.is_empty()
            && self.base_url_override.is_none()
            && self.environment_urls.is_empty()
            && self.secrets.is_empty()
            && self.command_mapping.is_none()
            && self.fetch_auth.is_none()
    }
}

/// Custom command tree mapping for an API specification.
///
/// Allows users to customize the CLI command tree structure generated from an
/// `OpenAPI` spec without modifying the original specification. This is especially
/// useful for third-party specs with verbose or awkward naming.
///
/// Config-based mappings take precedence over default tag/operationId naming.
#[derive(Debug, Deserialize, Serialize, Clone, Default, PartialEq, Eq)]
pub struct CommandMapping {
    /// Tag group renames: original tag name → custom display name.
    /// The original tag (as it appears in the `OpenAPI` spec) is the key,
    /// and the desired CLI group name is the value.
    #[serde(default)]
    pub groups: HashMap<String, String>,
    /// Per-operation mappings keyed by the original operationId from the `OpenAPI` spec.
    #[serde(default)]
    pub operations: HashMap<String, OperationMapping>,
}

/// Mapping overrides for a single API operation.
#[derive(Debug, Deserialize, Serialize, Clone, Default, PartialEq, Eq)]
pub struct OperationMapping {
    /// Override the subcommand name (replaces the kebab-cased operationId)
    #[serde(default)]
    pub name: Option<String>,
    /// Override the command group (replaces the tag-based group)
    #[serde(default)]
    pub group: Option<String>,
    /// Additional subcommand aliases
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Whether this command is hidden from help output
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ApertureSecret {
    pub source: SecretSource,
    pub name: String,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq, Clone)]
#[serde(rename_all = "camelCase")]
pub enum SecretSource {
    Env,
    // Keychain, // Future option
}

/// User workflow library configuration; paths are literal, with no shell expansion.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SkillsConfig {
    #[serde(default = "default_skills_directory")]
    pub directory: String,
}
impl Default for SkillsConfig {
    fn default() -> Self {
        Self {
            directory: default_skills_directory(),
        }
    }
}

fn default_skills_directory() -> String {
    "skills".into()
}
