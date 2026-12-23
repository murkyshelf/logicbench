use crate::version::LogisimVersion;
use crate::xml_reader::library_id_to_builtin_desc;
use crate::FileError;
use logisim_core::project::{ProjectFile, ToolbarItem};
use logisim_core::{Circuit, ComponentInstance, ComponentSpecialKind, Wire};
use logisim_data::{AttributeSet, AttributeValue, StandardAttrs};
use logisim_draw::svg::write_appear_element;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;
use xmlwriter::XmlWriter;

pub(crate) fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = crate::loader::parent_dir(path);
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    if let Ok(meta) = path.symlink_metadata() {
        if !meta.is_file() || meta.permissions().readonly() {
            return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied,
                "Choose a writable regular file"));
        }
        tmp.as_file().set_permissions(meta.permissions())?;
    }
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    #[cfg(unix)]
    std::fs::File::open(dir)?.sync_all()?;
    Ok(())
}

/// Writes a `ProjectFile` to `.circ` XML at `path` atomically.
pub fn write_circ_file(
    file: &ProjectFile,
    path: impl AsRef<Path>,
) -> Result<(), FileError> {
    let path = path.as_ref();
    let out_dir = path.parent();
    let xml = write_circ_str(file, out_dir);
    atomic_write_bytes(path, xml.as_bytes())?;
    Ok(())
}

/// Serializes a `ProjectFile` into canonical Logisim-evolution `.circ` XML.
pub fn write_circ_str(file: &ProjectFile, out_dir: Option<&Path>) -> String {
    write_circ_str_with_libs(file, out_dir, None)
}

/// Serializes a `ProjectFile` allowing rewritten `<lib desc="...">` overrides (used by `.lsebdl`).
pub(crate) fn write_circ_str_with_libs(
    file: &ProjectFile,
    out_dir: Option<&Path>,
    desc_overrides: Option<&HashMap<String, String>>,
) -> String {
    let mut w = XmlWriter::new(xmlwriter::Options::default());
    w.write_declaration();
    w.start_element("project");
    w.write_attribute("source", LogisimVersion::CURRENT_STR);
    w.write_attribute("version", "1.0");

    // Collect effective library entries (preserving loaded order, plus any builtin libraries
    // referenced by components in circuits).
    let mut libs = file.libraries.clone();
    let mut lib_id_to_xml_name: HashMap<String, String> = HashMap::new();
    let mut desc_to_xml_name: HashMap<String, String> = HashMap::new();
    for entry in &libs {
        desc_to_xml_name.insert(entry.desc.clone(), entry.name.clone());
        if let Some(raw) = entry.desc.strip_prefix('#') {
            lib_id_to_xml_name.insert(raw.to_string(), entry.name.clone());
        }
    }

    // Ensure every non-subcircuit component's library is represented in <lib>
    for cname in &file.circuit_order {
        if let Some(circ) = file.circuits.get(cname) {
            for comp in &circ.components {
                if comp.factory.special_kind() != ComponentSpecialKind::Subcircuit {
                    let lib_id = comp.factory.library_id();
                    if !lib_id_to_xml_name.contains_key(lib_id) {
                        let next_idx = libs.len().to_string();
                        let desc = library_id_to_builtin_desc(lib_id);
                        lib_id_to_xml_name.insert(lib_id.to_string(), next_idx.clone());
                        desc_to_xml_name.insert(desc.clone(), next_idx.clone());
                        libs.push(logisim_core::project::LibraryEntry {
                            name: next_idx,
                            desc,
                            tool_overrides: Vec::new(),
                        });
                    }
                }
            }
        }
    }

    // Determine used libraries cleanly (keep #Base + any library used in circuits/toolbar/mappings
    // + all file# external libraries)
    let mut used_lib_names: HashSet<String> = HashSet::new();
    for entry in &libs {
        if entry.desc == "#Base" || entry.desc.starts_with("file#") {
            used_lib_names.insert(entry.name.clone());
        }
    }
    for cname in &file.circuit_order {
        if let Some(circ) = file.circuits.get(cname) {
            for comp in &circ.components {
                if let Some(ln) = component_lib_xml_name(comp, &lib_id_to_xml_name) {
                    used_lib_names.insert(ln);
                }
            }
        }
    }
    for item in &file.toolbar {
        if let ToolbarItem::Tool { lib_id, .. } = item {
            if let Some(lid) = lib_id {
                if let Some(xml_n) = lib_id_to_xml_name.get(lid) {
                    used_lib_names.insert(xml_n.clone());
                } else {
                    used_lib_names.insert(lid.clone());
                }
            }
        }
    }
    for m in &file.mappings {
        if let Some(lid) = &m.lib_id {
            if let Some(xml_n) = lib_id_to_xml_name.get(lid) {
                used_lib_names.insert(xml_n.clone());
            } else {
                used_lib_names.insert(lid.clone());
            }
        }
    }

    for entry in &libs {
        if !used_lib_names.contains(&entry.name) {
            continue;
        }
        let desc = desc_overrides
            .and_then(|m| m.get(&entry.desc))
            .map(String::as_str)
            .unwrap_or(&entry.desc);
        w.start_element("lib");
        w.write_attribute("desc", desc);
        w.write_attribute("name", &entry.name);
        for (tname, pairs) in &entry.tool_overrides {
            if !pairs.is_empty() {
                w.start_element("tool");
                w.write_attribute("name", tname);
                for (k, v) in pairs {
                    write_attr_tag(&mut w, k, v);
                }
                w.end_element();
            }
        }
        w.end_element();
    }

    // <main>
    if !file.main_circuit.is_empty() {
        w.start_element("main");
        w.write_attribute("name", &file.main_circuit);
        w.end_element();
    }

    // <options>
    w.start_element("options");
    write_attr_tag(&mut w, "gateUndefined", file.options.gate_undefined.as_str());
    write_attr_tag(&mut w, "simlimit", &file.options.sim_limit.to_string());
    write_attr_tag(&mut w, "simrand", &file.options.sim_rand.to_string());
    w.end_element();

    // <mappings>
    w.start_element("mappings");
    for m in &file.mappings {
        w.start_element("tool");
        if let Some(lid) = &m.lib_id {
            let mapped = lib_id_to_xml_name.get(lid).unwrap_or(lid);
            w.write_attribute("lib", mapped);
        }
        w.write_attribute("map", &m.modifiers);
        w.write_attribute("name", &m.tool_name);
        for (k, v) in &m.attrs {
            write_attr_tag(&mut w, k, v);
        }
        w.end_element();
    }
    w.end_element();

    // <toolbar>
    w.start_element("toolbar");
    for item in &file.toolbar {
        match item {
            ToolbarItem::Separator => {
                w.start_element("sep");
                w.end_element();
            }
            ToolbarItem::Tool {
                lib_id,
                tool_name,
                attrs,
            } => {
                w.start_element("tool");
                if let Some(lid) = lib_id {
                    let mapped = lib_id_to_xml_name.get(lid).unwrap_or(lid);
                    w.write_attribute("lib", mapped);
                }
                w.write_attribute("name", tool_name);
                for (k, v) in attrs {
                    write_attr_tag(&mut w, k, v);
                }
                w.end_element();
            }
        }
    }
    w.end_element();

    // <circuit> elements in declared order
    for cname in &file.circuit_order {
        if let Some(circ) = file.circuits.get(cname) {
            write_circuit(&mut w, circ, &lib_id_to_xml_name, out_dir);
        }
    }

    // <vhdl> units
    for v in &file.vhdl_units {
        w.start_element("vhdl");
        w.write_attribute("appearance", &v.appearance);
        w.write_attribute("name", &v.name);
        w.write_text(&v.content);
        w.end_element();
    }

    w.end_element();
    w.end_document()
}

fn component_lib_xml_name(
    comp: &ComponentInstance,
    lib_id_to_xml_name: &HashMap<String, String>,
) -> Option<String> {
    if comp.factory.special_kind() == ComponentSpecialKind::Subcircuit {
        comp.library_hint.clone()
    } else {
        let lid = comp.factory.library_id();
        Some(
            lib_id_to_xml_name
                .get(lid)
                .cloned()
                .unwrap_or_else(|| lid.to_string()),
        )
    }
}

fn write_circuit(
    w: &mut XmlWriter,
    circ: &Circuit,
    lib_id_to_xml_name: &HashMap<String, String>,
    out_dir: Option<&Path>,
) {
    w.start_element("circuit");
    w.write_attribute("name", &circ.name);

    let default_static = Circuit::new(&circ.name).static_attrs;
    write_attr_set(w, &circ.static_attrs, Some(&default_static), out_dir, false);

    if circ.appearance.is_custom {
        write_appear_element(w, &circ.appearance);
    }

    // Canonical wire sorting matching XmlWriter.nodeComparator
    let mut wires: Vec<Wire> = circ.wires.clone();
    wires.sort_by_key(|wire| (wire.e0.x, wire.e0.y, wire.e1.x, wire.e1.y));
    for wire in wires {
        w.start_element("wire");
        w.write_attribute("from", &wire.e0.to_string());
        w.write_attribute("to", &wire.e1.to_string());
        if wire.bus_width_pos != logisim_core::wire::BusWidthPos::None {
            w.write_attribute("buswidthpos", wire.bus_width_pos.as_str());
        }
        w.end_element();
    }

    // Canonical component sorting
    let mut comps: Vec<&ComponentInstance> = circ.components.iter().collect();
    comps.sort_by(|a, b| {
        a.factory
            .name()
            .cmp(b.factory.name())
            .then_with(|| a.location.to_string().cmp(&b.location.to_string()))
    });

    for comp in comps {
        if comp.factory.name() == "Text" && comp.attrs.get_str("text", "").is_empty() {
            continue;
        }
        w.start_element("comp");
        if let Some(lib_attr) = component_lib_xml_name(comp, lib_id_to_xml_name) {
            w.write_attribute("lib", &lib_attr);
        }
        w.write_attribute("loc", &comp.location.to_string());
        let target = comp.factory.subcircuit_name(&comp.attrs);
        w.write_attribute("name", target.as_deref().unwrap_or_else(|| comp.factory.name()));

        let defaults = comp.factory.default_attributes();
        write_attr_set(
            w,
            &comp.attrs,
            Some(&defaults),
            out_dir,
            comp.factory.special_kind() == ComponentSpecialKind::Splitter,
        );
        w.end_element();
    }

    if let Some(bmap) = &circ.board_map {
        w.start_element("boardmap");
        w.write_attribute("boardname", &bmap.board_name);
        for entry in &bmap.mappings {
            w.start_element("mc");
            w.write_attribute("key", &entry.key);
            for (k, v) in &entry.attrs {
                w.write_attribute(k, v);
            }
            w.end_element();
        }
        w.end_element();
    }

    w.end_element();
}

fn write_attr_set(
    w: &mut XmlWriter,
    attrs: &AttributeSet,
    defaults: Option<&AttributeSet>,
    out_dir: Option<&Path>,
    is_splitter: bool,
) {
    let mut entries: Vec<(&String, &AttributeValue)> = attrs.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));

    for (name, val) in entries {
        if !attrs.is_to_save(name) {
            continue;
        }
        let dflt_val = defaults.and_then(|d| d.get(name));
        // The reader uses legacy defaults when these geometry fields are absent.
        let force_save = name == StandardAttrs::APPEARANCE || name == "circuitnamedboxfixedsize"
            || (name == "probeappearance" && matches!(val, AttributeValue::Option(s) if s == "NewPins"));

        if !force_save {
            if let Some(dv) = dflt_val {
                if dv == val || dv.to_standard_string() == val.to_standard_string() {
                    continue;
                }
            }
        }

        let mut text_val = val.to_standard_string();
        if is_splitter && name.starts_with("bit") && text_val != "none" {
            if let Ok(idx1) = text_val.trim().parse::<u8>() {
                if idx1 >= 1 {
                    text_val = (idx1 - 1).to_string();
                }
            }
        }
        if name == "filePath" {
            if let Some(dir) = out_dir {
                let p = Path::new(&text_val);
                if p.is_absolute() {
                    if let Ok(rel) = p.strip_prefix(dir) {
                        text_val = rel.to_string_lossy().to_string();
                    }
                }
            }
        }
        write_attr_tag(w, name, &text_val);
    }
}

fn write_attr_tag(w: &mut XmlWriter, name: &str, val: &str) {
    w.start_element("a");
    w.write_attribute("name", name);
    if val.contains('\n') {
        w.write_text(val);
    } else {
        w.write_attribute("val", val);
    }
    w.end_element();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xml_reader::read_circ_file;
    use logisim_core::FactoryRegistry;

    #[test]
    fn write_circ_file_is_atomic_and_leaves_no_temp_files() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let dest = dir.join("project.circ");
        std::fs::write(&dest, "corrupt-or-old-content").expect("seed existing file");

        let mut pf = ProjectFile::new("main_circ");
        pf.options.sim_limit = 2048;
        write_circ_file(&pf, &dest).expect("atomic write_circ_file should succeed");

        let registry = FactoryRegistry::new();
        let loaded = read_circ_file(&dest, &registry).expect("read back written .circ");
        assert_eq!(loaded.main_circuit, "main_circ");
        assert_eq!(loaded.options.sim_limit, 2048);

        let entries: Vec<String> = std::fs::read_dir(&dir)
            .expect("read temp dir")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["project.circ".to_string()]);

    }

    #[test]
    fn write_circ_file_error_cleans_up_temp_file() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let dest_as_dir = dir.join("not_a_file.circ");
        std::fs::create_dir_all(&dest_as_dir).expect("create directory at dest");

        let pf = ProjectFile::new("main");
        let res = write_circ_file(&pf, &dest_as_dir);
        assert!(res.is_err(), "writing over a directory must fail");

        let entries: Vec<String> = std::fs::read_dir(&dir)
            .expect("read temp dir")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["not_a_file.circ".to_string()]);

    }
}
