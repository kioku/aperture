use serde_json::json;
use std::process::Command;

#[test]
fn nullable_type_pair_reaches_discovery_or_reports_missing_feature() {
    let dir = tempfile::tempdir().unwrap();
    let cli = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_aperture"));
        cmd.current_dir(dir.path())
            .env("APERTURE_CONFIG_DIR", dir.path().join("config"));
        cmd
    };
    let schema = json!({"type":"object","required":["label"],"properties":{
      "label":{"type":["string","null"],"minLength":2},
      "count":{"type":["null","integer"],"minimum":1}
    }});
    let doc = json!({"openapi":"3.1.0","info":{"title":"Demo","version":"1"},
    "paths":{"/items":{"get":{"operationId":"list","tags":["items"],"responses":{"200":{"description":"OK","content":{"application/json":{"schema":schema}}}}}}}});
    std::fs::write(dir.path().join("api.json"), doc.to_string()).unwrap();
    let added = cli()
        .args(["config", "api", "add", "demo", "api.json", "--strict"])
        .output()
        .unwrap();
    #[cfg(not(feature = "openapi31"))]
    {
        assert!(!added.status.success());
        assert!(String::from_utf8_lossy(&added.stderr).contains("openapi31"));
    }
    #[cfg(feature = "openapi31")]
    {
        assert!(
            added.status.success(),
            "{}",
            String::from_utf8_lossy(&added.stderr)
        );
        let manifest = cli()
            .args(["api", "demo", "--describe-json"])
            .output()
            .unwrap();
        assert!(manifest.status.success());
        let data: serde_json::Value = serde_json::from_slice(&manifest.stdout).unwrap();
        let body = &data["commands"]["items"][0]["response_schema"]["schema"];
        assert_eq!(body["required"], json!(["label"]));
        assert_eq!(
            body["properties"]["label"],
            json!({"type":"string","nullable":true,"minLength":2})
        );
        assert_eq!(body["properties"]["count"]["nullable"], true);
        assert_eq!(body["properties"]["count"]["minimum"], 1);
    }
}

#[cfg(feature = "openapi31")]
#[test]
fn nullable_component_retains_refs_and_payloads() {
    use aperture_cli::spec::parser::parse_openapi;
    let payload = json!({"type":["null","string"]});
    let schema = json!({"type":"object","properties":{"label":{"type":["string","null"],"minLength":1,"example":"example"}},"example":payload,
        "x-sample":payload});
    let media = json!({"application/json":{"schema":{"$ref":"#/components/schemas/Entry"},"example":payload}});
    let doc = json!({"openapi":"3.1.0","info":{"title":"Demo","version":"1"},
        "components":{"schemas":{"Entry":schema},"securitySchemes":{"auth":{"type":"http","scheme":"bearer"}}},
        "security":[{"auth":[]}],
        "paths":{"/items":{"post":{"operationId":"create","security":[],"requestBody":{"required":true,"content":media},
            "responses":{"200":{"description":"OK","content":media}}}}}});
    for source in [doc.to_string(), serde_yaml::to_string(&doc).unwrap()] {
        let parsed = parse_openapi(&source).unwrap();
        let data = serde_json::to_value(&parsed).unwrap();
        let entry = &data["components"]["schemas"]["Entry"];
        assert_eq!(entry["properties"]["label"]["nullable"], true);
        assert!(entry.get("required").is_none());
        assert_eq!(entry["example"], payload);
        assert_eq!(entry["x-sample"], payload);
        assert_eq!(data["security"], doc["security"]);
        assert_eq!(
            parsed.paths.paths["/items"]
                .as_item()
                .unwrap()
                .post
                .as_ref()
                .unwrap()
                .security,
            Some(vec![])
        );
        let op = &data["paths"]["/items"]["post"];
        assert_eq!(op["requestBody"]["content"], media);
        assert_eq!(op["responses"]["200"]["content"], media);
    }
}

#[cfg(feature = "openapi31")]
#[test]
fn unsupported_unions_are_not_narrowed() {
    for types in [
        json!(["string", "integer"]),
        json!(["null", "integer", "string"]),
        json!(["null", "null"]),
    ] {
        let doc = json!({"openapi":"3.1.0","info":{"title":"Demo","version":"1"},"paths":{},"components":{"schemas":{"Invalid":{"type":types}}}});
        let error = aperture_cli::spec::parser::parse_openapi(&doc.to_string()).unwrap_err();
        assert!(error.to_string().contains("nullable type pairs"));
    }
}

#[cfg(feature = "openapi31")]
#[test]
fn nullable_constraint_must_not_be_dropped() {
    let doc = json!({"openapi":"3.1.0","info":{"title":"Demo","version":"1"},"paths":{},"components":{"schemas":{"Label":{"type":["string","null"],"const":"fixed"}}}});
    assert!(aperture_cli::spec::parse_openapi(&doc.to_string()).is_err());
}
