//! Small programs that each spend their time in one kind of work. They measure
//! the engines: `kernels NAME ROUNDS`.

use std::collections::HashMap;
use std::fmt::Write;

fn random(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

/// Integers and memory: numbers without divisors.
fn sieve(rounds: u32) -> u64 {
    let mut found = 0;
    for _ in 0..rounds {
        let mut composite = vec![false; 1 << 20];
        for number in 2..composite.len() {
            if !composite[number] {
                found += 1;
                (number * number..composite.len()).step_by(number).for_each(|index| composite[index] = true);
            }
        }
    }
    found
}

/// Floating-point numbers in registers: planets that attract each other.
fn planets(rounds: u32) -> u64 {
    let mut bodies: Vec<([f64; 3], [f64; 3], f64)> = (0..5)
        .map(|index| {
            let place = f64::from(index);
            ([place * 3.0, place * place, 1.0 - place], [0.1 * place, 0.0, 0.05], 1.0 + place)
        })
        .collect();
    for _ in 0..rounds * 100_000 {
        for one in 0..bodies.len() {
            for other in one + 1..bodies.len() {
                let mut way = [0.0; 3];
                let mut square = 0.01;
                for axis in 0..3 {
                    way[axis] = bodies[one].0[axis] - bodies[other].0[axis];
                    square += way[axis] * way[axis];
                }
                let force = 0.001 / (square * square.sqrt());
                for axis in 0..3 {
                    let (light, heavy) = (bodies[one].2, bodies[other].2);
                    bodies[one].1[axis] -= way[axis] * heavy * force;
                    bodies[other].1[axis] += way[axis] * light * force;
                }
            }
        }
        for (place, speed, _) in &mut bodies {
            for axis in 0..3 {
                place[axis] += 0.001 * speed[axis];
            }
        }
    }
    bodies.iter().map(|body| body.0[0].to_bits()).fold(0, u64::wrapping_add)
}

/// Floating-point numbers in memory: products of matrices.
fn matrices(rounds: u32) -> u64 {
    const SIZE: usize = 120;
    let mut state = 7;
    let mut make = || (0..SIZE * SIZE).map(|_| (random(&mut state) % 100) as f32 / 100.0).collect::<Vec<_>>();
    let (left, mut right) = (make(), make());
    for _ in 0..rounds {
        let mut product = vec![0.0; SIZE * SIZE];
        for row in 0..SIZE {
            for column in 0..SIZE {
                product[row * SIZE + column] = (0..SIZE)
                    .map(|index| left[row * SIZE + index] * right[index * SIZE + column])
                    .sum::<f32>()
                    / SIZE as f32;
            }
        }
        right = product;
    }
    right.iter().map(|value| u64::from(value.to_bits())).fold(0, u64::wrapping_add)
}

trait Shape {
    fn area(&self, factor: u64) -> u64;
}
struct Square(u64);
struct Strip(u64, u64);
struct Empty;
impl Shape for Square {
    fn area(&self, factor: u64) -> u64 {
        self.0 * self.0 * factor
    }
}
impl Shape for Strip {
    fn area(&self, factor: u64) -> u64 {
        self.0 * self.1 + factor
    }
}
impl Shape for Empty {
    fn area(&self, _factor: u64) -> u64 {
        0
    }
}

/// Calls: methods chosen at run time and recursion.
fn calls(rounds: u32) -> u64 {
    fn depth(number: u32) -> u64 {
        if number < 2 { u64::from(number) } else { depth(number - 1) + depth(number - 2) }
    }
    let mut state = 11;
    let shapes: Vec<Box<dyn Shape>> = (0..1000)
        .map(|_| match random(&mut state) % 3 {
            0 => Box::new(Square(random(&mut state) % 9)) as Box<dyn Shape>,
            1 => Box::new(Strip(random(&mut state) % 9, 2)),
            _ => Box::new(Empty),
        })
        .collect();
    let mut sum = 0;
    for round in 0..u64::from(rounds) * 100 {
        sum += shapes.iter().map(|shape| shape.area(round)).sum::<u64>();
    }
    sum + (0..rounds).map(|_| depth(24)).sum::<u64>()
}

/// Text, a map and many small allocations.
fn words(rounds: u32) -> u64 {
    let mut state = 13;
    let mut counts: HashMap<String, u64, std::hash::BuildHasherDefault<std::hash::DefaultHasher>> =
        HashMap::default();
    let mut text = String::new();
    for _ in 0..rounds * 20_000 {
        text.clear();
        write!(text, "word{}", random(&mut state) % 5000).unwrap();
        *counts.entry(text.to_uppercase()).or_default() += 1;
    }
    counts.iter().map(|(word, count)| word.len() as u64 * count).sum()
}

/// Sorts random numbers.
fn sort(rounds: u32) -> u64 {
    let mut state = 17;
    let mut sum = 0;
    for _ in 0..rounds {
        let mut numbers: Vec<u64> = (0..200_000).map(|_| random(&mut state)).collect();
        numbers.sort_unstable();
        sum ^= numbers[1000];
    }
    sum
}

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let rounds = arguments[2].parse().expect("a number of rounds");
    let kernel = match arguments[1].as_str() {
        "sieve" => sieve,
        "planets" => planets,
        "matrices" => matrices,
        "calls" => calls,
        "words" => words,
        "sort" => sort,
        name => panic!("there is no kernel {name}"),
    };
    println!("{}", kernel(rounds));
}
