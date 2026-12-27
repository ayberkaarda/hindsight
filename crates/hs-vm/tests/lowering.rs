//! The internal instructions of small functions, as text.
//!
//! The snapshots show what the lowering saves. A change here also changes the
//! ticks of old recordings, see `docs/adr/0002-instruction-count-as-clock.md`.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use hs_vm::Module;

fn listing(functions: &str) -> String {
    let text = format!("(module (memory 1) {functions})");
    Module::new(&wat::parse_str(text).unwrap()).unwrap().listing()
}

#[test]
fn a_loop_needs_no_copies() {
    insta::assert_snapshot!(listing(
        "(func $sum (param $n i32) (result i32) (local $sum i32)
           (block $done
             (loop $next
               (br_if $done (i32.eqz (local.get $n)))
               (local.set $sum (i32.add (local.get $sum) (local.get $n)))
               (local.set $n (i32.sub (local.get $n) (i32.const 1)))
               (br $next)))
           (local.get $sum))"
    ));
}

#[test]
fn an_operand_keeps_the_old_value_of_a_local() {
    insta::assert_snapshot!(listing(
        "(func $swap (param $a i32) (param $b i32) (result i32 i32)
           (local.get $a) (local.get $b)
           (local.set $a (i32.const 7))
           (local.set $b))
         (func $before (param $a i32) (result i32)
           (local.get $a)
           (local.set $a (i32.add (local.get $a) (i32.const 1)))
           (i32.mul (local.get $a)))"
            .replace("(local.set $b))", "(local.set $b) (local.get $a))")
            .as_str()
    ));
}

#[test]
fn comparisons_become_part_of_the_branch() {
    insta::assert_snapshot!(listing(
        "(func $clamp (param $x i64) (result i64)
           (if (i64.lt_s (local.get $x) (i64.const 0)) (then (return (i64.const 0))))
           (if (i32.eqz (i64.gt_u (i64.const 100000) (local.get $x))) (then (return (i64.const 100000))))
           (local.get $x))"
    ));
}

#[test]
fn a_branch_table_moves_values() {
    insta::assert_snapshot!(listing(
        "(func $table (param $i i32) (result i32)
           (block $a (result i32)
             (i32.const 5)
             (block $b (result i32)
               (i32.const 6) (i32.const 7)
               (br_table $b $a 2 (local.get $i)))
             (drop)))"
    ));
}

#[test]
fn memory_and_calls() {
    insta::assert_snapshot!(listing(
        "(func $store (param $at i32) (result i32)
           (i32.store8 offset=4 (local.get $at) (i32.const 255))
           (memory.fill (local.get $at) (i32.const 0) (i32.const 16))
           (i32.load (local.get $at)))
         (func $twice (param $at i32) (result i32)
           (i32.add (call $store (local.get $at)) (call $store (i32.const 64))))"
    ));
}

/// A write that keeps the value is a write, so it needs an instruction.
#[test]
fn a_local_can_be_written_to_itself() {
    insta::assert_snapshot!(listing(
        "(func $keep (param $a i32) (result i32)
           (local.set $a (local.get $a))
           (local.get $a)
           (local.tee $a (local.get $a))
           (i32.add))"
    ));
}

#[test]
fn constants_of_different_value_look_different() {
    insta::assert_snapshot!(listing(
        "(func $constants (result i64 i64 i32 i32 i64 f32)
           (i64.const 0xffffffff) (i64.const -1) (i32.const -1) (i32.const 7)
           (i64.const 0x100000000) (f32.const -0))"
    ));
}
