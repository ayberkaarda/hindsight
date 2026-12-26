//! Reads a recording. The file can be damaged or made by an attacker, so
//! everything in it is checked before it is used.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, PoisonError};

use hs_vm::{ENGINE_VERSION, Limits, Module, ModuleError, WASM_PAGE};

use crate::chunk::{self, CHUNK_HEADER, FORMAT_VERSION, HEADER, Kind, MAGIC};
use crate::program::{Program, StartError};
use crate::record::LARGEST_EVENTS;
use crate::threads::parallel;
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
    pages: SavedPages,
}

impl Snapshot {
    /// The saved pages with the number of their memory, ascending.
    pub fn pages(&self) -> impl Iterator<Item = (usize, u32, &[u8])> {
        self.pages.iter()
    }
}

/// The pages of a snapshot.
#[derive(Debug)]
pub(crate) struct SavedPages {
    runs: Vec<PageRuns>,
    /// Whole pages, but the first part has `skip` other bytes before them.
    parts: Vec<Vec<u8>>,
    skip: usize,
}

impl SavedPages {
    pub fn iter(&self) -> impl Iterator<Item = (usize, u32, &[u8])> {
        let places = self
            .runs
            .iter()
            .enumerate()
            .flat_map(|(memory, runs)| runs.pages().map(move |page| (memory, page)));
        let skip = std::iter::once(self.skip).chain(std::iter::repeat(0));
        let bytes = self.parts.iter().zip(skip).flat_map(|(part, skip)| part[skip..].as_chunks::<PAGE>().0);
        places.zip(bytes).map(|((memory, page), bytes)| (memory, page, &bytes[..]))
    }
}

/// The events of a segment, decoded one after the other.
#[derive(Debug, Clone, Default)]
pub(crate) struct Events {
    /// Shared, because states are copied often
    bytes: Arc<Vec<u8>>,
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

    pub fn size(&self) -> usize {
        self.bytes.len()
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

    /// Replays without compiled code from now on. The results are the same.
    pub fn interpret(&mut self) {
        self.initial.interpret();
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
        let (state, pages) = self.snapshot_parts(index)?;
        let state: SavedState = postcard::from_bytes(&state).map_err(|_| invalid(DAMAGED))?;
        let segment = &self.entry(index)?.segment;
        if state.machine.memory_pages != segment.memory_pages || state.machine.tick != segment.end {
            return Err(invalid("a snapshot does not fit its segment"));
        }
        Ok(Snapshot { state, pages })
    }

    /// The encoded state and the pages of a snapshot. A long chain of
    /// snapshots needs only the pages of the earlier ones.
    pub(crate) fn snapshot_parts(&self, index: usize) -> io::Result<(Vec<u8>, SavedPages)> {
        let segment = &self.entry(index)?.segment;
        let sizes = segment.memory_pages.iter().map(|size| size * (WASM_PAGE / PAGE) as u32);
        // A number takes at most ten bytes, and two runs never touch.
        let most_state = state_size(&self.initial, self.meta.limits);
        let most_runs = 100 + sizes.clone().map(|size| u64::from(size) * 5 + 20).sum::<u64>();
        let limit = 16 + most_state + most_runs + pages_size(segment);
        let place = self.entry(index)?.snapshot;
        let content = self.read_chunk(place)?;
        let cuts = chunk::cut(&content)?;
        let total = AtomicU64::new(0);
        // The first piece of work is the checksum.
        let parts = parallel(cuts.len() + 1, |number| match number.checked_sub(1) {
            None => check(place, &content).map(|()| Vec::new()),
            Some(number) => chunk::expand_part(cuts[number], &total, limit),
        });
        let mut parts = parts.into_iter().collect::<Result<Vec<_>, _>>()?;
        parts.remove(0);
        let head = parts.first().map_or(&[][..], Vec::as_slice);

        let damaged = || invalid(DAMAGED);
        let (lengths, rest) = head.as_chunks::<8>().0.split_first_chunk::<2>().ok_or_else(damaged)?;
        let _ = rest;
        let [state, runs] = lengths.map(u64::from_le_bytes);
        if state > most_state || runs > most_runs {
            return Err(damaged());
        }
        let (state, runs) = (16..16 + state as usize, 16 + state as usize..16 + (state + runs) as usize);
        let first = runs.end;
        let runs = head.get(runs).ok_or_else(damaged)?;
        let runs: Vec<PageRuns> = postcard::from_bytes(runs).map_err(|_| damaged())?;
        let fits = runs.len() == segment.memory_pages.len()
            && sizes.zip(&runs).all(|(size, runs)| runs.is_valid(size))
            && runs.iter().map(|runs| runs.len() as u64 * PAGE as u64).sum::<u64>()
                == parts.iter().map(|part| part.len() as u64).sum::<u64>() - first as u64
            // Each frame has whole pages.
            && (head.len() - first).is_multiple_of(PAGE)
            && parts.iter().skip(1).all(|part| part.len().is_multiple_of(PAGE));
        if !fits {
            return Err(invalid("a snapshot does not fit its segment"));
        }
        let state = head[state].to_vec();
        Ok((state, SavedPages { runs, parts, skip: first }))
    }

    fn entry(&self, index: usize) -> io::Result<&Entry> {
        self.entries.get(index).ok_or_else(|| invalid("there is no such segment"))
    }

    pub(crate) fn events(&self, index: usize) -> io::Result<Events> {
        let entry = self.entries.get(index).ok_or_else(|| invalid("there is no such segment"))?;
        let bytes = chunk::expand(&self.load(entry.events)?, LARGEST_EVENTS)?;
        Ok(Events { bytes: Arc::new(bytes), position: 0, taken: 0 })
    }

    fn load(&self, place: Place) -> io::Result<Vec<u8>> {
        let content = self.read_chunk(place)?;
        check(place, &content)?;
        Ok(content)
    }

    fn read_chunk(&self, place: Place) -> io::Result<Vec<u8>> {
        let mut content = vec![0; place.length as usize];
        {
            let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
            file.seek(SeekFrom::Start(place.offset + CHUNK_HEADER))?;
            file.read_exact(&mut content)?;
        }
        Ok(content)
    }
}

fn check(place: Place, content: &[u8]) -> io::Result<()> {
    if is_intact(place, chunk::checksum(place.kind.tag(), &[content])) {
        Ok(())
    } else {
        Err(invalid("the file has changed since it was opened"))
    }
}

/// Most bytes of an encoded state.
fn state_size(initial: &Program, limits: Limits) -> u64 {
    let state = initial.state().machine;
    let flags = state.dropped_data.iter().chain(&state.dropped_elements);
    let mut size = (1 << 16)
        + u64::from(limits.stack_slots) * 10
        + u64::from(limits.call_depth) * 15
        + state.globals.len() as u64 * 10
        + flags.map(|flags| flags.len() as u64 + 10).sum::<u64>();
    if !state.tables.is_empty() {
        size += u64::from(limits.table_entries) * 10;
    }
    size
}

/// The clock of a real run never gets here, sums of ticks cannot overflow, and
/// JavaScript can tell all of them apart.
const LAST_TICK: u64 = 1 << 53;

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
                && (segment.start..=LAST_TICK).contains(&segment.end)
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
