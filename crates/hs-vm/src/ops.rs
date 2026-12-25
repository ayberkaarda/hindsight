//! The table of numeric and memory instructions.
//!
//! Every instruction with regular operands appears here once, with its text
//! name and its meaning. The instruction set, the lowering, the interpreter
//! and the disassembler are all generated from this table, so they cannot
//! disagree about it.
//!
//! Groups:
//!
//! - `cmp`: integer comparison. Next to the plain form it has forms with an
//!   immediate operand and forms that branch. The last name is the opposite
//!   comparison, used to branch when the condition is false.
//! - `int`: integer operation with a form that takes an immediate operand.
//! - `try_int`: the same, but it can trap.
//! - `float`: operation with two floating-point operands.
//! - `unary` and `try_unary`: one operand.
//! - `load` and `store`: one memory access of the given width.

/// Calls the macro `$callback` with the whole table.
macro_rules! with_ops {
    ($callback:ident) => {
        $callback! {
            cmp {
                I32Eq I32EqImm BrI32Eq BrI32EqImm "i32.eq" u32 (a, b) => a == b, not I32Ne BrI32Ne BrI32NeImm;
                I32Ne I32NeImm BrI32Ne BrI32NeImm "i32.ne" u32 (a, b) => a != b, not I32Eq BrI32Eq BrI32EqImm;
                I32LtS I32LtSImm BrI32LtS BrI32LtSImm "i32.lt_s" i32 (a, b) => a < b, not I32GeS BrI32GeS BrI32GeSImm;
                I32LtU I32LtUImm BrI32LtU BrI32LtUImm "i32.lt_u" u32 (a, b) => a < b, not I32GeU BrI32GeU BrI32GeUImm;
                I32GtS I32GtSImm BrI32GtS BrI32GtSImm "i32.gt_s" i32 (a, b) => a > b, not I32LeS BrI32LeS BrI32LeSImm;
                I32GtU I32GtUImm BrI32GtU BrI32GtUImm "i32.gt_u" u32 (a, b) => a > b, not I32LeU BrI32LeU BrI32LeUImm;
                I32LeS I32LeSImm BrI32LeS BrI32LeSImm "i32.le_s" i32 (a, b) => a <= b, not I32GtS BrI32GtS BrI32GtSImm;
                I32LeU I32LeUImm BrI32LeU BrI32LeUImm "i32.le_u" u32 (a, b) => a <= b, not I32GtU BrI32GtU BrI32GtUImm;
                I32GeS I32GeSImm BrI32GeS BrI32GeSImm "i32.ge_s" i32 (a, b) => a >= b, not I32LtS BrI32LtS BrI32LtSImm;
                I32GeU I32GeUImm BrI32GeU BrI32GeUImm "i32.ge_u" u32 (a, b) => a >= b, not I32LtU BrI32LtU BrI32LtUImm;
                I64Eq I64EqImm BrI64Eq BrI64EqImm "i64.eq" u64 (a, b) => a == b, not I64Ne BrI64Ne BrI64NeImm;
                I64Ne I64NeImm BrI64Ne BrI64NeImm "i64.ne" u64 (a, b) => a != b, not I64Eq BrI64Eq BrI64EqImm;
                I64LtS I64LtSImm BrI64LtS BrI64LtSImm "i64.lt_s" i64 (a, b) => a < b, not I64GeS BrI64GeS BrI64GeSImm;
                I64LtU I64LtUImm BrI64LtU BrI64LtUImm "i64.lt_u" u64 (a, b) => a < b, not I64GeU BrI64GeU BrI64GeUImm;
                I64GtS I64GtSImm BrI64GtS BrI64GtSImm "i64.gt_s" i64 (a, b) => a > b, not I64LeS BrI64LeS BrI64LeSImm;
                I64GtU I64GtUImm BrI64GtU BrI64GtUImm "i64.gt_u" u64 (a, b) => a > b, not I64LeU BrI64LeU BrI64LeUImm;
                I64LeS I64LeSImm BrI64LeS BrI64LeSImm "i64.le_s" i64 (a, b) => a <= b, not I64GtS BrI64GtS BrI64GtSImm;
                I64LeU I64LeUImm BrI64LeU BrI64LeUImm "i64.le_u" u64 (a, b) => a <= b, not I64GtU BrI64GtU BrI64GtUImm;
                I64GeS I64GeSImm BrI64GeS BrI64GeSImm "i64.ge_s" i64 (a, b) => a >= b, not I64LtS BrI64LtS BrI64LtSImm;
                I64GeU I64GeUImm BrI64GeU BrI64GeUImm "i64.ge_u" u64 (a, b) => a >= b, not I64LtU BrI64LtU BrI64LtUImm;
            }
            int {
                I32Add I32AddImm "i32.add" u32 (a, b) => a.wrapping_add(b);
                I32Sub I32SubImm "i32.sub" u32 (a, b) => a.wrapping_sub(b);
                I32Mul I32MulImm "i32.mul" u32 (a, b) => a.wrapping_mul(b);
                I32And I32AndImm "i32.and" u32 (a, b) => a & b;
                I32Or I32OrImm "i32.or" u32 (a, b) => a | b;
                I32Xor I32XorImm "i32.xor" u32 (a, b) => a ^ b;
                I32Shl I32ShlImm "i32.shl" u32 (a, b) => a.wrapping_shl(b);
                I32ShrS I32ShrSImm "i32.shr_s" i32 (a, b) => a.wrapping_shr(b as u32);
                I32ShrU I32ShrUImm "i32.shr_u" u32 (a, b) => a.wrapping_shr(b);
                I32Rotl I32RotlImm "i32.rotl" u32 (a, b) => a.rotate_left(b & 31);
                I32Rotr I32RotrImm "i32.rotr" u32 (a, b) => a.rotate_right(b & 31);
                I64Add I64AddImm "i64.add" u64 (a, b) => a.wrapping_add(b);
                I64Sub I64SubImm "i64.sub" u64 (a, b) => a.wrapping_sub(b);
                I64Mul I64MulImm "i64.mul" u64 (a, b) => a.wrapping_mul(b);
                I64And I64AndImm "i64.and" u64 (a, b) => a & b;
                I64Or I64OrImm "i64.or" u64 (a, b) => a | b;
                I64Xor I64XorImm "i64.xor" u64 (a, b) => a ^ b;
                I64Shl I64ShlImm "i64.shl" u64 (a, b) => a.wrapping_shl(b as u32);
                I64ShrS I64ShrSImm "i64.shr_s" i64 (a, b) => a.wrapping_shr(b as u32);
                I64ShrU I64ShrUImm "i64.shr_u" u64 (a, b) => a.wrapping_shr(b as u32);
                I64Rotl I64RotlImm "i64.rotl" u64 (a, b) => a.rotate_left((b & 63) as u32);
                I64Rotr I64RotrImm "i64.rotr" u64 (a, b) => a.rotate_right((b & 63) as u32);
            }
            try_int {
                I32DivS I32DivSImm "i32.div_s" i32 (a, b) => num::div_s(a, b);
                I32DivU I32DivUImm "i32.div_u" u32 (a, b) => a.checked_div(b).ok_or(Trap::DivisionByZero);
                I32RemS I32RemSImm "i32.rem_s" i32 (a, b) => num::rem_s(a, b);
                I32RemU I32RemUImm "i32.rem_u" u32 (a, b) => a.checked_rem(b).ok_or(Trap::DivisionByZero);
                I64DivS I64DivSImm "i64.div_s" i64 (a, b) => num::div_s(a, b);
                I64DivU I64DivUImm "i64.div_u" u64 (a, b) => a.checked_div(b).ok_or(Trap::DivisionByZero);
                I64RemS I64RemSImm "i64.rem_s" i64 (a, b) => num::rem_s(a, b);
                I64RemU I64RemUImm "i64.rem_u" u64 (a, b) => a.checked_rem(b).ok_or(Trap::DivisionByZero);
            }
            float {
                F32Eq "f32.eq" f32 (a, b) => a == b;
                F32Ne "f32.ne" f32 (a, b) => a != b;
                F32Lt "f32.lt" f32 (a, b) => a < b;
                F32Gt "f32.gt" f32 (a, b) => a > b;
                F32Le "f32.le" f32 (a, b) => a <= b;
                F32Ge "f32.ge" f32 (a, b) => a >= b;
                F64Eq "f64.eq" f64 (a, b) => a == b;
                F64Ne "f64.ne" f64 (a, b) => a != b;
                F64Lt "f64.lt" f64 (a, b) => a < b;
                F64Gt "f64.gt" f64 (a, b) => a > b;
                F64Le "f64.le" f64 (a, b) => a <= b;
                F64Ge "f64.ge" f64 (a, b) => a >= b;
                F32Add "f32.add" f32 (a, b) => (a + b).canonical();
                F32Sub "f32.sub" f32 (a, b) => (a - b).canonical();
                F32Mul "f32.mul" f32 (a, b) => (a * b).canonical();
                F32Div "f32.div" f32 (a, b) => (a / b).canonical();
                F32Min "f32.min" f32 (a, b) => a.wasm_min(b);
                F32Max "f32.max" f32 (a, b) => a.wasm_max(b);
                F32Copysign "f32.copysign" f32 (a, b) => a.copysign(b);
                F64Add "f64.add" f64 (a, b) => (a + b).canonical();
                F64Sub "f64.sub" f64 (a, b) => (a - b).canonical();
                F64Mul "f64.mul" f64 (a, b) => (a * b).canonical();
                F64Div "f64.div" f64 (a, b) => (a / b).canonical();
                F64Min "f64.min" f64 (a, b) => a.wasm_min(b);
                F64Max "f64.max" f64 (a, b) => a.wasm_max(b);
                F64Copysign "f64.copysign" f64 (a, b) => a.copysign(b);
            }
            unary {
                I32Eqz "i32.eqz" u32 (a) => a == 0;
                I32Clz "i32.clz" u32 (a) => a.leading_zeros();
                I32Ctz "i32.ctz" u32 (a) => a.trailing_zeros();
                I32Popcnt "i32.popcnt" u32 (a) => a.count_ones();
                I64Eqz "i64.eqz" u64 (a) => a == 0;
                I64Clz "i64.clz" u64 (a) => u64::from(a.leading_zeros());
                I64Ctz "i64.ctz" u64 (a) => u64::from(a.trailing_zeros());
                I64Popcnt "i64.popcnt" u64 (a) => u64::from(a.count_ones());
                I32Extend8S "i32.extend8_s" u32 (a) => i32::from(a as i8);
                I32Extend16S "i32.extend16_s" u32 (a) => i32::from(a as i16);
                I64Extend8S "i64.extend8_s" u64 (a) => i64::from(a as i8);
                I64Extend16S "i64.extend16_s" u64 (a) => i64::from(a as i16);
                I64Extend32S "i64.extend32_s" u64 (a) => i64::from(a as i32);
                I32WrapI64 "i32.wrap_i64" u64 (a) => a as u32;
                I64ExtendI32S "i64.extend_i32_s" i32 (a) => i64::from(a);
                I64ExtendI32U "i64.extend_i32_u" u32 (a) => u64::from(a);
                F32Abs "f32.abs" f32 (a) => a.abs();
                F32Neg "f32.neg" f32 (a) => -a;
                F32Ceil "f32.ceil" f32 (a) => a.ceil().canonical();
                F32Floor "f32.floor" f32 (a) => a.floor().canonical();
                F32Trunc "f32.trunc" f32 (a) => a.trunc().canonical();
                F32Nearest "f32.nearest" f32 (a) => a.round_ties_even().canonical();
                F32Sqrt "f32.sqrt" f32 (a) => a.sqrt().canonical();
                F64Abs "f64.abs" f64 (a) => a.abs();
                F64Neg "f64.neg" f64 (a) => -a;
                F64Ceil "f64.ceil" f64 (a) => a.ceil().canonical();
                F64Floor "f64.floor" f64 (a) => a.floor().canonical();
                F64Trunc "f64.trunc" f64 (a) => a.trunc().canonical();
                F64Nearest "f64.nearest" f64 (a) => a.round_ties_even().canonical();
                F64Sqrt "f64.sqrt" f64 (a) => a.sqrt().canonical();
                F32ConvertI32S "f32.convert_i32_s" i32 (a) => a as f32;
                F32ConvertI32U "f32.convert_i32_u" u32 (a) => a as f32;
                F32ConvertI64S "f32.convert_i64_s" i64 (a) => a as f32;
                F32ConvertI64U "f32.convert_i64_u" u64 (a) => a as f32;
                F32DemoteF64 "f32.demote_f64" f64 (a) => (a as f32).canonical();
                F64ConvertI32S "f64.convert_i32_s" i32 (a) => f64::from(a);
                F64ConvertI32U "f64.convert_i32_u" u32 (a) => f64::from(a);
                F64ConvertI64S "f64.convert_i64_s" i64 (a) => a as f64;
                F64ConvertI64U "f64.convert_i64_u" u64 (a) => a as f64;
                F64PromoteF32 "f64.promote_f32" f32 (a) => f64::from(a).canonical();
                I32TruncSatF32S "i32.trunc_sat_f32_s" f32 (a) => a as i32;
                I32TruncSatF32U "i32.trunc_sat_f32_u" f32 (a) => a as u32;
                I32TruncSatF64S "i32.trunc_sat_f64_s" f64 (a) => a as i32;
                I32TruncSatF64U "i32.trunc_sat_f64_u" f64 (a) => a as u32;
                I64TruncSatF32S "i64.trunc_sat_f32_s" f32 (a) => a as i64;
                I64TruncSatF32U "i64.trunc_sat_f32_u" f32 (a) => a as u64;
                I64TruncSatF64S "i64.trunc_sat_f64_s" f64 (a) => a as i64;
                I64TruncSatF64U "i64.trunc_sat_f64_u" f64 (a) => a as u64;
            }
            try_unary {
                I32TruncF32S "i32.trunc_f32_s" f32 (a) => num::trunc_i32_s(f64::from(a));
                I32TruncF32U "i32.trunc_f32_u" f32 (a) => num::trunc_i32_u(f64::from(a));
                I32TruncF64S "i32.trunc_f64_s" f64 (a) => num::trunc_i32_s(a);
                I32TruncF64U "i32.trunc_f64_u" f64 (a) => num::trunc_i32_u(a);
                I64TruncF32S "i64.trunc_f32_s" f32 (a) => num::trunc_i64_s(f64::from(a));
                I64TruncF32U "i64.trunc_f32_u" f32 (a) => num::trunc_i64_u(f64::from(a));
                I64TruncF64S "i64.trunc_f64_s" f64 (a) => num::trunc_i64_s(a);
                I64TruncF64U "i64.trunc_f64_u" f64 (a) => num::trunc_i64_u(a);
            }
            load {
                I32Load "i32.load" 4 (b) => u32::from_le_bytes(b);
                I64Load "i64.load" 8 (b) => u64::from_le_bytes(b);
                F32Load "f32.load" 4 (b) => u32::from_le_bytes(b);
                F64Load "f64.load" 8 (b) => u64::from_le_bytes(b);
                I32Load8S "i32.load8_s" 1 (b) => i32::from(i8::from_le_bytes(b));
                I32Load8U "i32.load8_u" 1 (b) => u32::from(u8::from_le_bytes(b));
                I32Load16S "i32.load16_s" 2 (b) => i32::from(i16::from_le_bytes(b));
                I32Load16U "i32.load16_u" 2 (b) => u32::from(u16::from_le_bytes(b));
                I64Load8S "i64.load8_s" 1 (b) => i64::from(i8::from_le_bytes(b));
                I64Load8U "i64.load8_u" 1 (b) => u64::from(u8::from_le_bytes(b));
                I64Load16S "i64.load16_s" 2 (b) => i64::from(i16::from_le_bytes(b));
                I64Load16U "i64.load16_u" 2 (b) => u64::from(u16::from_le_bytes(b));
                I64Load32S "i64.load32_s" 4 (b) => i64::from(i32::from_le_bytes(b));
                I64Load32U "i64.load32_u" 4 (b) => u64::from(u32::from_le_bytes(b));
            }
            store {
                I32Store "i32.store" 4 (v) => (v as u32).to_le_bytes();
                I64Store "i64.store" 8 (v) => v.to_le_bytes();
                F32Store "f32.store" 4 (v) => (v as u32).to_le_bytes();
                F64Store "f64.store" 8 (v) => v.to_le_bytes();
                I32Store8 "i32.store8" 1 (v) => (v as u8).to_le_bytes();
                I32Store16 "i32.store16" 2 (v) => (v as u16).to_le_bytes();
                I64Store8 "i64.store8" 1 (v) => (v as u8).to_le_bytes();
                I64Store16 "i64.store16" 2 (v) => (v as u16).to_le_bytes();
                I64Store32 "i64.store32" 4 (v) => (v as u32).to_le_bytes();
            }
        }
    };
}

pub(crate) use with_ops;
