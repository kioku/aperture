use std::process::Command;

#[test]
fn invalid_arguments_suggest_only_known_operation_help() {
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_aperture"))
            .current_dir(dir.path())
            .env("APERTURE_CONFIG_DIR", dir.path().join("config"))
            .env_remove("APERTURE_LOG_FILE")
            .args(args)
            .output()
            .unwrap()
    };
    std::fs::write(
        dir.path().join("spec.json"),
        r#"{"openapi":"3.0.3","info":{"title":"Demo","version":"1"},
        "servers":[{"url":"https://example.invalid"}],
        "paths":{"/items/{id}":{"get":{"tags":["items"],"operationId":"read",
        "parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"string"}}],
        "responses":{"200":{"description":"ok"}}}}}}"#,
    )
    .unwrap();
    assert!(run(&["config", "api", "add", "demo", "spec.json"])
        .status
        .success());
    let help = "aperture api demo items read --help";
    for operation in ["read", "unknown-private"] {
        let out = run(&[
            "--json-errors",
            "api",
            "--dry-run",
            "demo",
            "items",
            operation,
            "--private-flag",
            "private-value",
        ]);
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        let error: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
        assert!(!error.to_string().contains("private"));
        assert_eq!(
            error["context"].as_str().unwrap().contains(help),
            operation == "read"
        );
    }
    let missing = run(&["api", "--dry-run", "demo", "items", "read"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).contains(help));
    let out = run(&["api", "demo", "items", "read", "--help"]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("--id"));
}
