//! Calls itself until the stack is full.

#[inline(never)]
fn deeper(level: u64) -> u64 {
    if level == u64::MAX { 0 } else { std::hint::black_box(level) + deeper(level + 1) }
}

fn main() {
    println!("{}", deeper(0));
}
