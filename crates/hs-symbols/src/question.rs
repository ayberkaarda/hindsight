//! Limits what one question can cost.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Deref;
use std::rc::Rc;

use gimli::constants as dw;

use crate::index::{Entry, Symbols};

/// Most entries that are visited to answer one question. A type can have
/// millions of entries below one of its fields, and every variable can have
/// this type.
const MOST_VISITS: usize = 10_000_000;
/// Most direct children of an entry
const MOST_CHILDREN: usize = 100_000;

type Children = Rc<[(Entry, dw::DwTag)]>;

/// The debug information while one question is answered. It remembers what was
/// read, and it does not read more than a fixed number of entries.
pub(crate) struct Question<'s> {
    symbols: &'s Symbols,
    /// Entries that may still be visited
    left: Cell<usize>,
    children: RefCell<HashMap<Entry, Option<Children>>>,
}

impl Deref for Question<'_> {
    type Target = Symbols;

    fn deref(&self) -> &Symbols {
        self.symbols
    }
}

impl<'s> Question<'s> {
    pub fn new(symbols: &'s Symbols) -> Self {
        Self { symbols, left: Cell::new(MOST_VISITS), children: RefCell::default() }
    }

    fn visit(&self, count: usize) -> Option<()> {
        self.left.set(self.left.get().checked_sub(count)?);
        Some(())
    }

    /// Direct children of an entry. Nothing if they cannot be read or if there
    /// are too many: with only some of them a value could be wrong.
    pub fn children(&self, entry: Entry) -> Option<Children> {
        if let Some(known) = self.children.borrow().get(&entry) {
            let known = known.clone()?;
            // The caller looks at each of them.
            self.visit(known.len() + 1)?;
            return Some(known);
        }
        let found = self.read_children(entry);
        self.children.borrow_mut().insert(entry, found.clone());
        found
    }

    fn read_children(&self, entry: Entry) -> Option<Children> {
        let mut all = Vec::new();
        let mut entries = self.units.get(entry.unit)?.entries_at_offset(entry.offset).ok()?;
        let start = entries.next_dfs().ok()??.depth();
        while let Some(die) = entries.next_dfs().ok()? {
            if die.depth() <= start {
                break;
            }
            self.visit(1)?;
            if die.depth() == start + 1 {
                if all.len() >= MOST_CHILDREN {
                    return None;
                }
                all.push((Entry { unit: entry.unit, offset: die.offset() }, die.tag()));
            }
        }
        Some(all.into())
    }
}
