use logisim_core::{
    impl_component_state, ComponentFactory, ComponentSpecialKind, InstanceState, PaintContext,
    Port, PortKind, ShapeCmd,
};
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, BitWidth, Bounds, Color, FontSpec,
    FontStyle, StandardAttrs, Value,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VhdlPortDecl {
    pub name: String,
    pub kind: PortKind,
    pub width: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VhdlGenericDecl {
    pub name: String,
    pub ty: String,
    pub default_value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VhdlEntityParsed {
    pub entity_name: String,
    pub ports: Vec<VhdlPortDecl>,
    pub generics: Vec<VhdlGenericDecl>,
}

/// Parses a VHDL entity declaration (ports `in`/`out`/`inout`, `std_logic` & `std_logic_vector`, generics).
pub fn parse_vhdl_entity(source: &str) -> Result<VhdlEntityParsed, String> {
    let cleaned: String = source
        .lines()
        .map(|l| match l.find("--") {
            Some(pos) => &l[..pos],
            None => l,
        })
        .collect::<Vec<_>>()
        .join("\n");

    let lower = cleaned.to_ascii_lowercase();
    let entity_pos = lower
        .find("entity ")
        .ok_or_else(|| "Missing VHDL entity declaration".to_string())?;
    let after_entity = &cleaned[entity_pos + 7..];
    let after_entity_low = &lower[entity_pos + 7..];
    let is_pos = after_entity_low
        .find(" is")
        .or_else(|| after_entity_low.find("\nis"))
        .ok_or_else(|| "Missing 'is' after entity name".to_string())?;
    let entity_name = after_entity[..is_pos].trim().to_string();

    let body_low = &after_entity_low[is_pos + 3..];
    let body = &after_entity[is_pos + 3..];
    let end_pos = body_low
        .find("end ")
        .or_else(|| body_low.find("end;"))
        .unwrap_or(body.len());
    let entity_body = &body[..end_pos];
    let entity_body_low = &body_low[..end_pos];

    let mut generics = Vec::new();
    if let Some(g_idx) = entity_body_low.find("generic") {
        if let Some(paren_start) = entity_body[g_idx..].find('(') {
            if let Some(paren_end) = find_matching_paren(&entity_body[g_idx + paren_start..]) {
                let inner = &entity_body[g_idx + paren_start + 1..g_idx + paren_start + paren_end];
                for decl in inner.split(';') {
                    let decl = decl.trim();
                    if decl.is_empty() {
                        continue;
                    }
                    if let Some((names_part, type_part)) = decl.split_once(':') {
                        let (ty, def) = match type_part.split_once(":=") {
                            Some((t, d)) => (t.trim().to_string(), d.trim().to_string()),
                            None => (type_part.trim().to_string(), String::new()),
                        };
                        for name in names_part.split(',') {
                            let n = name.trim();
                            if !n.is_empty() {
                                generics.push(VhdlGenericDecl {
                                    name: n.to_string(),
                                    ty: ty.clone(),
                                    default_value: def.clone(),
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    let mut ports = Vec::new();
    if let Some(p_idx) = entity_body_low.find("port") {
        if let Some(paren_start) = entity_body[p_idx..].find('(') {
            if let Some(paren_end) = find_matching_paren(&entity_body[p_idx + paren_start..]) {
                let inner = &entity_body[p_idx + paren_start + 1..p_idx + paren_start + paren_end];
                for decl in inner.split(';') {
                    let decl = decl.trim();
                    if decl.is_empty() {
                        continue;
                    }
                    let Some((names_part, rest)) = decl.split_once(':') else {
                        continue;
                    };
                    let rest_trim = rest.trim();
                    let mut parts = rest_trim.split_whitespace();
                    let dir_tok = parts.next().unwrap_or("in").to_ascii_lowercase();
                    let kind = match dir_tok.as_str() {
                        "out" | "buffer" => PortKind::Output,
                        "inout" | "input" => PortKind::InOut,
                        _ => PortKind::Input,
                    };
                    let type_str = rest_trim[dir_tok.len()..].trim();
                    let width = parse_vhdl_type_width(type_str);
                    for name in names_part.split(',') {
                        let n = name.trim();
                        if !n.is_empty() {
                            ports.push(VhdlPortDecl {
                                name: n.to_string(),
                                kind,
                                width,
                            });
                        }
                    }
                }
            }
        }
    }

    Ok(VhdlEntityParsed {
        entity_name,
        ports,
        generics,
    })
}

fn find_matching_paren(s: &str) -> Option<usize> {
    let mut depth = 0i32;
    for (i, c) in s.char_indices() {
        if c == '(' {
            depth += 1;
        } else if c == ')' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

fn parse_vhdl_type_width(ty: &str) -> u8 {
    let low = ty.to_ascii_lowercase();
    if let Some(open) = low.find('(') {
        if let Some(close) = low[open..].find(')') {
            let range = &low[open + 1..open + close];
            if let Some((a, b)) = range.split_once("downto").or_else(|| range.split_once("to")) {
                if let (Ok(hi), Ok(lo)) = (a.trim().parse::<i32>(), b.trim().parse::<i32>()) {
                    return ((hi - lo).abs() + 1).clamp(1, 64) as u8;
                }
            }
        }
    }
    1
}

/// Optional external ModelSim/QuestaSim socket bridge for `VhdlEntity`.
#[derive(Debug)]
pub struct VhdlCoSimulator {
    pub child: Option<Child>,
    pub stream: Option<TcpStream>,
}

impl VhdlCoSimulator {
    pub fn try_start(sim_dir: &std::path::Path, run_tcl: &str) -> Result<Self, String> {
        let listener =
            TcpListener::bind("127.0.0.1:0").map_err(|e| format!("bind failed: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("local_addr failed: {e}"))?
            .port();
        let child = Command::new("vsim")
            .arg("-c")
            .arg("-do")
            .arg(format!("do {run_tcl} {port}"))
            .current_dir(sim_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("failed to launch vsim: {e}"))?;
        let (stream, _) = listener
            .accept()
            .map_err(|e| format!("accept failed: {e}"))?;
        Ok(Self {
            child: Some(child),
            stream: Some(stream),
        })
    }

    pub fn exchange(&mut self, commands: &[String]) -> HashMap<String, String> {
        let mut results = HashMap::new();
        let Some(stream) = self.stream.as_mut() else {
            return results;
        };
        for cmd in commands {
            let _ = writeln!(stream, "{cmd}");
        }
        let _ = writeln!(stream, "sync");
        let _ = stream.flush();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap_or(0) > 0 {
            let trimmed = line.trim().to_string();
            line.clear();
            if trimmed == "sync" {
                break;
            }
            let parts: Vec<&str> = trimmed.split(':').collect();
            if parts.len() >= 2 {
                results.insert(parts[0].to_string(), parts[1].to_string());
            }
        }
        results
    }
}

#[derive(Clone, Debug, Default)]
pub struct VhdlRuntimeState {
    pub outputs: HashMap<String, Value>,
}

impl_component_state!(VhdlRuntimeState);

/// Legacy `HDL-IP/VHDL Entity` component (`_ID = "VHDL Entity"`).
#[derive(Debug)]
pub struct VhdlEntityComponentFactory;

impl VhdlEntityComponentFactory {
    pub const DEFAULT_CONTENT: &'static str = "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity VHDL_Entity is\n  port (\n    in_a : in std_logic;\n    out_y : out std_logic\n  );\nend entity VHDL_Entity;\n\narchitecture Behavioral of VHDL_Entity is\nbegin\n  out_y <= in_a;\nend architecture Behavioral;\n";
}

impl ComponentFactory for VhdlEntityComponentFactory {
    fn library_id(&self) -> &'static str {
        "HDL-IP"
    }
    fn name(&self) -> &'static str {
        "VHDL Entity"
    }
    fn display_name(&self) -> String {
        "VHDL Entity".to_string()
    }
    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::VhdlEntity
    }
    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "content",
                "VHDL Content",
                AttributeKind::MultilineString,
                AttributeValue::String(Self::DEFAULT_CONTENT.to_string()),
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
        let parsed = parse_vhdl_entity(attrs.get_str("content", Self::DEFAULT_CONTENT))
            .unwrap_or_default();
        let in_cnt = parsed
            .ports
            .iter()
            .filter(|p| p.kind != PortKind::Output)
            .count();
        let out_cnt = parsed.ports.len() - in_cnt;
        let rows = in_cnt.max(out_cnt).max(1) as i32;
        Bounds::new(0, 0, 180, rows * 20 + 40)
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let parsed = parse_vhdl_entity(attrs.get_str("content", Self::DEFAULT_CONTENT))
            .unwrap_or_default();
        let mut ports = Vec::new();
        let mut in_y = 30;
        let mut out_y = 30;
        for p in parsed.ports {
            let bw = BitWidth::create(p.width);
            if p.kind == PortKind::Output {
                ports.push(Port::new(logisim_data::Location::new(180, out_y), p.kind, bw).with_tooltip(p.name));
                out_y += 20;
            } else {
                ports.push(Port::new(logisim_data::Location::new(0, in_y), p.kind, bw).with_tooltip(p.name));
                in_y += 20;
            }
        }
        ports
    }
    fn propagate(&self, state: &mut InstanceState<'_>) {
        let content = state
            .attrs
            .get_str("content", Self::DEFAULT_CONTENT)
            .to_string();
        let parsed = parse_vhdl_entity(&content).unwrap_or_default();

        // Evaluate simple combinational signal assignments `out <= expr;` directly when no external vsim is attached
        let mut inputs = HashMap::new();
        for (idx, p) in parsed.ports.iter().enumerate() {
            if p.kind != PortKind::Output {
                inputs.insert(p.name.to_ascii_lowercase(), state.get_port_value(idx));
            }
        }
        let assigned = eval_simple_vhdl_arch(&content, &inputs);
        let mut to_drive = Vec::new();
        {
            let rt = state.get_or_init_data(VhdlRuntimeState::default);
            for (idx, p) in parsed.ports.iter().enumerate() {
                if p.kind == PortKind::Output {
                    let val = assigned
                        .get(&p.name.to_ascii_lowercase())
                        .copied()
                        .unwrap_or_else(|| Value::create_unknown_u8(p.width));
                    rt.outputs.insert(p.name.clone(), val);
                    to_drive.push((idx, val));
                }
            }
        }
        for (idx, val) in to_drive {
            state.set_port(idx, val, 1);
        }
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let b = self.offset_bounds(ctx.attrs);
        let x = ctx.location.x as f32 + b.x as f32;
        let y = ctx.location.y as f32 + b.y as f32;
        let parsed =
            parse_vhdl_entity(ctx.attrs.get_str("content", Self::DEFAULT_CONTENT)).unwrap_or_default();
        cmds.push(ShapeCmd::Rect {
            x,
            y,
            w: b.width as f32,
            h: b.height as f32,
            fill: Some(Color::rgb(245, 248, 255)),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 2.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + b.width as f32 / 2.0,
            y: y + 14.0,
            text: if parsed.entity_name.is_empty() {
                "VHDL".to_string()
            } else {
                parsed.entity_name
            },
            font: FontSpec::new("SansSerif", FontStyle::Bold, 12),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

/// Evaluates basic VHDL concurrent signal assignments (`<=`, `not`, `and`, `or`, `xor`, `nand`, `nor`, `xnor`)
/// so simple VHDL entities work even without external `vsim`/`ghdl`.
fn eval_simple_vhdl_arch(source: &str, inputs: &HashMap<String, Value>) -> HashMap<String, Value> {
    let mut signals = inputs.clone();
    let lower = source.to_ascii_lowercase();
    let Some(begin_pos) = lower.find("begin") else {
        return signals;
    };
    let arch_body = &source[begin_pos + 5..];
    for _pass in 0..4 {
        for stmt in arch_body.split(';') {
            let clean = stmt
                .lines()
                .map(|l| match l.find("--") {
                    Some(p) => &l[..p],
                    None => l,
                })
                .collect::<Vec<_>>()
                .join(" ");
            let Some((lhs, rhs)) = clean.split_once("<=") else {
                continue;
            };
            let target = lhs.trim().to_ascii_lowercase();
            if target.is_empty() {
                continue;
            }
            if let Some(v) = eval_vhdl_expr(rhs.trim(), &signals) {
                signals.insert(target, v);
            }
        }
    }
    signals
}

fn eval_vhdl_expr(expr: &str, env: &HashMap<String, Value>) -> Option<Value> {
    let toks: Vec<String> = expr
        .replace('(', " ( ")
        .replace(')', " ) ")
        .split_whitespace()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    if toks.is_empty() {
        return None;
    }
    if toks.len() == 1 {
        return match toks[0].as_str() {
            "'0'" => Some(Value::FALSE),
            "'1'" => Some(Value::TRUE),
            "'z'" => Some(Value::UNKNOWN),
            "'x'" => Some(Value::ERROR),
            name => env.get(name).copied(),
        };
    }
    if toks[0] == "not" {
        return eval_vhdl_expr(&toks[1..].join(" "), env).map(Value::not);
    }
    for (i, t) in toks.iter().enumerate() {
        if matches!(t.as_str(), "and" | "or" | "xor" | "nand" | "nor" | "xnor") {
            let a = eval_vhdl_expr(&toks[..i].join(" "), env)?;
            let b = eval_vhdl_expr(&toks[i + 1..].join(" "), env)?;
            return Some(match t.as_str() {
                "and" => a.and(b),
                "or" => a.or(b),
                "xor" => a.xor(b),
                "nand" => a.and(b).not(),
                "nor" => a.or(b).not(),
                "xnor" => a.xor(b).not(),
                _ => return None,
            });
        }
    }
    None
}
