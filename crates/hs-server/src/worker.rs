//! Threads that own a position in the recording.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::thread;

use hs_query::{Cancel, QueryError, Timeline};
use hs_session::{Session, SessionError};
use tokio::sync::oneshot;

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
    pub(crate) fn start(name: &str, session: Arc<Session>) -> std::io::Result<Self> {
        let (jobs, queue) = channel::<Job>();
        thread::Builder::new().name(name.to_owned()).spawn(move || {
            let mut timeline = Timeline::new(session.recording());
            for job in queue {
                // The timeline only changes at the end of a seek, but nothing
                // is lost with a new one.
                if catch_unwind(AssertUnwindSafe(|| job(&session, &mut timeline))).is_err() {
                    timeline = Timeline::new(session.recording());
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

impl From<QueryError> for ApiError {
    fn from(error: QueryError) -> Self {
        SessionError::from(error).into()
    }
}
