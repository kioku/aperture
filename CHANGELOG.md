# Changelog

All notable changes to this project will be documented in this file.

## [0.4.0] - 2026-12-30

### Dependencies and SDK migration

- Update Hyper to 1.11.1 and switch to the maintained YAML Serde fork.
- The Rust SDK's `Error::Yaml` variant now wraps `yaml_serde::Error`.
  Callers that construct this variant or use its `From` conversion can keep
  their existing imports by declaring
  `serde_yaml = { package = "yaml_serde", version = "0.10.4" }` in Cargo.toml.

### Batch execution

- Keep strict captures bound to their options, including boolean values in repeated reads.
- Check every selected cursor operation before starting the batch.
- Reject discovery flags in batch operations. Run discovery separately.
- Preserve the operation receipt without captured outputs if a summary filter fails.
- Reject strict-only fields in the SDK file parser. Use the strict CLI for these plans.
  Set idempotency keys on individual writes instead of sharing a default.

### Release tooling

- Build and publish the verified tag revision with locked dependencies.
- Prepare version changes separately from tagging the reviewed commit.
- Check binary size measurements against the selected commit and package version.

## [0.3.0] - 2026-12-29

### Bug Fixes

- Preserve metadata through annotated schema references
- Reject duplicate JSON response keys before normalization
- Fail closed on JSON decoder limits before response logging
- Resolve referenced request body schemas
- Validate effective headers and redact constraint errors
- Validate effective pagination queries and redact query secrets
- Suggest scoped help for invalid operation arguments
- Move the operation name into the collision key
- Respect batch retry limits and keep diagnostics machine-readable

### Documentation

- Update changelog for v0.2.0
- Clarify zerover and the release process
- Use native enum_values directly in capability manifests from 0.3.0

### Features

- Surface parameter metadata in help and manifests
- Validate declared parameter constraints before requests

### Miscellaneous Tasks

- Install pinned binaries and cache only cargo downloads

### Build

- Update audited dependencies and use jiff for cache timestamps
- Include the mapping lint fix for dependency verification
- Include the audited dependencies and mapping lint fix
- Strip unneeded symbols from nix executables

## [0.2.0] - 2026-10-06

### Bug Fixes

- Restore doc comment and #[must_use] on format_search_results
- **deps:** Bump aws-lc-sys to 0.39.0 and rustls-webpki to 0.103.10
- Count corrupt entries in cache stats
- Preserve empty selection retry behavior
- Bump rustls-webpki to 0.103.12 (#157)
- Treat dynamic help and examples as control flow
- Update auth hints to current secret commands
- Deduplicate shortcut candidates for deterministic resolution
- Prefer nested reinit guidance for config mapping
- Prefer nested config guidance in user-facing hints
- Expand discovery tips for overview and commands
- Preserve api no-op error semantics for machine flags
- Render search parameter flags in kebab case
- Use executable default values in canonical examples
- Include all required flags in request-body examples
- Accept documented powershell completion shell (#139)
- Keep completion working after global flags (#139)
- Tolerate server-var completion values (#139)
- Recover completion after unknown flag prefixes (#139)
- Recover config completion after unknown flags (#139)
- Preserve fish and powershell completion cursor state (#139)
- Resolve clippy violations blocking integration jobs
- Address rust 1.95 duration lint regressions
- Derive user agent from package version
- Only emit hints for matching unknown flags
- Remove remaining glyphs from archived future improvements doc
- Remove glyphs from pre-commit hook output
- Add fallible stdout line helper
- Handle broken pipe in api command output
- Route discovery stdout through pipe-safe writes
- Make remaining stdout status writes pipe-safe
- Propagate prompt stdout write errors
- Handle broken pipe in paginated NDJSON output
- Preserve default proxy handling without config proxies
- Include proxy flags in execution flag handling
- Redact malformed proxy credentials
- Ignore empty proxy environment values
- Apply proxy overrides to batch requests
- Repair cargo deny audit
- Harden binary operation boundaries
- Classify schema-less response variants safely
- Close binary response classification gaps
- Repair current Rust gates
- Make Nix crate fetches reliable
- Retry transport failures and preserve pagination targets
- Honor declared OpenAPI URL parameter serialization
- Enforce retry and pagination boundaries
- Preserve OpenAPI security groups and example payloads
- Address spec review parsing and authentication gaps
- Preserve cache semantics and safely reuse SDK clients
- Close cache and transport credential isolation gaps
- Satisfy current clippy result predicate lint
- Make keyword search deterministic and regex explicit
- Bound batch allocations and honor execution defaults and booleans
- Validate execution limits and parse batch command positions
- Prevent alias counts from dominating exact search matches
- Apply JSON error defaults to usage and parsing failures
- Bound batches and honor CLI defaults, booleans, search, and MSRV
- Isolate shared transport clients by effective timeout
- Secure response caching and reuse SDK HTTP clients
- Integrate grouped security with cache safeguards
- Redact non-unicode authentication errors
- Integrate request transport and schema boundaries
- Bound CLI dispatcher stack use
- Bypass response caching for authenticated proxies
- Recognize scheme-less proxy credentials
- Scope single-api discovery to requested cache
- Match multiword search intent with method qualifiers
- Repair workflow skill roots and agent interfaces
- Validate skill settings and portable filesystem checks
- Protect authenticated specification response diagnostics
- Guard decoded specification credentials and rollback errors
- Validate oauth2 tokens and preserve supported alternatives
- Preserve explicit operation security in openapi 3.1
- Integrate oauth2 support and repair HTTPS fixture sockets
- Bind operation redirects to the original origin
- Bound ordinary api response buffering
- Suppress authenticated operation body diagnostics
- Close authenticated diagnostic reflection paths
- Omit authenticated outgoing diagnostic metadata
- Omit untrusted proxy diagnostic metadata
- Omit credential-bearing operation diagnostics
- Integrate safe diagnostics with bounded response reads
- Preserve sensitivity of environment-backed headers
- Isolate header caches and omit TOML diagnostic inputs
- Reject retry duration overflow before execution
- Keep captured batch headers out of environment expansion
- Preserve header origins around implicit boolean arguments
- Keep shortcut resolution diagnostics off stdout

### Documentation

- Update changelog for v0.1.9
- Define canonical cli naming and aliases
- Document nested config taxonomy and migration
- Clarify discovery command roles in help text
- Define orient-find-inspect-execute discovery flow
- Describe api context landing behavior
- Describe command-scoped execution flags
- Document structured discovery output schemas
- Add shell completion usage guide
- Remove decorative glyphs from guides
- Normalize archived docs and ADR status
- Document proxy configuration
- Align response discovery limitations
- Keep request guidance compatible with current main
- Record final startup benchmark comparison
- Align benchmark summary with final measurements
- Teach complete Aperture workflows in bundled core skill
- Surface agent skills in help and clarify core activation

### Features

- Make exec ambiguity output actionable
- Add api-scoped shortcut resolution for exec
- Add canonical names for commands and run
- Add nested config command domains
- Make docs api output a reference index
- Add discovery next-step guidance in command output
- Add landing output for api context command
- Add onboarding next steps after config add
- Summarize partial spec acceptance on config add
- Add discovery structured-output flags
- Add json output for discovery commands
- Add json mode to config api list
- Generate canonical docs usage and examples
- Align runtime help and examples with api context
- Add completion command scaffolding
- Implement dynamic shell completion engine
- Add nushell completion support (#139)
- Add targeted hints for misplaced execution flags
- Add centralized discovery style primitives
- Add styled discovery formatters
- Apply semantic styling to discovery command output
- Add proxy configuration settings
- Add per-request proxy flags
- Resolve proxy configuration for requests
- Support byte-safe binary body I/O
- Preserve OpenAPI parameter serialization metadata
- Expose reproducible source build identity
- Host bundled and user workflow skills
- Add environment-backed specification authentication
- Support externally supplied oauth2 bearer tokens
- Include embedded source identity in version output
- Add structured JSON search results

### Miscellaneous Tasks

- Add video demonstration to the readme
- Change asset link in README.md
- Replace pre-commit framework with bash hooks and update ast-grep rules
- Add SKIP_ASTGREP escape hatch to pre-commit hook
- Run compl scan in pre-commit when available
- Fail compl gate and emit jsonl in pre-commit
- Serialize Nix dependency fetches
- Validate the actual Rust 1.91 minimum with locked features
- Integrate current main into cache changes
- Integrate base64 upgrade with reqwest update
- Integrate clap upgrade with serde update
- Integrate dirs upgrade with dependency updates

### Performance

- Skip disabled request and response logging work
- Avoid full command trees for targeted invocations
- Share spec snapshots across shortcut index entries

### Refactor

- Resolve all max-nesting-depth violations
- Simplify config and api dispatch
- Reduce complexity hotspots
- Reduce complexity hotspots
- Reduce complexity violations
- Reduce cyclomatic complexity hotspots
- Eliminate complexity hotspots at threshold 10
- Reduce api command complexity for compl gate
- Add centralized command guidance helpers
- Route error hints through command guidance
- Normalize built-in command examples
- Scope execution flags to api and run
- Remove decorative glyphs from docs output
- Split jq result formatting to satisfy complexity gate
- Split jq result formatting to satisfy complexity gate
- Split jq result formatting to satisfy complexity gate
- Split jq result formatting to satisfy complexity gate

### Testing

- Simplify empty selection continue coverage
- Add adversarial parser coverage for server vars and openapi 3.1 json
- Cover dynamic help and examples control flow
- Update hidden flag help expectations
- Cover malformed --show-examples parser inputs
- Cover malformed exec --api inputs (#138)
- Cover canonical and legacy cli command names
- Cover nested config command compatibility
- Cover malformed input for nested config parser
- Cover api context landing behavior
- Cover config add onboarding and partial summaries
- Verify scoped flag help and parsing behavior
- Cover structured discovery output modes
- Add shell completion coverage
- Cover completion parser edge cases (#139)
- Cover zsh completion script generation (#139)
- Cover misplaced execution flag hint detection
- Cover misplaced api and run flag placement errors
- Cover deprecated command help metadata
- Cover discovery color gating and machine output safety
- Add adversarial coverage for discovery style token handling
- Cover proxy resolution behavior
- Cover retried binary response output
- Make retry server sockets blocking across platforms
- Exercise unicode case folding across differing case
- Replace emoji fixtures with non-emoji unicode
- Support filesystem filename capabilities in skill fixtures
- Read embedded handbook examples with portable line endings
- Cover skills machinery without testing instruction text

### Build

- Narrow chrono and governor dependency features

## [0.1.9] - 2026-03-04

### Miscellaneous Tasks

- Batch update cargo dependencies (#112)
- Trigger binary-size workflow on push to feature branch
- Echo binary sizes to stdout for log capture
- Correct job output names and Windows step ID in binary-size workflow
- Remove dead push trigger and unused DATE env var from binary-size workflow
- Fix matrix output aggregation in binary-size workflow
- Align artifact action versions with rest of project
- Bump version to 0.1.9

### Bug Fixes

- Ensure dependent batch captures raw unfiltered response
- Validate duplicate operation IDs in batch dependency graph
- Track all capture_append providers for implicit dependencies
- Include operation IDs in cycle detection error messages
- Replace tautological assertion in dry-run integration test
- Treat capture failure as operation failure in batch result
- Store interpolated args in dependent batch operation results
- Remove false-positive dependency detection from literal {{ in args
- Reduce extract_variable_references visibility to module-private
- Treat empty capture/depends_on as absent in dependency detection
- Preserve JSON capture semantics for dependent workflows
- Preserve captured string values and JSON-escape list interpolation
- Apply batch rate limits in dependent execution mode
- Reject empty-string capture results
- Report concrete dependency cycle paths
- Resolve ast-grep no-println lint warnings
- Raise default log level to warn so spec-load warnings are visible
- Revert tracing::error! to eprintln! for user-facing usage errors
- Suppress no-println for errors.rs via rule ignores instead of per-call comments
- Restore multi-line eprintln! and add constraint rationale to ignores
- Use required_unless_present so --body-file satisfies required body
- Add body_file to --describe-json batch manifest
- Interpolate body_file path in dependent batch operations
- Reject body_file field when --body-file or --body appears in args
- Trim trailing whitespace from body read via --body-file
- Catch --body-file= equals-sign form in body_file conflict guard
- Restrict write_error visibility to private — test submodule accesses it as a child module
- Hoist wiremock imports to module level in resilience tests — remove redundant inner use statements
- Assert touch exit code in test_cleanup_removes_stale_tmp_files — distinguish spawn failure from non-zero exit
- Replace touch -d with File::set_modified for cross-platform mtime backdating
- Switch to platform-conditional TLS crypto provider
- Install platform-specific rustls crypto provider before client creation
- Correct PaginationInfo serde attrs and add PaginationInfo imports
- Prevent infinite loop when Link header URL has no query string
- Set PaginationManifestInfo default strategy to "none"
- Align pagination field indentation in docs_tests.rs
- Emit structured NDJSON error on mid-stream pagination failure
- Derive Copy on PaginationStrategy (fieldless enum)
- Warn when --jq is combined with --auto-paginate
- Document $ref response limitation in pagination heuristics
- Treat "skip" as record-offset in advance_offset_strategy
- Warn when --format is ignored with --auto-paginate

### Documentation

- Update changelog for v0.1.8 and automate via release CI
- Add documentation for v0.1.8 features
- Remove author attributions and agent-specific guidance files
- Update README performance claims to match measured values
- Add documentation for dependent batch workflows
- Document --body-file flag and body_file batch field
- Update cli/errors module comment to reflect writer-injection design
- Update binary size optimization doc for platform-conditional TLS
- Record v0.1.9 per-platform binary size measurements
- Update binary size claim to < 6 MB (default features, all platforms)
- Add --auto-paginate section to agent integration guide

### Features

- Extend BatchOperation with capture, capture_append, and depends_on fields
- Implement dependency graph validation and topological sort
- Implement variable interpolation engine
- Implement JQ-based value extraction for batch captures
- Wire dependent batch execution with topological ordering
- Expose batch schema and dependent workflow capabilities in --describe-json
- Add --body-file arg to generator command tree
- Extend extract_body to handle --body-file
- Add body_file field to BatchOperation
- Add binary-sizes.json and automate population from CI
- Implement --auto-paginate flag with cursor, offset, and link-header strategies

### Testing

- Add integration tests for dependent batch workflows
- Add coverage for --body-file flag
- Verify batch execution reads request body from body_file
- Cover body_file path interpolation in dependent batch
- Cover all print_error network branches via write_error
- Unit tests for execute_with_retry and execute_with_retry_tracking
- Cover cache management methods and temp-file cleanup
- To_json() coverage for all ErrorKind variants and external error types
- Extract FailThenSucceed responder to module level in resilience tests
- Add message assertion to test_to_json_http_request_kind
- Clarify doc comment on test_to_json_network_status_fallback_no_context
- Tighten retry exhaustion assertion — drop dead disjunct

## [0.1.8] - 2026-02-15

### Miscellaneous Tasks

- Remove duplicate crates.io publish step
- Move entire release process to GitHub Actions
- Apply rustfmt formatting
- Add conventional commit message hook
- Add cargo-deny configuration
- Add Dependabot configuration for cargo and github-actions
- Upgrade CI workflow
- Upgrade release workflow
- Add exclude list to Cargo.toml for crates.io hygiene
- Add fail-fast: false to integration-tests matrix
- Bump oas3 from 0.17.0 to 0.20.1
- Replace bincode with postcard for cache serialization
- Add nix build and flake check steps to CI workflow
- Add nix result symlink to .gitignore

### Bug Fixes

- Prevent panic on Unicode body truncation in logging
- Standardize redaction markers to [REDACTED]
- **cache:** Scrub auth headers before storing CachedRequestInfo
- **cache:** Skip caching for authenticated requests by default
- **deps:** Upgrade bytes to 1.11.1 to resolve RUSTSEC-2026-0007
- Validate API context names to prevent path traversal (#74)
- Address review findings for atomic I/O and advisory locking
- Resolve clippy warnings in cache_fingerprint_tests for CI
- Resolve ast-grep and clippy linting violations
- Honor global output format when api command uses default
- Resolve PR review findings for batch cache path and legacy docs
- Restore Zlib license in deny.toml
- Move unix-gated dependencies to cross-platform section
- Overlay command mapping fields onto --describe-json manifest
- Use effective display names in exec shortcut resolution paths
- Align mapping collision detection with generator name resolution
- Align search effective_command_path with generator name resolution
- Prevent secret removal from erasing command mappings and environment URLs
- Correct minor issues in search and shortcut resolution
- Align build_full_command group fallback with generator and search
- Add conflicts_with between --group and --operation in set-mapping
- Add conflicts_with between --group and --operation in remove-mapping
- Reject empty string values in command mapping configuration
- Avoid creating empty operation mapping entries
- Validate spec existence for mapping removals
- Honor mapped command names in help and listings
- Resolve mapped command names in operation translation

### Documentation

- Add homebrew and cargo-binstall installation options
- Add comprehensive debugging and logging guide
- Update debugging guide with new logging features
- **adr:** Document cache policy for authenticated requests
- Add Nix installation instructions to README
- Add ADR 009 for custom command mapping approach

### Features

- Initialize tracing-subscriber for debug logging
- Add -v flag for debug logging control
- Create logging module with redaction utilities
- Integrate logging into HTTP request/response execution
- Enhance logging security with expanded redaction
- Add APERTURE_LOG_FILE for file-based logging
- Add dynamic x-aperture-secret redaction in logs
- Warn on invalid APERTURE_LOG_FORMAT values
- **cache:** Add allow_authenticated config option
- **cache:** Add scrub_auth_headers utility function
- Spec cache fingerprint invalidation when source file changes (#75)
- Add flake.nix with package variants and devShell
- Add CommandMapping and OperationMapping models to ApiConfig
- Add display_group, display_name, aliases, hidden fields to CachedCommand
- Apply command mappings during spec transformation
- Update command tree generator to use display names, aliases, and hidden
- Update search and shortcuts to recognize display names and aliases
- Include mapping fields in --describe-json capability manifest
- Add CLI commands for managing command mappings
- Add --remove-alias flag to config set-mapping command

### Refactor

- Decouple execution core from CLI layer (clap, stdout) (#77)
- Resolve PR review findings for executor/CLI decoupling

### Testing

- Add integration tests for logging functionality
- **cache:** Add security tests for auth header scrubbing
- Add domain, translate, render, and executor decoupling coverage
- Add integration tests for command mapping feature
- Add unit tests for command mapping config manager methods
- Add search tests for display_name, alias, and display_group matching

## [0.1.7] - 2026-01-26

### Miscellaneous Tasks

- Add ast-grep configuration with custom Rust linting rules
- Suppress no-println warnings with ast-grep-ignore comments
- Exclude files with test modules from no-unwrap rule
- Update slab to 0.4.11 to fix RUSTSEC-2025-0047
- Suppress ast-grep no-println warnings in output module
- Update dependencies to latest versions
- Upgrade toml from 0.8 to 0.9
- Upgrade reqwest from 0.12 to 0.13
- Improve pre-commit hooks for better local testing

### Styling

- Fix ast-grep linting issues

### Bug Fixes

- Use sibling relationship for #[cfg(test)] module exclusion
- Resolve clippy warnings in test files and align pre-commit with CI
- Parse EDITOR env var to support commands with arguments
- **ci:** Override target-cpu=native to prevent SIGILL on cached builds
- **test:** Handle Windows .exe extension in binary name assertion
- Make quiet mode behavior consistent across all commands
- Show data in quiet mode for list-secrets and list-urls
- Switch from native-tls to rustls for cross-compilation support
- Use aws-lc-rs crypto backend instead of ring for Apple Silicon support
- Initialize rustls crypto provider for test compatibility
- **ci:** Add --force to cargo-nextest install for cache consistency
- **ci:** Add fallback check for cargo-nextest availability
- Filter skipped endpoints from --describe-json manifest
- **config:** Add debug assertions for type mismatches in set_setting
- Commit changelog before cargo release

### Documentation

- Restructure README and split into focused documentation (#61)
- Update binary size to 4.0MB (aws-lc-rs crypto backend)
- **config:** Add checklist for adding new settings
- Add documentation for v0.1.7 features

### Features

- **agent:** Expose response schemas in describe manifest (#60)
- Add quiet mode for agent-friendly output suppression
- Hide global flags from dynamic command help
- Add multi-platform release workflow with cargo-binstall support
- Auto-update homebrew formula on release
- Add endpoint statistics showing X of Y endpoints available
- Add toml_edit for comment-preserving config edits
- Add SettingKey enum and validation for config settings
- Add Set, Get, Settings subcommands to config
- Implement ConfigManager methods for settings
- Implement command handlers for set/get/settings
- **config:** Add timeout range validation
- Add Retry-After header parsing support
- Add RetryInfo and RetryResult for retry tracking
- Add RetryDefaults configuration struct
- Add retry settings to settings system
- Add retry-related command line flags
- Thread retry configuration through executor
- Wire retry configuration from CLI to executor
- Add retry fields to BatchOperation
- Integrate retry logic into batch execution
- Enhance JSON error output with detailed retry info

### Refactor

- Replace .unwrap() with .expect() in production code
- Eliminate all nested if statements (138 violations)
- Eliminate all max-nesting-depth violations (21 errors)
- Refine no-nested-if rule to reduce false positives
- Fix remaining no-nested-if violations after rule refinement
- Consolidate bonus score helpers into single generic function
- **config:** Extract value_from_config helper to reduce duplication
- Extract print_settings_list to reduce nesting depth
- Improve retry logic code quality
- Remove unused retry_status_codes config field

### Testing

- Add batch operations quiet mode integration test
- Add assertion verifying command count matches available endpoints
- Add unit tests for ConfigManager settings methods
- Add integration tests for config set/get/settings commands
- Add test verifying TOML comments are preserved by set_setting
- Add comprehensive unit tests for is_retryable_status
- Add integration tests for retry behavior
- Update settings count expectation for retry config

## [0.1.6] - 2025-11-12

### Miscellaneous Tasks

- Clean up unused imports and fix warnings
- Enhance release script with changelog automation

### Bug Fixes

- Resolve panic conditions and improve error handling
- Resolve panic conditions and improve error handling for production stability
- Rename help command to docs to avoid clap conflict
- **docs:** Replace .unwrap() with .ok() for consistency
- Resolve compilation errors with openapi31 and jq features
- Resolve variable shadowing to enable jq feature compilation
- Migrate to jaq v2.x to resolve compilation and functionality issues
- Convert tags with spaces to kebab-case for CLI compatibility
- Convert tags to kebab-case in documentation generator
- Resolve clap panic from parameter name conflicts and add boolean parameter support
- Enforce required boolean parameters with proper validation
- Make boolean path parameters consistently optional
- Ensure boolean parameters work correctly in positional args mode

### Documentation

- Update CLAUDE.md to reflect working jq feature with v2.x
- Update README to reflect working jq feature

### Features

- Add search command to CLI interface
- Add enhanced help with examples
- Improve error messages with smart suggestions
- Implement command shortcuts and aliases
- Integrate comprehensive documentation features
- Add original_tags field for full tag consistency in JSON manifests
- Add boolean header parameter support

### Refactor

- Break down long generate_command_help function
- Move inline imports to module/function level for better performance and readability
- Eliminate remaining high-priority inline imports in production code
- Fix final production code inline import in transformer.rs
- Complete inline import elimination - move all remaining imports to proper scope
- Complete standardization of import patterns

### Testing

- Fix list-commands assertion to expect 'General' instead of 'default'
- Add integration tests for --show-examples execution path

## [0.1.5] - 2025-08-23

### Release Highlights

- **Breaking**: CLI parameter flags now use kebab-case (e.g., `--user-id` instead of `--userId`)
- **Performance**: Binary size reduced by 67% (11MB → 3.6MB), test suite 75% faster (~30s → ~8s)
- **New Feature**: Optional OpenAPI 3.1 support via `--features openapi31`
- **Architecture**: Error system consolidated from 47+ types to 8 categories
- **Developer Experience**: Added cargo-nextest support and optimized CI pipeline

### Build

- Add cargo-nextest configuration for optimized testing

### Miscellaneous Tasks

- Optimize GitHub Actions workflow for faster testing

### Performance

- Implement binary caching in integration_tests.rs
- Migrate remaining tests to cached binary
- Implement MockServer pooling infrastructure

### Bug Fixes

- Redact authentication headers in dry-run output
- Convert parameter flags to kebab-case for CLI consistency
- Use unified parser for --describe-json to support OpenAPI 3.1
- Correct OpenAPI 3.1 parser string replacement
- Preserve security schemes during OpenAPI 3.1 to 3.0 conversion
- Reduce binary size from 11MB to 3.6MB
- Resolve clippy warnings after error consolidation
- Complete source code error consolidation migration
- Resolve final compilation errors in error consolidation
- Replace unwrap() with expect() and update error documentation
- Replace sleep-based delays with faster cache TTL
- Add missing Command import in cli_tests.rs
- Resolve test timing and JSON parsing issues
- Address PR review issues and consolidate documentation
- Remove broken pooling infrastructure from test optimizations
- Correct nextest thread configuration syntax

### Documentation

- Update table of contents for JQ Support section
- Add comprehensive code-level optimization analysis and plan
- Add comprehensive documentation to error module
- Add comprehensive ADR for test suite optimization

### Features

- Add OpenAPI 3.1 support with oas3 fallback parser
- Make OpenAPI 3.1 support optional via openapi31 feature flag
- Complete error consolidation with helper methods and direct usage migration
- Complete error type consolidation for binary size reduction

### Refactor

- Optimize string allocations in error module using Cow
- Centralize string literals into constants module
- Split large execute_request function into smaller helpers
- Add ErrorKind and ErrorContext types
- Migrate specification errors to new structure
- Migrate authentication errors to new structure
- Migrate validation errors to new structure
- Migrate request/response errors to new structure
- Complete error consolidation migration
- Complete source code error consolidation
- Replace error macros with builder methods
- Split HttpRequest into Network and HttpRequest error kinds

### Testing

- Add comprehensive integration tests for kebab-case parameters
- Update existing tests for kebab-case parameter flags
- Add shared test utilities module
- Add test categorization attributes

## [0.1.4] - 2025-08-01

### Styling

- Remove emojis from interactive configuration output
- Remove all emojis from source code

### Bug Fixes

- Include auth-related warnings when building skip_endpoints list
- Add base64 encoding for basic auth credentials
- Prevent header injection in custom headers
- Include auth scheme names in skip messages
- Update test assertion for enhanced error message format
- Replace unwrap() with expect() in interactive config loop
- Improve kebab-case conversion for operation names
- Convert tag names to lowercase for CLI consistency
- Improve Unicode handling and simplify kebab-case conversion
- Ensure JSON manifest tag consistency and improve kebab-case conversion
- Handle server URL templates without panicking
- Resolve formatting and linting issues for server variable feature
- Improve backward compatibility error handling for template URLs
- Improve server variable error handling in URL resolution
- Replace panic with graceful error handling in URL resolver
- Preserve empty string defaults for server variables
- Add URL encoding for server variable values

### Documentation

- Update documentation for custom HTTP authentication support
- Update documentation for partial API support with unsupported auth
- Clarify basic auth environment variable format
- Update documentation for interactive secret configuration
- Improve thread safety documentation in interactive timeout handling
- Update version references to v0.1.4
- Add table of contents to README
- Update documentation and reorganize historical files

### Features

- Add support for custom HTTP authentication schemes
- Update validator to handle unsupported auth schemes in non-strict mode
- Update display logic to show auth-related skip reasons
- Add debug logging for auth header construction
- Add secrets field to ApiConfig for dynamic authentication
- Add set-secret and list-secrets CLI commands
- Implement secret management methods in ConfigManager
- Update authentication resolution to prioritize config secrets
- Add interactive input utilities for user prompts
- Add interactive secret configuration to ConfigManager
- Integrate interactive mode into set-secret CLI command
- Add input length limits and sanitization to interactive prompts
- Add graceful exit mechanisms for interrupted sessions
- Add comprehensive interactive testing infrastructure
- Add timeout mechanisms for user input sessions
- Add functional tests for authentication priority system
- Add secret removal commands and fix test race conditions
- Enhance error handling and validation with retry mechanisms
- Add server variable data models
- Implement server variable extraction in SpecTransformer
- Add --server-var CLI flag support
- Add server variable resolver with comprehensive validation
- Integrate server variable resolution into BaseUrlResolver
- Integrate server variable resolution into request execution
- Add template variable name validation

### Refactor

- Introduce AuthScheme enum and improve code organization
- Improve code organization
- Convert interactive.rs to module structure
- Decompose large methods in ConfigManager
- Flatten nested if statements in add_authentication_header
- Extract to_kebab_case into shared utils module
- Replace duplicated to_kebab_case with shared implementation
- Flatten nested conditionals in contains_template_variables
- Improve code readability based on PR review feedback

### Testing

- Add comprehensive tests for custom HTTP authentication schemes
- Add header injection validation tests
- Add missing test coverage for edge cases
- Verify auth scheme consistency
- Add comprehensive integration tests for secret configuration
- Add comprehensive tests for interactive secret configuration
- Enhance to_kebab_case unit tests with comprehensive edge cases
- Add integration tests for tag lowercase conversion
- Add comprehensive tests for server URL template detection

## [0.1.3] - 2025-07-22

### Performance

- Optimize content type validation to single iteration

### Bug Fixes

- Prevent stack overflow from circular parameter references
- Resolve parameter references in describe-json output
- Address PR review comments for batch JQ filtering
- Implement proper output suppression for batch operations
- Address PR review comments for strict flag implementation
- Address all PR review comments for partial spec acceptance
- Address PR review comments for reinit and UX improvements
- Handle endpoints with mixed content types correctly
- Address critical PR review issues for content type validation
- Support all JSON content type variants (+json suffix)
- Preserve strict mode preference during reinit
- Standardize warning display across commands

### Documentation

- Restore CHANGELOG.md release history
- Update README with parameter reference support

### Features

- Add support for parameter references in OpenAPI specifications
- Enable JQ filtering for --describe-json output
- Add JQ filtering support for batch operations with --json-errors
- Add ValidationResult types with backward compatibility
- Add --strict flag to config add command
- Add validation mode to SpecValidator
- Add --strict flag for partial spec acceptance with warnings
- Add warnings for endpoints with mixed content types

### Refactor

- Extract parameter reference resolution to shared module
- Reduce MAX_REFERENCE_DEPTH from 50 to 10
- Improve content type handling and update docs
- Flatten deeply nested code for improved readability

### Testing

- Add comprehensive tests for circular parameter references
- Add coverage for parameter names with special characters
- Add missing test coverage for edge cases

## [0.1.2] - 2025-07-12

### Miscellaneous Tasks

- Rename phase3_integration_tests.rs to command_syntax_integration_tests.rs
- Prepare release v0.1.2

### Performance

- Optimize cache version checking with global metadata file
- Optimize timeout test execution with configurable timeouts

### Bug Fixes

- Implement critical Phase 1 stability fixes
- Replace jq-rs with jaq for pure Rust implementation
- Resolve issues and improve JQ implementation
- Address critical Phase 3 PR review issues

### Documentation

- Add core enhancement roadmap for v0.1.x series
- Add comprehensive Phase 3 features documentation

### Features

- Implement context-aware error messages for HTTP failures
- Implement command discovery with list-commands subcommand
- Implement configuration re-initialization and cache versioning
- Implement remote spec support with non-breaking API design
- Implement advanced output formatting with --format flag
- Implement jq filtering support for response processing
- Add batch processing module scaffold
- Integrate batch processing into CLI
- Implement response cache infrastructure
- Add cache management CLI commands and global cache flags
- Integrate response caching into executor
- Implement experimental flag-based parameter syntax
- Stabilize flag-based parameter syntax as default

### Refactor

- Remove redundant HttpError variant

### Testing

- Add ignored tests for remote spec support
- Add ignored tests for JQ filtering feature
- Add comprehensive Phase 3 integration tests

## [0.1.1] - 2025-07-04

### Miscellaneous Tasks

- Prepare for v0.1.1 release

### Styling

- Remove emojis from error messages

### Documentation

- Add comprehensive code review and future improvements documentation

### Features

- Add specific error variants to replace generic Config errors
- Enrich cached models with OpenAPI metadata for better agent support
- Redesign ApiCapabilityManifest for stable agent contract
- Implement manifest generation from original OpenAPI specs
- Add description and bearer_format fields to CachedSecurityScheme
- Add comprehensive x-aperture-secret validation

### Refactor

- Extract validation and transformation logic into spec module
- Use new spec module components in ConfigManager
- Update error handling to use specific error variants
- Extract HTTP method arrays to shared helper function

## [0.1.0] - 2025-06-30

### Miscellaneous Tasks

- Init and add project docs
- Update dependencies to latest compatible versions

### Styling

- Apply cargo fmt formatting

### Bug Fixes

- Add APERTURE_CONFIG_DIR support in main.rs
- Implement mutex-based test isolation and resolve clippy warnings
- Correct base URL resolution priority hierarchy
- Resolve parallel test execution issues with environment variables

### Documentation

- Update plan progress
- Update plan.md to reflect Phase 2 completion
- Add README.md and MIT LICENSE
- Update plan.md to reflect Phase 3.1 and 3.2 completion
- Update plan.md to reflect Phase 3.3 completion
- Update plan.md to reflect Phase 3.4 completion
- Add CLAUDE.md guidance file and enhance README
- Update plan.md to reflect Phase 1-3 completion
- Add adr for dynamic command generation string lifetime approach
- Add adrs for http executor design and test isolation
- Add comprehensive base URL management documentation
- Add ADR-005 for security authentication and custom headers
- Update ADR-005 to reflect complete x-aperture-secret implementation
- Update documentation to reflect production-ready status

### Features

- Initialise project and configure development workflow
- Define core application error enum and tests
- Implement data model for config.toml
- Implement security and secret source models
- Define data models for cached spec representation
- Create file system abstraction for testability
- Implement 'config add' spec validation and caching
- Implement list_specs function
- Implement list_specs and remove_spec functions
- Implement list_specs, remove_spec, and edit_spec functions
- Build clap interface for config command suite and fix related issues
- Implement OpenAPI validation and caching in add_spec
- Implement cached spec loader
- Implement dynamic command generator
- Complete phase 4 dynamic command generation and execution engine
- Implement full dynamic command generation from cached specs
- Implement http request executor with full functionality
- Restore tag-based namespace organization in generator
- Enhance error handling and help text for better UX
- Add global flags for agent features
- Add JSON serialization for structured error output
- Implement --describe-json capability manifest
- Implement --dry-run and --idempotency-key flags
- Integrate agent flags in application flow
- Add base URL support to cached specs and API configs
- Implement base URL resolver with priority hierarchy
- Integrate BaseUrlResolver with executor and agent manifest
- Add CLI management commands for base URL configuration
- Release process with standard Rust workflow
- Add security scheme models to cached spec representation
- Implement security scheme extraction from OpenAPI specs
- Implement authentication header building with security schemes
- Add custom header support with --header CLI flag
- Complete agent capability manifest security extraction
- Add comprehensive security and header integration tests
- Upgrade openapiv3 dependency from 1.0.0 to 2.2.0
- Implement x-aperture-secret extension parsing in SecurityScheme transformation
- Implement global security inheritance for OpenAPI operations
- Prepare repository for open source release
- Rename package to aperture-cli for crates.io uniqueness

### Refactor

- Move engine tests to tests directory
- Pass base url as parameter to fix test isolation

### Testing

- Add comprehensive integration tests with wiremock
- Add comprehensive integration tests for agent features
- Update tests for new CachedSpec base URL fields
- Add OpenAPI spec fixtures with x-aperture-secret extensions
- Add comprehensive x-aperture-secret extension parsing integration tests

<!-- generated by git-cliff -->
