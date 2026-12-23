use clap::Parser;
use logisim_cli::{execute_cli, CliArgs, EXIT_FAILURE};
use logisim_data::prefs::{AppPreferences, GateShape};
use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--spice-worker")) {
        let Some(dir) = args.next() else {
            return ExitCode::FAILURE;
        };
        return match logisim_gui::run_spice_worker(std::path::Path::new(&dir)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    let args = CliArgs::parse();

    if args.is_headless() {
        let mut stdout = std::io::stdout().lock();
        let mut stderr = std::io::stderr().lock();
        let code = match execute_cli(&args, &mut stdout, &mut stderr) {
            Ok(c) => c,
            Err(e) => {
                let _ = writeln!(stderr, "Error: {e}");
                EXIT_FAILURE
            }
        };
        let _ = stdout.flush();
        let _ = stderr.flush();
        return ExitCode::from(code as u8);
    }

    let mut prefs = AppPreferences::load_or_default();
    if args.clear_prefs {
        prefs.clear();
    }
    if let Some(ref g) = args.gates {
        prefs.gate_shape = match g.to_ascii_lowercase().as_str() {
            "classic" | "iec" | "rectangular" => GateShape::Rectangular,
            _ => GateShape::Shaped,
        };
    }
    if let Some(ref geom) = args.geometry {
        if let Some((w, h)) = geom.split_once(['x', 'X']) {
            if let (Ok(wi), Ok(hi)) = (w.trim().parse::<u32>(), h.trim().parse::<u32>()) {
                prefs.window_width = wi.clamp(640, 4096);
                prefs.window_height = hi.clamp(480, 4096);
            }
        }
    }

    if let Err(e) = logisim_gui::launch_gui(args.files, prefs) {
        eprintln!("Failed to launch Logisim GUI: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
