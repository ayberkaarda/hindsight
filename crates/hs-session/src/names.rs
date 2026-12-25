//! Names of functions and files.

use hs_record::Outcome;
use hs_vm::Module;

/// Replaces characters that could change what a terminal shows, also those
/// that change the direction of the text around them. Names from a hostile
/// file can contain them.
#[must_use]
pub fn printable(text: &str) -> String {
    let hostile = |char: char| {
        let turns = matches!(char, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        turns || char.is_control()
    };
    text.chars().map(|char| if hostile(char) { char::REPLACEMENT_CHARACTER } else { char }).collect()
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

#[cfg(test)]
mod tests {
    use super::printable;

    #[test]
    fn names_cannot_change_what_is_around_them() {
        assert_eq!(printable("a\x1b[31mb\u{202e}gpj.exe\u{2066}"), "a\u{fffd}[31mb\u{fffd}gpj.exe\u{fffd}");
        assert_eq!(printable("ığüşöç <T>"), "ığüşöç <T>");
    }
}
