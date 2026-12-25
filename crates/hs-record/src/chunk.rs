//! The outer layer of the file: a header, then chunks with a checksum.

use std::io::{self, Read, Write};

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
    let length = content.len() as u64;
    out.write_all(&kind.tag())?;
    out.write_all(&length.to_le_bytes())?;
    out.write_all(&checksum(kind.tag(), content))?;
    out.write_all(content)?;
    Ok(CHUNK_HEADER + length)
}

/// The first half of a hash over kind and content. It finds damage; it does
/// not prove who wrote the file.
pub(crate) fn checksum(tag: [u8; 4], content: &[u8]) -> [u8; 16] {
    let hash = blake3::Hasher::new().update(&tag).update(content).finalize();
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
