//! Loopback HTTP API and embedded user interface.
//!
//! The server only listens on `127.0.0.1`. Static files are public to local
//! programs; everything under `/api` needs the random token that is part of
//! the address printed at start-up. See `docs/adr/0005-local-web-ui.md`.

mod api;
mod assets;
mod error;
mod guard;
mod token;
mod worker;

use std::future::Future;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{HeaderName, HeaderValue, header};
use axum::middleware;
use hs_query::Keep;
use hs_session::{Session, Sources, printable};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tower_http::set_header::SetResponseHeaderLayer;

pub use api::{Action, JumpRequest, Progress};
pub use error::{ApiError, ErrorCode};
pub use token::Token;

use worker::{Questions, Worker};

/// How long the server waits for open connections when it stops
const PATIENCE: Duration = Duration::from_secs(1);

/// Why the server could not start or had to stop.
#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    /// The port is taken or may not be opened.
    #[error("could not listen on 127.0.0.1:{port}")]
    Bind {
        /// The requested port; 0 asks the system for a free one.
        port: u16,
        /// What the system reported.
        source: std::io::Error,
    },
    /// The operating system gave no random bytes for the token.
    #[error("the operating system gave no random bytes: {0}")]
    Random(getrandom::Error),
    /// The connection loop failed.
    #[error("the server stopped")]
    Serve(#[source] std::io::Error),
}

/// What every request handler can reach.
#[derive(Debug)]
struct Shared {
    token: Token,
    address: SocketAddr,
    /// Nothing while the file is being opened
    file: watch::Receiver<Option<Result<Arc<Opened>, ApiError>>>,
    running: api::Running,
    /// Becomes true when the server stops
    stopping: watch::Sender<bool>,
}

/// A recording that can be asked.
#[derive(Debug)]
struct Opened {
    session: Arc<Session>,
    /// Shows states. A long question does not block it.
    views: Worker,
    questions: Questions,
}

impl Opened {
    fn new(session: Session) -> std::io::Result<Self> {
        let session = Arc::new(session);
        let views = Worker::start("views", Arc::clone(&session), Keep::default())?;
        Ok(Self { views, questions: Questions::start(&session)?, session })
    }
}

/// A server that owns its port but does not answer yet.
#[derive(Debug)]
pub struct Server {
    listener: TcpListener,
    shared: Arc<Shared>,
}

impl Server {
    /// Opens the port on the loopback address and draws the token. The file is
    /// opened in the background; the interface shows if that fails.
    ///
    /// # Errors
    ///
    /// Returns [`ServerError`] if the port cannot be opened or the system has
    /// no random bytes.
    pub async fn bind(port: u16, recording: Option<PathBuf>, sources: Sources) -> Result<Self, ServerError> {
        let bind = |source| ServerError::Bind { port, source };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await.map_err(bind)?;
        let address = listener.local_addr().map_err(bind)?;
        let token = Token::random().map_err(ServerError::Random)?;
        Ok(Self {
            listener,
            shared: Arc::new(Shared {
                token,
                address,
                file: open(recording, sources),
                running: api::Running::default(),
                stopping: watch::Sender::new(false),
            }),
        })
    }

    /// The address to open in a browser. The token is in the fragment, which
    /// a browser never sends to a server.
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://{}/#token={}", self.shared.address, self.shared.token.as_str())
    }

    /// Answers requests until `stop` completes. Then it soon returns, also if a
    /// client keeps its connection open.
    ///
    /// # Errors
    ///
    /// Returns [`ServerError::Serve`] if the connection loop fails.
    pub async fn run(self, stop: impl Future<Output = ()> + Send + 'static) -> Result<(), ServerError> {
        tracing::debug!(address = %self.shared.address, "serving");
        let shared = Arc::clone(&self.shared);
        let mut stopping = self.shared.stopping.subscribe();
        let stop = async move {
            stop.await;
            shared.stopping.send_replace(true);
        };
        let finished = axum::serve(self.listener, router(self.shared)).with_graceful_shutdown(stop);
        // Someone who never sends the rest of a request would keep it waiting.
        let late = async {
            drop(stopping.wait_for(|stopping| *stopping).await);
            tokio::time::sleep(PATIENCE).await;
        };
        tokio::select! {
            result = finished.into_future() => result.map_err(ServerError::Serve),
            () = late => Ok(()),
        }
    }
}

fn open(
    recording: Option<PathBuf>,
    sources: Sources,
) -> watch::Receiver<Option<Result<Arc<Opened>, ApiError>>> {
    let Some(path) = recording else {
        return watch::channel(Some(Err(ApiError::new(ErrorCode::NoRecording)))).1;
    };
    let (send, receive) = watch::channel(None);
    tokio::task::spawn_blocking(move || {
        let result = Session::open(&path, &sources).map_err(|error| {
            let (path, cause) = (path.display().to_string(), error::complete(&error));
            tracing::error!("{} cannot be opened: {}", printable(&path), printable(&cause));
            ApiError::from(&error)
        });
        let result = result.and_then(|session| {
            Opened::new(session).map(Arc::new).map_err(|error| {
                tracing::error!(%error, "a thread cannot be started");
                ApiError::new(ErrorCode::Internal)
            })
        });
        send.send_replace(Some(result));
    });
    receive
}

fn router(shared: Arc<Shared>) -> Router {
    let header = |name: HeaderName, value: &'static str| {
        SetResponseHeaderLayer::overriding(name, HeaderValue::from_static(value))
    };
    Router::new()
        .nest("/api", api::routes(&shared))
        .fallback(assets::serve)
        .layer(middleware::from_fn_with_state(Arc::clone(&shared), guard::same_site))
        .layer(header(
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; \
             img-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; \
             frame-ancestors 'none'",
        ))
        .layer(header(header::X_CONTENT_TYPE_OPTIONS, "nosniff"))
        .layer(header(header::REFERRER_POLICY, "no-referrer"))
        .layer(header(HeaderName::from_static("cross-origin-resource-policy"), "same-origin"))
        .with_state(shared)
}

#[cfg(test)]
mod tests;
