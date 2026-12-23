use logisim_core::component::{ComponentFactory, ComponentSpecialKind, PaintContext, Port, ShapeCmd};
use logisim_core::state::InstanceState;
use logisim_core::{impl_component_state, FactoryRegistry};
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, BitWidth, Bounds, Color, Direction,
    FontSpec, Location, StandardAttrs, Value,
};
use std::collections::VecDeque;
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
struct SwitchToggleState {
    closed: bool,
}
impl_component_state!(SwitchToggleState);

// ============================================================================
// 1. Switch & TwoWaySwitch
// ============================================================================

#[derive(Debug, Default)]
pub struct SwitchFactory;

impl ComponentFactory for SwitchFactory {
    fn library_id(&self) -> &'static str {
        "Input/Output-Extra"
    }

    fn name(&self) -> &'static str {
        "Switch"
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
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let f = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(-20, -10, 20, 20).rotate(Direction::East, f, 0, 0)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let w = attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let in_loc = Location::ORIGIN.translate_dir(attrs.get_direction(StandardAttrs::FACING, Direction::East), -20);
        vec![Port::input(in_loc.x, in_loc.y, w), Port::output(0, 0, w)]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let w = state.attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let closed = state.data::<SwitchToggleState>().is_some_and(|s| s.closed);
        let out = if closed { state.get_port_value(0) } else { Value::create_unknown(w) };
        state.set_port(1, out, 1);
    }

    fn poke(&self, state: &mut InstanceState<'_>, _local: Location, pressed: bool) -> bool {
        if !pressed {
            return false;
        }
        let st = state.get_or_init_data(SwitchToggleState::default);
        st.closed = !st.closed;
        true
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let bds = self.offset_bounds(ctx.attrs);
        let closed = ctx
            .state
            .and_then(|s| s.as_any().downcast_ref::<SwitchToggleState>())
            .is_some_and(|s| s.closed);
        let x0 = ctx.location.x as f32 + bds.x as f32;
        let y = ctx.location.y as f32;
        cmds.push(ShapeCmd::Line {
            x0,
            y0: y,
            x1: x0 + bds.width as f32,
            y1: if closed { y } else { y - 8.0 },
            width: 2.5,
            color: ctx.stroke_color,
        });
    }
}

#[derive(Debug, Default)]
pub struct TwoWaySwitchFactory;

impl ComponentFactory for TwoWaySwitchFactory {
    fn library_id(&self) -> &'static str {
        "Input/Output-Extra"
    }

    fn name(&self) -> &'static str {
        "TwoWaySwitch"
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
                "mode",
                "Mode",
                AttributeKind::Option(vec!["1in2out".to_string(), "2in1out".to_string()]),
                AttributeValue::Option("1in2out".to_string()),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let f = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(0, -15, 20, 30).rotate(Direction::East, f, 0, 0)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let w = attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let f = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let two_in = attrs.get_str("mode", "1in2out") == "2in1out";
        let cx = if two_in { 20 } else { 0 };
        let px = if two_in { 0 } else { 20 };
        let p_c = Location::new(cx, 0).rotate(Direction::East, f, 0, 0);
        let p_a = Location::new(px, -10).rotate(Direction::East, f, 0, 0);
        let p_b = Location::new(px, 10).rotate(Direction::East, f, 0, 0);
        if two_in {
            vec![
                Port::output(p_c.x, p_c.y, w),
                Port::input(p_a.x, p_a.y, w),
                Port::input(p_b.x, p_b.y, w),
            ]
        } else {
            vec![
                Port::input(p_c.x, p_c.y, w),
                Port::output(p_a.x, p_a.y, w),
                Port::output(p_b.x, p_b.y, w),
            ]
        }
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let w = state.attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let top = state.data::<SwitchToggleState>().is_none_or(|s| !s.closed);
        if state.attrs.get_str("mode", "1in2out") == "2in1out" {
            let v = state.get_port_value(if top { 1 } else { 2 });
            state.set_port(0, v, 1);
        } else {
            let v = state.get_port_value(0);
            state.set_port(1, if top { v } else { Value::create_unknown(w) }, 1);
            state.set_port(2, if top { Value::create_unknown(w) } else { v }, 1);
        }
    }

    fn poke(&self, state: &mut InstanceState<'_>, _local: Location, pressed: bool) -> bool {
        if !pressed {
            return false;
        }
        let st = state.get_or_init_data(SwitchToggleState::default);
        st.closed = !st.closed;
        true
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

// ============================================================================
// 2. Buzzer, Slider, TwoPinLed
// ============================================================================

#[derive(Debug, Default)]
pub struct BuzzerFactory;

impl ComponentFactory for BuzzerFactory {
    fn library_id(&self) -> &'static str {
        "Input/Output-Extra"
    }

    fn name(&self) -> &'static str {
        "Buzzer"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "vol_width",
                "Volume Bit Width",
                AttributeKind::BitWidth { min: 1, max: 8 },
                AttributeValue::BitWidth(BitWidth::create(7)),
            ),
            AttributeDef::new(
                "freq_measure",
                "Frequency Units",
                AttributeKind::Option(vec!["Hz".to_string(), "dHz".to_string()]),
                AttributeValue::Option("Hz".to_string()),
            ),
        ])
    }

    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(0, -20, 40, 40)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let vw = attrs.get_width("vol_width", BitWidth::create(7));
        vec![Port::input(0, -10, 14), Port::input(0, 10, vw), Port::input(0, 0, 1)]
    }

    fn propagate(&self, _state: &mut InstanceState<'_>) {}

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        cmds.push(ShapeCmd::Oval {
            cx: ctx.location.x as f32 + 20.0,
            cy: ctx.location.y as f32,
            rx: 18.0,
            ry: 18.0,
            fill: Some(Color::LIGHT_GRAY),
            stroke: Some((ctx.stroke_color, 2.0)),
        });
    }
}

#[derive(Clone, Debug, Default)]
struct SliderState {
    value: u64,
}
impl_component_state!(SliderState);

#[derive(Debug, Default)]
pub struct SliderFactory;

impl ComponentFactory for SliderFactory {
    fn library_id(&self) -> &'static str {
        "Input/Output-Extra"
    }

    fn name(&self) -> &'static str {
        "Slider"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                StandardAttrs::WIDTH,
                "Data Bits",
                AttributeKind::BitWidth { min: 1, max: 8 },
                AttributeValue::BitWidth(BitWidth::create(8)),
            ),
            AttributeDef::new(
                "Direction",
                "Direction",
                AttributeKind::Option(vec!["left_to_right".to_string(), "right_to_left".to_string()]),
                AttributeValue::Option("left_to_right".to_string()),
            ),
        ])
    }

    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(-100, -10, 100, 20)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let w = attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(8));
        vec![Port::output(0, 0, w)]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let w = state.attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(8));
        let v = state.data::<SliderState>().map(|s| s.value).unwrap_or(0);
        state.set_port(0, Value::create_known(w, v), 1);
    }

    fn poke(&self, state: &mut InstanceState<'_>, local: Location, pressed: bool) -> bool {
        if !pressed {
            return false;
        }
        let max = Value::mask_for(state.attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(8)).width());
        let ratio = ((local.x + 100) as f32 / 100.0).clamp(0.0, 1.0);
        state.set_data(SliderState {
            value: (ratio * max as f32).round() as u64,
        });
        true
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
            radius: 3.0,
        });
    }
}

#[derive(Debug, Default)]
pub struct TwoPinLedFactory;

impl ComponentFactory for TwoPinLedFactory {
    fn library_id(&self) -> &'static str {
        "Input/Output-Extra"
    }

    fn name(&self) -> &'static str {
        "TWOPINLED"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new("color", "Color", AttributeKind::Color, AttributeValue::Color(Color::RED)),
            AttributeDef::new("bipolar", "Bipolar", AttributeKind::Bool, AttributeValue::Bool(false)),
            AttributeDef::new(
                "reversecolor",
                "Reverse Color",
                AttributeKind::Color,
                AttributeValue::Color(Color::GREEN),
            ),
            AttributeDef::new(
                StandardAttrs::FACING,
                "Facing",
                AttributeKind::Direction,
                AttributeValue::Direction(Direction::East),
            ),
        ])
    }

    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(-10, -10, 20, 20)
    }

    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![Port::input(-10, 0, 1), Port::input(10, 0, 1)]
    }

    fn propagate(&self, _state: &mut InstanceState<'_>) {}

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let a = ctx.port_values.first().copied().unwrap_or(Value::FALSE);
        let k = ctx.port_values.get(1).copied().unwrap_or(Value::FALSE);
        let fill = if a == Value::TRUE && k == Value::FALSE {
            ctx.attrs.get_color("color", Color::RED)
        } else if ctx.attrs.get_bool("bipolar", false) && a == Value::FALSE && k == Value::TRUE {
            ctx.attrs.get_color("reversecolor", Color::GREEN)
        } else {
            Color::DARK_GRAY
        };
        cmds.push(ShapeCmd::Oval {
            cx: ctx.location.x as f32,
            cy: ctx.location.y as f32,
            rx: 8.0,
            ry: 8.0,
            fill: Some(fill),
            stroke: Some((ctx.stroke_color, 1.5)),
        });
    }
}

// ============================================================================
// 3. PlaRom, Digital Oscilloscope, NE555, ProgrammableGenerator
// ============================================================================

#[derive(Debug, Default)]
pub struct PlaRomFactory;

impl ComponentFactory for PlaRomFactory {
    fn library_id(&self) -> &'static str {
        "Input/Output-Extra"
    }

    fn name(&self) -> &'static str {
        "PlaRom"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "inputs",
                "Input Bits",
                AttributeKind::IntRange { min: 1, max: 8 },
                AttributeValue::Int(4),
            ),
            AttributeDef::new(
                "and",
                "Product Terms",
                AttributeKind::IntRange { min: 1, max: 32 },
                AttributeValue::Int(4),
            ),
            AttributeDef::new(
                "outputs",
                "Output Bits",
                AttributeKind::IntRange { min: 1, max: 8 },
                AttributeValue::Int(4),
            ),
            AttributeDef::new(
                "Contents",
                "Contents",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
        ])
    }

    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(0, -15, 60, 45)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let iw = attrs.get_int("inputs", 4).clamp(1, 8) as u8;
        let ow = attrs.get_int("outputs", 4).clamp(1, 8) as u8;
        vec![Port::input(0, 0, iw), Port::output(60, 0, ow), Port::input(30, 30, 1)]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let ow = state.attrs.get_int("outputs", 4).clamp(1, 8) as u8;
        let oe = state.get_port_value(2);
        if oe == Value::FALSE {
            state.set_port(1, Value::create_unknown_u8(ow), 1);
            return;
        }
        state.set_port(1, Value::create_known_u8(ow, 0), 1);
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
        cmds.push(ShapeCmd::Text {
            x: ctx.location.x as f32 + 30.0,
            y: ctx.location.y as f32 + 5.0,
            text: "PLA-ROM".to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

#[derive(Clone, Debug, Default)]
pub struct ScopeState {
    last_clk: Value,
    pub samples: VecDeque<Vec<Value>>,
}
impl_component_state!(ScopeState);

#[derive(Debug, Default)]
pub struct DigitalOscilloscopeFactory;

impl ComponentFactory for DigitalOscilloscopeFactory {
    fn library_id(&self) -> &'static str {
        "Input/Output-Extra"
    }

    fn name(&self) -> &'static str {
        "Digital Oscilloscope"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new("inputs", "Channels", AttributeKind::IntRange { min: 1, max: 16 }, AttributeValue::Int(4)),
            AttributeDef::new("nState", "States", AttributeKind::IntRange { min: 4, max: 128 }, AttributeValue::Int(20)),
            AttributeDef::new("frontlines", "Clock Edge", AttributeKind::Bool, AttributeValue::Bool(true)),
            AttributeDef::new("showclock", "Show Clock", AttributeKind::Bool, AttributeValue::Bool(true)),
            AttributeDef::new("color", "Trace Color", AttributeKind::Color, AttributeValue::Color(Color::GREEN)),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let ch = attrs.get_int("inputs", 4).clamp(1, 16);
        let n = attrs.get_int("nState", 20).clamp(4, 128);
        Bounds::new(0, -10, n * 8 + 40, ch * 30 + 20)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let ch = attrs.get_int("inputs", 4).clamp(1, 16);
        let mut ps: Vec<Port> = (0..ch).map(|i| Port::input(0, 30 * i, 1)).collect();
        ps.push(Port::input(20, 30 * ch + 10, 1)); // CLK
        ps.push(Port::input(30, 30 * ch + 10, 1)); // CLR
        ps
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let ch = state.attrs.get_int("inputs", 4).clamp(1, 16) as usize;
        let cap = state.attrs.get_int("nState", 20).clamp(4, 128) as usize;
        let row: Vec<Value> = (0..ch).map(|i| state.get_port_value(i)).collect();
        let clk = state.get_port_value(ch);
        let clr = state.get_port_value(ch + 1);
        let st = state.get_or_init_data(ScopeState::default);
        let rising = st.last_clk == Value::FALSE && clk == Value::TRUE;
        st.last_clk = clk;
        if clr == Value::TRUE {
            st.samples.clear();
        } else if rising {
            if st.samples.len() >= cap {
                st.samples.pop_front();
            }
            st.samples.push_back(row);
        }
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let bds = self.offset_bounds(ctx.attrs);
        cmds.push(ShapeCmd::Rect {
            x: ctx.location.x as f32 + bds.x as f32,
            y: ctx.location.y as f32 + bds.y as f32,
            w: bds.width as f32,
            h: bds.height as f32,
            fill: Some(Color::rgb(20, 28, 34)),
            stroke: Some((ctx.stroke_color, 1.5)),
            radius: 0.0,
        });
    }
}

#[derive(Debug, Default)]
pub struct Ne555Factory;

impl ComponentFactory for Ne555Factory {
    fn library_id(&self) -> &'static str {
        "Input/Output-Extra"
    }

    fn name(&self) -> &'static str {
        "NE555"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "mode",
                "Mode",
                AttributeKind::Option(vec!["astable".to_string(), "monostable".to_string()]),
                AttributeValue::Option("astable".to_string()),
            ),
            AttributeDef::new("r1", "R1 (Ohm)", AttributeKind::IntRange { min: 1000, max: 10_000_000 }, AttributeValue::Int(71_660)),
            AttributeDef::new("c1", "C1 (uF)", AttributeKind::IntRange { min: 10, max: 1000 }, AttributeValue::Int(10)),
        ])
    }

    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(-25, -20, 50, 40)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        if attrs.get_str("mode", "astable") == "monostable" {
            vec![Port::output(25, 0, 1), Port::input(-25, 10, 1)]
        } else {
            vec![Port::output(25, 0, 1)]
        }
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let val = if state.half_clock_cycles % 2 == 1 { Value::TRUE } else { Value::FALSE };
        state.set_port(0, val, 1);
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
        cmds.push(ShapeCmd::Text {
            x: ctx.location.x as f32,
            y: ctx.location.y as f32,
            text: "555".to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

#[derive(Debug, Default)]
pub struct ProgrammableGeneratorFactory;

impl ComponentFactory for ProgrammableGeneratorFactory {
    fn library_id(&self) -> &'static str {
        "Input/Output-Extra"
    }

    fn name(&self) -> &'static str {
        "ProgrammableGenerator"
    }

    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::Clock
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new("nState", "States", AttributeKind::IntRange { min: 1, max: 128 }, AttributeValue::Int(8)),
            AttributeDef::new("Contents", "Pattern", AttributeKind::String, AttributeValue::String("01010101".into())),
        ])
    }

    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(-40, -15, 40, 30)
    }

    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![Port::output(0, 0, 1)]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let pat = state.attrs.get_str("Contents", "01010101");
        let n = state.attrs.get_int("nState", 8).max(1) as usize;
        let idx = (state.half_clock_cycles as usize) % n;
        let ch = pat.as_bytes().get(idx % pat.len().max(1)).copied().unwrap_or(b'0');
        state.set_port(0, if ch == b'1' { Value::TRUE } else { Value::FALSE }, 1);
    }

    fn tick(&self, state: &mut InstanceState<'_>, half_cycles: u64) {
        let _ = half_cycles;
        self.propagate(state);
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
        cmds.push(ShapeCmd::Text {
            x: ctx.location.x as f32 - 20.0,
            y: ctx.location.y as f32,
            text: "PG".to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

pub fn register_extra_io_library(reg: &mut FactoryRegistry) {
    reg.register(Arc::new(SwitchFactory));
    reg.register(Arc::new(BuzzerFactory));
    reg.register(Arc::new(SliderFactory));
    reg.register(Arc::new(DigitalOscilloscopeFactory));
    reg.register(Arc::new(PlaRomFactory));
    reg.register(Arc::new(TwoWaySwitchFactory));
    reg.register(Arc::new(TwoPinLedFactory));
    reg.register(Arc::new(Ne555Factory));
    reg.register(Arc::new(ProgrammableGeneratorFactory));
}
