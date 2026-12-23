use logisim_core::component::{ComponentFactory, PaintContext, Port, ShapeCmd};
use logisim_core::project::UndefinedGateMode;
use logisim_core::state::InstanceState;
use logisim_core::FactoryRegistry;
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, BitWidth, Bounds, Color, Direction,
    FontSpec, Location, PlaTable, StandardAttrs, Value,
};
use std::sync::Arc;

fn is_negated_input(attrs: &AttributeSet, idx: usize) -> bool {
    let key = format!("negate{idx}");
    match attrs.get(&key) {
        Some(AttributeValue::Bool(b)) => *b,
        Some(AttributeValue::String(s)) | Some(AttributeValue::Option(s)) => {
            s.eq_ignore_ascii_case("true")
        }
        _ => false,
    }
}

fn gate_output_transform(val: Value, out_opt: &str) -> Value {
    let w = val.width();
    if out_opt == "01" || w == 0 {
        return val;
    }
    let e = val.error_mask();
    let mut u = val.unknown_mask();
    let mut v = val.value_bits();
    let mask = Value::mask_for(w);
    match out_opt {
        "0Z" => {
            // 1 becomes Z (unknown)
            let ones = v & !e & !u;
            u |= ones;
            v &= !ones;
        }
        "Z1" => {
            // 0 becomes Z (unknown)
            let zeros = (!v) & (!e) & (!u) & mask;
            u |= zeros;
        }
        _ => {}
    }
    Value::create(w, e, u, v)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateKind {
    And,
    Or,
    Nand,
    Nor,
    Xor,
    Xnor,
    OddParity,
    EvenParity,
}

impl GateKind {
    fn id(self) -> &'static str {
        match self {
            Self::And => "AND Gate",
            Self::Or => "OR Gate",
            Self::Nand => "NAND Gate",
            Self::Nor => "NOR Gate",
            Self::Xor => "XOR Gate",
            Self::Xnor => "XNOR Gate",
            Self::OddParity => "Odd Parity",
            Self::EvenParity => "Even Parity",
        }
    }

    fn is_xor_shape(self) -> bool {
        matches!(self, Self::Xor | Self::Xnor)
    }

    fn negate_output(self) -> bool {
        matches!(self, Self::Nand | Self::Nor | Self::Xnor | Self::EvenParity)
    }

    fn label_symbol(self) -> &'static str {
        match self {
            Self::And => "&",
            Self::Or => "≥1",
            Self::Nand => "&",
            Self::Nor => "≥1",
            Self::Xor => "=1",
            Self::Xnor => "=1",
            Self::OddParity => "2k+1",
            Self::EvenParity => "2k",
        }
    }
}

#[derive(Debug)]
pub struct MultiInputGateFactory {
    pub kind: GateKind,
}

impl MultiInputGateFactory {
    fn input_offset(&self, attrs: &AttributeSet, index: usize) -> Location {
        let inputs = attrs.get_int("inputs", 2).clamp(2, 64) as usize;
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let size: i32 = attrs.get_str("size", "50").parse().unwrap_or(50);
        let bonus = if self.kind.is_xor_shape() { 10 } else { 0 };
        let neg_out = if self.kind.negate_output() { 10 } else { 0 };
        let axis_length = size + bonus + neg_out;

        let (skip_start, skip_dist, skip_lower_even) = if inputs <= 3 {
            if size < 40 {
                (-5, 10, 10)
            } else if size < 60 || inputs <= 2 {
                (-10, 20, 20)
            } else {
                (-15, 30, 30)
            }
        } else if inputs == 4 && size >= 60 {
            (-5, 20, 0)
        } else {
            (-5, 10, 10)
        };

        let i_i32 = index as i32;
        let n_i32 = inputs as i32;
        let mut dy = if (inputs & 1) == 1 {
            skip_start * (n_i32 - 1) + skip_dist * i_i32
        } else {
            let mut v = skip_start * n_i32 + skip_dist * i_i32;
            if index >= inputs / 2 {
                v += skip_lower_even;
            }
            if inputs == 4 && size >= 60 {
                v -= 10;
            }
            v
        };

        let mut dx = axis_length;
        if is_negated_input(attrs, index) {
            dx += 10;
        }
        let _ = &mut dy;
        match facing {
            Direction::North => Location::create(dy, dx, true),
            Direction::South => Location::create(dy, -dx, true),
            Direction::West => Location::create(dx, dy, true),
            Direction::East => Location::create(-dx, dy, true),
        }
    }

    fn pull_unconnected_inputs(&self, state: &InstanceState<'_>, inputs: usize, w: BitWidth) -> Vec<Value> {
        let mut vals = Vec::with_capacity(inputs);
        let unconnected_fill = match self.kind {
            GateKind::And | GateKind::Nand => Some(Value::TRUE),
            GateKind::Or | GateKind::Nor => Some(Value::FALSE),
            GateKind::Xor | GateKind::Xnor | GateKind::OddParity | GateKind::EvenParity => {
                Some(Value::FALSE)
            }
        };
        let ignore_undef = state.options.gate_undefined == UndefinedGateMode::Ignore;

        for i in 0..inputs {
            let port_idx = i + 1;
            let raw = state.get_port_value(port_idx);
            let connected = state.is_port_connected(port_idx);
            let v = if !connected && !ignore_undef {
                Value::create_unknown(w)
            } else if (!connected || raw.is_unknown()) && ignore_undef {
                // Only fill if completely disconnected / ignored
                if !connected {
                    Value::create_unknown(w)
                } else {
                    raw
                }
            } else {
                raw
            };
            let v = if !connected {
                if let Some(fill) = unconnected_fill {
                    // Use Value::repeat only if another input IS connected!
                    Value::repeat(fill, w.width())
                } else {
                    v
                }
            } else {
                v
            };
            let v = if connected && v.width() == w.width() {
                v
            } else if connected {
                v.extend_width(w.width(), Value::UNKNOWN)
            } else {
                v
            };
            vals.push(if is_negated_input(state.attrs, i) {
                v.not()
            } else {
                v
            });
        }
        vals
    }
}

impl ComponentFactory for MultiInputGateFactory {
    fn library_id(&self) -> &'static str {
        "Gates"
    }

    fn name(&self) -> &'static str {
        self.kind.id()
    }

    fn default_attributes(&self) -> AttributeSet {
        let mut defs = vec![
            AttributeDef::new(
                StandardAttrs::FACING,
                "Facing",
                AttributeKind::Direction,
                AttributeValue::Direction(Direction::East),
            ),
            AttributeDef::new(
                StandardAttrs::WIDTH,
                "Data Bits",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::ONE),
            ),
            AttributeDef::new(
                "size",
                "Gate Size",
                AttributeKind::Option(vec!["30".to_string(), "50".to_string(), "70".to_string()]),
                AttributeValue::Option("50".to_string()),
            ),
            AttributeDef::new(
                "inputs",
                "Number of Inputs",
                AttributeKind::IntRange { min: 2, max: 64 },
                AttributeValue::Int(2),
            ),
            AttributeDef::new(
                "out",
                "Output Value",
                AttributeKind::Option(vec!["01".to_string(), "0Z".to_string(), "Z1".to_string()]),
                AttributeValue::Option("01".to_string()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL,
                "Label",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL_FONT,
                "Label Font",
                AttributeKind::Font,
                AttributeValue::Font(FontSpec::default()),
            ),
        ];
        if self.kind.is_xor_shape() {
            defs.push(AttributeDef::new(
                "xor",
                "Multiple-Input Behavior",
                AttributeKind::Option(vec!["1".to_string(), "odd".to_string()]),
                AttributeValue::Option("1".to_string()),
            ));
        }
        for i in 0..2 {
            defs.push(AttributeDef::new(
                format!("negate{i}"),
                format!("Negate {i}"),
                AttributeKind::Bool,
                AttributeValue::Bool(false),
            ));
        }
        AttributeSet::new(defs)
    }

    fn configure(&self, attrs: &mut AttributeSet, _changed_attr: Option<&str>) {
        let inputs = attrs.get_int("inputs", 2).clamp(2, 64) as usize;
        for i in 0..inputs {
            attrs.upsert_def(AttributeDef::new(
                format!("negate{i}"),
                format!("Negate {i}"),
                AttributeKind::Bool,
                AttributeValue::Bool(false),
            ));
        }
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let inputs = attrs.get_int("inputs", 2).clamp(2, 64);
        let size: i32 = attrs.get_str("size", "50").parse().unwrap_or(50);
        let bonus = if self.kind.is_xor_shape() { 10 } else { 0 };
        let neg_out = if self.kind.negate_output() { 10 } else { 0 };
        let w = size + bonus + neg_out;
        let max_dy = if inputs <= 3 && size >= 60 && inputs == 3 {
            30
        } else if inputs <= 3 && size >= 50 {
            20
        } else {
            ((inputs / 2) * 10 + 5).max(size / 2)
        };
        Bounds::new(-w, -max_dy, w, max_dy * 2).rotate(Direction::East, facing, 0, 0)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let w = attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let inputs = attrs.get_int("inputs", 2).clamp(2, 64) as usize;
        let mut ps = Vec::with_capacity(inputs + 1);
        ps.push(Port::output(0, 0, w));
        for i in 0..inputs {
            let loc = self.input_offset(attrs, i);
            ps.push(Port::input(loc.x, loc.y, w));
        }
        ps
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let w = state.attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let inputs = state.attrs.get_int("inputs", 2).clamp(2, 64) as usize;
        let any_connected = (1..=inputs).any(|i| state.is_port_connected(i));
        let mut result = if !any_connected {
            Value::create_unknown(w)
        } else {
            let vals = self.pull_unconnected_inputs(state, inputs, w);
            let raw = match self.kind {
                GateKind::And | GateKind::Nand => {
                    let mut acc = vals[0];
                    for v in &vals[1..] {
                        acc = acc.and(*v);
                    }
                    acc
                }
                GateKind::Or | GateKind::Nor => {
                    let mut acc = vals[0];
                    for v in &vals[1..] {
                        acc = acc.or(*v);
                    }
                    acc
                }
                GateKind::Xor | GateKind::Xnor => {
                    let one_only = state.attrs.get_str("xor", "1") == "1";
                    if one_only {
                        // Exactly one input bit = 1
                        let bw = w.width() as usize;
                        let mut bits = Vec::with_capacity(bw);
                        for b in 0..bw {
                            let mut ones = 0u32;
                            let mut err = false;
                            for v in &vals {
                                let bit = v.get(b);
                                if bit == Value::TRUE {
                                    ones += 1;
                                } else if bit != Value::FALSE {
                                    err = true;
                                }
                            }
                            bits.push(if err {
                                Value::ERROR
                            } else if ones == 1 {
                                Value::TRUE
                            } else {
                                Value::FALSE
                            });
                        }
                        Value::from_bits(&bits)
                    } else {
                        let mut acc = vals[0];
                        for v in &vals[1..] {
                            acc = acc.xor(*v);
                        }
                        acc
                    }
                }
                GateKind::OddParity | GateKind::EvenParity => {
                    let mut acc = vals[0];
                    for v in &vals[1..] {
                        acc = acc.xor(*v);
                    }
                    acc
                }
            };
            if self.kind.negate_output() {
                raw.not()
            } else {
                raw
            }
        };
        if state.options.gate_undefined == UndefinedGateMode::Error && !any_connected {
            result = Value::create_error(w);
        }
        let out_opt = state.attrs.get_str("out", "01").to_string();
        let out_val = gate_output_transform(result, &out_opt);
        state.set_port(0, out_val, 1);
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        if ctx.gate_shape == logisim_data::GateShape::Rectangular || self.kind.is_parity() {
            self.paint_rectangular(ctx, cmds);
        } else {
            self.paint_shaped(ctx, cmds);
        }
    }
}

impl GateKind {
    fn is_parity(self) -> bool {
        matches!(self, Self::OddParity | Self::EvenParity)
    }
}

fn rotate_local_f32(lx: f32, ly: f32, facing: Direction) -> (f32, f32) {
    match facing {
        Direction::East => (lx, ly),
        Direction::North => (ly, -lx),
        Direction::West => (-lx, -ly),
        Direction::South => (-ly, lx),
    }
}

fn to_world_pt(loc: Location, lx: f32, ly: f32, facing: Direction) -> (f32, f32) {
    let (rx, ry) = rotate_local_f32(lx, ly, facing);
    (loc.x as f32 + rx, loc.y as f32 + ry)
}

fn push_quad(pts: &mut Vec<(f32, f32)>, p0: (f32, f32), c: (f32, f32), p1: (f32, f32), steps: usize) {
    for s in 1..=steps {
        let t = s as f32 / steps as f32;
        let u = 1.0 - t;
        pts.push((
            u * u * p0.0 + 2.0 * u * t * c.0 + t * t * p1.0,
            u * u * p0.1 + 2.0 * u * t * c.1 + t * t * p1.1,
        ));
    }
}

fn or_shield_x(size: f32, y: f32, shift_x: f32) -> f32 {
    let half = size * 0.5;
    let bulge = match size as i32 {
        ..=39 => 8.0,
        40..=59 => 13.0,
        _ => 20.0,
    };
    let t = ((y / half) + 1.0) * 0.5;
    let t = t.clamp(0.0, 1.0);
    let x_curve = -size + 2.0 * (1.0 - t) * t * bulge;
    x_curve + shift_x
}

impl MultiInputGateFactory {
    fn paint_rectangular(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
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
            radius: 3.0,
        });
        let facing = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        if self.kind.negate_output() {
            let p = Location::ORIGIN.translate_dir(facing, -5);
            cmds.push(ShapeCmd::Oval {
                cx: ctx.location.x as f32 + p.x as f32,
                cy: ctx.location.y as f32 + p.y as f32,
                rx: 4.5,
                ry: 4.5,
                fill: Some(Color::WHITE),
                stroke: Some((ctx.stroke_color, 1.8)),
            });
        }
        cmds.push(ShapeCmd::Text {
            x: x + bds.width as f32 * 0.5,
            y: y + bds.height as f32 * 0.5,
            text: self.kind.label_symbol().to_string(),
            font: FontSpec {
                size: 16,
                ..FontSpec::default()
            },
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
        self.paint_negated_inputs(ctx, cmds, None);
    }

    fn paint_shaped(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let facing = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let inputs = ctx.attrs.get_int("inputs", 2).clamp(2, 64) as usize;
        let size = ctx.attrs.get_str("size", "50").parse::<i32>().unwrap_or(50) as f32;
        let neg_out = if self.kind.negate_output() { 10.0 } else { 0.0 };
        let mut east_attrs = ctx.attrs.clone();
        east_attrs.set(StandardAttrs::FACING, AttributeValue::Direction(Direction::East));
        let half_h = (self.offset_bounds(&east_attrs).height / 2).max((size * 0.5) as i32) as f32;

        // Draw input stub leads so every pin joins cleanly onto curved/winged gate bodies
        self.paint_shaped_input_stubs(ctx, &east_attrs, cmds, inputs, size, neg_out);

        let local_poly: Vec<(f32, f32)> = if matches!(self.kind, GateKind::And | GateKind::Nand) {
            let r = size * 0.5;
            let x_back = -(size + neg_out);
            let cx = x_back + r;
            let mut pts = vec![(x_back, -r), (cx, -r)];
            let steps = 18;
            for i in 1..=steps {
                let ang = std::f32::consts::FRAC_PI_2 - (i as f32 / steps as f32) * std::f32::consts::PI;
                pts.push((cx + r * ang.cos(), -r * ang.sin()));
            }
            pts.push((x_back, r));
            if half_h > r + 1.0 {
                // Vertical wings for 4+ inputs
                for (y0, y1) in [(-half_h, -r), (r, half_h)] {
                    let a = to_world_pt(ctx.location, x_back, y0, facing);
                    let b = to_world_pt(ctx.location, x_back, y1, facing);
                    cmds.push(ShapeCmd::Line {
                        x0: a.0,
                        y0: a.1,
                        x1: b.0,
                        y1: b.1,
                        width: 2.2,
                        color: ctx.stroke_color,
                    });
                }
            }
            pts
        } else {
            // OR / NOR / XOR / XNOR curved ANSI shield
            let half = size * 0.5;
            let shift_x = -neg_out;
            let tip = (shift_x, 0.0);
            let (ctrl_x, ctrl_y, back_cx) = match size as i32 {
                ..=39 => (-10.0, 15.0, -22.0),
                40..=59 => (-20.0, 25.0, -37.0),
                _ => (-25.0, 35.0, -50.0),
            };
            let back_top = (-size + shift_x, -half);
            let back_bot = (-size + shift_x, half);
            let mut pts = vec![back_top];
            push_quad(&mut pts, back_top, (ctrl_x + shift_x, -ctrl_y), tip, 14);
            push_quad(&mut pts, tip, (ctrl_x + shift_x, ctrl_y), back_bot, 14);
            push_quad(&mut pts, back_bot, (back_cx + shift_x, 0.0), back_top, 12);
            pts.pop();

            // Extra input shield arc for XOR / XNOR (and wings if 4+ inputs)
            if self.kind.is_xor_shape() {
                let s_off = shift_x - 10.0;
                let mut shield = vec![(-size + s_off, -half)];
                push_quad(
                    &mut shield,
                    (-size + s_off, -half),
                    (back_cx + s_off, 0.0),
                    (-size + s_off, half),
                    12,
                );
                let world_shield: Vec<(f32, f32)> = shield
                    .into_iter()
                    .map(|(px, py)| to_world_pt(ctx.location, px, py, facing))
                    .collect();
                cmds.push(ShapeCmd::Poly {
                    points: world_shield,
                    closed: false,
                    fill: None,
                    stroke: Some((ctx.stroke_color, 2.2)),
                });
            }

            if half_h > half + 1.0 {
                let wing_shift = if self.kind.is_xor_shape() { shift_x - 10.0 } else { shift_x };
                let wing_h = (half_h - half) * 0.25;
                let wing_dx = wing_h.min(20.0);
                for (sy0, syc, sy1) in [
                    (-half_h, -(half + half_h) * 0.5, -half),
                    (half, (half + half_h) * 0.5, half_h),
                ] {
                    let mut wpts = vec![(-size + wing_shift, sy0)];
                    push_quad(
                        &mut wpts,
                        (-size + wing_shift, sy0),
                        (-size + wing_dx + wing_shift, syc),
                        (-size + wing_shift, sy1),
                        6,
                    );
                    let ww: Vec<(f32, f32)> = wpts
                        .into_iter()
                        .map(|(px, py)| to_world_pt(ctx.location, px, py, facing))
                        .collect();
                    cmds.push(ShapeCmd::Poly {
                        points: ww,
                        closed: false,
                        fill: None,
                        stroke: Some((ctx.stroke_color, 2.2)),
                    });
                }
            }
            pts
        };

        let world_poly: Vec<(f32, f32)> = local_poly
            .into_iter()
            .map(|(px, py)| to_world_pt(ctx.location, px, py, facing))
            .collect();
        cmds.push(ShapeCmd::Poly {
            points: world_poly,
            closed: true,
            fill: Some(Color::WHITE),
            stroke: Some((ctx.stroke_color, 2.2)),
        });

        if self.kind.negate_output() {
            let (bx, by) = to_world_pt(ctx.location, -5.5, 0.0, facing);
            cmds.push(ShapeCmd::Oval {
                cx: bx,
                cy: by,
                rx: 4.2,
                ry: 4.2,
                fill: Some(Color::WHITE),
                stroke: Some((ctx.stroke_color, 2.0)),
            });
        }

        self.paint_negated_inputs(ctx, cmds, Some(&east_attrs));
    }

    fn paint_shaped_input_stubs(
        &self,
        ctx: &PaintContext<'_>,
        east_attrs: &AttributeSet,
        cmds: &mut Vec<ShapeCmd>,
        inputs: usize,
        size: f32,
        neg_out: f32,
    ) {
        let facing = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let is_and = matches!(self.kind, GateKind::And | GateKind::Nand);
        let bonus = if self.kind.is_xor_shape() { 10.0 } else { 0.0 };
        let half = size * 0.5;

        for i in 0..inputs {
            let p_east = self.input_offset(east_attrs, i);
            let px = p_east.x as f32;
            let py = p_east.y as f32;
            let stub_start = if is_negated_input(ctx.attrs, i) {
                px + 10.0
            } else {
                px
            };
            let target_x = if is_and {
                -(size + neg_out)
            } else if py.abs() <= half {
                or_shield_x(size, py, -(neg_out + bonus)) + 1.5
            } else {
                -(size + neg_out + bonus) + 1.5
            };
            if target_x > stub_start + 0.5 {
                let a = to_world_pt(ctx.location, stub_start, py, facing);
                let b = to_world_pt(ctx.location, target_x, py, facing);
                cmds.push(ShapeCmd::Line {
                    x0: a.0,
                    y0: a.1,
                    x1: b.0,
                    y1: b.1,
                    width: 2.0,
                    color: ctx.stroke_color,
                });
            }
        }
    }

    fn paint_negated_inputs(
        &self,
        ctx: &PaintContext<'_>,
        cmds: &mut Vec<ShapeCmd>,
        precomputed_east: Option<&AttributeSet>,
    ) {
        let facing = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let inputs = ctx.attrs.get_int("inputs", 2).clamp(2, 64) as usize;
        let owned_east;
        let east_attrs = match precomputed_east {
            Some(a) => a,
            None => {
                owned_east = {
                    let mut a = ctx.attrs.clone();
                    a.set(StandardAttrs::FACING, AttributeValue::Direction(Direction::East));
                    a
                };
                &owned_east
            }
        };
        for i in 0..inputs {
            if is_negated_input(ctx.attrs, i) {
                let p_east = self.input_offset(east_attrs, i);
                let (cx, cy) = to_world_pt(ctx.location, p_east.x as f32 + 5.0, p_east.y as f32, facing);
                cmds.push(ShapeCmd::Oval {
                    cx,
                    cy,
                    rx: 4.5,
                    ry: 4.5,
                    fill: Some(Color::WHITE),
                    stroke: Some((ctx.stroke_color, 1.8)),
                });
            }
        }
    }
}

// ============================================================================
// NOT Gate & Buffer
// ============================================================================

#[derive(Debug)]
pub struct UnaryGateFactory {
    pub invert: bool,
}

impl ComponentFactory for UnaryGateFactory {
    fn library_id(&self) -> &'static str {
        "Gates"
    }

    fn name(&self) -> &'static str {
        if self.invert { "NOT Gate" } else { "Buffer" }
    }

    fn default_attributes(&self) -> AttributeSet {
        let mut defs = vec![
            AttributeDef::new(
                StandardAttrs::FACING,
                "Facing",
                AttributeKind::Direction,
                AttributeValue::Direction(Direction::East),
            ),
            AttributeDef::new(
                StandardAttrs::WIDTH,
                "Data Bits",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::ONE),
            ),
        ];
        if self.invert {
            defs.push(AttributeDef::new(
                "size",
                "Size",
                AttributeKind::Option(vec!["wide".to_string(), "narrow".to_string()]),
                AttributeValue::Option("wide".to_string()),
            ));
        }
        defs.extend([
            AttributeDef::new(
                "out",
                "Output Value",
                AttributeKind::Option(vec!["01".to_string(), "0Z".to_string(), "Z1".to_string()]),
                AttributeValue::Option("01".to_string()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL,
                "Label",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL_FONT,
                "Label Font",
                AttributeKind::Font,
                AttributeValue::Font(FontSpec::default()),
            ),
        ]);
        AttributeSet::new(defs)
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let len = if self.invert && attrs.get_str("size", "wide") != "narrow" {
            30
        } else {
            20
        };
        Bounds::new(-len, -9, len, 18).rotate(Direction::East, facing, 0, 0)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let w = attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let dx = if self.invert && attrs.get_str("size", "wide") != "narrow" {
            -30
        } else {
            -20
        };
        let in_loc = Location::ORIGIN.translate_dir(facing, dx);
        vec![Port::output(0, 0, w), Port::input(in_loc.x, in_loc.y, w)]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let in_v = state.get_port_value(1);
        let res = if self.invert {
            in_v.not()
        } else {
            // Buffer turns Z/E into E per Logisim Value behavior on Buffer
            Value::create(in_v.width(), in_v.error_mask() | in_v.unknown_mask(), 0, in_v.value_bits())
        };
        let out_opt = state.attrs.get_str("out", "01").to_string();
        state.set_port(0, gate_output_transform(res, &out_opt), 1);
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let facing = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let base_dx = if self.invert && ctx.attrs.get_str("size", "wide") != "narrow" {
            -30
        } else {
            -20
        };
        let p_top = Location::new(0, 0).rotate(Direction::East, facing, 0, 0);
        let p_in = Location::new(base_dx, 0).rotate(Direction::East, facing, 0, 0);
        let p_a = Location::new(base_dx, -9).rotate(Direction::East, facing, 0, 0);
        let p_b = Location::new(base_dx, 9).rotate(Direction::East, facing, 0, 0);
        let tip = if self.invert {
            Location::new(-10, 0).rotate(Direction::East, facing, 0, 0)
        } else {
            p_top
        };
        let _ = p_in;
        cmds.push(ShapeCmd::Poly {
            points: vec![
                (ctx.location.x as f32 + tip.x as f32, ctx.location.y as f32 + tip.y as f32),
                (ctx.location.x as f32 + p_a.x as f32, ctx.location.y as f32 + p_a.y as f32),
                (ctx.location.x as f32 + p_b.x as f32, ctx.location.y as f32 + p_b.y as f32),
            ],
            closed: true,
            fill: Some(Color::WHITE),
            stroke: Some((ctx.stroke_color, 2.0)),
        });
        if self.invert {
            let (bx, by) = to_world_pt(ctx.location, -5.5, 0.0, facing);
            cmds.push(ShapeCmd::Oval {
                cx: bx,
                cy: by,
                rx: 4.2,
                ry: 4.2,
                fill: Some(Color::WHITE),
                stroke: Some((ctx.stroke_color, 2.0)),
            });
        }
    }
}

// ============================================================================
// Controlled Buffer & Controlled Inverter
// ============================================================================

#[derive(Debug)]
pub struct ControlledBufferFactory {
    pub invert: bool,
}

impl ComponentFactory for ControlledBufferFactory {
    fn library_id(&self) -> &'static str {
        "Gates"
    }

    fn name(&self) -> &'static str {
        if self.invert {
            "Controlled Inverter"
        } else {
            "Controlled Buffer"
        }
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                StandardAttrs::FACING,
                "Facing",
                AttributeKind::Direction,
                AttributeValue::Direction(Direction::East),
            ),
            AttributeDef::new(
                StandardAttrs::WIDTH,
                "Data Bits",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::ONE),
            ),
            AttributeDef::new(
                "control",
                "Control Line Position",
                AttributeKind::Option(vec!["right".to_string(), "left".to_string()]),
                AttributeValue::Option("right".to_string()),
            ),
            AttributeDef::new(
                "negatecontrol",
                "Negate Control",
                AttributeKind::Bool,
                AttributeValue::Bool(false),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL,
                "Label",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL_FONT,
                "Label Font",
                AttributeKind::Font,
                AttributeValue::Font(FontSpec::default()),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let left = attrs.get_str("control", "right") == "left";
        let d = if self.invert { 10 } else { 0 };
        let w = 20 + d;
        let bds = if left {
            Bounds::new(-w, -10, w, 20)
        } else {
            Bounds::new(-w, -10, w, 20)
        };
        bds.rotate(Direction::East, facing, 0, 0)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let w = attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let left = attrs.get_str("control", "right") == "left";
        let d = if self.invert { 10 } else { 0 };
        let rev = facing.reverse();
        let loc1 = Location::ORIGIN.translate_dir(rev, 20 + d);
        let loc2 = Location::ORIGIN.translate_dir_right(rev, 10 + d, if left { 10 } else { -10 });
        vec![
            Port::output(0, 0, w),
            Port::input(loc1.x, loc1.y, w),
            Port::input(loc2.x, loc2.y, 1),
        ]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let in_v = state.get_port_value(1);
        let mut ctrl = state.get_port_value(2);
        if state.attrs.get_bool("negatecontrol", false) {
            ctrl = ctrl.not();
        }
        let val = if self.invert { in_v.not() } else { in_v };
        let out = ctrl.controls(val);
        state.set_port(0, out, 1);
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        UnaryGateFactory { invert: self.invert }.paint(ctx, cmds);
    }
}

// ============================================================================
// PLA
// ============================================================================

#[derive(Debug, Default)]
pub struct PlaFactory;

impl ComponentFactory for PlaFactory {
    fn library_id(&self) -> &'static str {
        "Gates"
    }

    fn name(&self) -> &'static str {
        "PLA"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                StandardAttrs::FACING,
                "Facing",
                AttributeKind::Direction,
                AttributeValue::Direction(Direction::East),
            ),
            AttributeDef::new(
                "in_width",
                "Input Bit Width",
                AttributeKind::BitWidth { min: 1, max: 32 },
                AttributeValue::BitWidth(BitWidth::create(2)),
            ),
            AttributeDef::new(
                "out_width",
                "Output Bit Width",
                AttributeKind::BitWidth { min: 1, max: 32 },
                AttributeValue::BitWidth(BitWidth::create(2)),
            ),
            AttributeDef::new(
                "table",
                "Program",
                AttributeKind::PlaTable,
                AttributeValue::PlaTable(PlaTable::new(2, 2)),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL,
                "Label",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL_FONT,
                "Label Font",
                AttributeKind::Font,
                AttributeValue::Font(FontSpec::default()),
            ),
        ])
    }

    fn configure(&self, attrs: &mut AttributeSet, changed: Option<&str>) {
        if matches!(changed, Some("in_width") | Some("out_width")) {
            let iw = attrs.get_width("in_width", BitWidth::create(2)).width();
            let ow = attrs.get_width("out_width", BitWidth::create(2)).width();
            if let Some(AttributeValue::PlaTable(t)) = attrs.get("table").cloned() {
                if t.in_width != iw || t.out_width != ow {
                    attrs.set("table", AttributeValue::PlaTable(PlaTable::new(iw, ow)));
                }
            }
        }
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(0, -15, 50, 30).rotate(Direction::East, facing, 0, 0)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let iw = attrs.get_width("in_width", BitWidth::create(2));
        let ow = attrs.get_width("out_width", BitWidth::create(2));
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let out_loc = Location::ORIGIN.translate_dir(facing, 50);
        vec![Port::input(0, 0, iw), Port::output(out_loc.x, out_loc.y, ow)]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let iw = state.attrs.get_width("in_width", BitWidth::create(2)).width();
        let ow = state.attrs.get_width("out_width", BitWidth::create(2)).width();
        let in_val = state.get_port_value(0);
        let out = if !in_val.is_fully_defined() {
            let _ = iw;
            Value::create_unknown(BitWidth::create(ow))
        } else if let Some(AttributeValue::PlaTable(table)) = state.attrs.get("table") {
            Value::create_known_u8(ow, table.value_for(in_val.to_u64().unwrap_or(0)))
        } else {
            Value::create_known_u8(ow, 0)
        };
        state.set_port(1, out, 1);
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
            radius: 4.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + bds.width as f32 * 0.5,
            y: y + bds.height as f32 * 0.5,
            text: "PLA".to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

pub fn register_gates_library(reg: &mut FactoryRegistry) {
    reg.register(Arc::new(UnaryGateFactory { invert: true }));
    reg.register(Arc::new(UnaryGateFactory { invert: false }));
    for kind in [
        GateKind::And,
        GateKind::Or,
        GateKind::Nand,
        GateKind::Nor,
        GateKind::Xor,
        GateKind::Xnor,
        GateKind::OddParity,
        GateKind::EvenParity,
    ] {
        reg.register(Arc::new(MultiInputGateFactory { kind }));
    }
    reg.register(Arc::new(ControlledBufferFactory { invert: false }));
    reg.register(Arc::new(ControlledBufferFactory { invert: true }));
    reg.register(Arc::new(PlaFactory));
}
