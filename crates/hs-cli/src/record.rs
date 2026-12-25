//! `hindsight record`

use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use clap::Args;
use hs_record::{Meta, Options, Outcome, Program, RecordError};
use hs_vm::{Limits, Module};
use hs_wasi::{Config, Directory, Wasi};

use crate::CliError;

#[derive(Debug, Args)]
pub(crate) struct Record {
    /// The program, a WebAssembly file for WASI preview 1
    module: PathBuf,
    /// Arguments of the program
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    arguments: Vec<String>,
    /// The file to write. The default is the name of the program with the
    /// ending .hsr in the current directory.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Replace the output file if it exists
    #[arg(long)]
    force: bool,
    /// A directory that the program may read and change, as PATH or
    /// PATH::NAME, where NAME is what the program calls it. Can be repeated.
    #[arg(long = "dir", value_name = "PATH[::NAME]", value_parser = directory)]
    directories: Vec<Directory>,
    /// An environment variable for the program, as NAME=VALUE. The program
    /// sees no others. Can be repeated.
    #[arg(long = "env", value_name = "NAME=VALUE", value_parser = variable)]
    environment: Vec<(String, String)>,
    /// Do not compile the program. The recording is the same, but it takes
    /// longer
    #[arg(long)]
    interpret: bool,
}

fn directory(text: &str) -> Result<Directory, String> {
    let (host, guest) = text.split_once("::").unwrap_or((text, text));
    if host.is_empty() || guest.is_empty() {
        return Err("a path is missing".to_owned());
    }
    Ok(Directory { host: host.into(), guest: guest.to_owned() })
}

fn variable(text: &str) -> Result<(String, String), String> {
    match text.split_once('=') {
        Some((name, value)) if !name.is_empty() => Ok((name.to_owned(), value.to_owned())),
        _ => Err("expected NAME=VALUE".to_owned()),
    }
}

/// Set by Ctrl+C.
static STOP: AtomicBool = AtomicBool::new(false);

pub(crate) fn record(options: Record) -> Result<(), CliError> {
    let shown = options.module.display().to_string();
    let bytes = fs::read(&options.module).map_err(|source| CliError::Read { path: shown.clone(), source })?;
    let name = options.module.file_name().map_or(shown, |name| name.to_string_lossy().into_owned());
    let output = options.output.unwrap_or_else(|| PathBuf::from(&name).with_extension("hsr"));

    let meta = Meta {
        name: name.clone(),
        arguments: [name.clone()].into_iter().chain(options.arguments).collect(),
        environment: options.environment,
        directories: options.directories.iter().map(|directory| directory.guest.clone()).collect(),
        limits: Limits::default(),
    };
    // Everything that can be wrong with the program is found before a file is
    // created or replaced.
    let given: Vec<PathBuf> = options.directories.iter().map(|directory| directory.host.clone()).collect();
    let config = Config {
        arguments: meta.arguments.clone(),
        environment: meta.environment.clone(),
        directories: options.directories,
        ..Config::new(&name)
    };
    let module = Arc::new(Module::new(&bytes)?);
    let mut host = Wasi::new(&module, config)?;
    Program::new(module, meta.limits).map_err(RecordError::from)?;
    if let Some(directory) = given.iter().find(|directory| contains(directory, &output)) {
        return Err(CliError::Inside(directory.display().to_string()));
    }

    let path = output.display().to_string();
    let file = if options.force { File::create(&output) } else { File::create_new(&output) };
    let file = file.map_err(|source| match source.kind() {
        io::ErrorKind::AlreadyExists => CliError::Exists(path.clone()),
        _ => CliError::Create { path: path.clone(), source },
    })?;
    stop_on_interrupt()?;
    eprintln!("Recording to {path}. The file will contain everything the program reads, also secrets.");
    let summary = hs_record::record(
        &bytes,
        &meta,
        &mut host,
        BufWriter::new(file),
        Options { stop: Some(&STOP), interpret: options.interpret, ..Options::default() },
    )?;
    eprintln!(
        "{}. {} instructions, {} host calls, {} bytes.",
        describe(summary.outcome),
        summary.ticks,
        summary.events,
        summary.bytes
    );
    Ok(())
}

/// Whether a file that may not exist yet is in a directory or below it.
fn contains(directory: &Path, file: &Path) -> bool {
    let parent = file.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    match (directory.canonicalize(), parent.canonicalize()) {
        (Ok(directory), Ok(parent)) => parent.starts_with(directory),
        _ => false,
    }
}

pub(crate) fn describe(outcome: Outcome) -> String {
    match outcome {
        Outcome::Returned => "The program returned".to_owned(),
        Outcome::Exited(code) => format!("The program ended with code {code}"),
        Outcome::Trapped(trap) => format!("The program failed: {trap}"),
        Outcome::Stopped => "The recording was stopped".to_owned(),
    }
}

/// The first Ctrl+C ends the recording at the next chance. The second one ends
/// this process, in case the program waits for input. The file stays readable.
fn stop_on_interrupt() -> Result<(), CliError> {
    let runtime =
        tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(CliError::Runtime)?;
    let wait = move || {
        runtime.block_on(async {
            crate::interrupted().await;
            STOP.store(true, Ordering::Relaxed);
            eprintln!("Stopping. Press Ctrl+C again to end at once.");
            crate::interrupted().await;
            std::process::exit(130);
        });
    };
    std::thread::Builder::new().name("interrupt".to_owned()).spawn(wait).map_err(CliError::Runtime)?;
    Ok(())
}
