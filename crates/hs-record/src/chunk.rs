//! The outer layer of the file: a header, then chunks with a checksum.

use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};

use hs_vm::ENGINE_VERSION;

/// First bytes of the file. As in PNG, they reveal a transfer that changed
/// line ends or cleared the highest bit.
pub(crate) const MAGIC: [u8; 8] = *b"\x89HSR\r\n\x1a\n";
/// Version of the file format.
pub(crate) const FORMAT_VERSION: u32 = 1;
/// Length of the magic bytes and both versions.
pub(crate) const HEADER: u64 = 16;
/// Kind, length and checksum in front of the content of a chunk.
pub(crate) const CHUNK_HEADER: u64 = 4 + 8 + 16;

/// What a chunk contains.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// How the program was started
    Meta,
    /// The module file
    Module,
    /// The events of a segment
    Events,
    /// The state at the end of a segment
    Snapshot,
    /// The description of a segment. It completes the segment.
    Segment,
    /// How the program ended
    Outcome,
}

const KINDS: [(Kind, [u8; 4]); 6] = [
    (Kind::Meta, *b"META"),
    (Kind::Module, *b"MODL"),
    (Kind::Events, *b"EVNT"),
    (Kind::Snapshot, *b"SNAP"),
    (Kind::Segment, *b"SEGM"),
    (Kind::Outcome, *b"DONE"),
];

impl Kind {
    pub fn from_tag(tag: [u8; 4]) -> Option<Self> {
        KINDS.iter().find(|(_, known)| *known == tag).map(|(kind, _)| *kind)
    }

    pub fn tag(self) -> [u8; 4] {
        KINDS.iter().find(|(kind, _)| *kind == self).map_or([0; 4], |(_, tag)| *tag)
    }
}

pub(crate) fn write_header(out: &mut impl Write) -> io::Result<()> {
    out.write_all(&MAGIC)?;
    out.write_all(&FORMAT_VERSION.to_le_bytes())?;
    out.write_all(&ENGINE_VERSION.to_le_bytes())
}

/// Writes a chunk and returns its length in the file.
pub(crate) fn write_chunk(out: &mut impl Write, kind: Kind, content: &[u8]) -> io::Result<u64> {
    write_parts(out, kind, &[content])
}

/// The same for content in several parts.
pub(crate) fn write_parts(out: &mut impl Write, kind: Kind, parts: &[impl AsRef<[u8]>]) -> io::Result<u64> {
    let length = parts.iter().map(|part| part.as_ref().len() as u64).sum::<u64>();
    out.write_all(&kind.tag())?;
    out.write_all(&length.to_le_bytes())?;
    out.write_all(&checksum(kind.tag(), parts))?;
    for part in parts {
        out.write_all(part.as_ref())?;
    }
    Ok(CHUNK_HEADER + length)
}

/// The first half of a hash over kind and content. It finds damage; it does
/// not prove who wrote the file.
pub(crate) fn checksum(tag: [u8; 4], parts: &[impl AsRef<[u8]>]) -> [u8; 16] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&tag);
    for part in parts {
        hasher.update(part.as_ref());
    }
    let hash = hasher.finalize();
    let mut half = [0; 16];
    half.copy_from_slice(&hash.as_bytes()[..16]);
    half
}

pub(crate) fn compress(parts: &[&[u8]]) -> io::Result<Vec<u8>> {
    let mut encoder = zstd::Encoder::new(Vec::new(), 1)?;
    for part in parts {
        encoder.write_all(part)?;
    }
    encoder.finish()
}

/// Expands compressed content. A few bytes can expand to a huge size, so the
/// caller says how much it can be at most.
pub(crate) fn expand(content: &[u8], limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    zstd::Decoder::with_buffer(content)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("the content is larger than it can be"));
    }
    Ok(bytes)
}

/// Pages in one frame of a snapshot. Frames do not depend on each other, so
/// they are compressed and expanded on several threads.
pub(crate) const FRAME_PAGES: usize = 1024;
/// Compressed bytes that are worth a thread
const WORTH: usize = 1 << 20;
/// Bytes that are expanded at once
const STEP: u64 = 1 << 18;

/// Cuts content into parts that can be expanded on their own. Each has whole
/// frames, and together they are the content.
pub(crate) fn cut(mut content: &[u8]) -> io::Result<Vec<&[u8]>> {
    let mut parts = Vec::new();
    while !content.is_empty() {
        let mut end = 0;
        while end < content.len().min(WORTH) {
            let frame = zstd::zstd_safe::find_frame_compressed_size(&content[end..])
                .map_err(|_| io::Error::other("a frame is damaged"))?;
            end = end.saturating_add(frame.max(1)).min(content.len());
        }
        let (part, rest) = content.split_at(end);
        parts.push(part);
        content = rest;
    }
    Ok(parts)
}

/// Expands a part. `total` counts the bytes of all parts, which can be `limit`
/// at most.
pub(crate) fn expand_part(part: &[u8], total: &AtomicU64, limit: u64) -> io::Result<Vec<u8>> {
    // Enough for a part that is hard to compress
    let mut bytes = Vec::with_capacity(limit.min(part.len() as u64 + (part.len() / 4) as u64) as usize);
    let mut decoder = zstd::Decoder::with_buffer(part)?;
    loop {
        let read = decoder.by_ref().take(STEP).read_to_end(&mut bytes)? as u64;
        if total.fetch_add(read, Ordering::Relaxed) + read > limit {
            return Err(io::Error::other("the content is larger than it can be"));
        }
        if read < STEP {
            return Ok(bytes);
        }
    }
}
