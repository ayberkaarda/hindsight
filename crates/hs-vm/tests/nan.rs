//! Every computed NaN must have the canonical bits, whatever the operands are.
//! The official suite only asks for this when the operands are canonical.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a test stops at the first surprise")]

use std::sync::Arc;

use hs_vm::{Exit, Extern, Limits, Machine, Module, Store};

fn evaluate(ty: &str, op: &str, operands: usize, bits: u64) -> u64 {
    let gets: String = (0..operands).map(|local| format!("(local.get {local})")).collect();
    let params = format!("{ty} ").repeat(operands);
    let text = format!("(module (func (export \"f\") (param {params}) (result {ty}) ({ty}.{op} {gets})))");
    let module = Arc::new(Module::new(&wat::parse_str(text).unwrap()).unwrap());
    let mut store = Store::new(Limits::default());
    let instance = store.instantiate(&module, &[]).unwrap();
    let Some(Extern::Func(func)) = store.export(instance, "f") else { panic!("no function") };
    let mut machine = Machine::new(store);
    machine.call(func, &vec![bits; operands]).unwrap();
    assert_eq!(machine.run(u64::MAX), Exit::Finished);
    machine.results(1)[0]
}

#[test]
fn computed_nans_are_canonical() {
    let ops = [
        ("add", 2),
        ("sub", 2),
        ("mul", 2),
        ("div", 2),
        ("min", 2),
        ("max", 2),
        ("sqrt", 1),
        ("ceil", 1),
        ("floor", 1),
        ("trunc", 1),
        ("nearest", 1),
    ];
    let mut wrong = Vec::new();
    for (op, operands) in ops {
        for bits in [0xffff_ffff_fff0_0000, 0x7ff0_0000_0000_0001, 0xfff8_0000_0000_0000] {
            let result = evaluate("f64", op, operands, bits);
            if result != 0x7ff8_0000_0000_0000 {
                wrong.push(format!("f64.{op} {bits:x} = {result:x}"));
            }
        }
        for bits in [0xffff_0000, 0x7f80_0001, 0xffc0_0000] {
            let result = evaluate("f32", op, operands, bits);
            if result != 0x7fc0_0000 {
                wrong.push(format!("f32.{op} {bits:x} = {result:x}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
