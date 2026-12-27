//! The JSON API. Its types are exported to TypeScript, see `just types`.
//!
//! Closing the connection cancels the work of a request.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query, Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router, middleware};
use hs_query::{Cancel, Timeline};
use hs_session::{
    Breakpoint, Direction, InternalsView, JumpView, MemoryView, Overview, ProfileView, Session, SessionError,
    SourceView, StateView, Step, Subject, VariableView,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::{ApiError, ErrorCode};
use crate::worker::Dropped;
use crate::{Opened, Shared, guard};

/// Most bytes of the memory in one answer
const MOST_MEMORY: u32 = 64 << 10;
const MOST_BREAKPOINTS: usize = 1_000;

type Answer<T> = Result<Json<T>, ApiError>;
type Asked<T> = Result<Query<T>, QueryRejection>;

/// A question about the way from a tick to another one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct JumpRequest {
    /// A name that the client chooses to ask for the progress
    pub id: String,
    /// The tick at which the question is asked
    #[ts(type = "number")]
    pub tick: u64,
    /// The question
    pub action: Action,
}

/// The kinds of questions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", tag = "kind")]
#[ts(export)]
pub enum Action {
    /// A step or a run
    Step {
        /// The way to move
        step: Step,
        /// Where a run stops
        breakpoints: Vec<Breakpoint>,
    },
    /// Which instruction wrote this value?
    Ask {
        /// The place
        subject: Subject,
        /// The last write before the tick or the next one after it
        direction: Direction,
    },
}

/// How far a question is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Progress {
    /// Segments that are finished
    pub done: u32,
    /// Segments that the question may have to look at. 0 before the search
    pub total: u32,
    /// Whether questions of others have to end before this one begins
    pub waiting: bool,
}

/// The questions that are being answered.
#[derive(Debug, Default)]
pub(crate) struct Running(Mutex<HashMap<String, Question>>);

#[derive(Debug)]
struct Question {
    cancel: Cancel,
    /// Whether no thread works on it yet
    waiting: bool,
}

struct Entry<'a>(&'a Running, String);

impl Running {
    fn add(&self, id: &str, cancel: Cancel) -> Result<Entry<'_>, ApiError> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if id.is_empty() || id.len() > 64 || all.contains_key(id) {
            return Err(ApiError::new(ErrorCode::BadRequest));
        }
        all.insert(id.to_owned(), Question { cancel, waiting: true });
        Ok(Entry(self, id.to_owned()))
    }

    fn begin(&self, id: &str) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(question) = all.get_mut(id) {
            question.waiting = false;
        }
    }
}

#[cfg(test)]
impl Running {
    pub(crate) fn get(&self, id: &str) -> Option<Cancel> {
        self.0.lock().unwrap().get(id).map(|question| question.cancel.clone())
    }
}

impl Drop for Entry<'_> {
    fn drop(&mut self) {
        self.0.0.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.1);
    }
}

#[derive(Debug, Deserialize)]
struct At {
    tick: u64,
}

#[derive(Debug, Deserialize)]
struct InFrame {
    tick: u64,
    frame: usize,
}

#[derive(Debug, Deserialize)]
struct Bytes {
    tick: u64,
    start: u32,
    length: u32,
}

#[derive(Debug, Deserialize)]
struct Between {
    start: u64,
    end: u64,
    parts: usize,
}

impl From<QueryRejection> for ApiError {
    fn from(_: QueryRejection) -> Self {
        Self::new(ErrorCode::BadRequest)
    }
}

impl From<JsonRejection> for ApiError {
    fn from(_: JsonRejection) -> Self {
        Self::new(ErrorCode::BadRequest)
    }
}

impl From<PathRejection> for ApiError {
    fn from(_: PathRejection) -> Self {
        Self::new(ErrorCode::BadRequest)
    }
}

pub(crate) fn routes(shared: &Arc<Shared>) -> Router<Arc<Shared>> {
    Router::new()
        .route("/recording", get(recording))
        .route("/source/{file}", get(source))
        .route("/state", get(state))
        .route("/variables", get(variables))
        .route("/memory", get(memory))
        .route("/internals", get(internals))
        .route("/profile", get(profile))
        .route("/jump", post(jump))
        .route("/progress/{id}", get(progress))
        .fallback(async || ApiError::new(ErrorCode::UnknownEndpoint))
        .method_not_allowed_fallback(async || ApiError::new(ErrorCode::UnknownEndpoint))
        .layer(middleware::from_fn_with_state(Arc::clone(shared), until_stop))
        .layer(middleware::from_fn_with_state(Arc::clone(shared), guard::with_token))
}

/// Gives up all work when the server stops.
async fn until_stop(State(shared): State<Arc<Shared>>, request: Request, next: Next) -> Response {
    let mut stopping = shared.stopping.subscribe();
    tokio::select! {
        response = next.run(request) => response,
        _ = stopping.wait_for(|stopping| *stopping) => ApiError::new(ErrorCode::Cancelled).into_response(),
    }
}

/// Waits until the file is open.
async fn opened(shared: &Shared) -> Result<Arc<Opened>, ApiError> {
    let mut file = shared.file.clone();
    let result = file.wait_for(Option::is_some).await.map_err(|_| ApiError::new(ErrorCode::Internal))?;
    result.clone().unwrap_or_else(|| Err(ApiError::new(ErrorCode::Internal)))
}

async fn recording(State(shared): State<Arc<Shared>>) -> Answer<Overview> {
    Ok(Json(opened(&shared).await?.session.overview()))
}

/// Work that needs no position in the recording.
async fn apart<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, SessionError> + Send + 'static,
) -> Answer<T> {
    let result = tokio::task::spawn_blocking(work).await;
    Ok(Json(result.map_err(|_| ApiError::new(ErrorCode::Internal))??))
}

async fn source(
    State(shared): State<Arc<Shared>>,
    file: Result<Path<u32>, PathRejection>,
) -> Answer<SourceView> {
    let (Path(file), opened) = (file?, opened(&shared).await?);
    apart(move || opened.session.source(file)).await
}

/// Work at a tick for the panels.
async fn view<T: Send + 'static>(
    shared: &Shared,
    work: impl FnOnce(&Session, &mut Timeline<'_>, &Cancel) -> Result<T, SessionError> + Send + 'static,
) -> Answer<T> {
    opened(shared).await?.views.run(Cancel::default(), work).await.map(Json)
}

async fn state(State(shared): State<Arc<Shared>>, asked: Asked<At>) -> Answer<StateView> {
    let Query(At { tick }) = asked?;
    view(&shared, move |session, timeline, cancel| session.state(timeline, tick, cancel)).await
}

async fn variables(State(shared): State<Arc<Shared>>, asked: Asked<InFrame>) -> Answer<Vec<VariableView>> {
    let Query(InFrame { tick, frame }) = asked?;
    view(&shared, move |session, timeline, cancel| session.variables(timeline, tick, frame, cancel)).await
}

async fn memory(State(shared): State<Arc<Shared>>, asked: Asked<Bytes>) -> Answer<MemoryView> {
    let Query(Bytes { tick, start, length }) = asked?;
    if length > MOST_MEMORY {
        return Err(ApiError::new(ErrorCode::BadRequest));
    }
    view(&shared, move |session, timeline, cancel| session.memory(timeline, tick, start, length, cancel))
        .await
}

async fn internals(State(shared): State<Arc<Shared>>, asked: Asked<InFrame>) -> Answer<InternalsView> {
    let Query(InFrame { tick, frame }) = asked?;
    view(&shared, move |session, timeline, cancel| session.internals(timeline, tick, frame, cancel)).await
}

async fn profile(State(shared): State<Arc<Shared>>, asked: Asked<Between>) -> Answer<ProfileView> {
    let Query(Between { start, end, parts }) = asked?;
    let opened = opened(&shared).await?;
    let cancel = Cancel::default();
    let _dropped = Dropped(cancel.clone());
    apart(move || opened.session.profile((start, end), parts, &cancel)).await
}

async fn jump(
    State(shared): State<Arc<Shared>>,
    request: Result<Json<JumpRequest>, JsonRejection>,
) -> Answer<JumpView> {
    let Json(JumpRequest { id, tick, action }) = request?;
    if matches!(&action, Action::Step { breakpoints, .. } if breakpoints.len() > MOST_BREAKPOINTS) {
        return Err(ApiError::new(ErrorCode::BadRequest));
    }
    let opened = opened(&shared).await?;
    let cancel = Cancel::default();
    let _entry = shared.running.add(&id, cancel.clone())?;
    let work = move |session: &Session, timeline: &mut Timeline<'_>, cancel: &_| match action {
        Action::Step { step, breakpoints } => session.step(timeline, step, &breakpoints, tick, cancel),
        Action::Ask { subject, direction } => session.ask(timeline, &subject, direction, tick, cancel),
    };
    opened.questions.run(cancel, || shared.running.begin(&id), work).await.map(Json)
}

async fn progress(
    State(shared): State<Arc<Shared>>,
    id: Result<Path<String>, PathRejection>,
) -> Answer<Progress> {
    let Path(id) = id?;
    let all = shared.running.0.lock().unwrap_or_else(PoisonError::into_inner);
    // A question that is already answered is no mistake of the client.
    let question = all.get(&id);
    let (done, total) = question.map_or((0, 0), |question| question.cancel.progress());
    let waiting = question.is_some_and(|question| question.waiting);
    Ok(Json(Progress { done: done as u32, total: total as u32, waiting }))
}
