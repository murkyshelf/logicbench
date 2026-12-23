//! Exported flip-flops and registers must match the simulator cycle for cycle.
//! Needs Icarus Verilog and GHDL: `cargo test -p logisim-cli --test sequential_export -- --ignored`

use std::{fs, process::Command, sync::Arc};

use logisim_core::{project::ProjectFile, state::StateId, Project};
use logisim_data::{prefs::HdlLanguage, AttributeValue, BitWidth, Location, StandardAttrs, Value};
use logisim_hdl::generate_circuit_hdl;
use logisim_std::create_builtin_registry;

const TRIGGERS: [&str; 4] = ["rising", "falling", "high", "low"];
const STEPS: usize = 600;

/// (label, port index, width)
type Pins = &'static [(&'static str, usize, u8)];
const DFF_IN: Pins = &[("d", 0, 1), ("clk", 1, 1), ("clr", 4, 1), ("pre", 5, 1)];
const DFF_OUT: Pins = &[("q", 2, 1), ("nq", 3, 1)];
const REG_IN: Pins = &[("d", 1, 4), ("clk", 2, 1), ("clr", 3, 1), ("en", 4, 1)];
const REG_OUT: Pins = &[("q", 0, 4)];

fn check(lang: HdlLanguage, factory: &str, trigger: &str, inputs: Pins, outputs: Pins) {
    let vhdl = lang == HdlLanguage::Vhdl;
    let ext = if vhdl { "vhd" } else { "v" };
    let registry = Arc::new(create_builtin_registry());
    let mut file = ProjectFile::new("seq");
    let circuit = file.circuits.get_mut("seq").unwrap();
    let cell = registry.get(None, factory).unwrap();
    let mut attrs = cell.default_attributes();
    attrs.set(
        StandardAttrs::TRIGGER,
        AttributeValue::Option(trigger.into()),
    );
    if factory == "Register" {
        attrs.set(
            StandardAttrs::WIDTH,
            AttributeValue::BitWidth(BitWidth::create(4)),
        );
    }
    circuit.add_component(cell, Location::new(200, 200), attrs);
    let ports = circuit.components[0].ports();

    let pin = registry.get(None, "Pin").unwrap();
    let mut add = |label: &str, port: usize, width: u8, kind: &str| {
        let mut attrs = pin.default_attributes();
        attrs.set(StandardAttrs::LABEL, AttributeValue::String(label.into()));
        attrs.set("type", AttributeValue::Option(kind.into()));
        attrs.set(
            StandardAttrs::WIDTH,
            AttributeValue::BitWidth(BitWidth::create(width)),
        );
        circuit.add_component(pin.clone(), ports[port].location, attrs);
    };
    for &(label, port, width) in inputs {
        add(label, port, width, "input");
    }
    for &(label, port, width) in outputs {
        add(label, port, width, "output");
    }
    let ids: Vec<_> = circuit.components.iter().skip(1).map(|c| c.id).collect();

    let hdl = generate_circuit_hdl(&file, "seq", lang, None, false);
    assert!(!hdl.files.is_empty(), "{:?}", hdl.drc_issues);
    let dut = hdl.files[&format!("circuit/seq.{ext}")].clone();

    // Toggle one input per step so that there are no races to disagree about.
    let mut project = Project::new(file, registry.clone());
    let mut state = vec![0u64; inputs.len()];
    for (i, &(_, port, width)) in inputs.iter().enumerate() {
        let zero = Value::create_known(BitWidth::create(width), 0);
        project
            .root_state
            .set_pin_value(StateId(0), ids[i], zero, ports[port].location);
    }
    project.propagate();

    let mut body = String::new();
    let mut expected = Vec::new();
    let mut seed = 0x2545_f491u32;
    for _ in 0..STEPS {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let i = (seed >> 8) as usize % inputs.len();
        let (label, port, width) = inputs[i];
        state[i] = match label {
            "d" => u64::from(seed >> 16) & ((1 << width) - 1),
            // Keep the asynchronous controls mostly released.
            "clr" | "pre" => u64::from(state[i] == 0 && (seed >> 20).is_multiple_of(3)),
            _ => state[i] ^ 1,
        };
        let value = Value::create_known(BitWidth::create(width), state[i]);
        project
            .root_state
            .set_pin_value(StateId(0), ids[i], value, ports[port].location);
        project.propagate();
        if vhdl {
            let value = match width {
                1 => format!("'{}'", state[i]),
                _ => format!("\"{:0w$b}\"", state[i], w = usize::from(width)),
            };
            let shown: Vec<String> = outputs
                .iter()
                .map(|(label, _, _)| format!("to_string({label})"))
                .collect();
            body += &format!("    {label} <= {value}; wait for 1 ns;\n");
            body += &format!("    write(output, {} & LF);\n", shown.join(" & \" \" & "));
        } else {
            let shown: Vec<&str> = outputs.iter().map(|o| o.0).collect();
            let format = vec!["%b"; shown.len()].join(" ");
            body += &format!("    {label} = {}; #1; ", state[i]);
            body += &format!("$display(\"{format}\", {});\n", shown.join(", "));
        }
        let row: Vec<String> = outputs
            .iter()
            .map(|&(_, port, width)| {
                let value = project
                    .root_state
                    .value_at(StateId(0), ports[port].location);
                format!("{:0w$b}", value.to_u64().unwrap(), w = usize::from(width))
            })
            .collect();
        expected.push(row.join(" "));
    }

    let connections: Vec<&str> = inputs.iter().chain(outputs).map(|p| p.0).collect();
    let tb = if vhdl {
        let mut tb = String::from(
            "library ieee;\nuse ieee.std_logic_1164.all;\nuse std.textio.all;\n\
             entity tb is end;\narchitecture sim of tb is\n",
        );
        for &(label, _, width) in inputs.iter().chain(outputs) {
            let (ty, zero) = match width {
                1 => ("std_logic".to_string(), "'0'"),
                _ => (
                    format!("std_logic_vector({} downto 0)", width - 1),
                    "(others => '0')",
                ),
            };
            tb += &format!("  signal {label} : {ty} := {zero};\n");
        }
        let map: Vec<String> = connections.iter().map(|l| format!("{l} => {l}")).collect();
        tb += &format!(
            "begin\n  dut : entity work.seq port map ({});\n",
            map.join(", ")
        );
        tb + "  process begin\n    wait for 1 ns;\n" + &body + "    wait;\n  end process;\nend;\n"
    } else {
        let mut tb = String::from("module tb;\n");
        for (label, _, width) in inputs {
            tb += &format!("  reg [{}:0] {label} = 0;\n", width - 1);
        }
        for (label, _, width) in outputs {
            tb += &format!("  wire [{}:0] {label};\n", width - 1);
        }
        let map: Vec<String> = connections.iter().map(|l| format!(".{l}({l})")).collect();
        tb += &format!("  seq dut({});\n  initial begin\n    #1;\n", map.join(", "));
        tb + &body + "  end\nendmodule\n"
    };

    let dir = std::env::temp_dir().join(format!(
        "seq-{ext}-{}-{}-{trigger}-{}",
        std::process::id(),
        factory.replace(' ', "_"),
        inputs.iter().map(|p| p.0).collect::<Vec<_>>().join("_")
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(format!("dut.{ext}")), &dut).unwrap();
    fs::write(dir.join(format!("tb.{ext}")), tb).unwrap();
    let tool = |program: &str, args: &[&str]| {
        let out = Command::new(program)
            .current_dir(&dir)
            .args(args)
            .output()
            .unwrap_or_else(|e| panic!("cannot run {program}: {e}"));
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{program}: {stderr}\n{dut}");
        String::from_utf8(out.stdout).unwrap()
    };
    let output = if vhdl {
        tool("ghdl", &["-a", "--std=08", "dut.vhd", "tb.vhd"]);
        tool("ghdl", &["--elab-run", "--std=08", "tb"])
    } else {
        tool("iverilog", &["-o", "sim", "dut.v", "tb.v"]);
        tool("vvp", &["sim"])
    };
    let actual: Vec<_> = output.lines().map(str::to_owned).collect();
    assert_eq!(actual.len(), expected.len(), "{factory} {trigger}");
    for (step, (a, e)) in actual.iter().zip(&expected).enumerate() {
        assert_eq!(a, e, "{factory} {trigger} differs at step {step}\n{dut}");
    }
    let _ = fs::remove_dir_all(dir);
}

fn check_dff(lang: HdlLanguage) {
    for trigger in TRIGGERS {
        // Both controls, preset alone, clear alone, neither.
        for unused in [&[][..], &["clr"], &["pre"], &["clr", "pre"]] {
            let inputs: Vec<_> = DFF_IN
                .iter()
                .copied()
                .filter(|p| !unused.contains(&p.0))
                .collect();
            check(lang, "D Flip-Flop", trigger, inputs.leak(), DFF_OUT);
        }
    }
}

fn check_register(lang: HdlLanguage) {
    for trigger in TRIGGERS {
        check(lang, "Register", trigger, REG_IN, REG_OUT);
    }
}

#[test]
#[ignore = "requires Icarus Verilog"]
fn verilog_matches_simulator() {
    check_dff(HdlLanguage::Verilog);
    check_register(HdlLanguage::Verilog);
}

#[test]
#[ignore = "requires GHDL"]
fn vhdl_matches_simulator() {
    check_dff(HdlLanguage::Vhdl);
    check_register(HdlLanguage::Vhdl);
}
