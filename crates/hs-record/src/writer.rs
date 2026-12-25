//! Hashes, compresses and writes segments on a second thread.

use std::io::{self, Write};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::JoinHandle;

use crate::chunk::{self, FRAME_PAGES, Kind};
use crate::hash::Pages;
use crate::record::RecordError;
use crate::threads::parallel;
use crate::{Hash, Outcome, PAGE, PageRuns, SavedState, Segment};

/// Segments that may wait. If the thread is slower than the program, the
/// program waits; nothing is dropped.
const WAITING: usize = 4;
/// A snapshot depends on at most this many earlier ones.
pub(crate) const LONGEST_CHAIN: usize = 32;

/// What the recorder hands over at each snapshot.
#[derive(Debug)]
pub(crate) struct Part {
    pub start: u64,
    pub events: Vec<u8>,
    pub event_count: u64,
    pub state: SavedState,
    /// For each memory the written pages and their bytes
    pub written: Vec<(PageRuns, Vec<u8>)>,
}

#[derive(Debug)]
enum Job {
    Part(Box<Part>),
    End(Outcome),
}

/// Result of the thread.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Written {
    pub bytes: u64,
    pub segments: u64,
    pub hash: Hash,
}

#[derive(Debug)]
pub(crate) struct Writer {
    jobs: SyncSender<Job>,
    thread: JoinHandle<Result<Written, RecordError>>,
}

impl Writer {
    /// `pages` are the memories at tick 0, `bytes` what is in the file already.
    pub fn start(out: impl Write + Send + 'static, pages: Pages, bytes: u64) -> io::Result<Self> {
        let (jobs, received) = sync_channel(WAITING);
        let encoder =
            Encoder { out, pages, bytes, segments: 0, chain: 0, chain_pages: 0, last: Hash([0; 32]) };
        let thread =
            std::thread::Builder::new().name("writer".to_owned()).spawn(move || encoder.work(&received))?;
        Ok(Self { jobs, thread })
    }

    /// Hands over a segment. Returns `false` if the thread has failed;
    /// [`Self::finish`] tells the reason.
    pub fn send(&self, part: Part) -> bool {
        self.jobs.send(Job::Part(Box::new(part))).is_ok()
    }

    pub fn finish(self, outcome: Option<Outcome>) -> Result<Written, RecordError> {
        if let Some(outcome) = outcome {
            // A failed thread has closed the channel. The error follows below.
            let _ = self.jobs.send(Job::End(outcome));
        }
        drop(self.jobs);
        self.thread.join().map_err(|_| RecordError::Writer)?
    }
}

struct Encoder<W> {
    out: W,
    /// The memories at the last snapshot
    pages: Pages,
    bytes: u64,
    segments: u64,
    /// Snapshots since the last complete one, and their pages
    chain: usize,
    chain_pages: usize,
    last: Hash,
}

impl<W: Write> Encoder<W> {
    fn work(mut self, jobs: &Receiver<Job>) -> Result<Written, RecordError> {
        for job in jobs {
            match job {
                Job::Part(part) => self.segment(&part)?,
                Job::End(outcome) => {
                    self.bytes += chunk::write_chunk(
                        &mut self.out,
                        Kind::Outcome,
                        &postcard::to_stdvec(&outcome).map_err(RecordError::Encode)?,
                    )?;
                }
            }
            // Whatever happens next, the file is readable up to here.
            self.out.flush()?;
        }
        Ok(Written { bytes: self.bytes, segments: self.segments, hash: self.last })
    }

    fn segment(&mut self, part: &Part) -> Result<(), RecordError> {
        let encode = RecordError::Encode;
        let mut changed: Vec<PageRuns> = Vec::new();
        for (memory, (runs, bytes)) in part.written.iter().enumerate() {
            let size = part.state.machine.memory_pages[memory] as usize * (hs_vm::WASM_PAGE / PAGE);
            self.pages.resize(memory, size);
            // A page that was written with the same bytes is in the dirty map
            // but not in the snapshot.
            let pages = runs.pages().zip(bytes.as_chunks::<PAGE>().0);
            changed.push(
                pages
                    .filter(|(page, bytes)| self.pages.set(memory, *page as usize, &bytes[..]))
                    .map(|(page, _)| page)
                    .collect(),
            );
        }
        let hash = self.pages.hash(&part.state).map_err(encode)?;

        // A chain of changes ends when it holds as many pages as a complete
        // snapshot would. So the file is at most about twice as large.
        self.chain += 1;
        self.chain_pages += changed.iter().map(PageRuns::len).sum::<usize>();
        let used: usize = (0..part.written.len()).map(|memory| self.pages.used(memory).count()).sum();
        let complete = self.chain > LONGEST_CHAIN || (self.chain > 4 && self.chain_pages >= used);
        if complete {
            changed = (0..part.written.len()).map(|memory| self.pages.used(memory).collect()).collect();
            (self.chain, self.chain_pages) = (0, 0);
        }

        let events = chunk::compress(&[&part.events])?;
        self.bytes += chunk::write_chunk(&mut self.out, Kind::Events, &events)?;
        let state = postcard::to_stdvec(&part.state).map_err(encode)?;
        let runs = postcard::to_stdvec(&changed).map_err(encode)?;
        let lengths = [state.len(), runs.len()].map(|length| (length as u64).to_le_bytes());
        let head: [&[u8]; 4] = [&lengths[0], &lengths[1], &state, &runs];
        let mut pages: Vec<&[u8]> = Vec::new();
        for (memory, runs) in changed.iter().enumerate() {
            pages.extend(runs.pages().map(|page| self.pages.page(memory, page)));
        }
        let frames: Vec<_> = std::iter::once(&head[..]).chain(pages.chunks(FRAME_PAGES)).collect();
        let frames = parallel(frames.len(), |number| chunk::compress(frames[number]));
        let frames = frames.into_iter().collect::<io::Result<Vec<_>>>()?;
        self.bytes += chunk::write_parts(&mut self.out, Kind::Snapshot, &frames)?;
        let segment = Segment {
            start: part.start,
            end: part.state.machine.tick,
            events: part.event_count,
            memory_pages: part.state.machine.memory_pages.clone(),
            written: part.written.iter().map(|(runs, _)| runs.clone()).collect(),
            complete,
            hash,
        };
        let segment = postcard::to_stdvec(&segment).map_err(encode)?;
        self.bytes += chunk::write_chunk(&mut self.out, Kind::Segment, &segment)?;
        self.segments += 1;
        self.last = hash;
        Ok(())
    }
}
