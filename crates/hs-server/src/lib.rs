//! Loopback HTTP API and embedded user interface.
//!
//! The server only listens on `127.0.0.1`. Static files are public to local
//! programs; everything under `/api` needs the random token that is part of
//! the address printed at start-up. See `docs/adr/0005-local-web-ui.md`.

mod api;
mod assets;
mod guard;
mod token;

use std::future::Future;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::http::{HeaderName, HeaderValue, header};
use axum::middleware;
use tokio::net::TcpListener;
use tower_http::set_header::SetResponseHeaderLayer;

pub use api::{ApiError, ErrorCode};
pub use token::Token;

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
}

/// A server that owns its port but does not answer yet.
#[derive(Debug)]
pub struct Server {
    listener: TcpListener,
    shared: Arc<Shared>,
}

impl Server {
    /// Opens the port on the loopback address and draws the token.
    ///
    /// # Errors
    ///
    /// Returns [`ServerError`] if the port cannot be opened or the system has
    /// no random bytes.
    pub async fn bind(port: u16) -> Result<Self, ServerError> {
        let bind = |source| ServerError::Bind { port, source };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await.map_err(bind)?;
        let address = listener.local_addr().map_err(bind)?;
        let token = Token::random().map_err(ServerError::Random)?;
        Ok(Self { listener, shared: Arc::new(Shared { token, address }) })
    }

    /// The address to open in a browser. The token is in the fragment, which
    /// a browser never sends to a server.
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://{}/#token={}", self.shared.address, self.shared.token.as_str())
    }

    /// Answers requests until `stop` completes.
    ///
    /// # Errors
    ///
    /// Returns [`ServerError::Serve`] if the connection loop fails.
    pub async fn run(self, stop: impl Future<Output = ()> + Send + 'static) -> Result<(), ServerError> {
        tracing::debug!(address = %self.shared.address, "serving");
        axum::serve(self.listener, router(self.shared))
            .with_graceful_shutdown(stop)
            .await
            .map_err(ServerError::Serve)
    }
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
