use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Output, Stdio};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn run(url: &str, operations: &Value, flags: &[&str]) -> Output {
    run_plan(
        url,
        &json!({"operations":operations}).to_string(),
        flags,
        false,
    )
}

fn run_plan(url: &str, plan: &str, flags: &[&str], stdin: bool) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let cli = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_aperture"));
        cmd.current_dir(dir.path())
            .env("APERTURE_CONFIG_DIR", dir.path().join("config"));
        cmd
    };
    let op = json!({"tags":["items"],"operationId":"create","parameters":[{"in":"query","name":"active","schema":{"type":"boolean"}}],"requestBody":{"content":{"application/json":{"schema":{"type":"object"}}}},"responses":{"201":{"description":"Created"}}});
    let spec = json!({"openapi":"3.0.3","info":{"title":"Demo","version":"1"},"servers":[{"url":url}],"paths":{"/items/{id}":{"get":{"tags":["items"],"operationId":"detail","parameters":[{"in":"path","name":"id","required":true,"schema":{"type":"string"}},{"in":"query","name":"active","schema":{"type":"boolean"}}],"responses":{"200":{"description":"OK"}}}},"/items":{"post":op,"get":{"tags":["items"],"operationId":"inspect","responses":{"200":{"description":"OK"}}}}}});
    std::fs::write(dir.path().join("api.json"), spec.to_string()).unwrap();
    assert!(cli()
        .args(["config", "api", "add", "demo", "api.json"])
        .output()
        .unwrap()
        .status
        .success());
    let mut command = cli();
    command
        .args([
            "--json-errors",
            "api",
            "--batch-file",
            if stdin { "-" } else { "batch.json" },
            "--retry",
            "0",
        ])
        .args(flags)
        .arg("demo");
    if !stdin {
        std::fs::write(dir.path().join("batch.json"), plan).unwrap();
        return command.output().unwrap();
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(plan.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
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
        &json!([{"id":"a","args":["items","create"]},{"id":"b","args":["items","create","--body","{"]}]),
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

#[test]
fn ready_reads_overlap_and_append_in_plan_order_before_a_write() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::time::{Duration, Instant};

    fn receive(socket: &TcpListener) -> (TcpStream, String) {
        let until = Instant::now() + Duration::from_secs(10);
        let mut stream = loop {
            if let Ok((stream, _)) = socket.accept() {
                break stream;
            }
            assert!(Instant::now() < until, "missing concurrent request");
            std::thread::sleep(Duration::from_millis(5));
        };
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let lines = BufReader::new(&mut stream)
            .lines()
            .map(Result::unwrap)
            .take_while(|line| !line.is_empty())
            .collect::<Vec<_>>();
        (stream, lines.join("\n").to_lowercase())
    }

    let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    socket.set_nonblocking(true).unwrap();
    let server = std::thread::spawn(move || {
        let respond = |mut stream: TcpStream, body: &str| {
            write!(stream, "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
        };
        // Neither response is released until both reads are in flight.
        let mut pair = [receive(&socket), receive(&socket)];
        assert!(pair.iter().all(|(_, request)| request.starts_with("get ")));
        pair.sort_by_key(|(_, request)| request.contains("x-item: first"));
        let [(second, _), (first, _)] = pair;
        respond(second, r#"{"id":"b"}"#);
        respond(first, r#"{"id":"a"}"#);
        let (write, request) = receive(&socket);
        assert!(request.starts_with("post "));
        assert!(request.contains(r#"x-items: ["a","b"]"#));
        respond(write, "{}");
    });
    let out = run(
        &url,
        &json!([
            {"id":"a","args":["items","inspect"],"headers":{"X-Item":"first"},"capture_append":{"ids":".id"}},
            {"id":"b","args":["items","inspect"],"headers":{"X-Item":"second"},"capture_append":{"ids":".id"}},
            {"id":"c","args":["items","create"],"headers":{"X-Items":"{{ids}}"}}
        ]),
        &["--batch-strict", "--batch-concurrency", "2"],
    );
    server.join().unwrap();
    assert!(out.status.success());
    assert_eq!(rows(&out)[2]["attempts"], 1);
}

#[tokio::test]
async fn read_failure_stops_before_an_unrelated_write() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::method("GET"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    let out = run(
        &server.uri(),
        &json!([
            {"id":"a","args":["items","inspect"],"capture":{"key":".id"}},
            {"id":"b","args":["items","inspect"]},
            {"id":"c","args":["items","create"]},
            {"id":"d","args":["items","inspect"]}
        ]),
        &["--batch-strict", "--batch-concurrency", "2"],
    );
    assert!(!out.status.success());
    let r = rows(&out);
    assert_eq!(r[2]["outcome"], "skipped");
    assert_eq!(r[3]["dispatch"], "not_sent");
    assert!(server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .all(|r| r.method.as_str() == "GET"));
}

#[tokio::test]
async fn parallel_sources_cannot_bypass_a_guard() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"ready":false})))
        .mount(&server)
        .await;
    let out = run(
        &server.uri(),
        &json!([
            {"id":"a","args":["items","inspect"]},
            {"id":"b","args":["items","inspect"]},
            {"id":"c","args":["items","create"],"depends_on":["a",{"id":"b","path":"/ready","equals":true}]}
        ]),
        &["--batch-strict"],
    );
    assert!(!out.status.success());
    assert_eq!(rows(&out)[2]["outcome"], "guard_failed");
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn summary_validation_still_rejects_duplicate_response_keys() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(r#"{"ready":false,"ready":true}"#, "application/json"),
        )
        .mount(&server)
        .await;
    let out = run(
        &server.uri(),
        &json!([
            {"id":"a","args":["items","inspect"]},
            {"id":"b","args":["items","create"],"depends_on":[{"id":"a","path":"/ready","equals":true}]}
        ]),
        &["--batch-strict"],
    );
    assert!(!out.status.success());
    assert_eq!(rows(&out)[1]["dispatch"], "not_sent");
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn invalid_filters_are_rejected_before_any_write() {
    let server = MockServer::start().await;
    for invalid in [".private_marker |", "unknown_function(.", ".a + "] {
        for field in ["capture", "capture_append"] {
            let operations = json!([
                {"id":"create","args":["items","create"]},
                {"id":"read","args":["items","inspect"],(field):{"x":invalid}}
            ]);
            let output = run(&server.uri(), &operations, &["--batch-strict"]);
            assert!(!output.status.success());
            assert!(!String::from_utf8_lossy(&output.stderr).contains("private_marker"));
        }
        let output = run(
            &server.uri(),
            &json!([{"id":"create","args":["items","create"]}]),
            &["--batch-strict", "--jq", invalid],
        );
        assert!(!output.status.success());
    }
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn stdin_accepts_both_formats_and_rejects_competing_consumers() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"items":[{"id":7}]})))
        .mount(&server)
        .await;
    for flags in [&[][..], &["--batch-strict"]] {
        for plan in [
            r#"{"operations":[{"id":"a","args":["items","inspect"],"capture":{"x":".items[0].id"}}]}"#,
            "operations:\n  - id: a\n    args: [items, inspect]",
        ] {
            let out = run_plan(&server.uri(), plan, flags, true);
            assert!(out.status.success(), "{out:?}");
        }
        for args in [
            json!({"body_file":"-","args":["items","create"]}),
            json!({"args":["items","create","--body-file","-"]}),
            json!({"args":["items","create","--body-file=-"]}),
        ] {
            let mut op = args;
            op["id"] = json!("second");
            let plan = json!({"operations":[{"id":"first","args":["items","create"]},op]});
            assert!(!run_plan(&server.uri(), &plan.to_string(), flags, true)
                .status
                .success());
        }
    }
    assert_eq!(server.received_requests().await.unwrap().len(), 4);
}

#[tokio::test]
async fn typed_values_round_trip_and_outputs_are_explicit() {
    let server = MockServer::start().await;
    let item = json!({"id":7,"name":"quoted \"name\"\n{{id}}","active":true,"nested":[{"n":1}]});
    Mock::given(wiremock::matchers::method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(item.clone()))
        .mount(&server)
        .await;
    Mock::given(wiremock::matchers::method("POST"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({"ok":true})))
        .mount(&server)
        .await;
    let mut plan = json!({"operations":[
        {"id":"a","args":["items","inspect"],"capture":{"item":".","id":".id","name":".name","flag":".active"},"capture_append":{"ids":".id"}},
        {"id":"b","args":["items","inspect"],"capture_append":{"ids":".id"}},
        {"id":"c","args":["items","create"],"body":{"list":"{{ids}}","item":"{{item}}","nested":["{{name}}","{{flag}}","{{id}}"]}}
    ],"outputs":["ids","flag"]});
    for with_outputs in [true, false] {
        if !with_outputs {
            plan.as_object_mut().unwrap().remove("outputs");
        }
        let out = run_plan(&server.uri(), &plan.to_string(), &["--batch-strict"], true);
        assert!(out.status.success(), "{out:?}");
        let summary = serde_json::from_slice::<Value>(&out.stdout).unwrap();
        assert_eq!(
            summary.get("outputs"),
            with_outputs.then_some(&json!({"ids":[7,7],"flag":true}))
        );
        assert!(!String::from_utf8_lossy(&out.stdout).contains("quoted"));
        let requests = server.received_requests().await.unwrap();
        assert_eq!(
            requests.last().unwrap().body_json::<Value>().unwrap(),
            json!({"list":[7,7],"item":item,"nested":[item["name"],true,7]})
        );
    }
}

#[tokio::test]
async fn invalid_projections_and_bodies_cannot_start_a_plan() {
    let server = MockServer::start().await;
    for invalid in [
        json!({"outputs":["missing"]}),
        json!({"outputs":["x","x"]}),
        json!({"outputs":"x"}),
        json!({"outputs":[]}),
        json!({"operations":[{"id":"a","args":["items","create"],"body":{"id":"{{x}}"}}]}),
        json!({"operations":[{"id":"a","args":["items","create","--body","{}"],"body":{}}]}),
        json!({"operations":[{"id":"a","args":["items","create"],"body_file":"body.json","body":{}}]}),
    ] {
        let mut plan =
            json!({"operations":[{"id":"a","args":["items","create"],"capture":{"x":".id"}}]});
        plan.as_object_mut()
            .unwrap()
            .extend(invalid.as_object().unwrap().clone());
        for flags in [&[][..], &["--batch-strict"]] {
            assert!(!run_plan(&server.uri(), &plan.to_string(), flags, true)
                .status
                .success());
        }
    }
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn compact_inline_plan_projects_a_filtered_sum() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "items":[{"n":2,"active":true},{"n":4,"active":false},{"n":3,"active":true}]
        })))
        .mount(&server)
        .await;
    let plan = json!({"operations":[{"id":"read","args":["items","inspect"],"capture":{
        "total":".items | map(select(.active)) | map(.n) | add",
        "count":".items | length",
        "first":".items[0].n"
    }}],"outputs":["total","count","first"]});
    let out = run_plan(
        &server.uri(),
        &plan.to_string(),
        &["--batch-strict", "--jq", ".outputs"],
        true,
    );
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        json!({"total":5,"count":3,"first":2})
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[cfg(not(feature = "jq"))]
#[tokio::test]
async fn unsupported_transforms_never_dispatch_in_strict_mode() {
    let server = MockServer::start().await;
    for expr in [
        ".items | map(.n + 1)",
        ".items | map(select(.active == true))",
        ".items | sort",
        ".items[bad]",
    ] {
        let operations = json!([{"id":"create","args":["items","create"],"capture":{"x":expr}}]);
        assert!(!run(&server.uri(), &operations, &["--batch-strict"])
            .status
            .success());
    }
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn reject_shared_key_but_send_operation_header() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::method("POST"))
        .and(wiremock::matchers::header(
            "idempotency-key",
            "example-write",
        ))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({})))
        .mount(&server)
        .await;
    let mut operations = json!([{"id":"write","args":["items","create"]}]);
    for extra in [vec![], vec!["--batch-strict"]] {
        let mut flags = vec!["--idempotency-key", "example-shared"];
        flags.extend(extra);
        let out = run(&server.uri(), &operations, &flags);
        assert!(!out.status.success());
        assert!(server.received_requests().await.unwrap().is_empty());
        let message = String::from_utf8_lossy(&out.stderr);
        assert!(message.contains("Idempotency-Key") && !message.contains("example-shared"));
    }
    operations[0]["headers"] = json!({"Idempotency-Key":"example-write"});
    assert!(run(&server.uri(), &operations, &["--batch-strict"])
        .status
        .success());
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn reject_idempotency_key_in_batch_defaults() {
    let server = MockServer::start().await;
    let plan = json!({
        "metadata":{"defaults":{"headers":{"iDeMpOtEnCy-KeY":"example-default"}}},
        "operations":[{"id":"a","args":["items","create"]},{"id":"b","args":["items","create"]}]
    });
    for flags in [&[][..], &["--batch-strict"][..]] {
        let out = run_plan(&server.uri(), &plan.to_string(), flags, false);
        assert!(!out.status.success());
        assert!(server.received_requests().await.unwrap().is_empty());
        let message = String::from_utf8_lossy(&out.stderr);
        assert!(message.contains("Idempotency-Key") && !message.contains("example-default"));
    }
}

#[tokio::test]
async fn boolean_capture_arguments_pass_preflight_and_keep_the_actual_value() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"active":false})))
        .mount(&server)
        .await;
    Mock::given(wiremock::matchers::method("POST"))
        .and(wiremock::matchers::query_param("active", "false"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({})))
        .mount(&server)
        .await;
    for args in [
        json!(["items", "create", "--active", "{{flag}}"]),
        json!(["items", "create", "--active={{flag}}"]),
    ] {
        let plan = json!([{"id":"inspect","args":["items","inspect"],"capture":{"flag":".active"}},{"id":"write","args":args}]);
        let out = run(&server.uri(), &plan, &["--batch-strict"]);
        assert!(out.status.success());
    }
    assert_eq!(server.received_requests().await.unwrap().len(), 4);
}

#[tokio::test]
async fn fixed_command_errors_precede_all_writes() {
    let server = MockServer::start().await;
    for args in [
        json!(["items", "private-command"]),
        json!(["items", "inspect", "--private-option", "example"]),
        json!(["items", "inspect", "--private-option", "{{value}}"]),
        json!(["items", "inspect", "--header"]),
    ] {
        let operations = json!([{"id":"write","args":["items","create"],"capture":{"value":".value"}},
                      {"id":"next","args":args,"depends_on":["write"]}]);
        let out = run(&server.uri(), &operations, &["--batch-strict"]);
        assert!(!out.status.success());
        assert!(server.received_requests().await.unwrap().is_empty());
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains("operations[1]") && !error.contains("private-"));
    }
}

fn wait_plan() -> Value {
    json!([
        {"id":"start","args":["items","create"],"capture":{"job":".id"}},
        {"id":"status","args":["items","inspect","--header","X-Job: {{job}}"],
            "wait":{"path":"/done","equals":true,"attempts":3,"interval_ms":50,"timeout_ms":2000},
            "capture":{"result":".value"},"use_cache":true},
        {"id":"finish","args":["items","create"],"depends_on":["status"]}
    ])
}

#[tokio::test]
async fn wait_rechecks_only_the_get_and_keeps_write_receipts() {
    use wiremock::matchers::{header, method};
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({"id":7})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(header("X-Job", "7"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"done":"true"})))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(header("X-Job", "7"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"done":true,"value":5})))
        .mount(&server)
        .await;
    let out = run(&server.uri(), &wait_plan(), &["--batch-strict"]);
    assert!(out.status.success());
    assert_eq!(rows(&out)[1]["attempts"], 2);
    let requests = server.received_requests().await.unwrap();
    assert_eq!(
        requests
            .iter()
            .map(|r| r.method.as_str())
            .collect::<Vec<_>>(),
        ["POST", "GET", "GET", "POST"]
    );
}

#[tokio::test]
async fn wait_exhaustion_and_deadline_block_followup() {
    use wiremock::matchers::method;
    for slow in [false, true] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({"id":7})))
            .mount(&server)
            .await;
        let mut reply = ResponseTemplate::new(200).set_body_json(json!({"done":false}));
        let mut operations = wait_plan();
        if slow {
            reply = reply.set_delay(std::time::Duration::from_secs(2));
            operations[1]["wait"]["timeout_ms"] = json!(300);
        }
        Mock::given(method("GET"))
            .respond_with(reply)
            .mount(&server)
            .await;
        let out = run(&server.uri(), &operations, &["--batch-strict"]);
        assert!(!out.status.success());
        let r = rows(&out);
        assert_eq!(r[0]["http_status"], 201);
        assert_eq!(r[1]["outcome"], "incomplete");
        assert_eq!(r[1]["attempts"], if slow { 1 } else { 3 });
        assert_eq!(r[2]["dispatch"], "not_sent");
        assert_eq!(
            server.received_requests().await.unwrap().len(),
            if slow { 2 } else { 4 }
        );
    }
}

#[tokio::test]
async fn wait_rejects_bad_limits_and_writes_before_dispatch() {
    let server = MockServer::start().await;
    for (field, v) in [
        ("attempts", json!(0)),
        ("attempts", json!(61)),
        ("interval_ms", json!(0)),
        ("timeout_ms", json!(60001)),
        ("path", json!("bad")),
        ("equals", json!([])),
        ("unknown", json!(0)),
    ] {
        let mut operations = wait_plan();
        operations[1]["wait"][field] = v;
        assert!(!run(&server.uri(), &operations, &["--batch-strict"])
            .status
            .success());
    }
    let mut operations = wait_plan();
    assert!(!run(&server.uri(), &operations, &[]).status.success());
    assert!(!run(
        &server.uri(),
        &operations,
        &["--batch-strict", "--batch-collect", "status=items"]
    )
    .status
    .success());
    operations[1]["args"] = json!(["items", "create"]);
    assert!(!run(&server.uri(), &operations, &["--batch-strict"])
        .status
        .success());
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn wait_never_retries_transport_errors_or_follows_redirects() {
    use wiremock::matchers::method;
    for status in [302, 503] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(status).insert_header("Location", "/other"))
            .mount(&server)
            .await;
        let mut read = wait_plan()[1].clone();
        read["args"] = json!(["items", "inspect"]);
        read["retry"] = json!(2);
        let out = run(&server.uri(), &json!([read]), &["--batch-strict"]);
        assert!(!out.status.success());
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
    }
}

fn each_plan() -> Value {
    json!({"operations":[
        {"id":"source","args":["items","inspect"],"capture":{"ids":".ids"}},
        {"id":"details","args":["items","detail"],"foreach":{"from":"ids","param":"id"},"capture":{"names":".items | map(.name)","count":".count"}},
        {"id":"write","args":["items","create"],"body":{"names":"{{names}}"}}
    ],"outputs":["count"]})
}

async fn each_server(ids: Value) -> MockServer {
    use wiremock::matchers::{method, path};
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/items"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"ids":ids})))
        .mount(&server)
        .await;
    for id in ["b", "a"] {
        Mock::given(method("GET"))
            .and(path(format!("/items/{id}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"name":id})))
            .mount(&server)
            .await;
    }
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({})))
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn foreach_preserves_order_duplicates_and_empty_inputs() {
    for ids in [json!(["b", "a", "b"]), json!([])] {
        let server = each_server(ids.clone()).await;
        let out = run_plan(
            &server.uri(),
            &each_plan().to_string(),
            &["--batch-strict"],
            true,
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let n = ids.as_array().unwrap().len();
        let data: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(data["outputs"]["count"], n);
        assert_eq!(rows(&out)[1]["attempts"], n);
        let requests = server.received_requests().await.unwrap();
        assert_eq!(requests.len(), n + 2);
        assert_eq!(
            requests.last().unwrap().body_json::<Value>().unwrap()["names"],
            ids
        );
    }
}

#[tokio::test]
async fn foreach_validates_all_values_before_first_detail_and_blocks_partial_results() {
    for ids in [
        json!(["a", null]),
        json!(["a", {}]),
        json!(["a", ".."]),
        json!(["a", "a/b"]),
        json!("[]"),
        json!(vec!["a"; 51]),
    ] {
        let server = each_server(ids).await;
        let out = run_plan(
            &server.uri(),
            &each_plan().to_string(),
            &["--batch-strict"],
            false,
        );
        assert!(!out.status.success());
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
    }
    let server = each_server(json!(["a", "missing", "b"])).await;
    let out = run_plan(
        &server.uri(),
        &each_plan().to_string(),
        &["--batch-strict"],
        false,
    );
    assert!(!out.status.success());
    assert_eq!(rows(&out)[1]["outcome"], "incomplete");
    assert_eq!(rows(&out)[2]["dispatch"], "not_sent");
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

#[tokio::test]
async fn foreach_rejects_bad_targets_before_dispatch() {
    let server = each_server(json!([1])).await;
    for (field, val) in [
        ("args", json!(["items", "create"])),
        ("args", json!(["items", "detail", "--id", "x"])),
        ("foreach", json!({"from":"ids","param":"header"})),
        ("foreach", json!({"from":"missing","param":"id"})),
        ("foreach", json!({"from":"ids","param":"id","limit":200})),
        (
            "wait",
            json!({"path":"/done","equals":true,"attempts":2,"timeout_ms":500,"interval_ms":50}),
        ),
    ] {
        let mut plan = each_plan();
        plan["operations"][1][field] = val;
        let out = run_plan(&server.uri(), &plan.to_string(), &["--batch-strict"], true);
        assert!(!out.status.success());
    }
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn foreach_stops_at_the_shared_response_limit() {
    let server = each_server(json!(["a", "a", "a"])).await;
    let out = run_plan(
        &server.uri(),
        &each_plan().to_string(),
        &["--batch-strict", "--max-response-bytes", "24"],
        true,
    );
    assert!(!out.status.success());
    assert_eq!(rows(&out)[1]["outcome"], "incomplete");
    assert_eq!(rows(&out)[2]["dispatch"], "not_sent");
    // The two compact detail responses consume exactly 24 bytes.
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

#[tokio::test]
async fn independent_summary_rejects_duplicate_decoded_keys_without_a_capture() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"[{"name":"first","\u006eame":"second"}]"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    for flags in [&[][..], &["--batch-strict"][..]] {
        let out = run(
            &server.uri(),
            &json!([{"id":"scan","args":["items","inspect"],"use_cache":true}]),
            flags,
        );
        assert!(!out.status.success());
        assert_eq!(rows(&out)[0]["success"], false);
    }
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn strict_captures_preserve_option_value_roles() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"label":"--active"})))
        .mount(&server)
        .await;
    Mock::given(wiremock::matchers::method("POST"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({})))
        .mount(&server)
        .await;
    let seed = json!({"id":"read","args":["items","inspect"],"capture":{"label":".label"}});
    for args in [
        json!(["items", "create", "--active", "{{label}}"]),
        json!(["items", "create", "--active={{label}}"]),
    ] {
        let out = run(
            &server.uri(),
            &json!([seed,{"id":"write","args":args}]),
            &["--batch-strict"],
        );
        assert!(!out.status.success());
        assert_eq!(rows(&out)[1]["dispatch"], "not_sent");
    }
    let out = run(
        &server.uri(),
        &json!([seed,{"id":"detail","args":["items","detail","--id","{{label}}"]}]),
        &["--batch-strict"],
    );
    assert!(out.status.success());
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 4);
    assert_eq!(requests[3].url.path(), "/items/--active");
}

#[tokio::test]
async fn foreach_accepts_a_separate_boolean_capture() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::path("/items"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"ids":["a"], "active":false})),
        )
        .mount(&server)
        .await;
    Mock::given(wiremock::matchers::path("/items/a"))
        .and(wiremock::matchers::query_param("active", "false"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .mount(&server)
        .await;
    let plan = json!([
        {"id":"source","args":["items","inspect"],"capture":{"ids":".ids","flag":".active"}},
        {"id":"details","args":["items","detail","--active","{{flag}}"],"foreach":{"from":"ids","param":"id"}}
    ]);
    assert!(run(&server.uri(), &plan, &["--batch-strict"])
        .status
        .success());
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn summary_projection_errors_preserve_only_the_receipt() {
    for status in [201, 409] {
        let server = MockServer::start().await;
        Mock::given(wiremock::matchers::method("POST"))
            .respond_with(
                ResponseTemplate::new(status).set_body_json(json!({"value":"example-output"})),
            )
            .mount(&server)
            .await;
        let plan = json!({"operations":[
            {"id":"write","args":["items","create"],"capture":{"value":".value"}}
        ],"outputs":["value"]});
        let out = run_plan(
            &server.uri(),
            &plan.to_string(),
            &[
                "--batch-strict",
                "--jq",
                ".batch_execution_summary.total_operations | map(.private_marker)",
            ],
            false,
        );
        assert!(!out.status.success());
        let row = &rows(&out)[0];
        assert_eq!(row["dispatch"], "responded");
        assert_eq!(row["http_status"], status);
        assert_eq!(row["attempts"], 1);
        assert_eq!(row["success"], status == 201);
        let receipt: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert!(receipt.get("outputs").is_none());
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains("summary filter"), "{error}");
        assert!(!error.contains("private_marker") && !error.contains("example-output"));
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
    }
}

#[tokio::test]
async fn discovery_flags_cannot_start_batch_requests() {
    let server = MockServer::start().await;
    for flags in [&[][..], &["--batch-strict"]] {
        for option in ["--show-examples", "--describe-json"] {
            let operations = json!([
                {"id":"first","args":["items","create"]},
                {"id":"second","args":["items","create",option]}
            ]);
            let output = run(&server.uri(), &operations, flags);
            assert!(!output.status.success());
            assert!(String::from_utf8_lossy(&output.stderr).contains(option));
        }
    }
    assert!(server.received_requests().await.unwrap().is_empty());
}
