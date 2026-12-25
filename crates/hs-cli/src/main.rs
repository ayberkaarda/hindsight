//! The `hindsight` command.

use std::error::Error;
use std::io::{self, Write};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use hs_server::{Server, ServerError};
use tracing_subscriber::EnvFilter;

/// Time-travel debugger for WebAssembly programs.
#[derive(Debug, Parser)]
#[command(name = "hindsight", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Open the interface on the loopback address.
    Serve(Serve),
}

#[derive(Debug, Args)]
struct Serve {
    /// Port on 127.0.0.1. The system picks a free one by default.
    #[arg(long, default_value_t = 0)]
    port: u16,
}

#[derive(Debug, thiserror::Error)]
enum CliError {
    #[error(transparent)]
    Server(#[from] ServerError),
    #[error("could not start the asynchronous runtime")]
    Runtime(#[source] io::Error),
    #[error("could not write to the terminal")]
    Output(#[source] io::Error),
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_env("HINDSIGHT_LOG").unwrap_or_else(|_| EnvFilter::new("warn")))
        .with_writer(io::stderr)
        .init();
    let result = match cli.command {
        Command::Serve(options) => serve(&options),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            report(&error);
            ExitCode::FAILURE
        }
    }
}

/// Writes an error and everything that caused it to one line.
fn report(error: &CliError) {
    let mut line = format!("error: {error}");
    let mut cause = error.source();
    while let Some(next) = cause {
        line.push_str(": ");
        line.push_str(&next.to_string());
        cause = next.source();
    }
    eprintln!("{line}");
}

fn serve(options: &Serve) -> Result<(), CliError> {
    let runtime =
        tokio::runtime::Builder::new_multi_thread().enable_all().build().map_err(CliError::Runtime)?;
    runtime.block_on(async {
        let server = Server::bind(options.port).await?;
        let mut out = io::stdout().lock();
        writeln!(out, "{}", server.url()).and_then(|()| out.flush()).map_err(CliError::Output)?;
        eprintln!("Open this address in a browser. Press Ctrl+C to stop.");
        server.run(interrupted()).await?;
        Ok(())
    })
}

async fn interrupted() {
    if let Err(error) = tokio::signal::ctrl_c().await {
        tracing::error!(%error, "cannot listen for Ctrl+C; end the process to stop the server");
        std::future::pending::<()>().await;
    }
}
