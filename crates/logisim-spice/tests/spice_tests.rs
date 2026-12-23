use logisim_core::{Circuit, FactoryRegistry, Wire};
use logisim_data::{AttributeSet, AttributeValue, Location, StandardAttrs};
use logisim_spice::{
    export_circuit_to_asc, extract_spice_netlist, import_asc_schematic, is_ngspice_available,
    parse_asc_str, parse_raw_bytes, register_analog_library, simulate_netlist, validate_analog_erc,
    write_csv_bytes, write_raw_ascii, write_raw_binary, ANALOG_LIBRARY_ID, SolverBackend,
    SpiceRunOptions,
};

fn analog_reg() -> FactoryRegistry {
    let mut reg = FactoryRegistry::new();
    register_analog_library(&mut reg);
    reg
}
use thevenin_types::VectorData;

fn get_scalar(res: &thevenin_types::SimResult, plot_prefix: &str, vec_name: &str) -> f64 {
    let plot = res
        .plots
        .iter()
        .find(|p| p.name.to_ascii_lowercase().starts_with(plot_prefix))
        .unwrap_or_else(|| panic!("plot '{plot_prefix}' not found in {:?}", res.plots.iter().map(|p| &p.name).collect::<Vec<_>>()));
    let vec = plot
        .vecs
        .iter()
        .find(|v| v.name.eq_ignore_ascii_case(vec_name))
        .unwrap_or_else(|| panic!("vector '{vec_name}' not found in '{}'", plot.name));
    match &vec.data {
        VectorData::Real(r) => *r.last().unwrap(),
        VectorData::Complex(c) => c.last().unwrap().magnitude(),
    }
}

#[test]
fn thevenin_and_ngspice_parity_op_and_ac_bode() {
    let divider_deck = "\
* Voltage Divider Parity Test
V1 in 0 10
R1 in out 1k
R2 out 0 2k
.op
.end
";
    let thev_rep = simulate_netlist(divider_deck, None, SolverBackend::Thevenin).unwrap();
    let v_thev = get_scalar(&thev_rep.result, "op", "v(out)");
    assert!((v_thev - 6.666667).abs() < 1e-4, "thevenin v(out)={v_thev}");

    if is_ngspice_available() {
        let ng_rep = simulate_netlist(divider_deck, None, SolverBackend::NgspiceShared).unwrap();
        let v_ng = get_scalar(&ng_rep.result, "op", "v(out)");
        assert!((v_ng - v_thev).abs() < 1e-5, "ng={v_ng} vs thev={v_thev}");
    }

    // RC low-pass filter: R=1k, C=159.1549nF => fc = 1kHz (-3.01 dB at 1kHz)
    let rc_ac_deck = "\
* RC Lowpass AC
Vin in 0 AC 1
R1 in out 1k
C1 out 0 159.1549n
.ac dec 20 100 10k
.end
";
    let ac_thev = simulate_netlist(rc_ac_deck, None, SolverBackend::Thevenin).unwrap();
    let ac_plot = &ac_thev.result.plots[0];
    let freqs = ac_plot.vecs[0].data.magnitude();
    let vout_vec = ac_plot.vector("v(out)").unwrap();
    let mags = vout_vec.data.magnitude();
    let idx_1k = freqs
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| ((*a - 1000.0).abs()).partial_cmp(&((*b - 1000.0).abs())).unwrap())
        .unwrap()
        .0;
    let db_1k = 20.0 * mags[idx_1k].log10();
    assert!((db_1k + 3.01).abs() < 0.35, "Expected ~-3 dB at 1kHz, got {db_1k:.2} dB");

    if is_ngspice_available() {
        let ac_ng = simulate_netlist(rc_ac_deck, None, SolverBackend::NgspiceShared).unwrap();
        let ng_mags = ac_ng.result.plots[0].vector("v(out)").unwrap().data.magnitude();
        assert!(
            (ng_mags[idx_1k] - mags[idx_1k]).abs() < 1e-3,
            "AC mismatch at 1kHz: ng={} vs thev={}",
            ng_mags[idx_1k],
            mags[idx_1k]
        );
    }
}

#[test]
fn ltspice_compat_step_parasitics_and_builtin_models() {
    let deck = "\
* LTspice Compat Test: micro prefix, Rser, built-in 1N4148 diode, .step, .meas
.param Rload=1k
V1 in 0 PULSE(0 5 0 1n 1n 5m 10m)
D1 in out 1N4148
R1 out 0 {Rload}
C1 out 0 1µ Rser=0.5 IC=0
.tran 20u 4m
.meas tran v_peak MAX v(out)
.step param Rload list 1k 2k 10k
.backanno
.end
";
    let report = simulate_netlist(deck, None, SolverBackend::Thevenin).unwrap();
    assert_eq!(report.step_labels.len(), 3, "Expected 3 .step runs");
    assert_eq!(report.measurements.len(), 3, "Expected 3 .meas values across steps");
    // Diode peak (~4.1-4.4V) should exist and rise slightly with higher Rload
    let v0 = report.measurements[0].value;
    let v2 = report.measurements[2].value;
    assert!(v0 > 3.5 && v0 < 4.9, "step 0 peak={v0}");
    assert!(v2 >= v0 - 0.05, "expected higher Rload peak ({v2}) >= low Rload ({v0})");
}

#[test]
fn rawfile_roundtrip_ascii_binary_and_ltspice_utf16le() {
    let deck = "\
* Rawfile Test
V1 in 0 5
R1 in out 1k
R2 out 0 1k
.op
.end
";
    let rep = simulate_netlist(deck, None, SolverBackend::Thevenin).unwrap();
    let ascii = write_raw_ascii(&rep.result, "Test").unwrap();
    let parsed_ascii = parse_raw_bytes(&ascii).unwrap();
    assert!((get_scalar(&parsed_ascii, "", "v(out)") - 2.5).abs() < 1e-6);

    let bin = write_raw_binary(&rep.result, "Test").unwrap();
    let parsed_bin = parse_raw_bytes(&bin).unwrap();
    assert!((get_scalar(&parsed_bin, "", "v(out)") - 2.5).abs() < 1e-6);

    let csv = String::from_utf8(write_csv_bytes(&rep.result).unwrap()).unwrap();
    assert!(csv.contains("v(out)"), "CSV missing v(out):\n{csv}");

    // Synthetic LTspice XVII UTF-16LE BOM-less binary `.raw` (f64 time + f32 signal values)
    let header_str = concat!(
        "Title: * ltspice_synthetic.asc\n",
        "Date: Thu Dec 03 12:00:00 2026\n",
        "Plotname: Transient Analysis\n",
        "Flags: real forward\n",
        "No. Variables: 2\n",
        "No. Points: 3\n",
        "Offset:   0.0000000000000000e+00\n",
        "Command: Linear Technology Corporation LTspice XVII\n",
        "Variables:\n",
        "\t0\ttime\ttime\n",
        "\t1\tV(out)\tvoltage\n",
        "Binary:\n"
    );
    let mut raw_lt = Vec::new();
    for u in header_str.encode_utf16() {
        raw_lt.extend_from_slice(&u.to_le_bytes());
    }
    for (t, v) in [(0.0_f64, 0.0_f32), (1e-3, 2.5), (2e-3, 5.0)] {
        raw_lt.extend_from_slice(&t.to_le_bytes());
        raw_lt.extend_from_slice(&v.to_le_bytes());
    }
    let lt_parsed = parse_raw_bytes(&raw_lt).unwrap();
    let v_out = lt_parsed.plots[0].vector("V(out)").unwrap().data.as_real();
    assert_eq!(v_out.len(), 3);
    assert!((v_out[1] - 2.5).abs() < 1e-5);
    assert!((v_out[2] - 5.0).abs() < 1e-5);
}

#[test]
fn ltspice_asc_import_simulate_and_export_roundtrip() {
    let reg = analog_reg();
    // Standard LTspice XVII RC divider `.asc`
    let asc_src = "\
Version 4
SHEET 1 880 680
WIRE 112 16 48 16
WIRE 240 16 192 16
WIRE 240 48 240 16
WIRE 48 64 48 16
WIRE 48 192 48 144
WIRE 240 192 240 128
WIRE 240 192 48 192
WIRE 48 224 48 192
FLAG 48 224 0
FLAG 240 16 vout
SYMBOL voltage 48 48 R0
SYMATTR InstName V1
SYMATTR Value 12
SYMBOL res 208 0 R90
SYMATTR InstName R1
SYMATTR Value 2k
SYMBOL res 224 32 R0
SYMATTR InstName R2
SYMATTR Value 4k
TEXT 48 248 Left 2 !.op
";
    let sch = parse_asc_str(asc_src).unwrap();
    let pf = import_asc_schematic(&sch, "rc_div", None, &reg).unwrap();
    let circ = &pf.circuits["rc_div"];

    let erc = validate_analog_erc(circ);
    assert!(erc.is_empty(), "Unexpected ERC issues after .asc import: {erc:?}");

    let extracted = extract_spice_netlist(circ, None, &SpiceRunOptions::default()).unwrap();
    let report = simulate_netlist(&extracted.deck, None, SolverBackend::Thevenin).unwrap();
    let op = report.operating_point_map();
    let v_out = op
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("v(vout)"))
        .map(|(_, &v)| v)
        .unwrap_or_else(|| panic!("v(vout) missing in {op:?}\nDeck:\n{}", extracted.deck));
    assert!((v_out - 8.0).abs() < 1e-3, "Expected 12 * 4k/(2k+4k) = 8V, got {v_out}V");

    // Roundtrip export back to LTspice .asc
    let exported_asc = export_circuit_to_asc(circ);
    assert!(exported_asc.contains("Version 4"));
    assert!(exported_asc.contains("SYMBOL res"));
    assert!(exported_asc.contains("FLAG"));
}

#[test]
fn analog_library_inverting_opamp_amplifier() {
    let reg = analog_reg();
    let tools = reg.tools_in_library(ANALOG_LIBRARY_ID);
    assert!(tools.len() >= 18, "Expected 18 Analog tools, got {}", tools.len());

    // Inverting Op-Amp amplifier: Vin=1.5V -> Rin=1k -> inv node (-30, 10) <- Rf=2k <- Vout (30, 0)
    // Expect Vout = -Vin * (Rf / Rin) = -3.0V
    let mut c = Circuit::new("inv_amp");
    let v_f = reg.get(Some(ANALOG_LIBRARY_ID), "Voltage Source").unwrap();
    let r_f = reg.get(Some(ANALOG_LIBRARY_ID), "Resistor").unwrap();
    let oa_f = reg.get(Some(ANALOG_LIBRARY_ID), "Op-Amp").unwrap();
    let g_f = reg.get(Some(ANALOG_LIBRARY_ID), "Analog Ground").unwrap();
    let p_f = reg.get(Some(ANALOG_LIBRARY_ID), "Voltage Probe").unwrap();

    // Op-Amp at (140, 100): in+=(110, 90), in-=(110, 110), out=(170, 100)
    c.add_component(oa_f, Location::new(140, 100), AttributeSet::default());
    // Ground non-inverting input at (110, 90)
    c.add_component(g_f.clone(), Location::new(110, 90), AttributeSet::default());

    // Vin source at (30, 130) North: + at (30, 110), - at (30, 150)
    let mut va = v_f.default_attributes();
    va.set("dc", AttributeValue::String("1.5".into()));
    c.add_component(v_f, Location::new(30, 130), va);
    c.add_component(g_f, Location::new(30, 150), AttributeSet::default());

    // Rin=1k from (30, 110) to (110, 110) centered at (70, 110): (-20..20 => 50..90) + wire
    let mut r1a = r_f.default_attributes();
    r1a.set("value", AttributeValue::String("1k".into()));
    c.add_component(r_f.clone(), Location::new(70, 110), r1a);
    c.add_wire(Wire::new(Location::new(30, 110), Location::new(50, 110)));
    c.add_wire(Wire::new(Location::new(90, 110), Location::new(110, 110)));

    // Feedback Rf=2k below opamp from (110, 150) to (170, 150) centered at (140, 150)
    // so it doesn't cross in+ Ground at (110, 90)!
    let mut r2a = r_f.default_attributes();
    r2a.set("value", AttributeValue::String("2k".into()));
    c.add_component(r_f, Location::new(140, 150), r2a);
    c.add_wire(Wire::new(Location::new(110, 110), Location::new(110, 150)));
    c.add_wire(Wire::new(Location::new(110, 150), Location::new(120, 150)));
    c.add_wire(Wire::new(Location::new(160, 150), Location::new(170, 150)));
    c.add_wire(Wire::new(Location::new(170, 150), Location::new(170, 100)));

    // Output probe "vout" at (170, 100)
    let mut pa = p_f.default_attributes();
    pa.set(StandardAttrs::LABEL, AttributeValue::String("vout".into()));
    c.add_component(p_f, Location::new(170, 100), pa);

    c.repair_wires();
    let erc = validate_analog_erc(&c);
    assert!(erc.is_empty(), "Unexpected ERC issues: {erc:?}");

    let ext = extract_spice_netlist(&c, None, &SpiceRunOptions::default()).unwrap();
    let rep = simulate_netlist(&ext.deck, None, SolverBackend::Thevenin).unwrap();
    let v_out = rep
        .operating_point_map()
        .get("v(vout)")
        .copied()
        .unwrap_or_else(|| panic!("v(vout) missing in deck:\n{}", ext.deck));
    assert!(
        (v_out + 3.0).abs() < 0.01,
        "Expected Vout = -3.0V, got {v_out}V\nDeck:\n{}\nOP: {:?}",
        ext.deck,
        rep.operating_point_map()
    );
}

#[test]
fn ltspice_vdmos_behavioral_if_and_nested_ac_step() {
    // 1. Behavioral `if(cond, a, b)` comparator + built-in LTspice VDMOS power MOSFET switch!
    let deck = "\
* VDMOS & Behavioral Source LTspice Test
Vdd vdd 0 12
Vin gate 0 5
Rload vdd drain 100
M1 drain gate 0 IRFZ44N
Bcmp cmp 0 V=if(V(drain)<1.0, 5, 0)
Rcmp cmp 0 1k
.op
.end
";
    let rep = simulate_netlist(deck, None, SolverBackend::Thevenin).unwrap();
    let op = rep.operating_point_map();
    let v_drain = *op.get("v(drain)").expect("v(drain)");
    let v_cmp = *op.get("v(cmp)").expect("v(cmp)");
    assert!(v_drain < 1.0, "Expected conducting IRFZ44N drain < 1V, got {v_drain}");
    assert!((v_cmp - 5.0).abs() < 1e-2, "Expected B-source cmp = 5.0V, got {v_cmp}");

    // 2. Real Draft2-style RLC multi-section AC + nested `.step oct` sweep!
    let nested_asc = "\
Version 4
SHEET 1 1000 680
WIRE 240 16 192 16
WIRE 48 64 48 16
WIRE 48 16 112 16
WIRE 240 32 240 16
WIRE 48 192 48 144
WIRE 240 192 240 96
WIRE 240 192 48 192
WIRE 48 224 48 192
FLAG 48 224 0
FLAG 240 16 vout
SYMBOL voltage 48 48 R0
SYMATTR Value2 AC 1
SYMATTR InstName V1
SYMATTR Value 0
SYMBOL res 208 0 R90
SYMATTR InstName R1
SYMATTR Value {Rval}
SYMBOL cap 224 32 R0
SYMATTR InstName C1
SYMATTR Value {Cval}
TEXT 48 248 Left 2 !.ac oct 4 10 10k
TEXT 48 280 Left 2 !.step param Rval list 1k 2k
TEXT 48 312 Left 2 !.step param Cval list 10n 100n
";
    let reg = analog_reg();
    let sch = parse_asc_str(nested_asc).unwrap();
    let pf = import_asc_schematic(&sch, "nested", None, &reg).unwrap();
    let ext = extract_spice_netlist(&pf.circuits["nested"], None, &SpiceRunOptions::default()).unwrap();
    let step_rep = simulate_netlist(&ext.deck, None, SolverBackend::Thevenin).unwrap();
    assert_eq!(step_rep.step_labels.len(), 4, "Expected 2x2=4 stepped AC sweeps");
    assert_eq!(step_rep.result.plots.len(), 4);
}
