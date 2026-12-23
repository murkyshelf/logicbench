use logisim_core::project::{valid_vhdl_identifier, ProjectFile};
use logisim_core::{Circuit, ComponentSpecialKind};
use logisim_data::{Bounds, HdlLanguage};
use roxmltree::Document;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use thiserror::Error;

#[derive(Debug, Error)]
#[error("FPGA/HDL error: {0}")]
pub struct FpgaError(pub String);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FpgaClockInfo {
    pub frequency_hz: u64,
    pub fpga_pin: String,
    pub pull_behavior: String,
    pub io_standard: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FpgaChipInfo {
    pub vendor: String,
    pub part: String,
    pub family: String,
    pub package: String,
    pub speedgrade: String,
    pub usbtmc: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FpgaIoComponent {
    pub kind: String,
    pub label: String,
    pub rect: Bounds,
    pub rotation: i32,
    pub input_pins: Vec<String>,
    pub output_pins: Vec<String>,
    pub bidir_pins: Vec<String>,
    pub pull_behavior: String,
    pub io_standard: String,
    pub drive_strength: String,
    pub activity_level: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FpgaBoard {
    pub name: String,
    pub clock: FpgaClockInfo,
    pub chip: FpgaChipInfo,
    pub unused_pull: String,
    pub io_components: Vec<FpgaIoComponent>,
}

/// Parses Logisim-evolution FPGA board XML files (`resources/logisim/boards/*.xml`).
pub fn parse_board_xml(xml: &str) -> Result<FpgaBoard, FpgaError> {
    let doc = Document::parse(xml).map_err(|e| FpgaError(format!("invalid board XML: {e}")))?;
    let root = doc.root_element();
    let board_name = root.tag_name().name().to_string();

    let mut clock = FpgaClockInfo {
        frequency_hz: 50_000_000,
        fpga_pin: String::new(),
        pull_behavior: "None".to_string(),
        io_standard: "LVCMOS33".to_string(),
    };
    let mut chip = FpgaChipInfo {
        vendor: String::new(),
        part: String::new(),
        family: String::new(),
        package: String::new(),
        speedgrade: String::new(),
        usbtmc: false,
    };
    let mut unused_pull = "Pull Down".to_string();
    let mut io_components = Vec::new();

    for child in root.children().filter(|n| n.is_element()) {
        match child.tag_name().name() {
            "BoardInformation" => {
                for sub in child.children().filter(|n| n.is_element()) {
                    match sub.tag_name().name() {
                        "ClockInformation" => {
                            clock.frequency_hz = sub
                                .attribute("Frequency")
                                .and_then(|s| s.parse().ok())
                                .unwrap_or(50_000_000);
                            clock.fpga_pin = sub.attribute("FPGApin").unwrap_or("").to_string();
                            clock.pull_behavior =
                                sub.attribute("PullBehavior").unwrap_or("None").to_string();
                            clock.io_standard = sub
                                .attribute("IOStandard")
                                .unwrap_or("LVCMOS33")
                                .to_string();
                        }
                        "FPGAInformation" => {
                            chip.vendor = sub.attribute("Vendor").unwrap_or("").to_string();
                            chip.part = sub.attribute("Part").unwrap_or("").to_string();
                            chip.family = sub.attribute("Family").unwrap_or("").to_string();
                            chip.package = sub.attribute("Package").unwrap_or("").to_string();
                            chip.speedgrade = sub.attribute("Speedgrade").unwrap_or("").to_string();
                            chip.usbtmc = sub.attribute("USBTMC") == Some("true");
                        }
                        "UnusedPins" => {
                            unused_pull = sub
                                .attribute("PullBehavior")
                                .unwrap_or("Pull Down")
                                .to_string();
                        }
                        _ => {}
                    }
                }
            }
            "IOComponents" | "PinsInformation" | "ButtonsInformation" | "LEDsInformation" => {
                for io in child.children().filter(|n| n.is_element()) {
                    let kind = io.tag_name().name().to_string();
                    let label = io.attribute("Label").unwrap_or("").to_string();
                    let rect = if let Some(r) = io.attribute("Rect_x_y_w_h") {
                        let nums: Vec<i32> =
                            r.split(',').filter_map(|p| p.trim().parse().ok()).collect();
                        if nums.len() == 4 {
                            Bounds::new(nums[0], nums[1], nums[2], nums[3])
                        } else {
                            Bounds::EMPTY
                        }
                    } else {
                        Bounds::new(
                            io.attribute("LocationX")
                                .and_then(|s| s.parse().ok())
                                .unwrap_or(0),
                            io.attribute("LocationY")
                                .and_then(|s| s.parse().ok())
                                .unwrap_or(0),
                            io.attribute("Width")
                                .and_then(|s| s.parse().ok())
                                .unwrap_or(20),
                            io.attribute("Height")
                                .and_then(|s| s.parse().ok())
                                .unwrap_or(20),
                        )
                    };
                    let rotation = io
                        .attribute("rotation")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0);
                    let split_pins = |attr: &str| -> Vec<String> {
                        io.attribute(attr)
                            .unwrap_or("")
                            .split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(String::from)
                            .collect()
                    };
                    let mut input_pins = split_pins("InputPinSet");
                    let output_pins = split_pins("OutputPinSet");
                    let bidir_pins = split_pins("BiDirPinSet");
                    if input_pins.is_empty() && output_pins.is_empty() && bidir_pins.is_empty() {
                        if let Some(p) = io.attribute("FPGAPinName") {
                            input_pins.push(p.to_string());
                        }
                    }
                    io_components.push(FpgaIoComponent {
                        kind,
                        label,
                        rect,
                        rotation,
                        input_pins,
                        output_pins,
                        bidir_pins,
                        pull_behavior: io
                            .attribute("FPGAPinPullBehavior")
                            .unwrap_or("None")
                            .to_string(),
                        io_standard: io
                            .attribute("FPGAPinIOStandard")
                            .unwrap_or("LVCMOS33")
                            .to_string(),
                        drive_strength: io
                            .attribute("FPGAPinDriveStrength")
                            .unwrap_or("Default")
                            .to_string(),
                        activity_level: io
                            .attribute("ActivityLevel")
                            .unwrap_or("Active High")
                            .to_string(),
                    });
                }
            }
            _ => {}
        }
    }

    Ok(FpgaBoard {
        name: board_name,
        clock,
        chip,
        unused_pull,
        io_components,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrcSeverity {
    Warning,
    Error,
    Fatal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrcIssue {
    pub severity: DrcSeverity,
    pub circuit_name: String,
    pub message: String,
}

/// Runs FPGA Design Rule Checks matching `Netlist.designRuleCheckResult`.
pub fn run_drc(file: &ProjectFile, top_circuit: &str) -> Vec<DrcIssue> {
    run_drc_for_language(file, top_circuit, HdlLanguage::Verilog)
}

// Include SystemVerilog keywords because the Icarus backend parses with -g2012.
fn valid_identifier(name: &str, lang: HdlLanguage) -> bool {
    if lang != HdlLanguage::Verilog {
        return valid_vhdl_identifier(name);
    }
    const KEYWORDS: &str = "
        accept_on alias always always_comb always_ff always_latch and assert assign assume
        automatic before begin bind bins binsof bit break buf bufif0 bufif1 byte case casex
        casez cell chandle checker class clocking cmos config const constraint context continue
        cover covergroup coverpoint cross deassign default defparam design disable dist do edge
        else end endcase endchecker endclass endclocking endconfig endfunction endgenerate
        endgroup endinterface endmodule endpackage endprimitive endprogram endproperty endspecify
        endsequence endtable endtask enum event eventually expect export extends extern final
        first_match for force foreach forever fork forkjoin function generate genvar global highz0
        highz1 if iff ifnone ignore_bins illegal_bins implements implies import incdir include
        initial inout input inside instance int integer interconnect interface intersect join
        join_any join_none large let liblist library local localparam logic longint macromodule
        matches medium modport module nand negedge nettype new nexttime nmos nor noshowcancelled
        not notif0 notif1 null or output package packed parameter pmos posedge primitive priority
        program property protected pull0 pull1 pulldown pullup pulsestyle_ondetect pulsestyle_onevent
        pure rand randc randcase randsequence rcmos real realtime ref reg reject_on release repeat
        restrict return rnmos rpmos rtran rtranif0 rtranif1 s_always s_eventually s_nexttime s_until
        s_until_with scalared sequence shortint shortreal showcancelled signed small solve specify
        specparam static string strong strong0 strong1 struct super supply0 supply1 sync_accept_on
        sync_reject_on table tagged task this throughout time timeprecision timeunit tran tranif0
        tranif1 tri tri0 tri1 triand trior trireg type typedef union unique unique0 unsigned until
        until_with untyped use uwire var vectored virtual void wait wait_order wand weak weak0 weak1
        while wildcard wire with within wor xnor xor";
    crate::synthesis::validate_identifier(name).is_ok()
        && !KEYWORDS.split_ascii_whitespace().any(|word| word == name)
}

pub fn run_drc_for_language(
    file: &ProjectFile,
    top_circuit: &str,
    lang: HdlLanguage,
) -> Vec<DrcIssue> {
    let mut issues = Vec::new();
    let mut visited = HashSet::new();
    drc_visit(
        file,
        top_circuit,
        lang,
        &mut visited,
        &mut HashSet::new(),
        &mut issues,
    );
    issues
}

fn drc_visit(
    file: &ProjectFile,
    circuit_name: &str,
    lang: HdlLanguage,
    visited: &mut HashSet<String>,
    active: &mut HashSet<String>,
    issues: &mut Vec<DrcIssue>,
) {
    if active.contains(circuit_name) {
        issues.push(DrcIssue {
            severity: DrcSeverity::Fatal,
            circuit_name: circuit_name.to_owned(),
            message: format!("Recursive subcircuit reference to '{circuit_name}'"),
        });
        return;
    }
    if !visited.insert(circuit_name.to_string()) {
        return;
    }
    let Some(circ) = file.circuits.get(circuit_name) else {
        issues.push(DrcIssue {
            severity: DrcSeverity::Fatal,
            circuit_name: circuit_name.to_string(),
            message: format!("Missing circuit '{circuit_name}'"),
        });
        return;
    };
    if !valid_identifier(circuit_name, lang)
        || circuit_name.eq_ignore_ascii_case("logisimTopLevelShell")
    {
        issues.push(DrcIssue {
            severity: DrcSeverity::Error,
            circuit_name: circuit_name.to_string(),
            message: format!("Circuit name '{circuit_name}' is not a valid HDL identifier"),
        });
    }

    active.insert(circuit_name.to_owned());
    let wires = logisim_core::CircuitWires::from_circuit(circ);
    let mut optional_controls = HashSet::new();
    let mut labels = HashSet::new();
    for comp in &circ.components {
        let kind = comp.factory.special_kind();
        let name = comp.factory.name();
        let validation = match name {
            "Clock" if active.len() > 1 => {
                Err("Nested clocks require an explicit input pin".to_owned())
            }
            _ if kind == ComponentSpecialKind::Subcircuit => {
                if let Some(sub) = comp.factory.subcircuit_name(&comp.attrs) {
                    drc_visit(file, &sub, lang, visited, active, issues);
                    crate::hierarchy::validate(file, comp, &wires)
                } else {
                    Err("Missing subcircuit reference".to_owned())
                }
            }
            "D Flip-Flop" | "Register" => {
                // Reset/preset (DFF) and clear/enable (register) may be left open.
                let indices = if name == "D Flip-Flop" {
                    [4, 5]
                } else {
                    [3, 4]
                };
                optional_controls.extend(indices.map(|idx| (comp.id, idx)));
                crate::sequential::validate(comp, &wires)
            }
            _ => Ok(()),
        };
        if let Err(detail) = validation {
            issues.push(DrcIssue {
                severity: DrcSeverity::Error,
                circuit_name: circuit_name.to_owned(),
                message: format!("{name} at {}: {detail}", comp.location),
            });
        }
        let ports = comp.ports();
        let supported = match name {
            _ if kind == ComponentSpecialKind::Subcircuit => true,
            "Clock" | "D Flip-Flop" | "Register" => true,
            "Pin" => comp.attrs.get_str("behavior", "simple") == "simple",
            "Splitter" | "Tunnel" => true,
            "Buffer" | "NOT Gate" => ports.len() == 2,
            "AND Gate" | "NAND Gate" | "OR Gate" | "NOR Gate" => ports.len() >= 3,
            "XOR Gate" | "XNOR Gate" => {
                ports.len() == 3 || (ports.len() > 3 && comp.attrs.get_str("xor", "1") != "1")
            }
            _ => false,
        };
        if !supported
            || comp.attrs.get_str("out", "01") != "01"
            || (0..ports.len().saturating_sub(1)).any(|i| {
                let key = format!("negate{i}");
                comp.attrs.get_bool(&key, false)
                    || comp.attrs.get_str(&key, "").eq_ignore_ascii_case("true")
            })
        {
            issues.push(DrcIssue {
                severity: DrcSeverity::Error,
                circuit_name: circuit_name.to_string(),
                message: format!(
                    "Unsupported HDL component or configuration: {name} at {}",
                    comp.location
                ),
            });
        }
        let lbl = comp.label().trim();
        let needs_label = matches!(
            kind,
            ComponentSpecialKind::Pin
                | ComponentSpecialKind::Clock
                | ComponentSpecialKind::Ram
                | ComponentSpecialKind::Rom
        );
        if needs_label && lbl.is_empty() {
            issues.push(DrcIssue {
                severity: DrcSeverity::Error,
                circuit_name: circuit_name.to_string(),
                message: format!("{} at {} has no label", comp.factory.name(), comp.location),
            });
        } else if !lbl.is_empty() {
            let valid = if needs_label {
                valid_identifier(lbl, lang)
            } else {
                valid_vhdl_identifier(lbl)
            };
            if !valid || lbl != comp.label() || lbl.to_ascii_lowercase().starts_with("s_logisimnet")
            {
                issues.push(DrcIssue {
                    severity: DrcSeverity::Error,
                    circuit_name: circuit_name.to_string(),
                    message: format!("Label '{lbl}' is not a valid HDL identifier"),
                });
            }
            if !labels.insert(lbl.to_ascii_lowercase()) {
                issues.push(DrcIssue {
                    severity: DrcSeverity::Error,
                    circuit_name: circuit_name.to_string(),
                    message: format!("Duplicate label '{lbl}' in circuit '{circuit_name}'"),
                });
            }
        }
    }

    active.remove(circuit_name);
    for thread in &wires.connectivity.threads {
        let mut drivers = 0;
        let mut sinks = false;
        for step in &thread.steps {
            let bundle = &wires.connectivity.bundles[step.bundle_idx];
            for conn in &bundle.connections {
                drivers += usize::from(conn.is_driver);
                let open_control = thread.steps.len() == 1
                    && bundle.locations.len() == 1
                    && bundle.connections.len() == 1
                    && optional_controls.contains(&(conn.comp_id, conn.port_index));
                sinks |= conn.is_sink && !open_control;
            }
        }
        if drivers > 1 || (drivers == 0 && sinks) {
            issues.push(DrcIssue {
                severity: DrcSeverity::Error,
                circuit_name: circuit_name.to_string(),
                message: format!(
                    "Net {} bit {} has {drivers} drivers, expected one",
                    thread.steps[0].bundle_idx, thread.steps[0].bit_pos
                ),
            });
        }
    }
    for inc in &wires.connectivity.incompatibilities {
        issues.push(DrcIssue {
            severity: DrcSeverity::Fatal,
            circuit_name: circuit_name.to_string(),
            message: format!("Width incompatibility across {:?}", inc.locations),
        });
    }
}

#[derive(Clone, Debug, Default)]
pub struct HdlGenerationResult {
    /// Map of relative file path (e.g. `circuit/main.vhd` or `toplevel/logisimTopLevelShell.v`) -> source text.
    pub files: BTreeMap<String, String>,
    pub drc_issues: Vec<DrcIssue>,
}

/// Generates VHDL or Verilog HDL files for `top_circuit` and all referenced subcircuits,
/// plus `logisimTopLevelShell` and vendor constraint template when a board is supplied.
pub fn generate_circuit_hdl(
    file: &ProjectFile,
    top_circuit: &str,
    lang: HdlLanguage,
    board: Option<&FpgaBoard>,
    uppercase_vhdl_keywords: bool,
) -> HdlGenerationResult {
    let drc_issues = run_drc_for_language(file, top_circuit, lang);
    let mut files = BTreeMap::new();
    if drc_issues
        .iter()
        .any(|i| i.severity != DrcSeverity::Warning)
    {
        return HdlGenerationResult { files, drc_issues };
    }
    let mut visited = HashSet::new();
    let ext = match lang {
        HdlLanguage::Verilog => "v",
        _ => "vhd",
    };

    emit_circuit_recursive(
        file,
        top_circuit,
        lang,
        uppercase_vhdl_keywords,
        ext,
        &mut visited,
        &mut files,
    );

    if let Some(top) = file.circuits.get(top_circuit) {
        let shell = match lang {
            HdlLanguage::Verilog => emit_circuit_verilog(file, top, true),
            _ => emit_circuit_vhdl(file, top, uppercase_vhdl_keywords, true),
        };
        files.insert(format!("toplevel/logisimTopLevelShell.{ext}"), shell);
        if let Some(b) = board.filter(|b| valid_vhdl_identifier(&b.name)) {
            files.insert(
                format!("constraints/{}.xdc", b.name),
                emit_xdc_constraints(b, top),
            );
        }
    }

    HdlGenerationResult { files, drc_issues }
}

fn emit_circuit_recursive(
    file: &ProjectFile,
    name: &str,
    lang: HdlLanguage,
    upper: bool,
    ext: &str,
    visited: &mut HashSet<String>,
    files: &mut BTreeMap<String, String>,
) {
    if !visited.insert(name.to_string()) {
        return;
    }
    let Some(circ) = file.circuits.get(name) else {
        return;
    };
    for c in &circ.components {
        if c.factory.special_kind() == ComponentSpecialKind::Subcircuit {
            if let Some(sub) = c.factory.subcircuit_name(&c.attrs) {
                emit_circuit_recursive(file, &sub, lang, upper, ext, visited, files);
            }
        }
    }
    let code = match lang {
        HdlLanguage::Verilog => emit_circuit_verilog(file, circ, false),
        _ => emit_circuit_vhdl(file, circ, upper, false),
    };
    files.insert(format!("circuit/{name}.{ext}"), code);
}

// The simulator has already resolved splitters into shared bit threads.
// Drive each participating bundle from the unique source validated by DRC.
fn emit_splitters(wires: &logisim_core::CircuitWires, vhdl: bool, out: &mut String) {
    let bundles = &wires.connectivity.bundles;
    for thread in &wires.connectivity.threads {
        let Some(source) = thread.steps.iter().find(|s| {
            bundles[s.bundle_idx]
                .connections
                .iter()
                .any(|c| c.is_driver)
        }) else {
            continue;
        };
        let bit = |idx: usize, pos: u8| {
            let net = format!("s_logisimNet{idx}");
            if bundles[idx].width == 1 {
                net
            } else if vhdl {
                format!("{net}({pos})")
            } else {
                format!("{net}[{pos}]")
            }
        };
        for step in &thread.steps {
            if std::ptr::eq(step, source) {
                continue;
            }
            let src = bit(source.bundle_idx, source.bit_pos);
            let dst = bit(step.bundle_idx, step.bit_pos);
            if vhdl {
                out.push_str(&format!("  {dst} <= {src};\n"));
            } else {
                out.push_str(&format!("  assign {dst} = {src};\n"));
            }
        }
    }
}

// A clock source on the exported root becomes an external clock input.
fn hdl_ports(circ: &Circuit) -> Vec<&logisim_core::ComponentInstance> {
    let mut ports: Vec<_> = circ
        .components
        .iter()
        .filter(|c| {
            matches!(
                c.factory.special_kind(),
                ComponentSpecialKind::Pin | ComponentSpecialKind::Clock
            )
        })
        .collect();
    ports.sort_by(|a, b| a.location.cmp_vertical(b.location));
    ports
}

fn emit_circuit_vhdl(file: &ProjectFile, circ: &Circuit, upper: bool, shell: bool) -> String {
    let name = if shell {
        "logisimTopLevelShell"
    } else {
        &circ.name
    };
    let kw = |s: &str| {
        if upper {
            s.to_ascii_uppercase()
        } else {
            s.to_ascii_lowercase()
        }
    };
    let mut out = format!(
        "{} ieee;\n{} ieee.std_logic_1164.all;\n{} ieee.numeric_std.all;\n\n",
        kw("library"),
        kw("use"),
        kw("use")
    );
    let pins = hdl_ports(circ);
    out.push_str(&format!("{} {} {}\n", kw("entity"), name, kw("is")));
    if !pins.is_empty() {
        out.push_str(&format!("  {} (\n", kw("port")));
        for (i, pin) in pins.iter().enumerate() {
            let lbl = if pin.label().is_empty() {
                format!("pin_{i}")
            } else {
                pin.label().to_string()
            };
            let dir = if pin.attrs.get_str("type", "input") == "input" {
                kw("in")
            } else {
                kw("out")
            };
            let w = pin
                .attrs
                .get_width(
                    logisim_data::StandardAttrs::WIDTH,
                    logisim_data::BitWidth::ONE,
                )
                .width();
            let ty = if w == 1 {
                "std_logic".to_string()
            } else {
                format!("std_logic_vector({} {} 0)", w - 1, kw("downto"))
            };
            let sep = if i + 1 < pins.len() { ";" } else { "" };
            out.push_str(&format!("    {lbl} : {dir} {ty}{sep}\n"));
        }
        out.push_str("  );\n");
    }
    out.push_str(&format!("{} {} {};\n\n", kw("end"), kw("entity"), name));
    out.push_str(&format!(
        "{} platformIndependent {} {} {}\n",
        kw("architecture"),
        kw("of"),
        name,
        kw("is")
    ));
    if shell {
        out.push_str(&format!(
            "{}\n  dut : {} work.{}",
            kw("begin"),
            kw("entity"),
            circ.name
        ));
        if !pins.is_empty() {
            let mapping = pins
                .iter()
                .map(|p| format!("{0} => {0}", p.label()))
                .collect::<Vec<_>>();
            out.push_str(&format!(" {} ({})", kw("port map"), mapping.join(", ")));
        }
        out.push_str(&format!(
            ";\n{} {} platformIndependent;\n",
            kw("end"),
            kw("architecture")
        ));
        return out;
    }
    let wires = logisim_core::CircuitWires::from_circuit(circ);
    for (idx, b) in wires.buses.iter().enumerate() {
        if b.valid && b.width > 0 {
            let ty = if b.width == 1 {
                "std_logic".to_string()
            } else {
                format!("std_logic_vector({} {} 0)", b.width - 1, kw("downto"))
            };
            out.push_str(&format!("  {} s_logisimNet{idx} : {ty};\n", kw("signal")));
        }
    }
    out.push_str(&format!("{}\n", kw("begin")));
    for (i, pin) in pins.iter().enumerate() {
        let lbl = if pin.label().is_empty() {
            format!("pin_{i}")
        } else {
            pin.label().to_string()
        };
        if let Some(&b_idx) = wires.connectivity.point_to_bundle.get(&pin.location) {
            if wires.buses[b_idx].valid && wires.buses[b_idx].width > 0 {
                if pin.attrs.get_str("type", "input") == "input" {
                    out.push_str(&format!("  s_logisimNet{b_idx} <= {lbl};\n"));
                } else {
                    out.push_str(&format!("  {lbl} <= s_logisimNet{b_idx};\n"));
                }
            }
        }
    }
    emit_splitters(&wires, true, &mut out);
    for comp in &circ.components {
        if comp.factory.special_kind() == ComponentSpecialKind::Subcircuit {
            crate::hierarchy::emit(file, comp, &wires, true, &mut out);
        } else if matches!(comp.factory.name(), "D Flip-Flop" | "Register") {
            crate::sequential::emit(comp, &wires, true, &mut out);
        } else {
            emit_component_vhdl(comp, &wires, &mut out);
        }
    }
    out.push_str(&format!(
        "{} {} platformIndependent;\n",
        kw("end"),
        kw("architecture")
    ));
    out
}

fn emit_component_vhdl(
    comp: &logisim_core::ComponentInstance,
    wires: &logisim_core::CircuitWires,
    out: &mut String,
) {
    let ports = comp.ports();
    let net_name = |idx: usize| -> String {
        ports
            .get(idx)
            .and_then(|p| wires.connectivity.point_to_bundle.get(&p.location))
            .map(|b| format!("s_logisimNet{b}"))
            .expect("DRC checked gate connectivity")
    };
    match comp.factory.name() {
        "NOT Gate" if ports.len() >= 2 => {
            out.push_str(&format!("  {} <= not {};\n", net_name(0), net_name(1)));
        }
        "Buffer" if ports.len() >= 2 => {
            out.push_str(&format!("  {} <= {};\n", net_name(0), net_name(1)));
        }
        "AND Gate" | "OR Gate" | "NAND Gate" | "NOR Gate" | "XOR Gate" | "XNOR Gate"
            if ports.len() >= 3 =>
        {
            let op = match comp.factory.name() {
                "AND Gate" => "and",
                "OR Gate" => "or",
                "NAND Gate" => "and",
                "NOR Gate" => "or",
                "XOR Gate" => "xor",
                _ => "xor",
            };
            let rhs: Vec<String> = (1..ports.len()).map(net_name).collect();
            let expr = rhs.join(&format!(" {op} "));
            let expr = if matches!(comp.factory.name(), "NAND Gate" | "NOR Gate" | "XNOR Gate") {
                format!("not ({expr})")
            } else {
                expr
            };
            out.push_str(&format!("  {} <= {expr};\n", net_name(0)));
        }
        other => {
            out.push_str(&format!("  -- instance {} ({})\n", comp.label(), other));
        }
    }
}

fn emit_circuit_verilog(file: &ProjectFile, circ: &Circuit, shell: bool) -> String {
    let pins = hdl_ports(circ);
    let mut port_decls = Vec::new();
    for (i, pin) in pins.iter().enumerate() {
        let lbl = if pin.label().is_empty() {
            format!("pin_{i}")
        } else {
            pin.label().to_string()
        };
        let dir = if pin.attrs.get_str("type", "input") == "input" {
            "input"
        } else {
            "output"
        };
        let w = pin
            .attrs
            .get_width(
                logisim_data::StandardAttrs::WIDTH,
                logisim_data::BitWidth::ONE,
            )
            .width();
        if w == 1 {
            port_decls.push(format!("  {dir} wire {lbl}"));
        } else {
            port_decls.push(format!("  {dir} wire [{}:0] {lbl}", w - 1));
        }
    }
    let name = if shell {
        "logisimTopLevelShell"
    } else {
        &circ.name
    };
    let mut out = format!("module {name}(\n{}\n);\n", port_decls.join(",\n"));
    if shell {
        let mapping = pins
            .iter()
            .map(|p| format!(".{0}({0})", p.label()))
            .collect::<Vec<_>>();
        let instance = if pins.iter().any(|p| p.label() == "dut") {
            "s_logisimNetDut"
        } else {
            "dut"
        };
        out.push_str(&format!(
            "  {} {instance}({});\nendmodule\n",
            circ.name,
            mapping.join(", ")
        ));
        return out;
    }
    let wires = logisim_core::CircuitWires::from_circuit(circ);
    for (idx, b) in wires.buses.iter().enumerate() {
        if b.valid && b.width > 0 {
            if b.width == 1 {
                out.push_str(&format!("  wire s_logisimNet{idx};\n"));
            } else {
                out.push_str(&format!("  wire [{}:0] s_logisimNet{idx};\n", b.width - 1));
            }
        }
    }
    for (i, pin) in pins.iter().enumerate() {
        let lbl = if pin.label().is_empty() {
            format!("pin_{i}")
        } else {
            pin.label().to_string()
        };
        if let Some(&b_idx) = wires.connectivity.point_to_bundle.get(&pin.location) {
            if wires.buses[b_idx].valid && wires.buses[b_idx].width > 0 {
                if pin.attrs.get_str("type", "input") == "input" {
                    out.push_str(&format!("  assign s_logisimNet{b_idx} = {lbl};\n"));
                } else {
                    out.push_str(&format!("  assign {lbl} = s_logisimNet{b_idx};\n"));
                }
            }
        }
    }
    emit_splitters(&wires, false, &mut out);
    for comp in &circ.components {
        if comp.factory.special_kind() == ComponentSpecialKind::Subcircuit {
            crate::hierarchy::emit(file, comp, &wires, false, &mut out);
            continue;
        }
        if matches!(comp.factory.name(), "D Flip-Flop" | "Register") {
            crate::sequential::emit(comp, &wires, false, &mut out);
            continue;
        }
        let ports = comp.ports();
        let net_name = |idx: usize| -> String {
            ports
                .get(idx)
                .and_then(|p| wires.connectivity.point_to_bundle.get(&p.location))
                .map(|b| format!("s_logisimNet{b}"))
                .expect("DRC checked gate connectivity")
        };
        match comp.factory.name() {
            "NOT Gate" if ports.len() >= 2 => {
                out.push_str(&format!("  assign {} = ~{};\n", net_name(0), net_name(1)));
            }
            "Buffer" if ports.len() >= 2 => {
                out.push_str(&format!("  assign {} = {};\n", net_name(0), net_name(1)));
            }
            "AND Gate" if ports.len() >= 3 => {
                let rhs: Vec<String> = (1..ports.len()).map(net_name).collect();
                out.push_str(&format!(
                    "  assign {} = {};\n",
                    net_name(0),
                    rhs.join(" & ")
                ));
            }
            "OR Gate" if ports.len() >= 3 => {
                let rhs: Vec<String> = (1..ports.len()).map(net_name).collect();
                out.push_str(&format!(
                    "  assign {} = {};\n",
                    net_name(0),
                    rhs.join(" | ")
                ));
            }
            "XOR Gate" if ports.len() >= 3 => {
                let rhs: Vec<String> = (1..ports.len()).map(net_name).collect();
                out.push_str(&format!(
                    "  assign {} = {};\n",
                    net_name(0),
                    rhs.join(" ^ ")
                ));
            }
            "NAND Gate" if ports.len() >= 3 => {
                let rhs: Vec<String> = (1..ports.len()).map(net_name).collect();
                out.push_str(&format!(
                    "  assign {} = ~({});\n",
                    net_name(0),
                    rhs.join(" & ")
                ));
            }
            "NOR Gate" if ports.len() >= 3 => {
                let rhs: Vec<String> = (1..ports.len()).map(net_name).collect();
                out.push_str(&format!(
                    "  assign {} = ~({});\n",
                    net_name(0),
                    rhs.join(" | ")
                ));
            }
            "XNOR Gate" if ports.len() >= 3 => {
                let rhs: Vec<String> = (1..ports.len()).map(net_name).collect();
                out.push_str(&format!(
                    "  assign {} = ~({});\n",
                    net_name(0),
                    rhs.join(" ^ ")
                ));
            }
            _ => {}
        }
    }
    out.push_str("endmodule\n");
    out
}

fn emit_xdc_constraints(board: &FpgaBoard, top: &Circuit) -> String {
    let mut out = format!("# Constraints for {} ({})\n", board.name, board.chip.part);
    let mut clocks = top
        .components
        .iter()
        .filter(|c| c.factory.special_kind() == ComponentSpecialKind::Clock);
    if let (Some(clock), None) = (clocks.next(), clocks.next()) {
        if !board.clock.fpga_pin.is_empty() {
            let port = clock.label();
            out.push_str(&format!(
                "set_property PACKAGE_PIN {} [get_ports {port}]\nset_property IOSTANDARD {} [get_ports {port}]\n",
                board.clock.fpga_pin, board.clock.io_standard
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recursive_hierarchy_rejected_before_emission() {
        let mut file = ProjectFile::new("root");
        let root = file.circuits.get_mut("root").unwrap();
        let instance = logisim_core::circuit::SubcircuitFactory::arc_from_circuit(root);
        root.add_component(
            instance.clone(),
            logisim_data::Location::ORIGIN,
            instance.default_attributes(),
        );
        let result = generate_circuit_hdl(&file, "root", HdlLanguage::Verilog, None, false);
        assert!(result.files.is_empty());
        assert!(result
            .drc_issues
            .iter()
            .any(|issue| issue.message.contains("Recursive subcircuit")));
    }
}
