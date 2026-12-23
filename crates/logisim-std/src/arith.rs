use logisim_core::component::{ComponentFactory, PaintContext, Port, ShapeCmd};
use logisim_core::state::InstanceState;
use logisim_core::FactoryRegistry;
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, BitWidth, Bounds, Color, FontSpec,
    StandardAttrs, Value,
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArithKind {
    Adder,
    Subtractor,
    Multiplier,
    Divider,
    Negator,
    Exponentiator,
    SquareRoot,
    Absolute,
    Comparator,
    MinMax,
    Shifter,
    BitAdder,
    BitFinder,
}

impl ArithKind {
    fn id(self) -> &'static str {
        match self {
            Self::Adder => "Adder",
            Self::Subtractor => "Subtractor",
            Self::Multiplier => "Multiplier",
            Self::Divider => "Divider",
            Self::Negator => "Negator",
            Self::Exponentiator => "Exponentiator",
            Self::SquareRoot => "SquareRoot",
            Self::Absolute => "Absolute",
            Self::Comparator => "Comparator",
            Self::MinMax => "MinMax",
            Self::Shifter => "Shifter",
            Self::BitAdder => "BitAdder",
            Self::BitFinder => "BitFinder",
        }
    }

    fn symbol(self) -> &'static str {
        match self {
            Self::Adder => "+",
            Self::Subtractor => "−",
            Self::Multiplier => "×",
            Self::Divider => "÷",
            Self::Negator => "-x",
            Self::Exponentiator => "xʸ",
            Self::SquareRoot => "√",
            Self::Absolute => "|x|",
            Self::Comparator => "=",
            Self::MinMax => "min/max",
            Self::Shifter => "≪≫",
            Self::BitAdder => "Σ1",
            Self::BitFinder => "find",
        }
    }
}

#[derive(Debug)]
pub struct ArithFactory {
    pub kind: ArithKind,
}

fn bit_adder_out_width(in_w: u8, inputs: usize) -> u8 {
    let max_sum = (in_w as u64) * (inputs as u64);
    if max_sum == 0 {
        1
    } else {
        (64 - max_sum.leading_zeros()) as u8
    }
}

fn bit_finder_out_width(in_w: u8) -> u8 {
    if in_w <= 1 {
        1
    } else {
        (64 - ((in_w - 1) as u64).leading_zeros()) as u8
    }
}

impl ComponentFactory for ArithFactory {
    fn library_id(&self) -> &'static str {
        "Arithmetic"
    }

    fn name(&self) -> &'static str {
        self.kind.id()
    }

    fn default_attributes(&self) -> AttributeSet {
        match self.kind {
            ArithKind::Comparator => AttributeSet::new(vec![
                AttributeDef::new(
                    StandardAttrs::WIDTH,
                    "Data Bits",
                    AttributeKind::BitWidth { min: 1, max: 64 },
                    AttributeValue::BitWidth(BitWidth::create(8)),
                ),
                AttributeDef::new(
                    "mode",
                    "Mode",
                    AttributeKind::Option(vec![
                        "twosComplement".to_string(),
                        "unsigned".to_string(),
                    ]),
                    AttributeValue::Option("twosComplement".to_string()),
                ),
            ]),
            ArithKind::Multiplier => AttributeSet::new(vec![
                AttributeDef::new(
                    StandardAttrs::WIDTH,
                    "Data Bits",
                    AttributeKind::BitWidth { min: 1, max: 64 },
                    AttributeValue::BitWidth(BitWidth::create(8)),
                ),
                AttributeDef::new(
                    "mode",
                    "Mode",
                    AttributeKind::Option(vec![
                        "twosComplement".to_string(),
                        "signedUnsigned".to_string(),
                        "unsigned".to_string(),
                    ]),
                    AttributeValue::Option("twosComplement".to_string()),
                ),
            ]),
            ArithKind::Divider | ArithKind::MinMax => AttributeSet::new(vec![
                AttributeDef::new(
                    StandardAttrs::WIDTH,
                    "Data Bits",
                    AttributeKind::BitWidth { min: 1, max: 64 },
                    AttributeValue::BitWidth(BitWidth::create(8)),
                ),
                AttributeDef::new(
                    "mode",
                    "Mode",
                    AttributeKind::Option(vec![
                        "twosComplement".to_string(),
                        "unsigned".to_string(),
                    ]),
                    AttributeValue::Option("unsigned".to_string()),
                ),
            ]),
            ArithKind::Shifter => AttributeSet::new(vec![
                AttributeDef::new(
                    StandardAttrs::WIDTH,
                    "Data Bits",
                    AttributeKind::BitWidth { min: 1, max: 64 },
                    AttributeValue::BitWidth(BitWidth::create(8)),
                ),
                AttributeDef::new(
                    "shift",
                    "Shift Type",
                    AttributeKind::Option(vec![
                        "ll".to_string(),
                        "lr".to_string(),
                        "ar".to_string(),
                        "rl".to_string(),
                        "rr".to_string(),
                    ]),
                    AttributeValue::Option("ll".to_string()),
                ),
            ]),
            ArithKind::BitAdder => AttributeSet::new(vec![
                AttributeDef::new(
                    StandardAttrs::WIDTH,
                    "Data Bits",
                    AttributeKind::BitWidth { min: 1, max: 64 },
                    AttributeValue::BitWidth(BitWidth::create(8)),
                ),
                AttributeDef::new(
                    "inputs",
                    "Number of Inputs",
                    AttributeKind::IntRange { min: 1, max: 32 },
                    AttributeValue::Int(1),
                ),
            ]),
            ArithKind::BitFinder => AttributeSet::new(vec![
                AttributeDef::new(
                    StandardAttrs::WIDTH,
                    "Data Bits",
                    AttributeKind::BitWidth { min: 1, max: 64 },
                    AttributeValue::BitWidth(BitWidth::create(8)),
                ),
                AttributeDef::new(
                    "type",
                    "Type",
                    AttributeKind::Option(vec![
                        "low1".to_string(),
                        "high1".to_string(),
                        "low0".to_string(),
                        "high0".to_string(),
                    ]),
                    AttributeValue::Option("low1".to_string()),
                ),
            ]),
            _ => AttributeSet::new(vec![AttributeDef::new(
                StandardAttrs::WIDTH,
                "Data Bits",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::create(8)),
            )]),
        }
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        match self.kind {
            ArithKind::BitAdder => {
                let inputs = attrs.get_int("inputs", 1).clamp(1, 32);
                if inputs <= 1 {
                    Bounds::new(-40, -20, 40, 40)
                } else {
                    let h = inputs * 10 + 10;
                    Bounds::new(-40, -h / 2, 40, h)
                }
            }
            _ => Bounds::new(-40, -20, 40, 40),
        }
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let w = attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(8));
        match self.kind {
            ArithKind::Adder | ArithKind::Subtractor => vec![
                Port::input(-40, -10, w),
                Port::input(-40, 10, w),
                Port::output(0, 0, w),
                Port::input(-20, -20, 1),
                Port::output(-20, 20, 1),
            ],
            ArithKind::Multiplier | ArithKind::Divider => vec![
                Port::input(-40, -10, w),
                Port::input(-40, 10, w),
                Port::output(0, 0, w),
                Port::input(-20, -20, w),
                Port::output(-20, 20, w),
            ],
            ArithKind::Exponentiator => vec![
                Port::input(-40, -10, w),
                Port::input(-40, 10, w),
                Port::output(0, 0, w),
                Port::output(-20, 20, w),
            ],
            ArithKind::Negator => vec![Port::input(-40, 0, w), Port::output(0, 0, w)],
            ArithKind::Absolute => vec![
                Port::input(-40, 0, w),
                Port::output(0, 0, w),
                Port::output(-20, 20, 1),
            ],
            ArithKind::SquareRoot => vec![
                Port::input(-40, 0, w),
                Port::output(0, 0, w),
                Port::input(-20, -20, w),
                Port::output(-20, 20, w),
            ],
            ArithKind::Comparator => vec![
                Port::input(-40, -10, w),
                Port::input(-40, 10, w),
                Port::output(0, -10, 1),
                Port::output(0, 0, 1),
                Port::output(0, 10, 1),
            ],
            ArithKind::MinMax => vec![
                Port::input(-40, -10, w),
                Port::input(-40, 10, w),
                Port::output(0, 10, w), // MIN
                Port::output(0, -10, w), // MAX
            ],
            ArithKind::Shifter => {
                let sw = BitWidth::create(if w.width() <= 1 {
                    1
                } else {
                    (64 - ((w.width() - 1) as u64).leading_zeros()) as u8
                });
                vec![
                    Port::input(-40, -10, w),
                    Port::input(-40, 10, sw),
                    Port::output(0, 0, w),
                ]
            }
            ArithKind::BitAdder => {
                let inputs = attrs.get_int("inputs", 1).clamp(1, 32);
                let out_w = bit_adder_out_width(w.width(), inputs as usize);
                let mut ps = Vec::with_capacity(1 + inputs as usize);
                ps.push(Port::output(0, 0, out_w));
                let y0 = if inputs == 1 {
                    0
                } else {
                    -((inputs - 1) * 5)
                };
                for i in 0..inputs {
                    ps.push(Port::input(-40, y0 + i * 10, w));
                }
                ps
            }
            ArithKind::BitFinder => {
                let out_w = bit_finder_out_width(w.width());
                vec![
                    Port::output(-20, 20, 1),     // PRESENT
                    Port::output(0, 0, out_w),    // INDEX
                    Port::input(-40, 0, w),       // INPUT
                ]
            }
        }
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let w = state.attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(8));
        let bw = w.width();
        let mask = Value::mask_for(bw);
        let u128_mask: u128 = if bw >= 64 { u64::MAX as u128 } else { mask as u128 };
        let signed = state.attrs.get_str("mode", "twosComplement") != "unsigned";

        match self.kind {
            ArithKind::Adder => {
                let a = state.get_port_value(0);
                let b = state.get_port_value(1);
                let c_in = state.get_port_value(3);
                let c_bit = if c_in == Value::TRUE { 1u128 } else if c_in == Value::FALSE || c_in == Value::UNKNOWN { 0 } else {
                    state.set_port(2, Value::create_error(w), 1);
                    state.set_port(4, Value::ERROR, 1);
                    return;
                };
                if !a.is_fully_defined() || !b.is_fully_defined() {
                    state.set_port(2, Value::create_error(w), 1);
                    state.set_port(4, Value::ERROR, 1);
                    return;
                }
                let av = (a.value_bits() & mask) as u128;
                let bv = (b.value_bits() & mask) as u128;
                let sum = av + bv + c_bit;
                let carry = ((sum >> bw) & 1) != 0;
                state.set_port(2, Value::create_known(w, (sum & u128_mask) as u64), 1);
                state.set_port(4, if carry { Value::TRUE } else { Value::FALSE }, 1);
            }
            ArithKind::Subtractor => {
                let a = state.get_port_value(0);
                let b = state.get_port_value(1);
                let b_in = state.get_port_value(3);
                let borrow_bit = if b_in == Value::TRUE { 1i128 } else if b_in == Value::FALSE || b_in == Value::UNKNOWN { 0 } else {
                    state.set_port(2, Value::create_error(w), 1);
                    state.set_port(4, Value::ERROR, 1);
                    return;
                };
                if !a.is_fully_defined() || !b.is_fully_defined() {
                    state.set_port(2, Value::create_error(w), 1);
                    state.set_port(4, Value::ERROR, 1);
                    return;
                }
                let av = (a.value_bits() & mask) as i128;
                let bv = (b.value_bits() & mask) as i128;
                let diff = av - bv - borrow_bit;
                let borrow_out = diff < 0;
                state.set_port(2, Value::create_known(w, ((diff as u128) & u128_mask) as u64), 1);
                state.set_port(4, if borrow_out { Value::TRUE } else { Value::FALSE }, 1);
            }
            ArithKind::Multiplier => {
                let a = state.get_port_value(0);
                let b = state.get_port_value(1);
                let c_in = state.get_port_value(3);
                if !a.is_fully_defined() || !b.is_fully_defined() {
                    state.set_port(2, Value::create_error(w), 1);
                    state.set_port(4, Value::create_error(w), 1);
                    return;
                }
                let mode = state.attrs.get_str("mode", "twosComplement");
                let c_val: i128 = if c_in.is_fully_defined() {
                    c_in.to_i128(mode == "unsigned")
                } else {
                    0
                };
                let av = a.to_i128(mode == "unsigned");
                let bv = b.to_i128(mode != "twosComplement");
                let prod = av * bv + c_val;
                let low = ((prod as u128) & u128_mask) as u64;
                let high = ((prod >> bw) as u128 & u128_mask) as u64;
                state.set_port(2, Value::create_known(w, low), 1);
                state.set_port(4, Value::create_known(w, high), 1);
            }
            ArithKind::Divider => {
                let a = state.get_port_value(0);
                let b = state.get_port_value(1);
                let upper = state.get_port_value(3);
                if !a.is_fully_defined() || !b.is_fully_defined() {
                    state.set_port(2, Value::create_error(w), 1);
                    state.set_port(4, Value::create_error(w), 1);
                    return;
                }
                let bv = b.to_i128(!signed);
                if bv == 0 {
                    state.set_port(2, Value::create_error(w), 1);
                    state.set_port(4, Value::create_error(w), 1);
                    return;
                }
                let av_low = (a.value_bits() & mask) as u128;
                let av_high = if upper.is_fully_defined() {
                    (upper.value_bits() & mask) as u128
                } else {
                    0
                };
                let (q, r) = if signed && !upper.is_fully_defined() {
                    let av = a.to_i128(false);
                    (av.wrapping_div(bv) as i128, (av % bv) as i128)
                } else if !signed {
                    let dividend = if bw < 64 {
                        av_low | (av_high << bw)
                    } else {
                        av_low
                    };
                    let d = bv as u128;
                    ((dividend / d) as i128, (dividend % d) as i128)
                } else {
                    let dividend = (av_low as i128) | ((av_high as i128) << bw);
                    (dividend.wrapping_div(bv), dividend % bv)
                };
                state.set_port(2, Value::create_known(w, ((q as u128) & u128_mask) as u64), 1);
                state.set_port(4, Value::create_known(w, ((r as u128) & u128_mask) as u64), 1);
            }
            ArithKind::Negator => {
                let a = state.get_port_value(0);
                if !a.is_fully_defined() {
                    state.set_port(1, Value::create_error(w), 1);
                    return;
                }
                let av = a.to_i128(false);
                state.set_port(1, Value::create_known(w, ((-av) as u128 & u128_mask) as u64), 1);
            }
            ArithKind::Absolute => {
                let a = state.get_port_value(0);
                if !a.is_fully_defined() {
                    state.set_port(1, Value::create_error(w), 1);
                    state.set_port(2, Value::ERROR, 1);
                    return;
                }
                let av = a.to_i128(false);
                let signed_bit = if av < 0 { Value::TRUE } else { Value::FALSE };
                let abs_v = av.unsigned_abs() & u128_mask;
                state.set_port(1, Value::create_known(w, abs_v as u64), 1);
                state.set_port(2, signed_bit, 1);
            }
            ArithKind::Exponentiator => {
                let base = state.get_port_value(0);
                let exp = state.get_port_value(1);
                if !base.is_fully_defined() || !exp.is_fully_defined() {
                    state.set_port(2, Value::create_error(w), 1);
                    state.set_port(3, Value::create_error(w), 1);
                    return;
                }
                let bv = base.value_bits() & mask;
                let ev = exp.value_bits() & mask;
                let mut res: u128 = 1;
                let mut b_pow: u128 = bv as u128;
                let mut e_rem = ev;
                let mod2w: u128 = if bw * 2 >= 128 { 0 } else { 1u128 << (bw * 2) };
                while e_rem > 0 {
                    if (e_rem & 1) != 0 {
                        res = if mod2w == 0 {
                            res.wrapping_mul(b_pow)
                        } else {
                            (res.wrapping_mul(b_pow)) & (mod2w - 1)
                        };
                    }
                    b_pow = if mod2w == 0 {
                        b_pow.wrapping_mul(b_pow)
                    } else {
                        (b_pow.wrapping_mul(b_pow)) & (mod2w - 1)
                    };
                    e_rem >>= 1;
                }
                state.set_port(2, Value::create_known(w, (res & u128_mask) as u64), 1);
                state.set_port(3, Value::create_known(w, ((res >> bw) & u128_mask) as u64), 1);
            }
            ArithKind::SquareRoot => {
                let a = state.get_port_value(0);
                if !a.is_fully_defined() {
                    state.set_port(1, Value::create_error(w), 1);
                    state.set_port(3, Value::create_error(w), 1);
                    return;
                }
                let upper = state.get_port_value(2);
                let av_low = (a.value_bits() & mask) as u128;
                let av_high = if upper.is_fully_defined() && bw < 64 {
                    ((upper.value_bits() & mask) as u128) << bw
                } else {
                    0
                };
                let val = av_low | av_high;
                let root = isqrt_u128(val);
                let rem = val - root * root;
                state.set_port(1, Value::create_known(w, (root & u128_mask) as u64), 1);
                state.set_port(3, Value::create_known(w, (rem & u128_mask) as u64), 1);
            }
            ArithKind::Comparator => {
                let a = state.get_port_value(0);
                let b = state.get_port_value(1);
                if !a.is_fully_defined() || !b.is_fully_defined() {
                    let e = if a.is_error_value() || b.is_error_value() {
                        Value::ERROR
                    } else {
                        Value::UNKNOWN
                    };
                    state.set_port(2, e, 1);
                    state.set_port(3, e, 1);
                    state.set_port(4, e, 1);
                    return;
                }
                let av = a.to_i128(!signed);
                let bv = b.to_i128(!signed);
                state.set_port(2, if av > bv { Value::TRUE } else { Value::FALSE }, 1);
                state.set_port(3, if av == bv { Value::TRUE } else { Value::FALSE }, 1);
                state.set_port(4, if av < bv { Value::TRUE } else { Value::FALSE }, 1);
            }
            ArithKind::MinMax => {
                let a = state.get_port_value(0);
                let b = state.get_port_value(1);
                if !a.is_fully_defined() || !b.is_fully_defined() {
                    state.set_port(2, Value::create_error(w), 1);
                    state.set_port(3, Value::create_error(w), 1);
                    return;
                }
                let av = a.to_i128(!signed);
                let bv = b.to_i128(!signed);
                let (mn, mx) = if av <= bv { (a, b) } else { (b, a) };
                state.set_port(2, mn, 1);
                state.set_port(3, mx, 1);
            }
            ArithKind::Shifter => {
                let data = state.get_port_value(0);
                let dist_v = state.get_port_value(1);
                if !dist_v.is_fully_defined() {
                    state.set_port(2, Value::create_error(w), 1);
                    return;
                }
                let dist = (dist_v.to_u64().unwrap_or(0) as usize).min(bw as usize);
                let mode = state.attrs.get_str("shift", "ll");
                let mut out_bits = vec![Value::FALSE; bw as usize];
                let w_usize = bw as usize;
                for i in 0..w_usize {
                    out_bits[i] = match mode {
                        "ll" => {
                            if i >= dist { data.get(i - dist) } else { Value::FALSE }
                        }
                        "lr" => {
                            if i + dist < w_usize { data.get(i + dist) } else { Value::FALSE }
                        }
                        "ar" => {
                            if i + dist < w_usize {
                                data.get(i + dist)
                            } else {
                                data.get(w_usize - 1)
                            }
                        }
                        "rl" => data.get((i + w_usize - (dist % w_usize)) % w_usize),
                        "rr" => data.get((i + dist) % w_usize),
                        _ => data.get(i),
                    };
                }
                state.set_port(2, Value::from_bits(&out_bits), 1);
            }
            ArithKind::BitAdder => {
                let inputs = state.attrs.get_int("inputs", 1).clamp(1, 32) as usize;
                let out_w = bit_adder_out_width(bw, inputs);
                let mut total = 0u64;
                let mut err = false;
                for i in 0..inputs {
                    let v = state.get_port_value(1 + i);
                    if !v.is_fully_defined() {
                        err = true;
                        break;
                    }
                    total += ((v.value_bits() & mask).count_ones()) as u64;
                }
                if err {
                    state.set_port(0, Value::create_error_u8(out_w), 1);
                } else {
                    state.set_port(0, Value::create_known_u8(out_w, total), 1);
                }
            }
            ArithKind::BitFinder => {
                let out_w = bit_finder_out_width(bw);
                let input = state.get_port_value(2);
                let typ = state.attrs.get_str("type", "low1");
                let target = if typ.ends_with('1') { Value::TRUE } else { Value::FALSE };
                let high = typ.starts_with("high");
                let mut found_idx: Option<usize> = None;
                let mut saw_err = false;
                let iter: Vec<usize> = if high {
                    (0..bw as usize).rev().collect()
                } else {
                    (0..bw as usize).collect()
                };
                for idx in iter {
                    let bit = input.get(idx);
                    if bit == target {
                        found_idx = Some(idx);
                        break;
                    } else if bit == Value::ERROR {
                        saw_err = true;
                        break;
                    }
                }
                if saw_err {
                    state.set_port(0, Value::ERROR, 1);
                    state.set_port(1, Value::create_error_u8(out_w), 1);
                } else if let Some(idx) = found_idx {
                    state.set_port(0, Value::TRUE, 1);
                    state.set_port(1, Value::create_known_u8(out_w, idx as u64), 1);
                } else {
                    state.set_port(0, Value::FALSE, 1);
                    state.set_port(1, Value::create_known_u8(out_w, 0), 1);
                }
            }
        }
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let bds = self.offset_bounds(ctx.attrs);
        let x = ctx.location.x as f32 + bds.x as f32;
        let y = ctx.location.y as f32 + bds.y as f32;
        cmds.push(ShapeCmd::Rect {
            x,
            y,
            w: bds.width as f32,
            h: bds.height as f32,
            fill: Some(Color::WHITE),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 0.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + bds.width as f32 * 0.5,
            y: y + bds.height as f32 * 0.5,
            text: self.kind.symbol().to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

fn isqrt_u128(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let mut x = (n as f64).sqrt() as u128;
    loop {
        let next = (x + n / x) >> 1;
        if next >= x && next - x <= 1 && next * next <= n && (next + 1) * (next + 1) > n {
            return next;
        }
        if next == x {
            return x;
        }
        x = next;
    }
}

pub fn register_arithmetic_library(reg: &mut FactoryRegistry) {
    for kind in [
        ArithKind::Adder,
        ArithKind::Subtractor,
        ArithKind::Multiplier,
        ArithKind::Divider,
        ArithKind::Negator,
        ArithKind::Exponentiator,
        ArithKind::SquareRoot,
        ArithKind::Absolute,
        ArithKind::Comparator,
        ArithKind::MinMax,
        ArithKind::Shifter,
        ArithKind::BitAdder,
        ArithKind::BitFinder,
    ] {
        reg.register(Arc::new(ArithFactory { kind }));
    }
}
