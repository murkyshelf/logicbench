use logisim_core::component::{ComponentFactory, PaintContext, Port, ShapeCmd};
use logisim_core::state::InstanceState;
use logisim_core::FactoryRegistry;
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, BitWidth, Bounds, Color, FontSpec,
    StandardAttrs, Value,
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FpKind {
    Constant,
    Adder,
    Subtractor,
    Multiplier,
    Divider,
    Negator,
    Exponentiator,
    Logarithm,
    SquareRoot,
    Absolute,
    Comparator,
    MinMax,
    Round,
    Trigonometry,
    Classificator,
    ToFp,
    ToInt,
    IntToFp,
}

impl FpKind {
    fn id(self) -> &'static str {
        match self {
            Self::Constant => "FPConstant",
            Self::Adder => "FPAdder",
            Self::Subtractor => "FPSubtractor",
            Self::Multiplier => "FPMultiplier",
            Self::Divider => "FPDivider",
            Self::Negator => "FPNegator",
            Self::Exponentiator => "FPExponentiator",
            Self::Logarithm => "FPLogarithm",
            Self::SquareRoot => "FPSquareRoot",
            Self::Absolute => "FPAbsolute",
            Self::Comparator => "FPComparator",
            Self::MinMax => "FPMinMax",
            Self::Round => "FPRound",
            Self::Trigonometry => "FPTrigonometry",
            Self::Classificator => "FPClassificator",
            Self::ToFp => "FPToFP",
            Self::ToInt => "FPToInt",
            Self::IntToFp => "IntToFP",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Constant => "FP",
            Self::Adder => "+fp",
            Self::Subtractor => "-fp",
            Self::Multiplier => "×fp",
            Self::Divider => "÷fp",
            Self::Negator => "-f",
            Self::Exponentiator => "exp",
            Self::Logarithm => "log",
            Self::SquareRoot => "√fp",
            Self::Absolute => "|fp|",
            Self::Comparator => "=fp",
            Self::MinMax => "m/M",
            Self::Round => "rnd",
            Self::Trigonometry => "trig",
            Self::Classificator => "cls",
            Self::ToFp => "f→f",
            Self::ToInt => "f→i",
            Self::IntToFp => "i→f",
        }
    }
}

#[derive(Debug)]
pub struct FpFactory {
    pub kind: FpKind,
}

fn fp_width_def(name: &str, display: &str, default_bits: u8) -> AttributeDef {
    AttributeDef::new(
        name,
        display,
        AttributeKind::BitWidth { min: 8, max: 64 },
        AttributeValue::BitWidth(BitWidth::create(default_bits)),
    )
}

fn get_fp(val: Value) -> Result<f64, bool> {
    if !val.is_fully_defined() {
        return Err(true);
    }
    Ok(val.to_f64_from_any_float())
}

fn emit_fp(state: &mut InstanceState<'_>, out_port: usize, err_port: usize, fw: u8, val: f64, undef: bool) {
    if undef {
        state.set_port(out_port, Value::create_error_u8(fw), 1);
        state.set_port(err_port, Value::TRUE, 1);
    } else {
        state.set_port(out_port, Value::from_float_width(fw, val), 1);
        state.set_port(err_port, if val.is_nan() { Value::TRUE } else { Value::FALSE }, 1);
    }
}

impl ComponentFactory for FpFactory {
    fn library_id(&self) -> &'static str {
        "FPArithmetic"
    }

    fn name(&self) -> &'static str {
        self.kind.id()
    }

    fn default_attributes(&self) -> AttributeSet {
        match self.kind {
            FpKind::Constant => AttributeSet::new(vec![
                fp_width_def(StandardAttrs::FP_WIDTH, "Floating-Point Width", 32),
                AttributeDef::new(
                    "value",
                    "Value",
                    AttributeKind::Double,
                    AttributeValue::Double(0.0),
                ),
            ]),
            FpKind::Multiplier => AttributeSet::new(vec![
                fp_width_def(StandardAttrs::FP_WIDTH, "Floating-Point Width", 32),
                AttributeDef::new(
                    "multiplyMode",
                    "Mode",
                    AttributeKind::Option(vec![
                        "multiply".to_string(),
                        "fusedMultiplyAdd".to_string(),
                    ]),
                    AttributeValue::Option("multiply".to_string()),
                ),
            ]),
            FpKind::Exponentiator => AttributeSet::new(vec![
                fp_width_def(StandardAttrs::FP_WIDTH, "Floating-Point Width", 32),
                AttributeDef::new(
                    "mode",
                    "Mode",
                    AttributeKind::Option(vec![
                        "arb".to_string(),
                        "exp".to_string(),
                        "expm1".to_string(),
                    ]),
                    AttributeValue::Option("exp".to_string()),
                ),
            ]),
            FpKind::Logarithm => AttributeSet::new(vec![
                fp_width_def(StandardAttrs::FP_WIDTH, "Floating-Point Width", 32),
                AttributeDef::new(
                    "mode",
                    "Mode",
                    AttributeKind::Option(vec![
                        "logxy".to_string(),
                        "log1p".to_string(),
                        "log".to_string(),
                        "log10".to_string(),
                    ]),
                    AttributeValue::Option("log".to_string()),
                ),
            ]),
            FpKind::ToFp => AttributeSet::new(vec![
                fp_width_def("fpwidthin", "Input FP Width", 32),
                fp_width_def("fpwidthout", "Output FP Width", 64),
            ]),
            FpKind::ToInt => AttributeSet::new(vec![
                fp_width_def(StandardAttrs::FP_WIDTH, "Floating-Point Width", 32),
                AttributeDef::new(
                    StandardAttrs::WIDTH,
                    "Integer Bit Width",
                    AttributeKind::BitWidth { min: 1, max: 64 },
                    AttributeValue::BitWidth(BitWidth::create(32)),
                ),
                AttributeDef::new(
                    "mode",
                    "Rounding Mode",
                    AttributeKind::Option(vec![
                        "ceil".to_string(),
                        "floor".to_string(),
                        "round".to_string(),
                        "rint".to_string(),
                        "truncate".to_string(),
                    ]),
                    AttributeValue::Option("round".to_string()),
                ),
            ]),
            FpKind::IntToFp => AttributeSet::new(vec![
                AttributeDef::new(
                    StandardAttrs::WIDTH,
                    "Integer Bit Width",
                    AttributeKind::BitWidth { min: 1, max: 64 },
                    AttributeValue::BitWidth(BitWidth::create(32)),
                ),
                fp_width_def(StandardAttrs::FP_WIDTH, "Floating-Point Width", 32),
            ]),
            FpKind::Trigonometry => AttributeSet::new(vec![
                fp_width_def(StandardAttrs::FP_WIDTH, "Floating-Point Width", 32),
                AttributeDef::new(
                    "type",
                    "Type",
                    AttributeKind::Option(vec![
                        "trig".to_string(),
                        "arc".to_string(),
                        "hyp".to_string(),
                    ]),
                    AttributeValue::Option("trig".to_string()),
                ),
            ]),
            _ => AttributeSet::new(vec![fp_width_def(
                StandardAttrs::FP_WIDTH,
                "Floating-Point Width",
                32,
            )]),
        }
    }

    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        match self.kind {
            FpKind::Constant => Bounds::new(-40, -10, 40, 20),
            FpKind::Classificator => Bounds::new(-40, -35, 40, 70),
            _ => Bounds::new(-40, -20, 40, 40),
        }
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let fw = attrs.get_width(StandardAttrs::FP_WIDTH, BitWidth::create(32));
        match self.kind {
            FpKind::Constant => vec![Port::output(0, 0, fw)],
            FpKind::Adder | FpKind::Subtractor => vec![
                Port::input(-40, -10, fw),
                Port::input(-40, 10, fw),
                Port::output(0, 0, fw),
                Port::output(-20, 20, 1),
            ],
            FpKind::Multiplier => {
                let mut ps = vec![
                    Port::input(-40, -10, fw),
                    Port::input(-40, 10, fw),
                    Port::output(0, 0, fw),
                    Port::output(-20, 20, 1),
                ];
                if attrs.get_str("multiplyMode", "multiply") == "fusedMultiplyAdd" {
                    ps.push(Port::input(-20, -20, fw));
                }
                ps
            }
            FpKind::Divider => vec![
                Port::input(-40, -10, fw),
                Port::input(-40, 10, fw),
                Port::output(0, 0, fw),
                Port::output(-10, 20, fw),
                Port::output(-20, 20, 1),
            ],
            FpKind::Negator | FpKind::SquareRoot | FpKind::Absolute | FpKind::Round => vec![
                Port::input(-40, 0, fw),
                Port::output(0, 0, fw),
                Port::output(-20, 20, 1),
            ],
            FpKind::Exponentiator => {
                let arb = attrs.get_str("mode", "exp") == "arb";
                if arb {
                    vec![
                        Port::input(-40, 10, fw),  // EXPO
                        Port::output(0, 0, fw),    // OUT
                        Port::output(-20, 20, 1),  // ERR
                        Port::input(-40, -10, fw), // BASE
                    ]
                } else {
                    vec![
                        Port::input(-40, 0, fw),
                        Port::output(0, 0, fw),
                        Port::output(-20, 20, 1),
                    ]
                }
            }
            FpKind::Logarithm => {
                let logxy = attrs.get_str("mode", "log") == "logxy";
                if logxy {
                    vec![
                        Port::input(-40, -10, fw), // ALOG
                        Port::output(0, 0, fw),    // OUT
                        Port::output(-20, 20, 1),  // ERR
                        Port::input(-40, 10, fw),  // BASE
                    ]
                } else {
                    vec![
                        Port::input(-40, 0, fw),
                        Port::output(0, 0, fw),
                        Port::output(-20, 20, 1),
                    ]
                }
            }
            FpKind::Comparator => vec![
                Port::input(-40, -10, fw),
                Port::input(-40, 10, fw),
                Port::output(0, -10, 1),
                Port::output(0, 0, 1),
                Port::output(0, 10, 1),
                Port::output(-20, 20, 1),
            ],
            FpKind::MinMax => vec![
                Port::input(-40, -10, fw),
                Port::input(-40, 10, fw),
                Port::output(0, -10, fw), // MIN
                Port::output(0, 10, fw),  // MAX
                Port::output(-20, 20, 1), // ERR
            ],
            FpKind::Trigonometry => vec![
                Port::input(-40, 0, fw),
                Port::output(0, -10, fw), // SIN
                Port::output(0, 0, fw),   // TAN
                Port::output(0, 10, fw),  // COS
                Port::output(-20, 20, 1), // ERR
            ],
            FpKind::Classificator => vec![
                Port::input(-40, 0, fw),
                Port::output(0, -30, 1),
                Port::output(0, -20, 1),
                Port::output(0, -10, 1),
                Port::output(0, 0, 1),
                Port::output(0, 10, 1),
                Port::output(0, 20, 1),
                Port::output(0, 30, 1),
            ],
            FpKind::ToFp => vec![
                Port::input(-40, 0, attrs.get_width("fpwidthin", BitWidth::create(32))),
                Port::output(0, 0, attrs.get_width("fpwidthout", BitWidth::create(64))),
                Port::output(-20, 20, 1),
            ],
            FpKind::ToInt => vec![
                Port::input(-40, 0, fw),
                Port::output(0, 0, attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(32))),
                Port::output(-20, 20, 1),
            ],
            FpKind::IntToFp => vec![
                Port::input(-40, 0, attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(32))),
                Port::output(0, 0, fw),
                Port::output(-20, 20, 1),
            ],
        }
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let fw = state
            .attrs
            .get_width(StandardAttrs::FP_WIDTH, BitWidth::create(32))
            .width();
        match self.kind {
            FpKind::Constant => {
                let d = state.attrs.get_double("value", 0.0);
                state.set_port(0, Value::from_float_width(fw, d), 1);
            }
            FpKind::Adder => {
                match (get_fp(state.get_port_value(0)), get_fp(state.get_port_value(1))) {
                    (Ok(a), Ok(b)) => emit_fp(state, 2, 3, fw, a + b, false),
                    _ => emit_fp(state, 2, 3, fw, f64::NAN, true),
                }
            }
            FpKind::Subtractor => {
                match (get_fp(state.get_port_value(0)), get_fp(state.get_port_value(1))) {
                    (Ok(a), Ok(b)) => emit_fp(state, 2, 3, fw, a - b, false),
                    _ => emit_fp(state, 2, 3, fw, f64::NAN, true),
                }
            }
            FpKind::Multiplier => {
                let fma = state.attrs.get_str("multiplyMode", "multiply") == "fusedMultiplyAdd";
                match (get_fp(state.get_port_value(0)), get_fp(state.get_port_value(1))) {
                    (Ok(a), Ok(b)) => {
                        if fma {
                            match get_fp(state.get_port_value(4)) {
                                Ok(c) => emit_fp(state, 2, 3, fw, a.mul_add(b, c), false),
                                Err(_) => emit_fp(state, 2, 3, fw, f64::NAN, true),
                            }
                        } else {
                            emit_fp(state, 2, 3, fw, a * b, false);
                        }
                    }
                    _ => emit_fp(state, 2, 3, fw, f64::NAN, true),
                }
            }
            FpKind::Divider => {
                match (get_fp(state.get_port_value(0)), get_fp(state.get_port_value(1))) {
                    (Ok(a), Ok(b)) => {
                        let q = a / b;
                        let r = a - (a / b).round_ties_even() * b;
                        let err = q.is_nan() || r.is_nan();
                        state.set_port(2, Value::from_float_width(fw, q), 1);
                        state.set_port(3, Value::from_float_width(fw, r), 1);
                        state.set_port(4, if err { Value::TRUE } else { Value::FALSE }, 1);
                    }
                    _ => {
                        state.set_port(2, Value::create_error_u8(fw), 1);
                        state.set_port(3, Value::create_error_u8(fw), 1);
                        state.set_port(4, Value::TRUE, 1);
                    }
                }
            }
            FpKind::Negator => match get_fp(state.get_port_value(0)) {
                Ok(a) => emit_fp(state, 1, 2, fw, -a, false),
                Err(_) => emit_fp(state, 1, 2, fw, f64::NAN, true),
            },
            FpKind::Absolute => match get_fp(state.get_port_value(0)) {
                Ok(a) => emit_fp(state, 1, 2, fw, a.abs(), false),
                Err(_) => emit_fp(state, 1, 2, fw, f64::NAN, true),
            },
            FpKind::SquareRoot => match get_fp(state.get_port_value(0)) {
                Ok(a) => emit_fp(state, 1, 2, fw, a.sqrt(), false),
                Err(_) => emit_fp(state, 1, 2, fw, f64::NAN, true),
            },
            FpKind::Round => match get_fp(state.get_port_value(0)) {
                Ok(a) => emit_fp(state, 1, 2, fw, a.round_ties_even(), false),
                Err(_) => emit_fp(state, 1, 2, fw, f64::NAN, true),
            },
            FpKind::Exponentiator => {
                let mode = state.attrs.get_str("mode", "exp").to_string();
                match get_fp(state.get_port_value(0)) {
                    Ok(x) => match mode.as_str() {
                        "arb" => match get_fp(state.get_port_value(3)) {
                            Ok(base) => emit_fp(state, 1, 2, fw, base.powf(x), false),
                            Err(_) => emit_fp(state, 1, 2, fw, f64::NAN, true),
                        },
                        "expm1" => emit_fp(state, 1, 2, fw, x.exp_m1(), false),
                        _ => emit_fp(state, 1, 2, fw, x.exp(), false),
                    },
                    Err(_) => emit_fp(state, 1, 2, fw, f64::NAN, true),
                }
            }
            FpKind::Logarithm => {
                let mode = state.attrs.get_str("mode", "log").to_string();
                match get_fp(state.get_port_value(0)) {
                    Ok(x) => match mode.as_str() {
                        "logxy" => match get_fp(state.get_port_value(3)) {
                            Ok(base) => emit_fp(state, 1, 2, fw, x.log(base), false),
                            Err(_) => emit_fp(state, 1, 2, fw, f64::NAN, true),
                        },
                        "log1p" => emit_fp(state, 1, 2, fw, x.ln_1p(), false),
                        "log10" => emit_fp(state, 1, 2, fw, x.log10(), false),
                        _ => emit_fp(state, 1, 2, fw, x.ln(), false),
                    },
                    Err(_) => emit_fp(state, 1, 2, fw, f64::NAN, true),
                }
            }
            FpKind::Comparator => {
                match (get_fp(state.get_port_value(0)), get_fp(state.get_port_value(1))) {
                    (Ok(a), Ok(b)) if !a.is_nan() && !b.is_nan() => {
                        state.set_port(2, if a > b { Value::TRUE } else { Value::FALSE }, 1);
                        state.set_port(3, if a == b { Value::TRUE } else { Value::FALSE }, 1);
                        state.set_port(4, if a < b { Value::TRUE } else { Value::FALSE }, 1);
                        state.set_port(5, Value::FALSE, 1);
                    }
                    _ => {
                        state.set_port(2, Value::FALSE, 1);
                        state.set_port(3, Value::FALSE, 1);
                        state.set_port(4, Value::FALSE, 1);
                        state.set_port(5, Value::TRUE, 1);
                    }
                }
            }
            FpKind::MinMax => {
                match (get_fp(state.get_port_value(0)), get_fp(state.get_port_value(1))) {
                    (Ok(a), Ok(b)) => {
                        let mn = a.min(b);
                        let mx = a.max(b);
                        let err = mn.is_nan() || mx.is_nan();
                        state.set_port(2, Value::from_float_width(fw, mn), 1);
                        state.set_port(3, Value::from_float_width(fw, mx), 1);
                        state.set_port(4, if err { Value::TRUE } else { Value::FALSE }, 1);
                    }
                    _ => {
                        state.set_port(2, Value::create_error_u8(fw), 1);
                        state.set_port(3, Value::create_error_u8(fw), 1);
                        state.set_port(4, Value::TRUE, 1);
                    }
                }
            }
            FpKind::Trigonometry => {
                let typ = state.attrs.get_str("type", "trig").to_string();
                match get_fp(state.get_port_value(0)) {
                    Ok(x) => {
                        let (s, t, c) = match typ.as_str() {
                            "arc" => (x.asin(), x.atan(), x.acos()),
                            "hyp" => (x.sinh(), x.tanh(), x.cosh()),
                            _ => (x.sin(), x.tan(), x.cos()),
                        };
                        let err = s.is_nan() || t.is_nan() || c.is_nan();
                        state.set_port(1, Value::from_float_width(fw, s), 1);
                        state.set_port(2, Value::from_float_width(fw, t), 1);
                        state.set_port(3, Value::from_float_width(fw, c), 1);
                        state.set_port(4, if err { Value::TRUE } else { Value::FALSE }, 1);
                    }
                    Err(_) => {
                        state.set_port(1, Value::create_error_u8(fw), 1);
                        state.set_port(2, Value::create_error_u8(fw), 1);
                        state.set_port(3, Value::create_error_u8(fw), 1);
                        state.set_port(4, Value::TRUE, 1);
                    }
                }
            }
            FpKind::Classificator => {
                let v = state.get_port_value(0);
                if !v.is_fully_defined() {
                    for p in 1..=7 {
                        state.set_port(p, Value::ERROR, 1);
                    }
                    return;
                }
                let f = v.to_f64_from_any_float();
                let bits = v.value_bits();
                let sign_bit = if fw > 0 { ((bits >> (fw - 1)) & 1) != 0 } else { false };
                let is_zero = f == 0.0;
                let is_inf = f.is_infinite();
                let is_nan = f.is_nan();
                let is_subnormal = f.is_subnormal();
                let is_normal = f.is_normal();
                let is_quiet_nan = if is_nan {
                    match fw {
                        64 => (bits & (1u64 << 51)) != 0,
                        32 => (bits & (1u64 << 22)) != 0,
                        16 => (bits & (1u64 << 9)) != 0,
                        _ => true,
                    }
                } else {
                    false
                };
                let is_snan = is_nan && !is_quiet_nan;
                let b = |cond: bool| if cond { Value::TRUE } else { Value::FALSE };
                state.set_port(1, b(sign_bit), 1);
                state.set_port(2, b(is_zero), 1);
                state.set_port(3, b(is_subnormal), 1);
                state.set_port(4, b(is_normal), 1);
                state.set_port(5, b(is_inf), 1);
                state.set_port(6, b(is_quiet_nan), 1);
                state.set_port(7, b(is_snan), 1);
            }
            FpKind::ToFp => {
                let out_w = state.attrs.get_width("fpwidthout", BitWidth::create(64)).width();
                match get_fp(state.get_port_value(0)) {
                    Ok(a) => emit_fp(state, 1, 2, out_w, a, false),
                    Err(_) => emit_fp(state, 1, 2, out_w, f64::NAN, true),
                }
            }
            FpKind::ToInt => {
                let iw = state.attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(32));
                let mode = state.attrs.get_str("mode", "round").to_string();
                match get_fp(state.get_port_value(0)) {
                    Ok(a) if !a.is_nan() && !a.is_infinite() => {
                        let r = match mode.as_str() {
                            "ceil" => a.ceil(),
                            "floor" => a.floor(),
                            "rint" => a.round_ties_even(),
                            "truncate" => a.trunc(),
                            _ => a.round(),
                        };
                        let iv = r as i128;
                        let mask = Value::mask_for(iw.width());
                        state.set_port(1, Value::create_known(iw, (iv as u64) & mask), 1);
                        state.set_port(2, Value::FALSE, 1);
                    }
                    _ => {
                        state.set_port(1, Value::create_error(iw), 1);
                        state.set_port(2, Value::TRUE, 1);
                    }
                }
            }
            FpKind::IntToFp => {
                let v = state.get_port_value(0);
                if !v.is_fully_defined() {
                    emit_fp(state, 1, 2, fw, f64::NAN, true);
                } else {
                    let iv = v.to_i128(false);
                    emit_fp(state, 1, 2, fw, iv as f64, false);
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
            text: self.kind.label().to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

pub fn register_fp_arithmetic_library(reg: &mut FactoryRegistry) {
    for kind in [
        FpKind::Constant,
        FpKind::Adder,
        FpKind::Subtractor,
        FpKind::Multiplier,
        FpKind::Divider,
        FpKind::Negator,
        FpKind::Exponentiator,
        FpKind::Logarithm,
        FpKind::SquareRoot,
        FpKind::Absolute,
        FpKind::Comparator,
        FpKind::MinMax,
        FpKind::Round,
        FpKind::Trigonometry,
        FpKind::Classificator,
        FpKind::ToFp,
        FpKind::ToInt,
        FpKind::IntToFp,
    ] {
        reg.register(Arc::new(FpFactory { kind }));
    }
}
