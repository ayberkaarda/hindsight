//! Operations with floating-point numbers.

use hs_vm::Op;
use iced_x86::code_asm::*;

use crate::compile::{Compiler, Done};

/// An instruction for `f32` or `f64`.
macro_rules! float {
    ($asm:expr, $double:expr, $single_op:ident, $double_op:ident, $($operand:expr),+) => {
        if $double { $asm.$double_op($($operand),+)? } else { $asm.$single_op($($operand),+)? }
    };
}

const TWO_31: f64 = 2_147_483_648.0;
const TWO_63: f64 = 9_223_372_036_854_775_808.0;

impl Compiler<'_> {
    pub fn float_binary(&mut self, op: Op, d: u16, a: u16, b: u16) -> Done {
        let (_, text) = op.describe();
        let double = text.starts_with("f64");
        let (left, right) = (self.float(a, double)?, self.float(b, double)?);
        match &text[4..] {
            name @ ("eq" | "ne") => {
                self.asm.movaps(xmm0, left)?;
                if name == "eq" {
                    float!(self.asm, double, cmpeqss, cmpeqsd, xmm0, right);
                } else {
                    float!(self.asm, double, cmpneqss, cmpneqsd, xmm0, right);
                }
                self.asm.movd(eax, xmm0)?;
                self.asm.and(eax, 1)?;
                self.store_rax(d)
            }
            name @ ("lt" | "gt" | "le" | "ge") => {
                // With a NaN all flags are set, which looks like "below".
                let (first, second) = if name.starts_with('g') { (left, right) } else { (right, left) };
                self.asm.xor(eax, eax)?;
                float!(self.asm, double, ucomiss, ucomisd, first, second);
                if name.ends_with('t') {
                    self.asm.seta(al)?;
                } else {
                    self.asm.setae(al)?;
                }
                self.store_rax(d)
            }
            "copysign" => {
                if double {
                    self.asm.movq(rax, left)?;
                    self.asm.movq(rcx, right)?;
                    self.asm.btr(rax, 63)?;
                    self.asm.shr(rcx, 63)?;
                    self.asm.shl(rcx, 63)?;
                } else {
                    self.asm.movd(eax, left)?;
                    self.asm.movd(ecx, right)?;
                    self.asm.and(eax, 0x7fff_ffff)?;
                    self.asm.and(ecx, i32::MIN)?;
                }
                self.asm.or(rax, rcx)?;
                self.store_rax(d)
            }
            name => {
                let result = self.float_result(d);
                self.asm.movaps(result, left)?;
                match name {
                    "add" => float!(self.asm, double, addss, addsd, result, right),
                    "sub" => float!(self.asm, double, subss, subsd, result, right),
                    "mul" => float!(self.asm, double, mulss, mulsd, result, right),
                    "div" => float!(self.asm, double, divss, divsd, result, right),
                    _ => {
                        // The instructions of the processor return the second
                        // operand for two zeros and for a NaN, so these cases
                        // are separate.
                        let mut labels = [(); 3].map(|()| self.asm.create_label());
                        let [differ, nan, done] = &mut labels;
                        float!(self.asm, double, ucomiss, ucomisd, result, right);
                        self.asm.jne(*differ)?;
                        self.asm.jp(*nan)?;
                        // The sign of a zero
                        if name == "min" {
                            self.asm.orps(result, right)?;
                        } else {
                            self.asm.andps(result, right)?;
                        }
                        self.asm.jmp(*done)?;
                        self.asm.set_label(nan)?;
                        // Any NaN, because it has all bits of one
                        self.asm.orps(result, right)?;
                        self.asm.jmp(*done)?;
                        self.asm.set_label(differ)?;
                        if name == "min" {
                            float!(self.asm, double, minss, minsd, result, right);
                        } else {
                            float!(self.asm, double, maxss, maxsd, result, right);
                        }
                        self.asm.set_label(done)?;
                    }
                }
                self.canonical(result, double)?;
                self.store_float(d, result)
            }
        }
    }

    pub fn float_unary(&mut self, op: Op, d: u16, a: u16) -> Done {
        let (_, text) = op.describe();
        let (target, name) = text.split_at(4);
        let from_double =
            name.ends_with("f64") || name.contains("_f64_") || (!name.contains('_') && target == "f64.");
        let from_float = !name.contains("_i32") && !name.contains("_i64");
        if from_float && !target.starts_with('f') {
            return self.integer_result(target == "i64.", name, from_double, d, a);
        }
        if !from_float {
            return self.converted_integer(target == "f64.", name, d, a);
        }
        let double = target == "f64.";
        let value = self.float(a, from_double)?;
        match name {
            "abs" | "neg" => {
                if double {
                    self.asm.movq(rax, value)?;
                    if name == "abs" { self.asm.btr(rax, 63)? } else { self.asm.btc(rax, 63)? }
                } else {
                    self.asm.movd(eax, value)?;
                    if name == "abs" { self.asm.btr(eax, 31)? } else { self.asm.btc(eax, 31)? }
                }
                return self.store_rax(d);
            }
            _ => {}
        }
        let result = self.float_result(d);
        // The instructions keep the upper half of the target.
        self.asm.xorps(result, result)?;
        // The lowest bits are the way of rounding; the next one suppresses a
        // signal for inexact results.
        let rounding = match name {
            "nearest" => Some(8),
            "floor" => Some(9),
            "ceil" => Some(10),
            "trunc" => Some(11),
            _ => None,
        };
        match (name, rounding) {
            (_, Some(rounding)) => {
                float!(self.asm, double, roundss, roundsd, result, value, rounding);
            }
            ("sqrt", _) => float!(self.asm, double, sqrtss, sqrtsd, result, value),
            ("demote_f64", _) => self.asm.cvtsd2ss(result, value)?,
            _ => self.asm.cvtss2sd(result, value)?,
        }
        self.canonical(result, double)?;
        self.store_float(d, result)
    }

    fn converted_integer(&mut self, double: bool, name: &str, d: u16, a: u16) -> Done {
        let value = self.integer_value(a)?;
        let result = self.float_result(d);
        self.asm.xorps(result, result)?;
        match name {
            "convert_i32_s" => float!(self.asm, double, cvtsi2ss, cvtsi2sd, result, value.d),
            "convert_i32_u" => {
                self.asm.mov(eax, value.d)?;
                float!(self.asm, double, cvtsi2ss, cvtsi2sd, result, rax);
            }
            "convert_i64_s" => float!(self.asm, double, cvtsi2ss, cvtsi2sd, result, value.q),
            _ => {
                // The processor knows signed numbers only. Half of a large one
                // fits; the lost bit is kept, because it decides the rounding.
                let (mut large, mut done) = (self.asm.create_label(), self.asm.create_label());
                self.asm.mov(rax, value.q)?;
                self.asm.test(rax, rax)?;
                self.asm.js(large)?;
                float!(self.asm, double, cvtsi2ss, cvtsi2sd, result, rax);
                self.asm.jmp(done)?;
                self.asm.set_label(&mut large)?;
                self.asm.mov(ecx, eax)?;
                self.asm.shr(rax, 1)?;
                self.asm.and(ecx, 1)?;
                self.asm.or(rax, rcx)?;
                float!(self.asm, double, cvtsi2ss, cvtsi2sd, result, rax);
                float!(self.asm, double, addss, addsd, result, result);
                self.asm.set_label(&mut done)?;
            }
        }
        self.store_float(d, result)
    }

    /// A number as `f64` in a register.
    fn constant(&mut self, register: AsmRegisterXmm, value: f64) -> Done {
        self.asm.mov(rax, value.to_bits())?;
        self.asm.movq(register, rax)
    }

    /// Conversions to integers. Every `f32` is also an `f64`.
    fn integer_result(&mut self, wide: bool, name: &str, from_double: bool, d: u16, a: u16) -> Done {
        let value = self.float(a, from_double)?;
        if from_double {
            self.asm.movaps(xmm0, value)?;
        } else {
            self.asm.xorps(xmm0, xmm0)?;
            self.asm.cvtss2sd(xmm0, value)?;
        }
        let signed = name.ends_with("_s");
        match (name.starts_with("trunc_sat"), wide, signed) {
            (true, false, _) => {
                let (low, high) = if signed { (-TWO_31, TWO_31 - 1.0) } else { (0.0, 2.0 * TWO_31 - 1.0) };
                let mut done = self.asm.create_label();
                // For a NaN the flags are those of "equal" and "parity".
                self.asm.xor(ecx, ecx)?;
                self.asm.ucomisd(xmm0, xmm0)?;
                self.asm.jp(done)?;
                self.constant(xmm1, low)?;
                self.asm.maxsd(xmm0, xmm1)?;
                self.constant(xmm1, high)?;
                self.asm.minsd(xmm0, xmm1)?;
                self.asm.cvttsd2si(rcx, xmm0)?;
                self.asm.set_label(&mut done)?;
                self.asm.mov(eax, ecx)?;
            }
            (true, true, true) => {
                let mut done = self.asm.create_label();
                self.asm.xor(eax, eax)?;
                self.asm.ucomisd(xmm0, xmm0)?;
                self.asm.jp(done)?;
                // Too large and too small numbers give the smallest integer.
                self.asm.cvttsd2si(rcx, xmm0)?;
                self.constant(xmm1, TWO_63)?;
                self.asm.ucomisd(xmm0, xmm1)?;
                self.asm.mov(rax, i64::MAX)?;
                self.asm.cmovb(rax, rcx)?;
                self.asm.set_label(&mut done)?;
            }
            (true, true, false) => {
                let (mut small, mut done) = (self.asm.create_label(), self.asm.create_label());
                // Zero for a NaN and everything that is not above zero
                self.asm.xorps(xmm1, xmm1)?;
                self.asm.xor(eax, eax)?;
                self.asm.ucomisd(xmm0, xmm1)?;
                self.asm.jbe(done)?;
                self.constant(xmm1, TWO_63)?;
                self.asm.ucomisd(xmm0, xmm1)?;
                self.asm.jb(small)?;
                self.asm.subsd(xmm0, xmm1)?;
                self.asm.cvttsd2si(rcx, xmm0)?;
                self.asm.mov(rax, rcx)?;
                self.asm.btc(rax, 63)?;
                self.asm.test(rcx, rcx)?;
                self.asm.mov(rcx, -1_i64)?;
                self.asm.cmovs(rax, rcx)?;
                self.asm.jmp(done)?;
                self.asm.set_label(&mut small)?;
                self.asm.cvttsd2si(rax, xmm0)?;
                self.asm.set_label(&mut done)?;
            }
            // The other conversions trap if the number does not fit. What does
            // not fit gives the smallest integer.
            (false, false, _) => {
                let otherwise = self.otherwise();
                self.asm.cvttsd2si(rax, xmm0)?;
                if signed {
                    self.asm.movsxd(rcx, eax)?;
                } else {
                    self.asm.mov(ecx, eax)?;
                }
                self.asm.cmp(rcx, rax)?;
                self.asm.jne(otherwise)?;
                self.asm.mov(eax, eax)?;
            }
            (false, true, true) => {
                let otherwise = self.otherwise();
                self.asm.cvttsd2si(rax, xmm0)?;
                self.asm.cmp(rax, 1)?;
                self.asm.jo(otherwise)?;
            }
            (false, true, false) => {
                let otherwise = self.otherwise();
                let (mut small, mut done) = (self.asm.create_label(), self.asm.create_label());
                self.constant(xmm1, TWO_63)?;
                self.asm.ucomisd(xmm0, xmm1)?;
                self.asm.jp(otherwise)?;
                self.asm.jb(small)?;
                self.asm.subsd(xmm0, xmm1)?;
                self.asm.cvttsd2si(rax, xmm0)?;
                self.asm.test(rax, rax)?;
                self.asm.js(otherwise)?;
                self.asm.btc(rax, 63)?;
                self.asm.jmp(done)?;
                self.asm.set_label(&mut small)?;
                self.asm.cvttsd2si(rax, xmm0)?;
                self.asm.test(rax, rax)?;
                self.asm.js(otherwise)?;
                self.asm.set_label(&mut done)?;
            }
        }
        self.store_rax(d)
    }
}
