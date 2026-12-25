//! The random token that proves that a request comes from the opened page.

use std::fmt;

/// 128 random bits, written as lower-case hexadecimal digits.
#[derive(Clone)]
pub struct Token(String);

impl Token {
    /// Draws a token from the random source of the operating system.
    ///
    /// # Errors
    ///
    /// Fails if the system has no random source.
    pub fn random() -> Result<Self, getrandom::Error> {
        let mut bytes = [0_u8; 16];
        getrandom::fill(&mut bytes)?;
        Ok(Self(bytes.iter().map(|byte| format!("{byte:02x}")).collect()))
    }

    /// The token as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Compares without stopping at the first difference, so that the time
    /// does not tell how much of a guess was right.
    #[must_use]
    pub fn matches(&self, guess: &str) -> bool {
        self.0.len() == guess.len()
            && self.0.bytes().zip(guess.bytes()).fold(0, |all, (a, b)| all | (a ^ b)) == 0
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(hidden)")
    }
}
