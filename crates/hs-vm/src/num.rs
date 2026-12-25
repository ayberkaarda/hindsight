//! Number formats and the operations that need more than one Rust operator.
//!
//! A slot is a `u64`. 32-bit values leave the upper half zero, floats are
//! stored as their bits.

use crate::Trap;

/// A type that fits in a slot.
pub(crate) trait Slot: Copy {
    fn from_slot(slot: u64) -> Self;
    fn to_slot(self) -> u64;
}

macro_rules! slot {
    ($($ty:ty: $from:expr, $to:expr;)*) => {$(
        impl Slot for $ty {
            #[inline(always)]
            fn from_slot(slot: u64) -> Self {
                $from(slot)
            }
            #[inline(always)]
            fn to_slot(self) -> u64 {
                $to(self)
            }
        }
    )*};
}

slot! {
    u32: |slot| slot as u32, u64::from;
    i32: |slot| slot as i32, |value: i32| u64::from(value as u32);
    u64: |slot| slot, |value| value;
    i64: |slot| slot as i64, |value| value as u64;
    f32: |slot| f32::from_bits(slot as u32), |value: f32| u64::from(value.to_bits());
    f64: f64::from_bits, f64::to_bits;
    bool: |slot| slot != 0, u64::from;
}

/// Floating-point rules in which WebAssembly differs from Rust.
///
/// The bits of a computed NaN depend on the processor, so every computed NaN
/// is replaced by the canonical one. The test looks at the bits as an integer:
/// the compiler may assume that a computed NaN has any bits it likes, and it
/// did remove a test with `is_nan` after a square root.
pub(crate) trait Float: Copy {
    fn canonical(self) -> Self;
    fn wasm_min(self, other: Self) -> Self;
    fn wasm_max(self, other: Self) -> Self;
}

macro_rules! float {
    ($($ty:ident $canonical:literal),*) => {$(
        impl Float for $ty {
            #[inline(always)]
            fn canonical(self) -> Self {
                let bits = self.to_bits();
                let magnitude = bits << 1;
                if magnitude > $ty::INFINITY.to_bits() << 1 { $ty::from_bits($canonical) } else { self }
            }
            #[inline]
            fn wasm_min(self, other: Self) -> Self {
                if self.is_nan() || other.is_nan() {
                    $ty::from_bits($canonical)
                } else if self == other {
                    // Zeros of both signs are equal; the negative one is smaller.
                    $ty::from_bits(self.to_bits() | other.to_bits())
                } else if self < other { self } else { other }
            }
            #[inline]
            fn wasm_max(self, other: Self) -> Self {
                if self.is_nan() || other.is_nan() {
                    $ty::from_bits($canonical)
                } else if self == other {
                    $ty::from_bits(self.to_bits() & other.to_bits())
                } else if self > other { self } else { other }
            }
        }
    )*};
}

float!(f32 0x7fc0_0000, f64 0x7ff8_0000_0000_0000);

/// The signed integers, as far as division needs them.
pub(crate) trait Signed: Copy + PartialEq {
    const ZERO: Self;
    fn quotient(self, by: Self) -> Option<Self>;
    fn remainder(self, by: Self) -> Self;
}

macro_rules! signed {
    ($($ty:ident),*) => {$(
        impl Signed for $ty {
            const ZERO: Self = 0;
            fn quotient(self, by: Self) -> Option<Self> {
                self.checked_div(by)
            }
            fn remainder(self, by: Self) -> Self {
                self.wrapping_rem(by)
            }
        }
    )*};
}

signed!(i32, i64);

#[inline]
pub(crate) fn div_s<T: Signed>(a: T, b: T) -> Result<T, Trap> {
    if b == T::ZERO { Err(Trap::DivisionByZero) } else { a.quotient(b).ok_or(Trap::IntegerOverflow) }
}

#[inline]
pub(crate) fn rem_s<T: Signed>(a: T, b: T) -> Result<T, Trap> {
    if b == T::ZERO { Err(Trap::DivisionByZero) } else { Ok(a.remainder(b)) }
}

const TWO_63: f64 = 9_223_372_036_854_775_808.0;

/// Checks that the value without its fraction is above `low` and below `high`.
#[inline]
fn in_range(value: f64, low: f64, high: f64) -> Result<f64, Trap> {
    if value.is_nan() {
        return Err(Trap::InvalidConversion);
    }
    let whole = value.trunc();
    if whole >= low && whole < high { Ok(whole) } else { Err(Trap::IntegerOverflow) }
}

#[inline]
pub(crate) fn trunc_i32_s(value: f64) -> Result<i32, Trap> {
    in_range(value, -2_147_483_648.0, 2_147_483_648.0).map(|whole| whole as i32)
}

#[inline]
pub(crate) fn trunc_i32_u(value: f64) -> Result<u32, Trap> {
    in_range(value, 0.0, 4_294_967_296.0).map(|whole| whole as u32)
}

#[inline]
pub(crate) fn trunc_i64_s(value: f64) -> Result<i64, Trap> {
    in_range(value, -TWO_63, TWO_63).map(|whole| whole as i64)
}

#[inline]
pub(crate) fn trunc_i64_u(value: f64) -> Result<u64, Trap> {
    in_range(value, 0.0, 2.0 * TWO_63).map(|whole| whole as u64)
}
