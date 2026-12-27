//! Saved states from a hostile file.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a test stops at the first surprise")]

use std::sync::{Arc, LazyLock};

use hs_jit::Engine;
use hs_vm::{Exit, Extern, GlobalType, Limits, LinkError, Machine, Module, State, Store, TableType, ValType};

const LIMITS: Limits = Limits { memory_pages: 4, table_entries: 20, stack_slots: 300, call_depth: 20 };

const TEXT: &str = r#"(module (memory 1 3) (table 2 8 funcref) (elem (i32.const 0) $f $f) (global (mut i32) (i32.const 3))
    (func $f (export "f") (param $n i32) (result i32) (local i64 i64 i64)
        (if (local.get $n) (then
            (drop (call_indirect (param i32) (result i32) (i32.sub (local.get $n) (i32.const 1)) (i32.const 1)))
            (drop (call $f (i32.shr_u (local.get $n) (i32.const 1))))))
        (table.set (i32.const 1) (table.get (i32.const 0)))
        (i32.store (i32.mul (local.get $n) (i32.const 4)) (global.get 0))
        (i32.add (local.get $n) (i32.const 1))))"#;

fn machine() -> Machine {
    static MODULE: LazyLock<Arc<Module>> =
        LazyLock::new(|| Arc::new(Module::new(&wat::parse_str(TEXT).unwrap()).unwrap()));
    let mut store = Store::new(LIMITS);
    let instance = store.instantiate(&MODULE, &[]).unwrap();
    let Some(Extern::Func(func)) = store.export(instance, "f") else { panic!("no function") };
    let mut machine = Machine::new(store);
    machine.call(func, &[12]).unwrap();
    machine
}

/// Whatever is accepted must run without a panic, and the same way in a used
/// and in a new machine, interpreted and compiled.
fn try_state(used: &mut Machine, engine: &mut Engine, state: &State) -> bool {
    let mut new = machine();
    let accepted = new.restore(state).is_ok();
    assert_eq!(used.restore(state).is_ok(), accepted);
    if accepted {
        let end = state.tick.saturating_add(400);
        let exits = [new.run(end), used.run(end)];
        assert_eq!(exits[0], exits[1]);
        assert_eq!(new.state(), used.state());
        // The memory is not part of a state.
        let mut compiled = machine();
        compiled.restore(state).unwrap();
        assert_eq!(engine.run(&mut compiled, end), exits[0]);
        same(&new, &compiled);
    }
    accepted
}

fn same(one: &Machine, other: &Machine) {
    assert_eq!(one.state(), other.state());
    let (one, other) = (one.store.memory(0).unwrap(), other.store.memory(0).unwrap());
    assert!(one.bytes() == other.bytes());
    assert!(one.written_pages().eq(other.written_pages()));
}

/// Frames at the same place would let a small file name any number of locals.
#[test]
fn frames_must_follow_from_the_calls() {
    let mut deep = machine();
    while deep.frames().len() < 4 {
        assert_eq!(deep.run(deep.tick() + 1), Exit::Limit);
    }
    let state = deep.state();
    assert!(machine().restore(&state).is_ok());
    for frame in 1..state.frames.len() {
        for change in [-1, 1] {
            let mut changed = state.clone();
            let base = &mut changed.frames[frame].return_base;
            *base = base.wrapping_add_signed(change);
            assert!(machine().restore(&changed).is_err(), "frame {frame} moved by {change}");
        }
    }
    let mut repeated = state.clone();
    repeated.frames.insert(1, repeated.frames[1]);
    assert!(machine().restore(&repeated).is_err());
}

#[test]
fn a_changed_state_is_refused_or_runs() {
    let mut used = machine();
    let mut engine = Engine::default();
    let (mut accepted, mut refused) = (0, 0);
    let mut tick = 0;
    let mut running = machine();
    while running.run(tick) == Exit::Limit {
        let state = running.state();
        assert!(try_state(&mut used, &mut engine, &state), "the state at tick {tick} is refused");
        let numbers = [0, 1, 2, 7, 100, 250, 299, 300, 301, 65_836, u32::MAX - 1, u32::MAX];
        for number in numbers {
            let mut changed: Vec<State> = vec![state.clone(); 13];
            changed[0].pc = number;
            changed[1].base = number;
            changed[2].instance = number;
            changed[3].outermost = Some(number);
            changed[4].stack.resize(number.min(70_000) as usize, 5);
            changed[5].stack.fill(number.into());
            changed[12].stack.iter_mut().for_each(|slot| *slot |= u64::from(number) << 32);
            changed[6].tables[0].resize(number.min(1_000) as usize, u64::from(number));
            changed[7].memory_pages[0] = number;
            changed[8].globals.resize(number.min(10) as usize, 0);
            changed[9].frames.truncate(number as usize);
            let last = changed[10].frames.len() - 1;
            changed[10].frames[last].return_base = number;
            changed[11].frames[last].return_pc = number;
            for state in &changed {
                if try_state(&mut used, &mut engine, state) { accepted += 1 } else { refused += 1 }
            }
        }
        tick += 7;
    }
    assert!(accepted > 1_000 && refused > 1_000, "{accepted} accepted, {refused} refused");
}

/// The upper half of a slot with a 32-bit value is zero, except in a file that
/// somebody changed. Every kind of instruction must treat it the same way.
#[test]
fn the_upper_half_of_a_slot() {
    let text = r#"(module (memory 1) (table 2 funcref) (elem (i32.const 0) $g $g)
        (func $g (param i32) (result i32) (local.get 0))
        (func (export "f") (param $a f32) (param $i i32) (param $j i32) (result f32) (local $c f32) (local $d f32) (local $e f32)
            (local.set $d (f32.add (local.get $a) (f32.const 1)))
            (local.set $c (local.get $a))
            (local.set $e (select (local.get $c) (local.get $d) (local.get $i)))
            (f32.store (local.get $i) (f32.neg (local.get $a)))
            (i32.store8 offset=9000 (local.get $i) (local.get $j))
            (memory.fill (local.get $i) (local.get $j) (local.get $j))
            (memory.copy (local.get $j) (local.get $i) (local.get $j))
            (drop (call_indirect (param i32) (result i32) (local.get $i) (local.get $j)))
            (drop (table.get 0 (local.get $j)))
            (block $x (block $y (br_table $x $y (local.get $j))) (local.set $i (i32.shr_u (local.get $i) (local.get $j))))
            (drop (f64.promote_f32 (local.get $a)))
            (drop (i32.div_s (local.get $i) (local.get $j)))
            (drop (i64.extend_i32_s (local.get $i)))
            (local.get $a)))"#;
    let module = Arc::new(Module::new(&wat::parse_str(text).unwrap()).unwrap());
    let start = || {
        let mut store = Store::new(LIMITS);
        let instance = store.instantiate(&module, &[]).unwrap();
        let Some(Extern::Func(func)) = store.export(instance, "f") else { panic!("no function") };
        let mut machine = Machine::new(store);
        machine.call(func, &[u64::from(1.5_f32.to_bits()), 40, 1]).unwrap();
        machine
    };
    let mut engine = Engine::new(&module);
    let mut whole = start();
    assert_eq!(whole.run(u64::MAX), Exit::Finished);
    for tick in 0..whole.tick() {
        let mut machine = start();
        assert_eq!(machine.run(tick), Exit::Limit);
        let state = machine.state();
        for slot in 0..state.stack.len() {
            let mut changed = state.clone();
            // With all bits set, an address is just below the memory.
            let values = [state.stack[slot] | 0xdead_beef << 32, u64::MAX];
            // The locals can only be seen before the end.
            let ends = [tick + 3, whole.tick() - 1, u64::MAX].into_iter().filter(|end| *end > tick);
            for (value, end) in ends.flat_map(|end| values.map(|value| (value, end))) {
                changed.stack[slot] = value;
                let (mut one, mut other) = (machine.clone(), machine.clone());
                one.restore(&changed).unwrap();
                other.restore(&changed).unwrap();
                assert_eq!(one.run(end), engine.run(&mut other, end), "slot {slot} at tick {tick}");
                same(&one, &other);
            }
        }
    }
    assert!(engine.compiled() > 0 || !Engine::is_supported());
}

/// The entries of an element segment can come from an imported global.
#[test]
fn a_restored_machine_has_the_same_element_segments() {
    let text = r#"(module (import "host" "value" (global externref)) (table 1 externref)
        (elem $values externref (global.get 0) (ref.null extern))
        (func (export "f") (result externref)
            (table.init $values (i32.const 0) (i32.const 0) (i32.const 1))
            (table.get (i32.const 0))))"#;
    let module = Arc::new(Module::new(&wat::parse_str(text).unwrap()).unwrap());
    let start = |value| {
        let mut store = Store::new(LIMITS);
        let ty = GlobalType { value: ValType::ExternRef, mutable: false };
        let global = store.add_global(ty, value).unwrap();
        let instance = store.instantiate(&module, &[global]).unwrap();
        let Some(Extern::Func(func)) = store.export(instance, "f") else { panic!("no function") };
        let mut machine = Machine::new(store);
        machine.call(func, &[]).unwrap();
        machine
    };
    let (mut one, mut other) = (start(11), start(22));
    other.restore(&one.state()).unwrap();
    assert_eq!(one.state(), other.state());
    assert_eq!((one.run(u64::MAX), one.results(1)), (Exit::Finished, &[11][..]));
    assert_eq!((other.run(u64::MAX), other.results(1)), (Exit::Finished, &[11][..]));
    assert_eq!(one.state(), other.state());
}

/// A list in a file is limited, so a store has the same limit.
#[test]
fn every_state_of_a_store_can_be_read_again() {
    let limits = Limits { table_entries: 5_000, ..LIMITS };
    let table = TableType { element: ValType::FuncRef, initial: 1, maximum: None };
    let load = |text| Arc::new(Module::new(&wat::parse_str(text).unwrap()).unwrap());
    let empty = load("(module)");
    let mut instances = Store::new(limits);
    let made = (0..5_000).take_while(|_| instances.instantiate(&empty, &[]).is_ok()).count();
    assert_eq!(made, 1_000);
    assert_eq!(instances.instantiate(&empty, &[]), Err(LinkError::Limit("instances")));
    let mut tables = Store::new(limits);
    let made = (0..5_000).take_while(|_| tables.add_table(table).is_ok()).count();
    assert_eq!(made, 1_000);
    let one = load("(module (table 1 funcref))");
    assert_eq!(tables.instantiate(&one, &[]), Err(LinkError::Limit("tables")));
    for store in [instances, tables] {
        let state = Machine::new(store).state();
        let bytes = postcard::to_allocvec(&state).unwrap();
        assert_eq!(postcard::from_bytes::<State>(&bytes).as_ref(), Ok(&state));
    }
}

#[test]
fn a_memory_in_a_state_fits_its_type() {
    let state = machine().state();
    for (pages, fits) in [(1, true), (3, true), (4, false)] {
        let mut changed = state.clone();
        changed.memory_pages[0] = pages;
        assert_eq!(machine().restore(&changed).is_ok(), fits, "{pages} pages");
    }
}
