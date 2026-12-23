use logisim_core::project::ProjectFile;
use logisim_core::FactoryRegistry;
use logisim_data::{HdlLanguage, Value};
use logisim_hdl::blif::DenseLogicCircuit;
use logisim_hdl::fpga::{generate_circuit_hdl, parse_board_xml, run_drc};
use logisim_hdl::vhdl::parse_vhdl_entity;

#[test]
fn parse_bundled_basys3_board_xml() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../logisim-evolution/src/main/resources/resources/logisim/boards/BASYS3.xml"
    );
    let xml = std::fs::read_to_string(path).unwrap();
    let board = parse_board_xml(&xml).unwrap();
    assert_eq!(board.name, "BASYS3");
    assert_eq!(board.chip.vendor, "VIVADO");
    assert_eq!(board.chip.family, "Artix-7");
    assert!(!board.io_components.is_empty());
}

#[test]
fn blif_parser_and_4value_simulation() {
    let blif = r#"
.model test_ff
.inputs clk d
.outputs q y
.gate AND A=d B=d Y=w
.gate DFF C=clk D=w Q=q
.gate NOT A=q Y=y
.end
"#;
    let mut circ = DenseLogicCircuit::parse(blif).unwrap();
    let o0 = circ.evaluate(&[Value::FALSE, Value::TRUE]);
    assert_eq!(o0, vec![Value::FALSE, Value::TRUE]);
    let o1 = circ.evaluate(&[Value::TRUE, Value::TRUE]);
    assert_eq!(o1, vec![Value::TRUE, Value::FALSE]);
}

#[test]
fn vhdl_parser_generics_and_ports() {
    let src = r#"
library ieee;
use ieee.std_logic_1164.all;
entity alu_unit is
  generic (WIDTH : integer := 8);
  port (
    clk : in std_logic;
    a, b : in std_logic_vector(7 downto 0);
    y : out std_logic_vector(7 downto 0)
  );
end entity alu_unit;
"#;
    let parsed = parse_vhdl_entity(src).unwrap();
    assert_eq!(parsed.entity_name, "alu_unit");
    assert_eq!(parsed.generics.len(), 1);
    assert_eq!(parsed.ports.len(), 4);
    assert_eq!(parsed.ports[1].width, 8);
    assert_eq!(parsed.ports[3].width, 8);
}

#[test]
fn fpga_drc_and_hdl_generation() {
    let pf = ProjectFile::new("top_design");
    let res = generate_circuit_hdl(&pf, "top_design", HdlLanguage::Vhdl, None, true);
    assert!(res.drc_issues.is_empty());
    assert!(res.files.contains_key("circuit/top_design.vhd"));
    assert!(res.files.contains_key("toplevel/logisimTopLevelShell.vhd"));

    let res_v = generate_circuit_hdl(&pf, "top_design", HdlLanguage::Verilog, None, false);
    assert!(res_v.files.contains_key("circuit/top_design.v"));
    let _ = (run_drc, FactoryRegistry::new);
}

#[test]
fn top_shell_connects_splitter_bits_and_rejects_invalid_sources() {
    use logisim_core::{
        ComponentFactory, ComponentSpecialKind, InstanceState, PaintContext, Port, ShapeCmd,
        SplitterFactory,
    };
    use logisim_data::{AttributeSet, AttributeValue, BitWidth, Bounds, Location};
    use std::sync::Arc;
    #[derive(Debug)]
    struct Pin;
    impl ComponentFactory for Pin {
        fn library_id(&self) -> &'static str {
            "Wiring"
        }
        fn name(&self) -> &'static str {
            "Pin"
        }
        fn special_kind(&self) -> ComponentSpecialKind {
            ComponentSpecialKind::Pin
        }
        fn default_attributes(&self) -> AttributeSet {
            AttributeSet::new(vec![])
        }
        fn offset_bounds(&self, _: &AttributeSet) -> Bounds {
            Bounds::new(0, 0, 1, 1)
        }
        fn ports(&self, a: &AttributeSet) -> Vec<Port> {
            if a.get_str("type", "input") == "input" {
                vec![Port::output(0, 0, BitWidth::create(2))]
            } else {
                vec![Port::input(0, 0, BitWidth::ONE)]
            }
        }
        fn propagate(&self, _: &mut InstanceState<'_>) {}
        fn paint(&self, _: &PaintContext<'_>, _: &mut Vec<ShapeCmd>) {}
    }
    let mut pf = ProjectFile::new("split");
    let c = pf.circuits.get_mut("split").unwrap();
    c.add_component(
        SplitterFactory::arc(),
        Location::new(0, 0),
        SplitterFactory.default_attributes(),
    );
    let ports = c.components[0].ports();
    for (label, kind, width, idx) in [("x", "input", 2, 0), ("y", "output", 1, 1)] {
        let mut a = Pin.default_attributes();
        a.set("label", AttributeValue::String(label.into()));
        a.set("type", AttributeValue::Option(kind.into()));
        a.set("width", AttributeValue::BitWidth(BitWidth::create(width)));
        c.add_component(Arc::new(Pin), ports[idx].location, a);
    }
    let export = |pf: &ProjectFile, lang| generate_circuit_hdl(pf, "split", lang, None, false);
    let v = export(&pf, HdlLanguage::Verilog);
    assert!(v.drc_issues.is_empty(), "{:?}", v.drc_issues);
    assert!(v.files["toplevel/logisimTopLevelShell.v"].contains("split dut(.y(y), .x(x))"));
    assert!(v.files["circuit/split.v"].contains("= s_logisimNet0[0]"));
    let h = export(&pf, HdlLanguage::Vhdl);
    assert!(h.files["toplevel/logisimTopLevelShell.vhd"]
        .contains("entity work.split port map (y => y, x => x)"));
    assert!(h.files["circuit/split.vhd"].contains("<= s_logisimNet0(0)"));
    pf.circuits.get_mut("split").unwrap().components.remove(1);
    let invalid = export(&pf, HdlLanguage::Verilog);
    assert!(invalid.files.is_empty());
    assert!(invalid
        .drc_issues
        .iter()
        .any(|i| i.message.contains("0 drivers")));
}

#[test]
fn unsupported_component_blocks_both_hdl_exports() {
    use logisim_core::ComponentFactory;
    use logisim_hdl::VhdlEntityComponentFactory;
    let mut pf = ProjectFile::new("design");
    let f = std::sync::Arc::new(VhdlEntityComponentFactory);
    pf.circuits.get_mut("design").unwrap().add_component(
        f.clone(),
        logisim_data::Location::new(0, 0),
        f.default_attributes(),
    );
    for lang in [HdlLanguage::Verilog, HdlLanguage::Vhdl] {
        let res = generate_circuit_hdl(&pf, "design", lang, None, false);
        assert!(res.files.is_empty());
        assert!(res
            .drc_issues
            .iter()
            .any(|i| i.message.contains("Unsupported HDL")));
    }
}
