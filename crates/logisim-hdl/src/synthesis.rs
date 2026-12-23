//! Nonblocking Yosys synthesis subprocess for Verilog HDL sources.

use std::fs::{self, File};
use std::path::Path;
use std::process::{Child, Command, Stdio};

use anyhow::{bail, Context, Result};
use tempfile::TempDir;

/// Nonblocking handle to a running Yosys synthesis subprocess.
///
/// The subprocess runs inside an isolated temporary directory and never
/// modifies user files. Dropping the job cancels and reaps the child process
/// if it is still running.
pub struct SynthesisJob {
    workspace: TempDir,
    child: Option<Child>,
    top: String,
}

impl SynthesisJob {
    /// Starts a nonblocking Yosys synthesis job for a Verilog HDL string or file path.
    ///
    /// If `source` points to an existing regular file, its contents are copied into
    /// an isolated temporary workspace; otherwise `source` is treated as inline
    /// Verilog HDL code.
    pub fn start(source: &str, top: &str) -> Result<Self> {
        validate_identifier(top)?;
        if source.trim().is_empty() {
            bail!("Verilog source must not be empty");
        }

        let workspace = TempDir::new().context("failed to create temporary synthesis workspace")?;
        let input_path = workspace.path().join("input.v");

        if is_existing_file(source) {
            fs::copy(source, &input_path).with_context(|| {
                format!("failed to copy Verilog file '{source}' into workspace")
            })?;
        } else {
            fs::write(&input_path, source)
                .context("failed to write Verilog source into temporary workspace")?;
        }

        let script_path = workspace.path().join("synth.ys");
        let script = format!("read_verilog input.v\nsynth -top {top}\nstat\n");
        fs::write(&script_path, script).context("failed to write Yosys script")?;

        let stdout_file = File::create(workspace.path().join("stdout.log"))
            .context("failed to create stdout log file")?;
        let stderr_file = File::create(workspace.path().join("stderr.log"))
            .context("failed to create stderr log file")?;

        let child = Command::new("yosys")
            .arg("-s")
            .arg(&script_path)
            .current_dir(workspace.path())
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout_file))
            .stderr(Stdio::from(stderr_file))
            .spawn()
            .context("failed to spawn yosys subprocess")?;

        Ok(Self {
            workspace,
            child: Some(child),
            top: top.to_string(),
        })
    }

    /// Polls the synthesis subprocess without blocking.
    ///
    /// Returns `Ok(None)` while Yosys is still running, or `Ok(Some(report))`
    /// containing formatted stats, warnings, and the full log upon success.
    pub fn poll(&mut self) -> Result<Option<String>> {
        let Some(child) = self.child.as_mut() else {
            bail!("synthesis job has already completed");
        };

        match child
            .try_wait()
            .context("failed to poll yosys subprocess")?
        {
            None => Ok(None),
            Some(status) => {
                self.child = None;
                let log = self.read_combined_log()?;
                if !status.success() {
                    bail!("yosys synthesis failed ({status}):\n{log}");
                }
                Ok(Some(format_report(&self.top, &log)))
            }
        }
    }

    fn read_combined_log(&self) -> Result<String> {
        let stdout = fs::read_to_string(self.workspace.path().join("stdout.log"))
            .context("failed to read yosys stdout log")?;
        let stderr = fs::read_to_string(self.workspace.path().join("stderr.log"))
            .context("failed to read yosys stderr log")?;

        if stderr.trim().is_empty() {
            Ok(stdout)
        } else if stdout.trim().is_empty() {
            Ok(stderr)
        } else {
            Ok(format!("{stdout}\n{stderr}"))
        }
    }
}

impl Drop for SynthesisJob {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Validates a Verilog top-module identifier to prevent script or argument injection.
pub(crate) fn validate_identifier(ident: &str) -> Result<()> {
    let mut chars = ident.chars();
    let Some(first) = chars.next() else {
        bail!("identifier must not be empty");
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        bail!("invalid Verilog identifier '{ident}': must start with an ASCII letter or '_'");
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$') {
        bail!("invalid Verilog identifier '{ident}': contains disallowed characters");
    }
    Ok(())
}

fn is_existing_file(source: &str) -> bool {
    !source.contains('\n')
        && !source.contains('\r')
        && !source.contains('\0')
        && Path::new(source).is_file()
}

fn format_report(top: &str, log: &str) -> String {
    let stats = extract_stats(top, log);
    let warnings = extract_warnings(log);

    let stats_section = if stats.is_empty() {
        "(no statistics reported)".to_string()
    } else {
        stats
    };
    let warnings_section = if warnings.is_empty() {
        "None".to_string()
    } else {
        warnings.join("\n")
    };

    format!("Stats:\n{stats_section}\n\nWarnings:\n{warnings_section}\n\nLog:\n{log}")
}

fn extract_stats(top: &str, log: &str) -> String {
    let header = format!("=== {top} ===");
    let lines: Vec<&str> = log.lines().collect();

    let Some(start_idx) = lines.iter().rposition(|line| line.contains(&header)) else {
        return String::new();
    };

    let mut collected = Vec::new();
    for line in &lines[start_idx..] {
        let trimmed = line.trim();
        if line.starts_with("End of script.") || (trimmed.is_empty() && collected.len() > 1) {
            break;
        }
        if !trimmed.is_empty() {
            collected.push(*line);
        }
    }
    collected.join("\n")
}

fn extract_warnings(log: &str) -> Vec<&str> {
    log.lines()
        .map(str::trim)
        .filter(|line| line.starts_with("Warning:") || line.starts_with("WARNING:"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::time::{Duration, Instant};

    fn wait_for_job(job: &mut SynthesisJob) -> Result<String> {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            if let Some(output) = job.poll()? {
                return Ok(output);
            }
            if Instant::now() >= deadline {
                bail!("timed out waiting for yosys synthesis");
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn validates_identifiers() {
        assert!(validate_identifier("top").is_ok());
        assert!(validate_identifier("_alu_0$").is_ok());

        assert!(validate_identifier("").is_err());
        assert!(validate_identifier("1top").is_err());
        assert!(validate_identifier("top; exit").is_err());
        assert!(validate_identifier("top\nstat").is_err());
        assert!(validate_identifier("a/b").is_err());
    }

    #[test]
    fn synthesizes_inline_verilog() {
        let verilog = r#"
module top(input wire a, input wire b, output wire y);
    assign y = a & b;
endmodule
"#;
        let mut job = SynthesisJob::start(verilog, "top").expect("failed to start yosys");
        let report = wait_for_job(&mut job).expect("synthesis failed");

        assert!(report.contains("Stats:"));
        assert!(report.contains("=== top ==="));
        assert!(report
            .split("Warnings:")
            .next()
            .unwrap()
            .contains("Number of cells:"));
        assert!(report.contains("Warnings:"));
        assert!(report.contains("Log:"));
    }

    #[test]
    fn synthesizes_verilog_file_without_modifying_it() {
        let user_dir = TempDir::new().expect("create user temp dir");
        let user_file = user_dir.path().join("adder.v");
        let content = "module adder(input wire a, input wire b, output wire s);\n    assign s = a ^ b;\nendmodule\n";
        fs::write(&user_file, content).expect("write user verilog file");

        let mut job =
            SynthesisJob::start(user_file.to_str().expect("utf8 path"), "adder").expect("start");
        let report = wait_for_job(&mut job).expect("synthesis failed");

        assert!(report.contains("=== adder ==="));
        assert_eq!(fs::read_to_string(&user_file).expect("read back"), content);
        let entries: Vec<_> = fs::read_dir(user_dir.path())
            .expect("read user dir")
            .collect();
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn fails_on_missing_top_module() {
        let verilog = "module other(input wire a, output wire y); assign y = a; endmodule\n";
        let mut job = SynthesisJob::start(verilog, "nonexistent").expect("start");
        assert!(wait_for_job(&mut job).is_err());
    }

    #[test]
    fn drop_cancels_and_reaps_running_job() {
        let verilog = "module top(input wire a, output wire y); assign y = ~a; endmodule\n";
        let job = SynthesisJob::start(verilog, "top").expect("start");
        drop(job);
    }
}
