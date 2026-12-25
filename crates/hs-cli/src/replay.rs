//! `hindsight replay` and `hindsight info`

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use clap::Args;
use hs_record::{Recording, verify};
use hs_wasi::{Stream, Streams};

use crate::CliError;
use crate::record::describe;

#[derive(Debug, Args)]
pub(crate) struct Replay {
    /// The recording
    recording: PathBuf,
    /// Compare the state at every snapshot with the recording instead of
    /// showing the output
    #[arg(long)]
    verify: bool,
    /// Do not compile the program. The results are the same, but it is slower
    #[arg(long)]
    interpret: bool,
}

#[derive(Debug, Args)]
pub(crate) struct Info {
    /// The recording
    recording: PathBuf,
}

pub(crate) fn open(path: &Path) -> Result<Recording, CliError> {
    let recording = Recording::open(path)
        .map_err(|source| CliError::Open { path: path.display().to_string(), source })?;
    if let Some(damage) = recording.damage() {
        eprintln!(
            "warning: the file can be used up to offset {:#x} only: {}. It ends at instruction {}.",
            damage.offset,
            damage.reason,
            recording.end()
        );
    }
    Ok(recording)
}

pub(crate) fn replay(options: &Replay) -> Result<(), CliError> {
    let mut recording = open(&options.recording)?;
    if options.interpret {
        recording.interpret();
    }
    if options.verify {
        let verified = verify(&recording)?;
        let mut out = io::stdout().lock();
        writeln!(
            out,
            "identical: {} segments, {} instructions\nstate {}",
            verified.segments, verified.ticks, verified.hash
        )
        .map_err(CliError::Output)?;
        return if recording.damage().is_some() { Err(CliError::Incomplete) } else { Ok(()) };
    }
    let (mut out, mut errors) = (io::stdout().lock(), io::stderr().lock());
    let mut replay = hs_record::Replay::new(&recording);
    let mut streams = Streams::default();
    replay.run_with(recording.end(), |call| match streams.observe(call) {
        Some((Stream::Output, bytes)) => out.write_all(&bytes),
        Some((Stream::Errors, bytes)) => errors.write_all(&bytes),
        None => Ok(()),
    })?;
    out.flush().map_err(CliError::Output)?;
    if let Some(outcome) = recording.outcome() {
        writeln!(errors, "{}.", describe(outcome)).map_err(CliError::Output)?;
    }
    Ok(())
}

/// A recording can come from anyone, and a terminal obeys control characters.
pub(crate) fn printable(text: &str) -> String {
    text.chars().map(|char| if char.is_control() { char::REPLACEMENT_CHARACTER } else { char }).collect()
}

pub(crate) fn info(options: &Info) -> Result<(), CliError> {
    let recording = open(&options.recording)?;
    let meta = recording.meta();
    let events: u64 = recording.segments().map(|segment| segment.events).sum();
    let mut lines = vec![
        ("program", meta.name.clone()),
        ("arguments", meta.arguments.get(1..).unwrap_or_default().join(" ")),
        // The values can be secret, so only the names are shown.
        ("environment", meta.environment.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>().join(" ")),
        ("directories", meta.directories.join(" ")),
        ("outcome", recording.outcome().map_or("unknown".to_owned(), describe)),
        ("instructions", recording.end().to_string()),
        ("host calls", events.to_string()),
        ("segments", recording.len().to_string()),
        ("file size", recording.size().to_string()),
        ("module size", recording.module_bytes().len().to_string()),
    ];
    if let Some(last) = recording.segments().next_back() {
        lines.push(("last state", last.hash.to_string()));
    }
    let mut out = io::stdout().lock();
    for (name, value) in lines {
        writeln!(out, "{name:13} {}", printable(&value)).map_err(CliError::Output)?;
    }
    Ok(())
}
