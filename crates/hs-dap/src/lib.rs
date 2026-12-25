//! Shows a recording in an editor through the Debug Adapter Protocol.
//!
//! The session begins at the end of the recording, where the program failed.
//! From there every step and run also exists backwards. A data breakpoint and
//! a run backwards answer who wrote a value.

mod debug;
mod wire;

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use hs_query::Cancel;
use hs_session::{Session, Sources};
use serde::Deserialize;
use serde_json::{Value, json};

use debug::Debug;
use wire::{Output, Request, read};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Launch {
    /// The recording
    recording: PathBuf,
    /// Folders with the source files
    #[serde(default)]
    sources: Vec<PathBuf>,
}

/// A request with the flag that ends its work.
struct Received {
    request: Request,
    cancel: Cancel,
}

/// Talks to an editor until it closes the connection.
///
/// # Errors
///
/// Returns an error if the connection breaks or the editor sends something
/// that is no message.
pub fn run(input: impl BufRead + Send + 'static, output: impl Write) -> io::Result<()> {
    let requests = receive(input)?;
    let mut output = Output::new(output);
    while let Some(Received { request, .. }) = next(&requests)? {
        match request.command.as_str() {
            "initialize" => output.respond(&request, Ok(capabilities()))?,
            "launch" => match open(&request.arguments) {
                Ok(session) => {
                    output.respond(&request, Ok(json!({})))?;
                    output.event("initialized", json!({}))?;
                    return debug(&session, &requests, output);
                }
                Err(text) => output.respond(&request, Err(text))?,
            },
            "disconnect" => return output.respond(&request, Ok(json!({}))),
            _ => output.respond(&request, Err("no recording is open".to_owned()))?,
        }
    }
    Ok(())
}

fn debug(
    session: &Session,
    requests: &Receiver<io::Result<Received>>,
    mut output: Output<impl Write>,
) -> io::Result<()> {
    let mut debug = Debug::new(session);
    while let Some(Received { request, cancel }) = next(requests)? {
        if debug::moves(&request.command) {
            // The editor shows that the program runs until it hears of a stop.
            output.respond(&request, Ok(json!({ "allThreadsContinued": true })))?;
            let stopped = debug.go(&request, &cancel);
            output.event("stopped", stopped)?;
            continue;
        }
        match request.command.as_str() {
            "configurationDone" => {
                output.respond(&request, Ok(json!({})))?;
                output.event("stopped", debug.arrived())?;
            }
            // The run has ended already, because the reader cancelled it.
            "pause" => output.respond(&request, Ok(json!({})))?,
            "disconnect" => return output.respond(&request, Ok(json!({}))),
            _ => {
                let result = debug.answer(&request);
                output.respond(&request, result)?;
            }
        }
    }
    Ok(())
}

fn next(requests: &Receiver<io::Result<Received>>) -> io::Result<Option<Received>> {
    requests.recv().ok().transpose()
}

/// Reads on another thread, so that a request can end the work of an earlier
/// one.
fn receive(mut input: impl BufRead + Send + 'static) -> io::Result<Receiver<io::Result<Received>>> {
    let (send, requests) = channel();
    let last = Arc::new(Mutex::new(Cancel::default()));
    thread::Builder::new().name("editor".to_owned()).spawn(move || {
        while let Some(request) = read(&mut input).transpose() {
            let received = request.map(|request| {
                let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
                let cancel = Cancel::default();
                if matches!(request.command.as_str(), "pause" | "disconnect") {
                    last.cancel();
                } else if debug::moves(&request.command) {
                    *last = cancel.clone();
                }
                Received { request, cancel }
            });
            let ends = received.is_err();
            if send.send(received).is_err() || ends {
                break;
            }
        }
    })?;
    Ok(requests)
}

fn open(arguments: &Value) -> Result<Session, String> {
    let launch = Launch::deserialize(arguments)
        .map_err(|error| format!("the launch configuration is wrong: {error}"))?;
    let path = launch.recording.display().to_string();
    Session::open(&launch.recording, Sources::new(launch.sources)).map_err(|error| format!("{path}: {error}"))
}

fn capabilities() -> Value {
    json!({
        "supportsConfigurationDoneRequest": true,
        "supportsStepBack": true,
        "supportsSteppingGranularity": true,
        "supportsDataBreakpoints": true,
        "supportsEvaluateForHovers": true,
        "supportsExceptionInfoRequest": true,
        "supportsDelayedStackTraceLoading": true,
    })
}
