use logisim_core::component::{ComponentFactory, ComponentSpecialKind, PaintContext, Port, ShapeCmd};
use logisim_core::state::InstanceState;
use logisim_core::{impl_component_state, FactoryRegistry};
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, BitWidth, Bounds, Color, Direction,
    FontSpec, MemContents, StandardAttrs, Value,
};
use std::sync::Arc;

// ============================================================================
// Shared Edge / Level Trigger Tracker
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
struct ClockTracker {
    last_clk: Value,
}

impl Default for ClockTracker {
    fn default() -> Self {
        Self { last_clk: Value::NIL }
    }
}

impl ClockTracker {
    fn check(&mut self, clk: Value, trigger: &str) -> bool {
        let old = self.last_clk;
        self.last_clk = clk;
        match trigger {
            "falling" => old == Value::TRUE && clk == Value::FALSE,
            "high" => clk == Value::TRUE,
            "low" => clk == Value::FALSE,
            _ => old == Value::FALSE && clk == Value::TRUE,
        }
    }
}

// ============================================================================
// 1. Flip-Flops (D, T, J-K, S-R)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlipFlopKind {
    D,
    T,
    Jk,
    Sr,
}

impl FlipFlopKind {
    fn id(self) -> &'static str {
        match self {
            Self::D => "D Flip-Flop",
            Self::T => "T Flip-Flop",
            Self::Jk => "J-K Flip-Flop",
            Self::Sr => "S-R Flip-Flop",
        }
    }

    fn num_inputs(self) -> usize {
        match self {
            Self::D | Self::T => 1,
            Self::Jk | Self::Sr => 2,
        }
    }

    fn allow_level_triggers(self) -> bool {
        matches!(self, Self::D)
    }

    fn compute(self, ins: &[Value], cur: Value) -> Value {
        match self {
            Self::D => ins[0],
            Self::T => {
                if ins[0] == Value::TRUE {
                    if cur == Value::FALSE {
                        Value::TRUE
                    } else if cur == Value::TRUE {
                        Value::FALSE
                    } else {
                        cur
                    }
                } else if ins[0] == Value::FALSE {
                    cur
                } else {
                    Value::UNKNOWN
                }
            }
            Self::Jk => match (ins[0], ins[1]) {
                (v, w) if v == Value::FALSE && w == Value::FALSE => cur,
                (v, w) if v == Value::FALSE && w == Value::TRUE => Value::FALSE,
                (v, w) if v == Value::TRUE && w == Value::FALSE => Value::TRUE,
                (v, w) if v == Value::TRUE && w == Value::TRUE => {
                    if cur == Value::TRUE {
                        Value::FALSE
                    } else if cur == Value::FALSE {
                        Value::TRUE
                    } else {
                        cur
                    }
                }
                _ => Value::UNKNOWN,
            },
            Self::Sr => match (ins[0], ins[1]) {
                (v, w) if v == Value::FALSE && w == Value::FALSE => cur,
                (v, w) if v == Value::FALSE && w == Value::TRUE => Value::FALSE,
                (v, w) if v == Value::TRUE && w == Value::FALSE => Value::TRUE,
                (v, w) if v == Value::TRUE && w == Value::TRUE => Value::ERROR,
                _ => Value::UNKNOWN,
            },
        }
    }
}

#[derive(Clone, Debug)]
struct FlipFlopState {
    clk: ClockTracker,
    cur_value: Value,
}
impl_component_state!(FlipFlopState);

#[derive(Debug)]
pub struct FlipFlopFactory {
    pub kind: FlipFlopKind,
}

impl ComponentFactory for FlipFlopFactory {
    fn library_id(&self) -> &'static str {
        "Memory"
    }

    fn name(&self) -> &'static str {
        self.kind.id()
    }

    fn default_attributes(&self) -> AttributeSet {
        let triggers = if self.kind.allow_level_triggers() {
            vec![
                "rising".to_string(),
                "falling".to_string(),
                "high".to_string(),
                "low".to_string(),
            ]
        } else {
            vec!["rising".to_string(), "falling".to_string()]
        };
        AttributeSet::new(vec![
            AttributeDef::new(
                StandardAttrs::TRIGGER,
                "Trigger",
                AttributeKind::Option(triggers),
                AttributeValue::Option("rising".to_string()),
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
                AttributeKind::Option(vec!["logisim_evolution".to_string(), "classic".to_string()]),
                AttributeValue::Option("logisim_evolution".to_string()),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        if attrs.get_str(StandardAttrs::APPEARANCE, "logisim_evolution") == "classic" {
            Bounds::new(-40, -10, 40, 40)
        } else {
            Bounds::new(-10, 0, 60, 60)
        }
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let n = self.kind.num_inputs();
        let classic = attrs.get_str(StandardAttrs::APPEARANCE, "logisim_evolution") == "classic";
        let mut ps = Vec::with_capacity(n + 5);
        if classic {
            if n == 1 {
                ps.push(Port::input(-40, 20, 1));
                ps.push(Port::input(-40, 0, 1));
            } else {
                ps.push(Port::input(-40, 0, 1));
                ps.push(Port::input(-40, 20, 1));
                ps.push(Port::input(-40, 10, 1));
            }
            ps.push(Port::output(0, 0, 1));
            ps.push(Port::output(0, 20, 1));
            ps.push(Port::input(-10, 30, 1));
            ps.push(Port::input(-30, 30, 1));
        } else {
            if n == 1 {
                ps.push(Port::input(-10, 10, 1));
                ps.push(Port::input(-10, 50, 1));
            } else {
                ps.push(Port::input(-10, 10, 1));
                ps.push(Port::input(-10, 30, 1));
                ps.push(Port::input(-10, 50, 1));
            }
            ps.push(Port::output(50, 10, 1));
            ps.push(Port::output(50, 50, 1));
            ps.push(Port::input(20, 60, 1));
            ps.push(Port::input(20, 0, 1));
        }
        ps
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let n = self.kind.num_inputs();
        let trigger = state.attrs.get_str(StandardAttrs::TRIGGER, "rising").to_string();
        let clk_val = state.get_port_value(n);
        let reset = state.get_port_value(n + 3);
        let preset = state.get_port_value(n + 4);
        let mut ins = Vec::with_capacity(n);
        for i in 0..n {
            ins.push(state.get_port_value(i));
        }

        let st = state.get_or_init_data(|| FlipFlopState {
            clk: ClockTracker::default(),
            cur_value: Value::FALSE,
        });
        let triggered = st.clk.check(clk_val, &trigger);
        if reset == Value::TRUE {
            st.cur_value = Value::FALSE;
        } else if preset == Value::TRUE {
            st.cur_value = Value::TRUE;
        } else if triggered {
            let new_val = self.kind.compute(&ins, st.cur_value);
            if new_val != Value::UNKNOWN {
                st.cur_value = new_val;
            }
        }
        let q = st.cur_value;
        state.set_port(n + 1, q, 4);
        state.set_port(n + 2, q.not(), 4);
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
        let q = ctx
            .state
            .and_then(|s| s.as_any().downcast_ref::<FlipFlopState>())
            .map(|f| f.cur_value)
            .unwrap_or(Value::FALSE);
        cmds.push(ShapeCmd::Text {
            x: x + bds.width as f32 * 0.5,
            y: y + bds.height as f32 * 0.5,
            text: format!("{}: {}", self.kind.id().chars().next().unwrap_or('F'), q.to_display_string()),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

// ============================================================================
// 2. Register
// ============================================================================

#[derive(Clone, Debug)]
struct RegisterState {
    clk: ClockTracker,
    value: Value,
}
impl_component_state!(RegisterState);

#[derive(Debug, Default)]
pub struct RegisterFactory;

impl ComponentFactory for RegisterFactory {
    fn library_id(&self) -> &'static str {
        "Memory"
    }

    fn name(&self) -> &'static str {
        "Register"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                StandardAttrs::WIDTH,
                "Data Bits",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::create(8)),
            ),
            AttributeDef::new(
                StandardAttrs::TRIGGER,
                "Trigger",
                AttributeKind::Option(vec![
                    "rising".to_string(),
                    "falling".to_string(),
                    "high".to_string(),
                    "low".to_string(),
                ]),
                AttributeValue::Option("rising".to_string()),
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
                "showInTab",
                "Show Value in Tab",
                AttributeKind::Bool,
                AttributeValue::Bool(false),
            ),
            AttributeDef::new(
                StandardAttrs::APPEARANCE,
                "Appearance",
                AttributeKind::Option(vec!["logisim_evolution".to_string(), "classic".to_string()]),
                AttributeValue::Option("logisim_evolution".to_string()),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        if attrs.get_str(StandardAttrs::APPEARANCE, "logisim_evolution") == "classic" {
            Bounds::new(-30, -20, 30, 40)
        } else {
            Bounds::new(0, 0, 60, 90)
        }
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let w = attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(8));
        if attrs.get_str(StandardAttrs::APPEARANCE, "logisim_evolution") == "classic" {
            vec![
                Port::output(0, 0, w),     // OUT = 0
                Port::input(-30, 0, w),    // IN  = 1
                Port::input(-20, 20, 1),   // CK  = 2
                Port::input(-10, 20, 1),   // CLR = 3
                Port::input(-30, 10, 1),   // EN  = 4
            ]
        } else {
            vec![
                Port::output(60, 30, w),
                Port::input(0, 30, w),
                Port::input(0, 70, 1),
                Port::input(30, 90, 1),
                Port::input(0, 50, 1),
            ]
        }
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let w = state.attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(8));
        let trigger = state.attrs.get_str(StandardAttrs::TRIGGER, "rising").to_string();
        let d_in = state.get_port_value(1);
        let clk = state.get_port_value(2);
        let clr = state.get_port_value(3);
        let en = state.get_port_value(4);

        let st = state.get_or_init_data(|| RegisterState {
            clk: ClockTracker::default(),
            value: Value::create_known(w, 0),
        });
        if st.value.width() != w.width() {
            st.value = Value::create_known(w, st.value.to_u64().unwrap_or(0));
        }
        let triggered = st.clk.check(clk, &trigger);
        if clr == Value::TRUE {
            st.value = Value::create_known(w, 0);
        } else if triggered && en != Value::FALSE {
            st.value = if d_in.is_fully_defined() {
                d_in
            } else {
                Value::create_known(w, d_in.value_bits())
            };
        }
        let out = st.value;
        state.set_port(0, out, 8);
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
        let val = ctx
            .state
            .and_then(|s| s.as_any().downcast_ref::<RegisterState>())
            .map(|r| r.value.to_hex_string())
            .unwrap_or_else(|| "0".to_string());
        cmds.push(ShapeCmd::Text {
            x: x + bds.width as f32 * 0.5,
            y: y + bds.height as f32 * 0.5,
            text: val,
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }

    fn is_loggable(&self, _attrs: &AttributeSet) -> bool {
        true
    }

    fn log_value(&self, state: &mut InstanceState<'_>, _option: Option<&str>) -> Value {
        state
            .data::<RegisterState>()
            .map(|r| r.value)
            .unwrap_or(Value::FALSE)
    }
}

// ============================================================================
// 3. Counter
// ============================================================================

#[derive(Clone, Debug)]
struct CounterState {
    clk: ClockTracker,
    value: Value,
}
impl_component_state!(CounterState);

#[derive(Debug, Default)]
pub struct CounterFactory;

impl CounterFactory {
    fn symbol_width(bits: u8) -> i32 {
        150 + ((bits as i32 - 8) / 5) * 10
    }

    fn evo_height(bits: u8) -> i32 {
        if bits == 1 {
            130
        } else {
            110 + (bits.min(8) as i32) * 15
        }
    }
}

impl ComponentFactory for CounterFactory {
    fn library_id(&self) -> &'static str {
        "Memory"
    }

    fn name(&self) -> &'static str {
        "Counter"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                StandardAttrs::WIDTH,
                "Data Bits",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::create(8)),
            ),
            AttributeDef::new(
                "max",
                "Maximum Value",
                AttributeKind::HexU64,
                AttributeValue::HexU64(0xFF),
            ),
            AttributeDef::new(
                "ongoal",
                "Action On Overflow",
                AttributeKind::Option(vec![
                    "wrap".to_string(),
                    "stay".to_string(),
                    "continue".to_string(),
                    "load".to_string(),
                ]),
                AttributeValue::Option("wrap".to_string()),
            ),
            AttributeDef::new(
                StandardAttrs::TRIGGER,
                "Trigger",
                AttributeKind::Option(vec!["rising".to_string(), "falling".to_string()]),
                AttributeValue::Option("rising".to_string()),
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
                AttributeKind::Option(vec!["logisim_evolution".to_string(), "classic".to_string()]),
                AttributeValue::Option("logisim_evolution".to_string()),
            ),
        ])
    }

    fn configure(&self, attrs: &mut AttributeSet, changed: Option<&str>) {
        if changed == Some(StandardAttrs::WIDTH) {
            let bw = attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(8)).width();
            attrs.set("max", AttributeValue::HexU64(Value::mask_for(bw)));
        }
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let bw = attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(8)).width();
        if attrs.get_str(StandardAttrs::APPEARANCE, "logisim_evolution") == "classic" {
            Bounds::new(-30, -20, 30, 40)
        } else {
            Bounds::new(0, 0, Self::symbol_width(bw) + 40, Self::evo_height(bw))
        }
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let w = attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(8));
        if attrs.get_str(StandardAttrs::APPEARANCE, "logisim_evolution") == "classic" {
            vec![
                Port::output(0, 0, w),    // OUT   = 0
                Port::input(-30, 0, w),   // IN    = 1
                Port::input(-20, 20, 1),  // CK    = 2
                Port::input(-10, 20, 1),  // CLR   = 3
                Port::input(-30, -10, 1), // LD    = 4
                Port::input(-20, -20, 1), // UD    = 5
                Port::input(-30, 10, 1),  // EN    = 6
                Port::output(0, 10, 1),   // CARRY = 7
            ]
        } else {
            let sw = Self::symbol_width(w.width());
            let y_data = if w.width() == 1 { 120 } else { 110 };
            vec![
                Port::output(sw + 40, y_data, w),
                Port::input(0, y_data, w),
                Port::input(0, 80, 1),
                Port::input(0, 20, 1),
                Port::input(0, 30, 1),
                Port::input(0, 50, 1),
                Port::input(0, 70, 1),
                Port::output(sw + 40, 50, 1),
            ]
        }
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let w = state.attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(8));
        let mask = Value::mask_for(w.width());
        let max_val = state.attrs.get_u64("max", mask) & mask;
        let on_goal = state.attrs.get_str("ongoal", "wrap").to_string();
        let trigger = state.attrs.get_str(StandardAttrs::TRIGGER, "rising").to_string();

        let d_in = state.get_port_value(1);
        let clk = state.get_port_value(2);
        let clr = state.get_port_value(3);
        let ld = state.get_port_value(4);
        let ud = state.get_port_value(5);
        let en = state.get_port_value(6);

        let (out_val, carry) = {
            let st = state.get_or_init_data(|| CounterState {
                clk: ClockTracker::default(),
                value: Value::create_known(w, 0),
            });
            let triggered = st.clk.check(clk, &trigger);

            let count_up = ud != Value::FALSE;
            let load = ld == Value::TRUE;
            let count_en = en != Value::FALSE;

            if clr == Value::TRUE {
                st.value = Value::create_known(w, 0);
            } else if triggered {
                let cur = st.value.to_u64().unwrap_or(0) & mask;
                if load && !count_en {
                    let nv = d_in.to_u64().unwrap_or(0) & mask;
                    st.value = Value::create_known(w, nv);
                } else if count_en && !load {
                    let next = if count_up {
                        if cur >= max_val {
                            match on_goal.as_str() {
                                "wrap" => 0,
                                "stay" => cur,
                                "continue" => cur.wrapping_add(1) & mask,
                                "load" => d_in.to_u64().unwrap_or(0) & mask,
                                _ => 0,
                            }
                        } else {
                            cur + 1
                        }
                    } else if cur == 0 {
                        match on_goal.as_str() {
                            "wrap" => max_val,
                            "stay" => 0,
                            "continue" => cur.wrapping_sub(1) & mask,
                            "load" => d_in.to_u64().unwrap_or(0) & mask,
                            _ => max_val,
                        }
                    } else {
                        cur - 1
                    };
                    st.value = Value::create_known(w, next);
                } else if load && count_en {
                    st.value = Value::create_known(w, d_in.to_u64().unwrap_or(0) & mask);
                }
            }

            let cur = st.value.to_u64().unwrap_or(0) & mask;
            let carry = if count_up { cur == max_val } else { cur == 0 };
            (st.value, carry)
        };
        state.set_port(0, out_val, 8);
        state.set_port(7, if carry { Value::TRUE } else { Value::FALSE }, 8);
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
        let val = ctx
            .state
            .and_then(|s| s.as_any().downcast_ref::<CounterState>())
            .map(|c| c.value.to_hex_string())
            .unwrap_or_else(|| "0".to_string());
        cmds.push(ShapeCmd::Text {
            x: x + bds.width as f32 * 0.5,
            y: y + bds.height as f32 * 0.5,
            text: format!("CTR: {val}"),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

// ============================================================================
// 4. Shift Register
// ============================================================================

#[derive(Clone, Debug)]
struct ShiftRegState {
    clk: ClockTracker,
    stages: Vec<Value>,
}
impl_component_state!(ShiftRegState);

#[derive(Debug, Default)]
pub struct ShiftRegisterFactory;

impl ComponentFactory for ShiftRegisterFactory {
    fn library_id(&self) -> &'static str {
        "Memory"
    }

    fn name(&self) -> &'static str {
        "Shift Register"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                StandardAttrs::WIDTH,
                "Data Bits",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::ONE),
            ),
            AttributeDef::new(
                "length",
                "Number of Stages",
                AttributeKind::IntRange { min: 1, max: 64 },
                AttributeValue::Int(8),
            ),
            AttributeDef::new(
                "parallel",
                "Parallel Load",
                AttributeKind::Bool,
                AttributeValue::Bool(true),
            ),
            AttributeDef::new(
                StandardAttrs::TRIGGER,
                "Trigger",
                AttributeKind::Option(vec!["rising".to_string(), "falling".to_string()]),
                AttributeValue::Option("rising".to_string()),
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
                AttributeKind::Option(vec!["logisim_evolution".to_string(), "classic".to_string()]),
                AttributeValue::Option("logisim_evolution".to_string()),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let len = attrs.get_int("length", 8).clamp(1, 64);
        if attrs.get_str(StandardAttrs::APPEARANCE, "logisim_evolution") == "classic" {
            let par = attrs.get_bool("parallel", true);
            Bounds::new(0, -20, if par { 20 + 10 * len } else { 30 }, 40)
        } else {
            Bounds::new(0, 0, 120, 80 + 20 * len)
        }
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let w = attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let len = attrs.get_int("length", 8).clamp(1, 64) as usize;
        let par = attrs.get_bool("parallel", true);
        let classic = attrs.get_str(StandardAttrs::APPEARANCE, "logisim_evolution") == "classic";
        let bds = self.offset_bounds(attrs);
        let n_ports = if !par {
            5
        } else if classic {
            6 + 2 * len
        } else {
            6 + 2 * len - 1
        };
        let mut ps = vec![Port::input(0, 0, w); n_ports];
        if classic {
            ps[0] = Port::input(0, 0, w);     // IN
            ps[1] = Port::input(0, -10, 1);   // SH
            ps[2] = Port::input(0, 10, 1);    // CK
            ps[3] = Port::input(10, 20, 1);   // CLR
            ps[4] = Port::output(bds.width, 0, w); // OUT
            if par {
                ps[5] = Port::input(10, -20, 1); // LD
                for i in 0..len {
                    ps[6 + 2 * i] = Port::input(20 + 10 * i as i32, -20, w);
                    ps[6 + 2 * i + 1] = Port::output(20 + 10 * i as i32, 20, w);
                }
            }
        } else {
            ps[0] = Port::input(0, 80, w);
            ps[1] = Port::input(0, 40, 1);
            ps[2] = Port::input(0, 50, 1);
            ps[3] = Port::input(0, 20, 1);
            ps[4] = Port::output(120, 70 + len as i32 * 20, w);
            if par {
                ps[5] = Port::input(0, 30, 1);
                for i in 0..len {
                    ps[6 + 2 * i] = Port::input(0, 90 + i as i32 * 20, w);
                    if i + 1 < len {
                        ps[6 + 2 * i + 1] = Port::output(120, 90 + i as i32 * 20, w);
                    }
                }
            }
        }
        ps
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let w = state.attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let len = state.attrs.get_int("length", 8).clamp(1, 64) as usize;
        let par = state.attrs.get_bool("parallel", true);
        let classic = state.attrs.get_str(StandardAttrs::APPEARANCE, "logisim_evolution") == "classic";
        let trigger = state.attrs.get_str(StandardAttrs::TRIGGER, "rising").to_string();

        let in_v = state.get_port_value(0);
        let sh = state.get_port_value(1);
        let clk = state.get_port_value(2);
        let clr = state.get_port_value(3);
        let ld = if par { state.get_port_value(5) } else { Value::FALSE };
        let mut par_ins = Vec::new();
        if par {
            for i in 0..len {
                par_ins.push(state.get_port_value(6 + 2 * i));
            }
        }

        let stages = {
            let st = state.get_or_init_data(|| ShiftRegState {
                clk: ClockTracker::default(),
                stages: vec![Value::create_known(w, 0); len],
            });
            if st.stages.len() != len {
                st.stages.resize(len, Value::create_known(w, 0));
            }

            let triggered = st.clk.check(clk, &trigger);
            if clr == Value::TRUE {
                st.stages.fill(Value::create_known(w, 0));
            } else if triggered {
                if par && ld == Value::TRUE {
                    for i in 0..len {
                        st.stages[len - 1 - i] = par_ins[i];
                    }
                } else if sh != Value::FALSE {
                    for i in 0..len - 1 {
                        st.stages[i] = st.stages[i + 1];
                    }
                    st.stages[len - 1] = in_v;
                }
            }
            st.stages.clone()
        };

        state.set_port(4, stages[0], 4);
        if par {
            let out_count = if classic { len } else { len.saturating_sub(1) };
            for i in 0..out_count {
                state.set_port(6 + 2 * i + 1, stages[len - 1 - i], 4);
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
            y: ctx.location.y as f32 + bds.y as f32 + 12.0,
            text: "SR".to_string(),
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

// ============================================================================
// 5. Random (Xoshiro256++ + SplitMix64)
// ============================================================================

#[derive(Clone, Debug)]
struct XoshiroState {
    clk: ClockTracker,
    s: [u64; 4],
    cur_val: u64,
}
impl_component_state!(XoshiroState);

impl XoshiroState {
    fn from_seed(seed: i32) -> Self {
        let mut x = seed as i64 as u64;
        if x == 0 {
            x = 0x5A17_C0DE_1234_5678;
        }
        let mut next_sm = || {
            x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = x;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        let s = [next_sm(), next_sm(), next_sm(), next_sm()];
        let mut r = Self {
            clk: ClockTracker::default(),
            s,
            cur_val: 0,
        };
        r.step();
        r
    }

    fn step(&mut self) {
        let res = self.s[0]
            .wrapping_add(self.s[3])
            .rotate_left(23)
            .wrapping_add(self.s[0]);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        self.cur_val = res;
    }
}

#[derive(Debug, Default)]
pub struct RandomFactory;

impl ComponentFactory for RandomFactory {
    fn library_id(&self) -> &'static str {
        "Memory"
    }

    fn name(&self) -> &'static str {
        "Random"
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                StandardAttrs::WIDTH,
                "Data Bits",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::create(8)),
            ),
            AttributeDef::new(
                "seed",
                "Seed",
                AttributeKind::Int,
                AttributeValue::Int(0),
            ),
            AttributeDef::new(
                StandardAttrs::TRIGGER,
                "Trigger",
                AttributeKind::Option(vec!["rising".to_string(), "falling".to_string()]),
                AttributeValue::Option("rising".to_string()),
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
                AttributeKind::Option(vec!["logisim_evolution".to_string(), "classic".to_string()]),
                AttributeValue::Option("logisim_evolution".to_string()),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        if attrs.get_str(StandardAttrs::APPEARANCE, "logisim_evolution") == "classic" {
            Bounds::new(0, 0, 40, 40)
        } else {
            Bounds::new(0, 0, 80, 90)
        }
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let w = attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(8));
        if attrs.get_str(StandardAttrs::APPEARANCE, "logisim_evolution") == "classic" {
            vec![
                Port::output(40, 20, w),
                Port::input(10, 40, 1),
                Port::input(0, 30, 1),
                Port::input(30, 40, 1),
            ]
        } else {
            vec![
                Port::output(80, 80, w),
                Port::input(0, 50, 1),
                Port::input(0, 40, 1),
                Port::input(0, 30, 1),
            ]
        }
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let w = state.attrs.get_width(StandardAttrs::WIDTH, BitWidth::create(8));
        let seed = state.attrs.get_int("seed", 0);
        let trigger = state.attrs.get_str(StandardAttrs::TRIGGER, "rising").to_string();
        let clk = state.get_port_value(1);
        let nxt = state.get_port_value(2);
        let rst = state.get_port_value(3);

        let cur_val = {
            let st = state.get_or_init_data(|| XoshiroState::from_seed(seed));
            let triggered = st.clk.check(clk, &trigger);
            if rst == Value::TRUE {
                let clk_keep = st.clk.clone();
                *st = XoshiroState::from_seed(seed);
                st.clk = clk_keep;
            } else if triggered && nxt != Value::FALSE {
                st.step();
            }
            st.cur_val
        };
        state.set_port(0, Value::create_known(w, cur_val), 8);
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
        let val = ctx
            .state
            .and_then(|s| s.as_any().downcast_ref::<XoshiroState>())
            .map(|r| format!("{:x}", r.cur_val & 0xffff))
            .unwrap_or_else(|| "RNG".to_string());
        cmds.push(ShapeCmd::Text {
            x: ctx.location.x as f32 + bds.x as f32 + bds.width as f32 * 0.5,
            y: ctx.location.y as f32 + bds.y as f32 + bds.height as f32 * 0.5,
            text: val,
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

// ============================================================================
// 6. ROM / RAM / DualRAM Appearance & State Helpers
// ============================================================================

#[derive(Clone, Debug)]
pub struct RamRuntimeState {
    pub contents: MemContents,
    clk_a: ClockTracker,
    clk_b: ClockTracker,
    current_addr: u64,
    current_addr_b: u64,
}
impl_component_state!(RamRuntimeState);

fn ram_classic(attrs: &AttributeSet) -> bool {
    attrs.get_str(StandardAttrs::APPEARANCE, "logisim_evolution") == "classic"
}

fn ram_sep(attrs: &AttributeSet) -> bool {
    let db = attrs.get_str("databus", "bibus");
    db == "bibus" || db == "bibusControlled"
}

fn ram_sync(attrs: &AttributeSet) -> bool {
    matches!(attrs.get_str(StandardAttrs::TRIGGER, "rising"), "rising" | "falling")
}

fn ram_line_count(attrs: &AttributeSet) -> usize {
    if !attrs.contains("enables") || attrs.get_str("enables", "byte") == "line" {
        match attrs.get_str("line", "single") {
            "dual" => 2,
            "quad" => 4,
            "octo" => 8,
            _ => 1,
        }
    } else {
        1
    }
}

fn ram_nr_data_out(attrs: &AttributeSet, dual: bool) -> usize {
    ram_line_count(attrs) * if dual { 2 } else { 1 }
}

fn ram_nr_data_in(attrs: &AttributeSet, dual: bool) -> usize {
    if !ram_sep(attrs) { 0 } else { ram_nr_data_out(attrs, dual) }
}

fn ram_nr_oe(attrs: &AttributeSet, dual: bool) -> usize {
    if !attrs.contains("enables") {
        return 0;
    }
    if !ram_sep(attrs) || attrs.get_str("enables", "byte") == "byte" {
        if dual { 2 } else { 1 }
    } else {
        0
    }
}

fn ram_nr_we(attrs: &AttributeSet, dual: bool) -> usize {
    if !attrs.contains("enables") { 0 } else if dual { 2 } else { 1 }
}

fn ram_nr_clk(attrs: &AttributeSet, dual: bool) -> usize {
    if !attrs.contains("enables") {
        return 0;
    }
    let async_mode = !ram_sync(attrs);
    if async_mode && attrs.get_str("enables", "byte") == "byte" {
        0
    } else if dual {
        2
    } else {
        1
    }
}

fn ram_nr_le(attrs: &AttributeSet, dual: bool) -> usize {
    if !attrs.contains("enables") || attrs.get_str("enables", "byte") != "line" {
        return 0;
    }
    let base = match attrs.get_str("line", "single") {
        "dual" => 2,
        "quad" => 4,
        "octo" => 8,
        _ => 0,
    };
    base * if dual { 2 } else { 1 }
}

fn ram_nr_be(attrs: &AttributeSet, dual: bool) -> usize {
    if !attrs.contains("enables") {
        return 0;
    }
    let async_mode = !ram_sync(attrs);
    if attrs.get_str("enables", "byte") == "byte"
        && attrs.get_str("byteenables", "NobyteEnables") == "byteEnables"
        && !async_mode
    {
        let bits = attrs.get_width("dataWidth", BitWidth::create(8)).width() as usize;
        if bits < 9 {
            0
        } else {
            ((bits + 7) >> 3) * if dual { 2 } else { 1 }
        }
    } else {
        0
    }
}

fn ram_nr_clr(attrs: &AttributeSet) -> usize {
    if attrs.get_bool("clearpin", false) { 1 } else { 0 }
}

fn ram_control_height(attrs: &AttributeSet, dual: bool) -> i32 {
    let mut r = 60i32;
    let div = if dual { 2 } else { 1 };
    if attrs.contains("enables") && attrs.get_str("enables", "byte") == "line" {
        if !ram_classic(attrs) {
            r += 30;
        }
        r += (ram_nr_le(attrs, dual) / div) as i32 * 10;
    } else if attrs.contains(StandardAttrs::TRIGGER) {
        let async_mode = !ram_sync(attrs);
        r += 20;
        if !async_mode {
            r += 10;
        }
        if dual {
            r += (ram_nr_le(attrs, true) / 2) as i32 * 10;
        }
        r += (ram_nr_be(attrs, dual) / div) as i32 * 10;
    }
    if dual { r * 2 } else { r }
}

fn ram_extra_height_dual(attrs: &AttributeSet) -> i32 {
    let ports_len = (ram_nr_le(attrs, true) as i32 + 1) * 10;
    if ram_classic(attrs) {
        ports_len.max(70)
    } else {
        let dw = attrs.get_width("dataWidth", BitWidth::create(8)).width() as i32;
        (dw.min(8) * 40).max(ports_len)
    }
}

fn dual_classic_port_b_offset(attrs: &AttributeSet) -> i32 {
    let total = ram_control_height(attrs, true) + ram_extra_height_dual(attrs);
    let raw = total / 2;
    ((raw + 5) / 10) * 10
}

fn ram_bounds(attrs: &AttributeSet, dual: bool, is_rom: bool) -> Bounds {
    let symbol_w = 200i32;
    let dw = attrs.get_width("dataWidth", BitWidth::create(8)).width() as i32;
    if is_rom {
        return if ram_classic(attrs) {
            Bounds::new(0, 0, symbol_w + 40, 140)
        } else {
            Bounds::new(
                0,
                0,
                symbol_w + 40,
                ram_control_height(attrs, false) + 20 * dw.min(8),
            )
        };
    }
    let xoffset = if ram_sep(attrs) { 40 } else { 50 };
    if dual {
        let w_off = if ram_classic(attrs) { 40 } else { xoffset };
        Bounds::new(
            0,
            0,
            symbol_w + w_off,
            ram_control_height(attrs, true) + ram_extra_height_dual(attrs),
        )
    } else if ram_classic(attrs) {
        let len = ((ram_nr_le(attrs, false) as i32 + 1) * 10).max(64);
        Bounds::new(0, 0, symbol_w + 40, ram_control_height(attrs, false) + len)
    } else {
        let dbh = (dw * 20).min(160);
        let len = dbh.max((ram_nr_le(attrs, false) as i32 + 1) * 10);
        Bounds::new(0, 0, symbol_w + xoffset, ram_control_height(attrs, false) + len)
    }
}

fn ram_ports(attrs: &AttributeSet, dual: bool, is_rom: bool) -> Vec<Port> {
    let bds = ram_bounds(attrs, dual, is_rom);
    let aw = attrs.get_width("addrWidth", BitWidth::create(8));
    let dw = attrs.get_width("dataWidth", BitWidth::create(8));
    let sep = ram_sep(attrs);
    let classic = ram_classic(attrs);
    let ctrl_h = ram_control_height(attrs, dual);
    let use_line = attrs.contains("enables") && attrs.get_str("enables", "byte") == "line";
    let b_off = if dual { dual_classic_port_b_offset(attrs) } else { 0 };

    let nr_addr = if dual { 2 } else { 1 };
    let nr_din = ram_nr_data_in(attrs, dual);
    let nr_dout = ram_nr_data_out(attrs, dual);
    let nr_oe = ram_nr_oe(attrs, dual);
    let nr_we = ram_nr_we(attrs, dual);
    let nr_clk = ram_nr_clk(attrs, dual);
    let nr_le = ram_nr_le(attrs, dual);
    let nr_be = ram_nr_be(attrs, dual);
    let nr_clr = ram_nr_clr(attrs);

    let mut ps = Vec::with_capacity(
        nr_addr + nr_din + nr_dout + nr_oe + nr_we + nr_clk + nr_le + nr_be + nr_clr,
    );

    // 1. Address ports
    for i in 0..nr_addr {
        let y = if !dual {
            10
        } else if !classic {
            if i == 0 { 20 } else { 20 + ctrl_h / 2 - 10 }
        } else if i == 0 {
            10
        } else {
            10 + b_off
        };
        ps.push(Port::input(0, y, aw));
    }

    // 2. Data Out ports
    for i in 0..nr_dout {
        let ypos = if !dual {
            let mut y = ctrl_h;
            if !classic && dw.width() == 1 {
                y += 10;
            }
            y + i as i32 * 10
        } else {
            let split = nr_dout / 2;
            let mut y = if classic { ctrl_h / 2 } else { ctrl_h };
            if !classic && dw.width() == 1 {
                y += 10;
            }
            y += (i % split) as i32 * 10;
            if i >= split {
                y += if classic { b_off } else { (dw.width().min(8) as i32) * 20 };
            }
            y
        };
        if !sep && attrs.contains("enables") {
            ps.push(Port::inout(bds.width, ypos, dw));
        } else {
            ps.push(Port::output(bds.width, ypos, dw));
        }
    }

    // 3. Data In ports
    for i in 0..nr_din {
        let ypos = if !dual {
            let mut y = ctrl_h;
            if !classic && dw.width() == 1 {
                y += 10;
            }
            y + i as i32 * 10
        } else {
            let split = nr_din / 2;
            let mut y = if classic { ctrl_h / 2 } else { ctrl_h };
            if !classic && dw.width() == 1 {
                y += 10;
            }
            y += (i % split) as i32 * 10;
            if i >= split {
                y += if classic { b_off } else { (dw.width().min(8) as i32) * 20 };
            }
            y
        };
        ps.push(Port::input(0, ypos, dw));
    }

    // 4. OE ports
    for i in 0..nr_oe {
        let mut y = if dual {
            if classic {
                if use_line { 20 } else { 60 }
            } else {
                70
            }
        } else if use_line && classic {
            20
        } else {
            60
        };
        if dual && i >= nr_oe / 2 {
            if !classic {
                y += ctrl_h / 2 - 10;
            } else {
                y = b_off + 60;
            }
        }
        ps.push(Port::input(0, y, 1));
    }

    // 5. WE ports
    for i in 0..nr_we {
        let mut y = if dual {
            if classic {
                if use_line { 30 } else { 50 }
            } else {
                60
            }
        } else if use_line && classic {
            30
        } else {
            50
        };
        if dual && i >= nr_we / 2 {
            if !classic {
                y += ctrl_h / 2 - 10;
            } else {
                y += b_off;
            }
        }
        ps.push(Port::input(0, y, 1));
    }

    // 6. CLK ports
    for i in 0..nr_clk {
        let mut y = if !dual {
            let mut v = if use_line && classic { 40 } else { 70 };
            v += nr_le as i32 * 10 + nr_be as i32 * 10;
            v
        } else {
            let split = nr_clk / 2;
            let mut v = if !classic {
                80 + (nr_le / 2) as i32 * 10 + (nr_be / 2) as i32 * 10
            } else if use_line {
                40 + (nr_le as i32 * 5) + (nr_be as i32 * 5)
            } else {
                70
            };
            if i >= split {
                v += if !classic { ctrl_h / 2 - 10 } else { b_off };
            }
            v
        };
        let _ = &mut y;
        ps.push(Port::input(0, y, 1));
    }

    // 7. LE ports
    for i in 0..nr_le {
        let mut y = if !dual {
            (if use_line && classic { 40 } else { 70 }) + i as i32 * 10
        } else {
            let split = nr_le / 2;
            let mut v = if classic && use_line { 40 } else { 80 };
            if split > 0 {
                v += (i % split) as i32 * 10;
            }
            if i >= split {
                if !classic {
                    v += ctrl_h / 2 - 10;
                } else if use_line {
                    v += b_off;
                }
            }
            v
        };
        let _ = &mut y;
        ps.push(Port::input(0, y, 1));
    }

    // 8. BE ports
    for i in 0..nr_be {
        let y = if !dual {
            70 + (nr_be - i - 1) as i32 * 10
        } else {
            let split = nr_be / 2;
            let rel = i % split;
            let le_off = (nr_le / 2) as i32 * 10;
            let mut v = 80 + le_off + (split - rel - 1) as i32 * 10;
            if i >= split {
                if !classic {
                    v += ctrl_h / 2 - 10;
                } else {
                    v += b_off;
                }
            }
            v
        };
        ps.push(Port::input(0, y, 1));
    }

    // 9. CLR port
    if nr_clr > 0 {
        ps.push(Port::input(40, 0, 1));
    }

    ps
}

// Port index lookup matching RamAppearance & DualRamAppearance order
fn mem_port_offsets(attrs: &AttributeSet, dual: bool) -> (usize, usize, usize, usize, usize, usize, usize, usize) {
    let n_addr = if dual { 2 } else { 1 };
    let n_dout = ram_nr_data_out(attrs, dual);
    let n_din = ram_nr_data_in(attrs, dual);
    let n_oe = ram_nr_oe(attrs, dual);
    let n_we = ram_nr_we(attrs, dual);
    let n_clk = ram_nr_clk(attrs, dual);
    let n_le = ram_nr_le(attrs, dual);
    let n_be = ram_nr_be(attrs, dual);

    let dout = n_addr;
    let din = dout + n_dout;
    let oe = din + n_din;
    let we = oe + n_oe;
    let clk = we + n_we;
    let le = clk + n_clk;
    let be = le + n_le;
    let clr = be + n_be;
    (dout, din, oe, we, clk, le, be, clr)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoryKind {
    Ram,
    DualRam,
    Rom,
}

#[derive(Debug)]
pub struct MemoryFactory {
    pub kind: MemoryKind,
}

impl ComponentFactory for MemoryFactory {
    fn library_id(&self) -> &'static str {
        "Memory"
    }

    fn name(&self) -> &'static str {
        match self.kind {
            MemoryKind::Ram => "RAM",
            MemoryKind::DualRam => "DualRAM",
            MemoryKind::Rom => "ROM",
        }
    }

    fn special_kind(&self) -> ComponentSpecialKind {
        match self.kind {
            MemoryKind::Ram => ComponentSpecialKind::Ram,
            MemoryKind::DualRam => ComponentSpecialKind::DualRam,
            MemoryKind::Rom => ComponentSpecialKind::Rom,
        }
    }

    fn default_attributes(&self) -> AttributeSet {
        match self.kind {
            MemoryKind::Rom => AttributeSet::new(vec![
                AttributeDef::new(
                    "addrWidth",
                    "Address Bit Width",
                    AttributeKind::BitWidth { min: 2, max: 24 },
                    AttributeValue::BitWidth(BitWidth::create(8)),
                ),
                AttributeDef::new(
                    "dataWidth",
                    "Data Bit Width",
                    AttributeKind::BitWidth { min: 1, max: 64 },
                    AttributeValue::BitWidth(BitWidth::create(8)),
                ),
                AttributeDef::new(
                    "line",
                    "Data Line Size",
                    AttributeKind::Option(vec![
                        "single".to_string(),
                        "dual".to_string(),
                        "quad".to_string(),
                        "octo".to_string(),
                    ]),
                    AttributeValue::Option("single".to_string()),
                ),
                AttributeDef::new(
                    "misaligned",
                    "Allow Misaligned",
                    AttributeKind::Bool,
                    AttributeValue::Bool(false),
                ),
                AttributeDef::new(
                    "contents",
                    "Contents",
                    AttributeKind::MemContents,
                    AttributeValue::MemContents(MemContents::new(8, 8, false)),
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
                    AttributeKind::Option(vec!["logisim_evolution".to_string(), "classic".to_string()]),
                    AttributeValue::Option("logisim_evolution".to_string()),
                ),
            ]),
            MemoryKind::Ram | MemoryKind::DualRam => AttributeSet::new(vec![
                AttributeDef::new(
                    "addrWidth",
                    "Address Bit Width",
                    AttributeKind::BitWidth { min: 2, max: 24 },
                    AttributeValue::BitWidth(BitWidth::create(8)),
                ),
                AttributeDef::new(
                    "dataWidth",
                    "Data Bit Width",
                    AttributeKind::BitWidth { min: 1, max: 64 },
                    AttributeValue::BitWidth(BitWidth::create(8)),
                ),
                AttributeDef::new(
                    StandardAttrs::TRIGGER,
                    "Trigger",
                    AttributeKind::Option(vec![
                        "rising".to_string(),
                        "falling".to_string(),
                        "high".to_string(),
                        "low".to_string(),
                    ]),
                    AttributeValue::Option("rising".to_string()),
                ),
                AttributeDef::new(
                    "databus",
                    "Data Interface",
                    AttributeKind::Option(vec![
                        "bidir".to_string(),
                        "bibus".to_string(),
                        "bibusControlled".to_string(),
                    ]),
                    AttributeValue::Option("bibus".to_string()),
                ),
                AttributeDef::new(
                    "byteenables",
                    "Byte Enables",
                    AttributeKind::Option(vec![
                        "NobyteEnables".to_string(),
                        "byteEnables".to_string(),
                    ]),
                    AttributeValue::Option("NobyteEnables".to_string()),
                ),
                AttributeDef::new(
                    "asyncread",
                    "Asynchronous Read",
                    AttributeKind::Bool,
                    AttributeValue::Bool(false),
                ),
                AttributeDef::new(
                    "readbehav",
                    "Read Behavior",
                    AttributeKind::Option(vec!["raw".to_string(), "war".to_string()]),
                    AttributeValue::Option("raw".to_string()),
                ),
                AttributeDef::new(
                    "clearpin",
                    "Clear Pin",
                    AttributeKind::Bool,
                    AttributeValue::Bool(false),
                ),
                AttributeDef::new(
                    "line",
                    "Data Line Size",
                    AttributeKind::Option(vec![
                        "single".to_string(),
                        "dual".to_string(),
                        "quad".to_string(),
                        "octo".to_string(),
                    ]),
                    AttributeValue::Option("single".to_string()),
                ),
                AttributeDef::new(
                    "misaligned",
                    "Allow Misaligned",
                    AttributeKind::Bool,
                    AttributeValue::Bool(false),
                ),
                AttributeDef::new(
                    "enables",
                    "Enables",
                    AttributeKind::Option(vec!["byte".to_string(), "line".to_string()]),
                    AttributeValue::Option("byte".to_string()),
                ),
                AttributeDef::new(
                    "type",
                    "Type",
                    AttributeKind::Option(vec!["volatile".to_string(), "nonvolatile".to_string()]),
                    AttributeValue::Option("volatile".to_string()),
                ),
                AttributeDef::new(
                    "contents",
                    "Contents",
                    AttributeKind::MemContents,
                    AttributeValue::MemContents(MemContents::new(8, 8, false)),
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
                    AttributeKind::Option(vec!["logisim_evolution".to_string(), "classic".to_string()]),
                    AttributeValue::Option("logisim_evolution".to_string()),
                ),
            ]),
        }
    }

    fn configure(&self, attrs: &mut AttributeSet, changed: Option<&str>) {
        if matches!(changed, Some("addrWidth") | Some("dataWidth")) {
            let aw = attrs.get_width("addrWidth", BitWidth::create(8)).width();
            let dw = attrs.get_width("dataWidth", BitWidth::create(8)).width();
            if let Some(AttributeValue::MemContents(mc)) = attrs.get_mut("contents") {
                mc.set_dimensions(aw, dw);
            }
        }
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        ram_bounds(
            attrs,
            self.kind == MemoryKind::DualRam,
            self.kind == MemoryKind::Rom,
        )
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        ram_ports(
            attrs,
            self.kind == MemoryKind::DualRam,
            self.kind == MemoryKind::Rom,
        )
    }

    fn propagate(&self, state: &mut InstanceState<'_>) {
        let aw = state.attrs.get_width("addrWidth", BitWidth::create(8)).width();
        let dw = state.attrs.get_width("dataWidth", BitWidth::create(8));
        let initial_mc = match state.attrs.get("contents") {
            Some(AttributeValue::MemContents(m)) => {
                let mut clone = m.clone();
                clone.set_dimensions(aw, dw.width());
                clone
            }
            _ => MemContents::new(aw, dw.width(), false),
        };

        if self.kind == MemoryKind::Rom {
            let lines = ram_line_count(state.attrs);
            let allow_misaligned = state.attrs.get_bool("misaligned", false);
            let addr_v = state.get_port_value(0);
            let (dout_base, ..) = mem_port_offsets(state.attrs, false);
            if !addr_v.is_fully_defined() {
                let out = if addr_v.is_error_value() {
                    Value::create_error(dw)
                } else {
                    Value::create_unknown(dw)
                };
                for i in 0..lines {
                    state.set_port(dout_base + i, out, 10);
                }
                return;
            }
            let addr = addr_v.to_u64().unwrap_or(0);
            let misalign = (addr as usize % lines) != 0 && !allow_misaligned;
            for i in 0..lines {
                if misalign {
                    state.set_port(dout_base + i, Value::create_error(dw), 10);
                } else {
                    let v = initial_mc.get((addr as usize) + i);
                    state.set_port(dout_base + i, Value::create_known(dw, v), 10);
                }
            }
            return;
        }

        let dual = self.kind == MemoryKind::DualRam;
        let attrs = state.attrs.clone();
        let (dout_off, din_off, oe_off, we_off, clk_off, le_off, be_off, clr_off) =
            mem_port_offsets(&attrs, dual);
        let nr_clr = ram_nr_clr(&attrs);
        let nr_oe = ram_nr_oe(&attrs, dual);
        let nr_we = ram_nr_we(&attrs, dual);
        let nr_clk = ram_nr_clk(&attrs, dual);
        let nr_le = ram_nr_le(&attrs, dual);
        let nr_be = ram_nr_be(&attrs, dual);
        let sep = ram_sep(&attrs);
        let use_line = attrs.get_str("enables", "byte") == "line";
        let trigger = attrs.get_str(StandardAttrs::TRIGGER, "rising").to_string();
        let async_read = !ram_sync(&attrs) || attrs.get_bool("asyncread", false);
        let raw_mode = attrs.get_str("readbehav", "raw") == "raw";
        let allow_misaligned = attrs.get_bool("misaligned", false);

        // Read all port values upfront before borrowing `st`
        let clr_val = if nr_clr > 0 { state.get_port_value(clr_off) } else { Value::FALSE };
        let ports_count = if dual { 2 } else { 1 };
        let mut addrs = Vec::with_capacity(ports_count);
        let mut oe_vals = Vec::with_capacity(ports_count);
        let mut we_vals = Vec::with_capacity(ports_count);
        let mut clk_vals = Vec::with_capacity(ports_count);
        let lines_per_port = ram_line_count(&attrs);
        let mut din_vals = Vec::with_capacity(ports_count * lines_per_port);
        let mut le_vals = Vec::with_capacity(nr_le);
        let mut be_vals = Vec::with_capacity(nr_be);

        for p in 0..ports_count {
            addrs.push(state.get_port_value(p));
            oe_vals.push(if nr_oe > p { state.get_port_value(oe_off + p) } else { Value::TRUE });
            we_vals.push(if nr_we > p { state.get_port_value(we_off + p) } else { Value::FALSE });
            clk_vals.push(if nr_clk > p { state.get_port_value(clk_off + p) } else { Value::FALSE });
        }
        for i in 0..(ports_count * lines_per_port) {
            let idx = if sep { din_off + i } else { dout_off + i };
            din_vals.push(state.get_port_value(idx));
        }
        for i in 0..nr_le {
            le_vals.push(state.get_port_value(le_off + i));
        }
        for i in 0..nr_be {
            be_vals.push(state.get_port_value(be_off + i));
        }

        let st = state.get_or_init_data(|| RamRuntimeState {
            contents: initial_mc,
            clk_a: ClockTracker::default(),
            clk_b: ClockTracker::default(),
            current_addr: 0,
            current_addr_b: 0,
        });

        if clr_val == Value::TRUE {
            st.contents.clear();
            let zero_or_z = if sep { Value::create_known(dw, 0) } else { Value::create_unknown(dw) };
            for i in 0..(ports_count * lines_per_port) {
                state.set_port(dout_off + i, zero_or_z, 10);
            }
            return;
        }

        let mut outputs: Vec<(usize, Value)> = Vec::new();

        for p in 0..ports_count {
            let addr_v = addrs[p];
            let good_addr = addr_v.is_fully_defined();
            let addr = if good_addr { addr_v.to_u64().unwrap_or(0) } else { 0 };
            if good_addr {
                if p == 0 {
                    st.current_addr = addr;
                } else {
                    st.current_addr_b = addr;
                }
            }
            let edge = if nr_clk > p {
                if p == 0 {
                    st.clk_a.check(clk_vals[p], &trigger)
                } else {
                    st.clk_b.check(clk_vals[p], &trigger)
                }
            } else {
                false
            };

            if use_line {
                let misalign = (addr as usize % lines_per_port) != 0 && !allow_misaligned;
                let write_en = edge && we_vals[p] == Value::TRUE;
                if write_en && good_addr && !misalign {
                    for i in 0..lines_per_port {
                        let le_idx = p * lines_per_port + i;
                        if lines_per_port > 1 && le_vals.get(le_idx).copied() != Some(Value::TRUE) {
                            continue;
                        }
                        let dv = din_vals[p * lines_per_port + i].value_bits();
                        st.contents.set((addr as usize) + i, dv);
                    }
                }
                let out_en = sep || oe_vals[p] != Value::FALSE;
                for i in 0..lines_per_port {
                    let v = if out_en && good_addr && !misalign {
                        Value::create_known(dw, st.contents.get((addr as usize) + i))
                    } else if out_en && (addr_v.is_error_value() || (good_addr && misalign)) {
                        Value::create_error(dw)
                    } else {
                        Value::create_unknown(dw)
                    };
                    outputs.push((dout_off + p * lines_per_port + i, v));
                }
            } else {
                let old_val = if good_addr { st.contents.get(addr as usize) } else { 0 };
                let mut new_val = old_val;
                let async_trig = trigger == "high" || trigger == "low";
                let we_async = (trigger == "high" && we_vals[p] == Value::TRUE)
                    || (trigger == "low" && we_vals[p] == Value::FALSE);
                let we_trig = (async_trig && we_async) || (edge && we_vals[p] == Value::TRUE);
                if good_addr && we_trig {
                    let dv = din_vals[p].value_bits();
                    let be_per = nr_be / ports_count;
                    if be_per == 0 {
                        new_val = dv;
                    } else {
                        for b in 0..be_per {
                            let m = 0xFFu64 << (b * 8);
                            if be_vals.get(p * be_per + b).copied() == Some(Value::TRUE) {
                                new_val = (new_val & !m) | (dv & m);
                            }
                        }
                    }
                    st.contents.set(addr as usize, new_val);
                }

                let oe_off_state = oe_vals[p] == Value::FALSE;
                let controlled_out = attrs.get_str("databus", "bibus") == "bibusControlled";
                if oe_off_state {
                    if !sep || controlled_out {
                        outputs.push((dout_off + p, Value::create_unknown(dw)));
                    }
                } else if addr_v.is_error_value() {
                    outputs.push((dout_off + p, Value::create_error(dw)));
                } else if !good_addr {
                    outputs.push((dout_off + p, Value::create_unknown(dw)));
                } else if async_read || async_trig {
                    outputs.push((dout_off + p, Value::create_known(dw, new_val)));
                } else if edge {
                    let chosen = if raw_mode { new_val } else { old_val };
                    outputs.push((dout_off + p, Value::create_known(dw, chosen)));
                }
            }
        }

        for (port_idx, val) in outputs {
            state.set_port(port_idx, val, 10);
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
        let aw = ctx.attrs.get_width("addrWidth", BitWidth::create(8)).width();
        let dw = ctx.attrs.get_width("dataWidth", BitWidth::create(8)).width();
        let title = format!("{} {}×{}", self.name(), 1usize << aw.min(20), dw);
        cmds.push(ShapeCmd::Text {
            x: x + bds.width as f32 * 0.5,
            y: y + 14.0,
            text: title,
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }

    fn mem_contents<'a>(
        &self,
        attrs: &'a AttributeSet,
        state: Option<&'a dyn logisim_core::ComponentState>,
    ) -> Option<&'a MemContents> {
        if self.kind != MemoryKind::Rom {
            if let Some(ram_st) = state.and_then(|s| s.as_any().downcast_ref::<RamRuntimeState>()) {
                return Some(&ram_st.contents);
            }
        }
        match attrs.get("contents") {
            Some(AttributeValue::MemContents(m)) => Some(m),
            _ => None,
        }
    }

    fn mem_contents_mut<'a>(
        &self,
        attrs: &'a mut AttributeSet,
        state: Option<&'a mut dyn logisim_core::ComponentState>,
    ) -> Option<&'a mut MemContents> {
        if self.kind != MemoryKind::Rom {
            if let Some(ram_st) = state.and_then(|s| s.as_any_mut().downcast_mut::<RamRuntimeState>()) {
                return Some(&mut ram_st.contents);
            }
        }
        match attrs.get_mut("contents") {
            Some(AttributeValue::MemContents(m)) => Some(m),
            _ => None,
        }
    }
}

pub fn register_memory_library(reg: &mut FactoryRegistry) {
    for kind in [FlipFlopKind::D, FlipFlopKind::T, FlipFlopKind::Jk, FlipFlopKind::Sr] {
        reg.register(Arc::new(FlipFlopFactory { kind }));
    }
    reg.register(Arc::new(RegisterFactory));
    reg.register(Arc::new(CounterFactory));
    reg.register(Arc::new(ShiftRegisterFactory));
    reg.register(Arc::new(RandomFactory));
    reg.register(Arc::new(MemoryFactory { kind: MemoryKind::Ram }));
    reg.register(Arc::new(MemoryFactory { kind: MemoryKind::Rom }));
    reg.register(Arc::new(MemoryFactory { kind: MemoryKind::DualRam }));
}
