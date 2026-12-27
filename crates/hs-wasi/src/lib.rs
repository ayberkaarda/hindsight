//! WASI preview 1 functions for recorded programs.
//!
//! The program sees its arguments, the given environment variables, the
//! standard streams, the clock, random numbers and the given directories.
//! There are no sockets, no links and no processes.

mod errno;
mod files;
mod functions;
mod path;

use std::fmt;
use std::io::{self, Read, Write};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use hs_record::{Guest, Host, ReplayedCall, Reply};
use hs_vm::{ExternType, Module};

use files::Files;
use functions::Function;
pub use path::Directory;

/// Name under which programs import the functions.
pub const MODULE: &str = "wasi_snapshot_preview1";

/// What a program gets from outside.
pub struct Config {
    /// Arguments; the first one is the name of the program
    pub arguments: Vec<String>,
    /// Environment variables
    pub environment: Vec<(String, String)>,
    /// Directories that the program may read and change
    pub directories: Vec<Directory>,
    /// Standard input
    pub input: Box<dyn Read>,
    /// Standard output
    pub output: Box<dyn Write>,
    /// Standard error
    pub errors: Box<dyn Write>,
    /// For the three streams above, whether they are a terminal
    pub terminals: [bool; 3],
    /// Ends the waiting of the program when it becomes `true`
    pub stop: Option<&'static AtomicBool>,
}

impl Config {
    /// The standard streams of this process and nothing else.
    #[must_use]
    pub fn new(name: &str) -> Self {
        use std::io::IsTerminal;
        Self {
            arguments: vec![name.to_owned()],
            environment: Vec::new(),
            directories: Vec::new(),
            stop: None,
            terminals: [io::stdin().is_terminal(), io::stdout().is_terminal(), io::stderr().is_terminal()],
            input: Box::new(io::stdin()),
            output: Box::new(io::stdout()),
            errors: Box::new(io::stderr()),
        }
    }
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("arguments", &self.arguments)
            .field("environment", &self.environment)
            .field("directories", &self.directories)
            .finish_non_exhaustive()
    }
}

/// Why a program cannot use these functions.
#[derive(Debug, thiserror::Error)]
pub enum WasiError {
    /// The program needs functions that do not exist here.
    #[error("the program needs functions that are not supported: {}", .0.join(", "))]
    Unknown(Vec<String>),
    /// A directory cannot be used.
    #[error("the directory {path} cannot be used")]
    Directory {
        /// The directory
        path: String,
        /// The reason
        #[source]
        source: io::Error,
    },
    /// An argument or variable contains a zero byte.
    #[error("arguments and environment variables cannot contain a zero byte")]
    ZeroByte,
}

/// The functions with everything they work on.
pub struct Wasi {
    /// For each import of the module the function
    imports: Vec<Function>,
    /// Arguments and environment, each ends with a zero byte
    arguments: Vec<Vec<u8>>,
    environment: Vec<Vec<u8>>,
    files: Files,
    started: Instant,
    stop: Option<&'static AtomicBool>,
}

impl fmt::Debug for Wasi {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Wasi").finish_non_exhaustive()
    }
}

impl Wasi {
    /// Connects the imports of a module.
    ///
    /// # Errors
    ///
    /// Returns [`WasiError`] if an import is unknown or a directory does not
    /// exist.
    pub fn new(module: &Module, config: Config) -> Result<Self, WasiError> {
        let mut imports = Vec::new();
        let mut unknown = Vec::new();
        for import in module.imports() {
            let ExternType::Func(ty) = import.ty else {
                unknown.push(format!("{}.{}", import.module, import.name));
                continue;
            };
            let known = (import.module == MODULE).then_some(&import.name);
            match known.and_then(|name| Function::find(name, &module.types()[ty as usize])) {
                Some(function) => imports.push(function),
                None => unknown.push(format!("{}.{}", import.module, import.name)),
            }
        }
        if !unknown.is_empty() {
            return Err(WasiError::Unknown(unknown));
        }
        let ended = |text: String| {
            if text.contains('\0') { Err(WasiError::ZeroByte) } else { Ok((text + "\0").into_bytes()) }
        };
        Ok(Self {
            imports,
            arguments: config.arguments.into_iter().map(ended).collect::<Result<_, _>>()?,
            environment: config
                .environment
                .into_iter()
                .map(|(name, value)| ended(format!("{name}={value}")))
                .collect::<Result<_, _>>()?,
            files: Files::new(
                config.input,
                config.output,
                config.errors,
                config.terminals,
                config.directories,
            )?,
            started: Instant::now(),
            stop: config.stop,
        })
    }
}

/// A stream of the replayed program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    /// Standard output
    Output,
    /// Standard error
    Errors,
}

/// Finds what a replayed program writes to its standard streams.
#[derive(Debug)]
pub struct Streams {
    /// The numbers under which the streams are open. A program can close them
    /// and use the numbers for files.
    open: Vec<(u32, Stream)>,
}

impl Default for Streams {
    fn default() -> Self {
        Self { open: vec![(1, Stream::Output), (2, Stream::Errors)] }
    }
}

impl Streams {
    /// Must see every call of the replay, from its start. Returns what the
    /// call wrote to a stream.
    pub fn observe(&mut self, call: &ReplayedCall<'_>) -> Option<(Stream, Vec<u8>)> {
        let (module, name) = call.function()?;
        if module != MODULE || call.event.results != [0] {
            return None;
        }
        match name {
            "fd_close" => {
                let closed = *call.arguments(1).first()? as u32;
                self.open.retain(|(number, _)| *number != closed);
                None
            }
            "fd_renumber" => {
                let [from, to] = *call.arguments(2) else { return None };
                let (from, to) = (from as u32, to as u32);
                if from != to {
                    self.open.retain(|(number, _)| *number != to);
                    self.open.iter_mut().filter(|open| open.0 == from).for_each(|open| open.0 = to);
                }
                None
            }
            "fd_write" => {
                let [file, buffers, count, _] = *call.arguments(4) else { return None };
                let stream = self.open.iter().find(|(number, _)| u64::from(*number) == file)?.1;
                Some((stream, written(call, buffers as u32, count as u32)?))
            }
            _ => None,
        }
    }
}

/// The path that a replayed call opened, as the program wrote it.
#[must_use]
pub fn opened(call: &ReplayedCall<'_>) -> Option<String> {
    if call.function()? != (MODULE, "path_open") || call.event.results != [0] {
        return None;
    }
    let [_, _, path, length, ..] = *call.arguments(9) else { return None };
    let path = call.memory(path as u32, (length as u32).min(4096))?;
    Some(String::from_utf8_lossy(path).into_owned())
}

fn written(call: &ReplayedCall<'_>, buffers: u32, count: u32) -> Option<Vec<u8>> {
    let list = call.memory(buffers, count.checked_mul(8)?)?;
    // The last write of the call is the number of written bytes. In a file
    // made by an attacker it can be anything.
    let (_, length) = call.event.writes.iter().last()?;
    let length = u32::from_le_bytes(length.try_into().ok()?);
    if length as usize > functions::LARGEST_TRANSFER {
        return None;
    }
    let mut bytes = Vec::new();
    for pair in list.as_chunks::<8>().0 {
        let [a, b, c, d, e, f, g, h] = *pair;
        let left = length - bytes.len() as u32;
        let part = u32::from_le_bytes([e, f, g, h]).min(left);
        bytes.extend(call.memory(u32::from_le_bytes([a, b, c, d]), part)?);
    }
    Some(bytes)
}

impl Host for Wasi {
    fn call(&mut self, import: u32, arguments: &[u64], guest: &mut Guest<'_>) -> Reply {
        let function = self.imports[import as usize];
        self.execute(function, arguments, guest)
    }
}
