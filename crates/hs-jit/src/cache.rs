//! Which slots are also in a register.
//!
//! Every result is written to its slot at once. The cache only saves reading it
//! again, so forgetting an entry is always correct.

/// Remembers the slots in `N` registers.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Cache<const N: usize> {
    slots: [Option<u16>; N],
    /// When each register was used last
    used: [u32; N],
    now: u32,
    /// The registers up to this time belong to earlier instructions.
    pinned: u32,
}

impl<const N: usize> Default for Cache<N> {
    fn default() -> Self {
        Self { slots: [None; N], used: [0; N], now: 0, pinned: 0 }
    }
}

impl<const N: usize> Cache<N> {
    /// The registers used from now on are not given away until the next call.
    pub fn next_instruction(&mut self) {
        self.pinned = self.now;
    }

    pub fn clear(&mut self) {
        self.slots = [None; N];
    }

    /// The register with the value of a slot.
    pub fn find(&mut self, slot: u16) -> Option<usize> {
        let index = self.slots.iter().position(|one| *one == Some(slot))?;
        self.now += 1;
        self.used[index] = self.now;
        Some(index)
    }

    /// The slot has another value now, or this value is in another place.
    pub fn forget(&mut self, slot: u16) {
        for one in self.slots.iter_mut().filter(|one| **one == Some(slot)) {
            *one = None;
        }
    }

    /// A register for a new value of a slot. It is none of those that the
    /// current instruction has used. An instruction must not use more than
    /// there are.
    pub fn take(&mut self, slot: u16) -> usize {
        self.forget(slot);
        let free = (0..N).filter(|index| self.used[*index] <= self.pinned);
        let index = free.min_by_key(|index| (self.slots[*index].is_some(), self.used[*index])).unwrap_or(0);
        debug_assert!(self.used[index] <= self.pinned, "too many registers for one instruction");
        self.now += 1;
        self.used[index] = self.now;
        self.slots[index] = Some(slot);
        index
    }
}
