//! Failed requests.

use std::collections::BTreeMap;
use std::error::Error;

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use hs_query::QueryError;
use hs_record::{ENGINE_VERSION, FORMAT_VERSION, OpenError};
use hs_session::{SessionError, printable};
use serde::Serialize;
use ts_rs::TS;

macro_rules! codes {
    ($($(#[$doc:meta])* $code:ident $status:ident $key:literal,)*) => {
        /// The reason of a failed request.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
        #[serde(rename_all = "snake_case")]
        #[ts(export)]
        pub enum ErrorCode {
            $($(#[$doc])* $code,)*
        }

        impl ErrorCode {
            fn status(self) -> StatusCode {
                match self {
                    $(Self::$code => StatusCode::$status,)*
                }
            }

            fn message_key(self) -> &'static str {
                match self {
                    $(Self::$code => $key,)*
                }
            }
        }
    };
}

codes! {
    /// The `Host` header does not name this server.
    ForeignHost FORBIDDEN "error.foreignHost",
    /// Another web site sent the request.
    ForeignOrigin FORBIDDEN "error.foreignOrigin",
    /// The token is missing or wrong.
    BadToken UNAUTHORIZED "error.badToken",
    /// No such endpoint.
    UnknownEndpoint NOT_FOUND "error.unknownEndpoint",
    /// The values of the request cannot be used.
    BadRequest BAD_REQUEST "error.badRequest",
    /// The server was started without a recording.
    NoRecording NOT_FOUND "error.noRecording",
    /// The file could not be read.
    FileUnreadable UNPROCESSABLE_ENTITY "error.fileUnreadable",
    /// The file is something else.
    NotARecording UNPROCESSABLE_ENTITY "error.notARecording",
    /// The file has another version of the format.
    FormatVersion UNPROCESSABLE_ENTITY "error.formatVersion",
    /// The file was made by a machine that counts ticks in another way.
    EngineVersion UNPROCESSABLE_ENTITY "error.engineVersion",
    /// The beginning of the file is damaged.
    DamagedStart UNPROCESSABLE_ENTITY "error.damagedStart",
    /// The program in the recording cannot be used.
    BadProgram UNPROCESSABLE_ENTITY "error.badProgram",
    /// The recording ends before the tick.
    OutOfRange NOT_FOUND "error.outOfRange",
    /// The request was cancelled.
    Cancelled CONFLICT "error.cancelled",
    /// The recording and its replay are different.
    ReplayFailed INTERNAL_SERVER_ERROR "error.replayFailed",
    /// The program has no debug information.
    NoSymbols NOT_FOUND "error.noSymbols",
    /// The function is not being executed at this tick.
    NoFrame NOT_FOUND "error.noFrame",
    /// The path does not lead to a value.
    BadPath UNPROCESSABLE_ENTITY "error.badPath",
    /// The place may belong to another variable.
    Uncertain UNPROCESSABLE_ENTITY "error.uncertain",
    /// The place holds other fields, too.
    SharedBytes UNPROCESSABLE_ENTITY "error.sharedBytes",
    /// The value is not in one place.
    NoPlace UNPROCESSABLE_ENTITY "error.noPlace",
    /// The value is in a local or global of the module.
    NotInMemory UNPROCESSABLE_ENTITY "error.notInMemory",
    /// This call of the function does not write the variable before.
    NotWritten NOT_FOUND "error.notWritten",
    /// Nothing writes the variable afterwards.
    NotWrittenAgain NOT_FOUND "error.notWrittenAgain",
    /// The program has no such source file.
    NoFile NOT_FOUND "error.noFile",
    /// Several source files have this name.
    ManyFiles UNPROCESSABLE_ENTITY "error.manyFiles",
    /// The line has no code.
    NoCode UNPROCESSABLE_ENTITY "error.noCode",
    /// The address is outside of the memory.
    OutsideMemory NOT_FOUND "error.outsideMemory",
    /// The text of the source file was not found.
    NoSource NOT_FOUND "error.noSource",
    /// A mistake in the server.
    Internal INTERNAL_SERVER_ERROR "error.internal",
}

/// The body of every failed request.
#[derive(Debug, Clone, Serialize, TS)]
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

    fn with(mut self, name: &str, value: impl ToString) -> Self {
        self.details.insert(name.to_owned(), printable(&value.to_string()));
        self
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.code.status(), Json(self)).into_response()
    }
}

/// An error with everything that caused it.
pub(crate) fn complete(error: &dyn Error) -> String {
    let causes = std::iter::successors(Some(error), |&error| error.source());
    causes.map(ToString::to_string).collect::<Vec<_>>().join(": ")
}

impl From<&OpenError> for ApiError {
    fn from(error: &OpenError) -> Self {
        match error {
            OpenError::Io(error) => Self::new(ErrorCode::FileUnreadable).with("reason", error),
            OpenError::NotARecording => Self::new(ErrorCode::NotARecording),
            OpenError::FormatVersion { found } => {
                Self::new(ErrorCode::FormatVersion).with("found", found).with("supported", FORMAT_VERSION)
            }
            OpenError::EngineVersion { found } => {
                Self::new(ErrorCode::EngineVersion).with("found", found).with("supported", ENGINE_VERSION)
            }
            OpenError::Damaged { offset, reason } => {
                Self::new(ErrorCode::DamagedStart).with("offset", offset).with("reason", reason)
            }
            OpenError::Module(_) | OpenError::Start(_) => {
                Self::new(ErrorCode::BadProgram).with("reason", complete(error))
            }
        }
    }
}

impl From<SessionError> for ApiError {
    fn from(error: SessionError) -> Self {
        use SessionError as E;
        let new = Self::new;
        match error {
            E::Query(QueryError::OutOfRange { tick, end }) => {
                new(ErrorCode::OutOfRange).with("tick", tick).with("end", end)
            }
            E::Query(QueryError::Cancelled) => new(ErrorCode::Cancelled),
            E::Query(QueryError::Replay(error)) => {
                new(ErrorCode::ReplayFailed).with("reason", complete(&error))
            }
            E::NoSymbols => new(ErrorCode::NoSymbols),
            E::NoFrame(tick) => new(ErrorCode::NoFrame).with("tick", tick),
            E::Path(error) => new(ErrorCode::BadPath).with("reason", error),
            E::Uncertain { path, tick } => new(ErrorCode::Uncertain).with("path", path).with("tick", tick),
            E::Shared { path, address, length } => new(ErrorCode::SharedBytes)
                .with("path", path)
                .with("address", format!("{address:#x}"))
                .with("length", length),
            E::NoPlace { path, tick } => new(ErrorCode::NoPlace).with("path", path).with("tick", tick),
            E::NotInMemory => new(ErrorCode::NotInMemory),
            E::NotWritten { path, found } => {
                new(ErrorCode::NotWritten).with("path", path).with("tick", found)
            }
            E::NotWrittenAgain { path, found } => {
                new(ErrorCode::NotWrittenAgain).with("path", path).with("tick", found)
            }
            E::NoFile(name) => new(ErrorCode::NoFile).with("name", name),
            E::ManyFiles { name, files } => {
                new(ErrorCode::ManyFiles).with("name", name).with("count", files.len())
            }
            E::NoCode { file, line, near } => {
                let near: Vec<_> = near.iter().map(u32::to_string).collect();
                new(ErrorCode::NoCode).with("file", file).with("line", line).with("near", near.join(", "))
            }
            E::OutsideMemory(size) => new(ErrorCode::OutsideMemory).with("size", format!("{size:#x}")),
            E::NoSource(name) => new(ErrorCode::NoSource).with("name", name),
        }
    }
}
