//! What a recording contains.

use std::fmt;
use std::marker::PhantomData;

use hs_vm::{Limits, State, Trap};
use serde::de::{Deserializer, Error, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};

use crate::Hash;

/// Most arguments, variables or directories of a program
pub(crate) const MOST_TEXTS: usize = 1 << 20;
/// Most results of a function, as in the specification of WebAssembly for the
/// web
pub(crate) const MOST_RESULTS: usize = 1_000;
/// Most separate writes of one call
pub(crate) const MOST_WRITES: usize = 1 << 20;
/// Most memories of a program
const MOST_MEMORIES: usize = 1_000;

/// Reads a list that has at most `MOST` items. A byte in a file can become an
/// item of 24 bytes in memory, so the size of the file is no limit.
fn few<'de, D: Deserializer<'de>, T: Deserialize<'de>, const MOST: usize>(
    input: D,
) -> Result<Vec<T>, D::Error> {
    struct Items<T, const MOST: usize>(PhantomData<T>);

    impl<'de, T: Deserialize<'de>, const MOST: usize> Visitor<'de> for Items<T, MOST> {
        type Value = Vec<T>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "at most {MOST} items")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut input: A) -> Result<Self::Value, A::Error> {
            let mut items = Vec::new();
            while let Some(item) = input.next_element()? {
                if items.len() >= MOST {
                    return Err(A::Error::invalid_length(items.len() + 1, &self));
                }
                items.push(item);
            }
            Ok(items)
        }
    }

    input.deserialize_seq(Items::<T, MOST>(PhantomData))
}

/// How the program was started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meta {
    /// Name of the module file, without its folder
    pub name: String,
    /// Arguments of the program
    #[serde(deserialize_with = "few::<_, _, MOST_TEXTS>")]
    pub arguments: Vec<String>,
    /// Environment variables that the program could see
    #[serde(deserialize_with = "few::<_, _, MOST_TEXTS>")]
    pub environment: Vec<(String, String)>,
    /// Names of the directories that the program could see
    #[serde(deserialize_with = "few::<_, _, MOST_TEXTS>")]
    pub directories: Vec<String>,
    /// Limits of the machine
    pub limits: Limits,
}

/// How a program ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    /// The main function returned.
    Returned,
    /// The program asked to end with this code.
    Exited(u32),
    /// The program failed. The instruction at the last tick did not finish.
    Trapped(Trap),
    /// The recording was stopped from outside.
    Stopped,
}

/// Bytes that a call wrote into the memory of the program, in order.
///
/// All bytes are in one list. With one list for each write, a hostile file
/// could turn two bytes into an allocation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Writes {
    /// Address and length of each write
    #[serde(deserialize_with = "few::<_, _, MOST_WRITES>")]
    places: Vec<(u32, u32)>,
    bytes: Vec<u8>,
}

impl Writes {
    pub(crate) fn push(&mut self, address: u32, bytes: &[u8]) {
        self.places.push((address, bytes.len() as u32));
        self.bytes.extend_from_slice(bytes);
    }

    /// Number of writes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.places.len()
    }

    /// Whether nothing was written.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    /// Address and bytes of each write. In a damaged event the last ones can
    /// be missing.
    pub fn iter(&self) -> impl Iterator<Item = (u32, &[u8])> {
        let mut rest = self.bytes.as_slice();
        self.places.iter().map_while(move |(address, length)| {
            let (bytes, next) = rest.split_at_checked(*length as usize)?;
            rest = next;
            Some((*address, bytes))
        })
    }

    /// Whether the lengths fit the bytes.
    pub(crate) fn is_valid(&self) -> bool {
        self.places.iter().map(|(_, length)| u64::from(*length)).sum::<u64>() == self.bytes.len() as u64
    }
}

/// One call that left the machine, with everything it changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// The tick of the call
    pub tick: u64,
    /// Position of the called function in the imports of the module
    pub import: u32,
    /// Its results
    #[serde(deserialize_with = "few::<_, _, MOST_RESULTS>")]
    pub results: Vec<u64>,
    /// What it wrote into the memory
    pub writes: Writes,
}

/// The state of a program without the pages of its memory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedState {
    /// Which of the functions that run one after the other is running
    pub entry: u32,
    /// The state of the machine
    pub machine: State,
}

/// An ascending set of pages as pairs of first page and number of pages.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRuns(Vec<(u32, u32)>);

impl PageRuns {
    /// All pages of the set.
    pub fn pages(&self) -> impl Iterator<Item = u32> {
        self.0.iter().flat_map(|(first, count)| *first..*first + *count)
    }

    /// Number of pages.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.iter().map(|(_, count)| *count as usize).sum()
    }

    /// Whether there is no page.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether a page from `first` to `last` belongs to the set.
    #[must_use]
    pub fn touches(&self, first: u32, last: u32) -> bool {
        let next = self.0.partition_point(|(start, count)| start + (count - 1) < first);
        self.0.get(next).is_some_and(|(start, _)| *start <= last)
    }

    /// Whether the pairs are ascending, not empty and below `end`. A set from
    /// a file must pass this before it is used.
    pub(crate) fn is_valid(&self, end: u32) -> bool {
        let mut free = 0;
        self.0.iter().all(|(first, count)| {
            let valid = *first >= free && *count > 0;
            match first.checked_add(*count) {
                Some(next) if valid && next <= end => {
                    free = next;
                    true
                }
                _ => false,
            }
        })
    }
}

impl FromIterator<u32> for PageRuns {
    /// The pages must be ascending.
    fn from_iter<I: IntoIterator<Item = u32>>(pages: I) -> Self {
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for page in pages {
            match runs.last_mut() {
                Some((first, count)) if *first + *count == page => *count += 1,
                _ => runs.push((page, 1)),
            }
        }
        Self(runs)
    }
}

/// The part of a run between two snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    /// Tick of the snapshot before
    pub start: u64,
    /// Tick of the snapshot at the end
    pub end: u64,
    /// Number of events from `start` up to `end`
    pub events: u64,
    /// Number of pages of 64 KiB of each memory at the end
    #[serde(deserialize_with = "few::<_, _, MOST_MEMORIES>")]
    pub memory_pages: Vec<u32>,
    /// Pages written in this part, for each memory
    #[serde(deserialize_with = "few::<_, _, MOST_MEMORIES>")]
    pub written: Vec<PageRuns>,
    /// Whether the snapshot at the end holds the complete memory
    pub complete: bool,
    /// Hash of the state at the end
    pub hash: Hash,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_of_pages() {
        let runs: PageRuns = [1, 2, 3, 7, 9, 10].into_iter().collect();
        assert_eq!(runs.0, [(1, 3), (7, 1), (9, 2)]);
        assert_eq!(runs.pages().collect::<Vec<_>>(), [1, 2, 3, 7, 9, 10]);
        assert_eq!(runs.len(), 6);
        assert!(runs.is_valid(11) && !runs.is_valid(10));
        for (first, last, touches) in
            [(0, 0, false), (0, 1, true), (3, 6, true), (4, 6, false), (8, 8, false), (10, 20, true)]
        {
            assert_eq!(runs.touches(first, last), touches, "{first}..={last}");
        }
    }

    #[test]
    fn runs_from_a_damaged_file() {
        for wrong in [&[(3, 0)][..], &[(3, 2), (4, 1)], &[(u32::MAX, 2)], &[(5, 1), (1, 1)]] {
            assert!(!PageRuns(wrong.to_vec()).is_valid(u32::MAX), "{wrong:?}");
        }
    }
}
