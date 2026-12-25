//! The JSON API. Its types are exported to TypeScript, see `just types`.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router, middleware};
use serde::Serialize;
use ts_rs::TS;

use crate::{Shared, guard};

/// The reason of a failed request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ErrorCode {
    /// The `Host` header does not name this server.
    ForeignHost,
    /// Another web site sent the request.
    ForeignOrigin,
    /// The token is missing or wrong.
    BadToken,
    /// No such endpoint.
    UnknownEndpoint,
    /// The server was started without a recording.
    NoRecording,
}

impl ErrorCode {
    fn status(self) -> StatusCode {
        match self {
            Self::ForeignHost | Self::ForeignOrigin => StatusCode::FORBIDDEN,
            Self::BadToken => StatusCode::UNAUTHORIZED,
            Self::UnknownEndpoint | Self::NoRecording => StatusCode::NOT_FOUND,
        }
    }

    fn message_key(self) -> &'static str {
        match self {
            Self::ForeignHost => "error.foreignHost",
            Self::ForeignOrigin => "error.foreignOrigin",
            Self::BadToken => "error.badToken",
            Self::UnknownEndpoint => "error.unknownEndpoint",
            Self::NoRecording => "error.noRecording",
        }
    }
}

/// The body of every failed request.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ApiError {
    /// The reason, for programs.
    pub code: ErrorCode,
    /// The key of the text in the translation files of the interface.
    pub message_key: &'static str,
    /// Values for the placeholders of that text.
    pub details: BTreeMap<String, String>,
}

impl ApiError {
    pub(crate) fn new(code: ErrorCode) -> Self {
        Self { code, message_key: code.message_key(), details: BTreeMap::new() }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.code.status(), Json(self)).into_response()
    }
}

pub(crate) fn routes(shared: &Arc<Shared>) -> Router<Arc<Shared>> {
    Router::new()
        .route("/recording", get(async || ApiError::new(ErrorCode::NoRecording)))
        .fallback(async || ApiError::new(ErrorCode::UnknownEndpoint))
        .layer(middleware::from_fn_with_state(Arc::clone(shared), guard::with_token))
}
