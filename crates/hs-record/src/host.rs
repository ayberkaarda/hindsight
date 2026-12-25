//! The connection between a recorded program and the functions outside of it.

use hs_vm::Memory;

use crate::Writes;

/// Functions that a program can import. The recorder calls them once; a replay
/// uses the recorded results instead.
pub trait Host {
    /// Calls the function at a position in the imports of the module.
    fn call(&mut self, import: u32, arguments: &[u64], guest: &mut Guest<'_>) -> Reply;
}

/// What a function outside the program answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// The function returns these values.
    Results(Vec<u64>),
    /// The program ends with this code.
    Exit(u32),
}

/// An address outside the memory of the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the address is outside the memory of the program")]
pub struct GuestFault;

/// The memory of the program during a call. Every write is recorded.
#[derive(Debug)]
pub struct Guest<'m> {
    pub(crate) memory: Option<&'m mut Memory>,
    pub(crate) writes: Writes,
}

impl<'m> Guest<'m> {
    /// A guest outside of a recording, to test a host.
    #[must_use]
    pub fn new(memory: Option<&'m mut Memory>) -> Self {
        Self { memory, writes: Writes::default() }
    }

    /// Bytes of the memory.
    ///
    /// # Errors
    ///
    /// Returns [`GuestFault`] if the range is not inside the memory.
    pub fn read(&self, address: u32, length: u32) -> Result<&[u8], GuestFault> {
        let memory = self.memory.as_ref().ok_or(GuestFault)?;
        memory.slice(address, length).map_err(|_| GuestFault)
    }

    /// Writes bytes into the memory.
    ///
    /// # Errors
    ///
    /// Returns [`GuestFault`] and writes nothing if the range is not inside
    /// the memory.
    pub fn write(&mut self, address: u32, bytes: &[u8]) -> Result<(), GuestFault> {
        let memory = self.memory.as_mut().ok_or(GuestFault)?;
        memory.write(address, bytes).map_err(|_| GuestFault)?;
        if !bytes.is_empty() {
            self.writes.push(address, bytes);
        }
        Ok(())
    }
}
