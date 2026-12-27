//! The `hindsight` command.

mod query;
mod record;
mod replay;

use std::error::Error;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use hs_server::{Server, ServerError};
use hs_session::Sources;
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
    /// Run a program and write a recording of it.
    Record(record::Record),
    /// Run a recording again and show what the program wrote.
    Replay(replay::Replay),
    /// Show what a recording contains.
    Info(replay::Info),
    /// Show the functions that are being executed at a tick.
    State(query::State),
    /// Show bytes in the memory of the program at a tick.
    Memory(query::Memory),
    /// Find the last write or call before a tick, or the first one after it.
    Find(query::Find),
    /// Open the interface on the loopback address.
    Serve(Serve),
    /// Let an editor debug a recording. The editor starts this command and
    /// talks to it with the Debug Adapter Protocol
    Dap,
}

#[derive(Debug, Args)]
struct Serve {
    /// The recording to show
    recording: Option<PathBuf>,
    /// A folder with the source files of the program. Can be repeated. The
    /// default is the current directory. Files anywhere else are never read.
    #[arg(long = "source", value_name = "FOLDER")]
    sources: Vec<PathBuf>,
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
    #[error("the connection to the editor broke")]
    Editor(#[source] io::Error),
    #[error("could not write to the terminal")]
    Output(#[source] io::Error),
    #[error("could not read {path}")]
    Read {
        path: String,
        #[source]
        source: io::Error,
    },
    #[error("could not create {path}")]
    Create {
        path: String,
        #[source]
        source: io::Error,
    },
    #[error("{0} exists already. Use --force to replace it")]
    Exists(String),
    #[error(
        "the recording would be inside of {0}, where the program could change it. \
         Choose another place with --output"
    )]
    Inside(String),
    #[error("{path} cannot be opened")]
    Open {
        path: String,
        #[source]
        source: hs_record::OpenError,
    },
    #[error("the recording is incomplete, so it cannot be verified to its end")]
    Incomplete,
    #[error(transparent)]
    Module(#[from] hs_vm::ModuleError),
    #[error(transparent)]
    Wasi(#[from] hs_wasi::WasiError),
    #[error(transparent)]
    Record(#[from] hs_record::RecordError),
    #[error(transparent)]
    Query(#[from] hs_query::QueryError),
    #[error(transparent)]
    Session(#[from] hs_session::SessionError),
    #[error("{0}")]
    Question(String),
    #[error(transparent)]
    Replay(#[from] hs_record::ReplayError),
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_env("HINDSIGHT_LOG").unwrap_or_else(|_| EnvFilter::new("warn")))
        .with_writer(io::stderr)
        .init();
    let result = match cli.command {
        Command::Record(options) => record::record(options),
        Command::Replay(options) => replay::replay(&options),
        Command::Info(options) => replay::info(&options),
        Command::State(options) => query::state(&options),
        Command::Memory(options) => query::memory(&options),
        Command::Find(options) => query::find(&options),
        Command::Serve(options) => serve(options),
        Command::Dap => {
            hs_dap::run(io::BufReader::new(io::stdin()), io::stdout().lock()).map_err(CliError::Editor)
        }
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
    // Names from a hostile file can be part of an error.
    let lines: Vec<_> = line.lines().map(hs_session::printable).collect();
    eprintln!("{}", lines.join("\n"));
}

fn serve(options: Serve) -> Result<(), CliError> {
    let sources = if options.sources.is_empty() { vec![PathBuf::from(".")] } else { options.sources };
    let runtime =
        tokio::runtime::Builder::new_multi_thread().enable_all().build().map_err(CliError::Runtime)?;
    let result = runtime.block_on(async {
        let server = Server::bind(options.port, options.recording, Sources::new(sources)).await?;
        let mut out = io::stdout().lock();
        writeln!(out, "{}", server.url()).and_then(|()| out.flush()).map_err(CliError::Output)?;
        eprintln!("Open this address in a browser. Press Ctrl+C to stop.");
        server.run(interrupted()).await?;
        Ok(())
    });
    // A file that is still being opened must not delay the end.
    runtime.shutdown_background();
    result
}

async fn interrupted() {
    if let Err(error) = tokio::signal::ctrl_c().await {
        tracing::error!(%error, "cannot listen for Ctrl+C; end the process to stop the server");
        std::future::pending::<()>().await;
    }
}
