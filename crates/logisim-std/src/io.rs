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
struct ClkTrack {
    last: Value,
}

impl ClkTrack {
    fn triggered(&mut self, cur: Value, trig: &str) -> bool {
        let old = self.last;
        self.last = cur;
        if trig == "falling" {
            old == Value::TRUE && cur == Value::FALSE
        } else {
            old == Value::FALSE && cur == Value::TRUE
        }
    }
}

// ============================================================================
// 1. Button & DipSwitch
// ============================================================================

#[derive(Clone, Debug, Default)]
struct BoolState {
    pressed: bool,
}
impl_component_state!(BoolState);

#[derive(Debug, Default)]
pub struct ButtonFactory;

impl ComponentFactory for ButtonFactory {
    fn library_id(&self) -> &'static str {
        "I/O"
    }

    fn name(&self) -> &'static str {
        "Button"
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
                "color",
                "Color",
                AttributeKind::Color,
                AttributeValue::Color(Color::WHITE),
            ),
            AttributeDef::new(
                "press",
                "Press Behavior",
                AttributeKind::Option(vec!["true".to_string(), "false".to_string()]),
                AttributeValue::Option("true".to_string()),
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
                AttributeValue::Direction(Direction::North),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL_FONT,
                "Label Font",
                AttributeKind::Font,
                AttributeValue::Font(FontSpec::default()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL_COLOR,
                "Label Color",
                AttributeKind::Color,
                AttributeValue::Color(Color::BLACK),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(-20, -10, 20, 20).rotate(Direction::East, facing, 0, 0)
    }

    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![Port::output(0, 0, 1)]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let pressed = state.data::<BoolState>().is_some_and(|s| s.pressed);
        let active_high = state.attrs.get_str("press", "true") == "true";
        let out = if pressed == active_high {
            Value::TRUE
        } else {
            Value::FALSE
        };
        state.set_port(0, out, 1);
    }

    fn poke(&self, state: &mut InstanceState<'_>, _local: Location, pressed: bool) -> bool {
        state.set_data(BoolState { pressed });
        true
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let bds = self.offset_bounds(ctx.attrs);
        let pressed = ctx
            .state
            .and_then(|s| s.as_any().downcast_ref::<BoolState>())
            .is_some_and(|b| b.pressed);
        let c = ctx.attrs.get_color("color", Color::WHITE);
        let fill = if pressed { ctx.true_color } else { c };
        cmds.push(ShapeCmd::Rect {
            x: ctx.location.x as f32 + bds.x as f32,
            y: ctx.location.y as f32 + bds.y as f32,
            w: bds.width as f32,
            h: bds.height as f32,
            fill: Some(fill),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 2.0,
        });
    }
}

#[derive(Clone, Debug)]
struct DipState {
    mask: u32,
}
impl_component_state!(DipState);

#[derive(Debug, Default)]
pub struct DipSwitchFactory;

impl ComponentFactory for DipSwitchFactory {
    fn library_id(&self) -> &'static str {
        "I/O"
    }

    fn name(&self) -> &'static str {
        "DipSwitch"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                StandardAttrs::FACING,
                "Facing",
                AttributeKind::Direction,
                AttributeValue::Direction(Direction::North),
            ),
            AttributeDef::new(
                "number",
                "Number of Switches",
                AttributeKind::IntRange { min: 1, max: 32 },
                AttributeValue::Int(8),
            ),
            AttributeDef::new(
                "resetbehavior",
                "Reset Behavior",
                AttributeKind::Option(vec![
                    "last".to_string(),
                    "open".to_string(),
                    "closed".to_string(),
                ]),
                AttributeValue::Option("last".to_string()),
            ),
            AttributeDef::new(
                "positions",
                "Initial Positions",
                AttributeKind::HexU32,
                AttributeValue::HexU32(0),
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
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::North);
        let n = attrs.get_int("number", 8).clamp(1, 32);
        Bounds::new(0, 0, n * 10 + 10, 40).rotate(Direction::North, facing, 0, 0)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::North);
        let n = attrs.get_int("number", 8).clamp(1, 32);
        let mut ps = Vec::with_capacity(n as usize);
        for i in 0..n {
            let loc = Location::new((i + 1) * 10, 0).rotate(Direction::North, facing, 0, 0);
            ps.push(Port::output(loc.x, loc.y, 1));
        }
        ps
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let n = state.attrs.get_int("number", 8).clamp(1, 32) as usize;
        let init_mask = state.attrs.get_u64("positions", 0) as u32;
        let mask = state.get_or_init_data(|| DipState { mask: init_mask }).mask;
        for i in 0..n {
            let bit = if ((mask >> i) & 1) != 0 { Value::TRUE } else { Value::FALSE };
            state.set_port(i, bit, 1);
        }
    }

    fn poke(&self, state: &mut InstanceState<'_>, local: Location, pressed: bool) -> bool {
        if !pressed {
            return false;
        }
        let n = state.attrs.get_int("number", 8).clamp(1, 32);
        let idx = ((local.x - 5) / 10).clamp(0, n - 1) as u32;
        let init_mask = state.attrs.get_u64("positions", 0) as u32;
        let new_mask = {
            let st = state.get_or_init_data(|| DipState { mask: init_mask });
            st.mask ^= 1 << idx;
            st.mask
        };
        state.attrs.set("positions", AttributeValue::HexU32(new_mask));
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
            fill: Some(Color::rgb(210, 50, 50)),
            stroke: Some((ctx.stroke_color, 1.5)),
            radius: 2.0,
        });
        let n = ctx.attrs.get_int("number", 8).clamp(1, 32) as usize;
        let mask = ctx
            .state
            .and_then(|s| s.as_any().downcast_ref::<DipState>())
            .map(|d| d.mask)
            .unwrap_or_else(|| ctx.attrs.get_u64("positions", 0) as u32);
        for i in 0..n {
            let sx = x + (i as f32 + 0.5) * 10.0;
            let on = ((mask >> i) & 1) != 0;
            cmds.push(ShapeCmd::Rect {
                x: sx,
                y: y + 8.0,
                w: 8.0,
                h: 24.0,
                fill: Some(Color::BLACK),
                stroke: None,
                radius: 0.0,
            });
            cmds.push(ShapeCmd::Rect {
                x: sx + 1.0,
                y: if on { y + 10.0 } else { y + 20.0 },
                w: 6.0,
                h: 10.0,
                fill: Some(Color::WHITE),
                stroke: None,
                radius: 0.0,
            });
        }
    }
}

// ============================================================================
// 2. LED / RGBLED / LedBar
// ============================================================================

#[derive(Debug, Default)]
pub struct LedFactory;

impl ComponentFactory for LedFactory {
    fn library_id(&self) -> &'static str {
        "I/O"
    }

    fn name(&self) -> &'static str {
        "LED"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                StandardAttrs::FACING,
                "Facing",
                AttributeKind::Direction,
                AttributeValue::Direction(Direction::West),
            ),
            AttributeDef::new(
                "color",
                "On Color",
                AttributeKind::Color,
                AttributeValue::Color(Color::rgb(240, 0, 0)),
            ),
            AttributeDef::new(
                "offcolor",
                "Off Color",
                AttributeKind::Color,
                AttributeValue::Color(Color::DARK_GRAY),
            ),
            AttributeDef::new(
                "active",
                "Active On High?",
                AttributeKind::Bool,
                AttributeValue::Bool(true),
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
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::West);
        Bounds::new(0, -10, 20, 20).rotate(Direction::West, facing, 0, 0)
    }

    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![Port::input(0, 0, 1)]
    }

    fn propagate(&self, _state: &mut InstanceState<'_>) {}

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let bds = self.offset_bounds(ctx.attrs);
        let active_high = ctx.attrs.get_bool("active", true);
        let v = ctx.port_values.first().copied().unwrap_or(Value::UNKNOWN);
        let is_on = if active_high { v == Value::TRUE } else { v == Value::FALSE };
        let fill = if is_on {
            ctx.attrs.get_color("color", Color::rgb(240, 0, 0))
        } else {
            ctx.attrs.get_color("offcolor", Color::DARK_GRAY)
        };
        cmds.push(ShapeCmd::Oval {
            cx: ctx.location.x as f32 + bds.x as f32 + bds.width as f32 * 0.5,
            cy: ctx.location.y as f32 + bds.y as f32 + bds.height as f32 * 0.5,
            rx: 8.0,
            ry: 8.0,
            fill: Some(fill),
            stroke: Some((ctx.stroke_color, 1.5)),
        });
    }
}

#[derive(Debug, Default)]
pub struct RgbLedFactory;

impl ComponentFactory for RgbLedFactory {
    fn library_id(&self) -> &'static str {
        "I/O"
    }

    fn name(&self) -> &'static str {
        "RGBLED"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                StandardAttrs::FACING,
                "Facing",
                AttributeKind::Direction,
                AttributeValue::Direction(Direction::West),
            ),
            AttributeDef::new(
                "active",
                "Active On High?",
                AttributeKind::Bool,
                AttributeValue::Bool(true),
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
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::West);
        Bounds::new(0, -10, 20, 20).rotate(Direction::West, facing, 0, 0)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::West);
        let p_g = Location::new(10, -10).rotate(Direction::West, facing, 0, 0);
        let p_b = Location::new(10, 10).rotate(Direction::West, facing, 0, 0);
        vec![
            Port::input(0, 0, 1),
            Port::input(p_g.x, p_g.y, 1),
            Port::input(p_b.x, p_b.y, 1),
        ]
    }

    fn propagate(&self, _state: &mut InstanceState<'_>) {}

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let bds = self.offset_bounds(ctx.attrs);
        let hi = ctx.attrs.get_bool("active", true);
        let on = |i: usize| {
            let v = ctx.port_values.get(i).copied().unwrap_or(Value::FALSE);
            if hi { v == Value::TRUE } else { v == Value::FALSE }
        };
        let fill = Color::rgb(
            if on(0) { 255 } else { 40 },
            if on(1) { 255 } else { 40 },
            if on(2) { 255 } else { 40 },
        );
        cmds.push(ShapeCmd::Oval {
            cx: ctx.location.x as f32 + bds.x as f32 + bds.width as f32 * 0.5,
            cy: ctx.location.y as f32 + bds.y as f32 + bds.height as f32 * 0.5,
            rx: 8.5,
            ry: 8.5,
            fill: Some(fill),
            stroke: Some((ctx.stroke_color, 1.5)),
        });
    }
}

#[derive(Debug, Default)]
pub struct LedBarFactory;

impl ComponentFactory for LedBarFactory {
    fn library_id(&self) -> &'static str {
        "I/O"
    }

    fn name(&self) -> &'static str {
        "LedBar"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "matrixcols",
                "LED Count",
                AttributeKind::IntRange { min: 1, max: 32 },
                AttributeValue::Int(8),
            ),
            AttributeDef::new(
                "inputtype",
                "Input Type",
                AttributeKind::Option(vec!["row".to_string(), "column".to_string()]),
                AttributeValue::Option("column".to_string()),
            ),
            AttributeDef::new(
                "color",
                "On Color",
                AttributeKind::Color,
                AttributeValue::Color(Color::rgb(240, 0, 0)),
            ),
            AttributeDef::new(
                "offcolor",
                "Off Color",
                AttributeKind::Color,
                AttributeValue::Color(Color::DARK_GRAY),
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
        let cols = attrs.get_int("matrixcols", 8).clamp(1, 32);
        Bounds::new(0, -30, cols * 10 + 10, 30)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let cols = attrs.get_int("matrixcols", 8).clamp(1, 32);
        if attrs.get_str("inputtype", "column") == "row" {
            vec![Port::input(0, 0, cols as u8)]
        } else {
            (0..cols).map(|c| Port::input(c * 10 + 10, 0, 1)).collect()
        }
    }

    fn propagate(&self, _state: &mut InstanceState<'_>) {}

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let bds = self.offset_bounds(ctx.attrs);
        cmds.push(ShapeCmd::Rect {
            x: ctx.location.x as f32 + bds.x as f32,
            y: ctx.location.y as f32 + bds.y as f32,
            w: bds.width as f32,
            h: bds.height as f32,
            fill: Some(Color::BLACK),
            stroke: Some((ctx.stroke_color, 1.5)),
            radius: 0.0,
        });
    }
}

// ============================================================================
// 3. 7-Segment, Hex Digit, DotMatrix
// ============================================================================

#[derive(Debug, Default)]
pub struct SevenSegmentFactory;

impl ComponentFactory for SevenSegmentFactory {
    fn library_id(&self) -> &'static str {
        "I/O"
    }

    fn name(&self) -> &'static str {
        "7-Segment Display"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "color",
                "On Color",
                AttributeKind::Color,
                AttributeValue::Color(Color::rgb(240, 0, 0)),
            ),
            AttributeDef::new(
                "offcolor",
                "Off Color",
                AttributeKind::Color,
                AttributeValue::Color(Color::rgb(240, 240, 240)),
            ),
            AttributeDef::new(
                "bg",
                "Background",
                AttributeKind::Color,
                AttributeValue::Color(Color::TRANSPARENT),
            ),
            AttributeDef::new(
                "active",
                "Active On High?",
                AttributeKind::Bool,
                AttributeValue::Bool(true),
            ),
            AttributeDef::new(
                "decimalPoint",
                "Decimal Point?",
                AttributeKind::Bool,
                AttributeValue::Bool(true),
            ),
            AttributeDef::new(
                "inputmode",
                "Input Mode",
                AttributeKind::Option(vec!["separate".to_string(), "bus".to_string()]),
                AttributeValue::Option("separate".to_string()),
            ),
            AttributeDef::new(
                "busside",
                "Bus Pin Side",
                AttributeKind::Direction,
                AttributeValue::Direction(Direction::West),
            ),
        ])
    }

    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(-5, 0, 40, 60)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        if attrs.get_str("inputmode", "separate") == "bus" {
            let dp = attrs.get_bool("decimalPoint", true);
            let side = attrs.get_direction("busside", Direction::West);
            let (x, y) = match side {
                Direction::North => (10, 0),
                Direction::South => (10, 60),
                Direction::East => (35, 30),
                Direction::West => (-5, 30),
            };
            vec![Port::input(x, y, if dp { 8 } else { 7 })]
        } else {
            let mut ps = vec![
                Port::input(20, 0, 1),  // A
                Port::input(30, 0, 1),  // B
                Port::input(20, 60, 1), // C
                Port::input(10, 60, 1), // D
                Port::input(0, 60, 1),  // E
                Port::input(10, 0, 1),  // F
                Port::input(0, 0, 1),   // G
            ];
            if attrs.get_bool("decimalPoint", true) {
                ps.push(Port::input(30, 60, 1)); // DP
            }
            ps
        }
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
            fill: Some(Color::rgb(245, 245, 245)),
            stroke: Some((ctx.stroke_color, 1.5)),
            radius: 0.0,
        });
        let on = ctx.attrs.get_color("color", Color::rgb(240, 0, 0));
        let off = ctx.attrs.get_color("offcolor", Color::rgb(220, 220, 220));
        let hi = ctx.attrs.get_bool("active", true);
        let bus = ctx.attrs.get_str("inputmode", "separate") == "bus";
        let segs: [(f32, f32, f32, f32); 7] = [
            (8.0, 8.0, 19.0, 4.0),   // A
            (28.0, 10.0, 4.0, 19.0), // B
            (28.0, 30.0, 4.0, 19.0), // C
            (8.0, 47.0, 19.0, 4.0),  // D
            (3.0, 30.0, 4.0, 19.0),  // E
            (3.0, 10.0, 4.0, 19.0),  // F
            (8.0, 28.0, 19.0, 4.0),  // G
        ];
        for (i, &(sx, sy, sw, sh)) in segs.iter().enumerate() {
            let bit = if bus {
                ctx.port_values.first().map(|v| v.get(i)).unwrap_or(Value::FALSE)
            } else {
                ctx.port_values.get(i).copied().unwrap_or(Value::FALSE)
            };
            let lit = if hi { bit == Value::TRUE } else { bit == Value::FALSE };
            cmds.push(ShapeCmd::Rect {
                x: x + sx,
                y: y + sy,
                w: sw,
                h: sh,
                fill: Some(if lit { on } else { off }),
                stroke: None,
                radius: 1.0,
            });
        }
    }
}

#[derive(Debug, Default)]
pub struct HexDigitFactory;

impl ComponentFactory for HexDigitFactory {
    fn library_id(&self) -> &'static str {
        "I/O"
    }

    fn name(&self) -> &'static str {
        "Hex Digit Display"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "color",
                "On Color",
                AttributeKind::Color,
                AttributeValue::Color(Color::rgb(240, 0, 0)),
            ),
            AttributeDef::new(
                "offcolor",
                "Off Color",
                AttributeKind::Color,
                AttributeValue::Color(Color::rgb(240, 240, 240)),
            ),
            AttributeDef::new(
                "decimalPoint",
                "Decimal Point?",
                AttributeKind::Bool,
                AttributeValue::Bool(true),
            ),
        ])
    }

    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(-15, -60, 40, 60)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let mut ps = vec![Port::input(0, 0, 4)];
        if attrs.get_bool("decimalPoint", true) {
            ps.push(Port::input(20, 0, 1));
        }
        ps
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
            fill: Some(Color::rgb(245, 245, 245)),
            stroke: Some((ctx.stroke_color, 1.5)),
            radius: 0.0,
        });
        let text = ctx
            .port_values
            .first()
            .and_then(|v| v.to_u64())
            .map(|n| format!("{n:X}"))
            .unwrap_or_else(|| "?".to_string());
        cmds.push(ShapeCmd::Text {
            x: x + bds.width as f32 * 0.5,
            y: y + bds.height as f32 * 0.5,
            text,
            font: FontSpec::default(),
            color: ctx.attrs.get_color("color", Color::rgb(240, 0, 0)),
            h_align: 0,
            v_align: 0,
        });
    }
}

#[derive(Debug, Default)]
pub struct DotMatrixFactory;

impl ComponentFactory for DotMatrixFactory {
    fn library_id(&self) -> &'static str {
        "I/O"
    }

    fn name(&self) -> &'static str {
        "DotMatrix"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "matrixcols",
                "Matrix Columns",
                AttributeKind::BitWidth { min: 1, max: 32 },
                AttributeValue::BitWidth(BitWidth::create(5)),
            ),
            AttributeDef::new(
                "matrixrows",
                "Matrix Rows",
                AttributeKind::BitWidth { min: 1, max: 32 },
                AttributeValue::BitWidth(BitWidth::create(7)),
            ),
            AttributeDef::new(
                "inputtype",
                "Input Format",
                AttributeKind::Option(vec![
                    "column".to_string(),
                    "row".to_string(),
                    "selectrows".to_string(),
                ]),
                AttributeValue::Option("column".to_string()),
            ),
            AttributeDef::new(
                "color",
                "On Color",
                AttributeKind::Color,
                AttributeValue::Color(Color::GREEN),
            ),
            AttributeDef::new(
                "offcolor",
                "Off Color",
                AttributeKind::Color,
                AttributeValue::Color(Color::DARK_GRAY),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let c = attrs.get_width("matrixcols", BitWidth::create(5)).width() as i32;
        let r = attrs.get_width("matrixrows", BitWidth::create(7)).width() as i32;
        Bounds::new(0, -r * 10, c * 10, r * 10)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let c = attrs.get_width("matrixcols", BitWidth::create(5)).width();
        let r = attrs.get_width("matrixrows", BitWidth::create(7)).width();
        match attrs.get_str("inputtype", "column") {
            "row" => (0..r as i32).map(|i| Port::input(0, -10 * (r as i32 - i), c)).collect(),
            "selectrows" => vec![Port::input(0, 0, c), Port::input(10, 0, r)],
            _ => (0..c as i32).map(|i| Port::input(i * 10, 0, r)).collect(),
        }
    }

    fn propagate(&self, _state: &mut InstanceState<'_>) {}

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let bds = self.offset_bounds(ctx.attrs);
        cmds.push(ShapeCmd::Rect {
            x: ctx.location.x as f32 + bds.x as f32,
            y: ctx.location.y as f32 + bds.y as f32,
            w: bds.width as f32,
            h: bds.height as f32,
            fill: Some(Color::BLACK),
            stroke: Some((ctx.stroke_color, 1.5)),
            radius: 0.0,
        });
    }
}

// ============================================================================
// 4. TTY & Keyboard
// ============================================================================

#[derive(Clone, Debug)]
pub struct TtyState {
    clk: ClkTrack,
    pub rows: Vec<String>,
    pub cur_row: String,
    cols: usize,
    max_rows: usize,
}
impl_component_state!(TtyState);

impl TtyState {
    fn new(cols: usize, max_rows: usize) -> Self {
        Self {
            clk: ClkTrack::default(),
            rows: Vec::new(),
            cur_row: String::new(),
            cols: cols.max(1),
            max_rows: max_rows.max(1),
        }
    }

    fn push_char(&mut self, ch: char) {
        match ch {
            '\n' | '\r' => {
                let row = std::mem::take(&mut self.cur_row);
                self.rows.push(row);
                while self.rows.len() > self.max_rows {
                    self.rows.remove(0);
                }
            }
            '\x08' => {
                self.cur_row.pop();
            }
            '\x0c' => {
                self.rows.clear();
                self.cur_row.clear();
            }
            c if !c.is_control() => {
                if self.cur_row.chars().count() >= self.cols {
                    let row = std::mem::take(&mut self.cur_row);
                    self.rows.push(row);
                    while self.rows.len() > self.max_rows {
                        self.rows.remove(0);
                    }
                }
                self.cur_row.push(c);
            }
            _ => {}
        }
    }
}

#[derive(Debug, Default)]
pub struct TtyFactory;

impl ComponentFactory for TtyFactory {
    fn library_id(&self) -> &'static str {
        "I/O"
    }

    fn name(&self) -> &'static str {
        "TTY"
    }

    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::Tty
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "cols",
                "Columns",
                AttributeKind::IntRange { min: 1, max: 128 },
                AttributeValue::Int(32),
            ),
            AttributeDef::new(
                "rows",
                "Rows",
                AttributeKind::IntRange { min: 1, max: 64 },
                AttributeValue::Int(8),
            ),
            AttributeDef::new(
                StandardAttrs::TRIGGER,
                "Trigger",
                AttributeKind::Option(vec!["rising".to_string(), "falling".to_string()]),
                AttributeValue::Option("rising".to_string()),
            ),
            AttributeDef::new(
                "color",
                "Foreground",
                AttributeKind::Color,
                AttributeValue::Color(Color::BLACK),
            ),
            AttributeDef::new(
                "bg",
                "Background",
                AttributeKind::Color,
                AttributeValue::Color(Color::WHITE),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let cols = attrs.get_int("cols", 32).clamp(1, 128);
        let rows = attrs.get_int("rows", 8).clamp(1, 64);
        let w = ((cols * 7 + 12 + 9) / 10) * 10;
        let h = ((rows * 15 + 12 + 9) / 10) * 10;
        Bounds::new(0, 10 - h, w.max(30), h.max(30))
    }

    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![
            Port::input(20, 10, 1), // CLR = 0
            Port::input(0, 0, 1),   // CK  = 1
            Port::input(10, 10, 1), // WE  = 2
            Port::input(0, -10, 7), // IN  = 3
        ]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let cols = state.attrs.get_int("cols", 32).clamp(1, 128) as usize;
        let rows = state.attrs.get_int("rows", 8).clamp(1, 64) as usize;
        let trig = state.attrs.get_str(StandardAttrs::TRIGGER, "rising").to_string();
        let clr = state.get_port_value(0);
        let clk = state.get_port_value(1);
        let we = state.get_port_value(2);
        let data = state.get_port_value(3);

        let mut emitted: Option<char> = None;
        {
            let st = state.get_or_init_data(|| TtyState::new(cols, rows));
            st.cols = cols;
            st.max_rows = rows;
            let edge = st.clk.triggered(clk, &trig);
            if clr == Value::TRUE {
                st.rows.clear();
                st.cur_row.clear();
            } else if edge && we != Value::FALSE {
                if let Some(code) = data.to_u64() {
                    let ch = char::from_u32((code as u32) & 0x7f).unwrap_or(' ');
                    st.push_char(ch);
                    emitted = Some(ch);
                }
            }
        }
        if let Some(ch) = emitted {
            state.emit_tty_char(ch);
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
            fill: Some(ctx.attrs.get_color("bg", Color::WHITE)),
            stroke: Some((ctx.stroke_color, 1.5)),
            radius: 0.0,
        });
        if let Some(tty) = ctx.state.and_then(|s| s.as_any().downcast_ref::<TtyState>()) {
            let fg = ctx.attrs.get_color("color", Color::BLACK);
            let mut ry = y + 12.0;
            for line in tty.rows.iter().chain(std::iter::once(&tty.cur_row)) {
                cmds.push(ShapeCmd::Text {
                    x: x + 6.0,
                    y: ry,
                    text: line.clone(),
                    font: FontSpec::default(),
                    color: fg,
                    h_align: -1,
                    v_align: -1,
                });
                ry += 14.0;
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct KeyboardState {
    clk: ClkTrack,
    pub buffer: VecDeque<char>,
    pub head_char: Option<char>,
}
impl_component_state!(KeyboardState);

#[derive(Debug, Default)]
pub struct KeyboardFactory;

impl ComponentFactory for KeyboardFactory {
    fn library_id(&self) -> &'static str {
        "I/O"
    }

    fn name(&self) -> &'static str {
        "Keyboard"
    }

    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::Keyboard
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "buflen",
                "Buffer Length",
                AttributeKind::IntRange { min: 1, max: 256 },
                AttributeValue::Int(32),
            ),
            AttributeDef::new(
                StandardAttrs::TRIGGER,
                "Trigger",
                AttributeKind::Option(vec!["rising".to_string(), "falling".to_string()]),
                AttributeValue::Option("rising".to_string()),
            ),
        ])
    }

    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(0, -15, 145, 25)
    }

    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![
            Port::input(20, 10, 1),   // CLR = 0
            Port::input(0, 0, 1),     // CK  = 1
            Port::input(10, 10, 1),   // RE  = 2
            Port::output(130, 10, 1), // AVL = 3
            Port::output(140, 10, 7), // OUT = 4
        ]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let trig = state.attrs.get_str(StandardAttrs::TRIGGER, "rising").to_string();
        let clr = state.get_port_value(0);
        let clk = state.get_port_value(1);
        let re = state.get_port_value(2);

        let st = state.get_or_init_data(KeyboardState::default);
        let edge = st.clk.triggered(clk, &trig);
        if clr == Value::TRUE {
            st.buffer.clear();
            st.head_char = None;
        } else if edge && re == Value::TRUE {
            st.head_char = st.buffer.pop_front();
        }
        let avail = if st.buffer.is_empty() { Value::FALSE } else { Value::TRUE };
        let ch_val = st
            .head_char
            .map(|c| Value::create_known_u8(7, (c as u64) & 0x7f))
            .unwrap_or_else(|| Value::create_known_u8(7, 0));
        state.set_port(3, avail, 9);
        state.set_port(4, ch_val, 11);
    }

    fn key_typed(&self, state: &mut InstanceState<'_>, ch: char) -> bool {
        let cap = state.attrs.get_int("buflen", 32).clamp(1, 256) as usize;
        let st = state.get_or_init_data(KeyboardState::default);
        if st.buffer.len() < cap {
            st.buffer.push_back(ch);
            true
        } else {
            false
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
            stroke: Some((ctx.stroke_color, 1.5)),
            radius: 0.0,
        });
        let text: String = ctx
            .state
            .and_then(|s| s.as_any().downcast_ref::<KeyboardState>())
            .map(|k| k.buffer.iter().take(16).collect())
            .unwrap_or_default();
        cmds.push(ShapeCmd::Text {
            x: x + 6.0,
            y: y + 12.0,
            text: format!("KBD: {text}"),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: -1,
            v_align: 0,
        });
    }
}

// ============================================================================
// 5. RGB Video
// ============================================================================

#[derive(Clone, Debug)]
pub struct VideoState {
    clk: ClkTrack,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>, // 0xRRGGBB
}
impl_component_state!(VideoState);

#[derive(Debug, Default)]
pub struct VideoFactory;

impl VideoFactory {
    fn color_bpp(model: &str) -> u8 {
        match model {
            "888 RGB (24 bit)" => 24,
            "555 RGB (15 bit)" => 15,
            "565 RGB (16 bit)" => 16,
            "444 RGB (12 bit)" => 12,
            "8-Color RGB (3 bit)" => 3,
            "Atari 2600 (7 bit)" => 7,
            "XTerm16 (4 bit)" | "Grayscale (4 bit)" => 4,
            _ => 8,
        }
    }

    fn decode_rgb(model: &str, v: u64) -> u32 {
        match model {
            "888 RGB (24 bit)" => (v as u32) & 0x00FF_FFFF,
            "555 RGB (15 bit)" => {
                let r = (((v >> 10) & 0x1F) * 255 / 31) as u32;
                let g = (((v >> 5) & 0x1F) * 255 / 31) as u32;
                let b = ((v & 0x1F) * 255 / 31) as u32;
                (r << 16) | (g << 8) | b
            }
            "565 RGB (16 bit)" => {
                let r = (((v >> 11) & 0x1F) * 255 / 31) as u32;
                let g = (((v >> 5) & 0x3F) * 255 / 63) as u32;
                let b = ((v & 0x1F) * 255 / 31) as u32;
                (r << 16) | (g << 8) | b
            }
            "444 RGB (12 bit)" => {
                let r = (((v >> 8) & 0xF) * 17) as u32;
                let g = (((v >> 4) & 0xF) * 17) as u32;
                let b = ((v & 0xF) * 17) as u32;
                (r << 16) | (g << 8) | b
            }
            "8-Color RGB (3 bit)" => {
                let r = if (v & 4) != 0 { 255 } else { 0 };
                let g = if (v & 2) != 0 { 255 } else { 0 };
                let b = if (v & 1) != 0 { 255 } else { 0 };
                (r << 16) | (g << 8) | b
            }
            "Grayscale (4 bit)" => {
                let g = ((v & 0xF) * 17) as u32;
                (g << 16) | (g << 8) | g
            }
            _ => {
                // 3-3-2 / XTerm fallback
                let r = (((v >> 5) & 7) * 36) as u32;
                let g = (((v >> 2) & 7) * 36) as u32;
                let b = ((v & 3) * 85) as u32;
                (r << 16) | (g << 8) | b
            }
        }
    }
}

impl ComponentFactory for VideoFactory {
    fn library_id(&self) -> &'static str {
        "I/O"
    }

    fn name(&self) -> &'static str {
        "RGB Video"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "cursor",
                "Cursor Style",
                AttributeKind::Option(vec![
                    "No Cursor".to_string(),
                    "Crosshair".to_string(),
                    "Box".to_string(),
                ]),
                AttributeValue::Option("Crosshair".to_string()),
            ),
            AttributeDef::new(
                "reset",
                "Reset Behavior",
                AttributeKind::Option(vec![
                    "Asynchronous".to_string(),
                    "Synchronous".to_string(),
                ]),
                AttributeValue::Option("Asynchronous".to_string()),
            ),
            AttributeDef::new(
                "color",
                "Color Model",
                AttributeKind::Option(vec![
                    "888 RGB (24 bit)".to_string(),
                    "555 RGB (15 bit)".to_string(),
                    "565 RGB (16 bit)".to_string(),
                    "444 RGB (12 bit)".to_string(),
                    "8-Color RGB (3 bit)".to_string(),
                    "Atari 2600 (7 bit)".to_string(),
                    "XTerm16 (4 bit)".to_string(),
                    "XTerm256 (8 bit)".to_string(),
                    "Grayscale (4 bit)".to_string(),
                    "VGA256 (8 bit)".to_string(),
                ]),
                AttributeValue::Option("555 RGB (15 bit)".to_string()),
            ),
            AttributeDef::new(
                "width",
                "Width",
                AttributeKind::IntRange { min: 2, max: 4096 },
                AttributeValue::Int(128),
            ),
            AttributeDef::new(
                "height",
                "Height",
                AttributeKind::IntRange { min: 2, max: 4096 },
                AttributeValue::Int(128),
            ),
            AttributeDef::new(
                "scale",
                "Scale",
                AttributeKind::IntRange { min: 1, max: 8 },
                AttributeValue::Int(2),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let s = attrs.get_int("scale", 2).clamp(1, 8);
        let w = attrs.get_int("width", 128).clamp(2, 4096);
        let h = attrs.get_int("height", 128).clamp(2, 4096);
        let bw = (s * w + 14).max(100);
        let bh = (s * h + 14).max(20);
        Bounds::new(-30, -bh, bw, bh)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let w = attrs.get_int("width", 128).clamp(2, 4096) as u64;
        let h = attrs.get_int("height", 128).clamp(2, 4096) as u64;
        let xw = (64 - (w - 1).leading_zeros()).max(1) as u8;
        let yw = (64 - (h - 1).leading_zeros()).max(1) as u8;
        let dw = Self::color_bpp(attrs.get_str("color", "555 RGB (15 bit)"));
        vec![
            Port::input(-30, 0, 1),   // P_RST  = 0
            Port::input(-20, 0, 1),   // P_CLK  = 1
            Port::input(-10, 0, 1),   // P_WE   = 2
            Port::input(0, 0, xw),    // P_X    = 3
            Port::input(10, 0, yw),   // P_Y    = 4
            Port::input(20, 0, dw),   // P_DATA = 5
        ]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let w = state.attrs.get_int("width", 128).clamp(2, 4096) as usize;
        let h = state.attrs.get_int("height", 128).clamp(2, 4096) as usize;
        let model = state.attrs.get_str("color", "555 RGB (15 bit)").to_string();
        let sync_rst = state.attrs.get_str("reset", "Asynchronous") == "Synchronous";
        let rst = state.get_port_value(0);
        let clk = state.get_port_value(1);
        let we = state.get_port_value(2);
        let px = state.get_port_value(3);
        let py = state.get_port_value(4);
        let pdata = state.get_port_value(5);

        let st = state.get_or_init_data(|| VideoState {
            clk: ClkTrack::default(),
            width: w,
            height: h,
            pixels: vec![0; w * h],
        });
        if st.width != w || st.height != h {
            st.width = w;
            st.height = h;
            st.pixels.resize(w * h, 0);
        }
        let edge = st.clk.triggered(clk, "rising");
        if rst == Value::TRUE && (!sync_rst || edge) {
            st.pixels.fill(0);
        } else if edge && we != Value::FALSE {
            if let (Some(x), Some(y), Some(d)) = (px.to_u64(), py.to_u64(), pdata.to_u64()) {
                let (xi, yi) = (x as usize, y as usize);
                if xi < w && yi < h {
                    st.pixels[yi * w + xi] = Self::decode_rgb(&model, d);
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
            fill: Some(Color::BLACK),
            stroke: Some((ctx.stroke_color, 1.5)),
            radius: 0.0,
        });
        if let Some(vs) = ctx.state.and_then(|s| s.as_any().downcast_ref::<VideoState>()) {
            let mut rgba = Vec::with_capacity(vs.width * vs.height * 4);
            for &rgb in &vs.pixels {
                rgba.push(((rgb >> 16) & 0xff) as u8);
                rgba.push(((rgb >> 8) & 0xff) as u8);
                rgba.push((rgb & 0xff) as u8);
                rgba.push(255);
            }
            cmds.push(ShapeCmd::RgbaImage {
                x: x + 7.0,
                y: y + 7.0,
                w: (bds.width - 14).max(1) as f32,
                h: (bds.height - 14).max(1) as f32,
                img_w: vs.width as u32,
                img_h: vs.height as u32,
                pixels: rgba,
            });
        }
    }
}

// ============================================================================
// 6. Joystick, MatrixKeypad, PortIO, ReptarLB, Telnet, RealTimeClock
// ============================================================================

#[derive(Clone, Debug, Default)]
struct JoyState {
    x: u64,
    y: u64,
}
impl_component_state!(JoyState);

#[derive(Debug, Default)]
pub struct JoystickFactory;

impl ComponentFactory for JoystickFactory {
    fn library_id(&self) -> &'static str {
        "I/O"
    }

    fn name(&self) -> &'static str {
        "Joystick"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![AttributeDef::new(
            "bits",
            "Bit Width",
            AttributeKind::BitWidth { min: 2, max: 5 },
            AttributeValue::BitWidth(BitWidth::create(4)),
        )])
    }

    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(-30, -10, 30, 30)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let bw = attrs.get_width("bits", BitWidth::create(4));
        vec![Port::output(0, 0, bw), Port::output(0, 10, bw)]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let bw = state.attrs.get_width("bits", BitWidth::create(4));
        let st = state.data::<JoyState>().cloned().unwrap_or_default();
        state.set_port(0, Value::create_known(bw, st.x), 1);
        state.set_port(1, Value::create_known(bw, st.y), 1);
    }

    fn poke(&self, state: &mut InstanceState<'_>, local: Location, pressed: bool) -> bool {
        if !pressed {
            return false;
        }
        let max = (1u64 << state.attrs.get_width("bits", BitWidth::create(4)).width()) - 1;
        let nx = (((local.x + 30) as f32 / 30.0).clamp(0.0, 1.0) * max as f32).round() as u64;
        let ny = (((local.y + 10) as f32 / 30.0).clamp(0.0, 1.0) * max as f32).round() as u64;
        state.set_data(JoyState { x: nx, y: ny });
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
            radius: 4.0,
        });
    }
}

#[derive(Clone, Debug, Default)]
struct KeypadState {
    pressed_key: Option<(usize, usize)>,
}
impl_component_state!(KeypadState);

#[derive(Debug, Default)]
pub struct MatrixKeypadFactory;

impl ComponentFactory for MatrixKeypadFactory {
    fn library_id(&self) -> &'static str {
        "I/O"
    }

    fn name(&self) -> &'static str {
        "MatrixKeypad"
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
                "mode",
                "Mode",
                AttributeKind::Option(vec!["raw".to_string(), "pmod_kypd".to_string()]),
                AttributeValue::Option("raw".to_string()),
            ),
            AttributeDef::new(
                "size",
                "Size",
                AttributeKind::Option(vec!["normal".to_string(), "large".to_string()]),
                AttributeValue::Option("normal".to_string()),
            ),
            AttributeDef::new("keyALabel", "Key A", AttributeKind::String, AttributeValue::String("A".into())),
            AttributeDef::new("keyBLabel", "Key B", AttributeKind::String, AttributeValue::String("B".into())),
            AttributeDef::new("keyCLabel", "Key C", AttributeKind::String, AttributeValue::String("C".into())),
            AttributeDef::new("keyDLabel", "Key D", AttributeKind::String, AttributeValue::String("D".into())),
            AttributeDef::new("keyStarLabel", "Key *", AttributeKind::String, AttributeValue::String("*".into())),
            AttributeDef::new("keyHashLabel", "Key #", AttributeKind::String, AttributeValue::String("#".into())),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let large = attrs.get_str("size", "normal") == "large";
        let sz = if large { 100 } else { 60 };
        Bounds::new(-sz / 2, -sz / 2, sz, sz)
    }

    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        let mut ps = Vec::with_capacity(8);
        for row in 0..4i32 {
            ps.push(Port::input(-20 + row * 10, 30, 1));
        }
        for col in 0..4i32 {
            ps.push(Port::output(30, -20 + col * 10, 1));
        }
        ps
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let active_key = state.data::<KeypadState>().and_then(|k| k.pressed_key);
        let rows: Vec<Value> = (0..4).map(|r| state.get_port_value(r)).collect();
        for c in 0..4 {
            let v = match active_key {
                Some((kr, kc)) if kc == c => rows[kr],
                _ => Value::FALSE,
            };
            state.set_port(4 + c, v, 1);
        }
    }

    fn poke(&self, state: &mut InstanceState<'_>, local: Location, pressed: bool) -> bool {
        if !pressed {
            state.set_data(KeypadState { pressed_key: None });
            return true;
        }
        let bds = self.offset_bounds(state.attrs);
        let cw = (bds.width / 4).max(1);
        let ch = (bds.height / 4).max(1);
        let c = ((local.x - bds.x) / cw).clamp(0, 3) as usize;
        let r = ((local.y - bds.y) / ch).clamp(0, 3) as usize;
        state.set_data(KeypadState {
            pressed_key: Some((r, c)),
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
            radius: 0.0,
        });
    }
}

#[derive(Debug, Default)]
pub struct PortIoFactory;

impl ComponentFactory for PortIoFactory {
    fn library_id(&self) -> &'static str {
        "I/O"
    }

    fn name(&self) -> &'static str {
        "PortIO"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                StandardAttrs::FACING,
                "Facing",
                AttributeKind::Direction,
                AttributeValue::Direction(Direction::North),
            ),
            AttributeDef::new(
                "number",
                "Port Size",
                AttributeKind::IntRange { min: 1, max: 32 },
                AttributeValue::Int(8),
            ),
            AttributeDef::new(
                "direction",
                "Direction",
                AttributeKind::Option(vec![
                    "onlyinput".to_string(),
                    "onlyOutput".to_string(),
                    "IOSingleEnable".to_string(),
                    "IOMultiEnable".to_string(),
                ]),
                AttributeValue::Option("IOSingleEnable".to_string()),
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
        let n = attrs.get_int("number", 8).clamp(1, 32);
        Bounds::new(0, 0, (n * 10 + 20).max(50), 50)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let n = attrs.get_int("number", 8).clamp(1, 32) as u8;
        match attrs.get_str("direction", "IOSingleEnable") {
            "onlyinput" => vec![Port::output(0, 0, n)],
            "onlyOutput" => vec![Port::input(0, 0, n)],
            _ => vec![
                Port::input(-10, 0, 1),
                Port::input(0, 0, n),
                Port::output(10, 0, n),
            ],
        }
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        if state.ports.len() == 3 {
            let en = state.get_port_value(0);
            let data = state.get_port_value(1);
            let w = state.attrs.get_int("number", 8).clamp(1, 32) as u8;
            let out = if en == Value::FALSE { Value::create_unknown_u8(w) } else { data };
            state.set_port(2, out, 1);
        }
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

#[derive(Debug, Default)]
pub struct ReptarLocalBusFactory;

impl ComponentFactory for ReptarLocalBusFactory {
    fn library_id(&self) -> &'static str {
        "I/O"
    }

    fn name(&self) -> &'static str {
        "ReptarLB"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![AttributeDef::new(
            StandardAttrs::LABEL,
            "Label",
            AttributeKind::String,
            AttributeValue::String(String::new()),
        )])
    }

    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(0, 0, 120, 110)
    }

    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![
            Port::output(0, 0, 1),
            Port::output(0, 10, 1),
            Port::output(0, 20, 1),
            Port::output(0, 30, 1),
            Port::input(0, 40, 1),
            Port::output(0, 50, 16),
            Port::input(0, 60, 16),
            Port::input(0, 70, 1),
            Port::output(0, 80, 9),
            Port::input(0, 90, 1),
        ]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        state.set_port(0, Value::TRUE, 1);
        state.set_port(1, Value::FALSE, 1);
        state.set_port(2, Value::TRUE, 1);
        state.set_port(3, Value::TRUE, 1);
        state.set_port(5, Value::create_unknown_u8(16), 1);
        state.set_port(8, Value::create_known_u8(9, 0), 1);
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

#[derive(Clone, Debug, Default)]
struct TelnetState {
    clk: ClkTrack,
    rx_queue: VecDeque<u8>,
    tx_log: Vec<u8>,
}
impl_component_state!(TelnetState);

#[derive(Debug, Default)]
pub struct TelnetFactory;

impl ComponentFactory for TelnetFactory {
    fn library_id(&self) -> &'static str {
        "I/O"
    }

    fn name(&self) -> &'static str {
        "Telnet"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "telnetMode",
                "Mode",
                AttributeKind::Option(vec!["server".to_string(), "client".to_string()]),
                AttributeValue::Option("server".to_string()),
            ),
            AttributeDef::new(
                "port",
                "TCP Port",
                AttributeKind::IntRange { min: 1, max: 65535 },
                AttributeValue::Int(2323),
            ),
            AttributeDef::new(
                "buflen",
                "Buffer Length",
                AttributeKind::IntRange { min: 1, max: 4096 },
                AttributeValue::Int(64),
            ),
        ])
    }

    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(-30, 0, 40, 40)
    }

    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![
            Port::input(-30, 10, 8),  // IN
            Port::output(10, 10, 8),  // OUT
            Port::input(-30, 20, 1),  // CLK
            Port::input(-30, 30, 1),  // WR
            Port::input(10, 30, 1),   // RD
            Port::output(10, 20, 1),  // AVAIL
        ]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let in_v = state.get_port_value(0);
        let clk = state.get_port_value(2);
        let wr = state.get_port_value(3);
        let rd = state.get_port_value(4);
        let (out_byte_opt, avail) = {
            let st = state.get_or_init_data(TelnetState::default);
            let edge = st.clk.triggered(clk, "rising");
            let mut out_byte = None;
            if edge {
                if wr == Value::TRUE {
                    if let Some(b) = in_v.to_u64() {
                        st.tx_log.push(b as u8);
                    }
                }
                out_byte = Some(if rd == Value::TRUE {
                    st.rx_queue.pop_front().unwrap_or(0)
                } else {
                    0
                });
            }
            (out_byte, !st.rx_queue.is_empty())
        };
        if let Some(out_byte) = out_byte_opt {
            state.set_port(1, Value::create_known_u8(8, out_byte as u64), 1);
        }
        state.set_port(5, if avail { Value::TRUE } else { Value::FALSE }, 1);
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
            x: ctx.location.x as f32 + bds.x as f32 + bds.width as f32 * 0.5,
            y: ctx.location.y as f32 + bds.y as f32 + bds.height as f32 * 0.5,
            text: "Tel".to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

#[derive(Debug, Default)]
pub struct RealTimeClockFactory;

impl ComponentFactory for RealTimeClockFactory {
    fn library_id(&self) -> &'static str {
        "I/O"
    }

    fn name(&self) -> &'static str {
        "RealTimeClock"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "porsize",
                "Size",
                AttributeKind::Option(vec!["1".to_string(), "2".to_string()]),
                AttributeValue::Option("1".to_string()),
            ),
            AttributeDef::new(
                "timeType",
                "Time Units",
                AttributeKind::Option(vec!["1".to_string(), "2".to_string()]),
                AttributeValue::Option("1".to_string()),
            ),
        ])
    }

    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(-40, -10, 40, 20)
    }

    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![Port::output(0, 0, 64)]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let seconds = state.attrs.get_str("timeType", "1") == "2";
        let now = chrono::Utc::now();
        let val = if seconds {
            now.timestamp() as u64
        } else {
            now.timestamp_millis() as u64
        };
        state.set_port(0, Value::create_known_u8(64, val), 1);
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
            text: "RTC".to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

pub fn register_io_library(reg: &mut FactoryRegistry) {
    reg.register(Arc::new(ButtonFactory));
    reg.register(Arc::new(DipSwitchFactory));
    reg.register(Arc::new(JoystickFactory));
    reg.register(Arc::new(KeyboardFactory));
    reg.register(Arc::new(LedFactory));
    reg.register(Arc::new(LedBarFactory));
    reg.register(Arc::new(RgbLedFactory));
    reg.register(Arc::new(SevenSegmentFactory));
    reg.register(Arc::new(HexDigitFactory));
    reg.register(Arc::new(DotMatrixFactory));
    reg.register(Arc::new(TtyFactory));
    reg.register(Arc::new(VideoFactory));
    reg.register(Arc::new(PortIoFactory));
    reg.register(Arc::new(ReptarLocalBusFactory));
    reg.register(Arc::new(TelnetFactory));
    reg.register(Arc::new(RealTimeClockFactory));
}
