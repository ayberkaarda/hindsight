//! Reads a recording. The file can be damaged or made by an attacker, so
//! everything in it is checked before it is used.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use hs_vm::{ENGINE_VERSION, Limits, Module, ModuleError, WASM_PAGE};

use crate::chunk::{self, CHUNK_HEADER, FORMAT_VERSION, HEADER, Kind, MAGIC};
use crate::program::{Program, StartError};
use crate::record::LARGEST_EVENTS;
use crate::writer::LONGEST_CHAIN;
use crate::{Event, Meta, Outcome, PAGE, PageRuns, SavedState, Segment};

/// Why a file cannot be opened at all.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// The file could not be read.
    #[error("the file could not be read")]
    Io(#[from] io::Error),
    /// The file is something else.
    #[error("this is not a recording")]
    NotARecording,
    /// The file has another version of the format.
    #[error(
        "the recording has format version {found}, this program reads version {FORMAT_VERSION}. \
         The file was not changed"
    )]
    FormatVersion {
        /// Version of the file
        found: u32,
    },
    /// The file was made by a machine that counts ticks in another way.
    #[error(
        "the recording was made by engine version {found}, this program has version {ENGINE_VERSION}. \
         The file was not changed"
    )]
    EngineVersion {
        /// Version of the machine that made the file
        found: u32,
    },
    /// The beginning is damaged, so nothing can be shown.
    #[error("the recording is damaged at offset {offset:#x}: {reason}")]
    Damaged {
        /// Where the damaged part begins
        offset: u64,
        /// What is wrong
        reason: &'static str,
    },
    /// The module in the recording was refused.
    #[error("the module in the recording cannot be used")]
    Module(#[from] ModuleError),
    /// The module in the recording does not start.
    #[error("the program in the recording cannot be started")]
    Start(#[from] StartError),
}

/// The file is readable up to this place only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Damage {
    /// Where the unusable part begins
    pub offset: u64,
    /// What is wrong
    pub reason: &'static str,
}

#[derive(Debug, Clone, Copy)]
struct Place {
    kind: Kind,
    offset: u64,
    length: u64,
    checksum: [u8; 16],
}

#[derive(Debug)]
struct Entry {
    segment: Segment,
    events: Place,
    snapshot: Place,
}

/// An open recording. It holds the index; events and pages are read when they
/// are needed.
#[derive(Debug)]
pub struct Recording {
    file: Mutex<File>,
    size: u64,
    meta: Meta,
    initial: Program,
    module_bytes: Vec<u8>,
    entries: Vec<Entry>,
    outcome: Option<Outcome>,
    damage: Option<Damage>,
}

/// The state at the end of a segment. Its pages are the ones that changed
/// since the snapshot before, or all pages that are not zero.
#[derive(Debug)]
pub struct Snapshot {
    /// The state without memory
    pub state: SavedState,
    pages: Vec<PageRuns>,
    content: Vec<u8>,
    /// Where the pages begin in `content`
    first: usize,
}

impl Snapshot {
    /// The saved pages with the number of their memory, ascending.
    pub fn pages(&self) -> impl Iterator<Item = (usize, u32, &[u8])> {
        let places = self
            .pages
            .iter()
            .enumerate()
            .flat_map(|(memory, runs)| runs.pages().map(move |page| (memory, page)));
        places
            .zip(self.content[self.first..].as_chunks::<PAGE>().0)
            .map(|((memory, page), bytes)| (memory, page, &bytes[..]))
    }
}

/// The events of a segment, decoded one after the other.
#[derive(Debug, Clone, Default)]
pub(crate) struct Events {
    bytes: Vec<u8>,
    position: usize,
    /// Number of events read so far
    pub taken: u64,
}

impl Events {
    pub fn next(&mut self) -> Option<Result<Event, postcard::Error>> {
        let rest = self.bytes.get(self.position..).filter(|rest| !rest.is_empty())?;
        Some(postcard::take_from_bytes(rest).map(|(event, rest)| {
            self.position = self.bytes.len() - rest.len();
            self.taken += 1;
            event
        }))
    }

    pub fn is_empty(&self) -> bool {
        self.position >= self.bytes.len()
    }
}

const DAMAGED: &str = "a part cannot be decoded";

impl Recording {
    /// Opens a file for reading and checks all of it.
    ///
    /// A damaged or incomplete file opens up to its last complete segment;
    /// see [`Self::damage`].
    ///
    /// # Errors
    ///
    /// Returns [`OpenError`] if nothing of the recording can be used.
    pub fn open(path: &Path) -> Result<Self, OpenError> {
        Self::read(File::open(path)?)
    }

    fn read(mut file: File) -> Result<Self, OpenError> {
        let size = file.metadata()?.len();
        let mut reader = BufReader::with_capacity(1 << 20, &mut file);
        let mut header = [0; HEADER as usize];
        if size < HEADER {
            return Err(OpenError::NotARecording);
        }
        reader.read_exact(&mut header)?;
        let number =
            |at: usize| u32::from_le_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]]);
        if header[..8] != MAGIC {
            return Err(OpenError::NotARecording);
        }
        if number(8) != FORMAT_VERSION {
            return Err(OpenError::FormatVersion { found: number(8) });
        }
        if number(12) != ENGINE_VERSION {
            return Err(OpenError::EngineVersion { found: number(12) });
        }

        let mut scan = Scan { reader, offset: HEADER, size };
        let damaged = |damage: Damage| OpenError::Damaged { offset: damage.offset, reason: damage.reason };
        let broken = |place: Place, reason| OpenError::Damaged { offset: place.offset, reason };
        let (place, content) = scan.expect(Kind::Meta)?.map_err(damaged)?;
        let meta: Meta = postcard::from_bytes(&content).map_err(|_| broken(place, DAMAGED))?;
        if !within_limits(meta.limits) {
            return Err(broken(place, "the limits are higher than this program allows"));
        }
        let (place, content) = scan.expect(Kind::Module)?.map_err(damaged)?;
        let module_bytes = chunk::expand(&content, LARGEST_MODULE)
            .map_err(|_| broken(place, "the module cannot be expanded"))?;
        let initial = Program::new(Arc::new(Module::new(&module_bytes)?), meta.limits)?;

        let mut entries = Vec::new();
        let mut outcome = None;
        let damage = scan.segments(&initial, meta.limits, &mut entries, &mut outcome)?;
        drop(scan);
        Ok(Self { file: Mutex::new(file), size, meta, initial, module_bytes, entries, outcome, damage })
    }

    /// How the program was started.
    #[must_use]
    pub fn meta(&self) -> &Meta {
        &self.meta
    }

    /// The module.
    #[must_use]
    pub fn module(&self) -> &Arc<Module> {
        self.initial.module()
    }

    /// The module file.
    #[must_use]
    pub fn module_bytes(&self) -> &[u8] {
        &self.module_bytes
    }

    /// The program at tick 0.
    #[must_use]
    pub fn initial(&self) -> &Program {
        &self.initial
    }

    /// Size of the file in bytes.
    #[must_use]
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The last tick that can be reached.
    #[must_use]
    pub fn end(&self) -> u64 {
        self.entries.last().map_or(0, |entry| entry.segment.end)
    }

    /// Number of segments.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no segment is complete.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// A segment by number.
    #[must_use]
    pub fn segment(&self, index: usize) -> Option<&Segment> {
        self.entries.get(index).map(|entry| &entry.segment)
    }

    /// All segments, first one first.
    pub fn segments(&self) -> impl DoubleEndedIterator<Item = &Segment> {
        self.entries.iter().map(|entry| &entry.segment)
    }

    /// How the program ended. Nothing if the end of the recording is missing.
    #[must_use]
    pub fn outcome(&self) -> Option<Outcome> {
        self.outcome
    }

    /// What is wrong with the file, if it could not be read to its end.
    #[must_use]
    pub fn damage(&self) -> Option<Damage> {
        self.damage
    }

    /// Reads the snapshot at the end of a segment.
    ///
    /// # Errors
    ///
    /// Returns an error if there is no such segment or the file has changed
    /// or cannot be decoded.
    pub fn snapshot(&self, index: usize) -> io::Result<Snapshot> {
        let entry = self.entries.get(index).ok_or_else(|| invalid("there is no such segment"))?;
        let limits = self.meta.limits;
        // A number takes at most ten bytes.
        let mut head = (1 << 24) + u64::from(limits.stack_slots) * 10;
        if !self.initial.state().machine.tables.is_empty() {
            head += u64::from(limits.table_entries) * 10;
        }
        let content = chunk::expand(&self.load(entry.snapshot)?, head + pages_size(&entry.segment))?;
        let (length, rest) = content.split_first_chunk().ok_or_else(|| invalid(DAMAGED))?;
        let length = u64::from_le_bytes(*length);
        if length > head {
            return Err(invalid(DAMAGED));
        }
        let encoded = rest.get(..length as usize).ok_or_else(|| invalid(DAMAGED))?;
        let (state, pages): (SavedState, Vec<PageRuns>) =
            postcard::from_bytes(encoded).map_err(|_| invalid(DAMAGED))?;
        let sizes = &state.machine.memory_pages;
        let fits = *sizes == entry.segment.memory_pages
            && sizes.len() == pages.len()
            && sizes.iter().zip(&pages).all(|(size, runs)| {
                size.checked_mul((WASM_PAGE / PAGE) as u32).is_some_and(|size| runs.is_valid(size))
            });
        let first = 8 + length as usize;
        if !fits
            || state.machine.tick != entry.segment.end
            || pages.iter().map(|runs| runs.len() as u64 * PAGE as u64).sum::<u64>()
                != (content.len() - first) as u64
        {
            return Err(invalid("a snapshot does not fit its segment"));
        }
        Ok(Snapshot { state, pages, content, first })
    }

    pub(crate) fn events(&self, index: usize) -> io::Result<Events> {
        let entry = self.entries.get(index).ok_or_else(|| invalid("there is no such segment"))?;
        let bytes = chunk::expand(&self.load(entry.events)?, LARGEST_EVENTS)?;
        Ok(Events { bytes, position: 0, taken: 0 })
    }

    fn load(&self, place: Place) -> io::Result<Vec<u8>> {
        let mut content = vec![0; place.length as usize];
        {
            let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
            file.seek(SeekFrom::Start(place.offset + CHUNK_HEADER))?;
            file.read_exact(&mut content)?;
        }
        if !is_intact(place, chunk::checksum(place.kind.tag(), &content)) {
            return Err(invalid("the file has changed since it was opened"));
        }
        Ok(content)
    }
}

/// Most bytes of the pages in the snapshot at the end of a segment.
pub(crate) fn pages_size(segment: &Segment) -> u64 {
    if segment.complete {
        segment.memory_pages.iter().map(|size| u64::from(*size) * WASM_PAGE as u64).sum()
    } else {
        // Only written pages can have changed.
        segment.written.iter().map(|runs| runs.len() as u64 * PAGE as u64).sum()
    }
}

/// Largest module file.
pub(crate) const LARGEST_MODULE: u64 = 1 << 27;

/// A file must not make this program use more than a new recording would.
pub(crate) fn within_limits(limits: Limits) -> bool {
    let most = Limits::default();
    limits.memory_pages <= most.memory_pages
        && limits.table_entries <= most.table_entries
        && limits.stack_slots <= most.stack_slots
        && limits.call_depth <= most.call_depth
}

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

/// A fuzzer cannot guess checksums, so they are not compared while fuzzing.
fn is_intact(place: Place, found: [u8; 16]) -> bool {
    cfg!(fuzzing) || found == place.checksum
}

struct Scan<R> {
    reader: R,
    offset: u64,
    size: u64,
}

type Part = (Place, Vec<u8>);

impl<R: Read> Scan<R> {
    /// Reads the next chunk. The content of large chunks is only checked.
    fn next(&mut self) -> io::Result<Result<Part, Damage>> {
        let offset = self.offset;
        let damage = |reason| Ok(Err(Damage { offset, reason }));
        let left = self.size - offset;
        if left < CHUNK_HEADER {
            return damage("the file ends too early");
        }
        let (mut tag, mut length, mut checksum) = ([0; 4], [0; 8], [0; 16]);
        self.reader.read_exact(&mut tag)?;
        self.reader.read_exact(&mut length)?;
        self.reader.read_exact(&mut checksum)?;
        let length = u64::from_le_bytes(length);
        let Some(kind) = Kind::from_tag(tag) else { return damage("unknown data") };
        if length > left - CHUNK_HEADER {
            return damage("the file ends too early");
        }
        let place = Place { kind, offset, length, checksum };
        let keep = !matches!(kind, Kind::Events | Kind::Snapshot);
        let mut content = Vec::new();
        let mut hasher = blake3::Hasher::new();
        hasher.update(&tag);
        let mut buffer = vec![0; 1 << 16];
        let mut rest = length;
        while rest > 0 {
            let part = &mut buffer[..rest.min(1 << 16) as usize];
            self.reader.read_exact(part)?;
            hasher.update(part);
            if keep {
                content.extend_from_slice(part);
            }
            rest -= part.len() as u64;
        }
        let mut found = [0; 16];
        found.copy_from_slice(&hasher.finalize().as_bytes()[..16]);
        if !is_intact(place, found) {
            return damage("the checksum is wrong");
        }
        self.offset += CHUNK_HEADER + length;
        Ok(Ok((place, content)))
    }

    fn expect(&mut self, kind: Kind) -> io::Result<Result<Part, Damage>> {
        Ok(self.next()?.and_then(|part| {
            if part.0.kind == kind {
                Ok(part)
            } else {
                Err(Damage { offset: part.0.offset, reason: "a part is missing" })
            }
        }))
    }

    /// Reads up to the end or to the first damaged place.
    fn segments(
        &mut self,
        initial: &Program,
        limits: Limits,
        entries: &mut Vec<Entry>,
        outcome: &mut Option<Outcome>,
    ) -> io::Result<Option<Damage>> {
        let memories = initial.machine.store.memories();
        let mut end = 0;
        let mut chain = 0;
        // Where the segment begins that is being read
        let mut offset = self.offset;
        let damage = |offset, reason| Ok(Some(Damage { offset, reason }));
        loop {
            if self.offset == self.size {
                return damage(offset, "the end of the recording is missing");
            }
            let first = match self.next()? {
                Ok(part) => part,
                Err(found) => return Ok(Some(found)),
            };
            if first.0.kind == Kind::Outcome {
                let Ok(found) = postcard::from_bytes(&first.1) else { return damage(offset, DAMAGED) };
                *outcome = Some(found);
                if self.offset < self.size {
                    return damage(self.offset, "there is data behind the end");
                }
                return Ok(None);
            }
            let (events, snapshot, content) = {
                let snapshot = match self.expect(Kind::Snapshot)? {
                    Ok(part) => part,
                    Err(found) => return Ok(Some(found)),
                };
                let segment = match self.expect(Kind::Segment)? {
                    Ok(part) => part,
                    Err(found) => return Ok(Some(found)),
                };
                (first.0, snapshot.0, segment.1)
            };
            let Ok(segment) = postcard::from_bytes::<Segment>(&content) else {
                return damage(offset, DAMAGED);
            };
            let fits = events.kind == Kind::Events
                && segment.start == end
                && segment.end >= segment.start
                && segment.written.len() == memories
                && segment.memory_pages.len() == memories
                && segment.memory_pages.iter().map(|size| u64::from(*size)).sum::<u64>()
                    <= u64::from(limits.memory_pages)
                && segment
                    .written
                    .iter()
                    .zip(&segment.memory_pages)
                    .all(|(runs, size)| runs.is_valid(size * (WASM_PAGE / PAGE) as u32));
            if !fits {
                return damage(offset, "a segment does not follow the one before");
            }
            chain = if segment.complete { 0 } else { chain + 1 };
            if chain > LONGEST_CHAIN {
                return damage(offset, "a complete snapshot is missing");
            }
            end = segment.end;
            offset = self.offset;
            entries.push(Entry { segment, events, snapshot });
        }
    }
}
