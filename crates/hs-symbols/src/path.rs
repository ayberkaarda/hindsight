//! Names a part of a variable: `drawing.corner.x`, `account->next`,
//! `list[3]`, `*pointer`.

use gimli::constants as dw;

use crate::index::{Entry, Symbols};
use crate::locate::{Machine, Missing, Storage};
use crate::scope::{Frame, Variable};
use crate::value::Budget;

/// A path that leads to nothing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    /// The text is no path.
    #[error("expected a path like `list[2].name`, `*pointer` or `node->next`")]
    Syntax,
    /// No variable has this name here.
    #[error("there is no variable {0} here")]
    Unknown(String),
    /// The type has no such field.
    #[error("{ty} has no field {name}")]
    Field {
        /// The type
        ty: String,
        /// The wanted field
        name: String,
    },
    /// The value cannot be used this way.
    #[error("{0} is no pointer and has no items")]
    Type(String),
    /// The item does not exist.
    #[error("there are only {0} items")]
    Index(u64),
    /// The value on the way cannot be read.
    #[error("{part}: {reason}")]
    Missing {
        /// The part of the path
        part: String,
        /// Why there is no value
        reason: Missing,
    },
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    Field(String),
    Item(u64),
    Target,
}

/// A value on the way.
struct Here {
    ty: Entry,
    storage: Storage,
    offset: u64,
}

const MOST_STEPS: usize = 100;

impl Symbols {
    /// Follows a path from a variable of a frame or from a global variable.
    ///
    /// # Errors
    ///
    /// Returns [`PathError`] if the path leads to nothing.
    pub fn follow(
        &self,
        path: &str,
        address: u32,
        frame: Option<&Frame>,
        machine: &dyn Machine,
    ) -> Result<Variable, PathError> {
        let (name, steps) = parse(path).ok_or(PathError::Syntax)?;
        let mut doubt = None;
        let mut parameter = false;
        let mut found = None;
        if let Some(frame) = frame {
            // The innermost block comes last.
            if let Some(one) =
                self.find_variables(address, frame, machine).into_iter().rfind(|one| one.name == name)
            {
                (doubt, parameter) = (one.doubt, one.parameter);
                found = one.ty.map(|ty| (ty, one.storage));
            }
        }
        if found.is_none() {
            // A variable of the same source file is meant first.
            let unit = frame.map(|frame| frame.entry.unit);
            let mut globals = self.globals.iter().filter(|(global, _)| *global == name);
            let same = globals.clone().find(|(_, entry)| Some(entry.unit) == unit);
            if let Some((_, entry)) = same.or_else(|| globals.next())
                && let Some((ty, die)) = self.type_of(*entry).zip(self.die(*entry))
            {
                found = Some((ty, self.storage(*entry, &die, None, machine).0));
            }
        }
        let Some((ty, storage)) = found else { return Err(PathError::Unknown(name)) };
        let mut here = Here { ty, storage, offset: 0 };
        for step in &steps {
            here = self.step(here, step, machine)?;
        }
        let place = self.size(here.ty).filter(|size| *size > 0);
        Ok(Variable {
            name: path.to_owned(),
            ty: self.type_name(here.ty),
            parameter: parameter && steps.is_empty(),
            hidden: false,
            value: self.value(here.ty, &here.storage, here.offset, machine, &mut Budget::default()),
            doubt,
            of_call: here.storage.of_call,
            place: place.and_then(|size| here.storage.place(here.offset, size)),
        })
    }

    fn step(&self, here: Here, step: &Step, machine: &dyn Machine) -> Result<Here, PathError> {
        let missing = |reason| PathError::Missing { part: self.type_name(here.ty), reason };
        match step {
            Step::Target => {
                self.target(&here, machine)?.ok_or_else(|| PathError::Type(self.type_name(here.ty)))
            }
            Step::Field(name) => {
                // Both languages allow or need a pointer here.
                let mut here = here;
                for _ in 0..8 {
                    match self.target(&here, machine)? {
                        Some(next) => here = next,
                        None => break,
                    }
                }
                let missing = |reason| PathError::Missing { part: self.type_name(here.ty), reason };
                let plain = self.plain(here.ty);
                let variant = self.variant(plain, &here.storage, here.offset, machine).map_err(missing)?;
                let (ty, start) = variant.map_or((plain, here.offset), |(_, ty, start)| (ty, start));
                let fields = self.fields(ty);
                // `.0` of Rust is `__0` in the debug information.
                let field =
                    fields.iter().find(|field| field.name == *name || field.name == format!("__{name}"));
                let field = field
                    .ok_or_else(|| PathError::Field { ty: self.type_name(here.ty), name: name.clone() })?;
                let offset = field.offset.and_then(|offset| offset.checked_add(start));
                Ok(Here {
                    ty: field.ty,
                    offset: offset.ok_or_else(|| missing(Missing::Unsupported))?,
                    storage: here.storage.clone(),
                })
            }
            Step::Item(index) => {
                let plain = self.plain(here.ty);
                let name = self.name(plain).unwrap_or_default();
                let far = || missing(Missing::OutsideMemory);
                let at = |item: Entry, base: u64| -> Result<u64, PathError> {
                    let size = self.size(item).ok_or_else(|| missing(Missing::Unsupported))?;
                    index.checked_mul(size).and_then(|start| start.checked_add(base)).ok_or_else(far)
                };
                if let Some(list) = self.sequence(plain, &name, &here.storage, here.offset, machine) {
                    let (item, address, length) = list.map_err(missing)?;
                    if *index >= length {
                        return Err(PathError::Index(length));
                    }
                    return Ok(Here { ty: item, storage: Storage::memory(at(item, address)?), offset: 0 });
                }
                if let Some((item, length)) = self.items(plain) {
                    if *index >= length {
                        return Err(PathError::Index(length));
                    }
                    return Ok(Here {
                        ty: item,
                        offset: at(item, here.offset)?,
                        storage: here.storage.clone(),
                    });
                }
                // A pointer to the first of several items, as in C
                match self.target(&here, machine)? {
                    Some(next) => {
                        let offset = at(next.ty, next.offset)?;
                        Ok(Here { offset, ..next })
                    }
                    None => Err(PathError::Type(self.type_name(here.ty))),
                }
            }
        }
    }

    /// What a pointer points to. Nothing if it is no pointer.
    fn target(&self, here: &Here, machine: &dyn Machine) -> Result<Option<Here>, PathError> {
        let plain = self.plain(here.ty);
        let tag = self.die(plain).map(|die| die.tag());
        if !matches!(
            tag,
            Some(dw::DW_TAG_pointer_type | dw::DW_TAG_reference_type | dw::DW_TAG_rvalue_reference_type)
        ) {
            return Ok(None);
        }
        let missing = |reason| PathError::Missing { part: self.type_name(here.ty), reason };
        let bytes = here.storage.read(machine, here.offset, 4).map_err(missing)?;
        let address = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let ty = self.type_of(plain).ok_or_else(|| missing(Missing::Unsupported))?;
        Ok(Some(Here { ty, storage: Storage::memory(u64::from(address)), offset: 0 }))
    }
}

/// The name of the variable and the steps from it.
fn parse(path: &str) -> Option<(String, Vec<Step>)> {
    let path = path.trim();
    let stars = path.len() - path.trim_start_matches('*').len();
    let mut rest = &path[stars..];
    // `(*pointer).field`
    let mut steps = Vec::new();
    let name;
    if let Some(inner) = rest.strip_prefix('(') {
        let end = inner.find(')')?;
        let inside = &inner[..end];
        if inside.contains('(') {
            return None;
        }
        (name, steps) = parse(inside)?;
        rest = &inner[end + 1..];
    } else {
        let end = rest.find(['.', '[', '-']).unwrap_or(rest.len());
        name = rest[..end].to_owned();
        rest = &rest[end..];
    }
    let valid =
        |name: &str| !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || "_:{}#".contains(c));
    if !valid(&name) {
        return None;
    }
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('[') {
            let end = after.find(']')?;
            steps.push(Step::Item(after[..end].trim().parse().ok()?));
            rest = &after[end + 1..];
            continue;
        }
        let after = rest.strip_prefix('.').or_else(|| rest.strip_prefix("->"))?;
        let end = after.find(['.', '[', '-']).unwrap_or(after.len());
        if !valid(&after[..end]) {
            return None;
        }
        steps.push(Step::Field(after[..end].to_owned()));
        rest = &after[end..];
    }
    steps.extend((0..stars).map(|_| Step::Target));
    (steps.len() <= MOST_STEPS).then_some((name, steps))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        let field = |name: &str| Step::Field(name.to_owned());
        for (text, name, steps) in [
            ("a", "a", vec![]),
            (" a.b->c ", "a", vec![field("b"), field("c")]),
            ("*a.b", "a", vec![field("b"), Step::Target]),
            ("(*a).b", "a", vec![Step::Target, field("b")]),
            (
                "**list[3][0].1",
                "list",
                vec![Step::Item(3), Step::Item(0), field("1"), Step::Target, Step::Target],
            ),
        ] {
            assert_eq!(parse(text), Some((name.to_owned(), steps)), "{text}");
        }
        for wrong in ["", "*", "a.", "a-b", "a[", "a[x]", "a[-1]", "a..b", "((a))", "(a", "a b", ".a", "a[1"]
        {
            assert_eq!(parse(wrong), None, "{wrong}");
        }
    }
}
