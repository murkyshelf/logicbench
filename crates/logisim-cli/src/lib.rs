//! Headless CLI and TTY batch runner (`TtyInterface` & `Startup` equivalents).

use clap::Parser;
use logisim_analyze::TruthTable;
use logisim_core::circuit::assign_pin_labels;
use logisim_core::component::{ComponentId, ComponentSpecialKind};
use logisim_core::project::{FileStatistics, Project, ProjectFile};
use logisim_core::state::{CircuitState, StateId};
use logisim_core::test_runner::{run_test_bench, TestVectorRunner};
use logisim_core::FactoryRegistry;
use logisim_data::hex_file::{parse_hex_text, save_hex_text, HexFileFormat};
use logisim_data::prefs::{AppPreferences, HdlLanguage};
use logisim_data::{BitWidth, Location, StandardAttrs, TestVector, Value};
use logisim_file::{open_project, save_project};
use logisim_hdl::fpga::{generate_circuit_hdl, parse_board_xml, DrcSeverity, FpgaBoard};
use logisim_hdl::verilog::{import_yosys_json, synthesize_verilog, UndefinedPolicy};
use logisim_spice::{
    export_circuit_to_asc, extract_spice_netlist, format_step_table, import_asc_file,
    simulate_netlist, write_csv_bytes, write_raw_binary, SolverBackend, SpiceRunOptions,
};
use logisim_std::create_builtin_registry;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use thiserror::Error;

pub const EXIT_SUCCESS: i32 = 0;
pub const EXIT_OSCILLATION: i32 = 1;
pub const EXIT_FAILURE: i32 = 255;

#[derive(Debug, Error)]
pub enum CliError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("file error: {0}")]
    File(#[from] logisim_file::FileError),
    #[error("CLI error: {0}")]
    Message(String),
}

/// TTY output flags matching `com.cburch.logisim.gui.start.TtyInterface`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TtyFormat(pub u32);

impl TtyFormat {
    pub const TABLE: u32 = 1;
    pub const SPEED: u32 = 2;
    pub const TTY: u32 = 4;
    pub const HALT: u32 = 8;
    pub const STATISTICS: u32 = 16;
    pub const TABLE_TABBED: u32 = 32;
    pub const TABLE_CSV: u32 = 64;
    pub const TABLE_BIN: u32 = 128;
    pub const TABLE_HEX: u32 = 256;

    pub fn parse(raw: &str) -> Result<Self, CliError> {
        let mut bits = 0u32;
        for tok in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            match tok.to_ascii_lowercase().as_str() {
                "table" => bits |= Self::TABLE,
                "speed" => bits |= Self::SPEED,
                "tty" => bits |= Self::TTY,
                "halt" => bits |= Self::HALT,
                "stats" => bits |= Self::STATISTICS,
                "tabs" => bits |= Self::TABLE | Self::TABLE_TABBED,
                "csv" => bits |= Self::TABLE | Self::TABLE_CSV,
                "binary" => bits |= Self::TABLE | Self::TABLE_BIN,
                "hex" => bits |= Self::TABLE | Self::TABLE_HEX,
                other => {
                    return Err(CliError::Message(format!(
                        "Unknown --tty format token '{other}' (expected table,speed,tty,halt,stats,tabs,csv,binary,hex)"
                    )));
                }
            }
        }
        Ok(Self(bits))
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn has(self, flag: u32) -> bool {
        (self.0 & flag) != 0
    }
}

/// Command-line flags matching `com.cburch.logisim.gui.start.Startup`.
#[derive(Parser, Debug, Clone, Default)]
#[command(
    name = "logisim-evolution-rs",
    about = "Logisim-evolution digital logic design tool and simulator (Rust rewrite)",
    disable_version_flag = true,
    group = clap::ArgGroup::new("rtl")
        .args(["lint_verilog", "simulate_verilog"])
        .requires_all(["top_module", "files"])
        .conflicts_with_all([
            "version", "tty", "toplevel_circuit", "load", "save", "test_vector", "test_circuit",
            "new_file_format", "test_fpga", "build_fpga", "check_fpga_tools", "clear_prefs", "program_fpga",
            "import_verilog", "out", "undefined", "import_asc", "export_asc", "spice_netlist",
            "spice", "spice_backend", "spice_raw", "spice_csv", "substitute", "max_ticks",
        ])
)]
pub struct CliArgs {
    /// Print program version and build metadata
    #[arg(short = 'v', long = "version")]
    pub version: bool,

    /// Run headless TTY simulation with comma-separated options:
    /// table,speed,tty,halt,stats,tabs,csv,binary,hex
    #[arg(short = 't', long = "tty", value_name = "FORMATS")]
    pub tty: Option<String>,

    /// Select top-level circuit to inspect/test/simulate
    #[arg(long = "toplevel-circuit", value_name = "CIRCUIT")]
    pub toplevel_circuit: Option<String>,

    /// Load HEX/image into RAM/ROM before simulation (`FILE` or `LABEL=FILE`)
    #[arg(short = 'l', long = "load", value_name = "SPEC")]
    pub load: Vec<String>,

    /// Save RAM contents to a v3.0 hex words file after simulation
    #[arg(long = "save", value_name = "HEX_FILE")]
    pub save: Option<PathBuf>,

    /// Run Test Vector verification (`VECTOR_FILE` or `CIRCUIT VECTOR_FILE`)
    #[arg(short = 'w', long = "test-vector", value_name = "ARG", num_args = 1..=2)]
    pub test_vector: Vec<String>,

    /// Run `--test-circuit` testbench (`logisim_test_verif`)
    #[arg(short = 'b', long = "test-circuit", value_name = "CIRC_FILE")]
    pub test_circuit: Option<PathBuf>,

    /// Convert a `.circ` file to current canonical XML format (`INPUT OUTPUT`)
    #[arg(short = 'n', long = "new-file-format", value_names = ["INPUT", "OUTPUT"], num_args = 2)]
    pub new_file_format: Vec<PathBuf>,

    /// Run headless FPGA DRC and HDL export (`CIRCUIT BOARD OUT_DIR`)
    #[arg(short = 'f', long = "test-fpga", value_names = ["CIRCUIT", "BOARD", "OUT_DIR"], num_args = 3)]
    pub test_fpga: Vec<String>,

    /// Language for --test-fpga exports (default Verilog, experimental VHDL)
    #[arg(long, requires = "test_fpga", value_parser = ["verilog", "vhdl"])]
    pub hdl_language: Option<String>,

    /// Build a bitstream from Verilog files or one .circ/.lsebdl followed by optional Verilog
    /// wrappers. Select the schematic with --toplevel-circuit (defaults to TOP).
    #[arg(long = "build-fpga", value_names = ["BOARD", "TOP", "OUT_DIR"], num_args = 3, conflicts_with = "test_fpga")]
    pub build_fpga: Vec<String>,

    /// Rebuild a trusted FPGA snapshot in a fresh directory and verify its bitstream
    #[arg(long, value_names = ["RUN_JSON", "FRESH_DIR"], num_args = 2, exclusive = true)]
    pub replay_fpga: Vec<PathBuf>,

    /// Show what a successful build would flash. Add `--confirm` to program the board
    #[arg(long, value_name = "RUN_JSON", conflicts_with_all = ["build_fpga", "replay_fpga", "test_fpga", "check_fpga_tools"])]
    pub program_fpga: Option<PathBuf>,

    /// Full bitstream SHA256 printed by `--program-fpga`, required to write to hardware
    #[arg(long, value_name = "SHA256", requires = "program_fpga")]
    pub confirm: Option<String>,

    /// Check tool availability for an FPGA board without building a design
    #[arg(long, value_name = "BOARD", conflicts_with_all = ["build_fpga", "test_fpga"])]
    pub check_fpga_tools: Option<String>,

    /// Target clock frequency in MHz for `--build-fpga`
    #[arg(long = "freq-mhz", value_name = "MHZ", requires = "build_fpga")]
    pub freq_mhz: Option<u32>,

    /// Gate shape style (`ansi` or `classic`)
    #[arg(short = 'g', long = "gates", value_name = "STYLE")]
    pub gates: Option<String>,

    /// Locale tag (e.g. `en`, `de`, `fr`)
    #[arg(short = 'o', long = "locale", value_name = "LOCALE")]
    pub locale: Option<String>,

    /// Clear persisted user preferences before launch
    #[arg(long = "clear-prefs")]
    pub clear_prefs: bool,

    /// Skip splash screen when launching GUI
    #[arg(long = "no-splash")]
    pub no_splash: bool,

    /// Initial GUI window geometry (`WxH`)
    #[arg(short = 'm', long = "geometry", value_name = "WxH")]
    pub geometry: Option<String>,

    /// Substitute linked library path (`OLD NEW`)
    #[arg(short = 's', long = "substitute", value_names = ["OLD", "NEW"], num_args = 2)]
    pub substitute: Vec<String>,

    /// Maximum clock half-cycles in headless `--tty` mode (default: unlimited when `halt` pin exists, else 100000)
    #[arg(long = "max-ticks", value_name = "TICKS")]
    pub max_ticks: Option<u64>,

    /// Import Yosys JSON or Verilog file directly to `.circ` (requires `--out`)
    #[arg(long = "import-verilog", value_name = "FILE")]
    pub import_verilog: Option<PathBuf>,

    /// Output `.circ` path for `--import-verilog`
    #[arg(long = "out", value_name = "OUT_CIRC")]
    pub out: Option<PathBuf>,

    /// Check Verilog files with Icarus without executing the testbench
    #[arg(long)]
    pub lint_verilog: bool,

    /// Compile and execute a trusted Verilog testbench with Icarus and vvp
    #[arg(long)]
    pub simulate_verilog: bool,

    /// Top module name for Verilog import, lint or simulation
    #[arg(long = "top", value_name = "MODULE")]
    pub top_module: Option<String>,

    /// Undefined wire policy for `--import-verilog` (`error`, `0`, `1`)
    #[arg(long = "undefined", default_value = "error")]
    pub undefined: String,

    /// Import an LTspice `.asc` schematic into Logisim `.circ` (requires `--out`)
    #[arg(long = "import-asc", value_name = "FILE")]
    pub import_asc: Option<PathBuf>,

    /// Export active/top circuit into an LTspice `.asc` schematic
    #[arg(long = "export-asc", value_name = "OUT_ASC")]
    pub export_asc: Option<PathBuf>,

    /// Extract SPICE netlist from `.circ` / `.asc` to file
    #[arg(long = "spice-netlist", value_name = "OUT_CIR")]
    pub spice_netlist: Option<PathBuf>,

    /// Run headless SPICE/LTspice simulation (`auto`, `op`, `.tran ...`, `.ac ...`, `.dc ...`)
    #[arg(long = "spice", value_name = "ANALYSIS")]
    pub spice: Option<String>,

    /// SPICE simulation backend (`auto`, `thevenin`, `ngspice`)
    #[arg(long = "spice-backend", default_value = "auto")]
    pub spice_backend: String,

    /// Write SPICE simulation waveforms to `.raw` file
    #[arg(long = "spice-raw", value_name = "OUT_RAW")]
    pub spice_raw: Option<PathBuf>,

    /// Write SPICE simulation waveforms to CSV file
    #[arg(long = "spice-csv", value_name = "OUT_CSV")]
    pub spice_csv: Option<PathBuf>,

    /// Input `.circ`, `.lsebdl`, `.asc`, Verilog or SPICE netlist files
    #[arg(value_name = "FILES")]
    pub files: Vec<PathBuf>,
}

impl CliArgs {
    /// Returns true if CLI arguments request headless execution rather than opening the desktop IDE.
    pub fn is_headless(&self) -> bool {
        self.version
            || self.tty.is_some()
            || !self.test_vector.is_empty()
            || self.test_circuit.is_some()
            || !self.new_file_format.is_empty()
            || !self.test_fpga.is_empty()
            || !self.build_fpga.is_empty()
            || !self.replay_fpga.is_empty()
            || self.check_fpga_tools.is_some()
            || self.program_fpga.is_some()
            || self.import_verilog.is_some()
            || self.lint_verilog
            || self.simulate_verilog
            || self.import_asc.is_some()
            || self.export_asc.is_some()
            || self.spice_netlist.is_some()
            || self.spice.is_some()
    }
}

fn finish_fpga(mut job: logisim_hdl::flow::BuildJob, out: &mut dyn Write) -> Result<i32, CliError> {
    loop {
        if let Some(report) = job.poll().map_err(|e| CliError::Message(format!("{e:#}")))? {
            writeln!(out, "{}", report.trim_end_matches('\n'))?;
            return Ok(EXIT_SUCCESS);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Executes headless CLI commands cleanly, returning process exit code (`0` = success,
/// `1` = oscillation, `255` = error/test failure).
pub fn execute_cli(
    args: &CliArgs,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32, CliError> {
    execute_cli_with_kbd(args, out, err, &[])
}

/// Same as `execute_cli`, allowing tests to inject initial characters into Keyboard buffers.
pub fn execute_cli_with_kbd(
    args: &CliArgs,
    out: &mut dyn Write,
    err: &mut dyn Write,
    kbd_input: &[char],
) -> Result<i32, CliError> {
    if let [manifest, destination] = args.replay_fpga.as_slice() {
        let job = logisim_hdl::flow::BuildJob::replay(manifest, destination)
            .map_err(|e| CliError::Message(format!("{e:#}")))?;
        return finish_fpga(job, out);
    }

    if let Some(manifest) = &args.program_fpga {
        let fail = |e: anyhow::Error| CliError::Message(format!("{e:#}"));
        let plan = logisim_hdl::program::ProgramPlan::load(manifest).map_err(fail)?;
        writeln!(
            out,
            "Board: {}\nProgrammer: {}\nBitstream SHA256: {}",
            plan.board, plan.programmer, plan.sha256
        )?;
        let Some(confirm) = &args.confirm else {
            writeln!(
                out,
                "Nothing was programmed. Check the board, then rerun with --confirm <SHA256>."
            )?;
            return Ok(EXIT_SUCCESS);
        };
        out.flush()?;
        plan.flash(Path::new(plan.programmer), confirm)
            .map_err(fail)?;
        writeln!(out, "Programming finished.")?;
        return Ok(EXIT_SUCCESS);
    }

    if args.lint_verilog || args.simulate_verilog {
        let top = args.top_module.as_deref()
            .ok_or_else(|| CliError::Message("Verilog lint and simulation require --top".into()))?;
        let mut job = logisim_hdl::rtl::RtlJob::start(&args.files, top, args.simulate_verilog)
            .map_err(|e| CliError::Message(format!("{e:#}")))?;
        loop {
            if let Some(report) = job.poll().map_err(|e| CliError::Message(format!("{e:#}")))? {
                writeln!(out, "{}", report.trim_end())?;
                return Ok(EXIT_SUCCESS);
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    if args.clear_prefs {
        let mut prefs = AppPreferences::default();
        prefs.clear();
    }

    if args.version {
        writeln!(out, "Logisim-evolution v5.2.0-dev (Rust)")?;
        writeln!(out, "https://github.com/logisim-evolution/logisim-evolution")?;
        return Ok(EXIT_SUCCESS);
    }

    if let Some(board) = args.check_fpga_tools.as_deref() {
        let report = logisim_hdl::toolcheck::inspect(board)
            .map_err(|e| CliError::Message(format!("{e:#}")))?;
        writeln!(out, "{}", report.trim_end())?;
        return Ok(EXIT_SUCCESS);
    }

    let reg = Arc::new(create_builtin_registry());

    // 0b. `--import-asc <FILE.asc> --out <OUT_CIRC>`
    if let Some(asc_path) = &args.import_asc {
        let out_path = args.out.as_ref().ok_or_else(|| {
            CliError::Message("--import-asc requires --out <OUT_CIRC>".to_string())
        })?;
        let mut pf = import_asc_file(asc_path, &reg)
            .map_err(|e| CliError::Message(e.to_string()))?;
        save_project(&mut pf, out_path)?;
        writeln!(
            out,
            "Imported LTspice schematic '{}' -> {}",
            asc_path.display(),
            out_path.display()
        )?;
        return Ok(EXIT_SUCCESS);
    }

    // 0c. `--export-asc <OUT_ASC>`
    if let Some(out_asc) = &args.export_asc {
        let in_path = args.files.first().ok_or_else(|| {
            CliError::Message("--export-asc requires an input .circ/.asc file".to_string())
        })?;
        let pf = open_project(in_path, &reg)?;
        let cname = args
            .toplevel_circuit
            .as_deref()
            .unwrap_or(&pf.main_circuit);
        let circ = pf
            .circuits
            .get(cname)
            .ok_or_else(|| CliError::Message(format!("Circuit '{cname}' not found")))?;
        let asc_text = export_circuit_to_asc(circ);
        std::fs::write(out_asc, asc_text)?;
        writeln!(out, "Exported '{cname}' -> {}", out_asc.display())?;
        return Ok(EXIT_SUCCESS);
    }

    // 0d. `--spice-netlist <OUT_CIR>`
    if let Some(out_cir) = &args.spice_netlist {
        let in_path = args.files.first().ok_or_else(|| {
            CliError::Message("--spice-netlist requires an input .circ/.asc file".to_string())
        })?;
        let pf = open_project(in_path, &reg)?;
        let cname = args
            .toplevel_circuit
            .as_deref()
            .unwrap_or(&pf.main_circuit);
        let circ = pf
            .circuits
            .get(cname)
            .ok_or_else(|| CliError::Message(format!("Circuit '{cname}' not found")))?;
        let opts = SpiceRunOptions::default();
        let extracted = extract_spice_netlist(circ, None, &opts)
            .map_err(|e| CliError::Message(e.to_string()))?;
        std::fs::write(out_cir, extracted.deck)?;
        writeln!(out, "Wrote SPICE netlist for '{cname}' -> {}", out_cir.display())?;
        return Ok(EXIT_SUCCESS);
    }

    // 0e. `--spice <ANALYSIS>` on `.circ`, `.asc`, or standalone SPICE `.cir`/`.sp`/`.net`
    if let Some(analysis_raw) = &args.spice {
        let in_path = args.files.first().ok_or_else(|| {
            CliError::Message("--spice requires an input .circ, .asc, or SPICE deck".to_string())
        })?;
        let backend = SolverBackend::parse(&args.spice_backend);
        let ext = in_path
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();

        let (deck, base_dir) = if matches!(ext.as_str(), "cir" | "sp" | "spice" | "net") {
            let bytes = std::fs::read(in_path)?;
            (logisim_spice::decode_ltspice_bytes(&bytes), in_path.parent().map(Path::to_path_buf))
        } else {
            let pf = open_project(in_path, &reg)?;
            let cname = args
                .toplevel_circuit
                .as_deref()
                .unwrap_or(&pf.main_circuit);
            let circ = pf
                .circuits
                .get(cname)
                .ok_or_else(|| CliError::Message(format!("Circuit '{cname}' not found")))?;
            let mut opts = SpiceRunOptions {
                backend,
                ..Default::default()
            };
            let trimmed = analysis_raw.trim();
            if !trimmed.eq_ignore_ascii_case("auto") {
                let cmd = if trimmed.starts_with('.') {
                    trimmed.to_string()
                } else {
                    format!(".{trimmed}")
                };
                opts = opts.with_analysis(cmd);
            }
            let extracted = extract_spice_netlist(circ, None, &opts)
                .map_err(|e| CliError::Message(e.to_string()))?;
            (extracted.deck, in_path.parent().map(Path::to_path_buf))
        };

        let report = simulate_netlist(&deck, base_dir.as_deref(), backend)
            .map_err(|e| CliError::Message(e.to_string()))?;
        let summary = report.to_json_summary();
        writeln!(out, "SPICE ({}) {}", report.backend_used, summary.analysis_summary)?;
        for (node, val) in &summary.op_nodes {
            writeln!(out, "  {node} = {:.6} ({})", val, logisim_spice::format_spice_si(*val))?;
        }
        let meas_txt = format_step_table(&report);
        if !meas_txt.is_empty() {
            writeln!(out, "Measurements:\n{meas_txt}")?;
        }
        if let Some(raw_out) = &args.spice_raw {
            let title = in_path.file_name().and_then(|s| s.to_str()).unwrap_or("logisim-spice");
            let bytes = write_raw_binary(&report.result, title)
                .map_err(|e| CliError::Message(e.to_string()))?;
            std::fs::write(raw_out, bytes)?;
            writeln!(out, "Wrote raw waveform -> {}", raw_out.display())?;
        }
        if let Some(csv_out) = &args.spice_csv {
            let bytes = write_csv_bytes(&report.result)
                .map_err(|e| CliError::Message(e.to_string()))?;
            std::fs::write(csv_out, bytes)?;
            writeln!(out, "Wrote CSV waveform -> {}", csv_out.display())?;
        }
        return Ok(EXIT_SUCCESS);
    }

    // 1. `--import-verilog`
    if let Some(in_path) = &args.import_verilog {
        let out_path = args.out.as_ref().ok_or_else(|| {
            CliError::Message("--import-verilog requires --out <OUT_CIRC>".to_string())
        })?;
        let policy = UndefinedPolicy::parse(&args.undefined)
            .map_err(|e| CliError::Message(e.to_string()))?;
        let res = if in_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        {
            let json = std::fs::read_to_string(in_path)?;
            import_yosys_json(&json, args.top_module.as_deref(), policy, &reg)
        } else {
            synthesize_verilog(
                "yosys",
                &[in_path.as_path()],
                args.top_module.as_deref(),
                &[],
                &[],
                false,
                policy,
                &reg,
            )
        }
        .map_err(|e| CliError::Message(e.to_string()))?;

        let mut pf = res.project;
        save_project(&mut pf, out_path)?;
        writeln!(
            out,
            "Imported '{}' top='{}' -> {}",
            in_path.display(),
            res.top_module,
            out_path.display()
        )?;
        return Ok(EXIT_SUCCESS);
    }

    // 2. `--new-file-format <IN> <OUT>`
    if args.new_file_format.len() == 2 {
        let src = &args.new_file_format[0];
        let dst = &args.new_file_format[1];
        let mut pf = open_project(src, &reg)?;
        save_project(&mut pf, dst)?;
        return Ok(EXIT_SUCCESS);
    }

    // 3. `--test-circuit <TESTBENCH_CIRC>`
    if let Some(tb_path) = &args.test_circuit {
        let pf = open_project(tb_path, &reg)?;
        let mut proj = Project::new(pf, reg.clone());
        let res = run_test_bench(&mut proj, args.max_ticks.unwrap_or(1_000_000));
        if res.passed {
            writeln!(out, "Test bench pass")?;
            return Ok(EXIT_SUCCESS);
        } else {
            writeln!(out, "Test bench fail ({})", res.message)?;
            return Ok(EXIT_FAILURE);
        }
    }

    // 4. `--test-vector`
    if !args.test_vector.is_empty() {
        let (tv_circuit_arg, tv_file, circ_path): (Option<&str>, PathBuf, PathBuf) =
            if let Some(circ) = args.files.first() {
                if args.test_vector.len() == 2 {
                    (
                        Some(args.test_vector[0].as_str()),
                        PathBuf::from(&args.test_vector[1]),
                        circ.clone(),
                    )
                } else {
                    (
                        args.toplevel_circuit.as_deref(),
                        PathBuf::from(&args.test_vector[0]),
                        circ.clone(),
                    )
                }
            } else if args.test_vector.len() == 2
                && (args.test_vector[1].ends_with(".circ") || args.test_vector[1].ends_with(".lsebdl"))
            {
                (
                    args.toplevel_circuit.as_deref(),
                    PathBuf::from(&args.test_vector[0]),
                    PathBuf::from(&args.test_vector[1]),
                )
            } else {
                return Err(CliError::Message(
                    "--test-vector requires an input .circ file".to_string(),
                ));
            };
        let pf = open_project(&circ_path, &reg)?;
        let circuit_name = tv_circuit_arg
            .unwrap_or(&pf.main_circuit)
            .to_string();
        let tv_text = std::fs::read_to_string(&tv_file)?;
        let tv = TestVector::parse(&tv_text).map_err(|e| CliError::Message(e.to_string()))?;
        let mut proj = Project::new(pf, reg.clone());
        let report = TestVectorRunner::run(&mut proj, &circuit_name, &tv)
            .map_err(CliError::Message)?;
        writeln!(
            out,
            "Test vectors on '{}': {}/{} passed",
            circuit_name, report.passed_rows, report.total_rows
        )?;
        for f in &report.failures {
            writeln!(
                err,
                "FAIL row {} (set={} seq={}) pin '{}': expected {}, got {}",
                f.row_index, f.set, f.seq, f.pin_name, f.expected, f.actual
            )?;
        }
        return Ok(if report.passed() {
            EXIT_SUCCESS
        } else {
            EXIT_FAILURE
        });
    }

    // 5. `--test-fpga <CIRCUIT> <BOARD> <OUT_DIR>`
    if args.test_fpga.len() == 3 {
        let circ_path = args.files.first().ok_or_else(|| {
            CliError::Message("--test-fpga requires an input .circ file".to_string())
        })?;
        let circuit_name = &args.test_fpga[0];
        let board_name = &args.test_fpga[1];
        let out_dir = Path::new(&args.test_fpga[2]);

        let pf = open_project(circ_path, &reg)?;
        let board = resolve_board(board_name)?;
        let lang = match args.hdl_language.as_deref() {
            Some("verilog") | None => HdlLanguage::Verilog,
            Some("vhdl") => HdlLanguage::Vhdl,
            Some(other) => return Err(CliError::Message(format!("Unsupported HDL language '{other}'"))),
        };
        let gen = generate_circuit_hdl(&pf, circuit_name, lang, Some(&board), true);
        if gen
            .drc_issues
            .iter()
            .any(|i| matches!(i.severity, DrcSeverity::Error | DrcSeverity::Fatal))
        {
            for item in &gen.drc_issues {
                writeln!(err, "DRC [{:?}] {}: {}", item.severity, item.circuit_name, item.message)?;
            }
            return Ok(EXIT_FAILURE);
        }
        if gen.files.is_empty() || gen.files.values().any(|content| content.trim().is_empty()) {
            writeln!(
                err,
                "FPGA HDL generation produced no valid files for '{}' on '{}'",
                circuit_name, board.name
            )?;
            return Ok(EXIT_FAILURE);
        }
        // Validate the complete set of board and circuit paths before writing any files.
        for rel in gen.files.keys() {
            if !Path::new(rel).components().all(|c| matches!(c, std::path::Component::Normal(_))) {
                return Err(CliError::Message(format!("Invalid HDL export path '{rel}'")));
            }
        }
        std::fs::create_dir_all(out_dir)?;
        for (rel, content) in &gen.files {
            let p = out_dir.join(rel);
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(p, content)?;
        }
        writeln!(
            out,
            "FPGA HDL generation succeeded for '{}' on '{}': {} files written",
            circuit_name,
            board.name,
            gen.files.len()
        )?;
        return Ok(EXIT_SUCCESS);
    }

    // 5b. The schematic circuit and the synthesized top may differ when using a wrapper.
    if args.build_fpga.len() == 3 {
        use logisim_hdl::flow::BuildJob;
        let (first, remaining) = args.files.split_first().ok_or_else(|| {
            CliError::Message("--build-fpga requires Verilog sources or a schematic project".into())
        })?;
        let is_project = |path: &PathBuf| {
            path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| {
                ext.eq_ignore_ascii_case("circ") || ext.eq_ignore_ascii_case("lsebdl")
            })
        };
        if remaining.iter().any(is_project) {
            return Err(CliError::Message(
                "--build-fpga accepts only one schematic project, as the first input".into(),
            ));
        }
        let board = args.build_fpga[0].as_str();
        let top = args.build_fpga[1].as_str();
        let out_dir = Path::new(&args.build_fpga[2]);

        let job = if is_project(first) {
            let project = open_project(first, &reg)?;
            let circuit = args.toplevel_circuit.as_deref().unwrap_or(top);
            BuildJob::start_project(board, top, out_dir, remaining, args.freq_mhz, &project, circuit)
        } else {
            if args.toplevel_circuit.is_some() {
                return Err(CliError::Message(
                    "--toplevel-circuit requires a schematic project for --build-fpga".into(),
                ));
            }
            BuildJob::start(board, top, out_dir, &args.files, args.freq_mhz)
        }
        .map_err(|e| CliError::Message(format!("{e:#}")))?;

        return finish_fpga(job, out);
    }

    // 6. `--tty ...` headless simulation
    if let Some(tty_str) = &args.tty {
        let circ_path = args.files.first().ok_or_else(|| {
            CliError::Message("--tty requires an input .circ file".to_string())
        })?;
        let pf = open_project(circ_path, &reg)?;
        let format = TtyFormat::parse(tty_str)?;
        return run_tty(pf, reg, args, format, out, err, kbd_input);
    }

    Ok(EXIT_SUCCESS)
}

#[allow(clippy::too_many_arguments)]
fn run_tty(
    pf: ProjectFile,
    reg: Arc<FactoryRegistry>,
    args: &CliArgs,
    mut format: TtyFormat,
    out: &mut dyn Write,
    err: &mut dyn Write,
    kbd_input: &[char],
) -> Result<i32, CliError> {
    let target_name = args
        .toplevel_circuit
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| pf.main_circuit.clone());

    if !pf.circuits.contains_key(&target_name) {
        return Err(CliError::Message(format!(
            "Circuit '{target_name}' not found in project"
        )));
    }

    if format.has(TtyFormat::STATISTICS) {
        format.0 &= !TtyFormat::STATISTICS;
        print_statistics(&pf, &target_name, out)?;
    }

    if format.is_empty() {
        return Ok(EXIT_SUCCESS);
    }

    let circuit = pf.circuits[&target_name].clone();
    let pin_labels = assign_pin_labels(&circuit);

    let mut input_pins: Vec<(ComponentId, Location, BitWidth, String)> = Vec::new();
    let mut output_pins: Vec<(ComponentId, Location, BitWidth, String)> = Vec::new();
    let mut halt_pin: Option<(ComponentId, Location)> = None;

    for comp in circuit.pins() {
        let lbl = pin_labels
            .get(&comp.id)
            .cloned()
            .unwrap_or_else(|| comp.label().to_string());
        let width = comp.attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
        let is_input = comp.attrs.get_str("type", "input") == "input";
        if is_input {
            input_pins.push((comp.id, comp.location, width, lbl));
        } else {
            if lbl == "halt" {
                halt_pin = Some((comp.id, comp.location));
            }
            output_pins.push((comp.id, comp.location, width, lbl));
        }
    }

    // Combinational truth-table analysis when `table` specified without a `halt` pin
    if halt_pin.is_none() && format.has(TtyFormat::TABLE) {
        let mut proj = Project::new(pf, reg);
        proj.switch_circuit(&target_name);
        return do_table_analysis(
            &mut proj,
            &target_name,
            &input_pins,
            &output_pins,
            format,
            out,
        );
    }

    let mut proj = Project::new(pf, reg);
    proj.switch_circuit(&target_name);
    proj.simulator.propagator.capture_tty_stdout = true;
    proj.propagate();

    // Load memory images (`--load`)
    if !args.load.is_empty() {
        load_memories(&mut proj, &args.load, err)?;
        proj.propagate();
    }

    // Seed Keyboard input characters if provided
    if !kbd_input.is_empty() {
        seed_keyboard_buffers(&mut proj, kbd_input);
        proj.propagate();
    }

    let show_table = format.has(TtyFormat::TABLE);
    let show_speed = format.has(TtyFormat::SPEED);
    let show_tty = format.has(TtyFormat::TTY);
    let show_halt = format.has(TtyFormat::HALT);

    if show_tty && !has_tty_or_keyboard(&proj.file, &proj.root_state) {
        writeln!(err, "No TTY or Keyboard component found for --tty tty")?;
        return Ok(EXIT_FAILURE);
    }

    let max_ticks = args.max_ticks.unwrap_or(if halt_pin.is_some() {
        u64::MAX
    } else {
        100_000
    });

    let start = Instant::now();
    let mut tick_count = 0u64;
    let mut prev_outputs: Option<Vec<Value>> = None;
    let mut last_char_newline = true;
    let mut exit_code = EXIT_SUCCESS;

    loop {
        if show_tty && !proj.root_state.tty_output_buffer.is_empty() {
            let drained: Vec<char> = proj.root_state.tty_output_buffer.drain(..).collect();
            for ch in drained {
                write!(out, "{ch}")?;
                last_char_newline = ch == '\n';
            }
        }

        if show_table {
            let cur: Vec<Value> = output_pins
                .iter()
                .filter(|(id, ..)| halt_pin.is_none_or(|(hid, _)| hid != *id))
                .map(|(_, loc, _, _)| proj.root_state.value_at(StateId(0), *loc))
                .collect();
            let changed = prev_outputs.as_ref().is_none_or(|prev| prev != &cur);
            if changed {
                for (i, val) in cur.iter().enumerate() {
                    if i > 0 {
                        write!(out, "\t")?;
                    }
                    write!(out, "{}", format_value(*val, format))?;
                }
                writeln!(out)?;
                last_char_newline = true;
                prev_outputs = Some(cur);
            }
        }

        if let Some((_, hloc)) = halt_pin {
            if proj.root_state.value_at(StateId(0), hloc) == Value::TRUE {
                exit_code = EXIT_SUCCESS;
                break;
            }
        }
        if proj.simulator.propagator.is_oscillating() {
            exit_code = EXIT_OSCILLATION;
            break;
        }
        if tick_count >= max_ticks {
            break;
        }

        tick_count += 1;
        proj.tick(1);
    }

    if show_tty && !proj.root_state.tty_output_buffer.is_empty() {
        let drained: Vec<char> = proj.root_state.tty_output_buffer.drain(..).collect();
        for ch in drained {
            write!(out, "{ch}")?;
            last_char_newline = ch == '\n';
        }
    }
    if show_tty && !last_char_newline {
        writeln!(out)?;
    }

    let elapsed_ms = start.elapsed().as_millis().max(1) as f64;
    if show_halt || exit_code != EXIT_SUCCESS {
        if exit_code == EXIT_SUCCESS {
            writeln!(err, "Halted due to halt pin")?;
        } else if exit_code == EXIT_OSCILLATION {
            writeln!(err, "Halted due to oscillation")?;
        }
    }
    if show_speed {
        let hz = (tick_count as f64) / elapsed_ms * 1000.0;
        writeln!(out, "{hz:.2} Hz ({tick_count} ticks in {elapsed_ms:.0} ms)")?;
    }

    if exit_code != EXIT_FAILURE {
        if let Some(save_path) = &args.save {
            if !save_ram(&proj, save_path)? {
                writeln!(err, "No RAM component found to save to {}", save_path.display())?;
                return Ok(EXIT_FAILURE);
            }
        }
    }

    Ok(exit_code)
}

fn print_statistics(
    pf: &ProjectFile,
    circuit_name: &str,
    out: &mut dyn Write,
) -> Result<(), CliError> {
    let stats = FileStatistics::compute(pf, circuit_name);
    let max_name = stats
        .rows
        .iter()
        .map(|r| r.factory_name.len())
        .max()
        .unwrap_or(10);
    for row in &stats.rows {
        writeln!(
            out,
            "{}\t{}\t{:width$}\t{}",
            row.unique_count,
            row.recursive_count,
            row.factory_name,
            row.library_name,
            width = max_name
        )?;
    }
    writeln!(
        out,
        "{}\t{}\tTotal (excluding subcircuits)",
        stats.total_unique_without, stats.total_recursive_without
    )?;
    writeln!(
        out,
        "{}\t{}\tTotal (including subcircuits)",
        stats.total_unique_with, stats.total_recursive_with
    )?;
    Ok(())
}

fn do_table_analysis(
    proj: &mut Project,
    circuit_name: &str,
    input_pins: &[(ComponentId, Location, BitWidth, String)],
    output_pins: &[(ComponentId, Location, BitWidth, String)],
    format: TtyFormat,
    out: &mut dyn Write,
) -> Result<i32, CliError> {
    let total_in_bits: usize = input_pins.iter().map(|(_, _, w, _)| w.width() as usize).sum();
    if total_in_bits > 20 {
        return Err(CliError::Message(format!(
            "Too many input bits ({total_in_bits}) for exhaustive truth-table enumeration"
        )));
    }
    let row_count = 1usize << total_in_bits;
    let sep = if format.has(TtyFormat::TABLE_TABBED) {
        "\t"
    } else if format.has(TtyFormat::TABLE_CSV) {
        ","
    } else {
        " "
    };

    let mut headers = Vec::new();
    for (_, _, w, lbl) in input_pins.iter().chain(output_pins.iter()) {
        if w.width() == 1 {
            headers.push(lbl.clone());
        } else {
            headers.push(format!("{lbl}[{}]", w.width()));
        }
    }

    let mut rows_str: Vec<Vec<String>> = Vec::with_capacity(row_count);
    for row_idx in 0..row_count {
        let mut bit_col = 0usize;
        let mut row_cells = Vec::with_capacity(headers.len());

        for (id, loc, width, _) in input_pins {
            let bw = width.width() as usize;
            let mut val_u64 = 0u64;
            for b in (0..bw).rev() {
                if TruthTable::is_input_set(row_idx, bit_col, total_in_bits) {
                    val_u64 |= 1u64 << b;
                }
                bit_col += 1;
            }
            let v = Value::create_known(*width, val_u64);
            proj.root_state.set_pin_value(StateId(0), *id, v, *loc);
            row_cells.push(format_value(v, format));
        }

        let osc = proj.propagate();
        for (_, loc, width, _) in output_pins {
            let out_v = if osc {
                Value::create_error(*width)
            } else {
                proj.root_state.value_at(StateId(0), *loc)
            };
            row_cells.push(format_value(out_v, format));
        }
        rows_str.push(row_cells);
    }

    let widths: Vec<usize> = if format.has(TtyFormat::TABLE_TABBED) || format.has(TtyFormat::TABLE_CSV) {
        vec![0; headers.len()]
    } else {
        headers
            .iter()
            .enumerate()
            .map(|(i, h)| {
                let data_w = rows_str.iter().map(|r| r[i].len()).max().unwrap_or(0);
                h.len().max(data_w)
            })
            .collect()
    };

    for (i, h) in headers.iter().enumerate() {
        if i > 0 {
            write!(out, "{sep}")?;
        }
        if widths[i] > 0 {
            write!(out, "{:>w$}", h, w = widths[i])?;
        } else {
            write!(out, "{h}")?;
        }
    }
    writeln!(out)?;

    for cells in rows_str {
        for (i, c) in cells.iter().enumerate() {
            if i > 0 {
                write!(out, "{sep}")?;
            }
            if widths[i] > 0 {
                write!(out, "{:>w$}", c, w = widths[i])?;
            } else {
                write!(out, "{c}")?;
            }
        }
        writeln!(out)?;
    }

    let _ = circuit_name;
    Ok(EXIT_SUCCESS)
}

fn format_value(v: Value, format: TtyFormat) -> String {
    if format.has(TtyFormat::TABLE_BIN) {
        v.to_string()
    } else if format.has(TtyFormat::TABLE_HEX) {
        v.to_hex_string()
    } else if v.width() <= 6 {
        v.to_binary_string()
    } else {
        format!("0x{}", v.to_hex_string())
    }
}

fn has_tty_or_keyboard(pf: &ProjectFile, state: &CircuitState) -> bool {
    for node in &state.nodes {
        if let Some(c) = pf.circuits.get(&node.circuit_name) {
            if c.components.iter().any(|comp| {
                matches!(
                    comp.factory.special_kind(),
                    ComponentSpecialKind::Tty | ComponentSpecialKind::Keyboard
                )
            }) {
                return true;
            }
        }
    }
    false
}

fn seed_keyboard_buffers(proj: &mut Project, chars: &[char]) {
    let mut targets = Vec::new();
    for (sid_idx, node) in proj.root_state.nodes.iter().enumerate() {
        if let Some(circ) = proj.file.circuits.get(&node.circuit_name) {
            for comp in &circ.components {
                if comp.factory.special_kind() == ComponentSpecialKind::Keyboard {
                    targets.push((StateId(sid_idx), comp.id, comp.location));
                }
            }
        }
    }
    for (sid, cid, loc) in targets {
        let circ_name = proj.root_state.nodes[sid.0].circuit_name.clone();
        let Some(circ) = proj.file.circuits.get_mut(&circ_name) else {
            continue;
        };
        let Some(comp) = circ.get_component_mut(cid) else {
            continue;
        };
        let ports = comp.factory.ports(&comp.attrs);
        let mut dummy_dirty = false;
        let mut comp_state = proj.root_state.nodes[sid.0].component_states.remove(&cid);
        let mut pending = Vec::new();
        {
            let mut inst = logisim_core::state::InstanceState {
                state_id: sid,
                comp_id: cid,
                location: loc,
                attrs: &mut comp.attrs,
                ports: &ports,
                options: &proj.file.options,
                half_clock_cycles: proj.root_state.half_clock_cycles,
                sim_tick: proj.root_state.sim_tick,
                node_point_values: &proj.root_state.nodes[sid.0].point_values,
                wires: &proj.root_state.nodes[sid.0].wires,
                component_state: &mut comp_state,
                pending_outputs: &mut pending,
                tty_stdout_hook: None,
                dirty_flag: &mut dummy_dirty,
                soc_bus: None,
            };
            for &ch in chars {
                comp.factory.key_typed(&mut inst, ch);
            }
        }
        if let Some(st) = comp_state {
            proj.root_state.nodes[sid.0].component_states.insert(cid, st);
        }
        proj.root_state.nodes[sid.0].mark_component_dirty(cid);
    }
}

fn load_memories(
    proj: &mut Project,
    specs: &[String],
    err: &mut dyn Write,
) -> Result<(), CliError> {
    let mut by_label: HashMap<String, PathBuf> = HashMap::new();
    for spec in specs {
        if let Some((lbl, path)) = spec.split_once('=') {
            by_label.insert(lbl.trim().to_string(), PathBuf::from(path.trim()));
        } else {
            by_label.insert(String::new(), PathBuf::from(spec.trim()));
        }
    }

    let mut matched = HashSet::new();
    let node_count = proj.root_state.nodes.len();
    for sid_idx in 0..node_count {
        let circ_name = proj.root_state.nodes[sid_idx].circuit_name.clone();
        let Some(circ) = proj.file.circuits.get_mut(&circ_name) else {
            continue;
        };
        for comp in &mut circ.components {
            if !matches!(comp.factory.name(), "RAM" | "ROM" | "DualRAM") {
                continue;
            }
            let lbl = comp.attrs.get_str(StandardAttrs::LABEL, "").to_string();
            let (used_key, path) = if let Some(p) = by_label.get(&lbl) {
                (lbl.clone(), p.clone())
            } else if let Some(p) = by_label.get("") {
                (String::new(), p.clone())
            } else {
                continue;
            };
            let aw = comp.attrs.get_width("addrWidth", BitWidth::create(8)).width();
            let dw = comp.attrs.get_width("dataWidth", BitWidth::create(8)).width();
            let raw_text = std::fs::read_to_string(&path)?;
            let mut mem = logisim_data::MemContents::new(aw, dw, false);
            parse_hex_text(&raw_text, &mut mem)
                .map_err(|e| CliError::Message(format!("Failed parsing '{}': {e}", path.display())))?;
            comp.attrs
                .set("contents", logisim_data::AttributeValue::MemContents(mem.clone()));
            if let Some(st_mc) = comp.factory.mem_contents_mut(
                &mut comp.attrs,
                proj.root_state.nodes[sid_idx]
                    .component_states
                    .get_mut(&comp.id)
                    .map(|b| b.as_mut()),
            ) {
                *st_mc = mem;
            }
            proj.root_state.nodes[sid_idx].mark_component_dirty(comp.id);
            matched.insert(used_key);
        }
    }

    for k in by_label.keys() {
        if !matched.contains(k) {
            writeln!(err, "No memory found for --load key '{k}'")?;
            return Err(CliError::Message(format!(
                "No memory matched --load '{k}'"
            )));
        }
    }
    Ok(())
}

fn resolve_board(name_or_path: &str) -> Result<FpgaBoard, CliError> {
    let direct = Path::new(name_or_path);
    if direct.exists() {
        let xml = std::fs::read_to_string(direct)?;
        return parse_board_xml(&xml).map_err(|e| CliError::Message(e.to_string()));
    }
    let dirs = [
        PathBuf::from("boards"),
        PathBuf::from("../logisim-evolution/src/main/resources/resources/logisim/boards"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../logisim-evolution/src/main/resources/resources/logisim/boards"),
    ];
    for dir in dirs {
        for cand in [format!("{name_or_path}.xml"), name_or_path.to_string()] {
            let p = dir.join(cand);
            if p.exists() {
                let xml = std::fs::read_to_string(p)?;
                return parse_board_xml(&xml).map_err(|e| CliError::Message(e.to_string()));
            }
        }
    }
    Err(CliError::Message(format!(
        "FPGA board '{name_or_path}' XML could not be located"
    )))
}

fn save_ram(proj: &Project, dest: &Path) -> Result<bool, CliError> {
    for (sid_idx, node) in proj.root_state.nodes.iter().enumerate() {
        let Some(circ) = proj.file.circuits.get(&node.circuit_name) else {
            continue;
        };
        for comp in &circ.components {
            if !matches!(comp.factory.name(), "RAM" | "DualRAM") {
                continue;
            }
            let st_ref = node.component_states.get(&comp.id).map(|b| b.as_ref());
            if let Some(mc) = comp.factory.mem_contents(&comp.attrs, st_ref) {
                let text = save_hex_text(mc, HexFileFormat::WordsPlainV3);
                std::fs::write(dest, text)?;
                let _ = sid_idx;
                return Ok(true);
            }
        }
    }
    Ok(false)
}
