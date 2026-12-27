//! Linear memory with a map of written pages.

use crate::Trap;
use crate::module::MemoryType;

/// Size of a WebAssembly page.
pub const WASM_PAGE: usize = 1 << 16;
/// Size of the pages in which changes are tracked and stored.
pub const TRACKED_PAGE: usize = 1 << 12;
/// Pages that 32-bit addresses can reach.
pub(crate) const MOST_PAGES: u32 = 1 << 16;
const SHIFT: u32 = TRACKED_PAGE.trailing_zeros();

/// The memory of a program.
#[derive(Debug, Clone, Default)]
pub struct Memory {
    bytes: Vec<u8>,
    /// One entry for each tracked page: 1 if it was written since the last
    /// call of [`Memory::clear_written`].
    written: Vec<u8>,
    maximum: Option<u32>,
}

impl Memory {
    /// A memory of the initial size.
    pub(crate) fn new(ty: MemoryType) -> Self {
        let size = ty.initial as usize * WASM_PAGE;
        Self { bytes: vec![0; size], written: vec![0; size >> SHIFT], maximum: ty.maximum }
    }

    /// The type that an import is compared with.
    pub(crate) fn ty(&self) -> MemoryType {
        MemoryType { initial: self.pages(), maximum: self.maximum }
    }

    /// The largest size that this memory can have.
    pub(crate) fn most_pages(&self) -> u32 {
        self.maximum.map_or(MOST_PAGES, |maximum| maximum.min(MOST_PAGES))
    }

    /// All bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The size in pages of 64 KiB.
    #[must_use]
    pub fn pages(&self) -> u32 {
        (self.bytes.len() / WASM_PAGE) as u32
    }

    /// Adds pages and returns the old size, or nothing if the memory would
    /// exceed its maximum or use more than the `free` pages.
    pub(crate) fn grow(&mut self, pages: u32, free: &mut u32) -> Option<u32> {
        let old = self.pages();
        let new = old.checked_add(pages)?;
        if new > self.most_pages() {
            return None;
        }
        *free = free.checked_sub(pages)?;
        self.set_pages(new);
        Some(old)
    }

    /// Changes the size. New pages are zero.
    pub(crate) fn set_pages(&mut self, pages: u32) {
        self.bytes.resize(pages as usize * WASM_PAGE, 0);
        self.written.resize(self.bytes.len() >> SHIFT, 0);
    }

    /// Sets all bytes to zero.
    pub fn clear(&mut self) {
        self.bytes.fill(0);
        self.written.fill(1);
    }

    /// Number of pages in which changes are tracked.
    #[must_use]
    pub fn tracked_pages(&self) -> u32 {
        self.written.len() as u32
    }

    /// The bytes of a tracked page.
    #[must_use]
    pub fn tracked_page(&self, page: u32) -> Option<&[u8; TRACKED_PAGE]> {
        self.bytes.get((page as usize) << SHIFT..)?.first_chunk()
    }

    /// Number of tracked pages written since the last call of
    /// [`Self::clear_written`].
    #[must_use]
    pub fn count_written(&self) -> usize {
        self.written.iter().map(|written| usize::from(*written)).sum()
    }

    /// The bytes and the map of written pages, for compiled code.
    pub(crate) fn parts(&mut self) -> (&mut [u8], &mut [u8]) {
        (&mut self.bytes, &mut self.written)
    }

    /// Direct access for the interpreter loop.
    #[inline(always)]
    pub(crate) fn view(&mut self) -> View<'_> {
        View { bytes: &mut self.bytes, written: &mut self.written }
    }

    /// The bytes from `start` on, if all of them exist.
    pub fn slice(&self, start: u32, length: u32) -> Result<&[u8], Trap> {
        let start = start as usize;
        self.bytes.get(start..start + length as usize).ok_or(Trap::MemoryOutOfBounds)
    }

    /// The same as [`Self::slice`], for writing. Marks the pages as written.
    pub(crate) fn slice_mut(&mut self, start: u32, length: u32) -> Result<&mut [u8], Trap> {
        let (start, length) = (start as usize, length as usize);
        let bytes = self.bytes.get_mut(start..start + length).ok_or(Trap::MemoryOutOfBounds)?;
        if length > 0 {
            self.written[start >> SHIFT..=(start + length - 1) >> SHIFT].fill(1);
        }
        Ok(bytes)
    }

    /// Writes bytes from outside the program, for example the result of a
    /// host function.
    ///
    /// # Errors
    ///
    /// Returns [`Trap::MemoryOutOfBounds`] and writes nothing if the range
    /// does not fit.
    pub fn write(&mut self, start: u32, bytes: &[u8]) -> Result<(), Trap> {
        let length = u32::try_from(bytes.len()).map_err(|_| Trap::MemoryOutOfBounds)?;
        self.slice_mut(start, length)?.copy_from_slice(bytes);
        Ok(())
    }

    pub(crate) fn copy_within(&mut self, to: u32, from: u32, length: u32) -> Result<(), Trap> {
        self.slice(from, length)?;
        self.slice_mut(to, length)?;
        let from = from as usize;
        self.bytes.copy_within(from..from + length as usize, to as usize);
        Ok(())
    }

    /// The numbers of the tracked pages that were written, ascending.
    pub fn written_pages(&self) -> impl Iterator<Item = u32> {
        self.written.iter().enumerate().filter(|(_, written)| **written != 0).map(|(page, _)| page as u32)
    }

    /// Forgets which pages were written.
    pub fn clear_written(&mut self) {
        self.written.fill(0);
    }
}

/// The parts of a [`Memory`] that loads and stores need. The interpreter keeps
/// it in local variables, so that an access does not read the position of the
/// bytes from the memory of the computer again.
pub(crate) struct View<'m> {
    bytes: &'m mut [u8],
    written: &'m mut [u8],
}

impl View<'_> {
    #[inline(always)]
    pub(crate) fn load<const N: usize>(&self, address: u64) -> Result<[u8; N], Trap> {
        match self.bytes.get(address as usize..).and_then(<[u8]>::first_chunk) {
            Some(bytes) => Ok(*bytes),
            None => Err(Trap::MemoryOutOfBounds),
        }
    }

    #[inline(always)]
    pub(crate) fn store<const N: usize>(&mut self, address: u64, value: [u8; N]) -> Result<(), Trap> {
        let start = address as usize;
        let Some(bytes) = self.bytes.get_mut(start..).and_then(<[u8]>::first_chunk_mut) else {
            return Err(Trap::MemoryOutOfBounds);
        };
        *bytes = value;
        // An access of at most 8 bytes touches one page or two.
        self.written[start >> SHIFT] = 1;
        self.written[(start + N - 1) >> SHIFT] = 1;
        Ok(())
    }
}
