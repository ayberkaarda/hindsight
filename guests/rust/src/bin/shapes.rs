//! Values of many types, looked at in `checkpoint`. The tests of the source
//! level compare what the debugger shows with this file.

use std::hint::black_box;

#[derive(Clone, Copy)]
enum Color {
    Red,
    Green = 7,
}

enum Shape {
    Empty,
    Circle { radius: f64 },
    Label(String, u8),
}

struct Point {
    x: i32,
    y: i32,
}

struct Drawing<'a> {
    title: &'a str,
    corner: Point,
    shapes: Vec<Shape>,
    color: Color,
    parent: Option<Box<Point>>,
}

/// The debugger stops here and looks at the callers.
#[inline(never)]
fn checkpoint(number: u32) {
    black_box(number);
}

#[inline(never)]
fn numbers(small: i8, large: u64, ratio: f32, yes: bool, letter: char) -> i64 {
    let sum = i64::from(small) + large as i64;
    let wide = -170_141_183_460_469_231_731_687_303_715_i128;
    let nothing = ();
    checkpoint(1);
    black_box((&sum, &wide, &nothing, &ratio, &yes, &letter));
    sum
}

#[inline(never)]
fn collections(words: &[&str], count: usize) -> usize {
    let mut grid = [[0_u16; 3]; 2];
    grid[1][2] = 65_535;
    let list: Vec<u32> = (1..=count as u32).map(|n| n * n).collect();
    let text = String::from("gözlem");
    let pair = (3_u8, "three");
    let some = Some(41_u32);
    let none: Option<u32> = None;
    let result: Result<u8, String> = Err("no number".to_owned());
    checkpoint(2);
    black_box((&grid, &list, &text, &pair, &some, &none, &result, words));
    list.len()
}

#[inline(never)]
fn structures(drawing: &Drawing) -> f64 {
    let mut area = 0.0;
    for shape in &drawing.shapes {
        area += area_of(shape);
    }
    checkpoint(3);
    black_box(area)
}

#[inline]
fn area_of(shape: &Shape) -> f64 {
    match shape {
        Shape::Empty => 0.0,
        Shape::Circle { radius } => {
            let square = radius * radius;
            checkpoint(4);
            square * 3.0
        }
        Shape::Label(text, size) => text.len() as f64 * f64::from(*size),
    }
}

fn main() {
    let first = numbers(black_box(-5), black_box(1 << 40), black_box(0.5), black_box(true), black_box('ş'));
    let words = ["alpha", "beta"];
    let second = collections(black_box(&words), black_box(4));
    let drawing = Drawing {
        title: "house",
        corner: Point { x: -3, y: 9 },
        shapes: vec![Shape::Empty, Shape::Circle { radius: 1.5 }, Shape::Label("door".to_owned(), 2)],
        color: black_box([Color::Red, Color::Green])[1],
        parent: Some(Box::new(Point { x: 1, y: 2 })),
    };
    let area = structures(black_box(&drawing));
    if let Some(parent) = &drawing.parent {
        println!("{first} {second} {area} {} {}", drawing.title, parent.x + parent.y);
    }
    println!("{} {}", drawing.corner.x + drawing.corner.y, matches!(drawing.color, Color::Red));
}
