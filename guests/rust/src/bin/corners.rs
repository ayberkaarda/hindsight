//! Cases in which a debugger easily shows a wrong value. The tests of the
//! source level compare what it shows with this file.

use std::borrow::Cow;
use std::hint::black_box;
use std::rc::Rc;

/// The debugger stops here and looks at the callers.
#[inline(never)]
fn checkpoint(number: u32) {
    black_box(number);
}

#[repr(i16)]
#[allow(dead_code, reason = "the numbers matter, not the use")]
enum Signed {
    Below(u8) = -2,
    Above(u64) = 254,
}

/// The name of the module begins like the name of a type for text.
mod strategy {
    pub struct Move {
        pub from: u8,
        pub to: u8,
    }
}

struct Tail<T: ?Sized> {
    head: u32,
    rest: T,
}

#[inline(never)]
fn pointers(index: usize) -> usize {
    let shared: Rc<str> = Rc::from("hello");
    let moves = vec![strategy::Move { from: 65, to: 66 }, strategy::Move { from: 67, to: 68 }];
    let texts: Vec<Cow<str>> = vec![Cow::Borrowed("abc"), Cow::Owned("defg".to_owned())];
    let boxes: Vec<Box<str>> = vec!["one".into(), "three".into()];
    let numbers: Box<[i64]> = Box::new([-1, 2]);
    let whole = Tail { head: 42, rest: [1_u32, 2, 3] };
    let tail: &Tail<[u32]> = &whole;
    let nothing = [(); 3];
    checkpoint(1);
    black_box((&nothing, &numbers));
    shared.len()
        + usize::from(moves[index].from + moves[index].to)
        + texts[index].len()
        + boxes[index].len()
        + tail.head as usize
        + tail.rest.len()
}

#[inline(never)]
fn values(flag: bool) -> u64 {
    let signed = [Signed::Below(5), Signed::Above(9)];
    let late: u64;
    checkpoint(2);
    late = if flag { 5 } else { 6 };
    checkpoint(3);
    black_box(&signed);
    late
}

fn main() {
    println!("{} {}", pointers(black_box(1)), values(black_box(true)));
}
