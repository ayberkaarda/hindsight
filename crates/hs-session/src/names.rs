//! Names of functions and files.

use hs_record::Outcome;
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

/// How a program ended, in a sentence without its full stop.
#[must_use]
pub fn describe(outcome: Outcome) -> String {
    match outcome {
        Outcome::Returned => "The program returned".to_owned(),
        Outcome::Exited(code) => format!("The program ended with code {code}"),
        Outcome::Trapped(trap) => format!("The program failed: {trap}"),
        Outcome::Stopped => "The recording was stopped".to_owned(),
    }
}
