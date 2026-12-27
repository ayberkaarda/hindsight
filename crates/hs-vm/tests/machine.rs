//! Behaviour that the official suite does not cover.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a test stops at the first surprise")]

use std::sync::Arc;

use hs_vm::{
    CallError, Exit, Extern, FuncType, GlobalType, Limits, LinkError, Machine, MemoryType, Module,
    ModuleError, Store, TableType, Trap, ValType,
};

fn module(text: &str) -> Arc<Module> {
    Arc::new(Module::new(&wat::parse_str(text).unwrap()).unwrap())
}

fn started(text: &str, name: &str, arguments: &[u64], limits: Limits) -> Machine {
    let mut store = Store::new(limits);
    let instance = store.instantiate(&module(text), &[]).unwrap();
    let Some(Extern::Func(func)) = store.export(instance, name) else { panic!("no function {name}") };
    let mut machine = Machine::new(store);
    machine.call(func, arguments).unwrap();
    machine
}

const COUNT: &str = "(module (func (export \"f\") (param i32) (result i32) (local i32)
    (loop
      (local.set 1 (i32.add (local.get 1) (local.get 0)))
      (br_if 0 (local.tee 0 (i32.sub (local.get 0) (i32.const 1)))))
    (local.get 1)))";

#[test]
fn a_run_stops_at_every_tick() {
    let mut whole = started(COUNT, "f", &[10], Limits::default());
    assert_eq!(whole.run(u64::MAX), Exit::Finished);
    assert_eq!(whole.results(1), [55]);
    let mut steps = started(COUNT, "f", &[10], Limits::default());
    for tick in 1..whole.tick() {
        assert_eq!(steps.run(tick), Exit::Limit);
        assert_eq!(steps.tick(), tick);
    }
    assert_eq!(steps.run(whole.tick()), Exit::Finished);
    assert_eq!(steps.results(1), [55]);
    // A finished machine stays finished.
    assert_eq!(steps.run(u64::MAX), Exit::Finished);
    assert_eq!(steps.tick(), whole.tick());
}

#[test]
fn a_trap_does_not_count_as_a_tick() {
    let text = "(module (memory 1) (func (export \"f\") (param i32)
        (i32.store (i32.const 8) (i32.const 1))
        (i32.store (local.get 0) (i32.const 1))))";
    let mut machine = started(text, "f", &[65533], Limits::default());
    // enter, two constants, store, constant
    assert_eq!(machine.run(u64::MAX), Exit::Trapped(Trap::MemoryOutOfBounds));
    assert_eq!(machine.tick(), 5);
    assert_eq!(machine.run(u64::MAX), Exit::Trapped(Trap::MemoryOutOfBounds));
    let memory = machine.store.memory(0).unwrap();
    assert_eq!(&memory.bytes()[65532..], [0; 4], "a store that traps writes nothing");
    assert_eq!(memory.written_pages().collect::<Vec<_>>(), [0]);
}

#[test]
fn written_pages_include_both_sides_of_a_border() {
    let text = "(module (memory 1) (func (export \"f\")
        (i64.store (i32.const 8188) (i64.const -1))
        (memory.fill (i32.const 40959) (i32.const 1) (i32.const 2))
        (memory.fill (i32.const 65536) (i32.const 1) (i32.const 0))))";
    let mut machine = started(text, "f", &[], Limits::default());
    assert_eq!(machine.run(u64::MAX), Exit::Finished);
    let memory = machine.store.memory_mut(0).unwrap();
    assert_eq!(memory.written_pages().collect::<Vec<_>>(), [1, 2, 9, 10]);
    memory.clear_written();
    assert_eq!(memory.written_pages().count(), 0);
}

#[test]
fn memory_grows_up_to_the_limit_only() {
    let text = "(module (memory 1) (func (export \"f\") (param i32) (result i32)
        (memory.grow (local.get 0))))";
    let limits = Limits { memory_pages: 3, ..Limits::default() };
    for (pages, result) in
        [(0, 1), (2, 1), (3, u64::from(u32::MAX)), (u64::from(u32::MAX), u64::from(u32::MAX))]
    {
        let mut machine = started(text, "f", &[pages], limits);
        assert_eq!(machine.run(u64::MAX), Exit::Finished);
        assert_eq!(machine.results(1), [result], "{pages} pages");
    }
    let mut store = Store::new(Limits { memory_pages: 0, ..limits });
    assert_eq!(store.instantiate(&module(text), &[]), Err(LinkError::Limit("memory")));
}

#[test]
fn endless_recursion_ends() {
    let text = "(module (func $f (export \"f\") (param i64 i64) (call $f (local.get 0) (local.get 1))))";
    for limits in [
        Limits { call_depth: 100, ..Limits::default() },
        Limits { stack_slots: 100, ..Limits::default() },
        Limits::default(),
    ] {
        let mut machine = started(text, "f", &[1, 2], limits);
        assert_eq!(machine.run(u64::MAX), Exit::Trapped(Trap::StackExhausted));
    }
}

#[test]
fn a_host_call_waits_for_its_result() {
    let text = "(module (import \"host\" \"add\" (func $add (param i32 i32) (result i32)))
        (func (export \"f\") (result i32) (i32.mul (call $add (i32.const 2) (i32.const 3)) (i32.const 10))))";
    let mut store = Store::new(Limits::default());
    let ty = FuncType { params: vec![ValType::I32; 2], results: vec![ValType::I32] };
    let add = store.add_host_func(&ty, 42);
    let instance = store.instantiate(&module(text), &[add]).unwrap();
    let Some(Extern::Func(func)) = store.export(instance, "f") else { panic!("no function") };
    let mut machine = Machine::new(store);
    machine.call(func, &[]).unwrap();
    let Exit::Host(call) = machine.run(u64::MAX) else { panic!("no host call") };
    assert_eq!((call.id, machine.host_arguments(2)), (42, &[2, 3][..]));
    let tick = machine.tick();
    assert_eq!(machine.run(u64::MAX), Exit::Host(call), "waits until the call is finished");
    for wrong in [&[][..], &[5, 6]] {
        assert_eq!(machine.finish_host_call(wrong), Err(CallError::Values(call.func)));
    }
    // The upper half of a 32-bit value has no meaning and must not stay.
    machine.finish_host_call(&[7 << 32 | 5]).unwrap();
    assert_eq!(machine.finish_host_call(&[5]), Err(CallError::NotWaiting));
    assert_eq!(machine.tick(), tick + 1);
    assert_eq!(machine.run(u64::MAX), Exit::Finished);
    assert_eq!(machine.results(1), [50]);
}

#[test]
fn a_refused_module_names_the_missing_feature() {
    let unsupported = [
        ("(module (func (drop (v128.const i64x2 0 0))))", "SIMD"),
        ("(module (memory 1) (memory 1))", "multi memory"),
        ("(module (memory i64 1))", "64-bit memory"),
        ("(module (func (return_call 0)))", "tail call"),
        ("(module (memory 1 1 shared))", "threads"),
        ("(module (tag))", "exceptions"),
    ];
    for (text, expected) in unsupported {
        match Module::new(&wat::parse_str(text).unwrap()) {
            Err(ModuleError::Unsupported { feature, .. }) => assert_eq!(feature, expected, "{text}"),
            other => panic!("{text}: {:?}", other.err()),
        }
    }
    let invalid = wat::parse_str("(module (func (result i32)))").unwrap();
    assert!(matches!(Module::new(&invalid), Err(ModuleError::Invalid { .. })));
}

#[test]
fn a_frame_has_at_most_65535_slots() {
    let locals = format!("(module (func {}))", "(local i64)".repeat(49_000));
    assert!(Module::new(&wat::parse_str(locals).unwrap()).is_ok());
    let operands = "(drop)".repeat(30_000);
    let text = format!(
        "(module (func {} {} {operands}))",
        "(local i64)".repeat(49_000),
        "(memory.size)".repeat(30_000)
    )
    .replace("(module", "(module (memory 1)");
    let error = Module::new(&wat::parse_str(text).unwrap()).unwrap_err();
    assert_eq!(error, ModuleError::FrameTooLarge { function: 0 });
}

#[test]
fn a_limit_in_the_past_executes_nothing() {
    let mut machine = started("(module (func (export \"f\") (loop (br 0))))", "f", &[], Limits::default());
    assert_eq!(machine.run(10), Exit::Limit);
    for limit in [0, 5, 10] {
        assert_eq!(machine.run(limit), Exit::Limit);
        assert_eq!(machine.tick(), 10);
    }
}

#[test]
fn values_from_outside_are_checked() {
    let text = "(module (table 1 funcref)
        (func (export \"f\") (param funcref) (table.set (i32.const 0) (local.get 0)) (call_indirect (i32.const 0)))
        (func (export \"id\") (param i32) (result i32) (local.get 0)))";
    let mut store = Store::new(Limits::default());
    let instance = store.instantiate(&module(text), &[]).unwrap();
    let ty = GlobalType { value: ValType::FuncRef, mutable: false };
    assert_eq!(store.add_global(ty, 3), Err(LinkError::Reference));
    assert!(store.add_global(ty, 2).is_ok());
    let Some(Extern::Func(id)) = store.export(instance, "id") else { panic!("no function") };
    let mut machine = Machine::new(store);
    assert_eq!(machine.call(0, &[999]), Err(CallError::Values(0)));
    assert_eq!(machine.call(0, &[]), Err(CallError::Values(0)));
    machine.call(id, &[u64::MAX]).unwrap();
    assert_eq!(machine.run(u64::MAX), Exit::Finished);
    assert_eq!(machine.results(1), [0xffff_ffff]);
}

#[test]
fn memory_and_table_limits_count_all_instances() {
    let text = "(module (memory 2) (table 10 funcref) (func (export \"f\") (result i32 i32)
        (memory.grow (i32.const 1)) (table.grow (ref.null func) (i32.const 1))))";
    let limits = Limits { memory_pages: 5, table_entries: 21, ..Limits::default() };
    let mut store = Store::new(limits);
    let first = store.instantiate(&module(text), &[]).unwrap();
    store.instantiate(&module(text), &[]).unwrap();
    assert_eq!(store.instantiate(&module(text), &[]), Err(LinkError::Limit("memory")));
    let one = MemoryType { initial: 2, maximum: None };
    assert_eq!(store.add_memory(one), Err(LinkError::Limit("memory")));
    let table = TableType { element: ValType::FuncRef, initial: 2, maximum: None };
    assert_eq!(store.add_table(table), Err(LinkError::Limit("table entries")));
    let Some(Extern::Func(func)) = store.export(first, "f") else { panic!("no function") };
    let mut machine = Machine::new(store);
    for expected in [[2, 10], [u64::from(u32::MAX); 2]] {
        machine.call(func, &[]).unwrap();
        assert_eq!(machine.run(u64::MAX), Exit::Finished);
        assert_eq!(machine.results(2), expected);
    }
}

#[test]
fn small_files_stay_small_in_memory() {
    // 50,000 locals in eight bytes, two thousand times
    let mut bytes = b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\x03\xd2\x0f\xd0\x0f".to_vec();
    bytes.extend([0; 2000]);
    let body = [6, 1, 0xd0, 0x86, 3, 0x7f, 0x0b];
    let size = 2 + 2000 * body.len();
    bytes.extend([10, (size & 0x7f) as u8 | 0x80, (size >> 7) as u8, 0xd0, 0x0f]);
    bytes.extend(body.repeat(2000));
    let module = Module::new(&bytes).unwrap();
    assert_eq!(module.functions().len(), 2000);
    for function in module.functions() {
        assert_eq!(function.locals, [(50_000, ValType::I32)]);
    }
    assert_eq!(module.functions()[0].local_types().count(), 50_000);
}

#[test]
fn encodings_of_other_features_are_refused() {
    let refused = [
        // i32.load with the number of a memory
        &[0x41, 0, 0x28, 0x42, 0, 0, 0x1a, 0x0b][..],
        // memory.size with a long zero
        &[0x3f, 0x80, 0, 0x1a, 0x0b],
    ];
    for code in refused {
        let mut bytes = b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\x03\x02\x01\0\x05\x03\x01\0\x01".to_vec();
        let size = code.len() as u8 + 1;
        bytes.extend([10, size + 2, 1, size, 0]);
        bytes.extend(code);
        assert!(Module::new(&bytes).is_err(), "{code:x?}");
    }
}

#[test]
fn too_many_tables_are_refused() {
    let tables = |count| wat::parse_str(format!("(module {})", "(table 0 funcref)".repeat(count))).unwrap();
    assert!(Module::new(&tables(100)).is_ok());
    let Err(ModuleError::Unsupported { feature, .. }) = Module::new(&tables(101)) else { panic!("accepted") };
    assert_eq!(feature, "more than 100 tables");
}

/// Writes the body of a function without parameters and results.
fn with_code(code: &[u8]) -> Vec<u8> {
    let mut bytes = b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\x03\x02\x01\0\x05\x03\x01\0\x01".to_vec();
    // One data segment, which `memory.init` needs, with its number before the code.
    bytes.extend([12, 1, 1]);
    let size = code.len() as u8 + 1;
    bytes.extend([10, size + 2, 1, size, 0]);
    bytes.extend(code);
    bytes.extend([11, 3, 1, 1, 0]);
    bytes
}

/// WebAssembly 2.0 has a zero byte where the number of a memory comes later.
#[test]
fn bulk_instructions_have_a_single_zero_for_the_memory() {
    let accepted: [&[u8]; 4] = [
        &[0xfc, 11, 0],
        // Only the number of the memory must be short.
        &[0xfc, 0x8b, 0, 0],
        &[0xfc, 10, 0, 0],
        &[0xfc, 8, 0x80, 0, 0],
    ];
    let refused: [&[u8]; 4] =
        [&[0xfc, 11, 0x80, 0], &[0xfc, 10, 0x80, 0, 0], &[0xfc, 10, 0, 0x80, 0], &[0xfc, 8, 0, 0x80, 0]];
    let load = |instruction: &[u8]| {
        let code = [&[0x41, 0, 0x41, 0, 0x41, 0], instruction, &[0x0b]].concat();
        Module::new(&with_code(&code))
    };
    for instruction in accepted {
        assert_eq!(load(instruction).err(), None, "{instruction:x?}");
    }
    for instruction in refused {
        let Err(ModuleError::Unsupported { feature, .. }) = load(instruction) else {
            panic!("{instruction:x?} is accepted");
        };
        assert_eq!(feature, "multi memory", "{instruction:x?}");
    }
}

#[test]
fn the_size_of_a_file_does_not_hide_the_missing_feature() {
    // A load with the number of a memory
    let mut bytes = with_code(&[0x41, 0, 0x28, 0x42, 0, 0, 0x1a, 0x0b]);
    // memory.size with a long zero
    let mut other = with_code(&[0x3f, 0x80, 0, 0x1a, 0x0b]);
    for bytes in [&mut bytes, &mut other] {
        for _ in 0..2 {
            let Err(ModuleError::Unsupported { feature, .. }) = Module::new(bytes) else {
                panic!("accepted");
            };
            assert_eq!(feature, "multi memory", "{} bytes", bytes.len());
            // A custom section of 300,000 bytes with an empty name
            bytes.extend([0, 0xe0, 0xa7, 0x12]);
            bytes.extend(vec![0; 300_000]);
        }
    }
    let two = "(module (memory 1) (memory 1) (func (return_call 0)))";
    let error = Module::new(&wat::parse_str(two).unwrap()).unwrap_err();
    assert!(matches!(error, ModuleError::Unsupported { .. }), "{error}");
}

/// Four gigabytes are the end, also if the limit of the store is higher.
#[test]
fn a_memory_never_has_more_than_65536_pages() {
    let text = "(module (memory 1) (func (export \"f\") (param i32) (result i32)
        (memory.grow (local.get 0))))";
    let limits = Limits { memory_pages: 100_000, ..Limits::default() };
    let mut machine = started(text, "f", &[65_536], limits);
    assert_eq!(machine.run(u64::MAX), Exit::Finished);
    assert_eq!(machine.results(1), [u64::from(u32::MAX)]);
    let memory = machine.store.memory(0).unwrap();
    assert_eq!(memory.pages(), 1);
    let mut store = Store::new(limits);
    let ty = MemoryType { initial: 65_537, maximum: None };
    assert_eq!(store.add_memory(ty), Err(LinkError::Limit("memory")));
}

/// A segment is dropped after it was written. If that fails, a function that
/// is already in a shared table can still use it.
#[test]
fn a_segment_that_does_not_fit_stays_usable() {
    let data = "(module (import \"host\" \"table\" (table 2 funcref)) (memory 1)
        (elem (i32.const 0) $f)
        (data (i32.const 65535) \"abc\")
        (func $f (result i32) (memory.init 0 (i32.const 0) (i32.const 0) (i32.const 3))
            (i32.load8_u (i32.const 2))))";
    let elements = "(module (import \"host\" \"table\" (table 2 funcref))
        (elem (i32.const 0) $f)
        (elem (i32.const 1) $f $f)
        (func $f (result i32) (table.init 1 (i32.const 0) (i32.const 0) (i32.const 2)) (i32.const 99)))";
    for (text, trap) in [(data, Trap::MemoryOutOfBounds), (elements, Trap::TableOutOfBounds)] {
        let mut store = Store::new(Limits::default());
        let ty = TableType { element: ValType::FuncRef, initial: 2, maximum: None };
        let table = store.add_table(ty).unwrap();
        assert_eq!(store.instantiate(&module(text), &[table]), Err(LinkError::Trap(trap)));
        let user = "(module (import \"host\" \"table\" (table 2 funcref))
            (func (export \"f\") (result i32) (call_indirect (result i32) (i32.const 0))))";
        let user = store.instantiate(&module(user), &[table]).unwrap();
        let Some(Extern::Func(func)) = store.export(user, "f") else { panic!("no function") };
        let mut machine = Machine::new(store);
        machine.call(func, &[]).unwrap();
        assert_eq!(machine.run(u64::MAX), Exit::Finished, "{text}");
        assert_eq!(machine.results(1), [99]);
    }
}
