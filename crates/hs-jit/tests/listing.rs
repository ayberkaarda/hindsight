//! The code of small functions as text, next to the internal instructions.

#![cfg(target_arch = "x86_64")]
#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use std::fmt::Write;

use hs_jit::Engine;
use hs_vm::Module;

fn listing(functions: &str) -> String {
    let text = format!("(module (memory 1) (global (mut i32) (i32.const 0)) {functions})");
    let module = Module::new(&wat::parse_str(text).unwrap()).unwrap();
    let mut text = String::new();
    for (index, function) in module.functions().iter().enumerate() {
        let internal: Vec<_> = module.listing().lines().map(str::to_owned).collect();
        let mut last = None;
        for (pc, line) in Engine::listing(&module, index).unwrap() {
            if last != Some(pc) {
                last = Some(pc);
                // The number of the instruction is the first word of its line.
                let own =
                    internal.iter().find(|line| line.split_whitespace().next() == Some(&pc.to_string()));
                let own = own.filter(|_| pc < function.code.end).map_or("stops", |line| line.trim());
                writeln!(text, "{own}").unwrap();
            }
            writeln!(text, "      {line}").unwrap();
        }
    }
    text
}

#[test]
fn a_loop() {
    insta::assert_snapshot!(listing(
        "(func $sum (param $n i32) (result i32) (local $sum i32)
           (loop $next
             (local.set $sum (i32.add (local.get $sum) (local.get $n)))
             (br_if $next (local.tee $n (i32.sub (local.get $n) (i32.const 1)))))
           (local.get $sum))"
    ));
}

#[test]
fn memory_and_calls() {
    insta::assert_snapshot!(listing(
        "(func $f (param $at i32) (result i32)
           (i32.store offset=8 (local.get $at) (i32.load8_u (local.get $at)))
           (global.set 0 (local.get $at))
           (call $f (local.get $at)))"
    ));
}

#[test]
fn numbers_with_a_fraction() {
    insta::assert_snapshot!(listing(
        "(func (param f64 f64) (result f64) (f64.add (f64.mul (local.get 0) (local.get 1)) (local.get 0)))"
    ));
}
