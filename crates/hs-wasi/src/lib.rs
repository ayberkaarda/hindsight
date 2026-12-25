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
        })
    }
}

/// What a replayed call wrote to an open file, with the number of the file.
/// Nothing if the call was something else or failed.
#[must_use]
pub fn written(call: &ReplayedCall<'_>) -> Option<(u32, Vec<u8>)> {
    if call.function()? != (MODULE, "fd_write") || call.event.results != [0] {
        return None;
    }
    let [file, buffers, count, _] = *call.arguments(4) else { return None };
    let list = call.memory(buffers as u32, (count as u32).checked_mul(8)?)?;
    // The last write of the call is the number of written bytes.
    let length = u32::from_le_bytes(call.event.writes.last()?.bytes.as_slice().try_into().ok()?);
    let mut bytes = Vec::new();
    for pair in list.as_chunks::<8>().0 {
        let [a, b, c, d, e, f, g, h] = *pair;
        let left = length - bytes.len() as u32;
        let part = u32::from_le_bytes([e, f, g, h]).min(left);
        bytes.extend(call.memory(u32::from_le_bytes([a, b, c, d]), part)?);
    }
    Some((file as u32, bytes))
}

impl Host for Wasi {
    fn call(&mut self, import: u32, arguments: &[u64], guest: &mut Guest<'_>) -> Reply {
        let function = self.imports[import as usize];
        self.execute(function, arguments, guest)
    }
}
