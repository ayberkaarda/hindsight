//! The hash of a state.
//!
//! Every page of memory has its own hash, so after a segment only the written
//! pages are read again.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{PAGE, SavedState};

/// A blake3 hash.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Hash(pub [u8; 32]);

impl fmt::Display for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// The memories of a program with a hash for each page.
#[derive(Debug, Clone)]
pub(crate) struct Pages {
    memories: Vec<Hashed>,
    zero: [u8; 32],
}

#[derive(Debug, Clone, Default)]
struct Hashed {
    bytes: Vec<u8>,
    hashes: Vec<[u8; 32]>,
}

impl Pages {
    /// Memories of size zero.
    pub fn new(memories: usize) -> Self {
        Self { memories: vec![Hashed::default(); memories], zero: *blake3::hash(&[0; PAGE]).as_bytes() }
    }

    /// Changes the number of pages of a memory. New pages are zero.
    pub fn resize(&mut self, memory: usize, pages: usize) {
        self.memories[memory].bytes.resize(pages * PAGE, 0);
        self.memories[memory].hashes.resize(pages, self.zero);
    }

    /// Sets every page to zero.
    pub fn clear(&mut self) {
        for memory in &mut self.memories {
            memory.bytes.fill(0);
            memory.hashes.fill(self.zero);
        }
    }

    /// Replaces a page and returns whether its bytes were different.
    pub fn set(&mut self, memory: usize, page: usize, bytes: &[u8]) -> bool {
        let memory = &mut self.memories[memory];
        let hash = *blake3::hash(bytes).as_bytes();
        if memory.hashes[page] == hash {
            return false;
        }
        memory.hashes[page] = hash;
        memory.bytes[page * PAGE..][..PAGE].copy_from_slice(bytes);
        true
    }

    pub fn page(&self, memory: usize, page: u32) -> &[u8] {
        &self.memories[memory].bytes[page as usize * PAGE..][..PAGE]
    }

    /// The pages of a memory that are not zero.
    pub fn used(&self, memory: usize) -> impl Iterator<Item = u32> {
        let hashes = self.memories[memory].hashes.iter().enumerate();
        hashes.filter(|(_, hash)| **hash != self.zero).map(|(page, _)| page as u32)
    }

    /// The hash of a state with these memories.
    pub fn hash(&self, state: &SavedState) -> Result<Hash, postcard::Error> {
        let mut hasher = blake3::Hasher::new_derive_key("hindsight 2026-12-25 machine state");
        // The state contains the size of each memory, so the parts cannot be
        // confused with each other.
        let state = postcard::to_stdvec(state)?;
        hasher.update(&(state.len() as u64).to_le_bytes()).update(&state);
        for memory in &self.memories {
            hasher.update(memory.hashes.as_flattened());
        }
        Ok(Hash(*hasher.finalize().as_bytes()))
    }
}
