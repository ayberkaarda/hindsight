use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use tower::ServiceExt;

use hs_session::{Session, Sources};
use tokio::sync::watch;

use crate::api::Running;
use crate::worker::Worker;
use crate::{ErrorCode, Server, Shared, Token, open, router};

const HOST: &str = "127.0.0.1:4000";

fn shared() -> Arc<Shared> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, 4000));
    let file = open(None, Sources::default());
    Arc::new(Shared {
        token: Token::random().unwrap(),
        address,
        file,
        running: Running::default(),
        stopping: watch::Sender::new(false),
    })
}

async fn ask(shared: &Arc<Shared>, path: &str, headers: &[(&str, &str)]) -> (StatusCode, String) {
    let mut request = Request::get(path);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = router(Arc::clone(shared)).oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
    assert!(response.headers().contains_key(header::CONTENT_SECURITY_POLICY));
    let status = response.status();
    let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn the_page_needs_no_token() {
    let (status, body) = ask(&shared(), "/", &[("host", HOST)]).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<div id=\"root\">"));
}

#[tokio::test]
async fn a_foreign_host_name_is_refused() {
    for headers in [&[("host", "evil.example:4000")][..], &[("host", "127.0.0.1:4001")], &[]] {
        let (status, body) = ask(&shared(), "/", headers).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("foreign_host"));
    }
}

#[tokio::test]
async fn a_foreign_origin_is_refused_even_with_the_token() {
    let shared = shared();
    let bearer = format!("Bearer {}", shared.token.as_str());
    for origin in ["https://evil.example", "null", "https://127.0.0.1:4000", "http://127.0.0.1:4001"] {
        let headers = [("host", HOST), ("origin", origin), ("authorization", bearer.as_str())];
        let (status, body) = ask(&shared, "/api/recording", &headers).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{origin}");
        assert!(body.contains("foreign_origin"));
    }
}

#[tokio::test]
async fn the_api_needs_the_token() {
    let shared = shared();
    let short = format!("Bearer {}", &shared.token.as_str()[1..]);
    let zeros = format!("Bearer {}", "0".repeat(32));
    for guess in [None, Some("Bearer "), Some(short.as_str()), Some(zeros.as_str())] {
        let mut headers = vec![("host", HOST)];
        headers.extend(guess.map(|value| ("authorization", value)));
        for path in ["/api/recording", "/api/nothing"] {
            let (status, body) = ask(&shared, path, &headers).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{path} {guess:?}");
            assert!(body.contains("bad_token"));
        }
    }
}

#[tokio::test]
async fn without_a_recording_the_api_says_so() {
    let shared = shared();
    let bearer = format!("Bearer {}", shared.token.as_str());
    let headers =
        [("host", "localhost:4000"), ("origin", "http://localhost:4000"), ("authorization", bearer.as_str())];
    let (status, body) = ask(&shared, "/api/recording", &headers).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body, r#"{"code":"no_recording","messageKey":"error.noRecording","details":{}}"#);
}

#[test]
fn the_token_stays_out_of_debug_output() {
    let token = Token::random().unwrap();
    assert_eq!(token.as_str().len(), 32);
    assert!(!format!("{token:?}").contains(token.as_str()));
}

/// A server with the recording of a small program without debug information.
/// It counts for a while and then divides by zero.
async fn with_recording(rounds: u32) -> (tempfile::TempDir, Arc<Shared>) {
    struct Nothing;
    impl hs_record::Host for Nothing {
        fn call(&mut self, _: u32, _: &[u64], _: &mut hs_record::Guest<'_>) -> hs_record::Reply {
            unreachable!("the program imports nothing")
        }
    }
    let text = format!(
        r#"(module
            (func (export "_start") (local i32)
                (loop
                    (i32.store (i32.const 64) (local.get 0))
                    (local.set 0 (i32.add (local.get 0) (i32.const 1)))
                    (br_if 0 (i32.lt_u (local.get 0) (i32.const {rounds}))))
                (drop (i32.div_u (local.get 0) (i32.const 0))))
            (memory (export "memory") 1))"#
    );
    let meta = hs_record::Meta {
        name: "count.wasm".to_owned(),
        arguments: vec!["count.wasm".to_owned()],
        environment: Vec::new(),
        directories: Vec::new(),
        limits: hs_vm::Limits::default(),
    };
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("count.hsr");
    let file = std::fs::File::create(&path).unwrap();
    let module = wat::parse_str(text).unwrap();
    hs_record::record(&module, &meta, &mut Nothing, file, hs_record::Options::default()).unwrap();
    let shared = with_file(Some(path));
    (folder, shared)
}

fn with_file(path: Option<std::path::PathBuf>) -> Arc<Shared> {
    let file = open(path, Sources::default());
    Arc::new(Shared { file, ..Arc::into_inner(shared()).unwrap() })
}

async fn json(shared: &Arc<Shared>, path: &str, body: Option<&str>) -> (StatusCode, serde_json::Value) {
    let request = if body.is_some() { Request::post(path) } else { Request::get(path) };
    let request = request
        .header("host", HOST)
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {}", shared.token.as_str()))
        .body(body.map_or_else(Body::empty, |body| Body::from(body.to_owned())))
        .unwrap();
    let response = router(Arc::clone(shared)).oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1 << 24).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap())
}

#[tokio::test]
async fn a_recording_can_be_asked() {
    let (folder, shared) = with_recording(1000).await;
    let (status, overview) = json(&shared, "/api/recording", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(overview["outcome"], serde_json::json!({"kind": "trapped", "trap": "divisionByZero"}));
    let path = overview["path"].as_str().unwrap();
    assert!(path.starts_with(folder.path().to_str().unwrap()) && path.ends_with("count.hsr"), "{path}");
    let end = overview["end"].as_u64().unwrap();

    let (_, state) = json(&shared, &format!("/api/state?tick={end}"), None).await;
    assert_eq!((state["tick"].as_u64(), state["depth"].as_u64()), (Some(end), Some(1)));
    let (_, variables) = json(&shared, &format!("/api/variables?tick={end}&frame=0"), None).await;
    assert_eq!(variables[0]["value"]["text"], "1000");
    let (_, memory) = json(&shared, &format!("/api/memory?tick={end}&start=64&length=4"), None).await;
    assert_eq!(memory["bytes"], "e7030000");
    let (_, internals) = json(&shared, &format!("/api/internals?tick={end}&frame=0"), None).await;
    assert_eq!(internals["slots"][0]["text"], "1000");
    let (_, profile) = json(&shared, &format!("/api/profile?start=0&end={end}&parts=10"), None).await;
    assert_eq!(profile["deepest"].as_array().unwrap().len(), 10);

    let ask = format!(
        r#"{{"id":"a","tick":{end},"action":{{"kind":"ask","direction":"back","subject":{}}}}}"#,
        r#"{"kind":"memory","start":64,"length":4}"#
    );
    let (status, jump) = json(&shared, "/api/jump", Some(&ask)).await;
    assert_eq!((status, &jump["reached"]), (StatusCode::OK, &"found".into()), "{jump}");
    let write = jump["tick"].as_u64().unwrap();
    for (tick, bytes) in [(write, "e6030000"), (write + 1, "e7030000")] {
        let (_, memory) = json(&shared, &format!("/api/memory?tick={tick}&start=64&length=4"), None).await;
        assert_eq!(memory["bytes"], bytes);
    }
    let run = r#"{"id":"b","tick":5,"action":{"kind":"step","step":"run","breakpoints":[]}}"#;
    // Without debug information a run has no breakpoints, but it has an end.
    let (_, jump) = json(&shared, "/api/jump", Some(run)).await;
    assert_eq!((jump["tick"].as_u64(), &jump["reached"]), (Some(end), &"end".into()));
    let (status, progress) = json(&shared, "/api/progress/b", None).await;
    assert_eq!((status, &progress["total"]), (StatusCode::OK, &0.into()));
}

#[tokio::test]
async fn requests_that_cannot_be_answered() {
    let (_folder, shared) = with_recording(10).await;
    for (path, body, code) in [
        ("/api/state", None, "bad_request"),
        ("/api/state?tick=-1", None, "bad_request"),
        ("/api/state?tick=999999", None, "out_of_range"),
        ("/api/variables?tick=9&frame=7", None, "no_frame"),
        ("/api/memory?tick=9&start=65535&length=2", None, "outside_memory"),
        ("/api/memory?tick=9&start=0&length=70000", None, "bad_request"),
        ("/api/profile?start=9&end=1&parts=1", None, "out_of_range"),
        ("/api/source/0", None, "no_symbols"),
        ("/api/source/..%2Fsecret", None, "bad_request"),
        ("/api/jump", None, "unknown_endpoint"),
        ("/api/jump", Some("{}"), "bad_request"),
        (
            "/api/jump",
            Some(r#"{"id":"","tick":5,"action":{"kind":"step","step":"run","breakpoints":[]}}"#),
            "bad_request",
        ),
        (
            "/api/jump",
            Some(r#"{"id":"a","tick":5,"action":{"kind":"step","step":"line","breakpoints":[]}}"#),
            "no_symbols",
        ),
    ] {
        let (status, answer) = json(&shared, path, body).await;
        assert!(!status.is_success(), "{path}");
        assert_eq!(answer["code"], code, "{path} {body:?}");
    }
}

#[tokio::test]
async fn files_that_cannot_be_opened() {
    let (folder, shared) = with_recording(10).await;
    assert_eq!(json(&shared, "/api/recording", None).await.0, StatusCode::OK);
    let good = std::fs::read(folder.path().join("count.hsr")).unwrap();
    let mut newer = good.clone();
    newer[8] += 1;
    for (bytes, code) in [(&b"something else"[..], "not_a_recording"), (&newer, "format_version")] {
        let path = folder.path().join("other.hsr");
        std::fs::write(&path, bytes).unwrap();
        let (status, answer) = json(&with_file(Some(path)), "/api/recording", None).await;
        assert_eq!((status, &answer["code"]), (StatusCode::UNPROCESSABLE_ENTITY, &code.into()), "{answer}");
    }
    let missing = with_file(Some(folder.path().join("missing.hsr")));
    assert_eq!(json(&missing, "/api/state?tick=0", None).await.1["code"], "file_unreadable");
}

/// The browser closes the connection to cancel a question.
#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_request_ends_its_work() {
    let (_folder, shared) = with_recording(100_000_000).await;
    assert_eq!(json(&shared, "/api/recording", None).await.0, StatusCode::OK);
    // The program writes the same page, but never this byte. So every segment
    // must be searched.
    let ask = |id: &str, tick: u64, address: u32| {
        format!(
            r#"{{"id":"{id}","tick":{tick},"action":{{"kind":"ask","direction":"forward",
                "subject":{{"kind":"memory","start":{address},"length":1}}}}}}"#
        )
    };
    let slow = {
        let (shared, body) = (Arc::clone(&shared), ask("slow", 1, 80));
        tokio::spawn(async move { json(&shared, "/api/jump", Some(&body)).await })
    };
    loop {
        let (_, progress) = json(&shared, "/api/progress/slow", None).await;
        if progress["total"].as_u64() > Some(0) {
            break;
        }
        assert!(!slow.is_finished(), "the question was too fast for this test");
    }
    let cancel = shared.running.get("slow").unwrap();
    slow.abort();
    assert!(slow.await.unwrap_err().is_cancelled());
    assert!(shared.running.get("slow").is_none() && cancel.check().is_err());
    let (status, jump) = json(&shared, "/api/jump", Some(&ask("next", 1, 64))).await;
    assert_eq!((status, &jump["reached"]), (StatusCode::OK, &"found".into()));
    let (done, total) = cancel.progress();
    assert!(done < total, "the search went on to its end");
}

/// Several tabs can ask at the same time.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_question_does_not_block_a_short_one() {
    let (_folder, shared) = with_recording(100_000_000).await;
    assert_eq!(json(&shared, "/api/recording", None).await.0, StatusCode::OK);
    // As above, only the second address is ever written.
    let ask = |id: &str, address: u32| {
        let shared = Arc::clone(&shared);
        let body = format!(
            r#"{{"id":"{id}","tick":1,"action":{{"kind":"ask","direction":"forward",
                "subject":{{"kind":"memory","start":{address},"length":1}}}}}}"#
        );
        tokio::spawn(async move { json(&shared, "/api/jump", Some(&body)).await })
    };
    let begun = async |id: &str| {
        while json(&shared, &format!("/api/progress/{id}"), None).await.1["total"] == 0 {
            tokio::task::yield_now().await;
        }
    };
    let first = ask("first", 80);
    begun("first").await;
    let (status, jump) = ask("short", 64).await.unwrap();
    assert_eq!((status, &jump["reached"]), (StatusCode::OK, &"found".into()));
    assert!(!first.is_finished(), "the short question waited for the long one");

    // There is no third thread, so the next one waits and says so.
    let second = ask("second", 80);
    begun("second").await;
    let third = ask("third", 64);
    let waiting =
        async |id: &str| json(&shared, &format!("/api/progress/{id}"), None).await.1["waiting"].clone();
    while shared.running.get("third").is_none() {
        assert!(!first.is_finished(), "the question was too fast for this test");
        tokio::task::yield_now().await;
    }
    assert_eq!((waiting("first").await, waiting("third").await), (false.into(), true.into()));
    first.abort();
    assert_eq!(third.await.unwrap().1["reached"], "found");
    second.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_stops_gives_up_its_work() {
    let (_folder, shared) = with_recording(100_000_000).await;
    assert_eq!(json(&shared, "/api/recording", None).await.0, StatusCode::OK);
    let body = r#"{"id":"slow","tick":1,"action":{"kind":"ask","direction":"forward",
        "subject":{"kind":"memory","start":80,"length":1}}}"#;
    let slow = {
        let shared = Arc::clone(&shared);
        tokio::spawn(async move { json(&shared, "/api/jump", Some(body)).await })
    };
    let cancel = loop {
        if let Some(cancel) = shared.running.get("slow") {
            break cancel;
        }
        assert!(!slow.is_finished(), "the question was too fast for this test");
        tokio::task::yield_now().await;
    };
    shared.stopping.send_replace(true);
    assert_eq!(slow.await.unwrap().1["code"], "cancelled");
    assert!(cancel.check().is_err());
}

#[tokio::test]
async fn a_worker_survives_a_mistake() {
    let (folder, _shared) = with_recording(10).await;
    let session = Session::open(&folder.path().join("count.hsr"), &Sources::default()).unwrap();
    let worker = Worker::start("test", Arc::new(session), hs_query::Keep::default()).unwrap();
    let result =
        worker.run(hs_query::Cancel::default(), |_, _, _| -> Result<(), _> { panic!("a mistake") }).await;
    assert_eq!(result.unwrap_err().code, ErrorCode::Internal);
    let work = |session: &Session, timeline: &mut hs_query::Timeline<'_>, cancel: &hs_query::Cancel| {
        session.state(timeline, 3, cancel)
    };
    assert_eq!(worker.run(hs_query::Cancel::default(), work).await.unwrap().tick, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn half_a_request_does_not_keep_the_server_running() {
    use std::io::Write;

    let server = Server::bind(0, None, Sources::default()).await.unwrap();
    let mut client = std::net::TcpStream::connect(server.shared.address).unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let running = tokio::spawn(server.run(async { drop(stopped.await) }));
    client.write_all(b"GET / HTTP/1.1\r\nHost: 127").unwrap();
    // The server must have accepted the connection.
    tokio::time::sleep(Duration::from_millis(200)).await;
    stop.send(()).unwrap();
    let result = tokio::time::timeout(Duration::from_secs(10), running).await;
    result.expect("the server waits for the rest of the request").unwrap().unwrap();
}
