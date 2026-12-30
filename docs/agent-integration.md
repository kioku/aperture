# Agent Integration Guide

Aperture is designed as an API execution runtime for autonomous AI agents. This guide covers the features that make Aperture agent-friendly and patterns for integrating it into agentic workflows.

## Start with the bundled handbook

Run `aperture skills get core --full` for the self-contained operating handbook matched to the running CLI. It introduces Aperture, maps its commands, and teaches discovery, configuration/authentication, request construction, output, pagination, batches, retry safety, caches, and verification. It is compiled into Cargo, Nix, and standalone binaries; agents need no registry, companion files, or network to read it.

Use [skills/aperture/SKILL.md](../skills/aperture/SKILL.md) as the agent-discovery entry point. It starts with scoped discovery. Read relevant local workflows before acting and consult the full handbook as needed. Skills never grant execution permissions. See [Workflow skills](skills.md) for installation and storage details; consult generated help and manifests for actual API operation names and supported flags.

## Design Philosophy

Traditional API CLI tools optimize for human developers: interactive prompts, colorized output, verbose help text. Aperture takes a different approach:

- **Structured I/O**: JSON in, JSON out—no parsing HTML error pages
- **Predictable Errors**: Machine-readable error codes with actionable context
- **Fast Invocation**: Sub-10ms startup for high-frequency tool calling
- **Self-Describing**: Capability manifests for runtime API discovery
- **Stateless Execution**: Each invocation is independent and idempotent-safe

## Capability Manifest

The `--describe-json` flag outputs a complete manifest of available API operations, enabling agents to discover capabilities at runtime without parsing help text.

```bash
aperture api my-api --describe-json
```

**Output structure:**

```json
{
  "api": {
    "name": "My API",
    "version": "1.0.0",
    "description": "API description",
    "base_url": "https://api.example.com"
  },
  "commands": {
    "users": [
      {
        "name": "get-user-by-id",
        "method": "GET",
        "path": "/users/{id}",
        "description": "Retrieve a user by ID",
        "summary": "Get user by ID",
        "operation_id": "getUserById",
        "parameters": [
          {
            "name": "id",
            "location": "path",
            "required": true,
            "param_type": "string",
            "description": "User ID"
          }
        ],
        "request_body": null,
        "security_requirements": [["bearerAuth"]],
        "tags": ["users"],
        "response_schema": {
          "content_type": "application/json",
          "schema": {"type": "object", "properties": {"id": {"type": "integer"}}},
          "example": {"id": 123, "name": "Alice"}
        },
        "display_name": "fetch",
        "display_group": "accounts",
        "aliases": ["get", "show"],
        "hidden": false
      }
    ]
  },
  "security_schemes": {
    "bearerAuth": {
      "type": "http",
      "scheme": "bearer"
    }
  },
  "batch": {
    "file_formats": ["json", "yaml"],
    "operation_schema": { "fields": ["..."] },
    "dependent_workflows": {
      "interpolation_syntax": "{{variable_name}}",
      "execution_modes": { "concurrent": "...", "dependent": "..." },
      "dependent_execution": { "ordering": "...", "failure_mode": "...", "implicit_dependencies": true, "variable_types": { "scalar": "...", "list": "..." } }
    }
  }
}
```

Parameter descriptions prefer the parameter-level `description`, falling back to
`schema.description`. Generated operation help also displays declared defaults,
allowed values, numeric bounds, string lengths, and patterns.

Parameter manifest entries optionally include `minimum`, `maximum`,
`exclusive_minimum`, `exclusive_maximum`, `min_length`, `max_length`, and `pattern`.
Exclusive-bound flags are omitted when false. Integer and number `format` values
use their OpenAPI spelling (for example, `int32`, `int64`, or `double`).
Since 0.3.0, `enum_values` contains native JSON values such as
`["small", "large"]` or `[10, 20]`. Use each value directly. Rust consumers
should accept `Vec<serde_json::Value>` for this field. Existing `default_value`
strings are unchanged.

Aperture checks supported parameter constraints before sending a request,
including during `--dry-run`. If a value fails validation, check the operation
help for the declared constraints and correct the value before retrying.

Metadata also follows single-branch `allOf` wrappers that only annotate a schema
(for example, a description alongside a referenced schema). Compositions with
multiple branches or sibling constraints are not flattened into scalar metadata.
Exclusive-bound flags describe OpenAPI 3.0 boolean exclusivity; numeric exclusive
bounds in OpenAPI 3.1 remain subject to the existing parser compatibility limits.

For a named context, find a command and its request and response shapes in one local call.

```sh
aperture search orders --api my-api --schema
```

This returns compact JSON with the total `matches` and up to five ranked `results`. Only a unique match includes parameter flags, a declared body if present and potential success responses. A null schema means the shape is unknown. Check the method, path and required inputs. Narrow ambiguous searches or inspect `aperture docs` before using the returned `args` in a batch. Search reads registered specifications and never verifies remote permissions.

The `batch` section describes the batch file schema and dependent workflow capabilities. Agents can query it directly:

```bash
# Get a small inline example and the filters supported by this binary
aperture api my-api --describe-json --jq '.batch.quickstart'
aperture api my-api --describe-json --jq '.batch.filters'

# Discover batch operation fields
aperture api my-api --describe-json --jq '.batch.operation_schema'

# Discover dependent workflow semantics
aperture api my-api --describe-json --jq '.batch.dependent_workflows'
```

**Command mapping fields in the manifest:**

| Field | Type | Description |
|-------|------|-------------|
| `display_name` | `string?` | Effective subcommand name (from command mapping). Omitted if no rename. |
| `display_group` | `string?` | Effective group name (from command mapping). Omitted if no rename. |
| `aliases` | `string[]` | Additional subcommand aliases. Omitted if empty. |
| `hidden` | `boolean` | Whether the command is hidden from help output. Omitted if `false`. |

When command mappings are configured, the manifest groups commands by their **effective** group name (i.e., `display_group` if set, otherwise the original tag). Agents should use the manifest's group keys and `name`/`display_name` fields to construct correct CLI invocations.

*Note: Additional metadata fields such as `deprecated`, `external_docs_url`, `original_tags` on commands, and `description`, `x-aperture-secret` on security schemes may also be present.*

### Binary body capabilities

For a supported single-part OpenAPI `string`/`binary` body (including octet-stream, image, and PDF media),
`request_body.binary` or `response_schema.binary` is `true` in the manifest. Agents must use
`--body-file PATH` (or `--body-file -` for stdin) for binary requests. A binary response requires
`--output-file PATH` or `--output-file -`; stdout mode emits only exact response bytes.

Do not combine binary operations with response caching. Do not combine binary responses with
JQ, text formatting, auto-pagination, or batch capture. The batch `body_file` field is supported
for binary uploads, while binary-response batch operations fail before sending.

### Response Schema Limitations

The `response_schema` field considers potentially successful numeric statuses, the `2XX` range, and `default` responses, but has limitations:

- **Schema `$ref` references are resolved**: Top-level references like `$ref: '#/components/schemas/User'` are expanded inline.
- **Local response references are resolved**: References like `$ref: '#/components/responses/UserResponse'`, including local reference chains, participate in schema extraction.
- **Nested references remain as-is**: References within object properties are not recursively resolved.

**Usage patterns:**

```bash
# List all available operations
aperture api my-api --describe-json | jq '.commands | keys'

# Get parameters for a specific operation
aperture api my-api --describe-json | jq '.commands.users[] | select(.name == "get-user-by-id")'

# Check authentication requirements
aperture api my-api --describe-json | jq '.security_schemes'
```

## Structured Errors

The `--json-errors` flag ensures all errors are output as structured JSON, enabling programmatic error handling.

```bash
aperture api my-api --json-errors users get-user-by-id --id 123
```

**Error response structure:**

```json
{
  "error_type": "Authentication",
  "message": "Environment variable 'API_TOKEN' is not set",
  "context": "Set the environment variable before retrying",
  "details": {
    "scheme_name": "bearerAuth",
    "env_var": "API_TOKEN"
  }
}
```

**Error categories:**

| Type | Description |
|------|-------------|
| `Specification` | Spec not found, corrupted cache |
| `Authentication` | Missing secrets, invalid credentials |
| `Validation` | Invalid input parameters |
| `Network` | Connection failures, DNS errors, timeouts |
| `HttpError` | HTTP 4xx/5xx responses |
| `Headers` | Invalid header names or values |
| `ServerVariable` | Template variable resolution errors |
| `Runtime` | General operational errors |

## Quiet Mode

The `-q` or `--quiet` flag suppresses informational messages, outputting only data. Essential for clean JSON pipelines in agent workflows.

```bash
# Without quiet mode
aperture api my-api users list
# Output includes: "Fetching users..." and other status messages

# With quiet mode - only JSON data
aperture api my-api --quiet users list
# Output: {"users": [...]}

# Combine with jq for clean pipelines
aperture api my-api -q users list | jq '.users[].id'
```

**Behavior by command:**
- API operations: Suppresses progress/status messages, outputs only response data
- Config commands: Suppresses confirmation messages, outputs only requested data
- Batch operations: Suppresses per-operation progress, outputs only final summary

## Dry Run Mode

The `--dry-run` flag describes the HTTP request without executing it. Anonymous request details remain useful for validation; authenticated URLs, headers and JSON bodies are omitted.

```bash
aperture api my-api --dry-run users create --name "Test User"
```

**Authenticated output (selected fields):**

```json
{
  "dry_run": true,
  "method": "POST",
  "url": "<authenticated request URL omitted>",
  "headers": {},
  "body": "<authenticated request body omitted>",
  "operation_id": "createUser"
}
```

## Automatic Pagination

The `--auto-paginate` flag loops through all pages of a paginated API endpoint and streams each item as a line of NDJSON (newline-delimited JSON) to stdout.

```bash
# Stream all users as NDJSON
aperture api myapi --auto-paginate users list-users

# Pipe to jq for processing
aperture api myapi --auto-paginate issues list-issues | jq '.title'
```

**Strategy detection** is automatic — Aperture inspects the OpenAPI spec at cache time and selects the appropriate strategy:

| Strategy | Detection | Loop Mechanism |
|----------|-----------|----------------|
| Cursor | Response schema contains `next_cursor`, `after`, `continuation_token`, etc. | Extracts cursor from response body, injects as query param |
| Offset | Operation has `page`, `offset`, or `skip` query parameter | Increments page/offset param, stops on partial page |
| Link header | Response declares a `Link` header | Follows RFC 5988 `rel="next"` URL |
| None | No signals detected | Warns and executes once |

To override detection, add `x-aperture-pagination` to the operation in the OpenAPI spec:

```yaml
paths:
  /items:
    get:
      x-aperture-pagination:
        strategy: cursor
        cursor_field: next_cursor
        cursor_param: after
```

**Discovering pagination support per operation:**

```bash
aperture api myapi --describe-json | jq '.commands[][] | select(.pagination.supported) | {name, pagination}'
```

**Mid-stream error handling:** when `--json-errors` is active and an error occurs after partial output has been emitted, a structured JSON error object is written as the final NDJSON line on stdout. Consumers can detect failure by checking the last line for an `error_type` key.

**Flag interactions:** `--jq` and `--format` are ignored when `--auto-paginate` is active (a warning is emitted for `--jq`). Output is always NDJSON — apply jq externally via pipe: `aperture api myapi --auto-paginate users list | jq '.name'`.

**Batch interaction.** Ordinary batch reads fetch a single page. Combining
`--auto-paginate` with `--batch-file` fails before dispatch. For a cursor GET,
select the batch ID and top-level array field explicitly, for example
`aperture api --batch-file reads.json --batch-collect scan=entries demo`.
Repeat the flag for other IDs. This implies strict batch IDs.

Run `--show-examples` on a single operation or `--describe-json` on the API
to inspect it before preparing a batch. Discovery flags in batch operation
arguments cause the plan to fail before any request.

Before any request, Aperture checks each collection target for a fixed GET,
cursor metadata and a declared query parameter. Omit the body and initial cursor. Each HTTP 200 page must have the selected array and a cursor
field containing a nonblank string, unsigned integer or explicit terminal null.
Collection rejects missing fields, repeated pages, partial responses, redirects,
and Link headers. It disables cache and retries and honors the batch rate limit.
Each collection allows 100 pages, 10,000 items, 30 seconds and 8 MiB of response
bodies in total. A lower response byte limit also bounds the total.

Only a complete traversal provides a result such as `{"items":[1,2],"count":2}` to captures.
Use `depends_on` for operations that require the complete result. Independent
operations can still run. A dry run constructs the initial request only.
A completed traversal cannot guarantee a stable snapshot of a changing service.


## Batch Operations

Use compact JSON on stdin for one-off work. Use the same JSON or YAML in a file for reuse.
Check the command names and response schema for the target API first.

```bash
printf '%s' '{"operations":[{"id":"read","args":["items","list-items"],"capture":{"count":".items | length"}}],"outputs":["count"]}' |
  aperture --json-errors api --batch-strict --retry 0 --batch-file - --jq .outputs my-api
```

This example counts items in the returned page. For supported cursor APIs, add
`--batch-collect read=items` to count the complete collection. Pipe one document.
When the plan consumes stdin, request bodies must use inline values or fixed paths.

**Strict batch data**

- Give every operation a unique ID. Strict mode checks capture and summary filter syntax before dispatch. Missing fields or invalid data types can still fail after a write. Reconcile the unfiltered receipt before retrying.
- Use `outputs` with `--json-errors` to return selected capture names on success. Omit it to keep values out of the summary. Only select data safe to print. Use `--jq .outputs` for reads when the exit status is sufficient to detect failure.
- Use `"body":{"ids":"{{ids}}"}` to insert a typed capture or appended list into a later request. Use whole values, with literal keys. The legacy `args` form still interpolates text. The structured body conflicts with body flags and `body_file`.
- Portable array filters include `.items | length`, `.items | map(.id)` and `.items | map(select(.active)) | map(.price) | add`. Use boolean flags and numeric inputs. An empty sum returns null, which fails a capture. More advanced filters require the optional jq build.

**Batch file format (JSON):**

```json
{
  "metadata": {
    "name": "User data collection",
    "description": "Fetch multiple users"
  },
  "operations": [
    {
      "id": "user-1",
      "args": ["users", "get-user-by-id", "--id", "123"]
    },
    {
      "id": "user-2",
      "args": ["users", "get-user-by-id", "--id", "456"]
    },
    {
      "id": "user-3",
      "args": ["users", "get-user-by-id", "--id", "789"]
    }
  ]
}
```

**SDK file support**

Use `BatchProcessor::parse_batch_file` to read JSON or YAML batch documents.
It supports the same fields as the CLI without strict mode, including captures,
string dependencies, file bodies and per-operation headers. Extra annotations
are allowed. Structured `body`, `wait`, `foreach`, guarded dependencies and
`outputs` require the CLI with `--batch-strict`. Direct Serde decoding of public
structs ignores extra fields and does not check the document contract.
Both CLI and SDK execution reject a shared default `Idempotency-Key`.

**Field requirements:**
- `operations` is the only required field
- `metadata` is optional, used for documentation
- `id` within each operation is optional but recommended for tracking results
- `body_file` on an operation reads the request body from a file path instead of embedding JSON in `args`. Equivalent to passing `--body-file <path>` in `args`, but avoids quoting issues with large or dynamically-generated payloads. Pass `"-"` to read from stdin when the plan comes from a file. Mutually exclusive with `--body` or `--body-file` entries in `args`.

**Execution:**

```bash
# Execute with concurrency limit
aperture api my-api --batch-file operations.json --batch-concurrency 5

# With rate limiting (requests per second)
aperture api my-api --batch-file operations.json --batch-rate-limit 10

# With JSON error output for parsing results
aperture api my-api --batch-file operations.json --json-errors
```

For APIs supporting idempotency, use a distinct stable `Idempotency-Key` in each write’s `headers`. Batch invocations reject `--idempotency-key` and an `Idempotency-Key` in `metadata.defaults.headers`.

Use `--batch-strict --json-errors` with `--batch-file` for machine-checked completion.
Strict mode requires a nonempty batch with unique, nonblank IDs before any request.
It rejects unknown fields, unresolved capture references (including headers and
body file paths), missing dependencies and cycles before dispatch. Strict mode also checks fixed commands and argument structure.
Use captures as option values, for example `["--id", "{{id}}"]` or `["--id={{id}}"]`.
Both forms keep a leading hyphen in the value. Captured boolean values must parse
as `true` or `false`. Keep command and option names literal. Body files, captured
values, parameter constraints and response data are checked at execution time. Earlier writes are never rolled back.
It checks result IDs against the input in order. Failed or skipped operations still
exit nonzero. Read the summary even on failure. Use nonsensitive IDs.

If a summary filter fails after execution, stdout contains the full operation
receipt without captured `outputs`. The process reports a separate filter error
on stderr and exits nonzero. Check dispatch and status before retrying a write.

- `outcome` is `success`, `failed`, `capture_failed`, `guard_failed`, `incomplete` (collection or repeated read failed) or `skipped`.
- `dispatch` is `not_sent` (includes dry runs and cache hits), `unknown` (a send was attempted without receiving headers) or `responded`.
- `attempts` counts transport attempts. `http_status` is the latest attempt's status or null.

With `--batch-strict`, a dependency can require a response value before dispatch.

```yaml
operations:
  - id: inspect
    args: [items, inspect]
  - id: apply
    args: [items, apply]
    depends_on:
      - {id: inspect, path: /ready, equals: true}
```

All conditions must match. Use a JSON Pointer and a literal JSON scalar. Boolean
`true` differs from the string `"true"`, and a missing path differs from null.
Guard sources bypass the response cache. A mismatch preserves the source receipt,
marks the dependent operation `guard_failed` and `not_sent`, then stops the batch.
Dry runs check the file but cannot verify response values. Older parsers reject
the object form. A readiness check cannot prevent changes between requests.

### Read each captured identifier

Use a strict GET for each member of a captured array. The source name creates a dependency. Specify the exact parameter name from the schema and omit its flag from `args`.

```json
{"operations":[
  {"id":"list","args":["items","list"],"capture":{"ids":".items | map(.id)"}},
  {"id":"details","args":["items","get"],"foreach":{"from":"ids","param":"id"},"capture":{"names":".items | map(.name)"}}
],"outputs":["names"]}
```

The fixed GET runs serially with one string or numeric path or query parameter. Use simple identifiers of up to 1024 bytes. Empty identifiers, dot segments, control characters, slashes, percent signs, query and fragment delimiters are rejected. The limits are 50 inputs, 30 seconds and 8 MiB of response bodies in total. The configured response limit still applies. No caching, redirects, automatic retries, request bodies, waiting or pagination. Each GET counts toward rate limits.

The result contains `.items` and `.count` in input order with duplicates preserved. An empty array succeeds without a request. A failed or invalid response stops the group without publishing partial data. Explicitly depend on the group before a write. Guard against an empty result if writing requires at least one record.

### Wait for a GET response

A strict GET can wait for a JSON Pointer to match a literal scalar. For example, after a write captures `job`, a dependent read can use the following operation.

```json
{"id":"status","args":["jobs","get","--id","{{job}}"],"wait":{"path":"/done","equals":true,"attempts":10,"interval_ms":500,"timeout_ms":10000}}
```

All five fields are required. The first GET runs immediately. Specify 1–60 attempts, 50–60000 ms between attempts and a 1–60000 ms total deadline. Use a fixed GET without a body or page collection. Each request counts against the rate limit. Polls bypass caching, redirects and automatic retries. Only a mismatched value triggers another read. Missing paths, invalid responses, request failures or exhausted limits fail the operation. Only the matching response reaches captures. Earlier writes are never replayed. Keep the unfiltered receipt and reconcile any previous write before retrying.

A POST can return 201 and then fail capture. A missing response also leaves the
write uncertain. Reconcile by reading state before retrying. Strict mode does
not add retries, persist receipts or guarantee that a write committed.

Batch summaries omit operation `args` in JSON and text: literal, environment-expanded,
body and captured arguments may contain secrets. Failures report a safe category and
numeric HTTP status when available, rather than parser/server/capture error text.
IDs, counts, success flags and durations remain available. Progress output uses the
same bounded diagnostics; intentionally requested successful API output is unchanged.

**Batch result structure:**

```json
{
  "batch_execution_summary": {
    "total_operations": 3,
    "successful_operations": 2,
    "failed_operations": 1,
    "total_duration_seconds": 0.45,
    "operations": [
      {"operation_id": "user-1", "success": true, "duration_seconds": 0.12, "error": null},
      {"operation_id": "user-2", "success": true, "duration_seconds": 0.15, "error": null},
      {"operation_id": "user-3", "success": false, "duration_seconds": 0.18, "error": "Batch operation failed (HttpError, HTTP 404)"}
    ]
  }
}
```

### Dependent Batch Workflows

When operations depend on each other's results, Aperture supports **variable capture and interpolation** within batch files. This enables multi-step workflows like "Create User → capture ID → Get User by ID → Add to Group" in a single batch invocation.

Aperture detects dependencies automatically. In dependent batches, adjacent ready GETs may overlap. Writes run alone. Use `--batch-concurrency 1` for fully serial execution.

#### Batch File Format

Three optional fields on each operation enable dependent workflows:

| Field | Type | Description |
|-------|------|-------------|
| `capture` | `map<string, string>` | Extract scalar values from the response via JQ queries. Maps variable name → JQ query. |
| `capture_append` | `map<string, string>` | Append extracted values to a named list via JQ queries. Enables fan-out/aggregate patterns. |
| `depends_on` | `string[]` | Explicit dependency on other operations by `id`. |
| `body_file` | `string` | Read the request body from this file path. Supports `{{variable}}` interpolation. Mutually exclusive with `--body`/`--body-file` in `args`. |

Operations that use `capture`, `capture_append`, or `depends_on` **must** have an `id`.

**Linear chain example (YAML):**

```yaml
operations:
  - id: create-user
    args: [users, create-user, --body, '{"name": "Alice"}']
    capture:
      user_id: ".id"

  - id: get-user
    args: [users, get-user-by-id, --id, "{{user_id}}"]
    depends_on: [create-user]
```

1. `create-user` executes `POST /users`, receives `{"id": "abc-123", ...}`.
2. The JQ query `.id` extracts `"abc-123"` and stores it as `user_id`.
3. `get-user` waits for `create-user` to complete, then replaces `{{user_id}}` with `abc-123` in its args before executing `GET /users/abc-123`.

**Fan-out/aggregate example:**

```yaml
operations:
  - id: beat-1
    args: [events, add, --body, '{"type": "start"}']
    capture_append:
      event_ids: ".id"

  - id: beat-2
    args: [events, add, --body, '{"type": "end"}']
    capture_append:
      event_ids: ".id"

  - id: set-order
    depends_on: [beat-1, beat-2]
    args: [narrative, set, --body, '{"eventIds": {{event_ids}}}']
```

Both `beat-1` and `beat-2` append their extracted IDs to the `event_ids` list. `set-order` waits for both, then `{{event_ids}}` interpolates as a JSON array literal: `["id-1","id-2"]`.

#### Variable Interpolation

Captured values are interpolated into operation `args` using `{{variable}}` syntax:

- **Scalar variables** (from `capture`): `{{name}}` is replaced with the captured string value.
- **List variables** (from `capture_append`): `{{name}}` is replaced with a JSON array literal (e.g., `["a","b","c"]`).

If a scalar and a list share the same name, the scalar takes precedence.

#### Implicit Dependencies

Operations that reference `{{variable}}` in their args automatically depend on the operation that captures that variable, even without an explicit `depends_on`. This means the following two batch files are equivalent:

```yaml
# Explicit dependency
operations:
  - id: create
    args: [users, create-user, --body, '{"name": "Alice"}']
    capture:
      user_id: ".id"
  - id: get
    args: [users, get-user-by-id, --id, "{{user_id}}"]
    depends_on: [create]
```

```yaml
# Implicit dependency (inferred from {{user_id}})
operations:
  - id: create
    args: [users, create-user, --body, '{"name": "Alice"}']
    capture:
      user_id: ".id"
  - id: get
    args: [users, get-user-by-id, --id, "{{user_id}}"]
```

For `capture_append` variables with multiple providers, the consumer implicitly depends on **all** providers.

#### Execution Strategy

Aperture automatically selects the execution path based on the batch content:

| Condition | Execution Path | Behavior |
|-----------|---------------|----------|
| No operation uses `capture`, `capture_append`, or `depends_on` | **Concurrent** (original) | Parallel execution with concurrency/rate-limit controls |
| Any operation uses `capture`, `capture_append`, or `depends_on` | **Dependent** | Topological order with bounded groups of ready GETs |

The dependent path:
1. Validates the dependency graph (cycle detection, missing references, required IDs, duplicate IDs).
2. Topologically sorts operations (Kahn's algorithm). Operations without dependencies preserve their original relative order.
3. Groups consecutive ready GETs up to the concurrency limit. Rate-limited batches, dry runs and requests with dynamic command names stay serial.
4. Interpolates variables from completed groups. A write waits for all preceding reads in the sorted plan.
5. Applies captures in plan order even when responses arrive out of order.

#### Failure handling

A failed group stops the plan. Other reads in that group may complete. Later groups are skipped, including any pending writes. Earlier requests are never rolled back.

```
Starting dependent batch execution: 3 operations
Operation 'create' completed
Operation 'get-user' failed: Batch operation failed (HttpError, HTTP 404)
Dependent batch completed: 1/3 operations successful in 0.11s
```

#### Dependency Errors

All dependency-related errors produce structured output with `--json-errors`:

| Error | Cause | Example |
|-------|-------|---------|
| Cycle detected | Circular `depends_on` references | `a → b → a` |
| Missing dependency | `depends_on` references a non-existent `id` | `depends_on: [nonexistent]` |
| Missing ID | Operation uses `capture`/`depends_on` but has no `id` | `capture` without `id` |
| Undefined variable | `{{var}}` references a variable not captured by any operation | `{{typo}}` |
| Capture failed | JQ query returned null/empty or failed | `.missing_field` on `{"id": 1}` |

```bash
aperture api my-api --json-errors --batch-file cycle.yaml
```

```json
{
  "error_type": "Validation",
  "message": "Dependency cycle detected in batch operations: a → b",
  "context": "Remove circular dependencies between batch operations.",
  "details": {
    "cycle": ["a", "b"]
  }
}
```

#### Dry-Run Behavior

In `--dry-run` mode, the dependent execution path runs but receives dry-run output (request details) instead of real API responses. JQ capture queries will typically fail because the dry-run output does not match the expected response schema. The first operation is marked as a capture failure, and subsequent operations are skipped. This is expected behavior — dry-run validates request construction, not response processing.

## Automatic Retry with Exponential Backoff

Aperture supports automatic retries for transient failures, with exponential backoff and jitter. This is essential for reliable agent workflows interacting with rate-limited or occasionally unavailable APIs.

### CLI Flags

```bash
# Retry up to 3 times with default delays
aperture api my-api --retry 3 users list

# Custom initial delay (default: 500ms)
aperture api my-api --retry 3 --retry-delay 1s users list

# Custom maximum delay cap (default: 30s)
aperture api my-api --retry 3 --retry-max-delay 60s users list

# Force retry on non-idempotent requests (use with caution)
aperture api my-api --retry 3 --force-retry users create --name "Test"
```

### Persistent Configuration

Configure default retry behavior in `config.toml`:

```bash
# Enable retries globally (3 attempts)
aperture config set retry_defaults.max_attempts 3

# Set initial delay to 1 second
aperture config set retry_defaults.initial_delay_ms 1000

# Set maximum delay to 60 seconds
aperture config set retry_defaults.max_delay_ms 60000
```

CLI flags override configured defaults.

### Retry Behavior

**Retryable conditions:**
- HTTP 429 (Too Many Requests)
- HTTP 503 (Service Unavailable)
- HTTP 5xx (Server Errors)
- Network timeouts and connection errors

**Exponential backoff:**
- Delay doubles after each attempt: 500ms → 1s → 2s → 4s...
- Jitter added to prevent thundering herd
- Capped at `max_delay` (default 30s)

**Retry-After header:**
- If the server returns a `Retry-After` header, Aperture respects it
- The header value overrides calculated backoff for that attempt

### Safety for Non-Idempotent Requests

By default, Aperture only retries **idempotent** HTTP methods (GET, HEAD, OPTIONS, PUT, DELETE). For non-idempotent methods (POST, PATCH):

```bash
# Safe: Use idempotency key for POST requests
aperture api my-api --retry 3 --idempotency-key "order-123" orders create --item "widget"

# Override safety check (use only when you understand the risks)
aperture api my-api --retry 3 --force-retry orders create --item "widget"
```

### Retry Information in JSON Errors

With `--json-errors`, failed requests include retry details:

```json
{
  "error_type": "HttpError",
  "message": "HTTP 503: Service Unavailable",
  "retry_info": {
    "attempts": 3,
    "total_delay_ms": 3500,
    "final_status": 503,
    "retryable": true
  }
}
```

### Batch Operations with Retries

Retries apply per-operation in batch mode:

```bash
aperture api my-api --batch-file ops.json --retry 3 --json-errors
```

Each operation in the batch is retried independently. The batch summary includes retry statistics:

```json
{
  "batch_execution_summary": {
    "operations": [
      {
        "operation_id": "op-1",
        "success": true,
        "retry_info": {"attempts": 2, "total_delay_ms": 500}
      }
    ]
  }
}
```

## Idempotency Keys

For safe retries, pass an idempotency key to ensure duplicate requests are handled correctly by the API:

```bash
aperture api my-api --idempotency-key "txn-12345" payments create --amount 100
```

The key is sent as the `Idempotency-Key` header.

## Exit Codes

Aperture uses standard exit codes for automation:

| Code | Meaning |
|------|---------|
| `0` | Success—all operations completed |
| `1` | Failure—one or more operations failed |

For batch operations, exit code `1` indicates ANY operation failed:

```bash
aperture api my-api --batch-file ops.json --json-errors
if [ $? -eq 0 ]; then
    echo "All operations succeeded"
else
    echo "Some operations failed—check JSON output"
fi
```

## Response Filtering

Extract specific fields from responses using JQ syntax:

```bash
# Basic field access (always available)
aperture api my-api users get-user-by-id --id 123 --jq '.name'
aperture api my-api users list --jq '.users[0].email'

# Advanced filtering (requires --features jq)
aperture api my-api users list --jq '[.users[] | select(.active == true)]'
```

Filter the capability manifest:

```bash
# List operation names
aperture api my-api --describe-json --jq '.commands | to_entries | .[].value[].name'

# Find POST operations
aperture api my-api --describe-json --jq '[.commands[][] | select(.method == "POST")]'
```

## Integration Patterns

### Pattern 1: Discovery → Execute

```bash
# Agent discovers available operations
MANIFEST=$(aperture api my-api --describe-json)

# Agent selects operation based on task
OPERATION=$(echo "$MANIFEST" | jq -r '.commands.users[] | select(.name == "get-user-by-id")')

# Agent executes with parameters
aperture api my-api --json-errors users get-user-by-id --id 123
```

### Pattern 2: Batch with Error Recovery

```bash
# Execute batch
RESULT=$(aperture api my-api --batch-file ops.json --json-errors 2>&1)
EXIT_CODE=$?

if [ $EXIT_CODE -ne 0 ]; then
    # Extract failed operations for retry
    FAILED=$(echo "$RESULT" | jq '[.batch_execution_summary.operations[] | select(.success == false)]')
    # Handle failures...
fi
```

### Pattern 3: Cached Responses

For read-heavy workflows, enable response caching:

```bash
# Cache responses for 5 minutes
aperture api my-api --cache --cache-ttl 300 users list

# Subsequent calls within TTL return cached data
aperture api my-api --cache users list  # Fast, from cache
```

## Performance Considerations

Aperture is optimized for agent invocation patterns:

| Metric | Value | Impact |
|--------|-------|--------|
| Startup time | < 10ms | Low latency per invocation |
| Binary size | ~4.0MB | Fast container deployment |
| Memory (typical) | 3-5 MB | Low resource footprint |
| Spec loading | O(1) | Pre-parsed binary cache |

For high-frequency usage, the binary cache strategy ensures consistent latency regardless of spec complexity—the OpenAPI spec is parsed once during `config add`, not on every invocation.

### Security requirement groups and SDK compatibility

`security_requirements` is an array of alternatives. Each inner array contains
scheme names required together (AND); outer entries are alternatives (OR). For
example, `[["tokenA"], ["tokenB", "apiKey"]]` accepts tokenA or both tokenB and
apiKey. An empty inner array permits anonymous access. An empty outer array means
no authentication requirement. Operation-level security replaces global security,
including an explicitly empty array. OAuth scopes are not enforced.
`security_scopes` preserves each alternative's scheme-to-required-scope mapping.
OAuth2 discovery details preserve `flows` and identify external bearer execution
with `execution_mode: "externalBearerToken"` and `token_grants_verified: false`.
These are declared requirements, never evidence of actual token grants.

SDK consumers must update the field type from `string[]` to `string[][]`. Parsed
spec cache format 10 invalidates earlier representations without OAuth2 metadata; rebuild stale
caches from their original specs. Execution selects the first alternative whose
credentials are configured and available, and applies only that group's headers.
Malformed configuration or header values still fail rather than silently choosing
another alternative.

Numeric 0/1 compatibility conversion follows recognized OpenAPI boolean fields.
Examples, defaults, enum values, and extension payloads remain data, even when they
contain keys such as `required` or `deprecated`. OpenAPI 3.1 numeric exclusive bounds
remain numeric. Malformed YAML indentation is no longer repaired with text rewrites;
fix the source specification's structure instead.
