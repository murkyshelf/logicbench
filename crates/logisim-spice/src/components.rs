use crate::ltspice_compat::{format_spice_si, parse_spice_value};
use logisim_core::component::{ComponentFactory, PaintContext, Port, ShapeCmd};
use logisim_core::state::InstanceState;
use logisim_core::{impl_component_state, FactoryRegistry};
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, BitWidth, Bounds, Color, Direction,
    FontSpec, FontStyle, Location, StandardAttrs, Value,
};
use std::sync::Arc;

pub const ANALOG_LIBRARY_ID: &str = "Analog";

/// Runtime solved analog state stored per component inside `CircuitState` so schematics can
/// overlay solved node voltages, branch currents, power dissipation, and ADC/DAC conversion state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnalogRuntimeState {
    pub has_solution: bool,
    pub node_voltages: Vec<f64>,
    pub branch_current: f64,
    pub power_watts: f64,
    pub summary: String,
}

impl_component_state!(AnalogRuntimeState);

#[inline]
fn rot_f(x: f32, y: f32, facing: Direction) -> (f32, f32) {
    match facing {
        Direction::East => (x, y),
        Direction::North => (y, -x),
        Direction::West => (-x, -y),
        Direction::South => (-y, x),
    }
}

#[inline]
fn rot_loc(x: i32, y: i32, facing: Direction) -> Location {
    Location::new(x, y).rotate(Direction::East, facing, 0, 0)
}

#[inline]
fn to_world(ctx: &PaintContext<'_>, facing: Direction, lx: f32, ly: f32) -> (f32, f32) {
    let (rx, ry) = rot_f(lx, ly, facing);
    (ctx.location.x as f32 + rx, ctx.location.y as f32 + ry)
}

fn push_line(
    cmds: &mut Vec<ShapeCmd>,
    ctx: &PaintContext<'_>,
    facing: Direction,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    width: f32,
    color: Color,
) {
    let (ax, ay) = to_world(ctx, facing, x0, y0);
    let (bx, by) = to_world(ctx, facing, x1, y1);
    cmds.push(ShapeCmd::Line {
        x0: ax,
        y0: ay,
        x1: bx,
        y1: by,
        width,
        color,
    });
}

fn push_poly(
    cmds: &mut Vec<ShapeCmd>,
    ctx: &PaintContext<'_>,
    facing: Direction,
    pts: &[(f32, f32)],
    closed: bool,
    fill: Option<Color>,
    stroke: Option<(Color, f32)>,
) {
    let points = pts
        .iter()
        .map(|&(px, py)| to_world(ctx, facing, px, py))
        .collect();
    cmds.push(ShapeCmd::Poly {
        points,
        closed,
        fill,
        stroke,
    });
}

fn push_text(
    cmds: &mut Vec<ShapeCmd>,
    ctx: &PaintContext<'_>,
    x: f32,
    y: f32,
    text: String,
    size: u16,
    color: Color,
    h_align: i8,
) {
    if text.is_empty() {
        return;
    }
    cmds.push(ShapeCmd::Text {
        x: ctx.location.x as f32 + x,
        y: ctx.location.y as f32 + y,
        text,
        font: FontSpec::new("SansSerif", FontStyle::Plain, size),
        color,
        h_align,
        v_align: 0,
    });
}

fn paint_two_term_labels(cmds: &mut Vec<ShapeCmd>, ctx: &PaintContext<'_>, value: &str, facing: Direction) {
    let lbl = ctx.attrs.get_str(StandardAttrs::LABEL, "");
    let (dx, dy) = match facing {
        Direction::East | Direction::West => (0.0, -16.0),
        Direction::North | Direction::South => (18.0, -5.0),
    };
    if !lbl.is_empty() {
        push_text(cmds, ctx, dx, dy, lbl.to_string(), 10, ctx.stroke_color, 0);
    }
    if !value.is_empty() {
        let vy = match facing {
            Direction::East | Direction::West => 16.0,
            Direction::North | Direction::South => 7.0,
        };
        let vx = match facing {
            Direction::East | Direction::West => 0.0,
            Direction::North | Direction::South => 18.0,
        };
        push_text(
            cmds,
            ctx,
            vx,
            vy,
            value.to_string(),
            9,
            Color::rgb(160, 175, 195),
            0,
        );
    }
    if let Some(st) = ctx.state.and_then(|s| s.as_any().downcast_ref::<AnalogRuntimeState>()) {
        if st.has_solution && !st.summary.is_empty() {
            push_text(
                cmds,
                ctx,
                0.0,
                27.0,
                st.summary.clone(),
                8,
                Color::rgb(90, 200, 150),
                0,
            );
        }
    }
}

fn common_label_facing_attrs(default_facing: Direction) -> Vec<AttributeDef> {
    vec![
        AttributeDef::new(
            StandardAttrs::FACING,
            "Facing",
            AttributeKind::Direction,
            AttributeValue::Direction(default_facing),
        ),
        AttributeDef::new(
            StandardAttrs::LABEL,
            "Reference / Label",
            AttributeKind::String,
            AttributeValue::String(String::new()),
        ),
    ]
}

// ============================================================================
// 1. Analog Ground (Node 0)
// ============================================================================

#[derive(Debug, Default)]
pub struct AnalogGroundFactory;

impl ComponentFactory for AnalogGroundFactory {
    fn library_id(&self) -> &'static str {
        ANALOG_LIBRARY_ID
    }
    fn name(&self) -> &'static str {
        "Analog Ground"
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
        Bounds::new(-12, 0, 24, 24)
    }
    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![Port::inout(0, 0, 1).with_tooltip("GND (node 0)")]
    }
    fn propagate(&self, _state: &mut InstanceState<'_>) {}
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let f = Direction::East;
        push_line(cmds, ctx, f, 0.0, 0.0, 0.0, 10.0, 1.5, ctx.stroke_color);
        push_line(cmds, ctx, f, -10.0, 10.0, 10.0, 10.0, 1.8, ctx.stroke_color);
        push_line(cmds, ctx, f, -6.0, 15.0, 6.0, 15.0, 1.5, ctx.stroke_color);
        push_line(cmds, ctx, f, -2.0, 20.0, 2.0, 20.0, 1.5, ctx.stroke_color);
    }
}

// ============================================================================
// 2. Resistor
// ============================================================================

#[derive(Debug, Default)]
pub struct ResistorFactory;

impl ComponentFactory for ResistorFactory {
    fn library_id(&self) -> &'static str {
        ANALOG_LIBRARY_ID
    }
    fn name(&self) -> &'static str {
        "Resistor"
    }
    fn default_attributes(&self) -> AttributeSet {
        let mut defs = common_label_facing_attrs(Direction::East);
        defs.push(AttributeDef::new(
            "value",
            "Resistance",
            AttributeKind::String,
            AttributeValue::String("1k".into()),
        ));
        defs.push(AttributeDef::new(
            "tol",
            "Tolerance",
            AttributeKind::String,
            AttributeValue::String(String::new()),
        ));
        AttributeSet::new(defs)
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(-20, -10, 40, 20).rotate(Direction::East, facing, 0, 0)
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        vec![
            Port {
                location: rot_loc(-20, 0, facing),
                ..Port::inout(-20, 0, 1)
            }
            .with_tooltip("Terminal 1"),
            Port {
                location: rot_loc(20, 0, facing),
                ..Port::inout(20, 0, 1)
            }
            .with_tooltip("Terminal 2"),
        ]
    }
    fn propagate(&self, _state: &mut InstanceState<'_>) {}
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let f = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let pts = [
            (-20.0, 0.0),
            (-14.0, 0.0),
            (-11.0, -6.0),
            (-6.0, 6.0),
            (-1.0, -6.0),
            (4.0, 6.0),
            (9.0, -6.0),
            (13.0, 6.0),
            (15.0, 0.0),
            (20.0, 0.0),
        ];
        push_poly(cmds, ctx, f, &pts, false, None, Some((ctx.stroke_color, 1.5)));
        paint_two_term_labels(cmds, ctx, ctx.attrs.get_str("value", "1k"), f);
    }
}

// ============================================================================
// 3. Capacitor
// ============================================================================

#[derive(Debug, Default)]
pub struct CapacitorFactory;

impl ComponentFactory for CapacitorFactory {
    fn library_id(&self) -> &'static str {
        ANALOG_LIBRARY_ID
    }
    fn name(&self) -> &'static str {
        "Capacitor"
    }
    fn default_attributes(&self) -> AttributeSet {
        let mut defs = common_label_facing_attrs(Direction::East);
        defs.push(AttributeDef::new(
            "value",
            "Capacitance",
            AttributeKind::String,
            AttributeValue::String("1u".into()),
        ));
        defs.push(AttributeDef::new(
            "rser",
            "ESR (Rser)",
            AttributeKind::String,
            AttributeValue::String("0".into()),
        ));
        defs.push(AttributeDef::new(
            "ic",
            "Initial Voltage (IC)",
            AttributeKind::String,
            AttributeValue::String(String::new()),
        ));
        defs.push(AttributeDef::new(
            "polarized",
            "Polarized",
            AttributeKind::Bool,
            AttributeValue::Bool(false),
        ));
        AttributeSet::new(defs)
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(-20, -12, 40, 24).rotate(Direction::East, facing, 0, 0)
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        vec![
            Port {
                location: rot_loc(-20, 0, facing),
                ..Port::inout(-20, 0, 1)
            }
            .with_tooltip("+ / Plate A"),
            Port {
                location: rot_loc(20, 0, facing),
                ..Port::inout(20, 0, 1)
            }
            .with_tooltip("- / Plate B"),
        ]
    }
    fn propagate(&self, _state: &mut InstanceState<'_>) {}
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let f = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        push_line(cmds, ctx, f, -20.0, 0.0, -3.0, 0.0, 1.5, ctx.stroke_color);
        push_line(cmds, ctx, f, 3.0, 0.0, 20.0, 0.0, 1.5, ctx.stroke_color);
        push_line(cmds, ctx, f, -3.0, -10.0, -3.0, 10.0, 1.8, ctx.stroke_color);
        push_line(cmds, ctx, f, 3.0, -10.0, 3.0, 10.0, 1.8, ctx.stroke_color);
        if ctx.attrs.get_bool("polarized", false) {
            push_line(cmds, ctx, f, -10.0, -7.0, -6.0, -7.0, 1.2, ctx.stroke_color);
            push_line(cmds, ctx, f, -8.0, -9.0, -8.0, -5.0, 1.2, ctx.stroke_color);
        }
        paint_two_term_labels(cmds, ctx, ctx.attrs.get_str("value", "1u"), f);
    }
}

// ============================================================================
// 4. Inductor
// ============================================================================

#[derive(Debug, Default)]
pub struct InductorFactory;

impl ComponentFactory for InductorFactory {
    fn library_id(&self) -> &'static str {
        ANALOG_LIBRARY_ID
    }
    fn name(&self) -> &'static str {
        "Inductor"
    }
    fn default_attributes(&self) -> AttributeSet {
        let mut defs = common_label_facing_attrs(Direction::East);
        defs.push(AttributeDef::new(
            "value",
            "Inductance",
            AttributeKind::String,
            AttributeValue::String("10m".into()),
        ));
        defs.push(AttributeDef::new(
            "rser",
            "DCR (Rser)",
            AttributeKind::String,
            AttributeValue::String("0".into()),
        ));
        defs.push(AttributeDef::new(
            "ic",
            "Initial Current (IC)",
            AttributeKind::String,
            AttributeValue::String(String::new()),
        ));
        AttributeSet::new(defs)
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(-20, -10, 40, 20).rotate(Direction::East, facing, 0, 0)
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        vec![
            Port {
                location: rot_loc(-20, 0, facing),
                ..Port::inout(-20, 0, 1)
            }
            .with_tooltip("Terminal 1"),
            Port {
                location: rot_loc(20, 0, facing),
                ..Port::inout(20, 0, 1)
            }
            .with_tooltip("Terminal 2"),
        ]
    }
    fn propagate(&self, _state: &mut InstanceState<'_>) {}
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let f = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        push_line(cmds, ctx, f, -20.0, 0.0, -12.0, 0.0, 1.5, ctx.stroke_color);
        push_line(cmds, ctx, f, 12.0, 0.0, 20.0, 0.0, 1.5, ctx.stroke_color);
        // Four smooth arch coils approximated neatly via polyline
        let mut pts = Vec::with_capacity(25);
        for c in 0..4 {
            let cx = -9.0 + (c as f32) * 6.0;
            for step in 0..=6 {
                let ang = std::f32::consts::PI * (1.0 - (step as f32) / 6.0);
                pts.push((cx + 3.0 * ang.cos(), -4.5 * ang.sin()));
            }
        }
        push_poly(cmds, ctx, f, &pts, false, None, Some((ctx.stroke_color, 1.5)));
        paint_two_term_labels(cmds, ctx, ctx.attrs.get_str("value", "10m"), f);
    }
}

// ============================================================================
// 5. Diode (Standard, Schottky, Zener, LED)
// ============================================================================

#[derive(Debug, Default)]
pub struct DiodeFactory;

impl ComponentFactory for DiodeFactory {
    fn library_id(&self) -> &'static str {
        ANALOG_LIBRARY_ID
    }
    fn name(&self) -> &'static str {
        "Diode"
    }
    fn default_attributes(&self) -> AttributeSet {
        let mut defs = common_label_facing_attrs(Direction::East);
        defs.push(AttributeDef::new(
            "kind",
            "Type",
            AttributeKind::Option(vec![
                "Standard".into(),
                "Schottky".into(),
                "Zener".into(),
                "LED".into(),
            ]),
            AttributeValue::Option("Standard".into()),
        ));
        defs.push(AttributeDef::new(
            "model",
            "SPICE Model",
            AttributeKind::String,
            AttributeValue::String("1N4148".into()),
        ));
        AttributeSet::new(defs)
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(-20, -12, 40, 24).rotate(Direction::East, facing, 0, 0)
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        vec![
            Port {
                location: rot_loc(-20, 0, facing),
                ..Port::inout(-20, 0, 1)
            }
            .with_tooltip("Anode (+)"),
            Port {
                location: rot_loc(20, 0, facing),
                ..Port::inout(20, 0, 1)
            }
            .with_tooltip("Cathode (-)"),
        ]
    }
    fn propagate(&self, _state: &mut InstanceState<'_>) {}
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let f = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        push_line(cmds, ctx, f, -20.0, 0.0, -7.0, 0.0, 1.5, ctx.stroke_color);
        push_line(cmds, ctx, f, 7.0, 0.0, 20.0, 0.0, 1.5, ctx.stroke_color);
        push_poly(
            cmds,
            ctx,
            f,
            &[(-7.0, -8.0), (7.0, 0.0), (-7.0, 8.0)],
            true,
            None,
            Some((ctx.stroke_color, 1.5)),
        );
        push_line(cmds, ctx, f, 7.0, -8.0, 7.0, 8.0, 1.8, ctx.stroke_color);
        match ctx.attrs.get_str("kind", "Standard") {
            "Zener" => {
                push_line(cmds, ctx, f, 7.0, -8.0, 11.0, -11.0, 1.5, ctx.stroke_color);
                push_line(cmds, ctx, f, 7.0, 8.0, 3.0, 11.0, 1.5, ctx.stroke_color);
            }
            "Schottky" => {
                push_poly(
                    cmds,
                    ctx,
                    f,
                    &[(10.0, -5.0), (10.0, -8.0), (7.0, -8.0)],
                    false,
                    None,
                    Some((ctx.stroke_color, 1.4)),
                );
                push_poly(
                    cmds,
                    ctx,
                    f,
                    &[(4.0, 5.0), (4.0, 8.0), (7.0, 8.0)],
                    false,
                    None,
                    Some((ctx.stroke_color, 1.4)),
                );
            }
            "LED" => {
                push_line(cmds, ctx, f, -2.0, -10.0, 3.0, -15.0, 1.2, ctx.stroke_color);
                push_line(cmds, ctx, f, 3.0, -8.0, 8.0, -13.0, 1.2, ctx.stroke_color);
            }
            _ => {}
        }
        paint_two_term_labels(cmds, ctx, ctx.attrs.get_str("model", "1N4148"), f);
    }
}

// ============================================================================
// 6. BJT Transistor (NPN / PNP)
// ============================================================================

#[derive(Debug, Default)]
pub struct BjtFactory;

impl ComponentFactory for BjtFactory {
    fn library_id(&self) -> &'static str {
        ANALOG_LIBRARY_ID
    }
    fn name(&self) -> &'static str {
        "BJT Transistor"
    }
    fn default_attributes(&self) -> AttributeSet {
        let mut defs = common_label_facing_attrs(Direction::East);
        defs.push(AttributeDef::new(
            "polarity",
            "Polarity",
            AttributeKind::Option(vec!["NPN".into(), "PNP".into()]),
            AttributeValue::Option("NPN".into()),
        ));
        defs.push(AttributeDef::new(
            "model",
            "SPICE Model",
            AttributeKind::String,
            AttributeValue::String("2N2222".into()),
        ));
        AttributeSet::new(defs)
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(-20, -20, 40, 40).rotate(Direction::East, facing, 0, 0)
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        vec![
            Port {
                location: rot_loc(20, -20, facing),
                ..Port::inout(20, -20, 1)
            }
            .with_tooltip("Collector"),
            Port {
                location: rot_loc(-20, 0, facing),
                ..Port::inout(-20, 0, 1)
            }
            .with_tooltip("Base"),
            Port {
                location: rot_loc(20, 20, facing),
                ..Port::inout(20, 20, 1)
            }
            .with_tooltip("Emitter"),
        ]
    }
    fn propagate(&self, _state: &mut InstanceState<'_>) {}
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let f = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let (cx, cy) = to_world(ctx, f, 2.0, 0.0);
        cmds.push(ShapeCmd::Oval {
            cx,
            cy,
            rx: 13.0,
            ry: 13.0,
            fill: None,
            stroke: Some((ctx.stroke_color, 1.3)),
        });
        push_line(cmds, ctx, f, -20.0, 0.0, -3.0, 0.0, 1.5, ctx.stroke_color);
        push_line(cmds, ctx, f, -3.0, -8.0, -3.0, 8.0, 2.0, ctx.stroke_color);
        push_poly(
            cmds,
            ctx,
            f,
            &[(-3.0, -4.0), (10.0, -14.0), (20.0, -20.0)],
            false,
            None,
            Some((ctx.stroke_color, 1.5)),
        );
        push_poly(
            cmds,
            ctx,
            f,
            &[(-3.0, 4.0), (10.0, 14.0), (20.0, 20.0)],
            false,
            None,
            Some((ctx.stroke_color, 1.5)),
        );
        let is_pnp = ctx.attrs.get_str("polarity", "NPN").eq_ignore_ascii_case("PNP");
        let arrow = if is_pnp {
            [(2.0, 4.0), (8.0, 6.0), (4.0, 10.0)]
        } else {
            [(10.0, 14.0), (4.0, 12.0), (8.0, 8.0)]
        };
        push_poly(cmds, ctx, f, &arrow, true, Some(ctx.stroke_color), None);
        push_text(cmds, ctx, 0.0, -24.0, ctx.attrs.get_str("model", "2N2222").to_string(), 9, ctx.stroke_color, 0);
    }
}

// ============================================================================
// 7. MOSFET (NMOS / PMOS / VDMOS)
// ============================================================================

#[derive(Debug, Default)]
pub struct MosfetFactory;

impl ComponentFactory for MosfetFactory {
    fn library_id(&self) -> &'static str {
        ANALOG_LIBRARY_ID
    }
    fn name(&self) -> &'static str {
        "MOSFET"
    }
    fn default_attributes(&self) -> AttributeSet {
        let mut defs = common_label_facing_attrs(Direction::East);
        defs.push(AttributeDef::new(
            "polarity",
            "Type",
            AttributeKind::Option(vec![
                "NMOS".into(),
                "PMOS".into(),
                "VDMOS_N".into(),
                "VDMOS_P".into(),
            ]),
            AttributeValue::Option("NMOS".into()),
        ));
        defs.push(AttributeDef::new(
            "model",
            "SPICE Model",
            AttributeKind::String,
            AttributeValue::String("NMOS_STD".into()),
        ));
        defs.push(AttributeDef::new(
            "w",
            "Width (W)",
            AttributeKind::String,
            AttributeValue::String(String::new()),
        ));
        defs.push(AttributeDef::new(
            "l",
            "Length (L)",
            AttributeKind::String,
            AttributeValue::String(String::new()),
        ));
        AttributeSet::new(defs)
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(-20, -20, 40, 40).rotate(Direction::East, facing, 0, 0)
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        vec![
            Port {
                location: rot_loc(20, -20, facing),
                ..Port::inout(20, -20, 1)
            }
            .with_tooltip("Drain"),
            Port {
                location: rot_loc(-20, 0, facing),
                ..Port::inout(-20, 0, 1)
            }
            .with_tooltip("Gate"),
            Port {
                location: rot_loc(20, 20, facing),
                ..Port::inout(20, 20, 1)
            }
            .with_tooltip("Source"),
        ]
    }
    fn propagate(&self, _state: &mut InstanceState<'_>) {}
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let f = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        push_line(cmds, ctx, f, -20.0, 0.0, -7.0, 0.0, 1.5, ctx.stroke_color);
        push_line(cmds, ctx, f, -7.0, -10.0, -7.0, 10.0, 1.8, ctx.stroke_color);
        // Split channel segments
        push_line(cmds, ctx, f, -2.0, -12.0, -2.0, -5.0, 1.8, ctx.stroke_color);
        push_line(cmds, ctx, f, -2.0, -3.0, -2.0, 3.0, 1.8, ctx.stroke_color);
        push_line(cmds, ctx, f, -2.0, 5.0, -2.0, 12.0, 1.8, ctx.stroke_color);
        push_poly(
            cmds,
            ctx,
            f,
            &[(-2.0, -9.0), (20.0, -9.0), (20.0, -20.0)],
            false,
            None,
            Some((ctx.stroke_color, 1.5)),
        );
        push_poly(
            cmds,
            ctx,
            f,
            &[(-2.0, 9.0), (20.0, 9.0), (20.0, 20.0)],
            false,
            None,
            Some((ctx.stroke_color, 1.5)),
        );
        push_line(cmds, ctx, f, -2.0, 0.0, 20.0, 0.0, 1.2, ctx.stroke_color);
        push_line(cmds, ctx, f, 20.0, 0.0, 20.0, 9.0, 1.2, ctx.stroke_color);
        let is_p = ctx.attrs.get_str("polarity", "NMOS").contains('P');
        let tri = if is_p {
            [(5.0, 0.0), (0.0, -3.0), (0.0, 3.0)]
        } else {
            [(-1.0, 0.0), (4.0, -3.0), (4.0, 3.0)]
        };
        push_poly(cmds, ctx, f, &tri, true, Some(ctx.stroke_color), None);
        push_text(cmds, ctx, 0.0, -24.0, ctx.attrs.get_str("model", "NMOS_STD").to_string(), 9, ctx.stroke_color, 0);
    }
}

// ============================================================================
// 8. Op-Amp (Macro-Model: Gain, GBW, Rails)
// ============================================================================

#[derive(Debug, Default)]
pub struct OpAmpFactory;

impl ComponentFactory for OpAmpFactory {
    fn library_id(&self) -> &'static str {
        ANALOG_LIBRARY_ID
    }
    fn name(&self) -> &'static str {
        "Op-Amp"
    }
    fn default_attributes(&self) -> AttributeSet {
        let mut defs = common_label_facing_attrs(Direction::East);
        defs.push(AttributeDef::new(
            "gain",
            "Open-Loop Gain (Aol)",
            AttributeKind::String,
            AttributeValue::String("100k".into()),
        ));
        defs.push(AttributeDef::new(
            "gbw",
            "GBW (Hz)",
            AttributeKind::String,
            AttributeValue::String("10Meg".into()),
        ));
        defs.push(AttributeDef::new(
            "vpos",
            "V+ Rail (V)",
            AttributeKind::String,
            AttributeValue::String("15".into()),
        ));
        defs.push(AttributeDef::new(
            "vneg",
            "V- Rail (V)",
            AttributeKind::String,
            AttributeValue::String("-15".into()),
        ));
        AttributeSet::new(defs)
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(-30, -24, 60, 48).rotate(Direction::East, facing, 0, 0)
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        vec![
            Port {
                location: rot_loc(-30, -10, facing),
                ..Port::inout(-30, -10, 1)
            }
            .with_tooltip("IN+ (Non-inverting)"),
            Port {
                location: rot_loc(-30, 10, facing),
                ..Port::inout(-30, 10, 1)
            }
            .with_tooltip("IN- (Inverting)"),
            Port {
                location: rot_loc(30, 0, facing),
                ..Port::inout(30, 0, 1)
            }
            .with_tooltip("OUT"),
        ]
    }
    fn propagate(&self, _state: &mut InstanceState<'_>) {}
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let f = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        push_poly(
            cmds,
            ctx,
            f,
            &[(-20.0, -22.0), (20.0, 0.0), (-20.0, 22.0)],
            true,
            None,
            Some((ctx.stroke_color, 1.5)),
        );
        push_line(cmds, ctx, f, -30.0, -10.0, -20.0, -10.0, 1.5, ctx.stroke_color);
        push_line(cmds, ctx, f, -30.0, 10.0, -20.0, 10.0, 1.5, ctx.stroke_color);
        push_line(cmds, ctx, f, 20.0, 0.0, 30.0, 0.0, 1.5, ctx.stroke_color);
        // '+' and '-' input glyphs inside triangle
        push_line(cmds, ctx, f, -16.0, -10.0, -10.0, -10.0, 1.2, ctx.stroke_color);
        push_line(cmds, ctx, f, -13.0, -13.0, -13.0, -7.0, 1.2, ctx.stroke_color);
        push_line(cmds, ctx, f, -16.0, 10.0, -10.0, 10.0, 1.2, ctx.stroke_color);
        let lbl = ctx.attrs.get_str(StandardAttrs::LABEL, "U");
        push_text(cmds, ctx, 0.0, -26.0, lbl.to_string(), 10, ctx.stroke_color, 0);
    }
}

// ============================================================================
// 9 & 10. Independent Voltage / Current Source
// ============================================================================

#[derive(Debug)]
pub struct IndependentSourceFactory {
    pub is_current: bool,
}

impl ComponentFactory for IndependentSourceFactory {
    fn library_id(&self) -> &'static str {
        ANALOG_LIBRARY_ID
    }
    fn name(&self) -> &'static str {
        if self.is_current {
            "Current Source"
        } else {
            "Voltage Source"
        }
    }
    fn default_attributes(&self) -> AttributeSet {
        let mut defs = common_label_facing_attrs(Direction::North);
        defs.push(AttributeDef::new(
            "waveform",
            "Function",
            AttributeKind::Option(vec![
                "DC".into(),
                "AC".into(),
                "PULSE".into(),
                "SIN".into(),
                "EXP".into(),
                "PWL".into(),
            ]),
            AttributeValue::Option("DC".into()),
        ));
        defs.push(AttributeDef::new(
            "dc",
            "DC Value",
            AttributeKind::String,
            AttributeValue::String(if self.is_current { "1m" } else { "5" }.into()),
        ));
        defs.push(AttributeDef::new(
            "ac",
            "AC Magnitude",
            AttributeKind::String,
            AttributeValue::String("0".into()),
        ));
        defs.push(AttributeDef::new(
            "params",
            "Waveform Params",
            AttributeKind::String,
            AttributeValue::String(String::new()),
        ));
        if !self.is_current {
            defs.push(AttributeDef::new(
                "rser",
                "Series R (Rser)",
                AttributeKind::String,
                AttributeValue::String("0".into()),
            ));
        }
        AttributeSet::new(defs)
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::North);
        Bounds::new(-20, -16, 40, 32).rotate(Direction::East, facing, 0, 0)
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::North);
        // Port 0 = positive (+), Port 1 = negative (-) in canonical East orientation (+ at +20,0, - at -20,0)
        // With default North facing: Port 0 (+) is at (0, -20), Port 1 (-) is at (0, +20)!
        vec![
            Port {
                location: rot_loc(20, 0, facing),
                ..Port::inout(20, 0, 1)
            }
            .with_tooltip(if self.is_current { "Tail (+)" } else { "Positive (+)" }),
            Port {
                location: rot_loc(-20, 0, facing),
                ..Port::inout(-20, 0, 1)
            }
            .with_tooltip(if self.is_current { "Head (-)" } else { "Negative (-)" }),
        ]
    }
    fn propagate(&self, _state: &mut InstanceState<'_>) {}
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let f = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::North);
        let (cx, cy) = to_world(ctx, f, 0.0, 0.0);
        cmds.push(ShapeCmd::Oval {
            cx,
            cy,
            rx: 13.0,
            ry: 13.0,
            fill: None,
            stroke: Some((ctx.stroke_color, 1.5)),
        });
        push_line(cmds, ctx, f, -20.0, 0.0, -13.0, 0.0, 1.5, ctx.stroke_color);
        push_line(cmds, ctx, f, 13.0, 0.0, 20.0, 0.0, 1.5, ctx.stroke_color);
        if self.is_current {
            push_line(cmds, ctx, f, -7.0, 0.0, 7.0, 0.0, 1.4, ctx.stroke_color);
            push_poly(
                cmds,
                ctx,
                f,
                &[(7.0, 0.0), (2.0, -3.5), (2.0, 3.5)],
                true,
                Some(ctx.stroke_color),
                None,
            );
        } else {
            // '+' near port 0 (+20), '-' near port 1 (-20)
            push_line(cmds, ctx, f, 4.0, 0.0, 10.0, 0.0, 1.3, ctx.stroke_color);
            push_line(cmds, ctx, f, 7.0, -3.0, 7.0, 3.0, 1.3, ctx.stroke_color);
            push_line(cmds, ctx, f, -10.0, 0.0, -4.0, 0.0, 1.3, ctx.stroke_color);
        }
        let wf = ctx.attrs.get_str("waveform", "DC");
        let summary = if wf == "DC" {
            format!("{}V", ctx.attrs.get_str("dc", "5"))
        } else {
            wf.to_string()
        };
        paint_two_term_labels(cmds, ctx, &summary, f);
    }
}

// ============================================================================
// 11. Behavioral Source (BV / BI)
// ============================================================================

#[derive(Debug, Default)]
pub struct BehavioralSourceFactory;

impl ComponentFactory for BehavioralSourceFactory {
    fn library_id(&self) -> &'static str {
        ANALOG_LIBRARY_ID
    }
    fn name(&self) -> &'static str {
        "Behavioral Source"
    }
    fn default_attributes(&self) -> AttributeSet {
        let mut defs = common_label_facing_attrs(Direction::North);
        defs.push(AttributeDef::new(
            "kind",
            "Source Kind",
            AttributeKind::Option(vec!["BV".into(), "BI".into()]),
            AttributeValue::Option("BV".into()),
        ));
        defs.push(AttributeDef::new(
            "expr",
            "Expression",
            AttributeKind::String,
            AttributeValue::String("V=5*limit(V(in), 0, 1)".into()),
        ));
        AttributeSet::new(defs)
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::North);
        Bounds::new(-20, -16, 40, 32).rotate(Direction::East, facing, 0, 0)
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::North);
        vec![
            Port {
                location: rot_loc(20, 0, facing),
                ..Port::inout(20, 0, 1)
            }
            .with_tooltip("Positive (+)"),
            Port {
                location: rot_loc(-20, 0, facing),
                ..Port::inout(-20, 0, 1)
            }
            .with_tooltip("Negative (-)"),
        ]
    }
    fn propagate(&self, _state: &mut InstanceState<'_>) {}
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let f = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::North);
        let (cx, cy) = to_world(ctx, f, 0.0, 0.0);
        cmds.push(ShapeCmd::Oval {
            cx,
            cy,
            rx: 13.0,
            ry: 13.0,
            fill: None,
            stroke: Some((ctx.stroke_color, 1.5)),
        });
        push_line(cmds, ctx, f, -20.0, 0.0, -13.0, 0.0, 1.5, ctx.stroke_color);
        push_line(cmds, ctx, f, 13.0, 0.0, 20.0, 0.0, 1.5, ctx.stroke_color);
        push_text(cmds, ctx, 0.0, 0.0, "B".into(), 11, ctx.stroke_color, 0);
        paint_two_term_labels(cmds, ctx, ctx.attrs.get_str("expr", ""), f);
    }
}

// ============================================================================
// 12 & 13. Controlled Switch & Controlled Source (VCVS/VCCS)
// ============================================================================

#[derive(Debug, Default)]
pub struct ControlledSwitchFactory;

impl ComponentFactory for ControlledSwitchFactory {
    fn library_id(&self) -> &'static str {
        ANALOG_LIBRARY_ID
    }
    fn name(&self) -> &'static str {
        "Voltage Switch"
    }
    fn default_attributes(&self) -> AttributeSet {
        let mut defs = common_label_facing_attrs(Direction::East);
        defs.push(AttributeDef::new(
            "model",
            "Model Name",
            AttributeKind::String,
            AttributeValue::String("SW_STD".into()),
        ));
        defs.push(AttributeDef::new(
            "vt",
            "Threshold Vt (V)",
            AttributeKind::String,
            AttributeValue::String("2.5".into()),
        ));
        defs.push(AttributeDef::new(
            "vh",
            "Hysteresis Vh (V)",
            AttributeKind::String,
            AttributeValue::String("0.1".into()),
        ));
        defs.push(AttributeDef::new(
            "ron",
            "Ron (Ohm)",
            AttributeKind::String,
            AttributeValue::String("0.1".into()),
        ));
        defs.push(AttributeDef::new(
            "roff",
            "Roff (Ohm)",
            AttributeKind::String,
            AttributeValue::String("1G".into()),
        ));
        AttributeSet::new(defs)
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(-20, -18, 40, 36).rotate(Direction::East, facing, 0, 0)
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        vec![
            Port {
                location: rot_loc(-20, -10, facing),
                ..Port::inout(-20, -10, 1)
            }
            .with_tooltip("Switch A"),
            Port {
                location: rot_loc(20, -10, facing),
                ..Port::inout(20, -10, 1)
            }
            .with_tooltip("Switch B"),
            Port {
                location: rot_loc(-20, 10, facing),
                ..Port::inout(-20, 10, 1)
            }
            .with_tooltip("Ctrl +"),
            Port {
                location: rot_loc(20, 10, facing),
                ..Port::inout(20, 10, 1)
            }
            .with_tooltip("Ctrl -"),
        ]
    }
    fn propagate(&self, _state: &mut InstanceState<'_>) {}
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let f = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        push_line(cmds, ctx, f, -20.0, -10.0, -8.0, -10.0, 1.5, ctx.stroke_color);
        push_line(cmds, ctx, f, -8.0, -10.0, 7.0, -16.0, 1.6, ctx.stroke_color);
        push_line(cmds, ctx, f, 8.0, -10.0, 20.0, -10.0, 1.5, ctx.stroke_color);
        push_line(cmds, ctx, f, -20.0, 10.0, -6.0, 10.0, 1.4, ctx.stroke_color);
        push_line(cmds, ctx, f, 6.0, 10.0, 20.0, 10.0, 1.4, ctx.stroke_color);
        push_text(cmds, ctx, 0.0, 10.0, "SW".into(), 9, ctx.stroke_color, 0);
    }
}

#[derive(Debug, Default)]
pub struct ControlledSourceFactory;

impl ComponentFactory for ControlledSourceFactory {
    fn library_id(&self) -> &'static str {
        ANALOG_LIBRARY_ID
    }
    fn name(&self) -> &'static str {
        "Controlled Source"
    }
    fn default_attributes(&self) -> AttributeSet {
        let mut defs = common_label_facing_attrs(Direction::East);
        defs.push(AttributeDef::new(
            "kind",
            "Type",
            AttributeKind::Option(vec!["VCVS (E)".into(), "VCCS (G)".into()]),
            AttributeValue::Option("VCVS (E)".into()),
        ));
        defs.push(AttributeDef::new(
            "gain",
            "Gain / Gm",
            AttributeKind::String,
            AttributeValue::String("10".into()),
        ));
        AttributeSet::new(defs)
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(-20, -18, 40, 36).rotate(Direction::East, facing, 0, 0)
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        vec![
            Port {
                location: rot_loc(20, -10, facing),
                ..Port::inout(20, -10, 1)
            }
            .with_tooltip("Out +"),
            Port {
                location: rot_loc(20, 10, facing),
                ..Port::inout(20, 10, 1)
            }
            .with_tooltip("Out -"),
            Port {
                location: rot_loc(-20, -10, facing),
                ..Port::inout(-20, -10, 1)
            }
            .with_tooltip("Sense +"),
            Port {
                location: rot_loc(-20, 10, facing),
                ..Port::inout(-20, 10, 1)
            }
            .with_tooltip("Sense -"),
        ]
    }
    fn propagate(&self, _state: &mut InstanceState<'_>) {}
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let f = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        push_poly(
            cmds,
            ctx,
            f,
            &[(0.0, -14.0), (14.0, 0.0), (0.0, 14.0), (-14.0, 0.0)],
            true,
            None,
            Some((ctx.stroke_color, 1.5)),
        );
        push_line(cmds, ctx, f, -20.0, -10.0, -10.0, -10.0, 1.4, ctx.stroke_color);
        push_line(cmds, ctx, f, -20.0, 10.0, -10.0, 10.0, 1.4, ctx.stroke_color);
        push_line(cmds, ctx, f, 10.0, -10.0, 20.0, -10.0, 1.4, ctx.stroke_color);
        push_line(cmds, ctx, f, 10.0, 10.0, 20.0, 10.0, 1.4, ctx.stroke_color);
        let k = if ctx.attrs.get_str("kind", "VCVS (E)").contains('G') {
            "G"
        } else {
            "E"
        };
        push_text(cmds, ctx, 0.0, 0.0, k.into(), 10, ctx.stroke_color, 0);
    }
}

// ============================================================================
// 14. Interactive Potentiometer
// ============================================================================

#[derive(Debug, Default)]
pub struct PotentiometerFactory;

impl ComponentFactory for PotentiometerFactory {
    fn library_id(&self) -> &'static str {
        ANALOG_LIBRARY_ID
    }
    fn name(&self) -> &'static str {
        "Potentiometer"
    }
    fn default_attributes(&self) -> AttributeSet {
        let mut defs = common_label_facing_attrs(Direction::East);
        defs.push(AttributeDef::new(
            "value",
            "Total R",
            AttributeKind::String,
            AttributeValue::String("10k".into()),
        ));
        defs.push(AttributeDef::new(
            "wiper",
            "Wiper (0..1)",
            AttributeKind::String,
            AttributeValue::String("0.5".into()),
        ));
        AttributeSet::new(defs)
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(-20, -20, 40, 32).rotate(Direction::East, facing, 0, 0)
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        vec![
            Port {
                location: rot_loc(-20, 0, facing),
                ..Port::inout(-20, 0, 1)
            }
            .with_tooltip("Terminal A"),
            Port {
                location: rot_loc(20, 0, facing),
                ..Port::inout(20, 0, 1)
            }
            .with_tooltip("Terminal B"),
            Port {
                location: rot_loc(0, -20, facing),
                ..Port::inout(0, -20, 1)
            }
            .with_tooltip("Wiper"),
        ]
    }
    fn poke(&self, state: &mut InstanceState<'_>, _local: Location, pressed: bool) -> bool {
        if !pressed {
            return false;
        }
        let cur = parse_spice_value(state.attrs.get_str("wiper", "0.5")).unwrap_or(0.5);
        let next = if cur >= 0.89 { 0.1 } else { ((cur * 10.0).round() + 1.0) / 10.0 };
        let _ = state.attrs.set("wiper", AttributeValue::String(format!("{next:.1}")));
        state.mark_dirty();
        true
    }
    fn propagate(&self, _state: &mut InstanceState<'_>) {}
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let f = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let pts = [
            (-20.0, 0.0),
            (-14.0, 0.0),
            (-11.0, -6.0),
            (-6.0, 6.0),
            (-1.0, -6.0),
            (4.0, 6.0),
            (9.0, -6.0),
            (13.0, 6.0),
            (15.0, 0.0),
            (20.0, 0.0),
        ];
        push_poly(cmds, ctx, f, &pts, false, None, Some((ctx.stroke_color, 1.5)));
        push_line(cmds, ctx, f, 0.0, -20.0, 0.0, -7.0, 1.4, ctx.stroke_color);
        push_poly(
            cmds,
            ctx,
            f,
            &[(0.0, -6.0), (-3.0, -11.0), (3.0, -11.0)],
            true,
            Some(ctx.stroke_color),
            None,
        );
        let lbl = format!(
            "{} ({:.0}%)",
            ctx.attrs.get_str("value", "10k"),
            parse_spice_value(ctx.attrs.get_str("wiper", "0.5")).unwrap_or(0.5) * 100.0
        );
        paint_two_term_labels(cmds, ctx, &lbl, f);
    }
}

// ============================================================================
// 15 & 16. Mixed-Signal Bridges: ADC & DAC
// ============================================================================

#[derive(Debug, Default)]
pub struct AdcBridgeFactory;

impl ComponentFactory for AdcBridgeFactory {
    fn library_id(&self) -> &'static str {
        ANALOG_LIBRARY_ID
    }
    fn name(&self) -> &'static str {
        "ADC Bridge"
    }
    fn default_attributes(&self) -> AttributeSet {
        let mut defs = common_label_facing_attrs(Direction::East);
        defs.push(AttributeDef::new(
            StandardAttrs::WIDTH,
            "Resolution Bits",
            AttributeKind::BitWidth { min: 1, max: 16 },
            AttributeValue::BitWidth(BitWidth::create(8)),
        ));
        defs.push(AttributeDef::new(
            "vref",
            "Vref (V)",
            AttributeKind::String,
            AttributeValue::String("5".into()),
        ));
        AttributeSet::new(defs)
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(-30, -15, 60, 30).rotate(Direction::East, facing, 0, 0)
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let bits = attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(8));
        vec![
            Port {
                location: rot_loc(-30, 0, facing),
                ..Port::inout(-30, 0, 1)
            }
            .with_tooltip("Analog In"),
            Port {
                location: rot_loc(30, 0, facing),
                ..Port::output(30, 0, bits)
            }
            .with_tooltip("Digital Out"),
        ]
    }
    fn propagate(&self, state: &mut InstanceState<'_>) {
        let bits = state.attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(8));
        let vref = parse_spice_value(state.attrs.get_str("vref", "5")).unwrap_or(5.0).max(1e-6);
        let st = state.data::<AnalogRuntimeState>().cloned().unwrap_or_default();
        let val = if st.has_solution {
            let v_in = st.node_voltages.first().copied().unwrap_or(0.0);
            let frac = (v_in / vref).clamp(0.0, 1.0);
            let max_code = ((1u64 << bits.width()) - 1) as f64;
            let code = (frac * max_code).round() as u64;
            Value::create_known(bits, code)
        } else {
            let dig = state.get_port_value(0);
            if dig == Value::TRUE {
                Value::create_known(bits, (1u64 << bits.width()) - 1)
            } else if dig == Value::FALSE {
                Value::create_known(bits, 0)
            } else {
                Value::create_known(bits, 0)
            }
        };
        state.set_port(1, val, 1);
    }
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let f = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        push_poly(
            cmds,
            ctx,
            f,
            &[(-22.0, -14.0), (22.0, -14.0), (22.0, 14.0), (-22.0, 14.0)],
            true,
            None,
            Some((ctx.stroke_color, 1.5)),
        );
        push_line(cmds, ctx, f, -30.0, 0.0, -22.0, 0.0, 1.5, ctx.stroke_color);
        push_line(cmds, ctx, f, 22.0, 0.0, 30.0, 0.0, 1.5, ctx.stroke_color);
        push_text(cmds, ctx, 0.0, 0.0, "ADC".into(), 10, ctx.stroke_color, 0);
    }
}

#[derive(Debug, Default)]
pub struct DacBridgeFactory;

impl ComponentFactory for DacBridgeFactory {
    fn library_id(&self) -> &'static str {
        ANALOG_LIBRARY_ID
    }
    fn name(&self) -> &'static str {
        "DAC Bridge"
    }
    fn default_attributes(&self) -> AttributeSet {
        let mut defs = common_label_facing_attrs(Direction::East);
        defs.push(AttributeDef::new(
            StandardAttrs::WIDTH,
            "Resolution Bits",
            AttributeKind::BitWidth { min: 1, max: 16 },
            AttributeValue::BitWidth(BitWidth::create(8)),
        ));
        defs.push(AttributeDef::new(
            "vref",
            "Vref (V)",
            AttributeKind::String,
            AttributeValue::String("5".into()),
        ));
        defs.push(AttributeDef::new(
            "rout",
            "Output R (Ohm)",
            AttributeKind::String,
            AttributeValue::String("100".into()),
        ));
        AttributeSet::new(defs)
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(-30, -15, 60, 30).rotate(Direction::East, facing, 0, 0)
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let bits = attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(8));
        vec![
            Port {
                location: rot_loc(-30, 0, facing),
                ..Port::input(-30, 0, bits)
            }
            .with_tooltip("Digital In"),
            Port {
                location: rot_loc(30, 0, facing),
                ..Port::inout(30, 0, 1)
            }
            .with_tooltip("Analog Out"),
        ]
    }
    fn propagate(&self, state: &mut InstanceState<'_>) {
        let din = state.get_port_value(0);
        let vref = parse_spice_value(state.attrs.get_str("vref", "5")).unwrap_or(5.0);
        let bits = din.width().max(1);
        let max_code = ((1u64 << bits) - 1).max(1) as f64;
        let volts = if din.is_fully_defined() {
            vref * (din.value_bits() as f64 / max_code)
        } else {
            0.0
        };
        let summary = format!("{volts:.3}V");
        let next = AnalogRuntimeState {
            has_solution: true,
            node_voltages: vec![volts],
            branch_current: 0.0,
            power_watts: 0.0,
            summary,
        };
        *state.component_state = Some(Box::new(next));
    }
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let f = ctx.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        push_poly(
            cmds,
            ctx,
            f,
            &[(-22.0, -14.0), (22.0, -14.0), (22.0, 14.0), (-22.0, 14.0)],
            true,
            None,
            Some((ctx.stroke_color, 1.5)),
        );
        push_line(cmds, ctx, f, -30.0, 0.0, -22.0, 0.0, 1.5, ctx.stroke_color);
        push_line(cmds, ctx, f, 22.0, 0.0, 30.0, 0.0, 1.5, ctx.stroke_color);
        push_text(cmds, ctx, 0.0, 0.0, "DAC".into(), 10, ctx.stroke_color, 0);
        if let Some(st) = ctx.state.and_then(|s| s.as_any().downcast_ref::<AnalogRuntimeState>()) {
            if !st.summary.is_empty() {
                push_text(cmds, ctx, 0.0, 22.0, st.summary.clone(), 8, Color::rgb(90, 200, 150), 0);
            }
        }
    }
}

// ============================================================================
// 17. Voltage Probe (Named Node + Live Readout Badge)
// ============================================================================

#[derive(Debug, Default)]
pub struct VoltageProbeFactory;

impl ComponentFactory for VoltageProbeFactory {
    fn library_id(&self) -> &'static str {
        ANALOG_LIBRARY_ID
    }
    fn name(&self) -> &'static str {
        "Voltage Probe"
    }
    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![AttributeDef::new(
            StandardAttrs::LABEL,
            "Node Name",
            AttributeKind::String,
            AttributeValue::String("Vout".into()),
        )])
    }
    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(-6, -26, 48, 28)
    }
    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![Port::inout(0, 0, 1).with_tooltip("Probe Node")]
    }
    fn propagate(&self, _state: &mut InstanceState<'_>) {}
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let f = Direction::East;
        let accent = Color::rgb(77, 133, 197);
        push_line(cmds, ctx, f, 0.0, 0.0, 8.0, -14.0, 1.6, accent);
        cmds.push(ShapeCmd::Oval {
            cx: ctx.location.x as f32 + 8.0,
            cy: ctx.location.y as f32 - 16.0,
            rx: 4.0,
            ry: 4.0,
            fill: Some(accent),
            stroke: None,
        });
        let lbl = ctx.attrs.get_str(StandardAttrs::LABEL, "Vout");
        push_text(cmds, ctx, 15.0, -16.0, lbl.to_string(), 10, accent, -1);
        if let Some(st) = ctx.state.and_then(|s| s.as_any().downcast_ref::<AnalogRuntimeState>()) {
            if st.has_solution {
                let v = st.node_voltages.first().copied().unwrap_or(0.0);
                push_text(
                    cmds,
                    ctx,
                    15.0,
                    -4.0,
                    format!("{}V", format_spice_si(v)),
                    9,
                    Color::rgb(90, 200, 150),
                    -1,
                );
            }
        }
    }
}

// ============================================================================
// 18. SPICE Directive Block (`.tran`, `.ac`, `.step`, `.model`, ...)
// ============================================================================

#[derive(Debug, Default)]
pub struct SpiceDirectiveFactory;

impl ComponentFactory for SpiceDirectiveFactory {
    fn library_id(&self) -> &'static str {
        ANALOG_LIBRARY_ID
    }
    fn name(&self) -> &'static str {
        "SPICE Directive"
    }
    fn should_snap(&self) -> bool {
        false
    }
    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "directive",
                "SPICE Directive / Model",
                AttributeKind::MultilineString,
                AttributeValue::String(".tran 10u 5m".into()),
            ),
            AttributeDef::new(
                "kind",
                "Block Kind",
                AttributeKind::Option(vec!["Directive (.dot)".into(), "Comment (;)".into()]),
                AttributeValue::Option("Directive (.dot)".into()),
            ),
        ])
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let text = attrs.get_str("directive", ".tran 10u 5m");
        let lines = text.lines().count().max(1) as i32;
        let max_len = text.lines().map(|l| l.chars().count()).max().unwrap_or(12) as i32;
        Bounds::new(0, 0, (max_len * 7 + 12).max(90), lines * 16 + 8)
    }
    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        Vec::new()
    }
    fn propagate(&self, _state: &mut InstanceState<'_>) {}
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let text = ctx.attrs.get_str("directive", ".tran 10u 5m");
        let is_comment = ctx.attrs.get_str("kind", "Directive (.dot)").starts_with("Comment");
        let color = if is_comment {
            Color::rgb(92, 160, 211)
        } else {
            ctx.stroke_color
        };
        let bds = self.offset_bounds(ctx.attrs);
        cmds.push(ShapeCmd::Rect {
            x: ctx.location.x as f32,
            y: ctx.location.y as f32,
            w: bds.width as f32,
            h: bds.height as f32,
            fill: None,
            stroke: Some((Color::rgb(75, 85, 100), 1.0)),
            radius: 2.0,
        });
        for (i, line) in text.lines().enumerate() {
            cmds.push(ShapeCmd::Text {
                x: ctx.location.x as f32 + 6.0,
                y: ctx.location.y as f32 + 11.0 + (i as f32) * 15.0,
                text: line.to_string(),
                font: FontSpec::new("Monospace", FontStyle::Plain, 11),
                color,
                h_align: -1,
                v_align: 0,
            });
        }
    }
}

/// Registers all 18 LTspice / Mixed-Signal Analog SPICE components into `FactoryRegistry`.
pub fn register_analog_library(reg: &mut FactoryRegistry) {
    reg.register(Arc::new(AnalogGroundFactory));
    reg.register(Arc::new(ResistorFactory));
    reg.register(Arc::new(CapacitorFactory));
    reg.register(Arc::new(InductorFactory));
    reg.register(Arc::new(DiodeFactory));
    reg.register(Arc::new(BjtFactory));
    reg.register(Arc::new(MosfetFactory));
    reg.register(Arc::new(OpAmpFactory));
    reg.register(Arc::new(IndependentSourceFactory { is_current: false }));
    reg.register(Arc::new(IndependentSourceFactory { is_current: true }));
    reg.register(Arc::new(BehavioralSourceFactory));
    reg.register(Arc::new(ControlledSwitchFactory));
    reg.register(Arc::new(ControlledSourceFactory));
    reg.register(Arc::new(PotentiometerFactory));
    reg.register(Arc::new(AdcBridgeFactory));
    reg.register(Arc::new(DacBridgeFactory));
    reg.register(Arc::new(VoltageProbeFactory));
    reg.register(Arc::new(SpiceDirectiveFactory));
}
