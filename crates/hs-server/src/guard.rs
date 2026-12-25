//! Request checks: `Host`, `Origin` and the token.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderName, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::Shared;
use crate::error::{ApiError, ErrorCode};

/// Refuses requests that another web site caused. The `Host` check stops a
/// foreign name that was pointed at the loopback address.
pub(crate) async fn same_site(State(shared): State<Arc<Shared>>, request: Request, next: Next) -> Response {
    let port = shared.address.port();
    let hosts = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    let headers = request.headers();
    if !text(headers, &header::HOST).is_some_and(|host| hosts.iter().any(|own| own == host)) {
        return ApiError::new(ErrorCode::ForeignHost).into_response();
    }
    if headers.contains_key(header::ORIGIN) {
        let own = text(headers, &header::ORIGIN)
            .and_then(|origin| origin.strip_prefix("http://"))
            .is_some_and(|origin| hosts.iter().any(|own| own == origin));
        if !own {
            return ApiError::new(ErrorCode::ForeignOrigin).into_response();
        }
    }
    next.run(request).await
}

/// Lets a request pass only with `Authorization: Bearer <token>`.
pub(crate) async fn with_token(State(shared): State<Arc<Shared>>, request: Request, next: Next) -> Response {
    let known = text(request.headers(), &header::AUTHORIZATION)
        .and_then(|value| value.strip_prefix("Bearer "))
        .is_some_and(|guess| shared.token.matches(guess));
    if known { next.run(request).await } else { ApiError::new(ErrorCode::BadToken).into_response() }
}

fn text<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}
