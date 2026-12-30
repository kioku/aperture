mod test_helpers;

use aperture_cli::batch::{BatchConfig, BatchFile, BatchMetadata, BatchOperation, BatchProcessor};
use aperture_cli::cache::models::{
    CachedCommand, CachedParameter, CachedSpec, PaginationInfo, ParameterSerialization,
};
use aperture_cli::cli::OutputFormat;
use aperture_cli::constants;
use std::collections::HashMap;
use std::io::Write;
use tempfile::NamedTempFile;

fn create_test_spec() -> CachedSpec {
    CachedSpec {
        cache_format_version: aperture_cli::cache::models::CACHE_FORMAT_VERSION,
        name: "test-api".to_string(),
        version: "1.0.0".to_string(),
        commands: vec![
            CachedCommand {
                name: "users".to_string(),
                description: Some("Get user by ID".to_string()),
                summary: None,
                operation_id: "getUserById".to_string(),
                method: constants::HTTP_METHOD_GET.to_string(),
                path: "/users/{id}".to_string(),
                parameters: vec![CachedParameter {
                    serialization: ParameterSerialization::default(),
                    name: "id".to_string(),
                    location: "path".to_string(),
                    required: true,
                    description: Some("User ID".to_string()),
                    schema: Some(r#"{"type": "string"}"#.to_string()),
                    schema_type: Some("string".to_string()),
                    format: None,
                    default_value: None,
                    enum_values: vec![],
                    example: None,
                }],
                request_body: None,
                responses: vec![],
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
            },
            CachedCommand {
                name: "users".to_string(),
                description: Some("Create a new user".to_string()),
                summary: None,
                operation_id: "createUser".to_string(),
                method: constants::HTTP_METHOD_POST.to_string(),
                path: "/users".to_string(),
                parameters: vec![],
                request_body: Some(aperture_cli::cache::models::CachedRequestBody {
                    description: Some("User data".to_string()),
                    required: true,
                    content_type: constants::CONTENT_TYPE_JSON.to_string(),
                    schema: r#"{"type": "object"}"#.to_string(),
                    example: Some(
                        r#"{"name": "John Doe", "email": "john@example.com"}"#.to_string(),
                    ),
                }),
                responses: vec![],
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
            },
        ],
        base_url: Some("https://api.example.com".to_string()),
        servers: vec!["https://api.example.com".to_string()],
        security_schemes: HashMap::new(),
        skipped_endpoints: vec![],
        server_variables: HashMap::new(),
    }
}

#[tokio::test]
async fn test_batch_file_parsing_json() {
    let batch_content = r#"{
        "operations": [
            {
                "id": "get-user-1",
                "args": ["users", "get-user-by-id", "--id", "123"]
            },
            {
                "id": "get-user-2",
                "args": ["users", "get-user-by-id", "--id", "456"]
            }
        ]
    }"#;

    let mut temp_file = NamedTempFile::new().unwrap();
    temp_file.write_all(batch_content.as_bytes()).unwrap();
    temp_file.flush().unwrap();

    let batch_file = BatchProcessor::parse_batch_file(temp_file.path())
        .await
        .unwrap();

    assert_eq!(batch_file.operations.len(), 2);
    assert_eq!(batch_file.operations[0].id, Some("get-user-1".to_string()));
    assert_eq!(
        batch_file.operations[0].args,
        vec!["users", "get-user-by-id", "--id", "123"]
    );
    assert_eq!(batch_file.operations[1].id, Some("get-user-2".to_string()));
    assert_eq!(
        batch_file.operations[1].args,
        vec!["users", "get-user-by-id", "--id", "456"]
    );
}

#[tokio::test]
async fn test_batch_file_parsing_yaml() {
    let batch_content = r#"
operations:
  - id: create-user-1
    args: [users, create-user, --body, '{"name": "Alice", "email": "alice@example.com"}']
  - id: create-user-2
    args: [users, create-user, --body, '{"name": "Bob", "email": "bob@example.com"}']
"#;

    let mut temp_file = NamedTempFile::new().unwrap();
    temp_file.write_all(batch_content.as_bytes()).unwrap();
    temp_file.flush().unwrap();

    let batch_file = BatchProcessor::parse_batch_file(temp_file.path())
        .await
        .unwrap();

    assert_eq!(batch_file.operations.len(), 2);
    assert_eq!(
        batch_file.operations[0].id,
        Some("create-user-1".to_string())
    );
    assert_eq!(batch_file.operations[0].args[0], "users");
    assert_eq!(batch_file.operations[0].args[1], "create-user");
    assert_eq!(
        batch_file.operations[1].id,
        Some("create-user-2".to_string())
    );
}

#[tokio::test]
async fn test_batch_file_parsing_invalid_format() {
    let batch_content = "invalid json content {";

    let mut temp_file = NamedTempFile::new().unwrap();
    temp_file.write_all(batch_content.as_bytes()).unwrap();
    temp_file.flush().unwrap();

    let result = BatchProcessor::parse_batch_file(temp_file.path()).await;
    assert!(result.is_err());
}

#[tokio::test]
async fn test_batch_file_parsing_empty_operations() {
    let batch_content = r#"{
        "operations": []
    }"#;

    let mut temp_file = NamedTempFile::new().unwrap();
    temp_file.write_all(batch_content.as_bytes()).unwrap();
    temp_file.flush().unwrap();

    let batch_file = BatchProcessor::parse_batch_file(temp_file.path())
        .await
        .unwrap();
    assert_eq!(batch_file.operations.len(), 0);
}

#[tokio::test]
async fn test_batch_config_default() {
    let config = BatchConfig::default();
    assert_eq!(config.max_concurrency, 5);
    assert_eq!(config.rate_limit, None);
    assert!(config.continue_on_error);
    assert!(config.show_progress);
}

#[tokio::test]
async fn test_batch_config_custom() {
    let config = BatchConfig {
        max_concurrency: 10,
        rate_limit: Some(100),
        continue_on_error: true,
        show_progress: true,
        suppress_output: false,
    };

    assert_eq!(config.max_concurrency, 10);
    assert_eq!(config.rate_limit, Some(100));
    assert!(config.continue_on_error);
    assert!(config.show_progress);
}

#[tokio::test]
async fn test_batch_processor_creation() {
    let config = BatchConfig {
        max_concurrency: 3,
        rate_limit: Some(50),
        continue_on_error: false,
        show_progress: false,
        suppress_output: false,
    };

    let _processor = BatchProcessor::new(config);
    // Verify the processor was created successfully
    // We can't directly access config fields as they are private
}

#[tokio::test]
async fn test_batch_operation_serialization() {
    let operation = BatchOperation {
        id: Some("test-op".to_string()),
        args: vec![
            "users".to_string(),
            "get-user-by-id".to_string(),
            "--id".to_string(),
            "123".to_string(),
        ],
        description: None,
        headers: std::collections::HashMap::new(),
        use_cache: None,
        ..Default::default()
    };

    let serialized = serde_json::to_string(&operation).unwrap();
    let deserialized: BatchOperation = serde_json::from_str(&serialized).unwrap();

    assert_eq!(deserialized.id, Some("test-op".to_string()));
    assert_eq!(
        deserialized.args,
        vec!["users", "get-user-by-id", "--id", "123"]
    );
}

#[tokio::test]
async fn test_batch_file_serialization() {
    let batch_file = BatchFile {
        metadata: None,
        operations: vec![
            BatchOperation {
                id: Some("op1".to_string()),
                args: vec![
                    "users".to_string(),
                    "get-user-by-id".to_string(),
                    "--id".to_string(),
                    "123".to_string(),
                ],
                description: None,
                headers: std::collections::HashMap::new(),
                use_cache: None,
                ..Default::default()
            },
            BatchOperation {
                id: Some("op2".to_string()),
                args: vec![
                    "users".to_string(),
                    "get-user-by-id".to_string(),
                    "--id".to_string(),
                    "456".to_string(),
                ],
                description: None,
                headers: std::collections::HashMap::new(),
                use_cache: None,
                ..Default::default()
            },
        ],
    };

    let serialized = serde_json::to_string_pretty(&batch_file).unwrap();
    let deserialized: BatchFile = serde_json::from_str(&serialized).unwrap();

    assert_eq!(deserialized.operations.len(), 2);
    assert_eq!(deserialized.operations[0].id, Some("op1".to_string()));
    assert_eq!(deserialized.operations[1].id, Some("op2".to_string()));
}

#[tokio::test]
async fn test_batch_dry_run_execution() {
    let spec = create_test_spec();
    let config = BatchConfig::default();
    let processor = BatchProcessor::new(config);

    let batch_file = BatchFile {
        metadata: None,
        operations: vec![BatchOperation {
            id: Some("test-op".to_string()),
            args: vec![
                "users".to_string(),
                "get-user-by-id".to_string(),
                "--id".to_string(),
                "123".to_string(),
            ],
            description: None,
            headers: std::collections::HashMap::new(),
            use_cache: None,
            ..Default::default()
        }],
    };

    // This test verifies dry-run mode works correctly
    let result = processor
        .execute_batch(
            &spec,
            batch_file,
            None,
            None,
            true, // dry_run
            &OutputFormat::Json,
            None,
        )
        .await;

    // Dry run should complete successfully
    assert!(result.is_ok());
    let batch_result = result.unwrap();
    assert_eq!(batch_result.results.len(), 1);
    assert_eq!(batch_result.success_count, 1);
    assert_eq!(batch_result.failure_count, 0);
}

#[tokio::test]
async fn test_batch_complex_operations() {
    let batch_content = r#"{
        "operations": [
            {
                "id": "create-user",
                "args": ["users", "create-user", "--body", "{\"name\": \"John\", \"email\": \"john@example.com\"}"]
            },
            {
                "id": "get-user",
                "args": ["users", "get-user-by-id", "--id", "123"]
            },
            {
                "id": "update-user",
                "args": ["users", "update-user", "123", "--body", "{\"name\": \"John Updated\"}"]
            }
        ]
    }"#;

    let mut temp_file = NamedTempFile::new().unwrap();
    temp_file.write_all(batch_content.as_bytes()).unwrap();
    temp_file.flush().unwrap();

    let batch_file = BatchProcessor::parse_batch_file(temp_file.path())
        .await
        .unwrap();

    assert_eq!(batch_file.operations.len(), 3);

    // Verify create operation
    assert_eq!(batch_file.operations[0].id, Some("create-user".to_string()));
    assert!(batch_file.operations[0]
        .args
        .contains(&"--body".to_string()));

    // Verify get operation
    assert_eq!(batch_file.operations[1].id, Some("get-user".to_string()));
    assert!(batch_file.operations[1]
        .args
        .contains(&"get-user-by-id".to_string()));

    // Verify update operation
    assert_eq!(batch_file.operations[2].id, Some("update-user".to_string()));
    assert!(batch_file.operations[2]
        .args
        .contains(&"update-user".to_string()));
}

#[tokio::test]
async fn test_batch_real_execution_with_mock_server() {
    // Start a mock server
    let mock_server = wiremock::MockServer::start().await;

    // Set up mock responses
    mock_server
        .register(
            wiremock::Mock::given(wiremock::matchers::method("GET"))
                .and(wiremock::matchers::path("/users/123"))
                .respond_with(
                    wiremock::ResponseTemplate::new(200)
                        .set_body_json(serde_json::json!({
                            "id": 123,
                            "name": "John Doe",
                            "email": "john@example.com"
                        }))
                        .insert_header("content-type", constants::CONTENT_TYPE_JSON),
                ),
        )
        .await;

    mock_server
        .register(
            wiremock::Mock::given(wiremock::matchers::method("GET"))
                .and(wiremock::matchers::path("/users/456"))
                .respond_with(
                    wiremock::ResponseTemplate::new(200)
                        .set_body_json(serde_json::json!({
                            "id": 456,
                            "name": "Jane Smith",
                            "email": "jane@example.com"
                        }))
                        .insert_header("content-type", constants::CONTENT_TYPE_JSON),
                ),
        )
        .await;

    // Create spec with mock server URL
    let mut spec = create_test_spec();
    spec.base_url = Some(mock_server.uri());
    spec.servers = vec![mock_server.uri()];

    let config = BatchConfig::default();
    let processor = BatchProcessor::new(config);

    let batch_file = BatchFile {
        metadata: Some(BatchMetadata {
            name: Some("Test Batch".to_string()),
            version: Some("1.0".to_string()),
            description: Some("Test batch execution".to_string()),
            defaults: None,
        }),
        operations: vec![
            BatchOperation {
                id: Some("get-user-123".to_string()),
                args: vec![
                    "users".to_string(),
                    "get-user-by-id".to_string(),
                    "--id".to_string(),
                    "123".to_string(),
                ],
                description: Some("Get user 123".to_string()),
                headers: std::collections::HashMap::new(),
                use_cache: Some(false),
                ..Default::default()
            },
            BatchOperation {
                id: Some("get-user-456".to_string()),
                args: vec![
                    "users".to_string(),
                    "get-user-by-id".to_string(),
                    "--id".to_string(),
                    "456".to_string(),
                ],
                description: Some("Get user 456".to_string()),
                headers: std::collections::HashMap::new(),
                use_cache: Some(false),
                ..Default::default()
            },
        ],
    };

    // Execute actual batch operations (not dry run)
    let result = processor
        .execute_batch(
            &spec,
            batch_file,
            None,
            Some(&mock_server.uri()),
            false, // real execution
            &OutputFormat::Json,
            None,
        )
        .await;

    assert!(result.is_ok(), "Batch execution should succeed");
    let batch_result = result.unwrap();
    assert_eq!(batch_result.results.len(), 2);
    assert_eq!(batch_result.success_count, 2);
    assert_eq!(batch_result.failure_count, 0);
    assert!(batch_result.total_duration.as_millis() > 0);

    // Verify that the mock server received the expected requests
    mock_server.verify().await;
}

#[tokio::test]
async fn test_batch_execution_with_error_handling() {
    // Start a mock server
    let mock_server = wiremock::MockServer::start().await;

    // Set up one successful and one failing response
    mock_server
        .register(
            wiremock::Mock::given(wiremock::matchers::method("GET"))
                .and(wiremock::matchers::path("/users/123"))
                .respond_with(
                    wiremock::ResponseTemplate::new(200)
                        .set_body_json(serde_json::json!({
                            "id": 123,
                            "name": "John Doe",
                            "email": "john@example.com"
                        }))
                        .insert_header("content-type", constants::CONTENT_TYPE_JSON),
                ),
        )
        .await;

    mock_server
        .register(
            wiremock::Mock::given(wiremock::matchers::method("GET"))
                .and(wiremock::matchers::path("/users/999"))
                .respond_with(wiremock::ResponseTemplate::new(404)),
        )
        .await;

    // Create spec with mock server URL
    let mut spec = create_test_spec();
    spec.base_url = Some(mock_server.uri());
    spec.servers = vec![mock_server.uri()];

    let config = BatchConfig {
        max_concurrency: 2,
        rate_limit: None,
        continue_on_error: true,
        show_progress: false,
        suppress_output: false,
    };
    let processor = BatchProcessor::new(config);

    let batch_file = BatchFile {
        metadata: None,
        operations: vec![
            BatchOperation {
                id: Some("get-user-123".to_string()),
                args: vec![
                    "users".to_string(),
                    "get-user-by-id".to_string(),
                    "--id".to_string(),
                    "123".to_string(),
                ],
                description: Some("Get user 123".to_string()),
                headers: std::collections::HashMap::new(),
                use_cache: Some(false),
                ..Default::default()
            },
            BatchOperation {
                id: Some("get-user-999".to_string()),
                args: vec![
                    "users".to_string(),
                    "get-user-by-id".to_string(),
                    "--id".to_string(),
                    "999".to_string(),
                ],
                description: Some("Get non-existent user".to_string()),
                headers: std::collections::HashMap::new(),
                use_cache: Some(false),
                ..Default::default()
            },
        ],
    };

    // Execute batch operations
    let result = processor
        .execute_batch(
            &spec,
            batch_file,
            None,
            Some(&mock_server.uri()),
            false, // real execution
            &OutputFormat::Json,
            None,
        )
        .await;

    assert!(
        result.is_ok(),
        "Batch execution should complete even with errors"
    );
    let batch_result = result.unwrap();
    assert_eq!(batch_result.results.len(), 2);
    assert_eq!(batch_result.success_count, 1); // One success
    assert_eq!(batch_result.failure_count, 1); // One failure

    // Verify that the mock server received the expected requests
    mock_server.verify().await;
}

#[tokio::test]
async fn test_batch_operation_body_file_field_is_parsed() {
    // `body_file` is a convenience field in BatchOperation.
    // Verify that the batch parser deserialises it and makes it available.
    let batch_content = r#"{
        "operations": [
            {
                "id": "create-event",
                "args": ["events", "add"],
                "body_file": "/tmp/payload.json"
            }
        ]
    }"#;

    let mut temp_file = NamedTempFile::new().unwrap();
    temp_file.write_all(batch_content.as_bytes()).unwrap();
    temp_file.flush().unwrap();

    let batch_file = BatchProcessor::parse_batch_file(temp_file.path())
        .await
        .unwrap();

    assert_eq!(batch_file.operations.len(), 1);
    assert_eq!(
        batch_file.operations[0].body_file.as_deref(),
        Some("/tmp/payload.json"),
        "body_file field should be deserialised from the batch file"
    );
}

#[tokio::test]
async fn test_batch_execution_with_body_file() {
    // Verifies that a BatchOperation using `body_file` reads the JSON from the
    // file and sends it as the HTTP request body, exercising the full path
    // through execute_single_operation (not just deserialization).
    let body_json = r#"{"name":"Alice","email":"alice@example.com"}"#;
    let mut tmp = NamedTempFile::new().unwrap();
    tmp.write_all(body_json.as_bytes()).unwrap();
    tmp.flush().unwrap();

    let mock_server = wiremock::MockServer::start().await;

    mock_server
        .register(
            wiremock::Mock::given(wiremock::matchers::method("POST"))
                .and(wiremock::matchers::path("/users"))
                .and(wiremock::matchers::body_json(serde_json::json!({
                    "name": "Alice",
                    "email": "alice@example.com"
                })))
                .respond_with(
                    wiremock::ResponseTemplate::new(201)
                        .set_body_json(serde_json::json!({"id": 1}))
                        .insert_header("content-type", constants::CONTENT_TYPE_JSON),
                )
                .expect(1),
        )
        .await;

    let mut spec = create_test_spec();
    spec.base_url = Some(mock_server.uri());
    spec.servers = vec![mock_server.uri()];

    let config = BatchConfig::default();
    let processor = BatchProcessor::new(config);

    let batch_file = BatchFile {
        metadata: None,
        operations: vec![BatchOperation {
            id: Some("create-alice".to_string()),
            args: vec!["users".to_string(), "create-user".to_string()],
            body_file: Some(tmp.path().to_str().unwrap().to_string()),
            ..Default::default()
        }],
    };

    let result = processor
        .execute_batch(
            &spec,
            batch_file,
            None,
            Some(&mock_server.uri()),
            false,
            &OutputFormat::Json,
            None,
        )
        .await
        .expect("batch execution with body_file should succeed");

    assert_eq!(result.success_count, 1);
    assert_eq!(result.failure_count, 0);

    // Verify the mock received exactly one request with the expected body.
    mock_server.verify().await;
}

#[tokio::test]
async fn test_body_file_field_conflicts_with_body_file_in_args() {
    // body_file field + --body-file in args would silently discard the args
    // entry because execute_single_operation appends --body-file last and
    // clap's Set action picks the last value. The guard must catch this early.
    let body_json = r#"{"name":"Alice"}"#;
    let mut tmp = NamedTempFile::new().unwrap();
    tmp.write_all(body_json.as_bytes()).unwrap();
    tmp.flush().unwrap();

    let spec = create_test_spec();
    let config = BatchConfig::default();
    let processor = BatchProcessor::new(config);

    let batch_file = BatchFile {
        metadata: None,
        operations: vec![BatchOperation {
            id: Some("create-alice".to_string()),
            // Both body_file field and --body-file in args: should be rejected.
            args: vec![
                "users".to_string(),
                "create-user".to_string(),
                "--body-file".to_string(),
                "/other.json".to_string(),
            ],
            body_file: Some(tmp.path().to_str().unwrap().to_string()),
            ..Default::default()
        }],
    };

    let result = processor
        .execute_batch(
            &spec,
            batch_file,
            None,
            None,
            false,
            &OutputFormat::Json,
            None,
        )
        .await
        .expect("batch should not hard-fail; conflict is reported per-operation");

    assert_eq!(result.failure_count, 1, "conflict should produce a failure");
    let err = result.results[0].error.as_deref().unwrap_or("");
    assert_eq!(err, "Batch operation failed (Validation)");
    assert!(!err.contains("/other.json"));
    assert!(!err.contains(tmp.path().to_str().unwrap()));
}

#[tokio::test]
async fn test_body_file_path_interpolated_in_dependent_batch() {
    // Exercises the dependent batch path where body_file contains a {{variable}}
    // placeholder. The variable is captured from the first operation's response
    // and interpolated into the file path before the second operation reads it.
    //
    // Op 1: GET /users/1  — captures `.role` as `user_role`
    // Op 2: POST /users   — body_file points to a pre-created file whose name
    //                       embeds {{user_role}}, exercising interpolate_string.

    let role = "admin";
    let tmp_dir = tempfile::tempdir().unwrap();

    // Pre-create the file that body_file will resolve to after interpolation.
    let resolved_path = tmp_dir.path().join(format!("body-{role}.json"));
    std::fs::write(&resolved_path, r#"{"name":"Eve","role":"admin"}"#).unwrap();

    // Template path contains the placeholder; the batch engine will substitute it.
    let body_file_template = format!("{}/body-{{{{user_role}}}}.json", tmp_dir.path().display());

    let mock_server = wiremock::MockServer::start().await;

    mock_server
        .register(
            wiremock::Mock::given(wiremock::matchers::method("GET"))
                .and(wiremock::matchers::path("/users/1"))
                .respond_with(
                    wiremock::ResponseTemplate::new(200)
                        .set_body_json(serde_json::json!({"id": 1, "role": role}))
                        .insert_header("content-type", constants::CONTENT_TYPE_JSON),
                )
                .expect(1),
        )
        .await;

    mock_server
        .register(
            wiremock::Mock::given(wiremock::matchers::method("POST"))
                .and(wiremock::matchers::path("/users"))
                .and(wiremock::matchers::body_json(serde_json::json!({
                    "name": "Eve",
                    "role": "admin"
                })))
                .respond_with(
                    wiremock::ResponseTemplate::new(201)
                        .set_body_json(serde_json::json!({"id": 2}))
                        .insert_header("content-type", constants::CONTENT_TYPE_JSON),
                )
                .expect(1),
        )
        .await;

    let mut spec = create_test_spec();
    spec.base_url = Some(mock_server.uri());
    spec.servers = vec![mock_server.uri()];

    let config = BatchConfig {
        show_progress: false,
        suppress_output: false,
        ..BatchConfig::default()
    };
    let processor = BatchProcessor::new(config);

    let batch_file = BatchFile {
        metadata: None,
        operations: vec![
            BatchOperation {
                id: Some("get-user".to_string()),
                args: vec![
                    "users".to_string(),
                    "get-user-by-id".to_string(),
                    "--id".to_string(),
                    "1".to_string(),
                ],
                capture: Some(std::collections::HashMap::from([(
                    "user_role".to_string(),
                    ".role".to_string(),
                )])),
                ..Default::default()
            },
            BatchOperation {
                id: Some("create-user".to_string()),
                args: vec!["users".to_string(), "create-user".to_string()],
                body_file: Some(body_file_template),
                depends_on: Some(vec!["get-user".to_string()]),
                ..Default::default()
            },
        ],
    };

    let result = processor
        .execute_batch(
            &spec,
            batch_file,
            None,
            Some(&mock_server.uri()),
            false,
            &OutputFormat::Json,
            None,
        )
        .await
        .expect("dependent batch with body_file interpolation should succeed");

    assert_eq!(result.success_count, 2, "both operations should succeed");
    assert_eq!(result.failure_count, 0);
    mock_server.verify().await;
}

#[tokio::test]
async fn zero_concurrency_is_rejected_by_sdk() {
    let processor = BatchProcessor::new(BatchConfig {
        max_concurrency: 0,
        ..Default::default()
    });
    let result = processor
        .execute_batch(
            &create_test_spec(),
            BatchFile {
                metadata: None,
                operations: vec![],
            },
            None,
            None,
            true,
            &OutputFormat::Json,
            None,
        )
        .await;
    assert!(result
        .unwrap_err()
        .to_string()
        .contains("greater than zero"));
}

#[test]
fn zero_concurrency_is_rejected_by_cli() {
    use clap::Parser;
    assert!(aperture_cli::cli::Cli::try_parse_from([
        "aperture",
        "api",
        "test-api",
        "--batch-concurrency",
        "0",
    ])
    .is_err());
}

#[tokio::test]
async fn configured_timeout_and_cli_override_reach_executor() {
    use aperture_cli::cli::{translate::cli_to_execution_context, Cli};
    use aperture_cli::config::models::GlobalConfig;
    use aperture_cli::invocation::OperationCall;
    use clap::Parser;
    use wiremock::{Mock, MockServer, ResponseTemplate};
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::method("GET"))
        .respond_with(ResponseTemplate::new(200).set_delay(std::time::Duration::from_millis(1_500)))
        .mount(&server)
        .await;
    let mut spec = create_test_spec();
    spec.base_url = Some(server.uri());
    let config = GlobalConfig {
        default_timeout_secs: 1,
        ..Default::default()
    };
    for (extra, succeeds) in [(vec![], false), (vec!["--timeout-secs", "3"], true)] {
        let cli =
            Cli::try_parse_from(["aperture", "api", "test-api"].into_iter().chain(extra)).unwrap();
        let context =
            cli_to_execution_context(cli.execution_flags().unwrap(), Some(config.clone())).unwrap();
        let call = OperationCall {
            pagination_url: None,
            operation_id: "getUserById".to_string(),
            path_params: HashMap::from([("id".to_string(), "123".to_string())]),
            query_params: HashMap::new(),
            header_params: HashMap::new(),
            body: None,
            custom_headers: vec![],
        };
        let result = aperture_cli::engine::executor::execute(&spec, call, context).await;
        assert_eq!(result.is_ok(), succeeds, "{result:?}");
    }
}

/// Run the compiled test binary under GNU time -v with `CLI_BATCH_BENCH_OPS`
/// set to 1, 25, 100, or 1000 to measure fixed-concurrency large-spec RSS.
#[tokio::test]
#[ignore = "manual fixed-concurrency RSS benchmark"]
async fn large_spec_fixed_concurrency_memory_benchmark() {
    let count = std::env::var("CLI_BATCH_BENCH_OPS")
        .unwrap_or_else(|_| "100".to_string())
        .parse::<usize>()
        .unwrap();
    let mut spec = create_test_spec();
    let template = spec.commands[0].clone();
    for index in spec.commands.len()..1_000 {
        let mut command = template.clone();
        command.operation_id = format!("unusedOperation{index}");
        spec.commands.push(command);
    }
    let operations = (0..count)
        .map(|_| BatchOperation {
            args: vec![
                "users".to_string(),
                "get-user-by-id".to_string(),
                "--id".to_string(),
                "123".to_string(),
            ],
            ..Default::default()
        })
        .collect();
    let processor = BatchProcessor::new(BatchConfig {
        max_concurrency: 1,
        show_progress: false,
        suppress_output: true,
        ..Default::default()
    });
    let result = processor
        .execute_batch(
            &spec,
            BatchFile {
                metadata: None,
                operations,
            },
            None,
            None,
            true,
            &OutputFormat::Json,
            None,
        )
        .await
        .unwrap();
    assert_eq!(result.success_count, count);
}

#[tokio::test]
async fn batch_selection_does_not_treat_global_values_as_commands() {
    let mut spec = create_test_spec();
    let mut decoy = spec.commands[0].clone();
    decoy.name = "json".to_string();
    decoy.tags = vec!["json".to_string()];
    decoy.operation_id = "users".to_string();
    spec.commands.insert(0, decoy);
    let processor = BatchProcessor::new(BatchConfig {
        show_progress: false,
        suppress_output: true,
        ..Default::default()
    });
    let result = processor
        .execute_batch(
            &spec,
            BatchFile {
                metadata: None,
                operations: vec![BatchOperation {
                    args: ["--format", "json", "users", "get-user-by-id", "--id", "123"]
                        .map(str::to_string)
                        .to_vec(),
                    ..Default::default()
                }],
            },
            None,
            None,
            true,
            &OutputFormat::Json,
            None,
        )
        .await
        .unwrap();
    assert_eq!(result.failure_count, 0, "{:?}", result.results);
}

#[tokio::test]
async fn extreme_concurrency_is_rejected_without_panicking() {
    let processor = BatchProcessor::new(BatchConfig {
        max_concurrency: usize::MAX,
        ..Default::default()
    });
    let result = processor
        .execute_batch(
            &create_test_spec(),
            BatchFile {
                metadata: None,
                operations: vec![],
            },
            None,
            None,
            true,
            &OutputFormat::Json,
            None,
        )
        .await;
    assert!(result.is_err());
}

#[tokio::test]
async fn failed_batch_returns_control_to_embedding_caller() {
    use aperture_cli::cli::{commands::api, Cli};
    use clap::Parser;

    let mut batch = NamedTempFile::new().unwrap();
    write!(
        batch,
        "{}",
        serde_json::json!({"operations":[{"args":["missing"]}]})
    )
    .unwrap();
    for json in [true, false] {
        let mut cli = Cli::try_parse_from(["aperture", "api", "--dry-run", "demo"]).unwrap();
        cli.json_errors = json;
        let error = api::execute_batch_operations(
            "demo",
            batch.path().to_str().unwrap(),
            &create_test_spec(),
            None,
            &cli,
            cli.execution_flags().unwrap(),
        )
        .await
        .unwrap_err();
        assert!(api::is_reported_failure(&error));
    }
}

#[tokio::test]
async fn sdk_parser_distinguishes_annotations_from_strict_execution_fields() {
    for document in [
        r#"{"operations":[{"args":[],"body":null}]}"#,
        "operations: [{args: [], wait: {}}]",
        "operations: [{args: [], foreach: {}}]",
        "operations: []\noutputs: [id]",
        "operations: [{args: [], depends_on: [{id: first, path: /ready, equals: true}]}]",
    ] {
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(document.as_bytes()).unwrap();
        let err = BatchProcessor::parse_batch_file(file.path())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("--batch-strict"), "{err}");
    }
    let mut file = NamedTempFile::new().unwrap();
    file.write_all(
        b"note: demo\noperations: [{args: [users, get, --id, 42], note: demo, depends_on: [first]}]",
    )
    .unwrap();
    let batch = BatchProcessor::parse_batch_file(file.path()).await.unwrap();
    assert_eq!(batch.operations[0].args[3], "42");
}

#[tokio::test]
async fn sdk_rejects_default_idempotency_keys_before_execution() {
    let document = r#"{"metadata":{"defaults":{"headers":{"IDEMPOTENCY-key":"example"}}},"operations":[{"args":["users","get-user-by-id","--id","1"]}]}"#;
    let mut file = NamedTempFile::new().unwrap();
    file.write_all(document.as_bytes()).unwrap();
    assert!(BatchProcessor::parse_batch_file(file.path()).await.is_err());
    let batch: BatchFile = serde_json::from_str(document).unwrap();
    let processor = BatchProcessor::new(BatchConfig::default());
    let error = processor
        .execute_batch(
            &create_test_spec(),
            batch,
            None,
            None,
            true,
            &OutputFormat::Json,
            None,
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("Idempotency-Key"));
}
