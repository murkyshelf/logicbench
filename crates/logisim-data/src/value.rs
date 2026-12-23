use crate::BitWidth;
use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;

pub const DEFAULT_TRUE_CHAR: char = '1';
pub const DEFAULT_FALSE_CHAR: char = '0';
pub const DEFAULT_UNKNOWN_CHAR: char = 'U';
pub const DEFAULT_ERROR_CHAR: char = 'E';
pub const DEFAULT_DONTCARE_CHAR: char = '-';

#[derive(Debug, Error)]
#[error("invalid logic value string: {0}")]
pub struct ValueParseError(pub String);

/// 4-value logic signal up to 64 bits wide (`0..=64`).
///
/// Invariants:
/// - All bits outside `0..width` in `error`, `unknown`, `value` are 0.
/// - Bit priority: `error` overrides `unknown`, which overrides `value`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Value {
    width: u8,
    error: u64,
    unknown: u64,
    value: u64,
}

impl Value {
    pub const NIL: Self = Self {
        width: 0,
        error: 0,
        unknown: 0,
        value: 0,
    };
    pub const FALSE: Self = Self {
        width: 1,
        error: 0,
        unknown: 0,
        value: 0,
    };
    pub const TRUE: Self = Self {
        width: 1,
        error: 0,
        unknown: 0,
        value: 1,
    };
    pub const UNKNOWN: Self = Self {
        width: 1,
        error: 0,
        unknown: 1,
        value: 0,
    };
    pub const ERROR: Self = Self {
        width: 1,
        error: 1,
        unknown: 0,
        value: 0,
    };

    #[inline]
    pub const fn mask_for(width: u8) -> u64 {
        if width == 0 {
            0
        } else if width >= 64 {
            u64::MAX
        } else {
            (1u64 << width) - 1
        }
    }

    /// Creates a normalized `Value` enforcing width and bit-state priority (`E > U > V`).
    #[inline]
    pub const fn create(width: u8, error: u64, unknown: u64, value: u64) -> Self {
        if width == 0 {
            return Self::NIL;
        }
        let w = if width > 64 { 64 } else { width };
        if w == 1 {
            if (error & 1) != 0 {
                return Self::ERROR;
            } else if (unknown & 1) != 0 {
                return Self::UNKNOWN;
            } else if (value & 1) != 0 {
                return Self::TRUE;
            } else {
                return Self::FALSE;
            }
        }
        let mask = Self::mask_for(w);
        let e = error & mask;
        let u = unknown & mask & !e;
        let v = value & mask & !u & !e;
        Self {
            width: w,
            error: e,
            unknown: u,
            value: v,
        }
    }

    #[inline]
    pub const fn create_known(width: BitWidth, value: u64) -> Self {
        Self::create(width.width(), 0, 0, value)
    }

    #[inline]
    pub const fn create_known_u8(width: u8, value: u64) -> Self {
        Self::create(width, 0, 0, value)
    }

    #[inline]
    pub const fn create_unknown(width: BitWidth) -> Self {
        Self::create(width.width(), 0, u64::MAX, 0)
    }

    #[inline]
    pub const fn create_unknown_u8(width: u8) -> Self {
        Self::create(width, 0, u64::MAX, 0)
    }

    #[inline]
    pub const fn create_error(width: BitWidth) -> Self {
        Self::create(width.width(), u64::MAX, 0, 0)
    }

    #[inline]
    pub const fn create_error_u8(width: u8) -> Self {
        Self::create(width, u64::MAX, 0, 0)
    }

    #[inline]
    pub fn from_f32(v: f32) -> Self {
        Self::create(32, 0, 0, v.to_bits() as u64)
    }

    #[inline]
    pub fn from_f64(v: f64) -> Self {
        Self::create(64, 0, 0, v.to_bits())
    }

    /// Creates an 8/16/32/64-bit float `Value` matching Java `Value.createKnown(BitWidth, double)`.
    pub fn from_float_width(width: u8, v: f64) -> Self {
        match width {
            8 => Self::create(8, 0, 0, f32_to_minifloat143(v as f32) as u64),
            16 => Self::create(16, 0, 0, f32_to_fp16(v as f32) as u64),
            32 => Self::from_f32(v as f32),
            64 => Self::from_f64(v),
            _ => Self::ERROR,
        }
    }

    /// Builds a multi-bit `Value` from a slice of 1-bit `Value`s (index `0` is LSB).
    pub fn from_bits(bits: &[Value]) -> Self {
        if bits.is_empty() {
            return Self::NIL;
        }
        if bits.len() == 1 {
            return bits[0];
        }
        assert!(bits.len() <= 64, "cannot have more than 64 bits in Value");
        let mut e = 0u64;
        let mut u = 0u64;
        let mut v = 0u64;
        for (i, &b) in bits.iter().enumerate() {
            let m = 1u64 << i;
            if b == Self::TRUE {
                v |= m;
            } else if b == Self::FALSE {
                // 0
            } else if b == Self::UNKNOWN {
                u |= m;
            } else if b == Self::ERROR {
                e |= m;
            } else if b.width != 1 {
                panic!("from_bits expects 1-bit Values");
            }
        }
        Self::create(bits.len() as u8, e, u, v)
    }

    /// Repeats a 1-bit `Value` across `bits` bits.
    pub fn repeat(base: Value, bits: u8) -> Self {
        assert_eq!(base.width, 1, "repeat requires a 1-bit Value");
        if bits == 0 {
            return Self::NIL;
        }
        if bits == 1 {
            return base;
        }
        let mask = Self::mask_for(bits);
        if base == Self::TRUE {
            Self::create(bits, 0, 0, mask)
        } else if base == Self::FALSE {
            Self::create(bits, 0, 0, 0)
        } else if base == Self::UNKNOWN {
            Self::create(bits, 0, mask, 0)
        } else {
            Self::create(bits, mask, 0, 0)
        }
    }

    #[inline]
    pub const fn width(self) -> u8 {
        self.width
    }

    #[inline]
    pub fn bit_width(self) -> BitWidth {
        BitWidth::create(self.width)
    }

    #[inline]
    pub const fn error_mask(self) -> u64 {
        self.error
    }

    #[inline]
    pub const fn unknown_mask(self) -> u64 {
        self.unknown
    }

    #[inline]
    pub const fn value_bits(self) -> u64 {
        self.value
    }

    #[inline]
    pub const fn is_error_value(self) -> bool {
        self.error != 0
    }

    #[inline]
    pub const fn is_fully_defined(self) -> bool {
        self.width > 0 && self.error == 0 && self.unknown == 0
    }

    #[inline]
    pub const fn is_unknown(self) -> bool {
        self.error == 0 && self.unknown == Self::mask_for(self.width)
    }

    #[inline]
    pub const fn equal(a: Self, b: Self) -> bool {
        if a.width == 0 && b.width == 0 {
            true
        } else {
            a.width == b.width
                && a.error == b.error
                && a.unknown == b.unknown
                && a.value == b.value
        }
    }

    #[inline]
    pub const fn get(self, which: usize) -> Self {
        if which >= self.width as usize {
            return Self::ERROR;
        }
        let mask = 1u64 << which;
        if (self.error & mask) != 0 {
            Self::ERROR
        } else if (self.unknown & mask) != 0 {
            Self::UNKNOWN
        } else if (self.value & mask) != 0 {
            Self::TRUE
        } else {
            Self::FALSE
        }
    }

    pub fn bits(self) -> Vec<Self> {
        (0..self.width as usize).map(|i| self.get(i)).collect()
    }

    #[inline]
    pub fn set(self, which: usize, val: Self) -> Self {
        assert_eq!(val.width, 1, "cannot set multi-bit value");
        assert!(which < self.width as usize, "bit index out of range");
        if self.width == 1 {
            return val;
        }
        let mask = !(1u64 << which);
        Self::create(
            self.width,
            (self.error & mask) | (val.error << which),
            (self.unknown & mask) | (val.unknown << which),
            (self.value & mask) | (val.value << which),
        )
    }

    /// Four-value AND matching Java `Value.and`.
    pub const fn and(self, other: Self) -> Self {
        if self.width == 1 && other.width == 1 {
            if self.is_false_1() || other.is_false_1() {
                Self::FALSE
            } else if self.is_true_1() && other.is_true_1() {
                Self::TRUE
            } else {
                Self::ERROR
            }
        } else {
            let false0 = !self.value & !self.error & !self.unknown;
            let false1 = !other.value & !other.error & !other.unknown;
            let falses = false0 | false1;
            let w = if self.width >= other.width {
                self.width
            } else {
                other.width
            };
            Self::create(
                w,
                (self.error | other.error | self.unknown | other.unknown) & !falses,
                0,
                self.value & other.value,
            )
        }
    }

    /// Four-value OR matching Java `Value.or`.
    pub const fn or(self, other: Self) -> Self {
        if self.width == 1 && other.width == 1 {
            if self.is_true_1() || other.is_true_1() {
                Self::TRUE
            } else if self.is_false_1() && other.is_false_1() {
                Self::FALSE
            } else {
                Self::ERROR
            }
        } else {
            let true0 = self.value & !self.error & !self.unknown;
            let true1 = other.value & !other.error & !other.unknown;
            let trues = true0 | true1;
            let w = if self.width >= other.width {
                self.width
            } else {
                other.width
            };
            Self::create(
                w,
                (self.error | other.error | self.unknown | other.unknown) & !trues,
                0,
                self.value | other.value,
            )
        }
    }

    /// Four-value XOR matching Java `Value.xor`.
    pub const fn xor(self, other: Self) -> Self {
        if self.width <= 1 && other.width <= 1 {
            if self.width == 0 || other.width == 0 {
                return Self::ERROR;
            }
            if self.error != 0 || other.error != 0 || self.unknown != 0 || other.unknown != 0 {
                return Self::ERROR;
            }
            if self.value == other.value {
                Self::FALSE
            } else {
                Self::TRUE
            }
        } else {
            let w = if self.width >= other.width {
                self.width
            } else {
                other.width
            };
            Self::create(
                w,
                self.error | other.error | self.unknown | other.unknown,
                0,
                self.value ^ other.value,
            )
        }
    }

    /// Four-value NOT matching Java `Value.not`.
    pub const fn not(self) -> Self {
        if self.width <= 1 {
            if self.is_true_1() {
                Self::FALSE
            } else if self.is_false_1() {
                Self::TRUE
            } else {
                Self::ERROR
            }
        } else {
            Self::create(self.width, self.error | self.unknown, 0, !self.value)
        }
    }

    /// Tristate control buffer semantics (`this.controls(other)`).
    pub const fn controls(self, other: Self) -> Self {
        if self.width == 1 {
            if self.is_false_1() {
                Self::create(other.width, 0, u64::MAX, 0)
            } else if self.is_true_1() || self.is_unknown_1() {
                other
            } else {
                Self::create(other.width, u64::MAX, 0, 0)
            }
        } else if self.width != other.width {
            Self::create(other.width, u64::MAX, 0, 0)
        } else {
            let enabled = (self.value | self.unknown) & !self.error;
            let disabled = !self.value & !self.unknown & !self.error;
            Self::create(
                other.width,
                self.error | (other.error & !disabled),
                disabled | other.unknown,
                enabled & other.value,
            )
        }
    }

    /// Wire resolution combining two driven values (`Value.combine`).
    pub const fn combine(self, other: Self) -> Self {
        if self.width == 0 {
            return other;
        }
        if other.width == 0 {
            return self;
        }
        if self.width == 1 && other.width == 1 {
            if self.error == other.error
                && self.unknown == other.unknown
                && self.value == other.value
            {
                return self;
            }
            if self.is_unknown_1() {
                return other;
            }
            if other.is_unknown_1() {
                return self;
            }
            return Self::ERROR;
        }
        if self.width == other.width {
            let disagree = (self.value ^ other.value) & !(self.unknown | other.unknown);
            Self::create(
                self.width,
                self.error | other.error | disagree,
                self.unknown & other.unknown,
                self.value | other.value,
            )
        } else {
            let this_known = !self.unknown & Self::mask_for(self.width);
            let other_known = !other.unknown & Self::mask_for(other.width);
            let disagree = (self.value ^ other.value) & this_known & other_known;
            let w = if self.width >= other.width {
                self.width
            } else {
                other.width
            };
            Self::create(
                w,
                self.error | other.error | disagree,
                !this_known & !other_known,
                self.value | other.value,
            )
        }
    }

    /// Combines an iterator of same-width driven values (`Value.combineLikeWidths`).
    pub fn combine_like_widths(width: u8, vals: impl IntoIterator<Item = Value>) -> Value {
        let mut iter = vals.into_iter().filter(|v| v.width > 0);
        let Some(first) = iter.next() else {
            return Self::create_unknown_u8(width);
        };
        assert_eq!(first.width, width, "mismatched widths in combine_like_widths");
        let mut err = first.error;
        let mut unk = first.unknown;
        let mut val = first.value;
        for v in iter {
            assert_eq!(v.width, width, "mismatched widths in combine_like_widths");
            let disagree = (val ^ v.value) & !(unk | v.unknown);
            err |= v.error | disagree;
            unk &= v.unknown;
            val |= v.value;
        }
        Self::create(width, err, unk, val)
    }

    pub const fn extend_width(self, new_width: u8, others: Self) -> Self {
        if self.width == new_width {
            return self;
        }
        if new_width < self.width {
            return Self::create(new_width, self.error, self.unknown, self.value);
        }
        let mask_inverse = if self.width >= 64 {
            0
        } else {
            u64::MAX << self.width
        };
        if others.is_error_1() {
            Self::create(new_width, self.error | mask_inverse, self.unknown, self.value)
        } else if others.is_false_1() {
            Self::create(new_width, self.error, self.unknown, self.value)
        } else if others.is_true_1() {
            Self::create(new_width, self.error, self.unknown, self.value | mask_inverse)
        } else {
            Self::create(new_width, self.error, self.unknown | mask_inverse, self.value)
        }
    }

    pub const fn pull_towards_bits(self, other: Self) -> Self {
        if self.width == 0 || self.unknown == 0 || other.width == 0 {
            return self;
        }
        let e = self.error | (self.unknown & other.error);
        let v = self.value | (self.unknown & other.value);
        let upper = if other.width >= 64 {
            0
        } else {
            u64::MAX << other.width
        };
        let u = self.unknown & (other.unknown | upper);
        Self::create(self.width, e, u, v)
    }

    pub fn pull_each_bit_towards(self, bit: Self) -> Self {
        if self.width == 0 || self.unknown == 0 || bit.width == 0 {
            return self;
        }
        if bit == Self::ERROR {
            Self::create(self.width, self.error | self.unknown, 0, self.value)
        } else if bit == Self::TRUE {
            Self::create(self.width, self.error, 0, self.value | self.unknown)
        } else if bit == Self::FALSE {
            Self::create(self.width, self.error, 0, self.value)
        } else if bit == Self::UNKNOWN {
            self
        } else {
            panic!("pull value must be 1, 0, U, or E");
        }
    }

    /// Wildcard compatibility check used in `TestVector` verification (`this` unknowns act as wildcards).
    #[inline]
    pub const fn compatible(self, other: Self) -> bool {
        self.width == other.width
            && self.error == other.error
            && self.value == (other.value & !self.unknown)
            && self.unknown == (other.unknown | self.unknown)
    }

    #[inline]
    pub const fn to_u64_or_neg1(self) -> i64 {
        if self.error != 0 || self.unknown != 0 {
            -1
        } else {
            self.value as i64
        }
    }

    #[inline]
    pub const fn to_u64(self) -> Option<u64> {
        if self.is_fully_defined() {
            Some(self.value)
        } else {
            None
        }
    }

    #[inline]
    pub const fn to_sign_extended_i64(self) -> i64 {
        if self.error != 0 || self.unknown != 0 {
            return -1;
        }
        if self.width == 0 || self.width >= 64 {
            return self.value as i64;
        }
        let shift = 64 - self.width;
        ((self.value << shift) as i64) >> shift
    }

    #[inline]
    pub fn to_i128(self, unsigned: bool) -> i128 {
        let mask = Self::mask_for(self.width);
        let v = self.value & mask;
        if unsigned || self.width == 0 {
            v as i128
        } else if ((v >> (self.width - 1)) & 1) != 0 {
            (v | !mask) as i64 as i128
        } else {
            v as i128
        }
    }

    pub fn to_f32(self) -> f32 {
        if self.error != 0 || self.unknown != 0 || self.width != 32 {
            f32::NAN
        } else {
            f32::from_bits(self.value as u32)
        }
    }

    pub fn to_f64(self) -> f64 {
        if self.error != 0 || self.unknown != 0 || self.width != 64 {
            f64::NAN
        } else {
            f64::from_bits(self.value)
        }
    }

    pub fn to_f32_from_fp16(self) -> f32 {
        if self.error != 0 || self.unknown != 0 || self.width != 16 {
            f32::NAN
        } else {
            fp16_to_f32(self.value as u16)
        }
    }

    pub fn to_f32_from_fp8(self) -> f32 {
        if self.error != 0 || self.unknown != 0 || self.width != 8 {
            f32::NAN
        } else {
            minifloat143_to_f32(self.value as u8)
        }
    }

    pub fn to_f64_from_any_float(self) -> f64 {
        match self.width {
            8 => self.to_f32_from_fp8() as f64,
            16 => self.to_f32_from_fp16() as f64,
            32 => self.to_f32() as f64,
            64 => self.to_f64(),
            _ => f64::NAN,
        }
    }

    pub fn to_float_display_string(self) -> String {
        match self.width {
            8 => format_java_float(self.to_f32_from_fp8()),
            16 => format_java_float(self.to_f32_from_fp16()),
            32 => format_java_float(self.to_f32()),
            64 => format_java_double(self.to_f64()),
            _ => "NaN".to_string(),
        }
    }

    pub fn to_binary_string(self) -> String {
        match self.width {
            0 => DEFAULT_DONTCARE_CHAR.to_string(),
            1 => self.single_char().to_string(),
            w => (0..w as usize)
                .rev()
                .map(|i| self.get(i).single_char())
                .collect(),
        }
    }

    pub fn to_display_string(self) -> String {
        match self.width {
            0 => DEFAULT_DONTCARE_CHAR.to_string(),
            1 => self.single_char().to_string(),
            w => {
                let mut ret = String::with_capacity(w as usize + (w as usize) / 4);
                for i in (0..w as usize).rev() {
                    ret.push(self.get(i).single_char());
                    if i % 4 == 0 && i != 0 {
                        ret.push(' ');
                    }
                }
                ret
            }
        }
    }

    pub fn to_hex_string(self) -> String {
        if self.width <= 1 {
            return self.to_display_string();
        }
        let digits = (self.width as usize + 3) / 4;
        let mut out = String::with_capacity(digits);
        for i in 0..digits {
            let k = digits - 1 - i;
            let first = 4 * k;
            let last = (self.width as usize).min(4 * (k + 1));
            let mut ch = None;
            let mut v = 0u32;
            for j in (first..last).rev() {
                let b = self.get(j);
                if b == Self::ERROR {
                    ch = Some(DEFAULT_ERROR_CHAR);
                    break;
                }
                if b == Self::UNKNOWN {
                    ch = Some(DEFAULT_UNKNOWN_CHAR);
                    break;
                }
                v = (v << 1) | u32::from(b == Self::TRUE);
            }
            out.push(ch.unwrap_or_else(|| char::from_digit(v, 16).unwrap()));
        }
        out
    }

    pub fn to_octal_string(self) -> String {
        if self.width <= 1 {
            return self.to_display_string();
        }
        let digits = (self.width as usize + 2) / 3;
        let mut out = String::with_capacity(digits);
        for i in 0..digits {
            let k = digits - 1 - i;
            let first = 3 * k;
            let last = (self.width as usize).min(3 * (k + 1));
            let mut ch = None;
            let mut v = 0u32;
            for j in (first..last).rev() {
                let b = self.get(j);
                if b == Self::ERROR {
                    ch = Some(DEFAULT_ERROR_CHAR);
                    break;
                }
                if b == Self::UNKNOWN {
                    ch = Some(DEFAULT_UNKNOWN_CHAR);
                    break;
                }
                v = (v << 1) | u32::from(b == Self::TRUE);
            }
            out.push(ch.unwrap_or_else(|| char::from_digit(v, 8).unwrap()));
        }
        out
    }

    pub fn to_decimal_string(self, signed: bool) -> String {
        if self.width == 0 {
            return DEFAULT_DONTCARE_CHAR.to_string();
        }
        if self.is_error_value() {
            return DEFAULT_ERROR_CHAR.to_string();
        }
        if !self.is_fully_defined() {
            return DEFAULT_UNKNOWN_CHAR.to_string();
        }
        if signed {
            self.to_sign_extended_i64().to_string()
        } else {
            (self.value & Self::mask_for(self.width)).to_string()
        }
    }

    pub fn to_display_string_radix(self, radix: u32) -> String {
        match radix {
            2 => self.to_display_string(),
            8 => self.to_octal_string(),
            16 => self.to_hex_string(),
            _ => {
                if self.width == 0 {
                    return DEFAULT_DONTCARE_CHAR.to_string();
                }
                if self.is_error_value() {
                    return DEFAULT_ERROR_CHAR.to_string();
                }
                if !self.is_fully_defined() {
                    return DEFAULT_UNKNOWN_CHAR.to_string();
                }
                format!("{}", self.value as i64)
            }
        }
    }

    pub fn radix_of_log_string(width: BitWidth, s: &str) -> u32 {
        if s.starts_with("0x") {
            16
        } else if s.starts_with("0o") {
            8
        } else if s.starts_with("0b") || s.len() == width.width() as usize {
            2
        } else {
            10
        }
    }

    /// Parses test-vector / log strings (`0x..`, `0o..`, `0b..`, exact-width binary, or decimal),
    /// supporting `'_'` separators and `'x'` unknown nibbles/digits.
    pub fn from_log_string(width: BitWidth, raw: &str) -> Result<Self, ValueParseError> {
        let cleaned: String = raw.chars().filter(|&c| c != '_').collect();
        let radix = Self::radix_of_log_string(width, &cleaned);
        let offset = if (radix == 16 && cleaned.starts_with("0x"))
            || (radix == 8 && cleaned.starts_with("0o"))
            || (radix == 2 && cleaned.starts_with("0b"))
        {
            2
        } else if radix == 10 && cleaned.starts_with('-') {
            1
        } else {
            0
        };
        if cleaned.len() <= offset {
            return Err(ValueParseError(format!("expected digits in \"{raw}\"")));
        }
        let w = width.width();
        if w == 0 {
            return Err(ValueParseError("zero-width value".to_string()));
        }

        let mut val: u128 = 0;
        let mut unk: u128 = 0;
        let r128 = radix as u128;

        for c in cleaned[offset..].chars() {
            let d: Option<u128> = if c == 'x' && radix != 10 {
                None
            } else if let Some(dig) = c.to_digit(radix) {
                Some(dig as u128)
            } else {
                return Err(ValueParseError(format!(
                    "Unexpected character '{c}' in \"{raw}\""
                )));
            };
            val = val.wrapping_mul(r128);
            unk = unk.wrapping_mul(r128);
            match d {
                None => {
                    if radix != 10 {
                        unk |= r128 - 1;
                    } else {
                        unk += r128 - 1;
                    }
                }
                Some(dig) => {
                    if radix != 10 {
                        val |= dig;
                    } else {
                        val += dig;
                    }
                }
            }
        }

        let is_neg = radix == 10 && cleaned.starts_with('-');
        let final_val: u64 = if radix == 10 {
            let signed_val: i128 = if is_neg { -(val as i128) } else { val as i128 };
            if w == 64 {
                if signed_val < i64::MIN as i128 || signed_val > i64::MAX as i128 {
                    return Err(ValueParseError(format!(
                        "Too many bits in \"{raw}\" expected 64 bits"
                    )));
                }
                signed_val as i64 as u64
            } else {
                let max_pos = (1i128 << (w - 1)) - 1;
                let min_neg = -(1i128 << (w - 1));
                if signed_val > max_pos || signed_val < min_neg {
                    return Err(ValueParseError(format!(
                        "Too many bits in \"{raw}\" expected {w} bit(s)"
                    )));
                }
                (signed_val as i64 as u64) & Self::mask_for(w)
            }
        } else {
            let max_mask = Self::mask_for(w) as u128;
            if val > max_mask || (unk > max_mask && w < 64) {
                return Err(ValueParseError(format!(
                    "Too many bits in \"{raw}\" expected {w} bit(s)"
                )));
            }
            val as u64
        };

        let final_unk = (unk as u64) & Self::mask_for(w);
        Ok(Self::create(w, 0, final_unk, final_val))
    }

    #[inline]
    const fn single_char(self) -> char {
        if self.error != 0 {
            DEFAULT_ERROR_CHAR
        } else if self.unknown != 0 {
            DEFAULT_UNKNOWN_CHAR
        } else if self.value != 0 {
            DEFAULT_TRUE_CHAR
        } else {
            DEFAULT_FALSE_CHAR
        }
    }

    #[inline]
    const fn is_true_1(self) -> bool {
        self.width == 1 && self.error == 0 && self.unknown == 0 && self.value == 1
    }

    #[inline]
    const fn is_false_1(self) -> bool {
        self.width == 1 && self.error == 0 && self.unknown == 0 && self.value == 0
    }

    #[inline]
    const fn is_unknown_1(self) -> bool {
        self.width == 1 && self.error == 0 && self.unknown == 1
    }

    #[inline]
    const fn is_error_1(self) -> bool {
        self.width == 1 && self.error == 1
    }
}

impl Default for Value {
    fn default() -> Self {
        Self::NIL
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_display_string())
    }
}

/// Converts MiniFloat (1.4.3, bias=7) byte to `f32`, matching `MiniFloat.miniFloat143ToFloat`.
pub fn minifloat143_to_f32(mini: u8) -> f32 {
    let bin8_arg = mini as u32;
    let sign_bit = 0x80 & bin8_arg;
    let exp_bits = 0x78 & bin8_arg;
    let signif_bits = 0x07 & bin8_arg;
    const SIGNIF_SHIFT: u32 = 24 - 4;
    const EXP_BIAS: i32 = 127;

    let sign = if sign_bit != 0 { -1.0f32 } else { 1.0f32 };
    let bin8_exp = ((exp_bits >> 3) as i32) - 7;
    if bin8_exp == -7 {
        return sign * (f32::from_bits(0x3b00_0000) * (signif_bits as f32)); // 2^-9 * signif
    } else if bin8_exp == 8 {
        return if signif_bits == 0 {
            sign * f32::INFINITY
        } else {
            f32::from_bits((sign_bit << 24) | 0x7f80_0000 | (signif_bits << SIGNIF_SHIFT))
        };
    }
    let float_exp_bits = ((bin8_exp + EXP_BIAS) as u32) << 23;
    f32::from_bits((sign_bit << 24) | float_exp_bits | (signif_bits << SIGNIF_SHIFT))
}

/// Converts `f32` to MiniFloat (1.4.3, bias=7) byte, matching `MiniFloat.floatToMiniFloat143`.
pub fn f32_to_minifloat143(f: f32) -> u8 {
    let doppel = f.to_bits();
    let sign_bit = ((doppel & 0x8000_0000) >> 24) as u8;
    if f.is_nan() {
        return sign_bit
            | 0x78
            | (((doppel & 0x0070_0000) >> 20) as u8)
            | if (doppel & 0x000f_ffff) != 0 { 1 } else { 0 };
    }
    let abs_f = f.abs();
    if abs_f >= 256.0f32 {
        return sign_bit | 0x78;
    }
    if abs_f <= (1.0f32 / 1024.0f32) {
        return sign_bit;
    }
    let mut exp = (((doppel >> 23) & 0xff) as i32) - 127;
    if exp == -127 {
        // Subnormal f32 (would have been caught by abs_f <= 2^-10 above, but guard anyway)
        return sign_bit;
    }
    let mut expdelta = 0i32;
    let mut msb = 0u32;
    if exp < -6 {
        expdelta = -6 - exp;
        exp = -7;
        msb = 0x0080_0000;
    }
    let f_signif_bits = (doppel & 0x007f_ffff) | msb;
    let mut signif_bits = (f_signif_bits >> (20 + expdelta)) as u8;
    let lsb = f_signif_bits & (1u32 << (20 + expdelta));
    let round = f_signif_bits & (1u32 << (19 + expdelta));
    let sticky = f_signif_bits & ((1u32 << (19 + expdelta)) - 1);
    if round != 0 && (lsb | sticky) != 0 {
        signif_bits = signif_bits.wrapping_add(1);
    }
    sign_bit | ((((exp + 7) << 3) as u8).wrapping_add(signif_bits))
}

/// Converts IEEE-754 binary16 to `f32` matching Java `Float.float16ToFloat`.
pub fn fp16_to_f32(half: u16) -> f32 {
    let sign = ((half as u32) & 0x8000) << 16;
    let exp = ((half as u32) >> 10) & 0x1f;
    let mant = (half as u32) & 0x03ff;

    if exp == 0 {
        if mant == 0 {
            f32::from_bits(sign)
        } else {
            // Subnormal: normalize
            let mut m = mant;
            let mut e = -14i32;
            while (m & 0x0400) == 0 {
                m <<= 1;
                e -= 1;
            }
            let f_exp = ((e + 127) as u32) << 23;
            let f_mant = (m & 0x03ff) << 13;
            f32::from_bits(sign | f_exp | f_mant)
        }
    } else if exp == 31 {
        let f_mant = mant << 13;
        f32::from_bits(sign | 0x7f80_0000 | f_mant)
    } else {
        let f_exp = ((exp as i32 - 15 + 127) as u32) << 23;
        let f_mant = mant << 13;
        f32::from_bits(sign | f_exp | f_mant)
    }
}

/// Converts `f32` to IEEE-754 binary16 matching Java `Float.floatToFloat16`.
pub fn f32_to_fp16(f: f32) -> u16 {
    let bits = f.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let mant = bits & 0x007f_ffff;

    if exp == 255 {
        if mant == 0 {
            return sign | 0x7c00;
        }
        let qnan = ((mant >> 13) as u16) | 0x0200;
        return sign | 0x7c00 | qnan;
    }

    let unbiased = exp - 127;
    if unbiased > 15 {
        // Overflow to infinity
        return sign | 0x7c00;
    }
    if unbiased >= -14 {
        // Normal fp16
        let h_exp = ((unbiased + 15) as u16) << 10;
        let mut h_mant = (mant >> 13) as u16;
        let round = mant & 0x1000;
        let sticky = mant & 0x0fff;
        let lsb = mant & 0x2000;
        if round != 0 && (sticky != 0 || lsb != 0) {
            h_mant += 1;
        }
        return sign | (h_exp + h_mant);
    }
    if unbiased >= -25 {
        // Subnormal fp16 (including rounding up from 2^-25)
        let full_mant = mant | 0x0080_0000;
        let shift = (-14 - unbiased + 13) as u32;
        if shift >= 32 {
            return sign;
        }
        let mut h_mant = (full_mant >> shift) as u16;
        let round = full_mant & (1u32 << (shift - 1));
        let sticky = full_mant & ((1u32 << (shift - 1)) - 1);
        let lsb = full_mant & (1u32 << shift);
        if round != 0 && (sticky != 0 || lsb != 0) {
            h_mant += 1;
        }
        return sign | h_mant;
    }
    sign
}

fn format_java_float(v: f32) -> String {
    if v.is_nan() {
        "NaN".to_string()
    } else if v.is_infinite() {
        if v.is_sign_positive() {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        }
    } else if v.fract() == 0.0 && v.abs() < 1e7 {
        format!("{v:.1}")
    } else {
        format!("{v}")
    }
}

fn format_java_double(v: f64) -> String {
    if v.is_nan() {
        "NaN".to_string()
    } else if v.is_infinite() {
        if v.is_sign_positive() {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        }
    } else if v.fract() == 0.0 && v.abs() < 1e7 {
        format!("{v:.1}")
    } else {
        format!("{v}")
    }
}
