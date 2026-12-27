//! Names a part of a variable: `drawing.corner.x`, `account->next`,
//! `list[3]`, `*pointer`.

use gimli::{AttributeValue, constants as dw};

use crate::index::{Entry, Global, Symbols};
use crate::locate::{Machine, Missing, Storage};
use crate::question::Question;
use crate::scope::{Found, Frame, Variable};
use crate::value::{Budget, Value, tuple_field};

/// A path that leads to nothing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    /// The text is no path.
    #[error("expected a path like `list[2].name`, `*pointer` or `node->next`")]
    Syntax,
    /// No variable has this name here.
    #[error("there is no variable {0} here")]
    Unknown(String),
    /// Several variables have this name, and it is not known which one is
    /// meant here.
    #[error("{name} can be {}", .paths.join(" or "))]
    Several {
        /// The name in the path
        name: String,
        /// The names with their modules
        paths: Vec<String>,
    },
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
    /// Number of dimensions of the array that are chosen already
    chosen: usize,
    /// First bit and number of bits of a bit field
    bits: Option<(u64, u64)>,
}

impl Here {
    fn new(ty: Entry, storage: Storage, offset: u64) -> Self {
        Self { ty, storage, offset, chosen: 0, bits: None }
    }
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
        Question::new(self).follow(path, address, frame, machine)
    }
}

impl Question<'_> {
    fn follow(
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
            // The innermost block comes last. A variable that is declared later
            // does not hide the one outside.
            let mut all = self.find_variables(address, frame, machine);
            all.retain(|one| one.name == name);
            let place = all.iter().rposition(Found::is_declared).or(all.len().checked_sub(1));
            if let Some(one) = place.map(|place| all.swap_remove(place)) {
                (doubt, parameter) = (one.doubt, one.parameter);
                found = one.ty.map(|ty| (ty, one.storage));
            }
        }
        let mut shown = path.to_owned();
        if found.is_none()
            && let Some(global) = self.global(&name, frame)?
            && let Some((ty, die)) = self.type_of(global.entry).zip(self.die(global.entry))
        {
            found = Some((ty, self.storage(global.entry, &die, None, None, machine).0));
            // The answer says which one of several it is.
            if self.globals.iter().filter(|other| other.name() == global.name()).count() > 1 {
                shown = path.replacen(&name, &global.path, 1);
            }
        }
        let Some((ty, storage)) = found else { return Err(PathError::Unknown(name)) };
        let mut here = Here::new(ty, storage, 0);
        for step in &steps {
            here = self.step(here, step, machine)?;
        }
        let budget = &mut Budget::default();
        let dimensions = self.dimensions(self.plain(here.ty)).filter(|_| here.chosen > 0);
        let (value, size, ty) = if let Some((first, count)) = here.bits {
            let value = self.bits(here.ty, (first, count), &here.storage, here.offset, machine);
            (value.unwrap_or_else(Value::Missing), Some((first + count).div_ceil(8)), self.type_name(here.ty))
        } else if let Some((item, lengths)) = dimensions {
            let left = &lengths[here.chosen..];
            let value = self.array(item, left, &here.storage, here.offset, machine, budget, 0);
            let size = left.iter().try_fold(self.size(item).unwrap_or(0), |all, one| all.checked_mul(*one));
            let shown: String = left.iter().map(|length| format!("[{length}]")).collect();
            (value.unwrap_or_else(Value::Missing), size, format!("{}{shown}", self.type_name(item)))
        } else {
            let value = self.value(here.ty, &here.storage, here.offset, machine, budget);
            (value, self.size(here.ty), self.type_name(here.ty))
        };
        let place = size.filter(|size| *size > 0).and_then(|size| here.storage.place(here.offset, size));
        Ok(Variable {
            name: shown,
            ty,
            parameter: parameter && steps.is_empty(),
            hidden: false,
            value,
            doubt,
            place,
            shared: here.bits.is_some(),
            owner: here.storage.owner,
            listed: here.storage.listed,
            valid: here.storage.valid,
        })
    }

    /// The variable outside of functions that a name means in a function. The
    /// name can begin with some of its modules.
    fn global(&self, name: &str, frame: Option<&Frame>) -> Result<Option<&Global>, PathError> {
        let unit = frame.map(|frame| frame.entry.unit);
        let visible = |entry: Entry| {
            matches!(self.inherited(entry, dw::DW_AT_external), Some((_, AttributeValue::Flag(true))))
        };
        let is_called =
            |path: &str| path.strip_suffix(name).is_some_and(|rest| rest.is_empty() || rest.ends_with("::"));
        let mut all: Vec<_> = self.globals.iter().filter(|global| is_called(&global.path)).collect();
        // The compiler spreads one source file of Rust over several units, so
        // there the unit says nothing.
        let same = |global: &&Global| Some(global.entry.unit) == unit && !self.is_rust(global.entry);
        if all.iter().any(same) {
            all.retain(same);
        }
        // A variable of another source file of C must be visible.
        all.retain(|global| same(global) || self.is_rust(global.entry) || visible(global.entry));
        if all.len() > 1
            && let Some(own) = frame.and_then(|frame| self.own_static(&all, name, frame))
        {
            return Ok(Some(own));
        }
        // Rust can give a name of another module to a variable, also inside of
        // a single function. The debug information does not say so.
        match all[..] {
            [] => Ok(None),
            [only] => Ok(Some(only)),
            _ => {
                let paths = all.iter().take(8).map(|global| global.path.clone()).collect();
                Err(PathError::Several { name: name.to_owned(), paths })
            }
        }
    }

    /// The static with this name that is declared in the function itself. For
    /// a closure it can also be one of the function around it.
    fn own_static<'g>(&self, all: &[&'g Global], name: &str, frame: &Frame) -> Option<&'g Global> {
        let mut scopes = self.modules(frame.entry)?;
        loop {
            let last = scopes.last_mut()?;
            let is_closure = last.starts_with("{closure");
            // Statics do not have the types of a generic function.
            if !is_closure && let Some(end) = last.find('<') {
                last.truncate(end);
            }
            let path = format!("{}::{name}", scopes.join("::"));
            let mut own = all.iter().filter(|global| global.path == path);
            match (own.next(), own.next()) {
                (Some(own), None) => return Some(own),
                (None, _) if is_closure => _ = scopes.pop(),
                _ => return None,
            }
        }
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
                    // The parts of a Rust pointer with a length
                    let fields = self.fields(self.plain(here.ty)).unwrap_or_default();
                    if fields.iter().any(|field| field.name == *name) {
                        break;
                    }
                    match self.target(&here, machine)? {
                        Some(next) => here = next,
                        None => break,
                    }
                }
                let missing = |reason| PathError::Missing { part: self.type_name(here.ty), reason };
                let plain = self.plain(here.ty);
                let variant = self.variant(plain, &here.storage, here.offset, machine).map_err(missing)?;
                let (ty, start) = variant.map_or((plain, here.offset), |(_, ty, start)| (ty, start));
                let fields = self.fields(ty).ok_or_else(|| missing(Missing::Unsupported))?;
                let named = |name: &str| fields.iter().find(|field| field.name == name);
                let field = named(name)
                    .or_else(|| fields.iter().find(|field| tuple_field(&field.name) == Some(name)));
                let field = field
                    .ok_or_else(|| PathError::Field { ty: self.type_name(here.ty), name: name.clone() })?;
                let offset = field.offset.and_then(|offset| offset.checked_add(start));
                let offset = offset.ok_or_else(|| missing(Missing::Unsupported))?;
                Ok(Here { bits: field.bits, ..Here::new(field.ty, here.storage.clone(), offset) })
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
                    return Ok(Here::new(item, Storage::memory(at(item, address)?), 0));
                }
                if let Some((item, lengths)) = self.dimensions(plain) {
                    let left = &lengths[here.chosen.min(lengths.len())..];
                    let Some((length, inner)) = left.split_first() else {
                        return Err(PathError::Type(self.type_name(here.ty)));
                    };
                    if index >= length {
                        return Err(PathError::Index(*length));
                    }
                    let step = inner.iter().try_fold(*index, |all, length| all.checked_mul(*length));
                    let size = self.size(item).ok_or_else(|| missing(Missing::Unsupported))?;
                    let start = step.and_then(|step| step.checked_mul(size)?.checked_add(here.offset));
                    let next = Here::new(item, here.storage.clone(), start.ok_or_else(far)?);
                    if inner.is_empty() {
                        return Ok(next);
                    }
                    return Ok(Here { ty: here.ty, chosen: here.chosen + 1, ..next });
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
            // A pointer of Rust to a structure that ends with a slice
            let fields =
                if self.is_rust(plain) { self.fields(plain).unwrap_or_default() } else { Vec::new() };
            return match &fields[..] {
                [data, length] if data.name == "data_ptr" && length.name == "length" => {
                    let start = data.offset.and_then(|offset| offset.checked_add(here.offset));
                    start.map_or(Ok(None), |start| {
                        self.target(&Here::new(data.ty, here.storage.clone(), start), machine)
                    })
                }
                _ => Ok(None),
            };
        }
        let missing = |reason| PathError::Missing { part: self.type_name(here.ty), reason };
        let bytes = here.storage.read(machine, here.offset, 4).map_err(missing)?;
        let address = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let ty = self.type_of(plain).ok_or_else(|| missing(Missing::Unsupported))?;
        Ok(Some(Here::new(ty, Storage::memory(u64::from(address)), 0)))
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
