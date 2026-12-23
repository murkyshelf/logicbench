use crate::components::ANALOG_LIBRARY_ID;
use crate::error::SpiceError;
use crate::ltspice_compat::decode_ltspice_bytes;
use logisim_core::project::ProjectFile;
use logisim_core::{Circuit, FactoryRegistry, Wire};
use logisim_data::{AttributeSet, AttributeValue, Direction, Location, StandardAttrs};
use std::collections::HashMap;
use std::path::Path;

/// Parsed LTspice `.asc` schematic elements.
#[derive(Clone, Debug, Default)]
pub struct AscSchematic {
    pub version: i32,
    pub sheet_width: i32,
    pub sheet_height: i32,
    pub wires: Vec<(i32, i32, i32, i32)>,
    pub flags: Vec<AscFlag>,
    pub symbols: Vec<AscSymbol>,
    pub texts: Vec<AscText>,
}

#[derive(Clone, Debug)]
pub struct AscFlag {
    pub x: i32,
    pub y: i32,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct AscSymbol {
    pub symbol_name: String,
    pub x: i32,
    pub y: i32,
    pub orient: String,
    pub attrs: HashMap<String, String>,
}

#[derive(Clone, Debug)]
pub struct AscText {
    pub x: i32,
    pub y: i32,
    pub align: String,
    pub is_spice_directive: bool,
    pub text: String,
}

/// Optional parsed LTspice `.asy` custom symbol pin offsets.
#[derive(Clone, Debug, Default)]
pub struct AsySymbolDef {
    pub pins: Vec<(i32, i32, String)>,
    pub prefix: String,
    pub value: String,
    pub spice_model: String,
}

/// Parses raw `.asy` symbol text (`PIN x y ...`, `SYMATTR Prefix ...`) cleanly.
pub fn parse_asy_str(src: &str) -> AsySymbolDef {
    let mut def = AsySymbolDef::default();
    let mut pending_pin: Option<(i32, i32, String)> = None;
    for line in src.replace("\r\n", "\n").lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.is_empty() {
            continue;
        }
        match parts[0] {
            "PIN" if parts.len() >= 3 => {
                if let Some(prev) = pending_pin.take() {
                    def.pins.push(prev);
                }
                let x = parts[1].parse().unwrap_or(0);
                let y = parts[2].parse().unwrap_or(0);
                pending_pin = Some((x, y, String::new()));
            }
            "PINATTR" if parts.len() >= 3 && parts[1] == "PinName" => {
                if let Some(ref mut p) = pending_pin {
                    p.2 = parts[2..].join(" ");
                }
            }
            "SYMATTR" if parts.len() >= 3 => {
                let val = parts[2..].join(" ");
                match parts[1] {
                    "Prefix" => def.prefix = val,
                    "Value" | "Value2" => {
                        if def.value.is_empty() {
                            def.value = val;
                        }
                    }
                    "SpiceModel" => def.spice_model = val,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if let Some(last) = pending_pin {
        def.pins.push(last);
    }
    def
}

/// Parses LTspice `.asc` schematic bytes into an [`AscSchematic`].
pub fn parse_asc_bytes(bytes: &[u8]) -> Result<AscSchematic, SpiceError> {
    let text = decode_ltspice_bytes(bytes);
    parse_asc_str(&text)
}

/// Parses LTspice `.asc` schematic text into an [`AscSchematic`].
pub fn parse_asc_str(src: &str) -> Result<AscSchematic, SpiceError> {
    let mut sch = AscSchematic {
        version: 4,
        sheet_width: 880,
        sheet_height: 680,
        ..Default::default()
    };

    for raw in src.trim_start_matches('\u{FEFF}').replace("\r\n", "\n").lines() {
        let line = raw.trim_end();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        match parts[0] {
            "Version" if parts.len() >= 2 => {
                sch.version = parts[1].parse().unwrap_or(4);
            }
            "SHEET" if parts.len() >= 4 => {
                sch.sheet_width = parts[2].parse().unwrap_or(880);
                sch.sheet_height = parts[3].parse().unwrap_or(680);
            }
            "WIRE" if parts.len() >= 5 => {
                let x1 = parts[1].parse().map_err(|_| SpiceError::Asc(format!("Bad WIRE: {line}")))?;
                let y1 = parts[2].parse().map_err(|_| SpiceError::Asc(format!("Bad WIRE: {line}")))?;
                let x2 = parts[3].parse().map_err(|_| SpiceError::Asc(format!("Bad WIRE: {line}")))?;
                let y2 = parts[4].parse().map_err(|_| SpiceError::Asc(format!("Bad WIRE: {line}")))?;
                sch.wires.push((x1, y1, x2, y2));
            }
            "FLAG" if parts.len() >= 4 => {
                let x = parts[1].parse().unwrap_or(0);
                let y = parts[2].parse().unwrap_or(0);
                let label = parts[3..].join(" ");
                sch.flags.push(AscFlag { x, y, label });
            }
            "SYMBOL" if parts.len() >= 5 => {
                let symbol_name = parts[1].to_string();
                let x = parts[2].parse().unwrap_or(0);
                let y = parts[3].parse().unwrap_or(0);
                let orient = parts[4].to_string();
                sch.symbols.push(AscSymbol {
                    symbol_name,
                    x,
                    y,
                    orient,
                    attrs: HashMap::new(),
                });
            }
            "SYMATTR" if parts.len() >= 3 => {
                if let Some(sym) = sch.symbols.last_mut() {
                    let key = parts[1].to_string();
                    let val = extract_tail_after_token(line, 2);
                    sym.attrs.insert(key, val);
                }
            }
            "TEXT" if parts.len() >= 5 => {
                let x = parts[1].parse().unwrap_or(0);
                let y = parts[2].parse().unwrap_or(0);
                let align = parts[3].to_string();
                let tail = extract_tail_after_token(line, 5);
                let is_directive = tail.starts_with('!');
                let clean = tail
                    .trim_start_matches('!')
                    .trim_start_matches(';')
                    .replace("\\n", "\n");
                sch.texts.push(AscText {
                    x,
                    y,
                    align,
                    is_spice_directive: is_directive,
                    text: clean,
                });
            }
            _ => {}
        }
    }

    if sch.wires.is_empty() && sch.symbols.is_empty() && sch.flags.is_empty() && sch.texts.is_empty() {
        return Err(SpiceError::Asc(
            "Input does not contain any valid LTspice .asc entities".into(),
        ));
    }

    Ok(sch)
}

fn extract_tail_after_token(line: &str, token_idx: usize) -> String {
    let mut count = 0usize;
    let mut in_ws = true;
    for (i, ch) in line.char_indices() {
        if ch.is_whitespace() {
            in_ws = true;
        } else {
            if in_ws {
                if count == token_idx {
                    return line[i..].trim().to_string();
                }
                count += 1;
            }
            in_ws = false;
        }
    }
    String::new()
}

/// Scale factor from LTspice 16-unit grid to Logisim 20-unit double-grid (`5 / 4 = 1.25`).
#[inline]
fn lt_to_logisim(v: i32) -> i32 {
    (((v as f64) * 1.25 / 10.0).round() as i32) * 10
}

/// Inverse transform from Logisim schematic units back to LTspice 16-unit grid.
#[inline]
fn logisim_to_lt(v: i32) -> i32 {
    (((v as f64) * 0.8 / 16.0).round() as i32) * 16
}

/// Applies LTspice's `R0..R270 / M0..M270` coordinate transform around `(0, 0)`.
fn transform_ltspice_point(x: i32, y: i32, orient: &str) -> (i32, i32) {
    match orient {
        "R0" => (x, y),
        "R90" => (-y, x),
        "R180" => (-x, -y),
        "R270" => (y, -x),
        "M0" => (-x, y),
        "M90" => (-y, -x),
        "M180" => (x, -y),
        "M270" => (y, x),
        _ => (x, y),
    }
}

/// Built-in LTspice symbol local pin tables `(pins in R0 local coords, factory_name, default_polarity)`.
fn builtin_ltspice_symbol_info(sym: &str) -> (Vec<(i32, i32)>, &'static str, Option<&'static str>) {
    let lower = sym.to_ascii_lowercase();
    let short = lower.rsplit(['/', '\\']).next().unwrap_or(&lower);
    match short {
        "res" | "res2" => (vec![(16, 16), (16, 96)], "Resistor", None),
        "ind" | "ind2" => (vec![(16, 16), (16, 96)], "Inductor", None),
        "cap" | "polcap" => (vec![(16, 0), (16, 64)], "Capacitor", None),
        "diode" => (vec![(16, 0), (16, 64)], "Diode", Some("Standard")),
        "schottky" => (vec![(16, 0), (16, 64)], "Diode", Some("Schottky")),
        "zener" => (vec![(16, 0), (16, 64)], "Diode", Some("Zener")),
        "led" => (vec![(16, 0), (16, 64)], "Diode", Some("LED")),
        "voltage" => (vec![(0, 16), (0, 96)], "Voltage Source", None),
        "current" => (vec![(0, 0), (0, 80)], "Current Source", None),
        "bv" => (vec![(0, 16), (0, 96)], "Behavioral Source", Some("BV")),
        "bi" | "bi2" => (vec![(0, 16), (0, 96)], "Behavioral Source", Some("BI")),
        "npn" | "npn2" | "npn3" => (vec![(64, 0), (0, 48), (64, 96)], "BJT Transistor", Some("NPN")),
        "pnp" | "pnp2" => (vec![(64, 96), (0, 48), (64, 0)], "BJT Transistor", Some("PNP")),
        "nmos" => (vec![(48, 0), (0, 80), (48, 96)], "MOSFET", Some("NMOS")),
        "pmos" => (vec![(48, 96), (0, 80), (48, 0)], "MOSFET", Some("PMOS")),
        "opamp" | "opamp2" | "universalopamp2" => {
            (vec![(-32, 48), (-32, 80), (32, 64)], "Op-Amp", None)
        }
        "sw" => (
            vec![(0, 0), (0, 96), (-32, 32), (-32, 64)],
            "Voltage Switch",
            None,
        ),
        "e" | "e2" => (
            vec![(0, 16), (0, 96), (-48, 32), (-48, 80)],
            "Controlled Source",
            Some("VCVS (E)"),
        ),
        "g" | "g2" => (
            vec![(0, 16), (0, 96), (-48, 32), (-48, 80)],
            "Controlled Source",
            Some("VCCS (G)"),
        ),
        _ => (vec![(16, 16), (16, 96)], "Resistor", None),
    }
}

fn facing_from_two_pins(p0: Location, p1: Location) -> Direction {
    let dx = p1.x - p0.x;
    let dy = p1.y - p0.y;
    if dx.abs() >= dy.abs() {
        if dx >= 0 {
            Direction::East
        } else {
            Direction::West
        }
    } else if dy < 0 {
        Direction::North
    } else {
        Direction::South
    }
}

fn snap_to_10(x: i32, y: i32) -> Location {
    Location::snap_to_grid(x, y)
}

/// Imports an LTspice `.asc` schematic file from disk into a Logisim `ProjectFile`, resolving any
/// sibling `.asy` symbol files if present.
pub fn import_asc_file(
    path: impl AsRef<Path>,
    registry: &FactoryRegistry,
) -> Result<ProjectFile, SpiceError> {
    let path = path.as_ref();
    let bytes = std::fs::read(path)?;
    let sch = parse_asc_bytes(&bytes)?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("ltspice_import");
    let mut pf = import_asc_schematic(&sch, stem, path.parent(), registry)?;
    pf.file_path = Some(path.to_path_buf());
    Ok(pf)
}

/// Converts a parsed [`AscSchematic`] into a full [`ProjectFile`] containing Analog SPICE components
/// and orthogonal stub wires guaranteeing exact pin-to-net connectivity.
pub fn import_asc_schematic(
    sch: &AscSchematic,
    circuit_name: &str,
    base_dir: Option<&Path>,
    registry: &FactoryRegistry,
) -> Result<ProjectFile, SpiceError> {
    let mut pf = ProjectFile::new(circuit_name);
    let mut circ = Circuit::new(circuit_name);

    // 1. Wires scaled cleanly to Logisim coordinates (LTspice diagonal wires converted to L-route!)
    for &(x1, y1, x2, y2) in &sch.wires {
        let a = Location::new(lt_to_logisim(x1), lt_to_logisim(y1));
        let b = Location::new(lt_to_logisim(x2), lt_to_logisim(y2));
        if a == b {
            continue;
        }
        if a.x == b.x || a.y == b.y {
            circ.wires.push(Wire::new(a, b));
        } else {
            let mid = Location::new(b.x, a.y);
            circ.wires.push(Wire::new(a, mid));
            circ.wires.push(Wire::new(mid, b));
        }
    }

    // 2. Flags: `0` -> Analog Ground, others -> Voltage Probe (names the net cleanly!)
    for flag in &sch.flags {
        let loc = Location::new(lt_to_logisim(flag.x), lt_to_logisim(flag.y));
        if flag.label.trim() == "0" {
            if let Some(f) = registry.get(Some(ANALOG_LIBRARY_ID), "Analog Ground") {
                circ.add_component(f, loc, AttributeSet::default());
            }
        } else if let Some(f) = registry.get(Some(ANALOG_LIBRARY_ID), "Voltage Probe") {
            let mut attrs = f.default_attributes();
            let _ = attrs.set(StandardAttrs::LABEL, AttributeValue::String(flag.label.clone()));
            circ.add_component(f, loc, attrs);
        }
    }

    // 3. Symbols -> Analog Library components + exact pin stub wires
    for sym in &sch.symbols {
        let asy_def = base_dir
            .map(|d| d.join(format!("{}.asy", sym.symbol_name)))
            .filter(|p| p.exists())
            .and_then(|p| std::fs::read(&p).ok())
            .map(|b| parse_asy_str(&decode_ltspice_bytes(&b)));

        let (raw_pins, factory_name, polarity) = builtin_ltspice_symbol_info(&sym.symbol_name);
        let pin_offsets: Vec<(i32, i32)> = match &asy_def {
            Some(a) if !a.pins.is_empty() => a.pins.iter().map(|p| (p.0, p.1)).collect(),
            _ => raw_pins,
        };

        let world_pins: Vec<Location> = pin_offsets
            .iter()
            .map(|&(px, py)| {
                let (rx, ry) = transform_ltspice_point(px, py, &sym.orient);
                Location::new(lt_to_logisim(sym.x + rx), lt_to_logisim(sym.y + ry))
            })
            .collect();

        let Some(factory) = registry.get(Some(ANALOG_LIBRARY_ID), factory_name) else {
            continue;
        };
        let mut attrs = factory.default_attributes();
        if let Some(inst) = sym.attrs.get("InstName") {
            let _ = attrs.set(StandardAttrs::LABEL, AttributeValue::String(inst.clone()));
        }
        let val = sym
            .attrs
            .get("Value")
            .or_else(|| sym.attrs.get("Value2"))
            .cloned()
            .unwrap_or_default();
        if !val.is_empty() {
            match factory_name {
                "Diode" | "BJT Transistor" | "MOSFET" | "Voltage Switch" => {
                    let _ = attrs.set("model", AttributeValue::String(val.clone()));
                }
                "Voltage Source" | "Current Source" => {
                    let upper = val.to_ascii_uppercase();
                    if let Some((wf, rest)) = upper.split_once('(') {
                        let clean_wf = match wf.trim() {
                            "SINE" => "SIN",
                            other => other,
                        };
                        if matches!(clean_wf, "PULSE" | "SIN" | "EXP" | "PWL") {
                            let _ = attrs.set("waveform", AttributeValue::Option(clean_wf.into()));
                            let orig_inner = val.split_once('(').map(|x| x.1).unwrap_or(rest).trim_end_matches(')');
                            let _ = attrs.set("params", AttributeValue::String(orig_inner.trim().into()));
                        } else {
                            let _ = attrs.set("dc", AttributeValue::String(val.clone()));
                        }
                    } else {
                        let _ = attrs.set("dc", AttributeValue::String(val.clone()));
                    }
                }
                "Behavioral Source" => {
                    let _ = attrs.set("expr", AttributeValue::String(val.clone()));
                }
                _ => {
                    let _ = attrs.set("value", AttributeValue::String(val.clone()));
                }
            }
        }
        if let Some(val2) = sym.attrs.get("Value2") {
            let u = val2.to_ascii_uppercase();
            if u.starts_with("AC") {
                let mag = val2.split_whitespace().nth(1).unwrap_or("1");
                let _ = attrs.set("ac", AttributeValue::String(mag.to_string()));
            }
        }
        if let Some(pol) = polarity {
            if attrs.contains("polarity") {
                let _ = attrs.set("polarity", AttributeValue::Option(pol.to_string()));
            } else if attrs.contains("kind") {
                let _ = attrs.set("kind", AttributeValue::Option(pol.to_string()));
            }
        }

        // Compute centered component position & facing from transformed world pins
        let (comp_loc, facing) = if world_pins.len() >= 2 {
            let cx = (world_pins[0].x + world_pins[1].x) / 2;
            let cy = (world_pins[0].y + world_pins[1].y) / 2;
            let loc = snap_to_10(cx, cy);
            let f = if factory_name == "Voltage Source" || factory_name == "Current Source" {
                // Source Port 0 (+) is +x in canonical East, so facing points toward pin 0!
                facing_from_two_pins(world_pins[1], world_pins[0])
            } else {
                facing_from_two_pins(world_pins[0], world_pins[1])
            };
            (loc, f)
        } else {
            (Location::new(lt_to_logisim(sym.x), lt_to_logisim(sym.y)), Direction::East)
        };
        if attrs.contains(StandardAttrs::FACING) {
            let _ = attrs.set(StandardAttrs::FACING, AttributeValue::Direction(facing));
        }

        let cid = circ.add_component(factory, comp_loc, attrs);
        let actual_ports = circ
            .get_component(cid)
            .map(|c| c.ports())
            .unwrap_or_default();

        // Route clean Manhattan wire stubs from actual Logisim component ports to original LTspice pin locations
        for (idx, actual_p) in actual_ports.iter().enumerate() {
            if let Some(&target_pin) = world_pins.get(idx) {
                if actual_p.location != target_pin {
                    if actual_p.location.x == target_pin.x || actual_p.location.y == target_pin.y {
                        circ.wires.push(Wire::new(actual_p.location, target_pin));
                    } else {
                        let elbow = Location::new(target_pin.x, actual_p.location.y);
                        circ.wires.push(Wire::new(actual_p.location, elbow));
                        circ.wires.push(Wire::new(elbow, target_pin));
                    }
                }
            }
        }
    }

    // 4. TEXT directives -> SPICE Directive blocks
    for t in &sch.texts {
        if let Some(f) = registry.get(Some(ANALOG_LIBRARY_ID), "SPICE Directive") {
            let mut attrs = f.default_attributes();
            let _ = attrs.set("directive", AttributeValue::String(t.text.clone()));
            let _ = attrs.set(
                "kind",
                AttributeValue::Option(
                    if t.is_spice_directive {
                        "Directive (.dot)"
                    } else {
                        "Comment (;)"
                    }
                    .into(),
                ),
            );
            let loc = Location::new(lt_to_logisim(t.x), lt_to_logisim(t.y));
            circ.add_component(f, loc, attrs);
        }
    }

    circ.repair_wires();
    pf.circuits.clear();
    pf.circuit_order.clear();
    pf.main_circuit = circuit_name.to_string();
    pf.add_circuit(circ);
    Ok(pf)
}

/// Exports a Logisim `Circuit` containing Analog components and wires into an LTspice `Version 4`
/// `.asc` schematic string.
pub fn export_circuit_to_asc(circuit: &Circuit) -> String {
    let mut lines = vec![
        "Version 4".to_string(),
        "SHEET 1 1200 800".to_string(),
    ];

    for w in &circuit.wires {
        lines.push(format!(
            "WIRE {} {} {} {}",
            logisim_to_lt(w.e0.x),
            logisim_to_lt(w.e0.y),
            logisim_to_lt(w.e1.x),
            logisim_to_lt(w.e1.y)
        ));
    }

    let mut auto_idx = 1usize;
    for comp in &circuit.components {
        if comp.factory.library_id() != ANALOG_LIBRARY_ID {
            continue;
        }
        let cname = comp.factory.name();
        let x = logisim_to_lt(comp.location.x);
        let y = logisim_to_lt(comp.location.y);
        let facing = comp.attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let lt_orient = match facing {
            Direction::East => "R270",
            Direction::South => "R0",
            Direction::West => "R90",
            Direction::North => "R180",
        };
        let lbl = comp.label().trim().to_string();

        match cname {
            "Analog Ground" => {
                lines.push(format!("FLAG {x} {y} 0"));
            }
            "Voltage Probe" => {
                let tag = if lbl.is_empty() { "Vout" } else { &lbl };
                lines.push(format!("FLAG {x} {y} {tag}"));
            }
            "SPICE Directive" => {
                let text = comp.attrs.get_str("directive", ".op").replace('\n', "\\n");
                let prefix = if comp
                    .attrs
                    .get_str("kind", "Directive (.dot)")
                    .starts_with("Comment")
                {
                    ';'
                } else {
                    '!'
                };
                lines.push(format!("TEXT {x} {y} Left 2 {prefix}{text}"));
            }
            _ => {
                let (lt_sym, def_pref, val_key) = match cname {
                    "Resistor" => ("res", "R", "value"),
                    "Capacitor" => ("cap", "C", "value"),
                    "Inductor" => ("ind", "L", "value"),
                    "Diode" => ("diode", "D", "model"),
                    "BJT Transistor" => ("npn", "Q", "model"),
                    "MOSFET" => ("nmos", "M", "model"),
                    "Op-Amp" => ("opamp2", "U", "gain"),
                    "Voltage Source" => ("voltage", "V", "dc"),
                    "Current Source" => ("current", "I", "dc"),
                    "Behavioral Source" => ("bv", "B", "expr"),
                    "Voltage Switch" => ("sw", "S", "model"),
                    "Controlled Source" => ("e", "E", "gain"),
                    _ => continue,
                };
                let inst = if lbl.is_empty() {
                    let s = format!("{def_pref}{auto_idx}");
                    auto_idx += 1;
                    s
                } else {
                    lbl
                };
                let val = comp.attrs.get_str(val_key, "");
                lines.push(format!("SYMBOL {lt_sym} {x} {y} {lt_orient}"));
                lines.push(format!("SYMATTR InstName {inst}"));
                if !val.is_empty() {
                    lines.push(format!("SYMATTR Value {val}"));
                }
            }
        }
    }

    lines.join("\n") + "\n"
}
