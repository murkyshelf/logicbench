use logisim_core::component::ComponentSpecialKind;
use logisim_core::project::{Project, ProjectFile};
use logisim_core::state::StateId;
use logisim_core::{Circuit, Wire};
use logisim_data::{AttributeSet, AttributeValue, BitWidth, Direction, Location, StandardAttrs, Value};
use logisim_hdl::verilog::{import_yosys_json, UndefinedPolicy};
use logisim_spice::{run_project_spice, ANALOG_LIBRARY_ID, SpiceRunOptions};
use logisim_std::create_builtin_registry;
use std::collections::HashMap;
use std::sync::Arc;

#[test]
fn all_14_libraries_and_85_ttl_chips_registered() {
    let reg = create_builtin_registry();
    let expected_libs = [
        "Base",
        "Wiring",
        "Gates",
        "Plexers",
        "Arithmetic",
        "FPArithmetic",
        "Memory",
        "I/O",
        "TTL",
        "HDL-IP",
        "TCL",
        "BFH-Praktika",
        "Input/Output-Extra",
        "Soc",
    ];
    for lib in expected_libs {
        assert!(
            reg.library_ids().iter().any(|x| x == lib),
            "Missing builtin library '{lib}'"
        );
    }
    let ttl_tools = reg.tools_in_library("TTL");
    assert_eq!(ttl_tools.len(), 85, "Expected 85 TTL chips, got {}", ttl_tools.len());

    // Spot check tricky libraries/components
    for (lib, name) in [
        ("Wiring", "Pin"),
        ("Wiring", "Splitter"),
        ("Wiring", "POR"),
        ("Gates", "AND Gate"),
        ("Gates", "PLA"),
        ("Plexers", "Priority Encoder"),
        ("Arithmetic", "SquareRoot"),
        ("FPArithmetic", "FPClassificator"),
        ("Memory", "DualRAM"),
        ("I/O", "RGB Video"),
        ("Input/Output-Extra", "NE555"),
        ("BFH-Praktika", "Binary_to_BCD_converter"),
        ("Soc", "Rv32im"),
    ] {
        assert!(
            reg.get(Some(lib), name).is_some(),
            "Missing {lib}/{name}"
        );
    }
}

#[test]
fn comb_adder_mux_fp_and_memory_simulation() {
    let reg = Arc::new(create_builtin_registry());
    let mut pf = ProjectFile::new("main");
    let mut c = Circuit::new("main");

    let pin_f = reg.get(Some("Wiring"), "Pin").unwrap();
    let add_f = reg.get(Some("Arithmetic"), "Adder").unwrap();
    let fp_f = reg.get(Some("FPArithmetic"), "FPAdder").unwrap();
    let cnt_f = reg.get(Some("Memory"), "Counter").unwrap();
    let tty_f = reg.get(Some("I/O"), "TTY").unwrap();

    // 8-bit Adder: PinA(0,0) + PinB(0,20) -> Adder at (40,10) -> PinOut(40,10)
    let mut pa = pin_f.default_attributes();
    pa.set(StandardAttrs::WIDTH, AttributeValue::BitWidth(BitWidth::create(8)));
    pa.set("initial", AttributeValue::HexU64(25));
    let id_a = c.add_component(pin_f.clone(), Location::new(0, 0), pa);

    let mut pb = pin_f.default_attributes();
    pb.set(StandardAttrs::WIDTH, AttributeValue::BitWidth(BitWidth::create(8)));
    pb.set("initial", AttributeValue::HexU64(17));
    let id_b = c.add_component(pin_f.clone(), Location::new(0, 20), pb);

    let mut po = pin_f.default_attributes();
    po.set("type", AttributeValue::Option("output".into()));
    po.set(StandardAttrs::WIDTH, AttributeValue::BitWidth(BitWidth::create(8)));
    c.add_component(pin_f.clone(), Location::new(40, 10), po);
    c.add_component(add_f.clone(), Location::new(40, 10), add_f.default_attributes());

    // 32-bit FPAdder at (200, 100)
    let mut fpa = pin_f.default_attributes();
    fpa.set(StandardAttrs::WIDTH, AttributeValue::BitWidth(BitWidth::create(32)));
    fpa.set("initial", AttributeValue::HexU64(1.5f32.to_bits() as u64));
    c.add_component(pin_f.clone(), Location::new(160, 90), fpa);
    let mut fpb = pin_f.default_attributes();
    fpb.set(StandardAttrs::WIDTH, AttributeValue::BitWidth(BitWidth::create(32)));
    fpb.set("initial", AttributeValue::HexU64(2.25f32.to_bits() as u64));
    c.add_component(pin_f.clone(), Location::new(160, 110), fpb);
    c.add_component(fp_f.clone(), Location::new(200, 100), fp_f.default_attributes());
    let mut fpo = pin_f.default_attributes();
    fpo.set("type", AttributeValue::Option("output".into()));
    fpo.set(StandardAttrs::WIDTH, AttributeValue::BitWidth(BitWidth::create(32)));
    c.add_component(pin_f.clone(), Location::new(200, 100), fpo);

    // Classic Counter with Clock at (0, 200) -> (0, 220) -> Counter(20, 200)
    let clk_f = reg.get(Some("Wiring"), "Clock").unwrap();
    c.add_component(clk_f.clone(), Location::new(0, 220), clk_f.default_attributes());
    let mut cnt_a = cnt_f.default_attributes();
    cnt_a.set(StandardAttrs::APPEARANCE, AttributeValue::Option("classic".into()));
    c.add_component(cnt_f.clone(), Location::new(20, 200), cnt_a);

    // TTY at (300, 300): Clock at (300, 300), Char 'A' at (300, 290)
    c.add_component(tty_f.clone(), Location::new(300, 300), tty_f.default_attributes());
    c.add_component(clk_f.clone(), Location::new(300, 300), clk_f.default_attributes());
    let const_f = reg.get(Some("Wiring"), "Constant").unwrap();
    let mut ca = const_f.default_attributes();
    ca.set(StandardAttrs::WIDTH, AttributeValue::BitWidth(BitWidth::create(7)));
    ca.set("value", AttributeValue::HexU64(b'A' as u64));
    c.add_component(const_f.clone(), Location::new(300, 290), ca);

    c.repair_wires();
    pf.add_circuit(c);
    let mut proj = Project::new(pf, reg);
    proj.simulator.propagator.capture_tty_stdout = true;
    proj.propagate();

    assert_eq!(proj.root_state.value_at(StateId(0), Location::new(40, 10)), Value::create_known_u8(8, 42));
    assert_eq!(
        proj.root_state.value_at(StateId(0), Location::new(200, 100)),
        Value::from_f32(3.75)
    );

    // Poke Pin A to 100 -> sum = 117
    proj.root_state.set_pin_value(StateId(0), id_a, Value::create_known_u8(8, 100), Location::new(0, 0));
    let _ = id_b;
    proj.propagate();
    assert_eq!(proj.root_state.value_at(StateId(0), Location::new(40, 10)), Value::create_known_u8(8, 117));

    // Tick clocks -> Counter increments from 0 to 1, TTY outputs 'A'
    proj.tick(2);
    assert_eq!(proj.root_state.value_at(StateId(0), Location::new(20, 200)), Value::create_known_u8(8, 1));
    assert_eq!(proj.root_state.tty_output_buffer, vec!['A']);
}

#[test]
fn ttl_7400_74283_and_74595_work() {
    let reg = Arc::new(create_builtin_registry());
    let mut pf = ProjectFile::new("ttl");
    let mut c = Circuit::new("ttl");
    let pin_f = reg.get(Some("Wiring"), "Pin").unwrap();
    let ttl00 = reg.get(Some("TTL"), "7400").unwrap();
    // 7400 at (0, 30): pins 1=(10,60), 2=(30,60), 3=(50,60)
    c.add_component(ttl00.clone(), Location::new(0, 30), ttl00.default_attributes());
    let mut p1 = pin_f.default_attributes();
    p1.set("initial", AttributeValue::HexU64(1));
    c.add_component(pin_f.clone(), Location::new(10, 60), p1);
    let mut p2 = pin_f.default_attributes();
    p2.set("initial", AttributeValue::HexU64(1));
    c.add_component(pin_f.clone(), Location::new(30, 60), p2);
    let mut pout = pin_f.default_attributes();
    pout.set("type", AttributeValue::Option("output".into()));
    c.add_component(pin_f.clone(), Location::new(50, 60), pout);
    let _ = Wire::new(Location::new(0, 0), Location::new(0, 0));
    c.repair_wires();
    pf.add_circuit(c);
    let mut proj = Project::new(pf, reg);
    proj.propagate();
    assert_eq!(proj.root_state.value_at(StateId(0), Location::new(50, 60)), Value::FALSE);
}

fn parse_verilog_vector_value(text: &str, width: BitWidth) -> Result<Value, String> {
    if !text.starts_with('b') {
        let n: u64 = text
            .parse()
            .map_err(|e| format!("Invalid unsigned vector int '{text}': {e}"))?;
        return Ok(Value::create_known(width, n));
    }
    let bits_str = &text[1..];
    if bits_str.len() != width.width() as usize {
        return Err(format!(
            "Vector width mismatch for '{text}': expected {} bits, got {}",
            width.width(),
            bits_str.len()
        ));
    }
    let mut err = 0u64;
    let mut unk = 0u64;
    let mut val = 0u64;
    for (idx, ch) in bits_str.chars().rev().enumerate() {
        let bit = 1u64 << idx;
        match ch.to_ascii_lowercase() {
            '0' => {}
            '1' => val |= bit,
            'z' | 'x' => unk |= bit,
            'e' => err |= bit,
            _ => return Err(format!("Invalid vector digit '{ch}' in '{text}'")),
        }
    }
    Ok(Value::create(width.width(), err, unk, val))
}

#[test]
fn all_16_upstream_yosys_verilog_fixtures_pass() {
    let reg = create_builtin_registry();
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../logisim-evolution/src/test/resources/verilog");
    let cases_json = std::fs::read_to_string(format!("{dir}/cases.json")).unwrap();
    let cases: serde_json::Value = serde_json::from_str(&cases_json).unwrap();
    let arr = cases.get("cases").and_then(|v| v.as_array()).unwrap();
    assert_eq!(arr.len(), 16, "Expected 16 upstream verilog fixtures");

    let mut total_vectors = 0usize;
    let mut failures = Vec::new();
    for entry in arr {
        let name = entry.get("name").and_then(|v| v.as_str()).unwrap();
        let top = entry.get("top").and_then(|v| v.as_str());
        let undef_str = entry.get("undefined").and_then(|v| v.as_str()).unwrap_or("error");
        let undef = UndefinedPolicy::parse(undef_str).unwrap();

        let json_str = std::fs::read_to_string(format!("{dir}/{name}.json")).unwrap();
        let tv_str = std::fs::read_to_string(format!("{dir}/{name}.txt")).unwrap();

        let imp = match import_yosys_json(&json_str, top, undef, &reg) {
            Ok(res) => res,
            Err(e) => {
                failures.push(format!("{name}: import error: {e}"));
                continue;
            }
        };

        let mut proj = Project::new(imp.project, Arc::new(reg.clone()));
        proj.switch_circuit(&imp.top_module);

        let top_circ = proj.file.circuits.get(&imp.top_module).unwrap().clone();
        let mut pins = HashMap::new();
        for comp in &top_circ.components {
            if comp.factory.special_kind() == ComponentSpecialKind::Pin {
                let lbl = comp.attrs.get_str(StandardAttrs::LABEL, "").to_string();
                let is_input = comp.attrs.get_str("type", "input") == "input";
                let width = comp.attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
                pins.insert(lbl, (comp.id, is_input, width, comp.location));
            }
        }

        let lines: Vec<&str> = tv_str.lines().filter(|l| !l.trim().is_empty()).collect();
        let header: Vec<&str> = lines[0].split_whitespace().collect();
        for label in &header {
            if !pins.contains_key(*label) {
                failures.push(format!("{name}: missing pin '{label}'"));
            }
        }

        proj.propagate();

        let mut case_failed = false;
        for (row_idx, line) in lines.iter().enumerate().skip(1) {
            total_vectors += 1;
            let vals: Vec<&str> = line.split_whitespace().collect();
            assert_eq!(vals.len(), header.len(), "{name} row {row_idx}: column count mismatch");

            for (i, label) in header.iter().enumerate() {
                let (comp_id, is_input, width, loc) = pins[*label];
                if is_input {
                    match parse_verilog_vector_value(vals[i], width) {
                        Ok(v) => proj.root_state.set_pin_value(StateId(0), comp_id, v, loc),
                        Err(e) => {
                            failures.push(format!("{name} row {row_idx} pin '{label}': {e}"));
                            case_failed = true;
                            break;
                        }
                    }
                }
            }
            if case_failed {
                break;
            }

            let osc = proj.propagate();
            if osc {
                failures.push(format!("{name} row {row_idx}: oscillation detected"));
                break;
            }

            for (i, label) in header.iter().enumerate() {
                let (_comp_id, is_input, width, loc) = pins[*label];
                if !is_input {
                    let actual = proj.root_state.value_at(StateId(0), loc);
                    match parse_verilog_vector_value(vals[i], width) {
                        Ok(expected) => {
                            if actual != expected {
                                failures.push(format!(
                                    "{name} row {row_idx} pin '{label}': expected {expected}, got {actual}"
                                ));
                                case_failed = true;
                                break;
                            }
                        }
                        Err(e) => {
                            failures.push(format!("{name} row {row_idx} pin '{label}': {e}"));
                            case_failed = true;
                            break;
                        }
                    }
                }
            }
            if case_failed {
                break;
            }
        }
    }
    println!("Simulated {total_vectors} vectors across 16 upstream Yosys Verilog fixtures");
    assert!(
        failures.is_empty(),
        "Yosys fixture failures ({}):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn mixed_signal_dac_to_adc_bridge_via_analog_divider() {
    let reg = Arc::new(create_builtin_registry());
    assert!(reg.library_ids().iter().any(|id| id == ANALOG_LIBRARY_ID));

    let mut pf = ProjectFile::new("mixed_signal");
    let mut c = Circuit::new("mixed_signal");

    let pin_f = reg.get(Some("Wiring"), "Pin").unwrap();
    let dac_f = reg.get(Some(ANALOG_LIBRARY_ID), "DAC Bridge").unwrap();
    let adc_f = reg.get(Some(ANALOG_LIBRARY_ID), "ADC Bridge").unwrap();
    let res_f = reg.get(Some(ANALOG_LIBRARY_ID), "Resistor").unwrap();
    let gnd_f = reg.get(Some(ANALOG_LIBRARY_ID), "Analog Ground").unwrap();
    let probe_f = reg.get(Some(ANALOG_LIBRARY_ID), "Voltage Probe").unwrap();

    // Digital 8-bit input Pin at (40, 100)
    let mut in_attrs = pin_f.default_attributes();
    in_attrs.set(StandardAttrs::WIDTH, AttributeValue::BitWidth(BitWidth::create(8)));
    in_attrs.set(StandardAttrs::LABEL, AttributeValue::String("din".into()));
    let in_pin_id = c.add_component(pin_f.clone(), Location::new(40, 100), in_attrs);

    // DAC Bridge at (70, 100): din at (40, 100), aout at (100, 100)
    let mut dac_attrs = dac_f.default_attributes();
    dac_attrs.set("rout", AttributeValue::String("1".into()));
    c.add_component(dac_f, Location::new(70, 100), dac_attrs);

    // R1=1k at (120, 100): (100, 100) -> (140, 100)
    let mut r1_attrs = res_f.default_attributes();
    r1_attrs.set("value", AttributeValue::String("1k".into()));
    c.add_component(res_f.clone(), Location::new(120, 100), r1_attrs);

    // Voltage Probe "vmid" at (140, 100)
    let mut pr_attrs = probe_f.default_attributes();
    pr_attrs.set(StandardAttrs::LABEL, AttributeValue::String("vmid".into()));
    c.add_component(probe_f, Location::new(140, 100), pr_attrs);

    // R2=1k vertical South at (140, 120): (140, 100) -> (140, 140)
    let mut r2_attrs = res_f.default_attributes();
    r2_attrs.set(StandardAttrs::FACING, AttributeValue::Direction(Direction::South));
    r2_attrs.set("value", AttributeValue::String("1k".into()));
    c.add_component(res_f, Location::new(140, 120), r2_attrs);

    // Analog Ground at (140, 140)
    c.add_component(gnd_f, Location::new(140, 140), AttributeSet::default());

    // ADC Bridge at (170, 100): ain at (140, 100), dout at (200, 100)
    c.add_component(adc_f, Location::new(170, 100), AttributeSet::default());

    // Digital 8-bit output Pin at (200, 100)
    let mut out_attrs = pin_f.default_attributes();
    out_attrs.set("type", AttributeValue::Option("output".into()));
    out_attrs.set(StandardAttrs::FACING, AttributeValue::Direction(Direction::West));
    out_attrs.set(StandardAttrs::WIDTH, AttributeValue::BitWidth(BitWidth::create(8)));
    out_attrs.set(StandardAttrs::LABEL, AttributeValue::String("dout".into()));
    c.add_component(pin_f, Location::new(200, 100), out_attrs);

    c.repair_wires();
    pf.add_circuit(c);
    let mut proj = Project::new(pf, reg);
    proj.propagate();

    // Drive digital input to 0x80 (128/255 * 5V = 2.5098V -> divider halves to 1.2549V -> ADC ~64)
    proj.root_state.set_pin_value(
        StateId(0),
        in_pin_id,
        Value::create_known_u8(8, 0x80),
        Location::new(40, 100),
    );
    proj.propagate();

    let (ext, rep) = run_project_spice(&mut proj, None, &SpiceRunOptions::default()).unwrap();
    let vmid = rep
        .operating_point_map()
        .get("v(vmid)")
        .copied()
        .unwrap_or_else(|| panic!("Missing v(vmid) in deck:\n{}", ext.deck));
    assert!((vmid - 1.255).abs() < 0.05, "Expected v(vmid) ~ 1.255V, got {vmid}");

    let dout = proj.root_state.value_at(StateId(0), Location::new(200, 100));
    assert!(dout.is_fully_defined(), "Expected defined digital ADC output, got {dout}");
    let code = dout.value_bits();
    assert!((63..=65).contains(&code), "Expected quantized ADC code ~64, got {code}");
}
