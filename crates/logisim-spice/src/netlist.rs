use crate::components::{AnalogRuntimeState, ANALOG_LIBRARY_ID};
use crate::error::SpiceError;
use crate::ltspice_compat::{format_spice_si, parse_spice_value};
use crate::solver::{simulate_netlist, SolverBackend, SpiceSimulationReport};
use logisim_core::circuit::Circuit;
use logisim_core::component::{ComponentId, ComponentSpecialKind};
use logisim_core::project::Project;
use logisim_core::state::{CircuitState, StateId};
use logisim_core::wires::Connectivity;
use logisim_data::{Location, Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

/// Result of running analog/mixed-signal SPICE extraction on a Logisim `Circuit`.
#[derive(Clone, Debug)]
pub struct ExtractedNetlist {
    pub deck: String,
    pub bundle_to_node: HashMap<usize, String>,
    pub comp_nodes: HashMap<ComponentId, Vec<String>>,
    pub comp_element_names: HashMap<ComponentId, String>,
    pub has_analog_ground: bool,
    pub has_analysis_directive: bool,
    pub analog_component_count: usize,
    pub digital_vdd: f64,
}

/// Electrical Rules Check diagnostic for analog/mixed-signal schematics.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalogErcIssue {
    pub severity: String,
    pub code: String,
    pub source: String,
    pub message: String,
    pub x: i32,
    pub y: i32,
    pub has_loc: bool,
}

/// Optional explicit analysis override when simulating from GUI/CLI.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SpiceRunOptions {
    pub analysis_override: Option<String>,
    pub digital_vdd: f64,
    pub backend: SolverBackend,
}

impl SpiceRunOptions {
    pub fn with_analysis(mut self, cmd: impl Into<String>) -> Self {
        let s = cmd.into();
        if !s.trim().is_empty() {
            self.analysis_override = Some(s);
        }
        self
    }
}

fn sanitize_node_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    while out.contains("__") {
        out = out.replace("__", "_");
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "N_unnamed".to_string()
    } else if trimmed.starts_with(|c: char| c.is_ascii_digit()) && trimmed != "0" {
        format!("N_{trimmed}")
    } else {
        trimmed
    }
}

fn is_ground_label(lbl: &str) -> bool {
    let t = lbl.trim();
    t == "0" || t.eq_ignore_ascii_case("GND") || t.eq_ignore_ascii_case("AGND")
}

/// Extracts a complete SPICE netlist from a Logisim `Circuit` (with optional live `CircuitState`
/// for mixed-signal `Pin`/`Clock`/`DAC Bridge` stimulus voltages).
pub fn extract_spice_netlist(
    circuit: &Circuit,
    state: Option<&CircuitState>,
    opts: &SpiceRunOptions,
) -> Result<ExtractedNetlist, SpiceError> {
    let vdd = if opts.digital_vdd > 0.0 {
        opts.digital_vdd
    } else {
        5.0
    };

    let mut work = circuit.clone();
    work.repair_wires();
    let conn = Connectivity::build(&work);

    // 1. Assign SPICE node names to every bundle
    let mut bundle_to_node: HashMap<usize, String> = HashMap::new();
    let mut has_analog_ground = false;

    for comp in &work.components {
        let lib = comp.factory.library_id();
        let cname = comp.factory.name();
        let ports = comp.ports();

        if lib == ANALOG_LIBRARY_ID && cname == "Analog Ground" {
            has_analog_ground = true;
            if let Some(p) = ports.first() {
                if let Some(&b_idx) = conn.point_to_bundle.get(&p.location) {
                    bundle_to_node.insert(b_idx, "0".to_string());
                }
            }
        }
    }

    // Named nodes from VoltageProbe, Tunnel, or labeled Pins/Probes
    let mut used_names: HashSet<String> = HashSet::from(["0".to_string()]);
    for comp in &work.components {
        let lib = comp.factory.library_id();
        let cname = comp.factory.name();
        let lbl = comp.label().trim();
        let special = comp.factory.special_kind();

        if (lib == ANALOG_LIBRARY_ID && cname == "Voltage Probe")
            || special == ComponentSpecialKind::Tunnel
            || special == ComponentSpecialKind::Pin
            || special == ComponentSpecialKind::Probe
        {
            if let Some(p) = comp.ports().first() {
                if let Some(&b_idx) = conn.point_to_bundle.get(&p.location) {
                    if let std::collections::hash_map::Entry::Vacant(e) = bundle_to_node.entry(b_idx)
                    {
                        if is_ground_label(lbl) && !lbl.is_empty() {
                            has_analog_ground = true;
                            e.insert("0".to_string());
                        } else if !lbl.is_empty() {
                            let mut cand = sanitize_node_name(lbl);
                            if cand == "0" {
                                cand = "n_0".to_string();
                            }
                            let unique = make_unique(&cand, &mut used_names);
                            e.insert(unique);
                        }
                    }
                }
            }
        }
    }

    // Auto-name remaining connected wire bundles sequentially (`N001`, `N002`, ...)
    let mut net_counter = 1usize;
    let mut sorted_bundles: Vec<usize> = (0..conn.bundles.len()).collect();
    sorted_bundles.sort_unstable();
    for b_idx in sorted_bundles {
        if let std::collections::hash_map::Entry::Vacant(e) = bundle_to_node.entry(b_idx) {
            let name = loop {
                let cand = format!("N{net_counter:03}");
                net_counter += 1;
                if used_names.insert(cand.clone()) {
                    break cand;
                }
            };
            e.insert(name);
        }
    }

    // Track which bundles belong to Analog components (so we know which digital Pins/Clocks bridge in)
    let mut analog_bundles: HashSet<usize> = HashSet::new();
    for comp in &work.components {
        if comp.factory.library_id() == ANALOG_LIBRARY_ID {
            for p in comp.ports() {
                if let Some(&b_idx) = conn.point_to_bundle.get(&p.location) {
                    analog_bundles.insert(b_idx);
                }
            }
        }
    }

    let mut lines = vec![format!("* Logisim-evolution SPICE Deck: {}", work.name)];
    let mut directives = Vec::new();
    let mut ref_counts: HashMap<char, usize> = HashMap::new();
    let mut comp_nodes: HashMap<ComponentId, Vec<String>> = HashMap::new();
    let mut comp_element_names: HashMap<ComponentId, String> = HashMap::new();
    let mut used_elem_names: HashSet<String> = HashSet::new();
    let mut opamp_models: Vec<String> = Vec::new();
    let mut sw_models: Vec<String> = Vec::new();
    let mut analog_component_count = 0usize;
    let mut has_analysis_directive = false;

    let node_for_port = |loc: Location, isolated_idx: &mut usize| -> String {
        if let Some(&b_idx) = conn.point_to_bundle.get(&loc) {
            if let Some(n) = bundle_to_node.get(&b_idx) {
                return n.clone();
            }
        }
        *isolated_idx += 1;
        format!("NC_{}", *isolated_idx)
    };
    let mut nc_idx = 0usize;

    for comp in &work.components {
        let lib = comp.factory.library_id();
        let cname = comp.factory.name();
        let ports = comp.ports();

        let pnodes: Vec<String> = ports
            .iter()
            .map(|p| node_for_port(p.location, &mut nc_idx))
            .collect();
        comp_nodes.insert(comp.id, pnodes.clone());

        if lib == ANALOG_LIBRARY_ID {
            analog_component_count += 1;
            let raw_lbl = comp.label().trim();
            match cname {
                "Analog Ground" | "Voltage Probe" => {}
                "SPICE Directive" => {
                    let dir = comp.attrs.get_str("directive", "");
                    let is_comment = comp
                        .attrs
                        .get_str("kind", "Directive (.dot)")
                        .starts_with("Comment");
                    if !is_comment {
                        for dline in dir.lines() {
                            let dl = dline.trim();
                            if dl.is_empty() {
                                continue;
                            }
                            let low = dl.to_ascii_lowercase();
                            if low.starts_with(".tran")
                                || low.starts_with(".ac")
                                || low.starts_with(".dc")
                                || low.starts_with(".op")
                                || low.starts_with(".noise")
                                || low.starts_with(".tf")
                                || low.starts_with(".sens")
                                || low.starts_with(".pz")
                            {
                                has_analysis_directive = true;
                            }
                            directives.push(dl.to_string());
                        }
                    }
                }
                "Resistor" => {
                    let inst = assign_ref('R', raw_lbl, &mut ref_counts, &mut used_elem_names);
                    comp_element_names.insert(comp.id, inst.clone());
                    let val = norm_attr_val(&comp.attrs, "value", "1k");
                    lines.push(format!("{inst} {} {} {val}", pnodes[0], pnodes[1]));
                }
                "Capacitor" => {
                    let inst = assign_ref('C', raw_lbl, &mut ref_counts, &mut used_elem_names);
                    comp_element_names.insert(comp.id, inst.clone());
                    let val = norm_attr_val(&comp.attrs, "value", "1u");
                    let rser = norm_attr_val(&comp.attrs, "rser", "0");
                    let ic = comp.attrs.get_str("ic", "").trim();
                    let mut card = format!("{inst} {} {} {val}", pnodes[0], pnodes[1]);
                    if !rser.is_empty() && rser != "0" {
                        card.push_str(&format!(" Rser={rser}"));
                    }
                    if !ic.is_empty() {
                        card.push_str(&format!(" IC={ic}"));
                    }
                    lines.push(card);
                }
                "Inductor" => {
                    let inst = assign_ref('L', raw_lbl, &mut ref_counts, &mut used_elem_names);
                    comp_element_names.insert(comp.id, inst.clone());
                    let val = norm_attr_val(&comp.attrs, "value", "10m");
                    let rser = norm_attr_val(&comp.attrs, "rser", "0");
                    let ic = comp.attrs.get_str("ic", "").trim();
                    let mut card = format!("{inst} {} {} {val}", pnodes[0], pnodes[1]);
                    if !rser.is_empty() && rser != "0" {
                        card.push_str(&format!(" Rser={rser}"));
                    }
                    if !ic.is_empty() {
                        card.push_str(&format!(" IC={ic}"));
                    }
                    lines.push(card);
                }
                "Diode" => {
                    let inst = assign_ref('D', raw_lbl, &mut ref_counts, &mut used_elem_names);
                    comp_element_names.insert(comp.id, inst.clone());
                    let kind = comp.attrs.get_str("kind", "Standard");
                    let mut model = comp.attrs.get_str("model", "1N4148").trim().to_string();
                    if model.is_empty() || (model == "1N4148" && kind != "Standard") {
                        model = match kind {
                            "Schottky" => "1N5819".into(),
                            "Zener" => "1N4733".into(),
                            "LED" => "LED".into(),
                            _ => "1N4148".into(),
                        };
                    }
                    lines.push(format!("{inst} {} {} {model}", pnodes[0], pnodes[1]));
                }
                "BJT Transistor" => {
                    let inst = assign_ref('Q', raw_lbl, &mut ref_counts, &mut used_elem_names);
                    comp_element_names.insert(comp.id, inst.clone());
                    let pol = comp.attrs.get_str("polarity", "NPN");
                    let mut model = comp.attrs.get_str("model", "2N2222").trim().to_string();
                    if model.is_empty() {
                        model = if pol.eq_ignore_ascii_case("PNP") {
                            "2N3906".into()
                        } else {
                            "2N2222".into()
                        };
                    }
                    // Qname C B E model
                    lines.push(format!(
                        "{inst} {} {} {} {model}",
                        pnodes[0], pnodes[1], pnodes[2]
                    ));
                }
                "MOSFET" => {
                    let inst = assign_ref('M', raw_lbl, &mut ref_counts, &mut used_elem_names);
                    comp_element_names.insert(comp.id, inst.clone());
                    let pol = comp.attrs.get_str("polarity", "NMOS");
                    let mut model = comp.attrs.get_str("model", "NMOS_STD").trim().to_string();
                    if model.is_empty() {
                        model = if pol.contains('P') {
                            "PMOS_STD".into()
                        } else {
                            "NMOS_STD".into()
                        };
                    }
                    let w = comp.attrs.get_str("w", "").trim();
                    let l = comp.attrs.get_str("l", "").trim();
                    let mut card = format!(
                        "{inst} {} {} {} {} {model}",
                        pnodes[0], pnodes[1], pnodes[2], pnodes[2]
                    );
                    if !w.is_empty() {
                        card.push_str(&format!(" W={w}"));
                    }
                    if !l.is_empty() {
                        card.push_str(&format!(" L={l}"));
                    }
                    lines.push(card);
                }
                "Op-Amp" => {
                    let inst = assign_ref('X', raw_lbl, &mut ref_counts, &mut used_elem_names);
                    comp_element_names.insert(comp.id, inst.clone());
                    let gain = parse_spice_value(comp.attrs.get_str("gain", "100k")).unwrap_or(1e5);
                    let gbw = parse_spice_value(comp.attrs.get_str("gbw", "10Meg")).unwrap_or(1e7);
                    let f_pole = (gbw / gain.max(1.0)).max(1.0);
                    let c_pole = 1.0 / (2.0 * std::f64::consts::PI * 1000.0 * f_pole);
                    let sub_name = format!("__LOGISIM_OPAMP_{}", comp.id.0);
                    lines.push(format!(
                        "{inst} {} {} {} {sub_name}",
                        pnodes[0], pnodes[1], pnodes[2]
                    ));
                    // Dominate-pole macromodel (handles OP, DC, AC Bode roll-off, and Tran cleanly!)
                    opamp_models.push(format!(
                        ".subckt {sub_name} inp inn out\n\
                         R_in inp inn 10Meg\n\
                         G_gain 0 mid inp inn {}\n\
                         R_pole mid 0 1k\n\
                         C_pole mid 0 {}\n\
                         E_buf out_int 0 mid 0 1\n\
                         R_out out_int out 10\n\
                         .ends {sub_name}",
                        format_spice_si(gain / 1000.0),
                        format_spice_si(c_pole)
                    ));
                }
                "Voltage Source" | "Current Source" => {
                    let prefix = if cname == "Current Source" { 'I' } else { 'V' };
                    let inst = assign_ref(prefix, raw_lbl, &mut ref_counts, &mut used_elem_names);
                    comp_element_names.insert(comp.id, inst.clone());
                    let card = format_independent_source(&inst, &pnodes[0], &pnodes[1], &comp.attrs);
                    lines.push(card);
                }
                "Behavioral Source" => {
                    let inst = assign_ref('B', raw_lbl, &mut ref_counts, &mut used_elem_names);
                    comp_element_names.insert(comp.id, inst.clone());
                    let expr = comp.attrs.get_str("expr", "V=0").trim();
                    lines.push(format!("{inst} {} {} {expr}", pnodes[0], pnodes[1]));
                }
                "Voltage Switch" => {
                    let inst = assign_ref('S', raw_lbl, &mut ref_counts, &mut used_elem_names);
                    comp_element_names.insert(comp.id, inst.clone());
                    let model_base = sanitize_node_name(comp.attrs.get_str("model", "SW_STD"));
                    let mod_name = format!("{model_base}_{}", comp.id.0);
                    let vt = norm_attr_val(&comp.attrs, "vt", "2.5");
                    let vh = norm_attr_val(&comp.attrs, "vh", "0.1");
                    let ron = norm_attr_val(&comp.attrs, "ron", "0.1");
                    let roff = norm_attr_val(&comp.attrs, "roff", "1G");
                    lines.push(format!(
                        "{inst} {} {} {} {} {mod_name}",
                        pnodes[0], pnodes[1], pnodes[2], pnodes[3]
                    ));
                    sw_models.push(format!(
                        ".model {mod_name} SW(Ron={ron} Roff={roff} Vt={vt} Vh={vh})"
                    ));
                }
                "Controlled Source" => {
                    let is_vccs = comp.attrs.get_str("kind", "VCVS (E)").contains('G');
                    let prefix = if is_vccs { 'G' } else { 'E' };
                    let inst = assign_ref(prefix, raw_lbl, &mut ref_counts, &mut used_elem_names);
                    comp_element_names.insert(comp.id, inst.clone());
                    let gain = norm_attr_val(&comp.attrs, "gain", "10");
                    lines.push(format!(
                        "{inst} {} {} {} {} {gain}",
                        pnodes[0], pnodes[1], pnodes[2], pnodes[3]
                    ));
                }
                "Potentiometer" => {
                    let inst = assign_ref('R', raw_lbl, &mut ref_counts, &mut used_elem_names);
                    comp_element_names.insert(comp.id, inst.clone());
                    let total = parse_spice_value(comp.attrs.get_str("value", "10k")).unwrap_or(10_000.0);
                    let wiper = parse_spice_value(comp.attrs.get_str("wiper", "0.5"))
                        .unwrap_or(0.5)
                        .clamp(0.001, 0.999);
                    let r_top = (total * wiper).max(1e-3);
                    let r_bot = (total * (1.0 - wiper)).max(1e-3);
                    lines.push(format!(
                        "{inst}_A {} {} {}",
                        pnodes[0],
                        pnodes[2],
                        format_spice_si(r_top)
                    ));
                    lines.push(format!(
                        "{inst}_B {} {} {}",
                        pnodes[2],
                        pnodes[1],
                        format_spice_si(r_bot)
                    ));
                }
                "ADC Bridge" => {
                    let inst = assign_ref('R', raw_lbl, &mut ref_counts, &mut used_elem_names);
                    comp_element_names.insert(comp.id, inst.clone());
                    lines.push(format!("{inst}_adc_sense {} 0 10Meg", pnodes[0]));
                }
                "DAC Bridge" => {
                    let inst = assign_ref('V', raw_lbl, &mut ref_counts, &mut used_elem_names);
                    comp_element_names.insert(comp.id, inst.clone());
                    let vref = parse_spice_value(comp.attrs.get_str("vref", "5")).unwrap_or(5.0);
                    let rout = norm_attr_val(&comp.attrs, "rout", "100");
                    let v_out = read_dac_voltage(comp, state, ports.first(), vref);
                    let drv_node = format!("__dac_{}_drv", comp.id.0);
                    lines.push(format!("{inst} {drv_node} 0 {}", format_spice_si(v_out)));
                    lines.push(format!("R__dac_{} {drv_node} {} {rout}", comp.id.0, pnodes[1]));
                }
                _ => {}
            }
        } else {
            // Bridge digital stimulus (Wiring/Pin Input, Clock, Constant) touching any analog bundle
            let special = comp.factory.special_kind();
            let touches_analog = ports.iter().any(|p| {
                conn.point_to_bundle
                    .get(&p.location)
                    .is_some_and(|b| analog_bundles.contains(b))
            });
            if !touches_analog {
                continue;
            }
            if special == ComponentSpecialKind::Pin
                && comp.attrs.get_str("type", "input") == "input"
            {
                if let Some(p) = ports.first() {
                    let node = &pnodes[0];
                    if node != "0" {
                        let dig_v = read_location_digital_voltage(state, p.location, vdd);
                        let src = assign_ref('V', raw_tag(comp), &mut ref_counts, &mut used_elem_names);
                        let mid = format!("__dig_src_{}", comp.id.0);
                        lines.push(format!("{src} {mid} 0 {}", format_spice_si(dig_v)));
                        lines.push(format!("R__dig_{} {mid} {node} 10", comp.id.0));
                    }
                }
            } else if cname == "Constant" {
                if !ports.is_empty() {
                    let node = &pnodes[0];
                    if node != "0" {
                        let val_u64 = comp.attrs.get_u64("value", 1);
                        let dig_v = if val_u64 != 0 { vdd } else { 0.0 };
                        let src = assign_ref('V', "V_CONST", &mut ref_counts, &mut used_elem_names);
                        lines.push(format!("{src} {node} 0 {}", format_spice_si(dig_v)));
                    }
                }
            } else if special == ComponentSpecialKind::Clock {
                if let Some(p) = ports.first() {
                    let node = &pnodes[0];
                    if node != "0" {
                        let dig_v = read_location_digital_voltage(state, p.location, vdd);
                        let src = assign_ref('V', "V_CLK", &mut ref_counts, &mut used_elem_names);
                        let mid = format!("__clk_src_{}", comp.id.0);
                        lines.push(format!(
                            "{src} {mid} 0 DC {} PULSE(0 {} 0 1n 1n 500u 1m)",
                            format_spice_si(dig_v),
                            format_spice_si(vdd)
                        ));
                        lines.push(format!("R__clk_{} {mid} {node} 10", comp.id.0));
                    }
                }
            }
        }
    }

    lines.extend(opamp_models);
    lines.extend(sw_models);

    if let Some(ref ov) = opts.analysis_override {
        // Explicit CLI/GUI analysis overrides any schematic `.tran`/`.ac`/`.dc`/`.op`
        let filtered: Vec<String> = directives
            .into_iter()
            .filter(|d| {
                let l = d.to_ascii_lowercase();
                !(l.starts_with(".tran")
                    || l.starts_with(".ac")
                    || l.starts_with(".dc")
                    || l.starts_with(".op")
                    || l.starts_with(".noise")
                    || l.starts_with(".tf")
                    || l.starts_with(".sens"))
            })
            .collect();
        lines.extend(filtered);
        lines.push(ov.trim().to_string());
        has_analysis_directive = true;
    } else {
        lines.extend(directives);
        if !has_analysis_directive {
            lines.push(".op".to_string());
        }
    }
    lines.push(".end".to_string());

    Ok(ExtractedNetlist {
        deck: lines.join("\n"),
        bundle_to_node,
        comp_nodes,
        comp_element_names,
        has_analog_ground,
        has_analysis_directive,
        analog_component_count,
        digital_vdd: vdd,
    })
}

fn raw_tag(c: &logisim_core::ComponentInstance) -> &str {
    let l = c.label().trim();
    if l.is_empty() {
        "DIG"
    } else {
        l
    }
}

fn read_dac_voltage(
    comp: &logisim_core::ComponentInstance,
    state: Option<&CircuitState>,
    din_port: Option<&logisim_core::component::Port>,
    vref: f64,
) -> f64 {
    if let Some(st) = state {
        if let Some(p) = din_port {
            let val = st.value_at(StateId(0), p.location);
            if val.is_fully_defined() {
                let bits = val.width().max(1);
                let max_code = ((1u64 << bits) - 1).max(1) as f64;
                return vref * (val.value_bits() as f64 / max_code);
            }
        }
        if let Some(rt) = st
            .node(StateId(0))
            .component_states
            .get(&comp.id)
            .and_then(|b| b.as_any().downcast_ref::<AnalogRuntimeState>())
        {
            if let Some(&v) = rt.node_voltages.first() {
                return v;
            }
        }
    }
    0.0
}

fn read_location_digital_voltage(
    state: Option<&CircuitState>,
    loc: Location,
    vdd: f64,
) -> f64 {
    if let Some(st) = state {
        let val = st.value_at(StateId(0), loc);
        if val == Value::TRUE || val.value_bits() != 0 && val.is_fully_defined() {
            return vdd;
        }
    }
    0.0
}

fn format_independent_source(
    inst: &str,
    p_pos: &str,
    p_neg: &str,
    attrs: &logisim_data::AttributeSet,
) -> String {
    let wf = attrs.get_str("waveform", "DC");
    let dc = norm_attr_val(attrs, "dc", "0");
    let ac = norm_attr_val(attrs, "ac", "0");
    let params = attrs.get_str("params", "").trim();
    let rser = attrs.get_str("rser", "0").trim();

    let mut card = format!("{inst} {p_pos} {p_neg}");
    if !dc.is_empty() && wf == "DC" {
        card.push_str(&format!(" DC {dc}"));
    } else if wf != "DC" {
        if !dc.is_empty() {
            card.push_str(&format!(" DC {dc}"));
        }
        if wf != "AC" && !params.is_empty() {
            let inner = params.trim_start_matches('(').trim_end_matches(')');
            card.push_str(&format!(" {wf}({inner})"));
        } else if wf == "SIN" {
            card.push_str(" SIN(0 5 1k)");
        } else if wf == "PULSE" {
            card.push_str(" PULSE(0 5 0 10n 10n 500u 1m)");
        } else if wf == "EXP" {
            card.push_str(" EXP(0 5 0 100u 500u 200u)");
        } else if wf == "PWL" {
            card.push_str(" PWL(0 0 1m 5)");
        }
    }
    if !ac.is_empty() && ac != "0" {
        card.push_str(&format!(" AC {ac}"));
    } else if wf == "AC" {
        card.push_str(" AC 1");
    }
    if !rser.is_empty() && rser != "0" {
        card.push_str(&format!(" Rser={rser}"));
    }
    card
}

fn norm_attr_val(attrs: &logisim_data::AttributeSet, key: &str, default: &str) -> String {
    let v = attrs.get_str(key, default).trim();
    if v.is_empty() {
        default.to_string()
    } else {
        v.replace('\u{00B5}', "u").replace('\u{03BC}', "u")
    }
}

fn make_unique(base: &str, used: &mut HashSet<String>) -> String {
    if used.insert(base.to_string()) {
        return base.to_string();
    }
    for idx in 1.. {
        let cand = format!("{base}_{idx}");
        if used.insert(cand.clone()) {
            return cand;
        }
    }
    unreachable!()
}

fn assign_ref(
    prefix: char,
    raw_lbl: &str,
    counts: &mut HashMap<char, usize>,
    used: &mut HashSet<String>,
) -> String {
    let sanitized = if !raw_lbl.is_empty() {
        let s = sanitize_node_name(raw_lbl);
        if s.starts_with(|c: char| c.eq_ignore_ascii_case(&prefix)) {
            s
        } else {
            format!("{prefix}_{s}")
        }
    } else {
        String::new()
    };
    if !sanitized.is_empty() && used.insert(sanitized.to_ascii_uppercase()) {
        return sanitized;
    }
    loop {
        let entry = counts.entry(prefix).or_insert(0);
        *entry += 1;
        let cand = format!("{prefix}{entry}");
        if used.insert(cand.to_ascii_uppercase()) {
            return cand;
        }
    }
}

/// Evaluates analog / SPICE electrical rules checks on `circuit`.
pub fn validate_analog_erc(circuit: &Circuit) -> Vec<AnalogErcIssue> {
    let mut issues = Vec::new();
    let analog_comps: Vec<_> = circuit
        .components
        .iter()
        .filter(|c| c.factory.library_id() == ANALOG_LIBRARY_ID)
        .collect();
    if analog_comps.is_empty() {
        return issues;
    }

    let mut work = circuit.clone();
    work.repair_wires();
    let conn = Connectivity::build(&work);

    let has_ground = work.components.iter().any(|c| {
        (c.factory.library_id() == ANALOG_LIBRARY_ID && c.factory.name() == "Analog Ground")
            || is_ground_label(c.label())
    });

    if !has_ground {
        let first = analog_comps[0];
        issues.push(AnalogErcIssue {
            severity: "error".into(),
            code: "SPICE-GND".into(),
            source: work.name.clone(),
            message: "Analog circuit has no Analog Ground (`0`) reference node".into(),
            x: first.location.x,
            y: first.location.y,
            has_loc: true,
        });
    }

    for comp in &analog_comps {
        let cname = comp.factory.name();
        if cname == "SPICE Directive" || cname == "Analog Ground" || cname == "Voltage Probe" {
            continue;
        }
        let ports = comp.ports();
        for (idx, p) in ports.iter().enumerate() {
            let connected = conn
                .point_to_bundle
                .get(&p.location)
                .is_some_and(|&bi| {
                    let b = &conn.bundles[bi];
                    b.locations.len() > 1 || b.connections.len() > 1
                });
            if !connected {
                issues.push(AnalogErcIssue {
                    severity: "warning".into(),
                    code: "SPICE-FLT".into(),
                    source: format!("{} ({},{})", cname, p.location.x, p.location.y),
                    message: format!("Floating analog terminal {idx} on {cname}"),
                    x: p.location.x,
                    y: p.location.y,
                    has_loc: true,
                });
            }
        }
    }

    issues
}

/// Extracts SPICE deck from the current `Project` circuit, simulates via `solver`, pushes live
/// node voltages/branch currents into `AnalogRuntimeState` on all components, marks mixed-signal
/// `ADC Bridge` blocks dirty, and runs digital propagation!
pub fn run_project_spice(
    project: &mut Project,
    base_dir: Option<&Path>,
    opts: &SpiceRunOptions,
) -> Result<(ExtractedNetlist, SpiceSimulationReport), SpiceError> {
    let cname = project.current_circuit.clone();
    let circ = project
        .file
        .circuits
        .get(&cname)
        .ok_or_else(|| SpiceError::Sim(format!("Circuit '{cname}' not found")))?;

    let extracted = extract_spice_netlist(circ, Some(&project.root_state), opts)?;
    let report = simulate_netlist(&extracted.deck, base_dir, opts.backend)?;
    apply_spice_solution_to_project(project, &extracted, &report);
    Ok((extracted, report))
}

/// Applies solved SPICE node voltages & currents back onto component `AnalogRuntimeState` entries
/// and propagates mixed-signal `ADC Bridge` outputs through the digital simulator.
pub fn apply_spice_solution_to_project(
    project: &mut Project,
    extracted: &ExtractedNetlist,
    report: &SpiceSimulationReport,
) {
    let op_map: BTreeMap<String, f64> = report
        .operating_point_map()
        .into_iter()
        .map(|(k, v)| (k.to_ascii_lowercase(), v))
        .collect();

    let cname = project.current_circuit.clone();
    let Some(circ) = project.file.circuits.get(&cname) else {
        return;
    };

    let mut dirty_ids = Vec::new();
    for comp in &circ.components {
        if comp.factory.library_id() != ANALOG_LIBRARY_ID {
            continue;
        }
        let nodes = extracted
            .comp_nodes
            .get(&comp.id)
            .cloned()
            .unwrap_or_default();
        let node_voltages: Vec<f64> = nodes
            .iter()
            .map(|n| {
                if n == "0" {
                    0.0
                } else {
                    let key = format!("v({})", n.to_ascii_lowercase());
                    op_map.get(&key).copied().unwrap_or(0.0)
                }
            })
            .collect();

        let branch_current = extracted
            .comp_element_names
            .get(&comp.id)
            .and_then(|ename| {
                let bkey = format!("{}#branch", ename.to_ascii_lowercase());
                op_map.get(&bkey).copied().or_else(|| {
                    if ename.to_ascii_uppercase().starts_with('R') && node_voltages.len() >= 2 {
                        let r = parse_spice_value(comp.attrs.get_str("value", "1k")).unwrap_or(1e3);
                        Some((node_voltages[0] - node_voltages[1]) / r.max(1e-12))
                    } else {
                        None
                    }
                })
            })
            .unwrap_or(0.0);

        let v0 = node_voltages.first().copied().unwrap_or(0.0);
        let summary = if comp.factory.name() == "Voltage Probe" || comp.factory.name() == "ADC Bridge" {
            format!("{}V", format_spice_si(v0))
        } else if node_voltages.len() >= 2 {
            let dv = node_voltages[0] - node_voltages[1];
            if branch_current.abs() > 1e-15 {
                format!("Δ{}V / {}A", format_spice_si(dv), format_spice_si(branch_current))
            } else {
                format!("{}V / {}V", format_spice_si(node_voltages[0]), format_spice_si(node_voltages[1]))
            }
        } else {
            String::new()
        };

        let rt = AnalogRuntimeState {
            has_solution: true,
            node_voltages,
            branch_current,
            power_watts: (v0 * branch_current).abs(),
            summary,
        };
        project.root_state.nodes[0]
            .component_states
            .insert(comp.id, Box::new(rt));
        if comp.factory.name() == "ADC Bridge" {
            dirty_ids.push(comp.id);
        }
    }

    for id in dirty_ids {
        project.root_state.nodes[0].mark_component_dirty(id);
    }
    project.propagate();
}
