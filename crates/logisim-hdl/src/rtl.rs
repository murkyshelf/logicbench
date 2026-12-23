//! Icarus lint and simulation for trusted Verilog. A private working directory
//! isolates build products but does not sandbox code executed by vvp.

use crate::synthesis::validate_identifier;
use anyhow::{bail, ensure, Context, Result};
use std::{
    fs::{self, File},
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use tempfile::TempDir;

const TIMEOUT: Duration = Duration::from_secs(60);
const MAX_LOG: u64 = 4 * 1024 * 1024;

#[derive(PartialEq)]
enum Stage {
    Lint,
    Compile,
    Simulate,
}

pub struct RtlJob {
    dir: TempDir,
    child: Option<Child>,
    stage: Stage,
    started: Instant,
    log: File,
}

impl RtlJob {
    pub fn start(sources: &[PathBuf], top: &str, simulate: bool) -> Result<Self> {
        validate_identifier(top)?;
        ensure!(!sources.is_empty(), "Choose at least one Verilog source");
        let mut cmd = Command::new("iverilog");
        cmd.args(["-g2012", "-grelative-include", "-Wall", "-s", top]);
        if simulate {
            cmd.args(["-o", "design.vvp"]);
        } else {
            cmd.arg("-tnull");
        }
        for file in sources {
            ensure!(file.is_file(), "Invalid Verilog source: {}", file.display());
            cmd.arg(fs::canonicalize(file)?);
        }
        let dir = tempfile::tempdir()?;
        let log = File::create(dir.path().join("rtl.log"))?;
        let mut job = Self {
            dir,
            child: None,
            stage: if simulate {
                Stage::Compile
            } else {
                Stage::Lint
            },
            started: Instant::now(),
            log,
        };
        job.spawn(&mut cmd)?;
        Ok(job)
    }

    fn spawn(&mut self, cmd: &mut Command) -> Result<()> {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        self.child = Some(
            cmd.current_dir(self.dir.path())
                .stdin(Stdio::null())
                .stdout(self.log.try_clone()?)
                .stderr(self.log.try_clone()?)
                .spawn()
                .with_context(|| format!("Cannot start {}", cmd.get_program().to_string_lossy()))?,
        );
        Ok(())
    }

    /// Poll until completion. Dropping the handle cancels the current stage.
    pub fn poll(&mut self) -> Result<Option<String>> {
        let child = self.child.as_mut().context("RTL job already completed")?;
        let status = child.try_wait()?;
        if status.is_some() {
            self.child = None;
        }
        if self.log.metadata()?.len() > MAX_LOG {
            self.cancel();
            bail!("RTL output exceeded 4 MiB");
        }
        let Some(status) = status else {
            if self.started.elapsed() >= TIMEOUT {
                self.cancel();
                bail!("RTL job timed out after 60 seconds");
            }
            return Ok(None);
        };
        if status.success() && self.stage == Stage::Compile {
            self.stage = Stage::Simulate;
            self.spawn(Command::new("vvp").args(["-N", "design.vvp"]))?;
            return Ok(None);
        }
        let phase = match self.stage {
            Stage::Lint => "Verilog lint",
            Stage::Compile => "Verilog compilation",
            Stage::Simulate => "Verilog simulation",
        };
        let bytes = fs::read(self.dir.path().join("rtl.log"))?;
        let log = String::from_utf8_lossy(&bytes);
        ensure!(status.success(), "{phase} failed ({status})\n{log}");
        ensure!(
            !log.lines()
                .any(|line| line.starts_with("ERROR:") || line.starts_with("FATAL:")),
            "{phase} reported errors\n{log}"
        );
        Ok(Some(format!("{phase} completed ({status})\n{log}")))
    }

    fn cancel(&mut self) {
        if let Some(mut child) = self.child.take() {
            // Icarus may have launched a preprocessor and compiler in parallel.
            #[cfg(unix)]
            let _ = Command::new("/bin/kill")
                .args(["-KILL", "--", &format!("-{}", child.id())])
                .stderr(Stdio::null())
                .status();
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for RtlJob {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn finish(mut job: RtlJob) -> Result<String> {
        loop {
            if let Some(report) = job.poll()? {
                return Ok(report);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn lint_and_simulate_with_relative_include() -> Result<()> {
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join("value.vh"), "`define VALUE 23\n")?;
        let files = [dir.path().join("test bench.v")];
        fs::write(
            &files[0],
            "`include \"value.vh\"\nmodule tb; initial $display(\"VALUE=%0d\", `VALUE); endmodule",
        )?;
        assert!(!finish(RtlJob::start(&files, "tb", false)?)?.contains("VALUE=23"));
        assert!(finish(RtlJob::start(&files, "tb", true)?)?.contains("VALUE=23"));
        assert!(RtlJob::start(&files, "-help", true).is_err());
        fs::write(&files[0], "module tb; syntax error; endmodule")?;
        assert!(finish(RtlJob::start(&files, "tb", true)?)
            .unwrap_err()
            .to_string()
            .contains("test bench.v"));
        fs::write(
            &files[0],
            "module tb; initial $error(\"bad data\"); endmodule",
        )?;
        assert!(finish(RtlJob::start(&files, "tb", true)?)
            .unwrap_err()
            .to_string()
            .contains("bad data"));
        Ok(())
    }

    #[test]
    fn cancel_and_timeout_remove_job() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let files = [dir.path().join("tb.v")];
        fs::write(&files[0], "module tb; initial forever #1; endmodule")?;
        let mut job = RtlJob::start(&files, "tb", true)?;
        while job.stage != Stage::Simulate {
            job.poll()?;
            std::thread::sleep(Duration::from_millis(5));
        }
        job.started -= TIMEOUT;
        assert!(job.poll().unwrap_err().to_string().contains("timed out"));
        assert!(job.child.is_none());
        let running = RtlJob::start(&files, "tb", true)?;
        let work = running.dir.path().to_owned();
        drop(running);
        assert!(!work.exists());
        Ok(())
    }
}
