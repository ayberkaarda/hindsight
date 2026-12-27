//! A recording as a debugger shows it. The command line, the web interface
//! and the debug adapter use the same answers from here.

mod ask;
mod calls;
mod internals;
mod names;
mod overview;
mod profile;
mod sources;
mod step;
mod variables;
mod view;

use std::path::{Path, PathBuf};

use hs_query::{Cancel, QueryError, Timeline};
use hs_record::{OpenError, Recording};
use hs_symbols::{PathError, Symbols};

pub use ask::{Direction, Subject};
pub use calls::{Call, calls};
pub use names::{describe, printable};
pub use sources::Sources;
pub use step::{Breakpoint, Step};
pub use view::*;

/// Why a question has no answer. The texts are for a terminal; the interface
/// has its own ones.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// The recording could not be used, or the question was cancelled.
    #[error(transparent)]
    Query(#[from] QueryError),
    /// The program was compiled without debug information.
    #[error("the program has no debug information. Compile it with `-g`")]
    NoSymbols,
    /// The function is not being executed.
    #[error("this does not exist at tick {0}")]
    NoFrame(u64),
    /// The path leads to nothing.
    #[error(transparent)]
    Path(#[from] PathError),
    /// The place may belong to another variable.
    #[error("it is not certain where {path} is at tick {tick}. Ask at a tick closer to its last use")]
    Uncertain {
        /// The variable
        path: String,
        /// The tick of the question
        tick: u64,
    },
    /// The place holds other fields, too.
    #[error(
        "{path} shares its bytes with other fields. Every write to one of them is found with \
         --memory {address:#x}:{length}"
    )]
    Shared {
        /// The variable
        path: String,
        /// First byte
        address: u32,
        /// Number of bytes
        length: u32,
    },
    /// The value is in several places, or nowhere.
    #[error("{path} is not stored in one place at tick {tick}")]
    NoPlace {
        /// The variable
        path: String,
        /// The tick of the question
        tick: u64,
    },
    /// The value is in a local or global of the module.
    #[error("this value is not in the memory")]
    NotInMemory,
    /// The write that was found belongs to something else.
    #[error(
        "this call of the function does not write {path} before this tick. Something else uses the \
         same place at tick {found}"
    )]
    NotWritten {
        /// The variable
        path: String,
        /// The tick of the write that was found
        found: u64,
    },
    /// The next write that was found belongs to something else.
    #[error(
        "nothing writes {path} after this tick as long as it is in this place. Something else uses \
         the same place at tick {found}"
    )]
    NotWrittenAgain {
        /// The variable
        path: String,
        /// The tick of the write that was found
        found: u64,
    },
    /// No source file fits.
    #[error("no source file of the program is called {0}")]
    NoFile(String),
    /// Several source files fit.
    #[error("{} source files are called {name}:{}", .files.len(), listed(.files))]
    ManyFiles {
        /// The name in the question
        name: String,
        /// The files
        files: Vec<String>,
    },
    /// A line without code.
    #[error("line {line} of {file} has no code. {}", nearest(.near))]
    NoCode {
        /// The file
        file: String,
        /// The line
        line: u32,
        /// The nearest lines before and after it
        near: Vec<u32>,
    },
    /// The address is outside of the memory.
    #[error("the memory has {0:#x} bytes at this tick")]
    OutsideMemory(u64),
    /// The source file cannot be shown.
    #[error("the source file {0} was not found")]
    NoSource(String),
}

fn listed(files: &[String]) -> String {
    files.iter().take(8).map(|file| format!("\n  {}", printable(file))).collect()
}

fn nearest(near: &[u32]) -> String {
    if near.is_empty() {
        return "The file has no code".to_owned();
    }
    let near: Vec<_> = near.iter().map(u32::to_string).collect();
    format!("The nearest lines with code: {}", near.join(" and "))
}

/// A recording with everything that does not depend on a tick.
#[derive(Debug)]
pub struct Session {
    /// As it was given to [`Session::open`]
    path: Option<PathBuf>,
    recording: Recording,
    symbols: Option<Symbols>,
    /// For each source file its place on this computer, if it is there
    places: Vec<Option<PathBuf>>,
}

impl Session {
    /// Reads the debug information of the program.
    #[must_use]
    pub fn new(recording: Recording, sources: &Sources) -> Self {
        let symbols = Symbols::new(recording.module_bytes()).unwrap_or_else(|error| {
            tracing::warn!(%error, "the debug information of the program is damaged");
            None
        });
        let files = symbols.as_ref().map(Symbols::files).unwrap_or_default();
        let lines = symbols.as_ref().map(Symbols::last_lines).unwrap_or_default();
        let places = sources.resolve(files, &lines);
        Self { path: None, recording, symbols, places }
    }

    /// Opens a file.
    ///
    /// # Errors
    ///
    /// Returns [`OpenError`] if it cannot be used at all.
    pub fn open(path: &Path, sources: &Sources) -> Result<Self, OpenError> {
        Ok(Self { path: Some(path.to_owned()), ..Self::new(Recording::open(path)?, sources) })
    }

    /// The recording.
    #[must_use]
    pub fn recording(&self) -> &Recording {
        &self.recording
    }

    /// The debug information, if the program has any.
    #[must_use]
    pub fn symbols(&self) -> Option<&Symbols> {
        self.symbols.as_ref()
    }

    /// The debug information.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError::NoSymbols`] if there is none.
    pub fn need_symbols(&self) -> Result<&Symbols, SessionError> {
        self.symbols.as_ref().ok_or(SessionError::NoSymbols)
    }

    /// Bytes of the memory at a tick. The range must be inside of it.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError`] if it is not, or there is no such tick.
    pub fn memory(
        &self,
        timeline: &mut Timeline<'_>,
        tick: u64,
        start: u32,
        length: u32,
        cancel: &Cancel,
    ) -> Result<MemoryView, SessionError> {
        let machine = &timeline.seek(tick, cancel)?.program.machine;
        let number = machine.store.memory_of(machine.instance());
        let memory = number.and_then(|number| machine.store.memory(number));
        let size = memory.map_or(0, |memory| memory.bytes().len() as u64);
        let bytes = memory.and_then(|memory| memory.slice(start, length).ok());
        let bytes = bytes.ok_or(SessionError::OutsideMemory(size))?;
        let bytes = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        Ok(MemoryView { size, start, bytes })
    }
}
