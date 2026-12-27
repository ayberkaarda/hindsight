//! Enums with variants that can never exist. The program stores no number for
//! the active variant, because only one is possible.

use std::convert::Infallible;
use std::hint::black_box;
use std::ops::ControlFlow;

/// The debugger stops here and looks at the caller.
#[inline(never)]
fn checkpoint() {
    black_box(());
}

#[derive(Clone, Copy)]
enum Nothing {}

struct Pair {
    _number: u8,
    _nothing: Nothing,
}

enum Only {
    One(u32),
}

fn main() {
    let ok: Result<u32, Infallible> = Ok(7);
    let err: Result<Nothing, u32> = Err(8);
    let none: Option<Infallible> = None;
    let deep: Result<u32, Pair> = Ok(9);
    let flow: ControlFlow<Infallible, u8> = ControlFlow::Continue(4);
    let text: Result<String, Infallible> = "text".parse();
    let list: Result<u32, [Infallible; 0]> = Err([]);
    let only = Only::One(5);
    let Only::One(number) = &only;
    checkpoint();
    black_box((&ok, &err, &none, &deep, &flow, &text, &list, number, &only));
}
