use logisim_core::project::ProjectFile;
use logisim_data::{prefs::HdlLanguage, AttributeValue, StandardAttrs};
use logisim_file::read_circ_str;
use logisim_hdl::{generate_circuit_hdl, DrcSeverity};
use logisim_std::create_builtin_registry;

const TOP: &str = "elastic_fifo_1entry";

fn fifo() -> ProjectFile {
    read_circ_str(
        include_str!("../../../examples/fifo/elastic_fifo.circ"),
        None,
        &create_builtin_registry(),
    )
    .unwrap()
}

#[test]
fn fifo_generates_clocked_controller_and_datapath() {
    let file = fifo();
    for (lang, ext, edge) in [
        (HdlLanguage::Vhdl, "vhd", "rising_edge"),
        (HdlLanguage::Verilog, "v", "posedge"),
    ] {
        let result = generate_circuit_hdl(&file, TOP, lang, None, false);
        assert!(!result.files.is_empty(), "{:?}", result.drc_issues);
        for circuit in ["fifo_ctrl", TOP] {
            let code = &result.files[&format!("circuit/{circuit}.{ext}")];
            assert!(code.to_ascii_lowercase().contains(edge), "{code}");
        }
        let datapath = &result.files[&format!("circuit/{TOP}.{ext}")];
        assert!(datapath.contains("fifo_ctrl") && datapath.contains("out_data"));
        assert!(result.files[&format!("toplevel/logisimTopLevelShell.{ext}")].contains(TOP));
    }
}

fn assert_rejected(file: &ProjectFile, reason: &str) {
    for lang in [HdlLanguage::Vhdl, HdlLanguage::Verilog] {
        let result = generate_circuit_hdl(file, TOP, lang, None, false);
        assert!(result.files.is_empty());
        assert!(
            result.drc_issues.iter().any(|issue| {
                issue.severity != DrcSeverity::Warning
                    && issue.message.to_ascii_lowercase().contains(reason)
            }),
            "{:?}",
            result.drc_issues
        );
    }
}

#[test]
fn fifo_rejects_unsupported_register_trigger() {
    let mut file = fifo();
    let reg = file
        .circuits
        .get_mut(TOP)
        .unwrap()
        .components
        .iter_mut()
        .find(|c| c.factory.name() == "Register")
        .unwrap();
    reg.attrs.set(
        StandardAttrs::TRIGGER,
        AttributeValue::Option("invalid".into()),
    );
    assert_rejected(&file, "register");
}

#[test]
fn fifo_rejects_recursive_instantiation() {
    let mut file = fifo();
    let instance = file.circuits["main"]
        .components
        .iter()
        .find(|c| c.factory.subcircuit_name(&c.attrs).as_deref() == Some(TOP))
        .unwrap()
        .clone();
    file.circuits.get_mut(TOP).unwrap().add_component(
        instance.factory,
        logisim_data::Location::new(900, 100),
        instance.attrs,
    );
    assert_rejected(&file, "recurs");
}

#[test]
fn fifo_rejects_all_negated_input_encodings() {
    for value in [
        AttributeValue::String("TRUE".into()),
        AttributeValue::Option("true".into()),
        AttributeValue::Bool(true),
    ] {
        let mut file = fifo();
        let gate = file
            .circuits
            .get_mut("fifo_ctrl")
            .unwrap()
            .components
            .iter_mut()
            .find(|c| c.factory.name() == "AND Gate")
            .unwrap();
        gate.attrs.set("negate0", value);
        assert_rejected(&file, "and gate");
    }
}

#[test]
fn verilog_names_are_checked_and_wrapper_instance_avoids_port_collision() {
    let mut file = fifo();
    for label in ["wire", "logic", "dut", "_valid__"] {
        let pin = file
            .circuits
            .get_mut(TOP)
            .unwrap()
            .components
            .iter_mut()
            .find(|c| c.factory.name() == "Pin")
            .unwrap();
        pin.attrs
            .set(StandardAttrs::LABEL, AttributeValue::String(label.into()));
        let res = generate_circuit_hdl(&file, TOP, HdlLanguage::Verilog, None, false);
        if matches!(label, "wire" | "logic") {
            assert!(res.files.is_empty());
            assert!(res
                .drc_issues
                .iter()
                .any(|i| i.message.contains("identifier")));
        } else {
            let shell = &res.files["toplevel/logisimTopLevelShell.v"];
            assert!(shell.contains(&format!(".{label}({label})")));
            if label == "dut" {
                assert!(shell.contains("elastic_fifo_1entry s_logisimNetDut("));
            }
        }
    }
}
