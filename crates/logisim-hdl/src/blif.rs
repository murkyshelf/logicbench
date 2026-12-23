use logisim_core::{
    impl_component_state, ComponentFactory, ComponentSpecialKind, InstanceState, PaintContext,
    Port, ShapeCmd,
};
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, BitWidth, Bounds, Color, FontSpec,
    FontStyle, StandardAttrs, Value,
};
use std::collections::{BTreeMap, HashMap};

/// 4-value logic byte levels matching `com.cburch.logisim.std.hdl.DenseLogicCircuit`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LogicLevel {
    None = 0,
    Low = 1,
    High = 2,
    Err = 3,
}

impl LogicLevel {
    pub fn from_value_bit(v: Value) -> Self {
        if v == Value::FALSE {
            Self::Low
        } else if v == Value::TRUE {
            Self::High
        } else if v == Value::UNKNOWN || v == Value::NIL {
            Self::None
        } else {
            Self::Err
        }
    }

    pub fn to_value_bit(self) -> Value {
        match self {
            Self::None => Value::UNKNOWN,
            Self::Low => Value::FALSE,
            Self::High => Value::TRUE,
            Self::Err => Value::ERROR,
        }
    }

    pub fn not(self) -> Self {
        match self {
            Self::Low => Self::High,
            Self::High => Self::Low,
            Self::None => Self::Err,
            Self::Err => Self::Err,
        }
    }

    pub fn combine(self, other: Self) -> Self {
        if self == Self::None {
            other
        } else if other == Self::None || self == other {
            self
        } else {
            Self::Err
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlifGateKind {
    Buf,
    Not,
    And,
    Or,
    Xor,
    Nand,
    Nor,
    Xnor,
    AndNot,
    OrNot,
    Mux,
    Tris,
    TrisI,
    PullUp,
    PullDown,
    Dff,
    DffSr,
    DLatch,
    Const(LogicLevel),
}

#[derive(Clone, Debug)]
pub struct BlifGate {
    pub kind: BlifGateKind,
    pub inputs: Vec<usize>, // net IDs
    pub output: usize,      // net ID
}

#[derive(Clone, Debug)]
pub struct BlifPortGroup {
    pub name: String,
    pub is_output: bool,
    pub net_ids: Vec<usize>, // bit 0..width-1
}

/// Parsed BLIF circuit and 4-value logic simulator (`BlifParser` + `DenseLogicCircuit`).
#[derive(Clone, Debug, Default)]
pub struct DenseLogicCircuit {
    pub model_name: String,
    pub net_names: HashMap<String, usize>,
    pub net_count: usize,
    pub ports: Vec<BlifPortGroup>,
    pub gates: Vec<BlifGate>,
    pub nets: Vec<LogicLevel>,
    pub dff_prev_clk: Vec<LogicLevel>,
    pub dff_q: Vec<LogicLevel>,
}

impl DenseLogicCircuit {
    pub fn parse(blif: &str) -> Result<Self, String> {
        let mut circuit = Self::default();
        let mut raw_lines = Vec::new();
        let mut acc = String::new();
        for line in blif.lines() {
            let code = match line.find('#') {
                Some(p) => &line[..p],
                None => line,
            }
            .trim();
            if code.is_empty() {
                continue;
            }
            if let Some(stripped) = code.strip_suffix('\\') {
                acc.push_str(stripped);
                acc.push(' ');
            } else {
                acc.push_str(code);
                raw_lines.push(std::mem::take(&mut acc));
            }
        }

        let mut in_names_target: Option<usize> = None;
        let mut raw_inputs = Vec::new();
        let mut raw_outputs = Vec::new();

        for line in raw_lines {
            let toks: Vec<&str> = line.split_whitespace().collect();
            if toks.is_empty() {
                continue;
            }
            if !toks[0].starts_with('.') {
                if let Some(target_net) = in_names_target.take() {
                    let level = match toks[0] {
                        "1" => LogicLevel::High,
                        "0" => LogicLevel::Low,
                        _ => LogicLevel::None,
                    };
                    circuit.gates.push(BlifGate {
                        kind: BlifGateKind::Const(level),
                        inputs: vec![],
                        output: target_net,
                    });
                }
                continue;
            }
            in_names_target = None;

            match toks[0] {
                ".model" => {
                    circuit.model_name = toks.get(1).unwrap_or(&"BLIF").to_string();
                }
                ".inputs" => {
                    for &t in &toks[1..] {
                        raw_inputs.push(t.to_string());
                        circuit.intern_net(t);
                    }
                }
                ".outputs" => {
                    for &t in &toks[1..] {
                        raw_outputs.push(t.to_string());
                        circuit.intern_net(t);
                    }
                }
                ".names" => {
                    if let Some(&out_name) = toks.last() {
                        let net = circuit.intern_net(out_name);
                        in_names_target = Some(net);
                    }
                }
                ".conn" => {
                    if toks.len() >= 3 {
                        let a = circuit.intern_net(toks[1]);
                        let y = circuit.intern_net(toks[2]);
                        circuit.gates.push(BlifGate {
                            kind: BlifGateKind::Buf,
                            inputs: vec![a],
                            output: y,
                        });
                    }
                }
                ".gate" | ".subckt" => {
                    if toks.len() >= 2 {
                        let gtype = toks[1];
                        let mut pins = HashMap::new();
                        for &kv in &toks[2..] {
                            if let Some((k, v)) = kv.split_once('=') {
                                pins.insert(k.to_string(), circuit.intern_net(v));
                            }
                        }
                        circuit.add_subckt(gtype, &pins)?;
                    }
                }
                ".end" => break,
                _ => {}
            }
        }

        // Handle any trailing `.names` constant with empty PLA body (means constant 0)
        if let Some(target_net) = in_names_target {
            circuit.gates.push(BlifGate {
                kind: BlifGateKind::Const(LogicLevel::Low),
                inputs: vec![],
                output: target_net,
            });
        }

        circuit.ports = group_blif_ports(&raw_inputs, false, &circuit.net_names);
        circuit
            .ports
            .extend(group_blif_ports(&raw_outputs, true, &circuit.net_names));
        circuit.nets = vec![LogicLevel::None; circuit.net_count];
        circuit.dff_prev_clk = vec![LogicLevel::Low; circuit.gates.len()];
        circuit.dff_q = vec![LogicLevel::Low; circuit.gates.len()];
        Ok(circuit)
    }

    fn intern_net(&mut self, name: &str) -> usize {
        if let Some(&id) = self.net_names.get(name) {
            return id;
        }
        let id = self.net_count;
        self.net_count += 1;
        self.net_names.insert(name.to_string(), id);
        id
    }

    fn add_subckt(&mut self, gtype: &str, pins: &HashMap<String, usize>) -> Result<(), String> {
        let get = |k: &str| -> usize { *pins.get(k).unwrap_or(&0) };
        let gate = match gtype {
            "BUF" => BlifGate {
                kind: BlifGateKind::Buf,
                inputs: vec![get("A")],
                output: get("Y"),
            },
            "NOT" => BlifGate {
                kind: BlifGateKind::Not,
                inputs: vec![get("A")],
                output: get("Y"),
            },
            "AND" | "OR" | "XOR" | "NAND" | "NOR" | "NXOR" | "XNOR" | "ANDNOT" | "ORNOT" => {
                let kind = match gtype {
                    "AND" => BlifGateKind::And,
                    "OR" => BlifGateKind::Or,
                    "XOR" => BlifGateKind::Xor,
                    "NAND" => BlifGateKind::Nand,
                    "NOR" => BlifGateKind::Nor,
                    "NXOR" | "XNOR" => BlifGateKind::Xnor,
                    "ANDNOT" => BlifGateKind::AndNot,
                    _ => BlifGateKind::OrNot,
                };
                BlifGate {
                    kind,
                    inputs: vec![get("A"), get("B")],
                    output: get("Y"),
                }
            }
            "MUX" => BlifGate {
                kind: BlifGateKind::Mux,
                inputs: vec![get("A"), get("B"), get("S")],
                output: get("Y"),
            },
            "TRIS" => BlifGate {
                kind: BlifGateKind::Tris,
                inputs: vec![get("A"), get("E")],
                output: get("Y"),
            },
            "TRISI" => BlifGate {
                kind: BlifGateKind::TrisI,
                inputs: vec![get("A"), get("E")],
                output: get("Y"),
            },
            "PULLUP" => BlifGate {
                kind: BlifGateKind::PullUp,
                inputs: vec![],
                output: get("Y"),
            },
            "PULLDOWN" => BlifGate {
                kind: BlifGateKind::PullDown,
                inputs: vec![],
                output: get("Y"),
            },
            "DFF" => BlifGate {
                kind: BlifGateKind::Dff,
                inputs: vec![get("C"), get("D")],
                output: get("Q"),
            },
            "DFFSR" => BlifGate {
                kind: BlifGateKind::DffSr,
                inputs: vec![get("C"), get("D"), get("S"), get("R")],
                output: get("Q"),
            },
            "DLATCH" => BlifGate {
                kind: BlifGateKind::DLatch,
                inputs: vec![get("E"), get("D")],
                output: get("Q"),
            },
            other => return Err(format!("Unsupported BLIF gate '{other}'")),
        };
        self.gates.push(gate);
        Ok(())
    }

    /// Runs `comb -> seq -> comb` evaluation matching `DenseLogicCircuit.java`.
    pub fn evaluate(&mut self, input_port_values: &[Value]) -> Vec<Value> {
        let mut port_idx = 0usize;
        for port in &self.ports {
            if !port.is_output {
                let val = input_port_values.get(port_idx).copied().unwrap_or(Value::NIL);
                for (b, &net) in port.net_ids.iter().enumerate() {
                    self.nets[net] = LogicLevel::from_value_bit(val.get(b));
                }
            }
            port_idx += 1;
        }

        self.eval_comb();
        self.eval_seq();
        self.eval_comb();

        self.ports
            .iter()
            .filter(|p| p.is_output)
            .map(|p| {
                let bits: Vec<Value> = p
                    .net_ids
                    .iter()
                    .map(|&net| self.nets[net].to_value_bit())
                    .collect();
                Value::from_bits(&bits)
            })
            .collect()
    }

    fn eval_comb(&mut self) {
        let max_iters = (self.gates.len() * self.gates.len()).max(8);
        for _ in 0..max_iters {
            let mut changed = false;
            for idx in 0..self.gates.len() {
                let g = &self.gates[idx];
                let out_net = g.output;
                let new_val = match &g.kind {
                    BlifGateKind::Const(l) => *l,
                    BlifGateKind::PullUp => {
                        if self.nets[out_net] == LogicLevel::None {
                            LogicLevel::High
                        } else {
                            self.nets[out_net]
                        }
                    }
                    BlifGateKind::PullDown => {
                        if self.nets[out_net] == LogicLevel::None {
                            LogicLevel::Low
                        } else {
                            self.nets[out_net]
                        }
                    }
                    BlifGateKind::Buf => self.nets[g.inputs[0]],
                    BlifGateKind::Not => self.nets[g.inputs[0]].not(),
                    BlifGateKind::And => eval_and(self.nets[g.inputs[0]], self.nets[g.inputs[1]]),
                    BlifGateKind::Or => eval_or(self.nets[g.inputs[0]], self.nets[g.inputs[1]]),
                    BlifGateKind::Xor => eval_xor(self.nets[g.inputs[0]], self.nets[g.inputs[1]]),
                    BlifGateKind::Nand => {
                        eval_and(self.nets[g.inputs[0]], self.nets[g.inputs[1]]).not()
                    }
                    BlifGateKind::Nor => {
                        eval_or(self.nets[g.inputs[0]], self.nets[g.inputs[1]]).not()
                    }
                    BlifGateKind::Xnor => {
                        eval_xor(self.nets[g.inputs[0]], self.nets[g.inputs[1]]).not()
                    }
                    BlifGateKind::AndNot => {
                        eval_and(self.nets[g.inputs[0]], self.nets[g.inputs[1]].not())
                    }
                    BlifGateKind::OrNot => {
                        eval_or(self.nets[g.inputs[0]], self.nets[g.inputs[1]].not())
                    }
                    BlifGateKind::Mux => {
                        let a = self.nets[g.inputs[0]];
                        let b = self.nets[g.inputs[1]];
                        match self.nets[g.inputs[2]] {
                            LogicLevel::Low => a,
                            LogicLevel::High => b,
                            _ => LogicLevel::Err,
                        }
                    }
                    BlifGateKind::Tris => match self.nets[g.inputs[1]] {
                        LogicLevel::High => self.nets[g.inputs[0]],
                        LogicLevel::Low => LogicLevel::None,
                        _ => LogicLevel::Err,
                    },
                    BlifGateKind::TrisI => match self.nets[g.inputs[1]] {
                        LogicLevel::High => self.nets[g.inputs[0]].not(),
                        LogicLevel::Low => LogicLevel::None,
                        _ => LogicLevel::Err,
                    },
                    BlifGateKind::Dff | BlifGateKind::DffSr | BlifGateKind::DLatch => {
                        self.dff_q[idx]
                    }
                };
                if self.nets[out_net] != new_val {
                    self.nets[out_net] = new_val;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }

    fn eval_seq(&mut self) {
        for idx in 0..self.gates.len() {
            let g = &self.gates[idx];
            match g.kind {
                BlifGateKind::Dff => {
                    let clk = self.nets[g.inputs[0]];
                    let d = self.nets[g.inputs[1]];
                    if self.dff_prev_clk[idx] == LogicLevel::Low && clk == LogicLevel::High {
                        self.dff_q[idx] = d;
                    }
                    self.dff_prev_clk[idx] = clk;
                    self.nets[g.output] = self.dff_q[idx];
                }
                BlifGateKind::DffSr => {
                    let clk = self.nets[g.inputs[0]];
                    let d = self.nets[g.inputs[1]];
                    let s = self.nets[g.inputs[2]];
                    let r = self.nets[g.inputs[3]];
                    if r == LogicLevel::High {
                        self.dff_q[idx] = LogicLevel::Low;
                    } else if s == LogicLevel::High {
                        self.dff_q[idx] = LogicLevel::High;
                    } else if self.dff_prev_clk[idx] == LogicLevel::Low && clk == LogicLevel::High {
                        self.dff_q[idx] = d;
                    }
                    self.dff_prev_clk[idx] = clk;
                    self.nets[g.output] = self.dff_q[idx];
                }
                BlifGateKind::DLatch => {
                    let en = self.nets[g.inputs[0]];
                    let d = self.nets[g.inputs[1]];
                    if en == LogicLevel::High {
                        self.dff_q[idx] = d;
                    }
                    self.nets[g.output] = self.dff_q[idx];
                }
                _ => {}
            }
        }
    }
}

fn eval_and(a: LogicLevel, b: LogicLevel) -> LogicLevel {
    if a == LogicLevel::Low || b == LogicLevel::Low {
        LogicLevel::Low
    } else if a == LogicLevel::High && b == LogicLevel::High {
        LogicLevel::High
    } else {
        LogicLevel::Err
    }
}

fn eval_or(a: LogicLevel, b: LogicLevel) -> LogicLevel {
    if a == LogicLevel::High || b == LogicLevel::High {
        LogicLevel::High
    } else if a == LogicLevel::Low && b == LogicLevel::Low {
        LogicLevel::Low
    } else {
        LogicLevel::Err
    }
}

fn eval_xor(a: LogicLevel, b: LogicLevel) -> LogicLevel {
    match (a, b) {
        (LogicLevel::Low, LogicLevel::Low) | (LogicLevel::High, LogicLevel::High) => {
            LogicLevel::Low
        }
        (LogicLevel::Low, LogicLevel::High) | (LogicLevel::High, LogicLevel::Low) => {
            LogicLevel::High
        }
        _ => LogicLevel::Err,
    }
}

fn group_blif_ports(
    raw_names: &[String],
    is_output: bool,
    net_names: &HashMap<String, usize>,
) -> Vec<BlifPortGroup> {
    let mut scalars = Vec::new();
    let mut buses: BTreeMap<String, BTreeMap<usize, usize>> = BTreeMap::new();

    for raw in raw_names {
        let Some(&net) = net_names.get(raw) else {
            continue;
        };
        if let Some(open) = raw.rfind('[') {
            if let Some(close) = raw.rfind(']') {
                if close > open + 1 {
                    if let Ok(bit) = raw[open + 1..close].parse::<usize>() {
                        let base = raw[..open].to_string();
                        buses.entry(base).or_default().insert(bit, net);
                        continue;
                    }
                }
            }
        }
        scalars.push(BlifPortGroup {
            name: raw.clone(),
            is_output,
            net_ids: vec![net],
        });
    }

    scalars.sort_by(|a, b| a.name.cmp(&b.name));
    for (base, map) in buses {
        let max_bit = map.keys().copied().max().unwrap_or(0);
        let mut net_ids = Vec::with_capacity(max_bit + 1);
        for b in 0..=max_bit {
            net_ids.push(*map.get(&b).unwrap_or(&0));
        }
        scalars.push(BlifPortGroup {
            name: base,
            is_output,
            net_ids,
        });
    }
    scalars
}

impl_component_state!(DenseLogicCircuit);

/// Legacy `HDL-IP/BLIFCircuit` component (`_ID = "BLIFCircuit"`).
#[derive(Debug)]
pub struct BlifCircuitComponentFactory;

impl BlifCircuitComponentFactory {
    pub const DEFAULT_BLIF: &'static str = ".model blif_circuit\n.inputs a\n.outputs y\n.gate BUF A=a Y=y\n.end\n";
}

impl ComponentFactory for BlifCircuitComponentFactory {
    fn library_id(&self) -> &'static str {
        "HDL-IP"
    }
    fn name(&self) -> &'static str {
        "BLIFCircuit"
    }
    fn display_name(&self) -> String {
        "BLIF Circuit".to_string()
    }
    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::BlifCircuit
    }
    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "content",
                "BLIF Content",
                AttributeKind::MultilineString,
                AttributeValue::String(Self::DEFAULT_BLIF.to_string()),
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
                AttributeValue::Font(FontSpec::default_label_font()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL_VISIBILITY,
                "Label Visible",
                AttributeKind::Bool,
                AttributeValue::Bool(true),
            ),
        ])
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let parsed = DenseLogicCircuit::parse(attrs.get_str("content", Self::DEFAULT_BLIF))
            .unwrap_or_default();
        let in_cnt = parsed.ports.iter().filter(|p| !p.is_output).count();
        let out_cnt = parsed.ports.len() - in_cnt;
        let rows = in_cnt.max(out_cnt).max(1) as i32;
        Bounds::new(0, 0, 160, rows * 20 + 40)
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let parsed = DenseLogicCircuit::parse(attrs.get_str("content", Self::DEFAULT_BLIF))
            .unwrap_or_default();
        let mut out = Vec::new();
        let mut iy = 30;
        let mut oy = 30;
        for p in parsed.ports {
            let bw = BitWidth::create(p.net_ids.len().clamp(1, 64) as u8);
            if p.is_output {
                out.push(Port::output(160, oy, bw).with_tooltip(p.name));
                oy += 20;
            } else {
                out.push(Port::input(0, iy, bw).with_tooltip(p.name));
                iy += 20;
            }
        }
        out
    }
    fn propagate(&self, state: &mut InstanceState<'_>) {
        let blif_text = state
            .attrs
            .get_str("content", Self::DEFAULT_BLIF)
            .to_string();
        let port_vals: Vec<Value> = (0..state.ports.len())
            .map(|i| state.get_port_value(i))
            .collect();
        let mut to_drive = Vec::new();
        {
            let dense = state.get_or_init_data(|| {
                DenseLogicCircuit::parse(&blif_text).unwrap_or_default()
            });
            let outs = dense.evaluate(&port_vals);
            let mut out_idx = 0usize;
            for (port_idx, p) in dense.ports.iter().enumerate() {
                if p.is_output {
                    if let Some(&v) = outs.get(out_idx) {
                        to_drive.push((port_idx, v));
                    }
                    out_idx += 1;
                }
            }
        }
        for (port_idx, v) in to_drive {
            state.set_port(port_idx, v, 1);
        }
    }
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let b = self.offset_bounds(ctx.attrs);
        let x = ctx.location.x as f32 + b.x as f32;
        let y = ctx.location.y as f32 + b.y as f32;
        cmds.push(ShapeCmd::Rect {
            x,
            y,
            w: b.width as f32,
            h: b.height as f32,
            fill: Some(Color::rgb(248, 245, 255)),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 2.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + b.width as f32 / 2.0,
            y: y + 14.0,
            text: "BLIF".to_string(),
            font: FontSpec::new("SansSerif", FontStyle::Bold, 12),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}
