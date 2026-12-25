//! Names of functions and files.

use hs_vm::Module;

/// Replaces characters that could change what a terminal shows. Names from a
/// hostile file can contain them.
#[must_use]
pub fn printable(text: &str) -> String {
    text.chars().map(|char| if char.is_control() { char::REPLACEMENT_CHARACTER } else { char }).collect()
}

/// The name of a function, or its number if it has none.
pub(crate) fn function(module: &Module, number: u32) -> String {
    module.function_name(number).map_or_else(|| format!("function {number}"), printable)
}
