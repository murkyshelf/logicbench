use crate::version::LogisimVersion;
use crate::FileError;
use logisim_core::circuit::{BoardMapData, BoardMappingEntry, SubcircuitFactory};
use logisim_core::project::{
    default_library_entries, LibraryEntry, Options, ProjectFile, ToolMapping, ToolbarItem,
    UndefinedGateMode, VhdlUnit,
};
use logisim_core::{Circuit, ComponentFactory, ComponentSpecialKind, FactoryRegistry, Wire};
use logisim_data::{
    AttributeSet, AttributeValue, BitWidth, Bounds, Direction, Location, StandardAttrs,
};
use logisim_draw::svg::parse_appear_node;
use roxmltree::{Document, Node};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Maps an XML `<lib desc="...">` attribute to our internal `FactoryRegistry` `library_id`.
pub fn builtin_desc_to_library_id(desc: &str) -> Option<&'static str> {
    let trimmed = desc.trim();
    let raw = trimmed.strip_prefix('#')?;
    match raw {
        "Wiring" => Some("Wiring"),
        "Gates" => Some("Gates"),
        "Plexers" => Some("Plexers"),
        "Arithmetic" => Some("Arithmetic"),
        "FPArithmetic" => Some("FPArithmetic"),
        "Memory" => Some("Memory"),
        "I/O" => Some("I/O"),
        "TTL" => Some("TTL"),
        "HDL-IP" => Some("HDL-IP"),
        "TCL" => Some("TCL"),
        "Base" => Some("Base"),
        "BFH-Praktika" => Some("BFH-Praktika"),
        "Input/Output-Extra" | "ExtraIO" => Some("Input/Output-Extra"),
        "Soc" => Some("Soc"),
        "Analog" | "SPICE" => Some("Analog"),
        "Legacy" => Some("Legacy"),
        _ => None,
    }
}

/// Maps internal `FactoryRegistry` `library_id` to canonical XML `#desc`.
pub fn library_id_to_builtin_desc(lib_id: &str) -> String {
    format!("#{lib_id}")
}

/// Reads a `.circ` file from disk, resolving relative `file#` library paths.
pub fn read_circ_file(
    path: impl AsRef<Path>,
    registry: &FactoryRegistry,
) -> Result<ProjectFile, FileError> {
    let path = path.as_ref();
    let xml = std::fs::read_to_string(path)?;
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let mut visited = HashSet::new();
    visited.insert(canonical);
    read_circ_internal(&xml, path.parent(), registry, &mut visited)
}

/// Parses `.circ` XML content from a string.
pub fn read_circ_str(
    xml: &str,
    base_dir: Option<&Path>,
    registry: &FactoryRegistry,
) -> Result<ProjectFile, FileError> {
    let mut visited = HashSet::new();
    read_circ_internal(xml, base_dir, registry, &mut visited)
}

#[derive(Clone)]
enum ResolvedLib {
    Builtin(String),
    External(Box<ProjectFile>),
    Legacy,
}

fn read_circ_internal(
    xml: &str,
    base_dir: Option<&Path>,
    registry: &FactoryRegistry,
    visited_files: &mut HashSet<PathBuf>,
) -> Result<ProjectFile, FileError> {
    let doc = Document::parse(xml)?;
    let root = doc.root_element();
    if root.tag_name().name() != "project" {
        return Err(FileError::Format(format!(
            "Expected root element <project>, found <{}>",
            root.tag_name().name()
        )));
    }

    let source_raw = root.attribute("source").unwrap_or("");
    let source_ver = if source_raw.is_empty() {
        LogisimVersion::parse(LogisimVersion::CURRENT_STR)
    } else {
        LogisimVersion::parse(source_raw)
    };
    let is_holy_cross = source_ver.is_holy_cross(source_raw);
    let is_evolution = true;
    let needs_legacy_23 = source_ver < LogisimVersion::new(2, 3, 0, "");
    let needs_legacy_26 = source_ver < LogisimVersion::new(2, 6, 3, "");
    let needs_legacy_27 = source_ver < LogisimVersion::new(2, 7, 2, "") && !source_raw.is_empty();
    let needs_legacy_41 =
        source_ver > LogisimVersion::new(0, 0, 0, "") && source_ver < LogisimVersion::new(4, 1, 0, "dev");

    let mut file = ProjectFile {
        source_version: if source_raw.is_empty() {
            LogisimVersion::CURRENT_STR.to_string()
        } else {
            source_raw.to_string()
        },
        libraries: Vec::new(),
        main_circuit: String::new(),
        options: Options::default(),
        mappings: Vec::new(),
        toolbar: Vec::new(),
        circuits: HashMap::new(),
        circuit_order: Vec::new(),
        vhdl_units: Vec::new(),
        messages: Vec::new(),
        file_path: None,
    };

    if needs_legacy_27 {
        file.messages.push(
            "Opened pre-2.7.2 Logisim file in compatibility mode; component defaults upgraded."
                .to_string(),
        );
    }

    // 1. Parse <lib> entries
    let mut lib_map: HashMap<String, ResolvedLib> = HashMap::new();
    let mut desc_to_lib_name: HashMap<String, String> = HashMap::new();
    let mut external_subcircuits: HashMap<(String, String), Circuit> = HashMap::new();

    for lib_node in child_elements(root, "lib") {
        let name = lib_node
            .attribute("name")
            .ok_or_else(|| FileError::Format("<lib> missing 'name' attribute".into()))?
            .to_string();
        let desc = lib_node
            .attribute("desc")
            .ok_or_else(|| FileError::Format("<lib> missing 'desc' attribute".into()))?
            .to_string();

        let mut tool_overrides = Vec::new();
        for tool_node in child_elements(lib_node, "tool") {
            if let Some(tname) = tool_node.attribute("name") {
                let mut pairs = collect_raw_attrs(tool_node);
                if name_matches_desc(&desc, "#Wiring") && tname == "Pin" {
                    pairs = upgrade_pin_attrs(pairs);
                }
                tool_overrides.push((tname.to_string(), pairs));
            }
        }

        if let Some(lib_id) = builtin_desc_to_library_id(&desc) {
            if lib_id == "Legacy" {
                lib_map.insert(name.clone(), ResolvedLib::Legacy);
            } else {
                lib_map.insert(name.clone(), ResolvedLib::Builtin(lib_id.to_string()));
            }
            desc_to_lib_name.insert(desc.clone(), name.clone());
        } else if let Some(file_spec) = desc.strip_prefix("file#") {
            let norm = file_spec.replace('\\', "/");
            let candidate = if Path::new(&norm).is_absolute() {
                PathBuf::from(&norm)
            } else if let Some(dir) = base_dir {
                dir.join(&norm)
            } else {
                PathBuf::from(&norm)
            };
            if candidate.exists() {
                let canon = candidate.canonicalize().unwrap_or_else(|_| candidate.clone());
                if visited_files.contains(&canon) {
                    return Err(FileError::Format(format!(
                        "Circular external library reference: {}",
                        candidate.display()
                    )));
                }
                visited_files.insert(canon);
                let ext_xml = std::fs::read_to_string(&candidate)?;
                let ext_file = read_circ_internal(&ext_xml, candidate.parent(), registry, visited_files)?;
                for (cname, c) in &ext_file.circuits {
                    external_subcircuits.insert((name.clone(), cname.clone()), c.clone());
                }
                lib_map.insert(name.clone(), ResolvedLib::External(Box::new(ext_file)));
            } else {
                file.messages.push(format!(
                    "External library '{desc}' could not be found; keeping reference."
                ));
            }
        }

        file.libraries.push(LibraryEntry {
            name,
            desc,
            tool_overrides,
        });
    }

    if needs_legacy_41 {
        let has_arith = desc_to_lib_name.contains_key("#Arithmetic");
        let has_fp = desc_to_lib_name.contains_key("#FPArithmetic");
        if has_arith && !has_fp {
            file.libraries.push(LibraryEntry {
                name: "float".to_string(),
                desc: "#FPArithmetic".to_string(),
                tool_overrides: Vec::new(),
            });
            lib_map.insert("float".to_string(), ResolvedLib::Builtin("FPArithmetic".into()));
            desc_to_lib_name.insert("#FPArithmetic".into(), "float".into());
        }
    }

    if file.libraries.is_empty() {
        file.libraries = default_library_entries();
    }

    // 2. Parse <vhdl> units
    for vnode in child_elements(root, "vhdl") {
        let name = vnode.attribute("name").unwrap_or("vhdl").to_string();
        let appearance = vnode
            .attribute("appearance")
            .unwrap_or("logisim_evolution")
            .to_string();
        let content = vnode.text().unwrap_or("").to_string();
        file.vhdl_units.push(VhdlUnit {
            name,
            appearance,
            content,
        });
    }

    // 3. Pre-create empty <circuit> shells (so subcircuit references across circuits resolve even
    // when referenced before definition in XML).
    struct PendingCircuit<'a> {
        node: Node<'a, 'a>,
        name: String,
    }
    let mut pending_circuits = Vec::new();
    for cnode in child_elements(root, "circuit") {
        let name = cnode
            .attribute("name")
            .filter(|s| !s.is_empty())
            .ok_or_else(|| FileError::Format("<circuit> missing 'name' attribute".into()))?
            .to_string();
        let mut circ = Circuit::new(&name);

        // Static circuit attributes
        let raw_attrs = collect_raw_attrs(cnode);
        let mut has_named_box = false;
        let mut has_named_box_fixed = false;
        let mut has_appear = false;
        for (k, v) in &raw_attrs {
            let upgraded_key = if needs_legacy_26 && k.starts_with("label") {
                format!("c{k}")
            } else {
                k.clone()
            };
            match upgraded_key.as_str() {
                "circuitnamedbox" => has_named_box = true,
                "circuitnamedboxfixedsize" => has_named_box_fixed = true,
                "appearance" => has_appear = true,
                _ => {}
            }
            let _ = circ.static_attrs.set_by_str(&upgraded_key, v);
        }

        // Custom <appear>
        if let Some(appear_node) = child_elements(cnode, "appear").into_iter().next() {
            match parse_appear_node(appear_node) {
                Ok(app) => circ.appearance = app,
                Err(e) => file.messages.push(format!("{name}.appear: {e}")),
            }
        }
        if has_named_box && !has_appear {
            let app_opt = if circ.appearance.is_custom {
                "custom"
            } else {
                "logisim_evolution"
            };
            let _ = circ.static_attrs.set_by_str(StandardAttrs::APPEARANCE, app_opt);
        } else if !has_appear {
            let app_opt = if circ.appearance.is_custom {
                "custom"
            } else if is_holy_cross {
                "fpga"
            } else {
                "classic"
            };
            let _ = circ.static_attrs.set_by_str(StandardAttrs::APPEARANCE, app_opt);
        }
        if !has_named_box_fixed {
            circ.static_attrs
                .set("circuitnamedboxfixedsize", AttributeValue::Bool(false));
        }

        // <boardmap>
        if let Some(bnode) = child_elements(cnode, "boardmap").into_iter().next() {
            let board_name = bnode.attribute("boardname").unwrap_or("").to_string();
            if !board_name.is_empty() {
                let mut entries = Vec::new();
                for mc in child_elements(bnode, "mc") {
                    let key = mc.attribute("key").unwrap_or("").to_string();
                    if key.is_empty() {
                        continue;
                    }
                    let attrs = mc
                        .attributes()
                        .filter(|a| a.name() != "key")
                        .map(|a| (a.name().to_string(), a.value().to_string()))
                        .collect();
                    entries.push(BoardMappingEntry { key, attrs });
                }
                circ.board_map = Some(BoardMapData {
                    board_name,
                    mappings: entries,
                });
            }
        }

        file.add_circuit(circ);
        pending_circuits.push(PendingCircuit { node: cnode, name });
    }

    if file.circuits.is_empty() {
        file.add_circuit(Circuit::new("main"));
    }

    // 4. Parse <options>, <mappings>, <toolbar>, <main>, <message>
    for opt_node in child_elements(root, "options") {
        for (k, v) in collect_raw_attrs(opt_node) {
            match k.as_str() {
                "gateUndefined" => file.options.gate_undefined = UndefinedGateMode::parse(&v),
                "simlimit" => {
                    if let Ok(n) = v.parse::<u32>() {
                        file.options.sim_limit = n;
                    }
                }
                "simrand" => {
                    if let Ok(n) = v.parse::<u32>() {
                        file.options.sim_rand = n;
                    }
                }
                _ => {}
            }
        }
    }

    for map_node in child_elements(root, "mappings") {
        for tnode in child_elements(map_node, "tool") {
            let lib_id = tnode.attribute("lib").map(str::to_string);
            let tool_name = tnode.attribute("name").unwrap_or("").to_string();
            let modifiers = tnode.attribute("map").unwrap_or("").to_string();
            let mut attrs = collect_raw_attrs(tnode);
            if tool_name == "Pin" {
                attrs = upgrade_pin_attrs(attrs);
            }
            if !tool_name.is_empty() && !modifiers.is_empty() {
                file.mappings.push(ToolMapping {
                    lib_id,
                    tool_name,
                    modifiers,
                    attrs,
                });
            }
        }
    }

    for tb_node in child_elements(root, "toolbar") {
        let mut saw_select = false;
        let mut saw_edit = false;
        for ch in tb_node.children().filter(|n| n.is_element()) {
            match ch.tag_name().name() {
                "sep" => file.toolbar.push(ToolbarItem::Separator),
                "tool" => {
                    let lib_id = ch.attribute("lib").map(str::to_string);
                    let mut tool_name = ch.attribute("name").unwrap_or("").to_string();
                    if needs_legacy_23 && tool_name == "Select Tool" {
                        saw_select = true;
                        tool_name = "Edit Tool".to_string();
                    } else if needs_legacy_23 && tool_name == "Wiring Tool" && saw_select && !saw_edit
                    {
                        continue;
                    }
                    if tool_name == "Edit Tool" {
                        saw_edit = true;
                    }
                    let mut attrs = collect_raw_attrs(ch);
                    if tool_name == "Pin" {
                        attrs = upgrade_pin_attrs(attrs);
                    }
                    if !tool_name.is_empty() {
                        file.toolbar.push(ToolbarItem::Tool {
                            lib_id,
                            tool_name,
                            attrs,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    if let Some(mnode) = child_elements(root, "main").into_iter().next() {
        if let Some(mname) = mnode.attribute("name") {
            if file.circuits.contains_key(mname) {
                file.main_circuit = mname.to_string();
            }
        }
    }
    if file.main_circuit.is_empty() || !file.circuits.contains_key(&file.main_circuit) {
        file.main_circuit = file
            .circuit_order
            .first()
            .cloned()
            .unwrap_or_else(|| "main".to_string());
    }

    for msg_node in child_elements(root, "message") {
        if let Some(val) = msg_node.attribute("value") {
            file.messages.push(val.to_string());
        }
    }

    // 5. Merge external .circ library circuits BEFORE resolving local circuit components so external
    // subcircuits exist in `circuit_snapshots`, while keeping local circuits separate in `circuit_order`
    let mut external_snapshots = file.circuits.clone();
    for ((_lib_alias, cname), ext_c) in &external_subcircuits {
        external_snapshots.entry(cname.clone()).or_insert_with(|| ext_c.clone());
    }

    // 6. Populate components and wires in each circuit
    for pc in pending_circuits {
        let mut circ = file.circuits.remove(&pc.name).unwrap();
        let mut occupied_bounds: HashSet<Bounds> = HashSet::new();
        let mut overlap_comps: Vec<(Arc<dyn ComponentFactory>, Location, AttributeSet, Option<String>)> =
            Vec::new();

        for ch in pc.node.children().filter(|n| n.is_element()) {
            match ch.tag_name().name() {
                "wire" => {
                    let from_str = ch.attribute("from").unwrap_or("");
                    let to_str = ch.attribute("to").unwrap_or("");
                    if let (Ok(e0), Ok(e1)) = (Location::parse(from_str), Location::parse(to_str)) {
                        if e0 != e1 {
                            let mut w = Wire::new(e0, e1);
                            if let Some(pos) = ch.attribute("buswidthpos") {
                                w.bus_width_pos = logisim_core::wire::BusWidthPos::parse(pos);
                            }
                            circ.wires.push(w);
                        }
                    } else {
                        file.messages.push(format!(
                            "{}: invalid wire '{from_str}' -> '{to_str}'",
                            pc.name
                        ));
                    }
                }
                "comp" => {
                    let comp_name = ch.attribute("name").unwrap_or("");
                    let loc_str = ch.attribute("loc").unwrap_or("");
                    let raw_lib = ch.attribute("lib");
                    let loc = match Location::parse(loc_str) {
                        Ok(l) => l,
                        Err(e) => {
                            file.messages.push(format!(
                                "{}: invalid location '{loc_str}' on '{comp_name}': {e}",
                                pc.name
                            ));
                            continue;
                        }
                    };

                    // Resolve factory with legacy upgrades
                    let resolved = resolve_component_factory(
                        comp_name,
                        raw_lib,
                        &lib_map,
                        &external_snapshots,
                        &external_subcircuits,
                        registry,
                        needs_legacy_26,
                        needs_legacy_41,
                    );
                    let Some(factory) = resolved else {
                        file.messages.push(format!(
                            "{}: unknown component '{comp_name}' (lib={raw_lib:?})",
                            pc.name
                        ));
                        continue;
                    };

                    let mut raw_attrs = collect_raw_attrs(ch);
                    if factory.special_kind() == ComponentSpecialKind::Pin {
                        raw_attrs = upgrade_pin_attrs(raw_attrs);
                    } else if factory.special_kind() == ComponentSpecialKind::Splitter {
                        raw_attrs = raw_attrs
                            .into_iter()
                            .map(|(k, v)| {
                                if k.starts_with("bit") && v != "none" {
                                    if let Ok(idx0) = v.trim().parse::<u8>() {
                                        return (k, (idx0.saturating_add(1)).to_string());
                                    }
                                }
                                (k, v)
                            })
                            .collect();
                    }
                    // Empty Text filter
                    if comp_name == "Text" {
                        let txt = raw_attrs
                            .iter()
                            .find(|(k, _)| k == "text")
                            .map(|(_, v)| v.as_str())
                            .unwrap_or("");
                        if txt.is_empty() {
                            continue;
                        }
                    }

                    let mut attrs = factory.default_attributes();
                    if is_holy_cross && comp_name == "RAM" {
                        let _ = attrs.set_by_str("enables", "line");
                        factory.configure(&mut attrs, Some("enables"));
                    }
                    if is_holy_cross {
                        let _ = attrs.set_by_str(StandardAttrs::APPEARANCE, "classic");
                    } else if is_evolution && attrs.contains(StandardAttrs::APPEARANCE) {
                        // Keep factory default unless explicitly overridden in XML
                    }

                    apply_component_attrs(&factory, &mut attrs, &raw_attrs, &mut file.messages, &pc.name);

                    let temp_bounds = factory
                        .offset_bounds(&attrs)
                        .translate(loc.x, loc.y);
                    let lib_hint = raw_lib.map(str::to_string);
                    if temp_bounds.width > 0
                        && temp_bounds.height > 0
                        && occupied_bounds.contains(&temp_bounds)
                    {
                        file.messages.push(format!(
                            "{}: overlapping component '{}' at {loc}, shifting",
                            pc.name,
                            factory.name()
                        ));
                        overlap_comps.push((factory, loc, attrs, lib_hint));
                    } else {
                        if temp_bounds.width > 0 && temp_bounds.height > 0 {
                            occupied_bounds.insert(temp_bounds);
                        }
                        circ.add_component_with_hint(factory, loc, attrs, lib_hint);
                    }
                }
                _ => {}
            }
        }

        // Resolve overlapping components by shifting (+d, +d) in steps of 10
        for (factory, loc, attrs, lib_hint) in overlap_comps {
            let bds = factory.offset_bounds(&attrs).translate(loc.x, loc.y);
            let mut d = 10i32;
            while occupied_bounds.contains(&bds.translate(d, d)) && d < 100_000 {
                d += 10;
            }
            let shifted = loc.translate(d, d);
            occupied_bounds.insert(bds.translate(d, d));
            circ.add_component_with_hint(factory, shifted, attrs, lib_hint);
        }

        circ.repair_wires();
        file.circuits.insert(pc.name, circ);
    }

    // Also include external subcircuit definitions in `file.circuits` (without adding to main circuit list
    // unless referenced — wait: `refresh_subcircuit_factories` only needs snapshots; if external subcircuits
    // exist we keep them accessible in `file.circuits` so `CircuitState::new_root` finds nested subcircuits).
    for ((_alias, cname), ext_c) in external_subcircuits {
        file.circuits.entry(cname).or_insert(ext_c);
    }

    file.refresh_subcircuit_factories();
    Ok(file)
}

fn child_elements<'a, 'b>(node: Node<'a, 'b>, tag: &str) -> Vec<Node<'a, 'b>> {
    node.children()
        .filter(|n| n.is_element() && n.tag_name().name() == tag)
        .collect()
}

fn collect_raw_attrs(node: Node<'_, '_>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for a in child_elements(node, "a") {
        let Some(name) = a.attribute("name") else {
            continue;
        };
        let val = if let Some(v) = a.attribute("val") {
            v.to_string()
        } else {
            a.text().unwrap_or("").to_string()
        };
        out.push((name.to_string(), val));
    }
    out
}

fn name_matches_desc(desc: &str, expected: &str) -> bool {
    desc.trim() == expected
}

fn upgrade_pin_attrs(raw: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut output_legacy: Option<String> = None;
    let mut tristate_legacy: Option<String> = None;
    let mut pull_legacy: Option<String> = None;
    let mut has_type = false;
    let mut has_behavior = false;
    let mut kept = Vec::with_capacity(raw.len());

    for (k, v) in raw {
        if k.eq_ignore_ascii_case("output") {
            output_legacy = Some(v);
        } else if k.eq_ignore_ascii_case("tristate") {
            tristate_legacy = Some(v);
        } else if k.eq_ignore_ascii_case("pull") {
            pull_legacy = Some(v);
        } else {
            if k.eq_ignore_ascii_case("type") {
                has_type = true;
            } else if k.eq_ignore_ascii_case("behavior") {
                has_behavior = true;
            }
            kept.push((k, v));
        }
    }
    if !has_type {
        if let Some(out) = output_legacy {
            kept.push((
                "type".to_string(),
                if out.eq_ignore_ascii_case("true") {
                    "output".to_string()
                } else {
                    "input".to_string()
                },
            ));
        }
    }
    if !has_behavior {
        if let Some(p) = pull_legacy {
            if p.eq_ignore_ascii_case("up") {
                kept.push(("behavior".into(), "pullup".into()));
            } else if p.eq_ignore_ascii_case("down") {
                kept.push(("behavior".into(), "pulldown".into()));
            }
        } else if let Some(tri) = tristate_legacy {
            if tri.eq_ignore_ascii_case("true") {
                kept.push(("behavior".into(), "tristate".into()));
            }
        }
    }
    kept
}

#[allow(clippy::too_many_arguments)]
fn resolve_component_factory(
    comp_name: &str,
    raw_lib: Option<&str>,
    lib_map: &HashMap<String, ResolvedLib>,
    local_circuits: &HashMap<String, Circuit>,
    external_subcircuits: &HashMap<(String, String), Circuit>,
    registry: &FactoryRegistry,
    legacy_26: bool,
    legacy_41: bool,
) -> Option<Arc<dyn ComponentFactory>> {
    // Subcircuit within this project when `lib` omitted (Java XmlWriter omits `lib` for local circuits)
    if raw_lib.is_none() || raw_lib == Some("") {
        if let Some(sub) = local_circuits.get(comp_name) {
            return Some(Arc::new(SubcircuitFactory::from_circuit(
                sub,
                Direction::East,
            )));
        }
    }

    if let Some(lib_key) = raw_lib {
        if let Some(ext_circ) = external_subcircuits.get(&(lib_key.to_string(), comp_name.to_string())) {
            return Some(Arc::new(SubcircuitFactory::from_circuit(
                ext_circ,
                Direction::East,
            )));
        }

        if let Some(res) = lib_map.get(lib_key) {
            match res {
                ResolvedLib::External(ext_file) => {
                    if let Some(sub) = ext_file.circuits.get(comp_name) {
                        return Some(Arc::new(SubcircuitFactory::from_circuit(
                            sub,
                            Direction::East,
                        )));
                    }
                }
                ResolvedLib::Builtin(lib_id) => {
                    let mapped_lib = remap_legacy_lib(lib_id, comp_name, legacy_26, legacy_41);
                    if let Some(f) = registry.get(Some(mapped_lib), comp_name) {
                        return Some(f);
                    }
                    // Handle alternate upstream spelling variations cleanly
                    if let Some(f) = lookup_alias(registry, mapped_lib, comp_name) {
                        return Some(f);
                    }
                }
                ResolvedLib::Legacy => {
                    if let Some(f) = registry.get(Some("Memory"), comp_name) {
                        return Some(f);
                    }
                }
            }
        }
    }

    if let Some(f) = registry.get(None, comp_name) {
        return Some(f);
    }
    if let Some(sub) = local_circuits.get(comp_name) {
        return Some(Arc::new(SubcircuitFactory::from_circuit(
            sub,
            Direction::East,
        )));
    }
    None
}

fn remap_legacy_lib<'a>(lib_id: &'a str, name: &str, legacy_26: bool, legacy_41: bool) -> &'a str {
    if legacy_26 {
        if lib_id == "Base"
            && matches!(
                name,
                "Splitter" | "Pin" | "Probe" | "Tunnel" | "Clock" | "Pull Resistor" | "Bit Extender"
            )
        {
            return "Wiring";
        }
        if lib_id == "Gates" && name == "Constant" {
            return "Wiring";
        }
    }
    if legacy_41 && lib_id == "Arithmetic" && (name.starts_with("FP") || name == "IntToFP") {
        return "FPArithmetic";
    }
    lib_id
}

fn lookup_alias(
    registry: &FactoryRegistry,
    lib_id: &str,
    name: &str,
) -> Option<Arc<dyn ComponentFactory>> {
    match (lib_id, name) {
        ("Memory", "J-K Flip-Flop") => registry.get(Some("Memory"), "J-K Flip-Flop"),
        ("Memory", "D Flip-Flop") => registry.get(Some("Memory"), "D Flip-Flop"),
        ("Memory", "T Flip-Flop") => registry.get(Some("Memory"), "T Flip-Flop"),
        ("Memory", "S-R Flip-Flop") => registry.get(Some("Memory"), "S-R Flip-Flop"),
        ("I/O", "RGB Video") | ("I/O", "Video") => registry.get(Some("I/O"), "RGB Video"),
        ("I/O", "DotMatrix") => registry.get(Some("I/O"), "DotMatrix"),
        ("I/O", "7-Segment Display") => registry.get(Some("I/O"), "7-Segment Display"),
        ("I/O", "Hex Digit Display") => registry.get(Some("I/O"), "Hex Digit Display"),
        ("Wiring", "Power On Reset") | ("Wiring", "POR") => registry.get(Some("Wiring"), "POR"),
        _ => registry.get(None, name),
    }
}

fn apply_component_attrs(
    factory: &Arc<dyn ComponentFactory>,
    attrs: &mut AttributeSet,
    raw_attrs: &[(String, String)],
    messages: &mut Vec<String>,
    circ_name: &str,
) {
    // Structural / dimension attributes applied first so dynamic attribute lists (`fanout`,
    // `addrWidth`, `dataWidth`, `in_width`, `out_width`) resize before setting `contents` /
    // `table` / `bitK`.
    let priority = |k: &str| -> u8 {
        match k {
            "addrWidth" | "dataWidth" | "in_width" | "out_width" | "incoming" | "fanout"
            | "inputs" | "select" | "width" | "size" | "enable" | "enables" | "databus"
            | "type" | "appearance" => 0,
            _ => 1,
        }
    };
    let mut ordered = raw_attrs.to_vec();
    ordered.sort_by_key(|(k, _)| priority(k));

    let mut parsed_mem_dim = None;
    for (k, v) in ordered {
        match attrs.set_by_str(&k, &v) {
            Ok(()) => {
                if k == "addrWidth" || k == "dataWidth" {
                    let aw = attrs.get_width("addrWidth", BitWidth::create(8)).width();
                    let dw = attrs.get_width("dataWidth", BitWidth::create(8)).width();
                    parsed_mem_dim = Some((aw, dw));
                }
                factory.configure(attrs, Some(&k));
            }
            Err(e) => {
                messages.push(format!("{circ_name}.{}.{k}: {e}", factory.name()));
            }
        }
    }

    if let Some((aw, dw)) = parsed_mem_dim {
        if let Some(AttributeValue::MemContents(mc)) = attrs.get_mut("contents") {
            mc.set_dimensions(aw, dw);
        }
    }
}

fn is_valid_vhdl_label(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_') && !s.ends_with('_') && !s.contains("__")
}

fn sanitize_vhdl_label(raw: &str, suffix: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return format!("L_{suffix}");
    }
    let mut s = trimmed.replace('!', "NOT_").replace('~', "NOT_");
    if !s.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
        s = format!("L_{s}");
    }
    let mut cleaned = String::with_capacity(s.len());
    let mut prev_us = false;
    for ch in s.chars() {
        let mapped = if ch.is_ascii_alphanumeric() { ch } else { '_' };
        if mapped == '_' {
            if !prev_us {
                cleaned.push('_');
            }
            prev_us = true;
        } else {
            cleaned.push(mapped);
            prev_us = false;
        }
    }
    while cleaned.ends_with('_') {
        cleaned.pop();
    }
    if cleaned != trimmed {
        format!("{cleaned}_{suffix}")
    } else {
        cleaned
    }
}

/// Ensures every circuit name and component/circuit label is VHDL-compatible
/// (`[A-Za-z][A-Za-z0-9_]*`), mirroring `XmlReader.ensureLogisimCompatibility`.
pub fn ensure_vhdl_compatibility(file: &mut ProjectFile) {
    let mut circuit_renames = HashMap::new();
    for old_name in &file.circuit_order {
        if !is_valid_vhdl_label(old_name) {
            let new_name = sanitize_vhdl_label(old_name, "L");
            circuit_renames.insert(old_name.clone(), new_name);
        }
    }

    if !circuit_renames.is_empty() {
        for name in &mut file.circuit_order {
            if let Some(new_name) = circuit_renames.get(name) {
                *name = new_name.clone();
            }
        }
        if let Some(new_main) = circuit_renames.get(&file.main_circuit) {
            file.main_circuit = new_main.clone();
        }
        let old_circuits = std::mem::take(&mut file.circuits);
        for (k, mut c) in old_circuits {
            let nk = circuit_renames.get(&k).cloned().unwrap_or(k);
            c.name = nk.clone();
            c.static_attrs
                .set("circuit", AttributeValue::String(nk.clone()));
            file.circuits.insert(nk, c);
        }
    }

    for circ in file.circuits.values_mut() {
        let clabel = circ.static_attrs.get_str("clabel", "").to_string();
        if !clabel.is_empty() && !is_valid_vhdl_label(&clabel) {
            let fixed = sanitize_vhdl_label(&clabel, "C");
            circ.static_attrs
                .set("clabel", AttributeValue::String(fixed));
        }

        for comp in &mut circ.components {
            let lbl = comp.attrs.get_str(StandardAttrs::LABEL, "").to_string();
            if !lbl.is_empty() && !is_valid_vhdl_label(&lbl) {
                let fixed = sanitize_vhdl_label(&lbl, "X");
                comp.attrs
                    .set(StandardAttrs::LABEL, AttributeValue::String(fixed));
            }
        }
    }

    file.refresh_subcircuit_factories();
}
