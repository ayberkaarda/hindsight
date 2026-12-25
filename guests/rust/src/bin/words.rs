//! Counts the words of the standard input.

use std::collections::BTreeMap;
use std::io::BufRead;

fn main() {
    let mut counts = BTreeMap::new();
    for line in std::io::stdin().lock().lines() {
        for word in line.expect("the input is text").split_whitespace() {
            *counts.entry(word.to_lowercase()).or_insert(0) += 1;
        }
    }
    for (word, count) in counts {
        println!("{count} {word}");
    }
}
