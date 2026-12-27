//! Threads that own a position in the recording.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::thread;

use hs_query::{Cancel, Keep, QueryError, Timeline};
use hs_session::{Session, SessionError};
use tokio::sync::{Mutex, oneshot};

use crate::error::{ApiError, ErrorCode};

type Job = Box<dyn FnOnce(&Session, &mut Timeline<'_>) + Send>;

/// Executes requests one after the other. Its timeline keeps states of
/// earlier requests, so the next one near them is fast.
#[derive(Debug)]
pub(crate) struct Worker {
    jobs: Sender<Job>,
}

/// Cancels the work when the request is dropped, for example because the
/// browser closed the connection.
pub(crate) struct Dropped(pub Cancel);

impl Drop for Dropped {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

impl Worker {
    pub(crate) fn start(name: &str, session: Arc<Session>, keep: Keep) -> std::io::Result<Self> {
        let (jobs, queue) = channel::<Job>();
        thread::Builder::new().name(name.to_owned()).spawn(move || {
            let new = || Timeline::with_keep(session.recording(), keep);
            let mut timeline = new();
            for job in queue {
                // The timeline only changes at the end of a seek, but nothing
                // is lost with a new one.
                if catch_unwind(AssertUnwindSafe(|| job(&session, &mut timeline))).is_err() {
                    timeline = new();
                }
            }
        })?;
        Ok(Self { jobs })
    }

    pub(crate) async fn run<T: Send + 'static>(
        &self,
        cancel: Cancel,
        work: impl FnOnce(&Session, &mut Timeline<'_>, &Cancel) -> Result<T, SessionError> + Send + 'static,
    ) -> Result<T, ApiError> {
        let _dropped = Dropped(cancel.clone());
        let (answer, wait) = oneshot::channel();
        let job = move |session: &Session, timeline: &mut Timeline<'_>| {
            let result =
                cancel.check().map_err(SessionError::from).and_then(|()| work(session, timeline, &cancel));
            // Nobody waits for the answer of a cancelled request.
            drop(answer.send(result));
        };
        let lost = |_| ApiError::new(ErrorCode::Internal);
        self.jobs.send(Box::new(job)).map_err(|_| ApiError::new(ErrorCode::Internal))?;
        wait.await.map_err(lost)?.map_err(ApiError::from)
    }
}

/// Largest memory of a program for which two questions are answered at the
/// same time. Each of them replays up to four segments at once, so both
/// together stay below the 2 GB that a single one may use.
const MOST_MEMORY: u64 = 200 << 20;

/// Answers questions, which can take seconds. A second thread helps while the
/// first one is busy, so that a short question does not wait for a long one of
/// another tab.
#[derive(Debug)]
pub(crate) struct Questions {
    first: Mutex<Worker>,
    second: Option<Mutex<Worker>>,
}

impl Questions {
    pub(crate) fn start(session: &Arc<Session>) -> std::io::Result<Self> {
        let start = |name, keep| Worker::start(name, Arc::clone(session), keep).map(Mutex::new);
        let second = if session.overview().memory <= MOST_MEMORY {
            // It is needed rarely, so it keeps no states of earlier questions.
            Some(start("more questions", Keep { bytes: 0, ..Keep::default() })?)
        } else {
            None
        };
        Ok(Self { first: start("questions", Keep::default())?, second })
    }

    /// Waits for a free thread, calls `begin` and works as [`Worker::run`].
    pub(crate) async fn run<T: Send + 'static>(
        &self,
        cancel: Cancel,
        begin: impl FnOnce(),
        work: impl FnOnce(&Session, &mut Timeline<'_>, &Cancel) -> Result<T, SessionError> + Send + 'static,
    ) -> Result<T, ApiError> {
        let worker = match &self.second {
            // The first one is faster, because it knows the last questions.
            Some(second) => tokio::select! {
                biased;
                worker = self.first.lock() => worker,
                worker = second.lock() => worker,
            },
            None => self.first.lock().await,
        };
        begin();
        worker.run(cancel, work).await
    }
}

impl From<QueryError> for ApiError {
    fn from(error: QueryError) -> Self {
        SessionError::from(error).into()
    }
}
