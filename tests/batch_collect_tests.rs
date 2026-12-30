use serde_json::{json, Value};
use std::process::{Command, Output};
use wiremock::{
    matchers::{method, query_param},
    Mock, MockServer, ResponseTemplate,
};

const COLLECT: &[&str] = &["--batch-collect", "scan=entries"];

fn invoke(server: &MockServer, flags: &[&str], op: &str) -> Output {
    let batch = json!({"operations":[{"id":"scan","args":["items",op],"capture":{"n":".count"}},
 {"id":"follow","args":["items","save","--header","X-Count: {{n}}"],"depends_on":["scan"]}]});
    invoke_plan(server, flags, &batch)
}

fn invoke_plan(server: &MockServer, flags: &[&str], batch: &Value) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let cli = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_aperture"));
        cmd.current_dir(dir.path())
            .env("APERTURE_CONFIG_DIR", dir.path().join("config"));
        cmd
    };
    let spec = json!({"openapi":"3.0.3","info":{"title":"Demo","version":"1"},"servers":[{"url":server.uri()}],
 "paths":{"/plain":{"get":{"tags":["items"],"operationId":"plain","responses":{"200":{"description":"OK"}}}},
 "/items":{"get":{"tags":["items"],"operationId":"list",
 "requestBody":{"content":{"application/json":{"schema":{"type":"object"}}}},
 "parameters":[{"in":"query","name":"after","schema":{"type":"string"}}],
 "x-aperture-pagination":{"strategy":"cursor","cursor_field":"meta.next","cursor_param":"after"},
 "responses":{"200":{"description":"OK"}}},
 "post":{"tags":["items"],"operationId":"save","responses":{"200":{"description":"OK"}}}}}});
    std::fs::write(dir.path().join("api.json"), spec.to_string()).unwrap();
    assert!(cli()
        .args(["config", "api", "add", "demo", "api.json"])
        .output()
        .unwrap()
        .status
        .success());
    std::fs::write(dir.path().join("batch.json"), batch.to_string()).unwrap();
    cli()
        .args([
            "--json-errors",
            "api",
            "--retry",
            "0",
            "--batch-file",
            "batch.json",
        ])
        .args(flags)
        .arg("demo")
        .output()
        .unwrap()
}

fn summary(out: &Output) -> Value {
    serde_json::from_slice::<Value>(&out.stdout).unwrap()["batch_execution_summary"]["operations"]
        .clone()
}

#[tokio::test]
async fn only_complete_collection_reaches_capture() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(query_param("after", "second"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"entries":[2,3],"meta":{"next":null}})),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"entries":[1],"meta":{"next":"second"}})),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .mount(&server)
        .await;
    let result = invoke(&server, COLLECT, "list");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(summary(&result)[0]["attempts"], 2);
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[2].headers["x-count"], "3");
}

#[tokio::test]
async fn reject_implicit_paging_and_wrong_targets() {
    let server = MockServer::start().await;
    for (flags, op) in [
        (&["--auto-paginate"][..], "list"),
        (COLLECT, "save"),
        (&["--batch-collect", "missing=entries"], "list"),
        (&["--batch-collect", "scan="], "list"),
        (&["--batch-collect", "scan"], "list"),
        (
            &[
                "--batch-collect",
                "scan=entries",
                "--batch-collect",
                "scan=other",
            ],
            "list",
        ),
    ] {
        let result = invoke(&server, flags, op);
        assert!(!result.status.success());
    }
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn malformed_or_looping_pages_block_downstream_writes() {
    for (page, expected) in [
        (json!({"entries":[]}), 1),
        (json!({"entries":[],"meta":{"next":false}}), 1),
        (json!({"entries":[],"meta":{"next":""}}), 1),
        (json!({"entries":[1],"meta":{"next":"same"}}), 2),
        (json!({"entries":{},"meta":{"next":null}}), 1),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(page))
            .mount(&server)
            .await;
        let out = invoke(&server, COLLECT, "list");
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(summary(&out)[0]["outcome"], "incomplete");
        assert_eq!(summary(&out)[1]["outcome"], "skipped");
        assert_eq!(server.received_requests().await.unwrap().len(), expected);
    }
}

#[tokio::test]
async fn links_partial_content_and_aggregate_overflow_are_incomplete() {
    let body = json!({"entries":[1],"meta":{"next":"second"}});
    for response in [
        ResponseTemplate::new(200)
            .insert_header("link", "<https://example.invalid/page>; rel=next")
            .set_body_json(body.clone()),
        ResponseTemplate::new(206).set_body_json(body.clone()),
        ResponseTemplate::new(200).set_body_json(body.clone()),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(response)
            .mount(&server)
            .await;
        let out = invoke(
            &server,
            &[
                "--batch-collect",
                "scan=entries",
                "--max-response-bytes",
                "60",
            ],
            "list",
        );
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(summary(&out)[0]["outcome"], "incomplete");
        assert_eq!(summary(&out)[1]["outcome"], "skipped");
        assert!(server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method == "GET"));
    }
}

#[tokio::test]
async fn page_budget_allows_terminal_boundary_only() {
    for terminal in [false, true] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(move |request: &wiremock::Request| {
                let n = request
                    .url
                    .query_pairs()
                    .find(|(k, _)| k == "after")
                    .map_or(1, |(_, n)| n.parse::<u32>().unwrap());
                let next = if n == 100 && terminal {
                    Value::Null
                } else {
                    json!(n + 1)
                };
                ResponseTemplate::new(200).set_body_json(json!({"entries":[],"meta":{"next":next}}))
            })
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
            .mount(&server)
            .await;
        let out = invoke(&server, COLLECT, "list");
        assert_eq!(out.status.success(), terminal);
        let r = summary(&out);
        assert_eq!(r[0]["attempts"], 100);
        assert_eq!(r[1]["success"], terminal);
        assert_eq!(
            server.received_requests().await.unwrap().len(),
            100 + usize::from(terminal)
        );
    }
}

#[tokio::test]
async fn item_budget_and_redirects_block_followups() {
    let server = MockServer::start().await;
    for response in [
        ResponseTemplate::new(200)
            .set_body_json(json!({"entries":vec![1;10_001],"meta":{"next":null}})),
        ResponseTemplate::new(302).insert_header("location", "/replacement"),
    ] {
        server.reset().await;
        Mock::given(method("GET"))
            .respond_with(response)
            .mount(&server)
            .await;
        let out = invoke(&server, COLLECT, "list");
        assert_eq!(summary(&out)[0]["outcome"], "incomplete");
        assert_eq!(summary(&out)[1]["outcome"], "skipped");
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
    }
}

#[tokio::test]
async fn invalid_collection_stops_the_whole_plan_before_a_write() {
    let server = MockServer::start().await;
    for args in [
        json!(["items", "save"]),
        json!(["items", "plain"]),
        json!(["items", "list", "--after", "first"]),
        json!(["items", "list", "--after={{cursor}}"]),
        json!(["items", "list", "--body={}"]),
        json!(["items", "list", "--body-file", "unread.json"]),
    ] {
        let batch = json!({"operations":[
            {"id":"first","args":["items","save"],"capture":{"cursor":".cursor"}},
            {"id":"scan","depends_on":["first"],"args":args}
        ]});
        let out = invoke_plan(&server, COLLECT, &batch);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty(), "{out:?}");
        assert!(server.received_requests().await.unwrap().is_empty());
    }
}
