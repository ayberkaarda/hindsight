use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use tower::ServiceExt;

use crate::{Shared, Token, router};

const HOST: &str = "127.0.0.1:4000";

fn shared() -> Arc<Shared> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, 4000));
    Arc::new(Shared { token: Token::random().unwrap(), address })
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
