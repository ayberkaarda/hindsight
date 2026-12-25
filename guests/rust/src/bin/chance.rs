//! Asks for the time and for random numbers, so every run is different.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};

fn main() {
    let start = Instant::now();
    std::thread::sleep(Duration::from_millis(5));
    // The order of the entries depends on random numbers.
    let words: HashMap<usize, &str> =
        ["red", "green", "blue", "white", "black"].into_iter().enumerate().collect();
    println!("{words:?}");
    println!("{:?} {:?}", SystemTime::now(), start.elapsed());
}
