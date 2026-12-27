//! Several statics with the same name.

use std::hint::black_box;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// The debugger stops here and looks at the caller.
#[inline(never)]
fn checkpoint() {
    black_box(());
}

static SINGLE: AtomicU32 = AtomicU32::new(1);

#[inline(never)]
fn first() -> u32 {
    static CALLS: AtomicU32 = AtomicU32::new(10);
    let before = CALLS.fetch_add(1, Relaxed);
    checkpoint();
    before
}

#[inline(never)]
fn second() -> u32 {
    static CALLS: AtomicU32 = AtomicU32::new(20);
    let before = CALLS.fetch_add(1, Relaxed);
    checkpoint();
    before
}

mod a {
    use super::{AtomicU32, Relaxed, checkpoint};

    pub static COUNT: AtomicU32 = AtomicU32::new(30);

    #[inline(never)]
    pub fn bump() -> u32 {
        let before = COUNT.fetch_add(1, Relaxed);
        checkpoint();
        before
    }
}

mod b {
    use super::{AtomicU32, Relaxed, checkpoint};

    pub static COUNT: AtomicU32 = AtomicU32::new(40);

    #[inline(never)]
    pub fn bump() -> u32 {
        let before = COUNT.fetch_add(1, Relaxed);
        checkpoint();
        before
    }

    /// The name means the static of the other module here. It adds another
    /// number, because the compiler joins functions with the same code.
    #[inline(never)]
    pub fn other() -> u32 {
        use super::a::COUNT;
        let before = COUNT.fetch_add(2, Relaxed);
        checkpoint();
        before
    }
}

fn main() {
    println!("{}", SINGLE.fetch_add(1, Relaxed) + first() + second() + a::bump() + b::bump() + b::other());
}
