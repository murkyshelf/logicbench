use logisim_core::component::{ComponentFactory, ComponentSpecialKind, PaintContext, Port, ShapeCmd};
use logisim_core::state::{InstanceState, PinRuntimeValue};
use logisim_core::{impl_component_state, FactoryRegistry};
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, BitWidth, Bounds, Color, Direction,
    FontSpec, FontStyle, Location, RadixOption, StandardAttrs, Value,
};
use std::sync::Arc;

fn single_bit_color(v: Value, f_c: Color, t_c: Color, u_c: Color, e_c: Color, m_c: Color) -> Color {
    if v.width() > 1 {
        m_c
    } else if v == Value::FALSE {
        f_c
    } else if v == Value::TRUE {
        t_c
    } else if v == Value::UNKNOWN {
        u_c
    } else {
        e_c
    }
}

fn probe_bounds(facing: Direction, width: BitWidth, radix: RadixOption, new_pins: bool, is_pin: bool) -> Bounds {
    let bw = width.width().max(1) as i32;
    if new_pins {
        let label_len = match radix {
            RadixOption::Bin => bw + (bw - 1) / 4,
            RadixOption::Oct => (bw + 2) / 3,
            RadixOption::Hex => (bw + 3) / 4,
            RadixOption::SignedDec => ((bw as f32 * 0.31).ceil() as i32 + 1).max(2),
            RadixOption::UnsignedDec => ((bw as f32 * 0.31).ceil() as i32).max(1),
            RadixOption::Float => 10,
        }
        .max(1);
        let w = (label_len * 9 + 16).max(if is_pin { 20 } else { 30 });
        let snapped_w = ((w + 9) / 10) * 10;
        let h = 20;
        match facing {
            Direction::East => Bounds::new(-snapped_w, -10, snapped_w, h),
            Direction::West => Bounds::new(0, -10, snapped_w, h),
            Direction::North => Bounds::new(-snapped_w / 2, 0, snapped_w, h),
            Direction::South => Bounds::new(-snapped_w / 2, -h, snapped_w, h),
        }
    } else if bw == 1 {
        let base = Bounds::new(-20, -10, 20, 20);
        base.rotate(Direction::East, facing, 0, 0)
    } else {
        let cols = (bw + 3) / 4;
        let rows = 1;
        let w = (cols * 12 + 10).max(20);
        let snapped_w = ((w + 9) / 10) * 10;
        Bounds::new(-snapped_w, -10 * rows, snapped_w, 20 * rows).rotate(Direction::East, facing, 0, 0)
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_value_box(
    ctx: &PaintContext<'_>,
    cmds: &mut Vec<ShapeCmd>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    val: Value,
    radix: RadixOption,
    is_output_or_probe: bool,
    round_circle: bool,
    facing: Direction,
    new_pins: bool,
) {
    let fill = Some(Color::WHITE);
    if !new_pins && round_circle {
        let r = (w.min(h)) * 0.5;
        cmds.push(ShapeCmd::Oval {
            cx: x + w * 0.5,
            cy: y + h * 0.5,
            rx: r,
            ry: r,
            fill,
            stroke: Some((ctx.stroke_color, 2.0)),
        });
    } else if new_pins {
        // Authentic Logisim-evolution NewPins notched/chevron pin contour
        let bevel = 5.0_f32.min(w * 0.3).min(h * 0.35);
        let pts = if is_output_or_probe {
            match facing {
                Direction::West => vec![
                    (x + bevel, y),
                    (x + w, y),
                    (x + w, y + h),
                    (x + bevel, y + h),
                    (x, y + h * 0.5),
                ],
                Direction::East => vec![
                    (x, y),
                    (x + w - bevel, y),
                    (x + w, y + h * 0.5),
                    (x + w - bevel, y + h),
                    (x, y + h),
                ],
                Direction::North => vec![
                    (x + w * 0.5, y),
                    (x + w, y + bevel),
                    (x + w, y + h),
                    (x, y + h),
                    (x, y + bevel),
                ],
                Direction::South => vec![
                    (x, y),
                    (x + w, y),
                    (x + w, y + h - bevel),
                    (x + w * 0.5, y + h),
                    (x, y + h - bevel),
                ],
            }
        } else {
            match facing {
                Direction::East => vec![
                    (x, y),
                    (x + w - bevel, y),
                    (x + w, y + h * 0.5),
                    (x + w - bevel, y + h),
                    (x, y + h),
                ],
                Direction::West => vec![
                    (x + bevel, y),
                    (x + w, y),
                    (x + w, y + h),
                    (x + bevel, y + h),
                    (x, y + h * 0.5),
                ],
                Direction::South => vec![
                    (x, y),
                    (x + w, y),
                    (x + w, y + h - bevel),
                    (x + w * 0.5, y + h),
                    (x, y + h - bevel),
                ],
                Direction::North => vec![
                    (x + w * 0.5, y),
                    (x + w, y + bevel),
                    (x + w, y + h),
                    (x, y + h),
                    (x, y + bevel),
                ],
            }
        };
        cmds.push(ShapeCmd::Poly {
            points: pts,
            closed: true,
            fill,
            stroke: Some((ctx.stroke_color, 1.8)),
        });
    } else {
        cmds.push(ShapeCmd::Rect {
            x,
            y,
            w,
            h,
            fill,
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: if is_output_or_probe { 6.0 } else { 0.0 },
        });
    }
    let text = radix.format_value(val);
    let color = single_bit_color(
        val,
        ctx.false_color,
        ctx.true_color,
        ctx.unknown_color,
        ctx.error_color,
        ctx.stroke_color,
    );
    let cx = match (new_pins, facing, is_output_or_probe) {
        (true, Direction::East, _) => x + (w - 3.0) * 0.5,
        (true, Direction::West, _) => x + (w + 3.0) * 0.5,
        _ => x + w * 0.5,
    };
    cmds.push(ShapeCmd::Text {
        x: cx,
        y: y + h * 0.5,
        text,
        font: FontSpec::new("SansSerif", FontStyle::Bold, 11),
        color,
        h_align: 0,
        v_align: 0,
    });
}

// ============================================================================
// 1. Pin
// ============================================================================

#[derive(Debug, Default)]
pub struct PinFactory;

impl PinFactory {
    fn behavior_default(attrs: &AttributeSet) -> Value {
        let w = attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        match attrs.get_str("behavior", "simple") {
            "tristate" => Value::create_unknown(w),
            "pullup" => {
                let mask = Value::mask_for(w.width());
                Value::create_known(w, mask)
            }
            "pulldown" => Value::create_known(w, 0),
            _ => Value::create_known(w, attrs.get_u64("initial", 0)),
        }
    }

    fn apply_pull(attrs: &AttributeSet, v: Value) -> Value {
        let w = attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let base = if v.width() == 0 {
            Value::create_unknown(w)
        } else {
            v
        };
        match attrs.get_str("behavior", "simple") {
            "pullup" => base.pull_each_bit_towards(Value::TRUE),
            "pulldown" => base.pull_each_bit_towards(Value::FALSE),
            _ => base,
        }
    }
}

impl ComponentFactory for PinFactory {
    fn library_id(&self) -> &'static str {
        "Wiring"
    }

    fn name(&self) -> &'static str {
        "Pin"
    }

    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::Pin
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
                "type",
                "Type",
                AttributeKind::Option(vec!["input".to_string(), "output".to_string()]),
                AttributeValue::Option("input".to_string()),
            ),
            AttributeDef::new(
                StandardAttrs::WIDTH,
                "Data Bits",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::ONE),
            ),
            AttributeDef::new(
                "behavior",
                "Behavior",
                AttributeKind::Option(vec![
                    "simple".to_string(),
                    "tristate".to_string(),
                    "pulldown".to_string(),
                    "pullup".to_string(),
                ]),
                AttributeValue::Option("simple".to_string()),
            ),
            AttributeDef::new(
                "initial",
                "Initial Value",
                AttributeKind::HexU64,
                AttributeValue::HexU64(0),
            ),
            AttributeDef::new(
                StandardAttrs::RADIX,
                "Radix",
                AttributeKind::Radix,
                AttributeValue::Radix(RadixOption::Bin),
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
            AttributeDef::new(
                StandardAttrs::APPEARANCE,
                "Appearance",
                AttributeKind::Option(vec!["NewPins".to_string(), "classic".to_string()]),
                AttributeValue::Option("NewPins".to_string()),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let width = attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let radix = attrs.get_radix(StandardAttrs::RADIX, RadixOption::Bin);
        let new_pins = attrs.get_str(StandardAttrs::APPEARANCE, "NewPins") == "NewPins";
        probe_bounds(facing, width, radix, new_pins, true)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let width = attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let is_output_pin = attrs.get_str("type", "input") != "input";
        if is_output_pin {
            vec![Port::input(0, 0, width)]
        } else {
            vec![Port::output(0, 0, width)]
        }
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let is_output_pin = state.attrs.get_str("type", "input") != "input";
        let found = state.get_port_value(0);
        if is_output_pin {
            state.set_data(PinRuntimeValue {
                intended: found,
                found,
            });
        } else {
            let init_default = Self::behavior_default(state.attrs);
            let attrs_clone = state.attrs.clone();
            let runtime = state.get_or_init_data(|| PinRuntimeValue {
                intended: init_default,
                found: Value::NIL,
            });
            runtime.found = found;
            let drive = Self::apply_pull(&attrs_clone, runtime.intended);
            state.set_port(0, drive, 1);
        }
    }

    fn poke(&self, state: &mut InstanceState<'_>, _local: Location, pressed: bool) -> bool {
        if !pressed || state.attrs.get_str("type", "input") != "input" {
            return false;
        }
        let width = state.attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let behavior = state.attrs.get_str("behavior", "simple").to_string();
        let init_default = Self::behavior_default(state.attrs);
        let attrs_clone = state.attrs.clone();
        let intended = {
            let runtime = state.get_or_init_data(|| PinRuntimeValue {
                intended: init_default,
                found: Value::NIL,
            });
            if width.width() == 1 {
                let next = if behavior == "tristate" {
                    if runtime.intended == Value::FALSE {
                        Value::TRUE
                    } else if runtime.intended == Value::TRUE {
                        Value::UNKNOWN
                    } else {
                        Value::FALSE
                    }
                } else if runtime.intended == Value::TRUE {
                    Value::FALSE
                } else {
                    Value::TRUE
                };
                runtime.intended = next;
            } else {
                let cur = runtime.intended.to_u64().unwrap_or(0);
                let next = (cur.wrapping_add(1)) & Value::mask_for(width.width());
                runtime.intended = Value::create_known(width, next);
            }
            runtime.intended
        };
        let drive = Self::apply_pull(&attrs_clone, intended);
        state.set_port(0, drive, 1);
        true
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let bds = self.offset_bounds(ctx.attrs);
        let is_output = ctx.attrs.get_str("type", "input") != "input";
        let width = ctx.attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let radix = ctx.attrs.get_radix(StandardAttrs::RADIX, RadixOption::Bin);
        let runtime = ctx
            .state
            .and_then(|s| s.as_any().downcast_ref::<PinRuntimeValue>());
        let val = if is_output {
            ctx.port_values
                .first()
                .copied()
                .unwrap_or_else(|| Value::create_unknown(width))
        } else {
            runtime
                .map(|r| r.intended)
                .unwrap_or_else(|| Self::behavior_default(ctx.attrs))
        };
        let facing = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let new_pins = ctx.attrs.get_str(StandardAttrs::APPEARANCE, "NewPins") == "NewPins";
        let x = ctx.location.x as f32 + bds.x as f32;
        let y = ctx.location.y as f32 + bds.y as f32;
        draw_value_box(
            ctx,
            cmds,
            x,
            y,
            bds.width as f32,
            bds.height as f32,
            val,
            radix,
            is_output,
            is_output && width.width() == 1,
            facing,
            new_pins,
        );
    }

    fn is_loggable(&self, _attrs: &AttributeSet) -> bool {
        true
    }

    fn log_value(&self, state: &mut InstanceState<'_>, _option: Option<&str>) -> Value {
        state.get_port_value(0)
    }
}

// ============================================================================
// 2. Probe
// ============================================================================

#[derive(Debug, Default)]
pub struct ProbeFactory;

impl ComponentFactory for ProbeFactory {
    fn library_id(&self) -> &'static str {
        "Wiring"
    }

    fn name(&self) -> &'static str {
        "Probe"
    }

    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::Probe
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
                StandardAttrs::RADIX,
                "Radix",
                AttributeKind::Radix,
                AttributeValue::Radix(RadixOption::Bin),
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
            AttributeDef::new(
                StandardAttrs::APPEARANCE,
                "Appearance",
                AttributeKind::Option(vec!["NewPins".to_string(), "classic".to_string()]),
                AttributeValue::Option("NewPins".to_string()),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let radix = attrs.get_radix(StandardAttrs::RADIX, RadixOption::Bin);
        let new_pins = attrs.get_str(StandardAttrs::APPEARANCE, "NewPins") == "NewPins";
        probe_bounds(facing, BitWidth::create(8), radix, new_pins, false)
    }

    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![Port::input(0, 0, BitWidth::UNKNOWN)]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let v = state.get_port_value(0);
        state.set_data(PinRuntimeValue { intended: v, found: v });
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let bds = self.offset_bounds(ctx.attrs);
        let radix = ctx.attrs.get_radix(StandardAttrs::RADIX, RadixOption::Bin);
        let val = ctx.port_values.first().copied().unwrap_or(Value::UNKNOWN);
        let facing = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let new_pins = ctx.attrs.get_str(StandardAttrs::APPEARANCE, "NewPins") == "NewPins";
        draw_value_box(
            ctx,
            cmds,
            ctx.location.x as f32 + bds.x as f32,
            ctx.location.y as f32 + bds.y as f32,
            bds.width as f32,
            bds.height as f32,
            val,
            radix,
            true,
            false,
            facing,
            new_pins,
        );
    }

    fn is_loggable(&self, _attrs: &AttributeSet) -> bool {
        true
    }

    fn log_value(&self, state: &mut InstanceState<'_>, _option: Option<&str>) -> Value {
        state.get_port_value(0)
    }
}

// ============================================================================
// 3. Tunnel
// ============================================================================

#[derive(Debug, Default)]
pub struct TunnelFactory;

impl ComponentFactory for TunnelFactory {
    fn library_id(&self) -> &'static str {
        "Wiring"
    }

    fn name(&self) -> &'static str {
        "Tunnel"
    }

    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::Tunnel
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
        let lbl = attrs.get_str(StandardAttrs::LABEL, "");
        let w = (lbl.len() as i32 * 8 + 16).max(20);
        match facing {
            Direction::East => Bounds::new(-w, -10, w, 20),
            Direction::West => Bounds::new(0, -10, w, 20),
            Direction::North => Bounds::new(-w / 2, 0, w, 20),
            Direction::South => Bounds::new(-w / 2, -20, w, 20),
        }
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let width = attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        vec![Port::inout(0, 0, width)]
    }

    fn propagate(&self, _state: &mut InstanceState<'_>) {}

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
            stroke: Some((ctx.stroke_color, 1.5)),
            radius: 3.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + bds.width as f32 * 0.5,
            y: y + bds.height as f32 * 0.5,
            text: ctx.attrs.get_str(StandardAttrs::LABEL, "").to_string(),
            font: ctx.attrs.get_font(StandardAttrs::LABEL_FONT),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

// ============================================================================
// 4. Pull Resistor
// ============================================================================

#[derive(Debug, Default)]
pub struct PullResistorFactory;

impl ComponentFactory for PullResistorFactory {
    fn library_id(&self) -> &'static str {
        "Wiring"
    }

    fn name(&self) -> &'static str {
        "Pull Resistor"
    }

    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::PullResistor
    }

    fn pull_value(&self, attrs: &AttributeSet) -> Option<Value> {
        Some(match attrs.get_str("pull", "0") {
            "1" => Value::TRUE,
            "X" => Value::ERROR,
            _ => Value::FALSE,
        })
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                StandardAttrs::FACING,
                "Facing",
                AttributeKind::Direction,
                AttributeValue::Direction(Direction::South),
            ),
            AttributeDef::new(
                "pull",
                "Pull Direction",
                AttributeKind::Option(vec!["0".to_string(), "1".to_string(), "X".to_string()]),
                AttributeValue::Option("0".to_string()),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::South);
        Bounds::new(-10, 0, 20, 30).rotate(Direction::South, facing, 0, 0)
    }

    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![Port::inout(0, 0, BitWidth::UNKNOWN)]
    }

    fn propagate(&self, _state: &mut InstanceState<'_>) {}

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let facing = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::South);
        let p_end = Location::new(0, 0).translate_dir(facing, 20);
        let x0 = ctx.location.x as f32;
        let y0 = ctx.location.y as f32;
        let x1 = x0 + p_end.x as f32;
        let y1 = y0 + p_end.y as f32;
        cmds.push(ShapeCmd::Line {
            x0,
            y0,
            x1,
            y1,
            width: 2.0,
            color: ctx.stroke_color,
        });
        cmds.push(ShapeCmd::Rect {
            x: (x0 + x1) * 0.5 - 5.0,
            y: (y0 + y1) * 0.5 - 5.0,
            w: 10.0,
            h: 10.0,
            fill: Some(Color::WHITE),
            stroke: Some((ctx.stroke_color, 1.5)),
            radius: 0.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x1,
            y: y1 + 8.0,
            text: ctx.attrs.get_str("pull", "0").to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

// ============================================================================
// 5. Clock
// ============================================================================

#[derive(Clone, Debug)]
struct ClockState {
    sending: Value,
}
impl_component_state!(ClockState);

#[derive(Debug, Default)]
pub struct ClockFactory;

impl ClockFactory {
    fn compute_desired(half_cycles: u64, attrs: &AttributeSet) -> Value {
        let high = attrs.get_int("highDuration", 1).max(1) as u64;
        let low = attrs.get_int("lowDuration", 1).max(1) as u64;
        let cycle = high + low;
        let raw_phase = attrs.get_int("phaseOffset", 0) as i64;
        let phase = ((raw_phase % cycle as i64) + cycle as i64) as u64 % cycle;
        if ((half_cycles + phase) % cycle) < low {
            Value::FALSE
        } else {
            Value::TRUE
        }
    }
}

impl ComponentFactory for ClockFactory {
    fn library_id(&self) -> &'static str {
        "Wiring"
    }

    fn name(&self) -> &'static str {
        "Clock"
    }

    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::Clock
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
                "highDuration",
                "High Duration",
                AttributeKind::IntRange { min: 1, max: 1_000_000 },
                AttributeValue::Int(1),
            ),
            AttributeDef::new(
                "lowDuration",
                "Low Duration",
                AttributeKind::IntRange { min: 1, max: 1_000_000 },
                AttributeValue::Int(1),
            ),
            AttributeDef::new(
                "phaseOffset",
                "Phase Offset",
                AttributeKind::Int,
                AttributeValue::Int(0),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL,
                "Label",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL_LOC,
                "Label Location",
                AttributeKind::Direction,
                AttributeValue::Direction(Direction::West),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL_FONT,
                "Label Font",
                AttributeKind::Font,
                AttributeValue::Font(FontSpec::default()),
            ),
            AttributeDef::new(
                StandardAttrs::APPEARANCE,
                "Appearance",
                AttributeKind::Option(vec!["NewPins".to_string(), "classic".to_string()]),
                AttributeValue::Option("NewPins".to_string()),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let new_pins = attrs.get_str(StandardAttrs::APPEARANCE, "NewPins") == "NewPins";
        probe_bounds(facing, BitWidth::ONE, RadixOption::Bin, new_pins, new_pins)
    }

    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![Port::output(0, 0, 1)]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let desired = Self::compute_desired(state.half_clock_cycles, state.attrs);
        let st = state.get_or_init_data(|| ClockState { sending: desired });
        let out = st.sending;
        state.set_port(0, out, 1);
    }

    fn tick(&self, state: &mut InstanceState<'_>, half_cycles: u64) {
        let desired = Self::compute_desired(half_cycles, state.attrs);
        let st = state.get_or_init_data(|| ClockState { sending: desired });
        st.sending = desired;
        state.set_port(0, desired, 1);
    }

    fn poke(&self, state: &mut InstanceState<'_>, _local: Location, pressed: bool) -> bool {
        if !pressed {
            return false;
        }
        let cur = state
            .data::<ClockState>()
            .map(|c| c.sending)
            .unwrap_or(Value::FALSE);
        let toggled = if cur == Value::TRUE {
            Value::FALSE
        } else {
            Value::TRUE
        };
        state.set_data(ClockState { sending: toggled });
        state.set_port(0, toggled, 1);
        true
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let bds = self.offset_bounds(ctx.attrs);
        let x = ctx.location.x as f32 + bds.x as f32;
        let y = ctx.location.y as f32 + bds.y as f32;
        let sending = ctx
            .state
            .and_then(|s| s.as_any().downcast_ref::<ClockState>())
            .map(|c| c.sending)
            .unwrap_or_else(|| ctx.port_values.first().copied().unwrap_or(Value::FALSE));
        cmds.push(ShapeCmd::Rect {
            x,
            y,
            w: bds.width as f32,
            h: bds.height as f32,
            fill: Some(Color::WHITE),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 0.0,
        });
        let c = single_bit_color(sending, ctx.false_color, ctx.true_color, ctx.unknown_color, ctx.error_color, ctx.multi_color);
        let cx = x + bds.width as f32 * 0.5;
        let cy = y + bds.height as f32 * 0.5;
        let pts = vec![
            (cx - 6.0, cy),
            (cx - 6.0, cy - 4.0),
            (cx, cy - 4.0),
            (cx, cy + 4.0),
            (cx + 6.0, cy + 4.0),
            (cx + 6.0, cy),
        ];
        cmds.push(ShapeCmd::Poly {
            points: pts,
            closed: false,
            fill: None,
            stroke: Some((c, 2.0)),
        });
    }

    fn is_loggable(&self, _attrs: &AttributeSet) -> bool {
        true
    }

    fn log_value(&self, state: &mut InstanceState<'_>, _option: Option<&str>) -> Value {
        state
            .data::<ClockState>()
            .map(|c| c.sending)
            .unwrap_or(Value::FALSE)
    }
}

// ============================================================================
// 6. Power-On Reset (POR)
// ============================================================================

#[derive(Clone, Debug)]
struct PorState {
    cycles_left: u32,
}
impl_component_state!(PorState);

#[derive(Debug, Default)]
pub struct PowerOnResetFactory;

impl ComponentFactory for PowerOnResetFactory {
    fn library_id(&self) -> &'static str {
        "Wiring"
    }

    fn name(&self) -> &'static str {
        "POR"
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
                "porsize",
                "Size",
                AttributeKind::Option(vec!["3".to_string(), "1".to_string(), "2".to_string()]),
                AttributeValue::Option("3".to_string()),
            ),
            AttributeDef::new(
                "porTransition",
                "Transition",
                AttributeKind::Option(vec!["1".to_string(), "2".to_string()]),
                AttributeValue::Option("1".to_string()),
            ),
            AttributeDef::new(
                "PorHighDuration",
                "Duration",
                AttributeKind::IntRange { min: 1, max: 10 },
                AttributeValue::Int(2),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let (w, h) = match attrs.get_str("porsize", "3") {
            "2" => (20, 20),
            "1" => (40, 20),
            _ => (60, 20),
        };
        Bounds::new(-w, -h / 2, w, h).rotate(Direction::East, facing, 0, 0)
    }

    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![Port::output(0, 0, 1)]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let dur = state.attrs.get_int("PorHighDuration", 2).clamp(1, 10) as u32;
        let h_to_l = state.attrs.get_str("porTransition", "1") == "1";
        let st = state.get_or_init_data(|| PorState { cycles_left: dur });
        let active = st.cycles_left > 0;
        let out = if active ^ !h_to_l { Value::TRUE } else { Value::FALSE };
        if st.cycles_left > 0 {
            st.cycles_left -= 1;
            state.mark_dirty();
        }
        state.set_port(0, out, 1);
    }

    fn poke(&self, state: &mut InstanceState<'_>, _local: Location, pressed: bool) -> bool {
        if !pressed {
            return false;
        }
        let dur = state.attrs.get_int("PorHighDuration", 2).clamp(1, 10) as u32;
        state.set_data(PorState { cycles_left: dur });
        true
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
            stroke: Some((ctx.stroke_color, 1.5)),
            radius: 0.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + bds.width as f32 * 0.5,
            y: y + bds.height as f32 * 0.5,
            text: "POR".to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

// ============================================================================
// 7. Constant / Power / Ground / DoNotConnect
// ============================================================================

#[derive(Debug)]
pub enum SimpleWiringKind {
    Constant,
    Power,
    Ground,
    NoConnect,
}

#[derive(Debug)]
pub struct SimpleWiringFactory {
    pub kind: SimpleWiringKind,
}

impl ComponentFactory for SimpleWiringFactory {
    fn library_id(&self) -> &'static str {
        "Wiring"
    }

    fn name(&self) -> &'static str {
        match self.kind {
            SimpleWiringKind::Constant => "Constant",
            SimpleWiringKind::Power => "Power",
            SimpleWiringKind::Ground => "Ground",
            SimpleWiringKind::NoConnect => "NoConnect",
        }
    }

    fn default_attributes(&self) -> AttributeSet {
        match self.kind {
            SimpleWiringKind::Constant => AttributeSet::new(vec![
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
                    "value",
                    "Value",
                    AttributeKind::HexU64,
                    AttributeValue::HexU64(1),
                ),
            ]),
            SimpleWiringKind::Power | SimpleWiringKind::Ground => AttributeSet::new(vec![
                AttributeDef::new(
                    StandardAttrs::FACING,
                    "Facing",
                    AttributeKind::Direction,
                    AttributeValue::Direction(match self.kind {
                        SimpleWiringKind::Power => Direction::North,
                        _ => Direction::South,
                    }),
                ),
                AttributeDef::new(
                    StandardAttrs::WIDTH,
                    "Data Bits",
                    AttributeKind::BitWidth { min: 1, max: 64 },
                    AttributeValue::BitWidth(BitWidth::ONE),
                ),
            ]),
            SimpleWiringKind::NoConnect => AttributeSet::new(vec![AttributeDef::new(
                StandardAttrs::WIDTH,
                "Data Bits",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::ONE),
            )]),
        }
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        match self.kind {
            SimpleWiringKind::Constant => {
                let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
                let bw = attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE).width() as i32;
                let digits = ((bw + 3) / 4).max(1);
                let w = (digits * 8 + 8).max(16);
                let snapped = ((w + 9) / 10) * 10;
                Bounds::new(-snapped, -8, snapped, 16).rotate(Direction::East, facing, 0, 0)
            }
            SimpleWiringKind::Power => {
                let facing = attrs.get_direction(StandardAttrs::FACING, Direction::North);
                Bounds::new(-7, -15, 14, 15).rotate(Direction::North, facing, 0, 0)
            }
            SimpleWiringKind::Ground => {
                let facing = attrs.get_direction(StandardAttrs::FACING, Direction::South);
                Bounds::new(-9, 0, 18, 15).rotate(Direction::South, facing, 0, 0)
            }
            SimpleWiringKind::NoConnect => Bounds::new(-5, -5, 10, 10),
        }
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let w = attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        match self.kind {
            SimpleWiringKind::NoConnect => vec![Port::inout(0, 0, w)],
            _ => vec![Port::output(0, 0, w)],
        }
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let w = state.attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        match self.kind {
            SimpleWiringKind::Constant => {
                let v = state.attrs.get_u64("value", 1);
                state.set_port(0, Value::create_known(w, v), 1);
            }
            SimpleWiringKind::Power => {
                let v = Value::mask_for(w.width());
                state.set_port(0, Value::create_known(w, v), 1);
            }
            SimpleWiringKind::Ground => {
                state.set_port(0, Value::create_known(w, 0), 1);
            }
            SimpleWiringKind::NoConnect => {}
        }
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let bds = self.offset_bounds(ctx.attrs);
        let x = ctx.location.x as f32;
        let y = ctx.location.y as f32;
        match self.kind {
            SimpleWiringKind::Constant => {
                let val = ctx.attrs.get_u64("value", 1);
                let w = ctx.attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
                let v = Value::create_known(w, val);
                cmds.push(ShapeCmd::Rect {
                    x: x + bds.x as f32,
                    y: y + bds.y as f32,
                    w: bds.width as f32,
                    h: bds.height as f32,
                    fill: Some(Color::rgb(230, 230, 230)),
                    stroke: Some((ctx.stroke_color, 1.0)),
                    radius: 0.0,
                });
                cmds.push(ShapeCmd::Text {
                    x: x + bds.x as f32 + bds.width as f32 * 0.5,
                    y: y + bds.y as f32 + bds.height as f32 * 0.5,
                    text: format!("0x{}", v.to_hex_string()),
                    font: FontSpec::default(),
                    color: ctx.stroke_color,
                    h_align: 0,
                    v_align: 0,
                });
            }
            SimpleWiringKind::Power => {
                cmds.push(ShapeCmd::Poly {
                    points: vec![(x, y - 14.0), (x - 7.0, y - 3.0), (x + 7.0, y - 3.0)],
                    closed: true,
                    fill: None,
                    stroke: Some((ctx.true_color, 2.0)),
                });
                cmds.push(ShapeCmd::Line {
                    x0: x,
                    y0: y - 3.0,
                    x1: x,
                    y1: y,
                    width: 2.0,
                    color: ctx.true_color,
                });
            }
            SimpleWiringKind::Ground => {
                cmds.push(ShapeCmd::Line { x0: x, y0: y, x1: x, y1: y + 6.0, width: 2.0, color: ctx.false_color });
                cmds.push(ShapeCmd::Line { x0: x - 8.0, y0: y + 6.0, x1: x + 8.0, y1: y + 6.0, width: 2.0, color: ctx.false_color });
                cmds.push(ShapeCmd::Line { x0: x - 5.0, y0: y + 10.0, x1: x + 5.0, y1: y + 10.0, width: 2.0, color: ctx.false_color });
                cmds.push(ShapeCmd::Line { x0: x - 2.0, y0: y + 14.0, x1: x + 2.0, y1: y + 14.0, width: 2.0, color: ctx.false_color });
            }
            SimpleWiringKind::NoConnect => {
                cmds.push(ShapeCmd::Line { x0: x - 4.0, y0: y - 4.0, x1: x + 4.0, y1: y + 4.0, width: 2.0, color: Color::RED });
                cmds.push(ShapeCmd::Line { x0: x - 4.0, y0: y + 4.0, x1: x + 4.0, y1: y - 4.0, width: 2.0, color: Color::RED });
            }
        }
    }
}

// ============================================================================
// 8. Transistor & Transmission Gate
// ============================================================================

#[derive(Debug, Default)]
pub struct TransistorFactory;

impl TransistorFactory {
    fn gate_delta(facing: Direction, top_right: bool) -> (i32, i32, i32, i32) {
        let (dx, dy) = facing.unit_vector();
        // Port 1 (input): (40*dx, 40*dy) or wait: facing vector uses North=(0,-1), East=(1,0)
        // Wait: Logisim Java Transistor uses:
        // East: reverse facing = (-1, 0) so dx = -1, dy = 0 => Wait let's match Transistor.java lines 248-274!
        let rx = -dx;
        let ry = -dy;
        let is_top_right = (facing == Direction::North || facing == Direction::South) == top_right;
        let (gx, gy) = if is_top_right {
            (20 * (rx + ry), 20 * (-rx + ry))
        } else {
            (20 * (rx - ry), 20 * (rx + ry))
        };
        (40 * rx, 40 * ry, gx, gy)
    }
}

impl ComponentFactory for TransistorFactory {
    fn library_id(&self) -> &'static str {
        "Wiring"
    }

    fn name(&self) -> &'static str {
        "Transistor"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "type",
                "Type",
                AttributeKind::Option(vec!["p".to_string(), "n".to_string()]),
                AttributeValue::Option("p".to_string()),
            ),
            AttributeDef::new(
                StandardAttrs::FACING,
                "Facing",
                AttributeKind::Direction,
                AttributeValue::Direction(Direction::East),
            ),
            AttributeDef::new(
                StandardAttrs::SELECT_LOC,
                "Gate Location",
                AttributeKind::Option(vec!["tl".to_string(), "br".to_string()]),
                AttributeValue::Option("tl".to_string()),
            ),
            AttributeDef::new(
                StandardAttrs::WIDTH,
                "Data Bits",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::ONE),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let top_right = attrs.get_str(StandardAttrs::SELECT_LOC, "tl") == "tl";
        let delta = if top_right { 20 } else { 0 };
        Bounds::new(-40, -delta, 40, 20).rotate(Direction::East, facing, 0, 0)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let w = attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let top_right = attrs.get_str(StandardAttrs::SELECT_LOC, "tl") == "tl";
        let (ix, iy, gx, gy) = Self::gate_delta(facing, top_right);
        vec![
            Port::output(0, 0, w),
            Port::input(ix, iy, w),
            Port::input(gx, gy, 1),
        ]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let w = state.attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let is_p = state.attrs.get_str("type", "p") == "p";
        let src = state.get_port_value(1);
        let gate = state.get_port_value(2);
        let out = if gate == Value::ERROR || gate == Value::UNKNOWN {
            Value::create_unknown(w)
        } else {
            let active = if is_p { gate == Value::FALSE } else { gate == Value::TRUE };
            if active {
                // Weak pass or error if strong opposite type rail
                src
            } else {
                Value::create_unknown(w)
            }
        };
        state.set_port(0, out, 1);
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let bds = self.offset_bounds(ctx.attrs);
        cmds.push(ShapeCmd::Rect {
            x: ctx.location.x as f32 + bds.x as f32,
            y: ctx.location.y as f32 + bds.y as f32,
            w: bds.width as f32,
            h: bds.height as f32,
            fill: None,
            stroke: Some((ctx.stroke_color, 1.5)),
            radius: 0.0,
        });
    }
}

#[derive(Debug, Default)]
pub struct TransmissionGateFactory;

impl ComponentFactory for TransmissionGateFactory {
    fn library_id(&self) -> &'static str {
        "Wiring"
    }

    fn name(&self) -> &'static str {
        "Transmission Gate"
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
                StandardAttrs::SELECT_LOC,
                "Gate Location",
                AttributeKind::Option(vec!["tl".to_string(), "br".to_string()]),
                AttributeValue::Option("tl".to_string()),
            ),
            AttributeDef::new(
                StandardAttrs::WIDTH,
                "Data Bits",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::ONE),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(-40, -20, 40, 40).rotate(Direction::East, facing, 0, 0)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let w = attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let (dx, dy) = facing.unit_vector();
        let rx = -dx;
        let ry = -dy;
        let top_right = attrs.get_str(StandardAttrs::SELECT_LOC, "tl") == "tl";
        let swap = (facing == Direction::North || facing == Direction::South) == top_right;
        let a = (20 * (rx - ry), 20 * (rx + ry));
        let b = (20 * (rx + ry), 20 * (-rx + ry));
        let (g0, g1) = if swap { (b, a) } else { (a, b) };
        vec![
            Port::output(0, 0, w),
            Port::input(40 * rx, 40 * ry, w),
            Port::input(g0.0, g0.1, 1),
            Port::input(g1.0, g1.1, 1),
        ]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let w = state.attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let src = state.get_port_value(1);
        let g_n = state.get_port_value(2); // active high nMOS gate
        let g_p = state.get_port_value(3); // active low pMOS gate
        let out = if g_n == Value::TRUE && g_p == Value::FALSE {
            src
        } else if g_n == Value::ERROR || g_p == Value::ERROR {
            Value::create_error(w)
        } else {
            Value::create_unknown(w)
        };
        state.set_port(0, out, 1);
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let bds = self.offset_bounds(ctx.attrs);
        cmds.push(ShapeCmd::Rect {
            x: ctx.location.x as f32 + bds.x as f32,
            y: ctx.location.y as f32 + bds.y as f32,
            w: bds.width as f32,
            h: bds.height as f32,
            fill: Some(Color::WHITE),
            stroke: Some((ctx.stroke_color, 1.5)),
            radius: 0.0,
        });
    }
}

// ============================================================================
// 9. Bit Extender
// ============================================================================

#[derive(Debug, Default)]
pub struct BitExtenderFactory;

impl ComponentFactory for BitExtenderFactory {
    fn library_id(&self) -> &'static str {
        "Wiring"
    }

    fn name(&self) -> &'static str {
        "Bit Extender"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "in_width",
                "Input Bit Width",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::create(8)),
            ),
            AttributeDef::new(
                "out_width",
                "Output Bit Width",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::create(16)),
            ),
            AttributeDef::new(
                "type",
                "Extension Type",
                AttributeKind::Option(vec![
                    "zero".to_string(),
                    "one".to_string(),
                    "sign".to_string(),
                    "input".to_string(),
                ]),
                AttributeValue::Option("sign".to_string()),
            ),
        ])
    }

    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(-40, -20, 40, 40)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let in_w = attrs.get_width("in_width", BitWidth::create(8));
        let out_w = attrs.get_width("out_width", BitWidth::create(16));
        let mut ps = vec![
            Port::output(0, 0, out_w),
            Port::input(-40, 0, in_w),
        ];
        if attrs.get_str("type", "sign") == "input" {
            ps.push(Port::input(-20, -20, 1));
        }
        ps
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let in_val = state.get_port_value(1);
        let in_w = state.attrs.get_width("in_width", BitWidth::create(8)).width();
        let out_w = state.attrs.get_width("out_width", BitWidth::create(16)).width();
        let extend_bit = match state.attrs.get_str("type", "sign") {
            "zero" => Value::FALSE,
            "one" => Value::TRUE,
            "input" => state.get_port_value(2),
            _ => {
                if in_w == 0 {
                    Value::FALSE
                } else {
                    in_val.get((in_w - 1) as usize)
                }
            }
        };
        let out = in_val.extend_width(out_w, extend_bit);
        state.set_port(0, out, 1);
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let x = ctx.location.x as f32;
        let y = ctx.location.y as f32;
        cmds.push(ShapeCmd::Rect {
            x: x - 40.0,
            y: y - 20.0,
            w: 40.0,
            h: 40.0,
            fill: Some(Color::WHITE),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 0.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x - 20.0,
            y,
            text: "extend".to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

pub fn register_wiring_library(reg: &mut FactoryRegistry) {
    reg.register(Arc::new(PinFactory));
    reg.register(Arc::new(ProbeFactory));
    reg.register(Arc::new(TunnelFactory));
    reg.register(Arc::new(PullResistorFactory));
    reg.register(Arc::new(ClockFactory));
    reg.register(Arc::new(PowerOnResetFactory));
    reg.register(Arc::new(SimpleWiringFactory { kind: SimpleWiringKind::Constant }));
    reg.register(Arc::new(SimpleWiringFactory { kind: SimpleWiringKind::Power }));
    reg.register(Arc::new(SimpleWiringFactory { kind: SimpleWiringKind::Ground }));
    reg.register(Arc::new(SimpleWiringFactory { kind: SimpleWiringKind::NoConnect }));
    reg.register(Arc::new(TransistorFactory));
    reg.register(Arc::new(TransmissionGateFactory));
    reg.register(Arc::new(BitExtenderFactory));
}
