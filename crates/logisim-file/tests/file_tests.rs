use logisim_core::project::Project;
use logisim_core::state::StateId;
use logisim_data::{Location, Value};
use logisim_file::{
    ensure_vhdl_compatibility, load_lsebdl, open_project, read_circ_file, read_circ_str,
    save_lsebdl, save_project, write_circ_str,
};
use logisim_hdl::verilog::{import_yosys_json, UndefinedPolicy};
use logisim_std::create_builtin_registry;
use std::io::Write;
use std::sync::Arc;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

#[test]
fn load_upstream_fpga_splitter_circ_fixtures() {
    let reg = Arc::new(create_builtin_registry());
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../logisim-evolution/src/test/resources/fpga");

    let pf1 = read_circ_file(format!("{dir}/splitter-same-source.circ"), &reg).unwrap();
    assert_eq!(pf1.main_circuit, "main");
    let c1 = &pf1.circuits["main"];
    assert_eq!(c1.components.len(), 4);
    let pin_x = c1.components.iter().find(|c| c.label() == "x").unwrap().id;
    let mut proj = Project::new(pf1, reg.clone());
    proj.propagate();
    for x in 0u64..4 {
        proj.root_state.set_pin_value(
            StateId(0),
            pin_x,
            Value::create_known_u8(2, x),
            Location::new(100, 80),
        );
        proj.propagate();
        let y_val = proj.root_state.value_at(StateId(0), Location::new(240, 120));
        let expected = if (x & 2) != 0 { Value::TRUE } else { Value::FALSE };
        assert_eq!(y_val, expected, "x={x}");
    }

    // splitter-unconnected-bits.circ uses 0-based bit0/bit1="none"/"0" and differing facings/spacings
    let pf2 = read_circ_file(format!("{dir}/splitter-unconnected-bits.circ"), &reg).unwrap();
    assert!(
        pf2.messages.is_empty(),
        "unexpected messages loading splitter-unconnected-bits.circ: {:?}",
        pf2.messages
    );
    let c2 = &pf2.circuits["main"];
    assert_eq!(
        c2.components.iter().filter(|c| c.factory.name() == "Splitter").count(),
        4
    );

    // Explicit identical-bounds overlap shift (+10, +10) matching XmlCircuitReader
    let overlap_xml = r##"<?xml version="1.0" encoding="UTF-8"?>
<project source="5.2.0-dev" version="1.0">
  <lib desc="#Wiring" name="0"/>
  <main name="m"/>
  <circuit name="m">
    <comp lib="0" loc="(100,100)" name="Pin"/>
    <comp lib="0" loc="(100,100)" name="Pin"/>
  </circuit>
</project>"##;
    let pf3 = read_circ_str(overlap_xml, None, &reg).unwrap();
    assert!(pf3.messages.iter().any(|m| m.contains("overlapping")));
    let pin_locs: Vec<Location> = pf3.circuits["m"].components.iter().map(|c| c.location).collect();
    assert_eq!(pin_locs, vec![Location::new(100, 100), Location::new(110, 110)]);
}

#[test]
fn legacy_format_migrations_work() {
    let reg = create_builtin_registry();
    let legacy_xml = r##"<?xml version="1.0" encoding="UTF-8"?>
<project source="2.5.1" version="1.0">
  <lib desc="#Base" name="0"/>
  <lib desc="#Gates" name="1"/>
  <lib desc="#Arithmetic" name="2"/>
  <main name="my circuit"/>
  <toolbar>
    <tool lib="0" name="Select Tool"/>
    <tool lib="0" name="Wiring Tool"/>
  </toolbar>
  <circuit name="my circuit">
    <a name="label" val="bad-label"/>
    <comp lib="0" loc="(100,100)" name="Pin">
      <a name="tristate" val="true"/>
      <a name="label" val="in-1"/>
    </comp>
    <comp lib="0" loc="(200,100)" name="Pin">
      <a name="output" val="true"/>
      <a name="facing" val="west"/>
      <a name="label" val="out 1"/>
    </comp>
    <comp lib="1" loc="(120,200)" name="Constant">
      <a name="value" val="0x1"/>
    </comp>
    <comp lib="2" loc="(300,200)" name="FPAdder"/>
  </circuit>
</project>"##;

    let mut pf = read_circ_str(legacy_xml, None, &reg).unwrap();
    let c = &pf.circuits["my circuit"];
    assert_eq!(c.components.len(), 4);
    let in_pin = c.components.iter().find(|c| c.label() == "in-1").unwrap();
    assert_eq!(in_pin.attrs.get_str("type", ""), "input");
    assert_eq!(in_pin.attrs.get_str("behavior", ""), "tristate");

    let out_pin = c.components.iter().find(|c| c.label() == "out 1").unwrap();
    assert_eq!(out_pin.attrs.get_str("type", ""), "output");

    // 2.x Constant relocated from #Gates -> #Wiring and pre-4.1 FPAdder -> #FPArithmetic
    assert!(c.components.iter().any(|x| x.factory.name() == "Constant" && x.factory.library_id() == "Wiring"));
    assert!(c.components.iter().any(|x| x.factory.name() == "FPAdder" && x.factory.library_id() == "FPArithmetic"));

    // VHDL label sanitizer fixes invalid names
    ensure_vhdl_compatibility(&mut pf);
    assert!(pf.circuits.keys().all(|k| !k.contains(' ')));
}

#[test]
fn lsebdl_bundle_round_trip_and_zip_slip_guard() {
    let reg = Arc::new(create_builtin_registry());
    let dir = std::env::temp_dir().join(format!("logisim_file_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // Create external library lib.circ
    let ext_xml = r##"<?xml version="1.0" encoding="UTF-8"?>
<project source="5.2.0-dev" version="1.0">
  <lib desc="#Wiring" name="0"/>
  <main name="Inv"/>
  <circuit name="Inv">
    <comp lib="0" loc="(100,100)" name="Pin"><a name="label" val="a"/></comp>
    <comp lib="0" loc="(140,100)" name="Pin"><a name="facing" val="west"/><a name="type" val="output"/><a name="label" val="y"/></comp>
    <wire from="(100,100)" to="(140,100)"/>
  </circuit>
</project>"##;
    let ext_path = dir.join("ext_lib.circ");
    std::fs::write(&ext_path, ext_xml).unwrap();

    let main_xml = r##"<?xml version="1.0" encoding="UTF-8"?>
<project source="5.2.0-dev" version="1.0">
  <lib desc="#Wiring" name="0"/>
  <lib desc="file#ext_lib.circ" name="1"/>
  <main name="top"/>
  <circuit name="top">
    <comp lib="0" loc="(100,100)" name="Pin"><a name="label" val="x"/><a name="initial" val="0x1"/></comp>
    <comp lib="1" loc="(140,100)" name="Inv"/>
    <comp lib="0" loc="(180,100)" name="Pin"><a name="facing" val="west"/><a name="type" val="output"/><a name="label" val="z"/></comp>
    <wire from="(100,100)" to="(110,100)"/>
    <wire from="(140,100)" to="(180,100)"/>
  </circuit>
</project>"##;
    let main_path = dir.join("top.circ");
    std::fs::write(&main_path, main_xml).unwrap();

    let pf = open_project(&main_path, &reg).unwrap();
    let bdl_path = dir.join("bundle.lsebdl");
    save_lsebdl(&pf, &bdl_path, "top.circ", Some("Project README")).unwrap();

    let loaded = load_lsebdl(&bdl_path, &reg).unwrap();
    assert_eq!(loaded.manifest.main_file, "top.circ");
    assert_eq!(loaded.readme.as_deref(), Some("Project README"));
    assert!(loaded.project.circuits.contains_key("top"));

    // Path traversal zip entry MUST be rejected
    let evil_bdl = dir.join("evil.lsebdl");
    {
        let f = std::fs::File::create(&evil_bdl).unwrap();
        let mut z = ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        z.start_file("../escape.circ", opts).unwrap();
        z.write_all(b"<project/>").unwrap();
        z.finish().unwrap();
    }
    assert!(load_lsebdl(&evil_bdl, &reg).is_err());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn verilog_circuit_save_and_reload_round_trip() {
    let reg = Arc::new(create_builtin_registry());
    let yosys_dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../logisim-evolution/src/test/resources/verilog");
    let json_str =
        std::fs::read_to_string(format!("{yosys_dir}/00_test_bus_hierarchy_and_independent_register_state.json"))
            .unwrap();
    let imp = import_yosys_json(&json_str, Some("top"), UndefinedPolicy::Error, &reg).unwrap();

    let tmp = std::env::temp_dir().join(format!("logisim_rt_{}.circ", std::process::id()));
    let mut pf = imp.project;
    save_project(&mut pf, &tmp).unwrap();
    let reloaded = open_project(&tmp, &reg).unwrap();
    assert_eq!(reloaded.circuits.len(), pf.circuits.len());

    let xml = write_circ_str(&reloaded, None);
    assert!(xml.contains("<project source=\"5.2.0-dev\" version=\"1.0\">"));
    let _ = std::fs::remove_file(&tmp);
}
