use clap::Parser;
use logisim_cli::{
    execute_cli, execute_cli_with_kbd, CliArgs, EXIT_FAILURE, EXIT_OSCILLATION, EXIT_SUCCESS,
};
use logisim_core::project::ProjectFile;
use logisim_core::{Circuit, Wire};
use logisim_data::{AttributeValue, BitWidth, Direction, Location, StandardAttrs};
use logisim_file::write_circ_file;
use logisim_std::create_builtin_registry;
use std::path::PathBuf;

fn temp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("logisim_cli_test_{}_{name}", std::process::id()))
}

#[test]
fn cli_tty_table_csv_stats_and_test_vector() {
    let reg = create_builtin_registry();
    let mut pf = ProjectFile::new("xor2");
    let mut c = Circuit::new("xor2");

    let pin_f = reg.get(Some("Wiring"), "Pin").unwrap();
    let xor_f = reg.get(Some("Gates"), "XOR Gate").unwrap();

    let mut pa = pin_f.default_attributes();
    pa.set(StandardAttrs::LABEL, AttributeValue::String("a".into()));
    c.add_component(pin_f.clone(), Location::new(40, 80), pa);

    let mut pb = pin_f.default_attributes();
    pb.set(StandardAttrs::LABEL, AttributeValue::String("b".into()));
    c.add_component(pin_f.clone(), Location::new(40, 120), pb);

    c.add_component(xor_f.clone(), Location::new(100, 100), xor_f.default_attributes());

    let mut py = pin_f.default_attributes();
    py.set("type", AttributeValue::Option("output".into()));
    py.set(StandardAttrs::FACING, AttributeValue::Direction(Direction::West));
    py.set(StandardAttrs::LABEL, AttributeValue::String("y".into()));
    c.add_component(pin_f.clone(), Location::new(100, 100), py);
    c.repair_wires();
    pf.add_circuit(c);

    let circ_path = temp_path("xor2.circ");
    write_circ_file(&pf, &circ_path).unwrap();

    // 1. `--tty table,csv,stats`
    let mut out = Vec::new();
    let mut err = Vec::new();
    let args = CliArgs::parse_from([
        "logisim",
        "--tty",
        "table,csv,stats",
        circ_path.to_str().unwrap(),
    ]);
    let code = execute_cli(&args, &mut out, &mut err).unwrap();
    assert_eq!(code, EXIT_SUCCESS);
    let stdout = String::from_utf8(out).unwrap();
    assert!(stdout.contains("XOR Gate"), "got:\n{stdout}");
    assert!(stdout.contains("a,b,y"), "got:\n{stdout}");
    assert!(stdout.contains("0,0,0"), "got:\n{stdout}");
    assert!(stdout.contains("0,1,1"), "got:\n{stdout}");
    assert!(stdout.contains("1,0,1"), "got:\n{stdout}");
    assert!(stdout.contains("1,1,0"), "got:\n{stdout}");

    // 2. `--test-vector` pass & fail
    let tv_pass = temp_path("xor2_pass.txt");
    std::fs::write(&tv_pass, "a b y\n0 0 0\n0 1 1\n1 0 1\n1 1 0\n").unwrap();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let args = CliArgs::parse_from([
        "logisim",
        "--test-vector",
        tv_pass.to_str().unwrap(),
        circ_path.to_str().unwrap(),
    ]);
    assert_eq!(execute_cli(&args, &mut out, &mut err).unwrap(), EXIT_SUCCESS);

    let tv_fail = temp_path("xor2_fail.txt");
    std::fs::write(&tv_fail, "a b y\n1 1 1\n").unwrap();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let args = CliArgs::parse_from([
        "logisim",
        "--test-vector",
        tv_fail.to_str().unwrap(),
        circ_path.to_str().unwrap(),
    ]);
    assert_eq!(execute_cli(&args, &mut out, &mut err).unwrap(), EXIT_FAILURE);

    let _ = std::fs::remove_file(&circ_path);
    let _ = std::fs::remove_file(&tv_pass);
    let _ = std::fs::remove_file(&tv_fail);
}

#[test]
fn cli_tty_halt_keyboard_and_ram_load_save() {
    let reg = create_builtin_registry();
    let mut pf = ProjectFile::new("cpu_sim");
    let mut c = Circuit::new("cpu_sim");

    let clk_f = reg.get(Some("Wiring"), "Clock").unwrap();
    let const_f = reg.get(Some("Wiring"), "Constant").unwrap();
    let cnt_f = reg.get(Some("Memory"), "Counter").unwrap();
    let pin_f = reg.get(Some("Wiring"), "Pin").unwrap();
    let kbd_f = reg.get(Some("I/O"), "Keyboard").unwrap();
    let tty_f = reg.get(Some("I/O"), "TTY").unwrap();
    let ram_f = reg.get(Some("Memory"), "RAM").unwrap();

    // Clock at (0, 200) -> Counter classic at (20, 180)
    c.add_component(clk_f.clone(), Location::new(0, 200), clk_f.default_attributes());
    let mut cnt_a = cnt_f.default_attributes();
    cnt_a.set(StandardAttrs::APPEARANCE, AttributeValue::Option("classic".into()));
    cnt_a.set(StandardAttrs::WIDTH, AttributeValue::BitWidth(BitWidth::create(1)));
    c.add_component(cnt_f, Location::new(20, 180), cnt_a);
    let mut ph = pin_f.default_attributes();
    ph.set("type", AttributeValue::Option("output".into()));
    ph.set(StandardAttrs::LABEL, AttributeValue::String("halt".into()));
    c.add_component(pin_f.clone(), Location::new(20, 180), ph);

    // Keyboard & TTY wired to emit 'H'
    c.add_component(kbd_f.clone(), Location::new(200, 100), kbd_f.default_attributes());
    c.add_component(tty_f.clone(), Location::new(300, 100), tty_f.default_attributes());
    c.add_component(clk_f.clone(), Location::new(300, 100), clk_f.default_attributes());
    let mut ca = const_f.default_attributes();
    ca.set(StandardAttrs::WIDTH, AttributeValue::BitWidth(BitWidth::create(7)));
    ca.set("value", AttributeValue::HexU64(b'H' as u64));
    c.add_component(const_f, Location::new(300, 90), ca);

    let mut ra = ram_f.default_attributes();
    ra.set(StandardAttrs::LABEL, AttributeValue::String("mem0".into()));
    c.add_component(ram_f, Location::new(400, 200), ra);

    c.repair_wires();
    pf.add_circuit(c);

    let circ_path = temp_path("tty_ram.circ");
    let hex_in = temp_path("mem.hex");
    let hex_out = temp_path("mem_saved.hex");
    write_circ_file(&pf, &circ_path).unwrap();
    std::fs::write(&hex_in, "v2.0 raw\n42 ab\n").unwrap();

    let mut out = Vec::new();
    let mut err = Vec::new();
    let args = CliArgs::parse_from([
        "logisim",
        "--tty",
        "tty,halt,speed",
        "--load",
        &format!("mem0={}", hex_in.display()),
        "--save",
        hex_out.to_str().unwrap(),
        circ_path.to_str().unwrap(),
    ]);
    let code = execute_cli_with_kbd(&args, &mut out, &mut err, &['Z']).unwrap();
    assert_eq!(code, EXIT_SUCCESS);
    let stdout = String::from_utf8(out).unwrap();
    assert!(stdout.contains('H'), "expected TTY output in '{stdout}'");
    let saved_hex = std::fs::read_to_string(&hex_out).unwrap();
    assert!(saved_hex.contains("42") && saved_hex.contains("ab"));

    let _ = std::fs::remove_file(&circ_path);
    let _ = std::fs::remove_file(&hex_in);
    let _ = std::fs::remove_file(&hex_out);
}

#[test]
fn cli_oscillation_test_fpga_and_new_file_format() {
    let reg = create_builtin_registry();
    let mut pf = ProjectFile::new("osc");
    let mut c = Circuit::new("osc");
    // NAND(Clock, feedback): Clock=0 initializes output 1; Clock=1 triggers 1->0->1->0 oscillation
    let clk_f = reg.get(Some("Wiring"), "Clock").unwrap();
    let nand_f = reg.get(Some("Gates"), "NAND Gate").unwrap();
    c.add_component(clk_f.clone(), Location::new(40, 80), clk_f.default_attributes());
    c.add_component(nand_f.clone(), Location::new(100, 100), nand_f.default_attributes());
    c.add_wires_raw([
        Wire::new(Location::new(100, 100), Location::new(100, 120)),
        Wire::new(Location::new(100, 120), Location::new(40, 120)),
    ]);
    pf.add_circuit(c);

    let osc_path = temp_path("osc.circ");
    let conv_path = temp_path("osc_conv.circ");
    write_circ_file(&pf, &osc_path).unwrap();

    let mut out = Vec::new();
    let mut err = Vec::new();
    let args = CliArgs::parse_from(["logisim", "--tty", "halt", osc_path.to_str().unwrap()]);
    assert_eq!(execute_cli(&args, &mut out, &mut err).unwrap(), EXIT_OSCILLATION);

    let mut out2 = Vec::new();
    let mut err2 = Vec::new();
    let args2 = CliArgs::parse_from([
        "logisim",
        "--new-file-format",
        osc_path.to_str().unwrap(),
        conv_path.to_str().unwrap(),
    ]);
    assert_eq!(execute_cli(&args2, &mut out2, &mut err2).unwrap(), EXIT_SUCCESS);
    assert!(conv_path.exists());

    // `--test-fpga` on clean upstream splitter circuit -> BASYS3
    let fpga_circ = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../logisim-evolution/src/test/resources/fpga/splitter-same-source.circ");
    let hdl_out = temp_path("fpga_out");
    let mut out3 = Vec::new();
    let mut err3 = Vec::new();
    let args3 = CliArgs::parse_from([
        "logisim",
        "--test-fpga",
        "main",
        "BASYS3",
        hdl_out.to_str().unwrap(),
        fpga_circ,
    ]);
    assert_eq!(execute_cli(&args3, &mut out3, &mut err3).unwrap(), EXIT_SUCCESS);
    assert!(String::from_utf8(out3).unwrap().contains("BASYS3"));
    assert!(hdl_out.join("circuit/main.v").is_file());
    assert!(hdl_out.join("toplevel/logisimTopLevelShell.v").is_file());
    assert!(!hdl_out.join("circuit/main.vhd").exists());

    let _ = std::fs::remove_file(&osc_path);
    let _ = std::fs::remove_file(&conv_path);
    let _ = std::fs::remove_dir_all(&hdl_out);
}

#[test]
fn cli_spice_asc_import_and_batch_sim() {
    let asc = "\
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
SYMATTR Value 9
SYMBOL res 208 0 R90
SYMATTR InstName R1
SYMATTR Value 1k
SYMBOL res 224 32 R0
SYMATTR InstName R2
SYMATTR Value 2k
TEXT 48 248 Left 2 !.op
";
    let asc_path = temp_path("div.asc");
    let circ_path = temp_path("div.circ");
    let raw_path = temp_path("div.raw");
    let csv_path = temp_path("div.csv");
    std::fs::write(&asc_path, asc).unwrap();

    // 1. `--import-asc` -> `.circ`
    let mut out = Vec::new();
    let mut err = Vec::new();
    let args1 = CliArgs::parse_from([
        "logisim",
        "--import-asc",
        asc_path.to_str().unwrap(),
        "--out",
        circ_path.to_str().unwrap(),
    ]);
    assert_eq!(execute_cli(&args1, &mut out, &mut err).unwrap(), EXIT_SUCCESS);
    assert!(circ_path.exists());

    // 2. `--spice auto` with `--spice-raw` and `--spice-csv`
    let mut out2 = Vec::new();
    let mut err2 = Vec::new();
    let args2 = CliArgs::parse_from([
        "logisim",
        "--spice",
        "auto",
        "--spice-raw",
        raw_path.to_str().unwrap(),
        "--spice-csv",
        csv_path.to_str().unwrap(),
        circ_path.to_str().unwrap(),
    ]);
    assert_eq!(execute_cli(&args2, &mut out2, &mut err2).unwrap(), EXIT_SUCCESS);
    let txt = String::from_utf8(out2).unwrap();
    assert!(txt.contains("v(vout) = 6."), "expected 6V output in:\n{txt}");
    assert!(raw_path.exists());
    assert!(csv_path.exists());

    let _ = std::fs::remove_file(&asc_path);
    let _ = std::fs::remove_file(&circ_path);
    let _ = std::fs::remove_file(&raw_path);
    let _ = std::fs::remove_file(&csv_path);
}
