use logisim_core::circuit::SubcircuitFactory;
use logisim_core::project::ProjectFile;
use logisim_core::{Circuit, ComponentSpecialKind, FactoryRegistry, Wire};
use logisim_data::{AttributeValue, BitWidth, Direction, Location, StandardAttrs};
use serde_json::Value as JsonValue;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use thiserror::Error;

#[derive(Debug, Error)]
#[error("Verilog import error: {0}")]
pub struct VerilogImportError(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UndefinedPolicy {
    Error,
    Zero,
    One,
}

impl UndefinedPolicy {
    pub fn parse(s: &str) -> Result<Self, VerilogImportError> {
        match s.trim() {
            "error" => Ok(Self::Error),
            "0" => Ok(Self::Zero),
            "1" => Ok(Self::One),
            other => Err(VerilogImportError(format!(
                "Invalid undefined-value policy '{other}' (expected error, 0, or 1)"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Zero => "0",
            Self::One => "1",
        }
    }
}

#[derive(Clone, Debug)]
pub struct VerilogImportResult {
    pub project: ProjectFile,
    pub top_module: String,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum BitRef {
    Zero,
    One,
    Z,
    X,
    Net(i64),
}

/// Imports a Yosys JSON design directly into native Logisim `Circuit`s.
pub fn import_yosys_json(
    json_str: &str,
    top_override: Option<&str>,
    undefined: UndefinedPolicy,
    registry: &FactoryRegistry,
) -> Result<VerilogImportResult, VerilogImportError> {
    let root: JsonValue = serde_json::from_str(json_str)
        .map_err(|e| VerilogImportError(format!("Invalid Yosys JSON: {e}")))?;
    let modules_obj = root
        .get("modules")
        .and_then(|v| v.as_object())
        .ok_or_else(|| VerilogImportError("Yosys JSON missing 'modules' object".to_string()))?;
    if modules_obj.is_empty() {
        return Err(VerilogImportError("Yosys JSON contains no modules".to_string()));
    }

    // Determine topological order (children first) & detect top module
    let mut instantiated = HashSet::new();
    for mod_val in modules_obj.values() {
        if let Some(cells) = mod_val.get("cells").and_then(|v| v.as_object()) {
            for cell in cells.values() {
                if let Some(ctype) = cell.get("type").and_then(|v| v.as_str()) {
                    if modules_obj.contains_key(ctype) {
                        instantiated.insert(ctype.to_string());
                    }
                }
            }
        }
    }

    let top_module = if let Some(t) = top_override {
        if !modules_obj.contains_key(t) {
            return Err(VerilogImportError(format!("Top module '{t}' not found in JSON")));
        }
        t.to_string()
    } else if let Some((name, _)) = modules_obj.iter().find(|(_, m)| {
        m.get("attributes")
            .and_then(|a| a.get("top"))
            .is_some_and(|v| json_as_i64(v).unwrap_or(0) != 0)
    }) {
        name.clone()
    } else {
        let roots: Vec<String> = modules_obj
            .keys()
            .filter(|k| !instantiated.contains(*k))
            .cloned()
            .collect();
        if roots.len() == 1 {
            roots[0].clone()
        } else {
            modules_obj.keys().next().unwrap().clone()
        }
    };

    let mut order = Vec::new();
    let mut visiting = HashSet::new();
    let mut visited = HashSet::new();
    topo_visit(&top_module, modules_obj, &mut visiting, &mut visited, &mut order)?;

    let mut project = ProjectFile::new(&top_module);
    project.circuits.clear();
    project.circuit_order.clear();

    let mut sub_ports_cache: HashMap<String, Vec<(String, String, u8)>> = HashMap::new();
    let mut warnings = Vec::new();

    for mod_name in &order {
        let mod_val = &modules_obj[mod_name];
        let (circ, port_sig, mod_warns) = lower_module(
            mod_name,
            mod_val,
            modules_obj,
            &sub_ports_cache,
            &project.circuits,
            undefined,
            registry,
        )?;
        warnings.extend(mod_warns);
        sub_ports_cache.insert(mod_name.clone(), port_sig);
        project.add_circuit(circ);
    }

    project.main_circuit = top_module.clone();
    project.refresh_subcircuit_factories();

    Ok(VerilogImportResult {
        project,
        top_module,
        warnings,
    })
}

/// Runs external `yosys` synthesis on `.v`/`.sv` source files and imports the resulting JSON.
pub fn synthesize_verilog(
    yosys_exe: &str,
    sources: &[&Path],
    top: Option<&str>,
    include_dirs: &[&Path],
    defines: &[&str],
    system_verilog: bool,
    undefined: UndefinedPolicy,
    registry: &FactoryRegistry,
) -> Result<VerilogImportResult, VerilogImportError> {
    let tmp_dir = std::env::temp_dir().join(format!("logisim-verilog-{}", std::process::id()));
    std::fs::create_dir_all(&tmp_dir)
        .map_err(|e| VerilogImportError(format!("Failed to create temp dir: {e}")))?;

    let mut read_flags = Vec::new();
    if system_verilog {
        read_flags.push("-sv".to_string());
    }
    for inc in include_dirs {
        read_flags.push(format!("-I{}", inc.display()));
    }
    for def in defines {
        read_flags.push(format!("-D{def}"));
    }
    let src_args: Vec<String> = sources
        .iter()
        .map(|p| format!("\"{}\"", p.display()))
        .collect();
    let hier = match top {
        Some(t) => format!("hierarchy -check -top {t}"),
        None => "hierarchy -check -auto-top".to_string(),
    };
    let out_json = tmp_dir.join("mapped.json");
    let script_path = tmp_dir.join("synth.ys");
    let script = format!(
        "read_verilog {} {}\n{}\nproc\ntribuf\nopt\nmemory -nomap -nordff\nopt_clean\ncheck\nwrite_json \"{}\"\n",
        read_flags.join(" "),
        src_args.join(" "),
        hier,
        out_json.display()
    );
    std::fs::write(&script_path, script)
        .map_err(|e| VerilogImportError(format!("Failed to write Yosys script: {e}")))?;

    let output = Command::new(yosys_exe)
        .arg("-Q")
        .arg("-T")
        .arg("-s")
        .arg(&script_path)
        .output()
        .map_err(|e| VerilogImportError(format!("Failed to run '{yosys_exe}': {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(VerilogImportError(format!(
            "Yosys failed ({}):\n{}\n{}",
            output.status, stdout, stderr
        )));
    }

    let json_text = std::fs::read_to_string(&out_json)
        .map_err(|e| VerilogImportError(format!("Failed to read Yosys JSON output: {e}")))?;
    let _ = std::fs::remove_dir_all(&tmp_dir);
    import_yosys_json(&json_text, top, undefined, registry)
}

fn topo_visit(
    name: &str,
    modules: &serde_json::Map<String, JsonValue>,
    visiting: &mut HashSet<String>,
    visited: &mut HashSet<String>,
    order: &mut Vec<String>,
) -> Result<(), VerilogImportError> {
    if visited.contains(name) {
        return Ok(());
    }
    if !visiting.insert(name.to_string()) {
        return Err(VerilogImportError(format!(
            "Cyclic module instantiation involving '{name}'"
        )));
    }
    if let Some(m) = modules.get(name) {
        if let Some(cells) = m.get("cells").and_then(|v| v.as_object()) {
            for cell in cells.values() {
                if let Some(ctype) = cell.get("type").and_then(|v| v.as_str()) {
                    if modules.contains_key(ctype) {
                        topo_visit(ctype, modules, visiting, visited, order)?;
                    }
                }
            }
        }
    }
    visiting.remove(name);
    visited.insert(name.to_string());
    order.push(name.to_string());
    Ok(())
}

#[derive(Clone, Debug)]
struct NetTerminal {
    bits: Vec<BitRef>,
    is_source: bool,
    local_x: i32,
    local_y: i32,
    escape_x: i32,
    escape_y: i32,
}

#[derive(Clone, Debug)]
struct PendingElement {
    lib: String,
    factory_name: String,
    subcircuit_name: Option<String>,
    attrs: Vec<(String, AttributeValue)>,
    terms: Vec<NetTerminal>,
}

struct NetlistBuilder {
    next_temp_bit: i64,
    aliases: HashMap<i64, BitRef>,
    inout_drives: HashMap<i64, i64>,
    elements: Vec<PendingElement>,
    undefined: UndefinedPolicy,
}

impl NetlistBuilder {
    fn new(undefined: UndefinedPolicy) -> Self {
        Self {
            next_temp_bit: -10,
            aliases: HashMap::new(),
            inout_drives: HashMap::new(),
            elements: Vec::new(),
            undefined,
        }
    }

    fn fresh(&mut self, width: usize) -> Vec<BitRef> {
        let mut out = Vec::with_capacity(width);
        for _ in 0..width {
            let id = self.next_temp_bit;
            self.next_temp_bit -= 1;
            out.push(BitRef::Net(id));
        }
        out
    }

    fn constant_bits(val: u64, width: usize) -> Vec<BitRef> {
        (0..width)
            .map(|i| {
                if i < 64 && ((val >> i) & 1) != 0 {
                    BitRef::One
                } else {
                    BitRef::Zero
                }
            })
            .collect()
    }

    fn parse_bits(&self, arr: &[JsonValue]) -> Result<Vec<BitRef>, VerilogImportError> {
        let mut out = Vec::with_capacity(arr.len());
        for v in arr {
            if let Some(n) = v.as_i64() {
                out.push(BitRef::Net(n));
            } else if let Some(s) = v.as_str() {
                match s {
                    "0" => out.push(BitRef::Zero),
                    "1" => out.push(BitRef::One),
                    "z" | "Z" => out.push(BitRef::Z),
                    "x" | "X" => match self.undefined {
                        UndefinedPolicy::Zero => out.push(BitRef::Zero),
                        UndefinedPolicy::One => out.push(BitRef::One),
                        UndefinedPolicy::Error => out.push(BitRef::X),
                    },
                    other => {
                        return Err(VerilogImportError(format!("Invalid bit literal '{other}'")));
                    }
                }
            } else {
                return Err(VerilogImportError("Invalid bit entry in JSON".to_string()));
            }
        }
        Ok(out)
    }

    fn alias(&mut self, src: &[BitRef], dst: &[BitRef]) -> Result<(), VerilogImportError> {
        if src.len() != dst.len() {
            return Err(VerilogImportError("Connection width mismatch".to_string()));
        }
        for (s, d) in src.iter().zip(dst.iter()) {
            if let BitRef::Net(id) = d {
                let target = self.inout_drives.get(id).copied().unwrap_or(*id);
                if BitRef::Net(target) != *s {
                    self.aliases.insert(target, s.clone());
                }
            }
        }
        Ok(())
    }

    fn resolve_bit(&self, b: &BitRef) -> BitRef {
        let mut cur = b.clone();
        let mut hops = 0;
        while let BitRef::Net(id) = cur {
            if let Some(next) = self.aliases.get(&id) {
                if *next == cur || hops > 512 {
                    break;
                }
                cur = next.clone();
                hops += 1;
            } else {
                break;
            }
        }
        cur
    }

    fn extend(&mut self, bits: &[BitRef], width: usize, signed: bool) -> Vec<BitRef> {
        if bits.len() >= width {
            return bits[..width].to_vec();
        }
        let y = self.fresh(width);
        let ext_type = if signed { "sign" } else { "zero" };
        self.elements.push(PendingElement {
            lib: "Wiring".to_string(),
            factory_name: "Bit Extender".to_string(),
            subcircuit_name: None,
            attrs: vec![
                ("in_width".to_string(), AttributeValue::BitWidth(BitWidth::create(bits.len() as u8))),
                ("out_width".to_string(), AttributeValue::BitWidth(BitWidth::create(width as u8))),
                ("type".to_string(), AttributeValue::Option(ext_type.to_string())),
            ],
            terms: vec![
                NetTerminal {
                    bits: bits.to_vec(),
                    is_source: false,
                    local_x: -40,
                    local_y: 0,
                    escape_x: -60,
                    escape_y: 0,
                },
                NetTerminal {
                    bits: y.clone(),
                    is_source: true,
                    local_x: 0,
                    local_y: 0,
                    escape_x: 20,
                    escape_y: 0,
                },
            ],
        });
        y
    }

    fn gate(&mut self, name: &str, a: &[BitRef], b: Option<&[BitRef]>, y: Option<Vec<BitRef>>) -> Vec<BitRef> {
        let out = y.unwrap_or_else(|| self.fresh(a.len()));
        let w = BitWidth::create(a.len() as u8);
        if let Some(b_bits) = b {
            let ix = match name {
                "XNOR Gate" => -70,
                "NAND Gate" | "NOR Gate" | "XOR Gate" => -60,
                _ => -50,
            };
            self.elements.push(PendingElement {
                lib: "Gates".to_string(),
                factory_name: name.to_string(),
                subcircuit_name: None,
                attrs: vec![
                    (StandardAttrs::WIDTH.to_string(), AttributeValue::BitWidth(w)),
                    ("size".to_string(), AttributeValue::Option("50".to_string())),
                    ("inputs".to_string(), AttributeValue::Int(2)),
                ],
                terms: vec![
                    NetTerminal {
                        bits: a.to_vec(),
                        is_source: false,
                        local_x: ix,
                        local_y: -20,
                        escape_x: ix - 20,
                        escape_y: -20,
                    },
                    NetTerminal {
                        bits: b_bits.to_vec(),
                        is_source: false,
                        local_x: ix,
                        local_y: 20,
                        escape_x: ix - 20,
                        escape_y: 20,
                    },
                    NetTerminal {
                        bits: out.clone(),
                        is_source: true,
                        local_x: 0,
                        local_y: 0,
                        escape_x: 20,
                        escape_y: 0,
                    },
                ],
            });
        } else {
            self.elements.push(PendingElement {
                lib: "Gates".to_string(),
                factory_name: name.to_string(),
                subcircuit_name: None,
                attrs: vec![
                    (StandardAttrs::WIDTH.to_string(), AttributeValue::BitWidth(w)),
                    ("size".to_string(), AttributeValue::Option("30".to_string())),
                ],
                terms: vec![
                    NetTerminal {
                        bits: a.to_vec(),
                        is_source: false,
                        local_x: -30,
                        local_y: 0,
                        escape_x: -50,
                        escape_y: 0,
                    },
                    NetTerminal {
                        bits: out.clone(),
                        is_source: true,
                        local_x: 0,
                        local_y: 0,
                        escape_x: 20,
                        escape_y: 0,
                    },
                ],
            });
        }
        out
    }

    fn active(&mut self, sig: &[BitRef], positive: bool) -> Vec<BitRef> {
        if positive {
            sig.to_vec()
        } else {
            self.gate("NOT Gate", sig, None, None)
        }
    }

    fn multi_mux(&mut self, inputs: &[Vec<BitRef>], sel: &[BitRef], y: Option<Vec<BitRef>>) -> Vec<BitRef> {
        let out = y.unwrap_or_else(|| self.fresh(inputs[0].len()));
        let count = inputs.len();
        let ix = if count == 2 { -30 } else { -40 };
        let sy = if count == 2 { 20 } else { 5 * (count as i32) };
        let mut terms = Vec::with_capacity(count + 2);
        for (i, inp) in inputs.iter().enumerate() {
            let row = if count == 2 {
                -10 + 20 * (i as i32)
            } else {
                10 * (i as i32) - 5 * (count as i32)
            };
            terms.push(NetTerminal {
                bits: inp.clone(),
                is_source: false,
                local_x: ix,
                local_y: row,
                escape_x: ix - 20,
                escape_y: row,
            });
        }
        terms.push(NetTerminal {
            bits: sel.to_vec(),
            is_source: false,
            local_x: -20,
            local_y: sy,
            escape_x: -20,
            escape_y: sy + 20,
        });
        terms.push(NetTerminal {
            bits: out.clone(),
            is_source: true,
            local_x: 0,
            local_y: 0,
            escape_x: 20,
            escape_y: 0,
        });
        self.elements.push(PendingElement {
            lib: "Plexers".to_string(),
            factory_name: "Multiplexer".to_string(),
            subcircuit_name: None,
            attrs: vec![
                (StandardAttrs::WIDTH.to_string(), AttributeValue::BitWidth(BitWidth::create(out.len() as u8))),
                ("select".to_string(), AttributeValue::BitWidth(BitWidth::create(sel.len() as u8))),
                ("enable".to_string(), AttributeValue::Bool(false)),
                ("size".to_string(), AttributeValue::Option("40".to_string())),
            ],
            terms,
        });
        out
    }

    fn mux(&mut self, a: &[BitRef], b: &[BitRef], sel: &[BitRef], y: Option<Vec<BitRef>>) -> Vec<BitRef> {
        self.multi_mux(&[a.to_vec(), b.to_vec()], sel, y)
    }

    fn arithmetic(&mut self, name: &str, a: &[BitRef], b: &[BitRef], y: &[BitRef], mode: Option<&str>) {
        let is_mod = name == "Mod";
        let factory = if is_mod { "Divider" } else { name };
        let mut attrs = vec![(
            StandardAttrs::WIDTH.to_string(),
            AttributeValue::BitWidth(BitWidth::create(y.len() as u8)),
        )];
        if let Some(m) = mode {
            attrs.push(("mode".to_string(), AttributeValue::Option(m.to_string())));
        }
        let cin_width = if matches!(name, "Multiplier" | "Divider" | "Mod") {
            y.len()
        } else {
            1
        };
        let (yx, yy, ex, ey) = if is_mod {
            (-20, 20, -20, 40)
        } else {
            (0, 0, 20, 0)
        };
        self.elements.push(PendingElement {
            lib: "Arithmetic".to_string(),
            factory_name: factory.to_string(),
            subcircuit_name: None,
            attrs,
            terms: vec![
                NetTerminal {
                    bits: a.to_vec(),
                    is_source: false,
                    local_x: -40,
                    local_y: -10,
                    escape_x: -60,
                    escape_y: -10,
                },
                NetTerminal {
                    bits: b.to_vec(),
                    is_source: false,
                    local_x: -40,
                    local_y: 10,
                    escape_x: -60,
                    escape_y: 10,
                },
                NetTerminal {
                    bits: y.to_vec(),
                    is_source: true,
                    local_x: yx,
                    local_y: yy,
                    escape_x: ex,
                    escape_y: ey,
                },
                NetTerminal {
                    bits: Self::constant_bits(0, cin_width),
                    is_source: false,
                    local_x: -20,
                    local_y: -20,
                    escape_x: -20,
                    escape_y: -40,
                },
            ],
        });
    }

    fn compare(&mut self, a: &[BitRef], b: &[BitRef], relation: &str, signed: bool) -> Vec<BitRef> {
        let gt = self.fresh(1);
        let eq = self.fresh(1);
        let lt = self.fresh(1);
        self.elements.push(PendingElement {
            lib: "Arithmetic".to_string(),
            factory_name: "Comparator".to_string(),
            subcircuit_name: None,
            attrs: vec![
                (StandardAttrs::WIDTH.to_string(), AttributeValue::BitWidth(BitWidth::create(a.len() as u8))),
                (
                    "mode".to_string(),
                    AttributeValue::Option(
                        if signed { "twosComplement" } else { "unsigned" }.to_string(),
                    ),
                ),
            ],
            terms: vec![
                NetTerminal {
                    bits: a.to_vec(),
                    is_source: false,
                    local_x: -40,
                    local_y: -10,
                    escape_x: -60,
                    escape_y: -10,
                },
                NetTerminal {
                    bits: b.to_vec(),
                    is_source: false,
                    local_x: -40,
                    local_y: 10,
                    escape_x: -60,
                    escape_y: 10,
                },
                NetTerminal {
                    bits: gt.clone(),
                    is_source: true,
                    local_x: 0,
                    local_y: -10,
                    escape_x: 20,
                    escape_y: -10,
                },
                NetTerminal {
                    bits: eq.clone(),
                    is_source: true,
                    local_x: 0,
                    local_y: 0,
                    escape_x: 20,
                    escape_y: 0,
                },
                NetTerminal {
                    bits: lt.clone(),
                    is_source: true,
                    local_x: 0,
                    local_y: 10,
                    escape_x: 20,
                    escape_y: 10,
                },
            ],
        });
        let raw = match relation {
            "gt" | "le" => gt,
            "eq" | "ne" => eq,
            _ => lt,
        };
        if matches!(relation, "le" | "ne" | "ge") {
            self.gate("NOT Gate", &raw, None, None)
        } else {
            raw
        }
    }

    fn bool_reduce(&mut self, a: &[BitRef]) -> Vec<BitRef> {
        if a.len() == 1 {
            a.to_vec()
        } else {
            let zero = Self::constant_bits(0, a.len());
            self.compare(a, &zero, "ne", false)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn lower_module(
    mod_name: &str,
    mod_val: &JsonValue,
    all_modules: &serde_json::Map<String, JsonValue>,
    sub_ports_cache: &HashMap<String, Vec<(String, String, u8)>>,
    existing_circuits: &HashMap<String, Circuit>,
    undefined: UndefinedPolicy,
    registry: &FactoryRegistry,
) -> Result<(Circuit, Vec<(String, String, u8)>, Vec<String>), VerilogImportError> {
    let mut nl = NetlistBuilder::new(undefined);
    let warnings = Vec::new();
    let mut port_sig = Vec::new();

    // 1. Lower module ports -> Wiring/Pin (and inout Controlled Buffer)
    if let Some(ports_obj) = mod_val.get("ports").and_then(|v| v.as_object()) {
        for (pname, pval) in ports_obj {
            let dir = pval
                .get("direction")
                .and_then(|v| v.as_str())
                .unwrap_or("input");
            let bits = nl.parse_bits(
                pval.get("bits")
                    .and_then(|v| v.as_array())
                    .map(Vec::as_slice)
                    .unwrap_or(&[]),
            )?;
            let w = bits.len().clamp(1, 64) as u8;
            port_sig.push((pname.clone(), dir.to_string(), w));

            match dir {
                "input" => {
                    nl.elements.push(PendingElement {
                        lib: "Wiring".to_string(),
                        factory_name: "Pin".to_string(),
                        subcircuit_name: None,
                        attrs: vec![
                            ("type".to_string(), AttributeValue::Option("input".to_string())),
                            (StandardAttrs::WIDTH.to_string(), AttributeValue::BitWidth(BitWidth::create(w))),
                            (StandardAttrs::LABEL.to_string(), AttributeValue::String(pname.clone())),
                            (StandardAttrs::FACING.to_string(), AttributeValue::Direction(Direction::East)),
                        ],
                        terms: vec![NetTerminal {
                            bits,
                            is_source: true,
                            local_x: 0,
                            local_y: 0,
                            escape_x: 20,
                            escape_y: 0,
                        }],
                    });
                }
                "output" => {
                    nl.elements.push(PendingElement {
                        lib: "Wiring".to_string(),
                        factory_name: "Pin".to_string(),
                        subcircuit_name: None,
                        attrs: vec![
                            ("type".to_string(), AttributeValue::Option("output".to_string())),
                            (StandardAttrs::WIDTH.to_string(), AttributeValue::BitWidth(BitWidth::create(w))),
                            (StandardAttrs::LABEL.to_string(), AttributeValue::String(pname.clone())),
                            (StandardAttrs::FACING.to_string(), AttributeValue::Direction(Direction::West)),
                        ],
                        terms: vec![NetTerminal {
                            bits,
                            is_source: false,
                            local_x: 0,
                            local_y: 0,
                            escape_x: -20,
                            escape_y: 0,
                        }],
                    });
                }
                "inout" => {
                    // Split into <name>_in (tristate input) and <name>_out (output)
                    let mut drive_bits = nl.fresh(bits.len());
                    for (orig, drv) in bits.iter().zip(drive_bits.iter()) {
                        if let (BitRef::Net(o), BitRef::Net(d)) = (orig, drv) {
                            nl.inout_drives.insert(*o, *d);
                        }
                    }
                    let _ = &mut drive_bits;
                    nl.elements.push(PendingElement {
                        lib: "Wiring".to_string(),
                        factory_name: "Pin".to_string(),
                        subcircuit_name: None,
                        attrs: vec![
                            ("type".to_string(), AttributeValue::Option("input".to_string())),
                            ("behavior".to_string(), AttributeValue::Option("tristate".to_string())),
                            (StandardAttrs::WIDTH.to_string(), AttributeValue::BitWidth(BitWidth::create(w))),
                            (StandardAttrs::LABEL.to_string(), AttributeValue::String(format!("{pname}_in"))),
                            (StandardAttrs::FACING.to_string(), AttributeValue::Direction(Direction::East)),
                        ],
                        terms: vec![NetTerminal {
                            bits: bits.clone(),
                            is_source: true,
                            local_x: 0,
                            local_y: 0,
                            escape_x: 20,
                            escape_y: 0,
                        }],
                    });
                    nl.elements.push(PendingElement {
                        lib: "Wiring".to_string(),
                        factory_name: "Pin".to_string(),
                        subcircuit_name: None,
                        attrs: vec![
                            ("type".to_string(), AttributeValue::Option("output".to_string())),
                            (StandardAttrs::WIDTH.to_string(), AttributeValue::BitWidth(BitWidth::create(w))),
                            (StandardAttrs::LABEL.to_string(), AttributeValue::String(format!("{pname}_out"))),
                            (StandardAttrs::FACING.to_string(), AttributeValue::Direction(Direction::West)),
                        ],
                        terms: vec![NetTerminal {
                            bits: drive_bits,
                            is_source: false,
                            local_x: 0,
                            local_y: 0,
                            escape_x: -20,
                            escape_y: 0,
                        }],
                    });
                }
                _ => {}
            }
        }
    }

    // 2. Lower cells
    if let Some(cells_obj) = mod_val.get("cells").and_then(|v| v.as_object()) {
        for (cname, cell) in cells_obj {
            let ctype = cell
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if ctype == "$scopeinfo" {
                continue;
            }
            if all_modules.contains_key(ctype) {
                // Subcircuit instantiation
                let sub_circ = existing_circuits.get(ctype).ok_or_else(|| {
                    VerilogImportError(format!("Missing submodule circuit '{ctype}'"))
                })?;
                let sub_ports = sub_circ.subcircuit_ports(Direction::East);
                let conns = cell.get("connections").and_then(|v| v.as_object());
                let mut terms = Vec::new();
                for (rel_loc, _pid, is_input, _bw, lbl) in sub_ports {
                    let conn_val = conns.and_then(|m| {
                        m.get(&lbl).or_else(|| {
                            lbl.strip_suffix("_in")
                                .or_else(|| lbl.strip_suffix("_out"))
                                .and_then(|base| m.get(base))
                        })
                    });
                    let bits = conn_val
                        .and_then(|v| v.as_array())
                        .map(|a| nl.parse_bits(a))
                        .transpose()?
                        .unwrap_or_default();
                    if bits.is_empty() {
                        continue;
                    }
                    terms.push(NetTerminal {
                        bits,
                        is_source: !is_input,
                        local_x: rel_loc.x,
                        local_y: rel_loc.y,
                        escape_x: if is_input { rel_loc.x - 20 } else { rel_loc.x + 20 },
                        escape_y: rel_loc.y,
                    });
                }
                nl.elements.push(PendingElement {
                    lib: String::new(),
                    factory_name: ctype.to_string(),
                    subcircuit_name: Some(ctype.to_string()),
                    attrs: vec![(
                        StandardAttrs::LABEL.to_string(),
                        AttributeValue::String(cname.clone()),
                    )],
                    terms,
                });
                let _ = sub_ports_cache;
                continue;
            }

            lower_yosys_cell(&mut nl, cell)?;
        }
    }

    // 3. Emit Circuit, placing components on grid and connecting via Splitters + Tunnels
    let mut circ = Circuit::new(mod_name);
    let circ_ref_snapshots: HashMap<String, Circuit> = existing_circuits.clone();
    let splitter_factory = registry
        .get(Some("Wiring"), "Splitter")
        .ok_or_else(|| VerilogImportError("Missing Wiring/Splitter factory".to_string()))?;
    let tunnel_factory = registry
        .get(Some("Wiring"), "Tunnel")
        .ok_or_else(|| VerilogImportError("Missing Wiring/Tunnel factory".to_string()))?;
    let const_factory = registry
        .get(Some("Wiring"), "Constant")
        .ok_or_else(|| VerilogImportError("Missing Wiring/Constant factory".to_string()))?;

    let cols = ((nl.elements.len() as f64).sqrt().ceil() as usize).max(1);
    let mut emitted_const_0 = false;
    let mut emitted_const_1 = false;

    let mut ensure_const_tunnel = |circ: &mut Circuit, bit: &BitRef| -> String {
        match bit {
            BitRef::Zero => {
                if !emitted_const_0 {
                    emitted_const_0 = true;
                    let mut cattrs = const_factory.default_attributes();
                    cattrs.set("value", AttributeValue::HexU64(0));
                    circ.add_component(const_factory.clone(), Location::new(40, -100), cattrs);
                    let mut tattrs = tunnel_factory.default_attributes();
                    tattrs.set(StandardAttrs::LABEL, AttributeValue::String("k_0".to_string()));
                    circ.add_component(tunnel_factory.clone(), Location::new(60, -100), tattrs);
                    circ.add_wire(Wire::new(Location::new(40, -100), Location::new(60, -100)));
                }
                "k_0".to_string()
            }
            _ => {
                if !emitted_const_1 {
                    emitted_const_1 = true;
                    let mut cattrs = const_factory.default_attributes();
                    cattrs.set("value", AttributeValue::HexU64(1));
                    circ.add_component(const_factory.clone(), Location::new(40, -140), cattrs);
                    let mut tattrs = tunnel_factory.default_attributes();
                    tattrs.set(StandardAttrs::LABEL, AttributeValue::String("k_1".to_string()));
                    circ.add_component(tunnel_factory.clone(), Location::new(60, -140), tattrs);
                    circ.add_wire(Wire::new(Location::new(40, -140), Location::new(60, -140)));
                }
                "k_1".to_string()
            }
        }
    };

    let mut bus_counter = 0usize;
    let mut known_source_buses: HashMap<Vec<BitRef>, String> = HashMap::new();
    let mut pending_sinks: Vec<(Vec<BitRef>, Location)> = Vec::new();
    let mut src_splitter_y = -200i32;

    for (idx, elem) in nl.elements.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let base_x = 400 + (col as i32) * 500;
        let base_y = 200 + (row as i32) * 400;

        let factory: Arc<dyn logisim_core::ComponentFactory> = if let Some(sub) = &elem.subcircuit_name {
            let sub_c = circ_ref_snapshots.get(sub).ok_or_else(|| {
                VerilogImportError(format!("Missing subcircuit '{sub}'"))
            })?;
            Arc::new(SubcircuitFactory::from_circuit(sub_c, Direction::East))
        } else {
            registry
                .get(Some(elem.lib.as_str()), &elem.factory_name)
                .ok_or_else(|| {
                    VerilogImportError(format!(
                        "Missing factory '{}/{}'",
                        elem.lib, elem.factory_name
                    ))
                })?
        };

        let mut attrs = factory.default_attributes();
        for (k, v) in &elem.attrs {
            attrs.set(k.clone(), v.clone());
        }
        factory.configure(&mut attrs, None);
        let comp_loc = Location::new(base_x, base_y);
        circ.add_component(factory, comp_loc, attrs);

        for term in &elem.terms {
            let p_loc = comp_loc.translate(term.local_x, term.local_y);
            let e_loc = comp_loc.translate(term.escape_x, term.escape_y);
            if e_loc != p_loc {
                if p_loc.x == e_loc.x || p_loc.y == e_loc.y {
                    circ.add_wire(Wire::new(p_loc, e_loc));
                } else {
                    let mid = Location::new(e_loc.x, p_loc.y);
                    circ.add_wires_raw([Wire::new(p_loc, mid), Wire::new(mid, e_loc)]);
                }
            }

            if term.is_source {
                let resolved: Vec<BitRef> =
                    term.bits.iter().map(|b| nl.resolve_bit(b)).collect();
                if resolved.len() == 1 {
                    let tname = bit_tunnel_name(&resolved[0]);
                    let mut tattrs = tunnel_factory.default_attributes();
                    tattrs.set(StandardAttrs::LABEL, AttributeValue::String(tname));
                    circ.add_component(tunnel_factory.clone(), e_loc, tattrs);
                } else {
                    let bname = known_source_buses
                        .entry(resolved.clone())
                        .or_insert_with(|| {
                            let n = format!("sb_{bus_counter}");
                            bus_counter += 1;
                            n
                        })
                        .clone();
                    let mut tattrs = tunnel_factory.default_attributes();
                    tattrs.set(
                        StandardAttrs::WIDTH,
                        AttributeValue::BitWidth(BitWidth::create(resolved.len() as u8)),
                    );
                    tattrs.set(StandardAttrs::LABEL, AttributeValue::String(bname.clone()));
                    circ.add_component(tunnel_factory.clone(), e_loc, tattrs);

                    // Split multi-bit source bus into individual bit tunnels n_<id>
                    let w = resolved.len() as u8;
                    let sp_loc = Location::new(-600, src_splitter_y);
                    src_splitter_y -= (w as i32) * 10 + 60;
                    let mut sattrs = splitter_factory.default_attributes();
                    sattrs.set("incoming", AttributeValue::BitWidth(BitWidth::create(w)));
                    sattrs.set("fanout", AttributeValue::Int(w as i32));
                    splitter_factory.configure(&mut sattrs, None);
                    let sp_id = circ.add_component(splitter_factory.clone(), sp_loc, sattrs);
                    let mut src_tun = tunnel_factory.default_attributes();
                    src_tun.set(StandardAttrs::WIDTH, AttributeValue::BitWidth(BitWidth::create(w)));
                    src_tun.set(StandardAttrs::LABEL, AttributeValue::String(bname));
                    circ.add_component(tunnel_factory.clone(), sp_loc, src_tun);

                    let sp_ports = circ.get_component(sp_id).unwrap().ports();
                    for (bi, bit) in resolved.iter().enumerate() {
                        if matches!(bit, BitRef::Net(_)) {
                            let p = sp_ports[bi + 1].location;
                            let dx = 20 + ((bi as i32 % 4) * 30);
                            let tloc = p.translate(dx, 0);
                            circ.add_wire(Wire::new(p, tloc));
                            let mut bt = tunnel_factory.default_attributes();
                            bt.set(StandardAttrs::LABEL, AttributeValue::String(bit_tunnel_name(bit)));
                            circ.add_component(tunnel_factory.clone(), tloc, bt);
                        }
                    }
                }
            } else {
                pending_sinks.push((term.bits.clone(), e_loc));
            }
        }
    }

    // Wire up all sinks
    let mut sink_splitter_y = -200i32;
    for (raw_bits, e_loc) in pending_sinks {
        let resolved: Vec<BitRef> = raw_bits.iter().map(|b| nl.resolve_bit(b)).collect();
        if resolved.len() == 1 {
            let b = &resolved[0];
            let lbl = match b {
                BitRef::Zero | BitRef::One => ensure_const_tunnel(&mut circ, b),
                BitRef::Net(_) => bit_tunnel_name(b),
                BitRef::Z | BitRef::X => continue, // leave floating
            };
            let mut tattrs = tunnel_factory.default_attributes();
            tattrs.set(StandardAttrs::LABEL, AttributeValue::String(lbl));
            circ.add_component(tunnel_factory.clone(), e_loc, tattrs);
        } else if let Some(existing_bus) = known_source_buses.get(&resolved) {
            let mut tattrs = tunnel_factory.default_attributes();
            tattrs.set(
                StandardAttrs::WIDTH,
                AttributeValue::BitWidth(BitWidth::create(resolved.len() as u8)),
            );
            tattrs.set(StandardAttrs::LABEL, AttributeValue::String(existing_bus.clone()));
            circ.add_component(tunnel_factory.clone(), e_loc, tattrs);
        } else if resolved
            .iter()
            .all(|b| matches!(b, BitRef::Zero | BitRef::One))
        {
            let mut val = 0u64;
            for (i, b) in resolved.iter().enumerate() {
                if *b == BitRef::One && i < 64 {
                    val |= 1u64 << i;
                }
            }
            let mut cattrs = const_factory.default_attributes();
            cattrs.set(
                StandardAttrs::WIDTH,
                AttributeValue::BitWidth(BitWidth::create(resolved.len() as u8)),
            );
            cattrs.set("value", AttributeValue::HexU64(val));
            circ.add_component(const_factory.clone(), e_loc, cattrs);
        } else {
            // Reassemble slice/concat via Splitter
            let w = resolved.len() as u8;
            let bname = format!("kb_{bus_counter}");
            bus_counter += 1;

            let mut tattrs = tunnel_factory.default_attributes();
            tattrs.set(StandardAttrs::WIDTH, AttributeValue::BitWidth(BitWidth::create(w)));
            tattrs.set(StandardAttrs::LABEL, AttributeValue::String(bname.clone()));
            circ.add_component(tunnel_factory.clone(), e_loc, tattrs);

            let sp_loc = Location::new(-200, sink_splitter_y);
            sink_splitter_y -= (w as i32) * 10 + 60;
            let mut sattrs = splitter_factory.default_attributes();
            sattrs.set("incoming", AttributeValue::BitWidth(BitWidth::create(w)));
            sattrs.set("fanout", AttributeValue::Int(w as i32));
            splitter_factory.configure(&mut sattrs, None);
            let sp_id = circ.add_component(splitter_factory.clone(), sp_loc, sattrs);

            let mut comb_tun = tunnel_factory.default_attributes();
            comb_tun.set(StandardAttrs::WIDTH, AttributeValue::BitWidth(BitWidth::create(w)));
            comb_tun.set(StandardAttrs::LABEL, AttributeValue::String(bname));
            circ.add_component(tunnel_factory.clone(), sp_loc, comb_tun);

            let sp_ports = circ.get_component(sp_id).unwrap().ports();
            for (bi, bit) in resolved.iter().enumerate() {
                let lbl = match bit {
                    BitRef::Zero | BitRef::One => ensure_const_tunnel(&mut circ, bit),
                    BitRef::Net(_) => bit_tunnel_name(bit),
                    BitRef::Z | BitRef::X => continue,
                };
                let p = sp_ports[bi + 1].location;
                let dx = 20 + ((bi as i32 % 4) * 30);
                let tloc = p.translate(dx, 0);
                circ.add_wire(Wire::new(p, tloc));
                let mut bt = tunnel_factory.default_attributes();
                bt.set(StandardAttrs::LABEL, AttributeValue::String(lbl));
                circ.add_component(tunnel_factory.clone(), tloc, bt);
            }
        }
    }

    circ.repair_wires();
    let _ = ComponentSpecialKind::Normal;
    Ok((circ, port_sig, warnings))
}

fn bit_tunnel_name(b: &BitRef) -> String {
    match b {
        BitRef::Net(id) => {
            if *id >= 0 {
                format!("n_{id}")
            } else {
                format!("nt_{}", -*id)
            }
        }
        BitRef::Zero => "k_0".to_string(),
        BitRef::One => "k_1".to_string(),
        BitRef::Z => "k_z".to_string(),
        BitRef::X => "k_x".to_string(),
    }
}

fn parse_json_bits(arr: &[JsonValue], undefined: UndefinedPolicy) -> Result<Vec<BitRef>, VerilogImportError> {
    let mut out = Vec::with_capacity(arr.len());
    for v in arr {
        if let Some(n) = v.as_i64() {
            out.push(BitRef::Net(n));
        } else if let Some(s) = v.as_str() {
            match s {
                "0" => out.push(BitRef::Zero),
                "1" => out.push(BitRef::One),
                "z" | "Z" => out.push(BitRef::Z),
                "x" | "X" => match undefined {
                    UndefinedPolicy::Zero => out.push(BitRef::Zero),
                    UndefinedPolicy::One => out.push(BitRef::One),
                    UndefinedPolicy::Error => out.push(BitRef::X),
                },
                other => {
                    return Err(VerilogImportError(format!("Invalid bit literal '{other}'")));
                }
            }
        } else {
            return Err(VerilogImportError("Invalid bit entry in JSON".to_string()));
        }
    }
    Ok(out)
}

fn lower_yosys_cell(nl: &mut NetlistBuilder, cell: &JsonValue) -> Result<(), VerilogImportError> {
    let ctype = cell
        .get("type")
        .and_then(|v| v.as_str())
        .ok_or_else(|| VerilogImportError("Cell missing type".to_string()))?;
    let undef = nl.undefined;
    let get_conn = |name: &str| -> Result<Vec<BitRef>, VerilogImportError> {
        let arr = cell
            .get("connections")
            .and_then(|c| c.get(name))
            .and_then(|v| v.as_array())
            .ok_or_else(|| VerilogImportError(format!("Cell {ctype} missing connection '{name}'")))?;
        parse_json_bits(arr, undef)
    };
    let get_param = |name: &str, def: i64| -> i64 {
        cell.get("parameters")
            .and_then(|p| p.get(name))
            .and_then(json_as_i64)
            .unwrap_or(def)
    };

    if ctype == "$mem_v2" {
        return lower_mem_v2(nl, cell, &get_conn, &get_param);
    }

    if matches!(
        ctype,
        "$dff" | "$dffe" | "$adff" | "$adffe" | "$sdff" | "$sdffe" | "$sdffce" | "$dlatch" | "$adlatch"
    ) {
        let q = get_conn("Q")?;
        let mut d = get_conn("D")?;
        let w = q.len();
        let is_latch = matches!(ctype, "$dlatch" | "$adlatch");
        let pos = get_param(if is_latch { "EN_POLARITY" } else { "CLK_POLARITY" }, 1) != 0;
        let trigger = if is_latch {
            if pos { "high" } else { "low" }
        } else if pos {
            "rising"
        } else {
            "falling"
        };
        let clk = get_conn(if is_latch { "EN" } else { "CLK" })?;
        let clk_act = nl.active(&clk, true);
        let mut en = NetlistBuilder::constant_bits(1, 1);
        let mut clr = NetlistBuilder::constant_bits(0, 1);

        if matches!(ctype, "$dffe" | "$adffe" | "$sdffe" | "$sdffce") {
            let en_raw = get_conn("EN")?;
            en = nl.active(&en_raw, get_param("EN_POLARITY", 1) != 0);
        }
        if matches!(ctype, "$sdff" | "$sdffe" | "$sdffce") {
            let srst_raw = get_conn("SRST")?;
            let reset = nl.active(&srst_raw, get_param("SRST_POLARITY", 1) != 0);
            let srst_val = NetlistBuilder::constant_bits(get_param("SRST_VALUE", 0) as u64, w);
            d = nl.mux(&d, &srst_val, &reset, None);
            if ctype == "$sdffe" {
                en = nl.gate("OR Gate", &en, Some(&reset), None);
            }
        }
        let mut storage = q.clone();
        if matches!(ctype, "$adff" | "$adffe" | "$adlatch") {
            let arst_raw = get_conn("ARST")?;
            clr = nl.active(&arst_raw, get_param("ARST_POLARITY", 1) != 0);
            let rval = get_param("ARST_VALUE", 0);
            if rval != 0 {
                let mask = NetlistBuilder::constant_bits(rval as u64, w);
                d = nl.gate("XOR Gate", &d, Some(&mask), None);
                storage = nl.fresh(w);
                nl.gate("XOR Gate", &storage, Some(&mask), Some(q));
            }
        }

        nl.elements.push(PendingElement {
            lib: "Memory".to_string(),
            factory_name: "Register".to_string(),
            subcircuit_name: None,
            attrs: vec![
                (StandardAttrs::WIDTH.to_string(), AttributeValue::BitWidth(BitWidth::create(w as u8))),
                (StandardAttrs::APPEARANCE.to_string(), AttributeValue::Option("logisim_evolution".to_string())),
                (StandardAttrs::TRIGGER.to_string(), AttributeValue::Option(trigger.to_string())),
            ],
            terms: vec![
                NetTerminal {
                    bits: d,
                    is_source: false,
                    local_x: 0,
                    local_y: 30,
                    escape_x: -20,
                    escape_y: 30,
                },
                NetTerminal {
                    bits: storage,
                    is_source: true,
                    local_x: 60,
                    local_y: 30,
                    escape_x: 80,
                    escape_y: 30,
                },
                NetTerminal {
                    bits: clk_act,
                    is_source: false,
                    local_x: 0,
                    local_y: 70,
                    escape_x: -20,
                    escape_y: 70,
                },
                NetTerminal {
                    bits: clr,
                    is_source: false,
                    local_x: 30,
                    local_y: 90,
                    escape_x: 30,
                    escape_y: 110,
                },
                NetTerminal {
                    bits: en,
                    is_source: false,
                    local_x: 0,
                    local_y: 50,
                    escape_x: -20,
                    escape_y: 50,
                },
            ],
        });
        return Ok(());
    }

    let y = cell
        .get("connections")
        .and_then(|c| c.get("Y"))
        .and_then(|v| v.as_array())
        .map(|a| parse_json_bits(a, undef))
        .transpose()?
        .unwrap_or_default();
    let width = y.len();

    match ctype {
        "$tribuf" | "$_TBUF_" => {
            let a = get_conn("A")?;
            let en = get_conn(if ctype == "$tribuf" { "EN" } else { "E" })?;
            nl.elements.push(PendingElement {
                lib: "Gates".to_string(),
                factory_name: "Controlled Buffer".to_string(),
                subcircuit_name: None,
                attrs: vec![(
                    StandardAttrs::WIDTH.to_string(),
                    AttributeValue::BitWidth(BitWidth::create(width as u8)),
                )],
                terms: vec![
                    NetTerminal {
                        bits: a,
                        is_source: false,
                        local_x: -20,
                        local_y: 0,
                        escape_x: -40,
                        escape_y: 0,
                    },
                    NetTerminal {
                        bits: en,
                        is_source: false,
                        local_x: -10,
                        local_y: 10,
                        escape_x: -10,
                        escape_y: 30,
                    },
                    NetTerminal {
                        bits: y,
                        is_source: true,
                        local_x: 0,
                        local_y: 0,
                        escape_x: 20,
                        escape_y: 0,
                    },
                ],
            });
        }
        "$add" | "$sub" | "$mul" | "$div" | "$mod" | "$and" | "$or" | "$xor" | "$xnor" | "$not"
        | "$pos" | "$neg" => {
            let unary = matches!(ctype, "$not" | "$pos" | "$neg");
            let signed = get_param("A_SIGNED", 0) != 0 && (unary || get_param("B_SIGNED", 0) != 0);
            let a_raw = get_conn("A")?;
            let a = nl.extend(&a_raw, width, signed);
            if ctype == "$pos" {
                nl.alias(&a, &y)?;
            } else if ctype == "$not" {
                nl.gate("NOT Gate", &a, None, Some(y));
            } else if ctype == "$neg" {
                let zero = NetlistBuilder::constant_bits(0, width);
                nl.arithmetic("Subtractor", &zero, &a, &y, None);
            } else {
                let b_raw = get_conn("B")?;
                let b = nl.extend(&b_raw, width, signed);
                let mode = if signed { "twosComplement" } else { "unsigned" };
                match ctype {
                    "$add" => nl.arithmetic("Adder", &a, &b, &y, None),
                    "$sub" => nl.arithmetic("Subtractor", &a, &b, &y, None),
                    "$mul" => nl.arithmetic("Multiplier", &a, &b, &y, Some(mode)),
                    "$div" => nl.arithmetic("Divider", &a, &b, &y, Some(mode)),
                    "$mod" => nl.arithmetic("Mod", &a, &b, &y, Some(mode)),
                    "$and" => { nl.gate("AND Gate", &a, Some(&b), Some(y)); }
                    "$or" => { nl.gate("OR Gate", &a, Some(&b), Some(y)); }
                    "$xor" => { nl.gate("XOR Gate", &a, Some(&b), Some(y)); }
                    _ => { nl.gate("XNOR Gate", &a, Some(&b), Some(y)); }
                }
            }
        }
        "$_BUF_" => {
            let a = get_conn("A")?;
            nl.alias(&a, &y)?;
        }
        "$_NOT_" => {
            let a = get_conn("A")?;
            nl.gate("NOT Gate", &a, None, Some(y));
        }
        "$_AND_" | "$_OR_" | "$_XOR_" | "$_XNOR_" | "$_NAND_" | "$_NOR_" => {
            let a = get_conn("A")?;
            let b = get_conn("B")?;
            let gname = match ctype {
                "$_AND_" => "AND Gate",
                "$_OR_" => "OR Gate",
                "$_XOR_" => "XOR Gate",
                "$_XNOR_" => "XNOR Gate",
                "$_NAND_" => "NAND Gate",
                _ => "NOR Gate",
            };
            nl.gate(gname, &a, Some(&b), Some(y));
        }
        "$mux" | "$_MUX_" => {
            let a = get_conn("A")?;
            let b = get_conn("B")?;
            let s = get_conn("S")?;
            nl.mux(&a, &b, &s, Some(y));
        }
        "$bmux" => {
            let a = get_conn("A")?;
            let s = get_conn("S")?;
            if s.is_empty() {
                nl.alias(&a, &y)?;
            } else {
                let count = 1usize << s.len();
                let mut inputs = Vec::with_capacity(count);
                for i in 0..count {
                    inputs.push(a[i * width..(i + 1) * width].to_vec());
                }
                nl.multi_mux(&inputs, &s, Some(y));
            }
        }
        "$pmux" => {
            let mut result = get_conn("A")?;
            let b = get_conn("B")?;
            let sel = get_conn("S")?;
            let mut seen = NetlistBuilder::constant_bits(0, 1);
            let mut invalid = NetlistBuilder::constant_bits(0, 1);
            for (i, s_bit) in sel.iter().enumerate() {
                let s = vec![s_bit.clone()];
                let both = nl.gate("AND Gate", &seen, Some(&s), None);
                invalid = nl.gate("OR Gate", &invalid, Some(&both), None);
                seen = nl.gate("OR Gate", &seen, Some(&s), None);
                let slice = b[i * width..(i + 1) * width].to_vec();
                result = nl.mux(&result, &slice, &s, None);
            }
            let def_val = if nl.undefined == UndefinedPolicy::One {
                u64::MAX
            } else {
                0
            };
            let fallback = NetlistBuilder::constant_bits(def_val, width);
            nl.mux(&result, &fallback, &invalid, Some(y));
        }
        "$demux" => {
            let a = get_conn("A")?;
            let s = get_conn("S")?;
            if s.is_empty() {
                nl.alias(&a, &y)?;
            } else {
                let count = 1usize << s.len();
                let ox = if count == 2 { 30 } else { 40 };
                let sy = if count == 2 { 20 } else { 5 * (count as i32) };
                let mut terms = vec![
                    NetTerminal {
                        bits: a.clone(),
                        is_source: false,
                        local_x: 0,
                        local_y: 0,
                        escape_x: -20,
                        escape_y: 0,
                    },
                    NetTerminal {
                        bits: s.clone(),
                        is_source: false,
                        local_x: 20,
                        local_y: sy,
                        escape_x: 20,
                        escape_y: sy + 20,
                    },
                ];
                for i in 0..count {
                    let row = if count == 2 {
                        -10 + 20 * (i as i32)
                    } else {
                        10 * (i as i32) - 5 * (count as i32)
                    };
                    terms.push(NetTerminal {
                        bits: y[i * a.len()..(i + 1) * a.len()].to_vec(),
                        is_source: true,
                        local_x: ox,
                        local_y: row,
                        escape_x: ox + 20,
                        escape_y: row,
                    });
                }
                nl.elements.push(PendingElement {
                    lib: "Plexers".to_string(),
                    factory_name: "Demultiplexer".to_string(),
                    subcircuit_name: None,
                    attrs: vec![
                        (StandardAttrs::WIDTH.to_string(), AttributeValue::BitWidth(BitWidth::create(a.len() as u8))),
                        ("select".to_string(), AttributeValue::BitWidth(BitWidth::create(s.len() as u8))),
                        ("enable".to_string(), AttributeValue::Bool(false)),
                        ("tristate".to_string(), AttributeValue::Bool(false)),
                        ("disabled".to_string(), AttributeValue::Option("0".to_string())),
                    ],
                    terms,
                });
            }
        }
        "$eq" | "$ne" | "$lt" | "$le" | "$gt" | "$ge" => {
            let a = get_conn("A")?;
            let b = get_conn("B")?;
            let size = a.len().max(b.len());
            let signed = get_param("A_SIGNED", 0) != 0 && get_param("B_SIGNED", 0) != 0;
            let ae = nl.extend(&a, size, signed);
            let be = nl.extend(&b, size, signed);
            let res = nl.compare(&ae, &be, &ctype[1..], signed);
            let ext = nl.extend(&res, width, false);
            nl.alias(&ext, &y)?;
        }
        "$logic_not" | "$logic_and" | "$logic_or" | "$reduce_bool" | "$reduce_or"
        | "$reduce_and" | "$reduce_xor" | "$reduce_xnor" => {
            let a = get_conn("A")?;
            let mut res = if matches!(ctype, "$reduce_xor" | "$reduce_xnor") {
                let mut acc = vec![a[0].clone()];
                for bit in &a[1..] {
                    acc = nl.gate("XOR Gate", &acc, Some(&[bit.clone()]), None);
                }
                if ctype == "$reduce_xnor" {
                    acc = nl.gate("NOT Gate", &acc, None, None);
                }
                acc
            } else if ctype == "$reduce_and" {
                let all_ones = NetlistBuilder::constant_bits(u64::MAX, a.len());
                nl.compare(&a, &all_ones, "eq", false)
            } else {
                let mut r = nl.bool_reduce(&a);
                if ctype == "$logic_not" {
                    r = nl.gate("NOT Gate", &r, None, None);
                }
                if matches!(ctype, "$logic_and" | "$logic_or") {
                    let b = get_conn("B")?;
                    let rb = nl.bool_reduce(&b);
                    let g = if ctype == "$logic_and" {
                        "AND Gate"
                    } else {
                        "OR Gate"
                    };
                    r = nl.gate(g, &r, Some(&rb), None);
                }
                r
            };
            res = nl.extend(&res, width, false);
            nl.alias(&res, &y)?;
        }
        "$shl" | "$sshl" | "$shr" | "$sshr" => {
            let a_raw = get_conn("A")?;
            let shift = get_conn("B")?;
            let signed = get_param("A_SIGNED", 0) != 0;
            let arith = ctype == "$sshr" && signed;
            let size = a_raw.len().max(width);
            let a = nl.extend(&a_raw, size, signed);
            let sbits = (32 - ((size - 1) as u32).leading_zeros()).max(1) as usize;
            let small = nl.extend(&shift, sbits, false);
            let mut result = nl.fresh(size);
            let shift_mode = if arith {
                "ar"
            } else if ctype.ends_with("shr") {
                "lr"
            } else {
                "ll"
            };
            nl.elements.push(PendingElement {
                lib: "Arithmetic".to_string(),
                factory_name: "Shifter".to_string(),
                subcircuit_name: None,
                attrs: vec![
                    (StandardAttrs::WIDTH.to_string(), AttributeValue::BitWidth(BitWidth::create(size as u8))),
                    ("shift".to_string(), AttributeValue::Option(shift_mode.to_string())),
                ],
                terms: vec![
                    NetTerminal {
                        bits: a.clone(),
                        is_source: false,
                        local_x: -40,
                        local_y: -10,
                        escape_x: -60,
                        escape_y: -10,
                    },
                    NetTerminal {
                        bits: small,
                        is_source: false,
                        local_x: -40,
                        local_y: 10,
                        escape_x: -60,
                        escape_y: 10,
                    },
                    NetTerminal {
                        bits: result.clone(),
                        is_source: true,
                        local_x: 0,
                        local_y: 0,
                        escape_x: 20,
                        escape_y: 0,
                    },
                ],
            });
            if shift.len() > sbits {
                let fill = if arith {
                    vec![a.last().unwrap().clone(); size]
                } else {
                    NetlistBuilder::constant_bits(0, size)
                };
                let overflow = nl.bool_reduce(&shift[sbits..]);
                result = nl.mux(&result, &fill, &overflow, None);
            }
            nl.alias(&result[..width], &y)?;
        }
        "$slice" => {
            let offset = get_param("OFFSET", 0) as usize;
            let a = get_conn("A")?;
            if offset + width > a.len() {
                return Err(VerilogImportError("$slice out of range".to_string()));
            }
            nl.alias(&a[offset..offset + width], &y)?;
        }
        "$concat" => {
            let mut combined = get_conn("A")?;
            combined.extend(get_conn("B")?);
            nl.alias(&combined, &y)?;
        }
        other => {
            return Err(VerilogImportError(format!(
                "Unsupported Yosys cell type '{other}'"
            )));
        }
    }
    Ok(())
}

fn lower_mem_v2(
    nl: &mut NetlistBuilder,
    cell: &JsonValue,
    get_conn: &impl Fn(&str) -> Result<Vec<BitRef>, VerilogImportError>,
    get_param: &impl Fn(&str, i64) -> i64,
) -> Result<(), VerilogImportError> {
    let width = get_param("WIDTH", 8) as usize;
    let size = get_param("SIZE", 1) as usize;
    let abits = get_param("ABITS", 1) as usize;
    let offset = get_param("OFFSET", 0) as u64;
    let reads = get_param("RD_PORTS", 1) as usize;
    let writes = get_param("WR_PORTS", 0) as usize;
    let aw = ((32 - ((size.max(2) - 1) as u32).leading_zeros()).max(2)) as u8;

    let build_addr = |nl: &mut NetlistBuilder, bits: &[BitRef]| -> (Vec<BitRef>, Vec<BitRef>) {
        let mut min_val = 0u128;
        let mut max_val = 0u128;
        for (i, b) in bits.iter().enumerate() {
            if *b == BitRef::One {
                min_val |= 1u128 << i;
            }
            if *b != BitRef::Zero {
                max_val |= 1u128 << i;
            }
        }
        let mut valid = NetlistBuilder::constant_bits(1, 1);
        if min_val < offset as u128 {
            let lo = NetlistBuilder::constant_bits(offset, bits.len());
            valid = nl.compare(bits, &lo, "ge", false);
        }
        if max_val >= (offset as u128) + (size as u128) {
            let hi = NetlistBuilder::constant_bits(offset + size as u64, bits.len());
            let upper = nl.compare(bits, &hi, "lt", false);
            valid = if valid == NetlistBuilder::constant_bits(1, 1) {
                upper
            } else {
                nl.gate("AND Gate", &valid, Some(&upper), None)
            };
        }
        let adjusted = if offset != 0 {
            let sub = nl.fresh(bits.len());
            let off_c = NetlistBuilder::constant_bits(offset, bits.len());
            nl.arithmetic("Subtractor", bits, &off_c, &sub, None);
            sub
        } else {
            bits.to_vec()
        };
        (nl.extend(&adjusted, aw as usize, false), valid)
    };

    let emit_output = |nl: &mut NetlistBuilder, raw: &[BitRef], valid: &[BitRef], target: &[BitRef]| -> Result<(), VerilogImportError> {
        if valid == NetlistBuilder::constant_bits(1, 1).as_slice() {
            nl.alias(raw, target)?;
        } else {
            let def_val = if nl.undefined == UndefinedPolicy::One {
                u64::MAX
            } else {
                0
            };
            let fallback = NetlistBuilder::constant_bits(def_val, raw.len());
            nl.mux(&fallback, raw, valid, Some(target.to_vec()));
        }
        Ok(())
    };

    let read_bits = get_conn("RD_ADDR")?;
    let outputs = get_conn("RD_DATA")?;

    if writes == 0 {
        let raw_init = cell
            .get("parameters")
            .and_then(|p| p.get("INIT"))
            .and_then(|v| v.as_str())
            .unwrap_or("x");
        let total_bits = width * size;
        let fill = if raw_init.starts_with('x') || raw_init.starts_with('z') {
            raw_init.chars().next().unwrap()
        } else {
            '0'
        };
        let mut init_str = if raw_init.len() < total_bits {
            format!(
                "{}{}",
                fill.to_string().repeat(total_bits - raw_init.len()),
                raw_init
            )
        } else {
            raw_init[raw_init.len() - total_bits..].to_string()
        };
        let rep = match nl.undefined {
            UndefinedPolicy::One => "1",
            _ => "0",
        };
        init_str = init_str.replace('x', rep).replace('z', rep);

        let mut mem = logisim_data::MemContents::new(aw, width as u8, false);
        for i in 0..size {
            let end = init_str.len() - i * width;
            let start = end - width;
            let slice = &init_str[start..end];
            let val = u64::from_str_radix(slice, 2).unwrap_or(0);
            mem.set(i, val);
        }

        for i in 0..reads {
            let (addr_bits, valid) = build_addr(nl, &read_bits[i * abits..(i + 1) * abits]);
            let raw = nl.fresh(width);
            nl.elements.push(PendingElement {
                lib: "Memory".to_string(),
                factory_name: "ROM".to_string(),
                subcircuit_name: None,
                attrs: vec![
                    ("addrWidth".to_string(), AttributeValue::BitWidth(BitWidth::create(aw))),
                    ("dataWidth".to_string(), AttributeValue::BitWidth(BitWidth::create(width as u8))),
                    (StandardAttrs::APPEARANCE.to_string(), AttributeValue::Option("classic".to_string())),
                    ("line".to_string(), AttributeValue::Option("single".to_string())),
                    ("contents".to_string(), AttributeValue::MemContents(mem.clone())),
                ],
                terms: vec![
                    NetTerminal {
                        bits: addr_bits,
                        is_source: false,
                        local_x: 0,
                        local_y: 10,
                        escape_x: -20,
                        escape_y: 10,
                    },
                    NetTerminal {
                        bits: raw.clone(),
                        is_source: true,
                        local_x: 240,
                        local_y: 60,
                        escape_x: 260,
                        escape_y: 60,
                    },
                ],
            });
            emit_output(nl, &raw, &valid, &outputs[i * width..(i + 1) * width])?;
        }
        return Ok(());
    }

    let write_bits = get_conn("WR_ADDR")?;
    let (wa_bits, wa_valid) = build_addr(nl, &write_bits);
    let data = get_conn("WR_DATA")?;
    let enable = get_conn("WR_EN")?;
    let clock = get_conn("WR_CLK")?;
    let trig = if get_param("WR_CLK_POLARITY", 1) != 0 {
        "rising"
    } else {
        "falling"
    };

    for i in 0..reads {
        let r_slice = &read_bits[i * abits..(i + 1) * abits];
        let (ra_bits, ra_valid) = build_addr(nl, r_slice);
        let mut raw = Vec::new();
        let mut start = 0usize;
        while start < width {
            let mut end = start + 1;
            while end < width && enable[end] == enable[start] {
                end += 1;
            }
            let bank_w = end - start;
            let q = nl.fresh(bank_w);
            raw.extend(q.clone());
            let mut we = vec![enable[start].clone()];
            if wa_valid != NetlistBuilder::constant_bits(1, 1) {
                we = nl.gate("AND Gate", &we, Some(&wa_valid), None);
            }
            let base_attrs = vec![
                ("addrWidth".to_string(), AttributeValue::BitWidth(BitWidth::create(aw))),
                ("dataWidth".to_string(), AttributeValue::BitWidth(BitWidth::create(bank_w as u8))),
                (StandardAttrs::APPEARANCE.to_string(), AttributeValue::Option("classic".to_string())),
                ("enables".to_string(), AttributeValue::Option("line".to_string())),
                ("line".to_string(), AttributeValue::Option("single".to_string())),
                ("databus".to_string(), AttributeValue::Option("bibus".to_string())),
                (StandardAttrs::TRIGGER.to_string(), AttributeValue::Option(trig.to_string())),
                ("clearpin".to_string(), AttributeValue::Bool(false)),
                ("type".to_string(), AttributeValue::Option("volatile".to_string())),
            ];
            if write_bits == r_slice {
                nl.elements.push(PendingElement {
                    lib: "Memory".to_string(),
                    factory_name: "RAM".to_string(),
                    subcircuit_name: None,
                    attrs: base_attrs,
                    terms: vec![
                        NetTerminal { bits: wa_bits.clone(), is_source: false, local_x: 0, local_y: 10, escape_x: -20, escape_y: 10 },
                        NetTerminal { bits: q, is_source: true, local_x: 240, local_y: 60, escape_x: 260, escape_y: 60 },
                        NetTerminal { bits: data[start..end].to_vec(), is_source: false, local_x: 0, local_y: 60, escape_x: -20, escape_y: 60 },
                        NetTerminal { bits: we, is_source: false, local_x: 0, local_y: 30, escape_x: -20, escape_y: 30 },
                        NetTerminal { bits: clock.clone(), is_source: false, local_x: 0, local_y: 40, escape_x: -20, escape_y: 40 },
                    ],
                });
            } else {
                nl.elements.push(PendingElement {
                    lib: "Memory".to_string(),
                    factory_name: "DualRAM".to_string(),
                    subcircuit_name: None,
                    attrs: base_attrs,
                    terms: vec![
                        NetTerminal { bits: wa_bits.clone(), is_source: false, local_x: 0, local_y: 10, escape_x: -20, escape_y: 10 },
                        NetTerminal { bits: ra_bits.clone(), is_source: false, local_x: 0, local_y: 110, escape_x: -20, escape_y: 110 },
                        NetTerminal { bits: q, is_source: true, local_x: 240, local_y: 160, escape_x: 260, escape_y: 160 },
                        NetTerminal { bits: data[start..end].to_vec(), is_source: false, local_x: 0, local_y: 60, escape_x: -20, escape_y: 60 },
                        NetTerminal { bits: NetlistBuilder::constant_bits(0, bank_w), is_source: false, local_x: 0, local_y: 160, escape_x: -20, escape_y: 160 },
                        NetTerminal { bits: we, is_source: false, local_x: 0, local_y: 30, escape_x: -20, escape_y: 30 },
                        NetTerminal { bits: NetlistBuilder::constant_bits(0, 1), is_source: false, local_x: 0, local_y: 130, escape_x: -20, escape_y: 130 },
                        NetTerminal { bits: clock.clone(), is_source: false, local_x: 0, local_y: 40, escape_x: -20, escape_y: 40 },
                        NetTerminal { bits: NetlistBuilder::constant_bits(0, 1), is_source: false, local_x: 0, local_y: 140, escape_x: -20, escape_y: 140 },
                    ],
                });
            }
            start = end;
        }
        emit_output(nl, &raw, &ra_valid, &outputs[i * width..(i + 1) * width])?;
    }

    let _ = BTreeMap::<String, String>::new();
    let _ = BTreeSet::<usize>::new();
    Ok(())
}

fn json_as_i64(v: &JsonValue) -> Option<i64> {
    if let Some(n) = v.as_i64() {
        Some(n)
    } else if let Some(s) = v.as_str() {
        if s.chars().all(|c| c == '0' || c == '1') && !s.is_empty() && s.len() <= 63 {
            i64::from_str_radix(s, 2).ok()
        } else {
            s.parse::<i64>().ok()
        }
    } else {
        None
    }
}
