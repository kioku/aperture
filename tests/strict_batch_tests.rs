use serde_json::{json, Value};
use std::process::{Command, Output};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn run(url: &str, operations: &Value, flags: &[&str]) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let cli = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_aperture"));
        cmd.current_dir(dir.path())
            .env("APERTURE_CONFIG_DIR", dir.path().join("config"));
        cmd
    };
    let op = json!({"tags":["items"],"operationId":"create","responses":{"201":{"description":"Created"}}});
    let spec = json!({"openapi":"3.0.3","info":{"title":"Demo","version":"1"},"servers":[{"url":url}],"paths":{"/items":{"post":op}}});
    std::fs::write(dir.path().join("api.json"), spec.to_string()).unwrap();
    assert!(cli()
        .args(["config", "api", "add", "demo", "api.json"])
        .output()
        .unwrap()
        .status
        .success());
    std::fs::write(
        dir.path().join("batch.json"),
        json!({"operations":operations}).to_string(),
    )
    .unwrap();
    cli()
        .args([
            "--json-errors",
            "api",
            "--batch-file",
            "batch.json",
            "--retry",
            "0",
        ])
        .args(flags)
        .arg("demo")
        .output()
        .unwrap()
}

fn rows(out: &Output) -> Value {
    serde_json::from_slice::<Value>(&out.stdout).unwrap()["batch_execution_summary"]["operations"]
        .clone()
}

#[tokio::test]
async fn strict_preflight_rejects_bad_ids_before_writes() {
    let server = MockServer::start().await;
    let op = json!({"id":"a","args":["items","create"]});
    for invalid in [
        json!({"args":["items","create"]}),
        json!({"id":"  ","args":["items","create"]}),
        op.clone(),
    ] {
        let out = run(&server.uri(), &json!([op, invalid]), &["--batch-strict"]);
        assert!(!out.status.success());
    }
    assert!(server.received_requests().await.unwrap().is_empty());
    let out = run(
        &server.uri(),
        &json!([op, op]),
        &["--batch-strict", "--dry-run"],
    );
    assert!(!out.status.success());
    let legacy = run(&server.uri(), &json!([op, op]), &["--dry-run"]);
    assert!(legacy.status.success());
    assert!(rows(&legacy)[0].get("dispatch").is_none());
}

#[tokio::test]
async fn capture_failure_preserves_http_status_and_skips_dependent() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::method("POST"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({"value":"private-response"})))
        .mount(&server)
        .await;
    let out = run(
        &server.uri(),
        &json!([
 {"id":"a","args":["items","create"],"capture":{"v":".missing"}},
 {"id":"b","args":["items","create"],"depends_on":["a"]}]),
        &["--batch-strict"],
    );
    assert_eq!(out.status.code(), Some(1));
    let r = rows(&out);
    assert_eq!(r[0]["dispatch"], "responded");
    assert_eq!(r[0]["http_status"], 201);
    assert_eq!(r[0]["outcome"], "capture_failed");
    assert_eq!(r[1]["outcome"], "skipped");
    assert_eq!(r[1]["dispatch"], "not_sent");
    assert!(!r.to_string().contains("private-response"));
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[test]
fn disconnected_write_is_uncertain() {
    let socket = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    let reader = std::thread::spawn(move || {
        use std::io::Read;
        let (mut client, _) = socket.accept().unwrap();
        let mut buf = [0; 4];
        client.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"POST");
    });
    let out = run(
        &url,
        &json!([{"id":"a","args":["items","create"]}]),
        &["--batch-strict"],
    );
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(rows(&out)[0]["dispatch"], "unknown");
    reader.join().unwrap();
}

#[tokio::test]
async fn independent_results_keep_their_own_transport_state() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::method("POST"))
        .respond_with(ResponseTemplate::new(409))
        .mount(&server)
        .await;
    let out = run(
        &server.uri(),
        &json!([{"id":"a","args":["items","create"]},{"id":"b","args":["unknown"]}]),
        &["--batch-strict"],
    );
    let r = rows(&out);
    assert_eq!(r[0]["http_status"], 409);
    assert_eq!(r[0]["attempts"], 1);
    assert_eq!(r[1]["dispatch"], "not_sent");
    assert_eq!(r[1]["outcome"], "failed");
    assert_eq!(r[1]["attempts"], 0);
}

#[tokio::test]
async fn strict_preflight_checks_the_entire_plan_before_dispatch() {
    let server = MockServer::start().await;
    for invalid in [
        json!({"when":"sensitive"}),
        json!({"headers":{"X-Test":"{{sensitive}}"}}),
        json!({"body_file":"{{sensitive}}"}),
        json!({"args":["items","create","--body","{{sensitive}}"]}),
        json!({"capture":{"sensitive":".id"},"body_file":"{{sensitive}}"}),
        json!({"depends_on":["sensitive"]}),
        json!({"depends_on":["b"]}),
    ] {
        let mut second = json!({"id":"b","args":["items","create"]});
        second
            .as_object_mut()
            .unwrap()
            .extend(invalid.as_object().unwrap().clone());
        let plan = json!([{"id":"a","args":["items","create"]}, second]);
        for flags in [&["--batch-strict"][..], &["--batch-strict", "--dry-run"]] {
            let out = run(&server.uri(), &plan, flags);
            assert!(!out.status.success());
            let diagnostic = String::from_utf8([out.stdout, out.stderr].concat()).unwrap();
            assert!(diagnostic.contains("Validation"), "{diagnostic}");
            assert!(!diagnostic.contains("sensitive"));
        }
    }
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn guarded_write_requires_every_typed_match() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::method("POST"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "flags":[true], "a/b":false, "number":1, "key":"sensitive", "empty":null
        })))
        .mount(&server)
        .await;
    for (path, expected, ok) in [
        ("/flags/0", json!(true), true),
        ("/a~1b", json!(false), true),
        ("/a~1b", json!(true), false),
        ("/flags/0", json!("true"), false),
        ("/number", json!(1), true),
        ("/empty", Value::Null, true),
        ("/absent", Value::Null, false),
        ("/key", json!("sensitive"), true),
    ] {
        let start = server.received_requests().await.unwrap().len();
        let out = run(
            &server.uri(),
            &json!([
                {"id":"source","args":["items","create"]},
                {"id":"target","args":["items","create"],"depends_on":[
                    {"id":"source","path":"/flags/0","equals":true},
                    {"id":"source","path":path,"equals":expected}]},
                {"id":"end","args":["items","create"],"depends_on":["target"]}
            ]),
            &["--batch-strict"],
        );
        let r = rows(&out);
        assert_eq!(out.status.success(), ok);
        assert_eq!(r[0]["outcome"], "success");
        assert_eq!(r[0]["http_status"], 201);
        assert!(!r.to_string().contains("sensitive"));
        assert_eq!(
            server.received_requests().await.unwrap().len() - start,
            if ok { 3 } else { 1 }
        );
        if !ok {
            assert_eq!(r[1]["outcome"], "guard_failed");
            assert_eq!(r[1]["dispatch"], "not_sent");
            assert_eq!(r[1]["attempts"], 0);
            assert_eq!(r[2]["outcome"], "skipped");
        }
    }
}

#[tokio::test]
async fn malformed_guards_never_dispatch() {
    let server = MockServer::start().await;
    for guard in [
        json!({"id":"source","path":"/flag"}),
        json!({"id":"source","path":"/a~b","equals":true}),
        json!({"id":"source","path":"flag","equals":true}),
        json!({"id":"source","path":"/flag","equals":true,"extra":false}),
        json!({"id":"source","path":"/flag","equals":[]}),
    ] {
        let out = run(
            &server.uri(),
            &json!([
              {"id":"source","args":["items","create"]},
              {"id":"target","args":["items","create"],"depends_on":[guard]}
            ]),
            &["--batch-strict"],
        );
        assert!(!out.status.success());
    }
    assert!(server.received_requests().await.unwrap().is_empty());
}
