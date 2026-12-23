use logisim_core::component::{ComponentFactory, PaintContext, Port, ShapeCmd};
use logisim_core::state::InstanceState;
use logisim_core::FactoryRegistry;
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, BitWidth, Bounds, Color, Direction,
    FontSpec, Location, StandardAttrs, Value,
};
use std::sync::Arc;

fn disabled_output(w: BitWidth, disabled: &str, tristate: bool) -> Value {
    if tristate || disabled == "Z" {
        Value::create_unknown(w)
    } else {
        Value::create_known(w, 0)
    }
}

// ============================================================================
// 1. Multiplexer
// ============================================================================

#[derive(Debug, Default)]
pub struct MultiplexerFactory;

impl ComponentFactory for MultiplexerFactory {
    fn library_id(&self) -> &'static str {
        "Plexers"
    }

    fn name(&self) -> &'static str {
        "Multiplexer"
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
                "Select Location",
                AttributeKind::Option(vec!["bl".to_string(), "tr".to_string()]),
                AttributeValue::Option("bl".to_string()),
            ),
            AttributeDef::new(
                "select",
                "Select Bits",
                AttributeKind::BitWidth { min: 1, max: 5 },
                AttributeValue::BitWidth(BitWidth::ONE),
            ),
            AttributeDef::new(
                StandardAttrs::WIDTH,
                "Data Bits",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::ONE),
            ),
            AttributeDef::new(
                "disabled",
                "Disabled Output",
                AttributeKind::Option(vec!["Z".to_string(), "0".to_string()]),
                AttributeValue::Option("Z".to_string()),
            ),
            AttributeDef::new(
                "enable",
                "Include Enable?",
                AttributeKind::Bool,
                AttributeValue::Bool(true),
            ),
            AttributeDef::new(
                "selloc_unused_tristate",
                "Three-State",
                AttributeKind::Bool,
                AttributeValue::Bool(false),
            )
            .with_hidden(true)
            .with_saveable(false),
            AttributeDef::new(
                "size",
                "Size",
                AttributeKind::Option(vec!["wide".to_string(), "narrow".to_string()]),
                AttributeValue::Option("wide".to_string()),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let dir = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let sel_w = attrs.get_width("select", BitWidth::ONE).width();
        let inputs = 1i32 << sel_w;
        let narrow = attrs.get_str("size", "wide") == "narrow";
        let len = if narrow { 20 } else if inputs == 2 { 30 } else { 40 };
        let bds = if inputs == 2 {
            Bounds::new(-len, -25, len, 50)
        } else {
            Bounds::new(-len, -(inputs / 2) * 10 - 10, len, inputs * 10 + 20)
        };
        bds.rotate(Direction::East, dir, 0, 0)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let narrow = attrs.get_str("size", "wide") == "narrow";
        let wide = !narrow;
        let dir = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let vertical = dir != Direction::North && dir != Direction::South;
        let bot_left = attrs.get_str(StandardAttrs::SELECT_LOC, "bl") == "bl";
        let sel_mult = if bot_left { 1 } else { -1 };
        let data = attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let select = attrs.get_width("select", BitWidth::ONE);
        let enable = attrs.get_bool("enable", true);
        let inputs = 1usize << select.width();

        let mut ps = Vec::with_capacity(inputs + if enable { 3 } else { 2 });
        let mut sel;
        if inputs == 2 {
            let w = if narrow { 20 } else { 30 };
            let s = if narrow { 10 } else { 20 };
            let (end0, end1, s_loc) = match dir {
                Direction::West => (Location::new(w, -10), Location::new(w, 10), Location::new(s, sel_mult * 20)),
                Direction::North => (Location::new(-10, w), Location::new(10, w), Location::new(sel_mult * -20, s)),
                Direction::South => (Location::new(-10, -w), Location::new(10, -w), Location::new(sel_mult * -20, -s)),
                Direction::East => (Location::new(-w, -10), Location::new(-w, 10), Location::new(-s, sel_mult * 20)),
            };
            sel = s_loc;
            ps.push(Port::input(end0.x, end0.y, data));
            ps.push(Port::input(end1.x, end1.y, data));
        } else {
            let w = if narrow { 20 } else { 40 };
            let s = if narrow { 10 } else { 20 };
            let n = inputs as i32;
            let (mut dx, ddx, mut dy, ddy) = match dir {
                Direction::West => {
                    let dy = -(n / 2) * 10;
                    sel = Location::new(s, sel_mult * (dy + 10 * n));
                    (w, 0, dy, 10)
                }
                Direction::North => {
                    let dx = -(n / 2) * 10;
                    sel = Location::new(sel_mult * dx, s);
                    (dx, 10, w, 0)
                }
                Direction::South => {
                    let dx = -(n / 2) * 10;
                    sel = Location::new(sel_mult * dx, -s);
                    (dx, 10, -w, 0)
                }
                Direction::East => {
                    let dy = -(n / 2) * 10;
                    sel = Location::new(-s, sel_mult * (dy + 10 * n));
                    (-w, 0, dy, 10)
                }
            };
            for _ in 0..inputs {
                ps.push(Port::input(dx, dy, data));
                dx += ddx;
                dy += ddy;
            }
        }
        if !wide && !vertical && bot_left && inputs > 2 {
            sel = sel.translate(-10, 0);
        } else if !wide && vertical && !bot_left && inputs > 2 {
            sel = sel.translate(0, -10);
        }
        let en = sel.translate_dir(dir, 10);
        ps.push(Port::input(sel.x, sel.y, select));
        if enable {
            ps.push(Port::input(en.x, en.y, 1));
        }
        ps.push(Port::output(0, 0, data));
        ps
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let data = state.attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let select = state.attrs.get_width("select", BitWidth::ONE);
        let enable = state.attrs.get_bool("enable", true);
        let inputs = 1usize << select.width();

        let enabled = if enable {
            state.get_port_value(inputs + 1) != Value::FALSE
        } else {
            true
        };
        let out = if !enabled {
            disabled_output(data, state.attrs.get_str("disabled", "Z"), false)
        } else {
            let sel = state.get_port_value(inputs);
            if sel.is_fully_defined() {
                let idx = sel.to_u64().unwrap() as usize;
                state.get_port_value(idx)
            } else if sel.is_error_value() {
                Value::create_error(data)
            } else {
                Value::create_unknown(data)
            }
        };
        let out_idx = state.ports.len().saturating_sub(1);
        state.set_port(out_idx, out, 1);
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let bds = self.offset_bounds(ctx.attrs);
        cmds.push(ShapeCmd::Rect {
            x: ctx.location.x as f32 + bds.x as f32,
            y: ctx.location.y as f32 + bds.y as f32,
            w: bds.width as f32,
            h: bds.height as f32,
            fill: Some(Color::WHITE),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 2.0,
        });
        cmds.push(ShapeCmd::Text {
            x: ctx.location.x as f32 + bds.x as f32 + bds.width as f32 * 0.5,
            y: ctx.location.y as f32 + bds.y as f32 + bds.height as f32 * 0.5,
            text: "MUX".to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

// ============================================================================
// 2. Demultiplexer
// ============================================================================

#[derive(Debug, Default)]
pub struct DemultiplexerFactory;

impl ComponentFactory for DemultiplexerFactory {
    fn library_id(&self) -> &'static str {
        "Plexers"
    }

    fn name(&self) -> &'static str {
        "Demultiplexer"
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
                "Select Location",
                AttributeKind::Option(vec!["bl".to_string(), "tr".to_string()]),
                AttributeValue::Option("bl".to_string()),
            ),
            AttributeDef::new(
                "select",
                "Select Bits",
                AttributeKind::BitWidth { min: 1, max: 5 },
                AttributeValue::BitWidth(BitWidth::ONE),
            ),
            AttributeDef::new(
                StandardAttrs::WIDTH,
                "Data Bits",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::ONE),
            ),
            AttributeDef::new(
                "tristate",
                "Three-State?",
                AttributeKind::Bool,
                AttributeValue::Bool(false),
            ),
            AttributeDef::new(
                "disabled",
                "Disabled Output",
                AttributeKind::Option(vec!["Z".to_string(), "0".to_string()]),
                AttributeValue::Option("Z".to_string()),
            ),
            AttributeDef::new(
                "enable",
                "Include Enable?",
                AttributeKind::Bool,
                AttributeValue::Bool(true),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let outputs = 1i32 << attrs.get_width("select", BitWidth::ONE).width();
        let bds = if outputs == 2 {
            Bounds::new(0, -25, 30, 50)
        } else {
            Bounds::new(0, -(outputs / 2) * 10 - 10, 40, outputs * 10 + 20)
        };
        bds.rotate(Direction::East, facing, 0, 0)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let bot_left = attrs.get_str(StandardAttrs::SELECT_LOC, "bl") == "bl";
        let sel_mult = if bot_left { 1 } else { -1 };
        let data = attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let select = attrs.get_width("select", BitWidth::ONE);
        let enable = attrs.get_bool("enable", true);
        let outputs = 1usize << select.width();

        let mut ps = Vec::with_capacity(outputs + if enable { 3 } else { 2 });
        let sel;
        if outputs == 2 {
            let (end0, end1, s) = match facing {
                Direction::West => (Location::new(-30, -10), Location::new(-30, 10), Location::new(-20, sel_mult * 20)),
                Direction::North => (Location::new(-10, -30), Location::new(10, -30), Location::new(sel_mult * -20, -20)),
                Direction::South => (Location::new(-10, 30), Location::new(10, 30), Location::new(sel_mult * -20, 20)),
                Direction::East => (Location::new(30, -10), Location::new(30, 10), Location::new(20, sel_mult * 20)),
            };
            sel = s;
            ps.push(Port::output(end0.x, end0.y, data));
            ps.push(Port::output(end1.x, end1.y, data));
        } else {
            let n = outputs as i32;
            let (mut dx, ddx, mut dy, ddy) = match facing {
                Direction::West => {
                    let dy = -(n / 2) * 10;
                    sel = Location::new(-20, sel_mult * (dy + 10 * n));
                    (-40, 0, dy, 10)
                }
                Direction::North => {
                    let dx = -(n / 2) * 10;
                    sel = Location::new(sel_mult * dx, -20);
                    (dx, 10, -40, 0)
                }
                Direction::South => {
                    let dx = -(n / 2) * 10;
                    sel = Location::new(sel_mult * dx, 20);
                    (dx, 10, 40, 0)
                }
                Direction::East => {
                    let dy = -(n / 2) * 10;
                    sel = Location::new(20, sel_mult * (dy + 10 * n));
                    (40, 0, dy, 10)
                }
            };
            for _ in 0..outputs {
                ps.push(Port::output(dx, dy, data));
                dx += ddx;
                dy += ddy;
            }
        }
        let en = sel.translate_dir(facing, -10);
        ps.push(Port::input(sel.x, sel.y, select));
        if enable {
            ps.push(Port::input(en.x, en.y, 1));
        }
        ps.push(Port::input(0, 0, data));
        ps
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let data = state.attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let select = state.attrs.get_width("select", BitWidth::ONE);
        let enable = state.attrs.get_bool("enable", true);
        let tristate = state.attrs.get_bool("tristate", false);
        let disabled = state.attrs.get_str("disabled", "Z").to_string();
        let outputs = 1usize << select.width();

        let off_val = disabled_output(data, &disabled, tristate);
        let in_idx = state.ports.len().saturating_sub(1);
        let in_val = state.get_port_value(in_idx);
        let enabled = !enable || state.get_port_value(outputs + 1) != Value::FALSE;

        if !enabled {
            for i in 0..outputs {
                state.set_port(i, off_val, 1);
            }
            return;
        }
        let sel = state.get_port_value(outputs);
        if sel.is_fully_defined() {
            let chosen = sel.to_u64().unwrap() as usize;
            for i in 0..outputs {
                state.set_port(i, if i == chosen { in_val } else { off_val }, 1);
            }
        } else {
            let v = if sel.is_error_value() {
                Value::create_error(data)
            } else {
                Value::create_unknown(data)
            };
            for i in 0..outputs {
                state.set_port(i, v, 1);
            }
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
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 2.0,
        });
        cmds.push(ShapeCmd::Text {
            x: ctx.location.x as f32 + bds.x as f32 + bds.width as f32 * 0.5,
            y: ctx.location.y as f32 + bds.y as f32 + bds.height as f32 * 0.5,
            text: "DEMUX".to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

// ============================================================================
// 3. Decoder
// ============================================================================

#[derive(Debug, Default)]
pub struct DecoderFactory;

impl ComponentFactory for DecoderFactory {
    fn library_id(&self) -> &'static str {
        "Plexers"
    }

    fn name(&self) -> &'static str {
        "Decoder"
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
                "Select Location",
                AttributeKind::Option(vec!["bl".to_string(), "tr".to_string()]),
                AttributeValue::Option("bl".to_string()),
            ),
            AttributeDef::new(
                "select",
                "Select Bits",
                AttributeKind::BitWidth { min: 1, max: 5 },
                AttributeValue::BitWidth(BitWidth::ONE),
            ),
            AttributeDef::new(
                "tristate",
                "Three-State?",
                AttributeKind::Bool,
                AttributeValue::Bool(false),
            ),
            AttributeDef::new(
                "disabled",
                "Disabled Output",
                AttributeKind::Option(vec!["Z".to_string(), "0".to_string()]),
                AttributeValue::Option("Z".to_string()),
            ),
            AttributeDef::new(
                "enable",
                "Include Enable?",
                AttributeKind::Bool,
                AttributeValue::Bool(true),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let top_right = attrs.get_str(StandardAttrs::SELECT_LOC, "bl") == "tr";
        let outputs = 1i32 << attrs.get_width("select", BitWidth::ONE).width();
        let mut reversed = facing == Direction::West || facing == Direction::North;
        if top_right {
            reversed = !reversed;
        }
        let bds = if outputs == 2 {
            let y = if reversed { 0 } else { -40 };
            Bounds::new(-20, y - 5, 30, 50)
        } else {
            let y = if reversed { -10 } else { -(outputs * 10 + 10) };
            Bounds::new(-20, y, 40, outputs * 10 + 20)
        };
        bds.rotate(Direction::East, facing, 0, 0)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let top_right = attrs.get_str(StandardAttrs::SELECT_LOC, "bl") == "tr";
        let select = attrs.get_width("select", BitWidth::ONE);
        let enable = attrs.get_bool("enable", true);
        let outputs = 1usize << select.width();

        let mut ps = Vec::with_capacity(outputs + if enable { 2 } else { 1 });
        if outputs == 2 {
            let (end0, end1) = if facing == Direction::North || facing == Direction::South {
                let y = if facing == Direction::North { -10 } else { 10 };
                if top_right {
                    (Location::new(-30, y), Location::new(-10, y))
                } else {
                    (Location::new(10, y), Location::new(30, y))
                }
            } else {
                let x = if facing == Direction::West { -10 } else { 10 };
                if top_right {
                    (Location::new(x, 10), Location::new(x, 30))
                } else {
                    (Location::new(x, -30), Location::new(x, -10))
                }
            };
            ps.push(Port::output(end0.x, end0.y, 1));
            ps.push(Port::output(end1.x, end1.y, 1));
        } else {
            let n = outputs as i32;
            let (mut dx, ddx, mut dy, ddy) = if facing == Direction::North || facing == Direction::South {
                let dy = if facing == Direction::North { -20 } else { 20 };
                let dx = if top_right { -10 * n } else { 0 };
                (dx, 10, dy, 0)
            } else {
                let dx = if facing == Direction::West { -20 } else { 20 };
                let dy = if top_right { 0 } else { -10 * n };
                (dx, 0, dy, 10)
            };
            for _ in 0..outputs {
                ps.push(Port::output(dx, dy, 1));
                dx += ddx;
                dy += ddy;
            }
        }
        ps.push(Port::input(0, 0, select));
        if enable {
            let en = Location::ORIGIN.translate_dir(facing, -10);
            ps.push(Port::input(en.x, en.y, 1));
        }
        ps
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let select = state.attrs.get_width("select", BitWidth::ONE);
        let enable = state.attrs.get_bool("enable", true);
        let tristate = state.attrs.get_bool("tristate", false);
        let disabled = state.attrs.get_str("disabled", "Z").to_string();
        let outputs = 1usize << select.width();

        let off_val = disabled_output(BitWidth::ONE, &disabled, tristate);
        let enabled = !enable || state.get_port_value(outputs + 1) != Value::FALSE;
        if !enabled {
            for i in 0..outputs {
                state.set_port(i, off_val, 1);
            }
            return;
        }
        let sel = state.get_port_value(outputs);
        if sel.is_fully_defined() {
            let chosen = sel.to_u64().unwrap() as usize;
            for i in 0..outputs {
                state.set_port(i, if i == chosen { Value::TRUE } else { off_val }, 1);
            }
        } else {
            let v = if sel.is_error_value() { Value::ERROR } else { Value::UNKNOWN };
            for i in 0..outputs {
                state.set_port(i, v, 1);
            }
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
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 2.0,
        });
        cmds.push(ShapeCmd::Text {
            x: ctx.location.x as f32 + bds.x as f32 + bds.width as f32 * 0.5,
            y: ctx.location.y as f32 + bds.y as f32 + bds.height as f32 * 0.5,
            text: "DEC".to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

// ============================================================================
// 4. Priority Encoder
// ============================================================================

#[derive(Debug, Default)]
pub struct PriorityEncoderFactory;

impl ComponentFactory for PriorityEncoderFactory {
    fn library_id(&self) -> &'static str {
        "Plexers"
    }

    fn name(&self) -> &'static str {
        "Priority Encoder"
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
                "select",
                "Select Bits",
                AttributeKind::BitWidth { min: 1, max: 5 },
                AttributeValue::BitWidth(BitWidth::create(3)),
            ),
            AttributeDef::new(
                "disabled",
                "Disabled Output",
                AttributeKind::Option(vec!["Z".to_string(), "0".to_string()]),
                AttributeValue::Option("Z".to_string()),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let dir = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let n = 1i32 << attrs.get_width("select", BitWidth::create(3)).width();
        Bounds::new(-40, -5 * n - 5, 40, n * 10 + 20).rotate(Direction::East, dir, 0, 0)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let dir = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let select = attrs.get_width("select", BitWidth::create(3));
        let n = 1usize << select.width();
        let n_i32 = n as i32;
        let mut ps = Vec::with_capacity(n + 4);
        if dir == Direction::North || dir == Direction::South {
            let x = -5 * n_i32 + 10;
            let y = if dir == Direction::North { 40 } else { -40 };
            for i in 0..n_i32 {
                ps.push(Port::input(x + 10 * i, y, 1));
            }
            ps.push(Port::output(0, 0, select)); // OUT = n + 0
            ps.push(Port::input(x + 10 * n_i32, y / 2, 1)); // EN_IN = n + 1
            ps.push(Port::output(x - 10, y / 2, 1)); // EN_OUT = n + 2
            ps.push(Port::output(10, 0, 1)); // GS = n + 3
        } else {
            let x = if dir == Direction::East { -40 } else { 40 };
            let y = -5 * n_i32 + 10;
            for i in 0..n_i32 {
                ps.push(Port::input(x, y + 10 * i, 1));
            }
            ps.push(Port::output(0, 0, select));
            ps.push(Port::input(x / 2, y + 10 * n_i32, 1));
            ps.push(Port::output(x / 2, y - 10, 1));
            ps.push(Port::output(0, 10, 1));
        }
        ps
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let select = state.attrs.get_width("select", BitWidth::create(3));
        let n = 1usize << select.width();
        let enabled = state.get_port_value(n + 1) != Value::FALSE;
        let disabled_z = state.attrs.get_str("disabled", "Z") == "Z";
        if !enabled {
            state.set_port(
                n,
                if disabled_z { Value::create_unknown(select) } else { Value::create_known(select, 0) },
                1,
            );
            state.set_port(n + 2, Value::FALSE, 1);
            state.set_port(n + 3, Value::FALSE, 1);
            return;
        }
        let mut active: Option<usize> = None;
        for i in (0..n).rev() {
            if state.get_port_value(i) == Value::TRUE {
                active = Some(i);
                break;
            }
        }
        match active {
            Some(idx) => {
                state.set_port(n, Value::create_known(select, idx as u64), 1);
                state.set_port(n + 2, Value::FALSE, 1);
                state.set_port(n + 3, Value::TRUE, 1);
            }
            None => {
                state.set_port(
                    n,
                    if disabled_z { Value::create_unknown(select) } else { Value::create_known(select, 0) },
                    1,
                );
                state.set_port(n + 2, Value::TRUE, 1);
                state.set_port(n + 3, Value::FALSE, 1);
            }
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
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 0.0,
        });
        cmds.push(ShapeCmd::Text {
            x: ctx.location.x as f32 + bds.x as f32 + bds.width as f32 * 0.5,
            y: ctx.location.y as f32 + bds.y as f32 + bds.height as f32 * 0.5,
            text: "Pri".to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

// ============================================================================
// 5. BitSelector
// ============================================================================

#[derive(Debug, Default)]
pub struct BitSelectorFactory;

impl BitSelectorFactory {
    fn select_width(data_w: u8, group_w: u8) -> u8 {
        let mut groups = (data_w as u32 + group_w as u32 - 1) / (group_w as u32) - 1;
        let mut sel_bits = 1u8;
        if groups > 0 {
            while groups != 1 {
                groups >>= 1;
                sel_bits += 1;
            }
        }
        sel_bits
    }
}

impl ComponentFactory for BitSelectorFactory {
    fn library_id(&self) -> &'static str {
        "Plexers"
    }

    fn name(&self) -> &'static str {
        "BitSelector"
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
                "Select Location",
                AttributeKind::Option(vec!["bl".to_string(), "tr".to_string()]),
                AttributeValue::Option("bl".to_string()),
            ),
            AttributeDef::new(
                StandardAttrs::WIDTH,
                "Data Bits",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::create(8)),
            ),
            AttributeDef::new(
                "group",
                "Output Bits",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::ONE),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        Bounds::new(-30, -15, 30, 30).rotate(Direction::East, facing, 0, 0)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let bl = attrs.get_str(StandardAttrs::SELECT_LOC, "bl") == "bl";
        let data = attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(8));
        let group = attrs.get_width("group", BitWidth::ONE);
        let sel_w = Self::select_width(data.width(), group.width());

        let (in_pt, sel_pt) = match facing {
            Direction::West => (Location::new(30, 0), Location::new(10, if bl { -10 } else { 10 })),
            Direction::North => (Location::new(0, 30), Location::new(if bl { -10 } else { 10 }, 10)),
            Direction::South => (Location::new(0, -30), Location::new(if bl { -10 } else { 10 }, -10)),
            Direction::East => (Location::new(-30, 0), Location::new(-10, if bl { 10 } else { -10 })),
        };
        vec![
            Port::output(0, 0, group),
            Port::input(in_pt.x, in_pt.y, data),
            Port::input(sel_pt.x, sel_pt.y, sel_w),
        ]
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let data = state.get_port_value(1);
        let sel = state.get_port_value(2);
        let group = state.attrs.get_width("group", BitWidth::ONE).width();
        let out = if !sel.is_fully_defined() {
            if sel.is_error_value() {
                Value::create_error_u8(group)
            } else {
                Value::create_unknown_u8(group)
            }
        } else {
            let index = sel.to_u64().unwrap() as usize;
            let start = index * group as usize;
            let mut bits = Vec::with_capacity(group as usize);
            for i in 0..group as usize {
                let bit_idx = start + i;
                if bit_idx < data.width() as usize {
                    bits.push(data.get(bit_idx));
                } else {
                    bits.push(Value::FALSE);
                }
            }
            Value::from_bits(&bits)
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
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 2.0,
        });
        cmds.push(ShapeCmd::Text {
            x: ctx.location.x as f32 + bds.x as f32 + bds.width as f32 * 0.5,
            y: ctx.location.y as f32 + bds.y as f32 + bds.height as f32 * 0.5,
            text: "Sel".to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

pub fn register_plexers_library(reg: &mut FactoryRegistry) {
    reg.register(Arc::new(MultiplexerFactory));
    reg.register(Arc::new(DemultiplexerFactory));
    reg.register(Arc::new(DecoderFactory));
    reg.register(Arc::new(PriorityEncoderFactory));
    reg.register(Arc::new(BitSelectorFactory));
}
