//! Nonblocking staged FPGA build flow (`yosys` -> router -> packer).

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::boards::ROUTE_SEED;
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StageKind {
    Synth,
    Route,
    Pack,
    Done,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StageStatus {
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl StageStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

struct StageRecord {
    name: &'static str,
    command: String,
    args: Vec<String>,
    status: StageStatus,
    exit_code: Option<i32>,
    stdout_log: String,
    stderr_log: String,
}

impl StageRecord {
    fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "command": self.command,
            "args": self.args,
            "status": self.status.as_str(),
            "exit_code": self.exit_code,
            "logs": {
                "stdout": self.stdout_log,
                "stderr": self.stderr_log,
            }
        })
    }
}

type Strings = BTreeMap<String, String>;

fn sha256(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

// This is a data-only view. Never pass recorded commands, arguments or scripts
// to a shell or subprocess, even after checking the snapshot digests.
#[derive(serde::Deserialize)]
struct Replay {
    schema_version: u32,
    status: String,
    board_profile: String,
    top: String,
    frequency_mhz: u32,
    seed: u32,
    source_circuit: Option<String>,
    sources: Vec<String>,
    snapshot_sha256: String,
    input_sha256: Strings,
    tool_versions: Strings,
    bitstream: String,
    bitstream_sha256: String,
}

fn snapshot_sha256(
    top: &str,
    freq: u32,
    circuit: Option<&str>,
    sources: &[String],
    hashes: &Strings,
) -> Result<String> {
    let settings = (top, freq, ROUTE_SEED, circuit, sources, hashes);
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&settings)?)
    ))
}

fn check_file(path: &Path) -> Result<()> {
    let metadata = path
        .symlink_metadata()
        .with_context(|| format!("missing snapshot file {}", path.display()))?;
    ensure!(
        metadata.is_file(),
        "expected regular snapshot file at {}",
        path.display()
    );
    Ok(())
}

fn inputs(dir: &Path, sources: &[String]) -> Result<Strings> {
    let mut hashes = BTreeMap::new();
    for name in sources.iter().map(String::as_str).chain(["board.json"]) {
        let path = dir.join(name);
        check_file(&path)?;
        hashes.insert(name.to_owned(), sha256(&path)?);
    }
    Ok(hashes)
}

/// Nonblocking handle to a staged FPGA synthesis, place-and-route, and packing build.
///
/// Each stage runs inside `out` with stdout and stderr redirected to log files,
/// and build metadata is recorded in `run.json`. Dropping the job cancels and
/// reaps any currently running child process.
pub struct BuildJob {
    board_name: String,
    board: crate::boards::Board,
    top: String,
    out: PathBuf,
    freq: u32,
    copied_sources: Vec<String>,
    source_circuit: Option<String>,
    stage: StageKind,
    child: Option<Child>,
    stages: Vec<StageRecord>,
    overall_status: &'static str,
    error_message: Option<String>,
    timing_report: Option<String>,
    source_locations: Vec<String>,
    bitstream_file: Option<String>,
    input_sha256: Strings,
    bitstream_sha256: Option<String>,
    expected_bitstream: Option<String>,
    tool_versions: Strings,
    probe: Option<std::thread::JoinHandle<Strings>>,
}

impl BuildJob {
    /// Validates inputs, prepares a fresh output directory, copies sources as
    /// `0.v`, `1.v`, ..., and spawns the initial Yosys synthesis stage.
    pub fn start(
        board: &str,
        top: &str,
        out: &Path,
        sources: &[PathBuf],
        freq_mhz: Option<u32>,
    ) -> Result<Self> {
        Self::start_run(
            board,
            top,
            out,
            sources,
            freq_mhz,
            None,
            BTreeMap::new(),
            None,
        )
    }

    /// Synthesize the selected circuit and its dependencies, optionally with an
    /// external board wrapper. The generic export shell is not part of the build.
    pub fn start_project(
        board: &str,
        top: &str,
        out: &Path,
        sources: &[PathBuf],
        freq_mhz: Option<u32>,
        project: &logisim_core::project::ProjectFile,
        circuit: &str,
    ) -> Result<Self> {
        crate::synthesis::validate_identifier(circuit)?;
        let mut generated = crate::generate_circuit_hdl(
            project,
            circuit,
            logisim_data::HdlLanguage::Verilog,
            None,
            false,
        );
        for issue in generated.drc_issues {
            if issue.severity != crate::DrcSeverity::Warning {
                bail!(
                    "HDL generation failed in '{}': {}",
                    issue.circuit_name,
                    issue.message
                );
            }
        }
        generated.files.remove("toplevel/logisimTopLevelShell.v");
        if !generated
            .files
            .contains_key(&format!("circuit/{circuit}.v"))
        {
            bail!("missing Verilog for circuit '{circuit}'");
        }
        if sources.is_empty() && circuit != top {
            bail!("top '{top}' requires a wrapper for source circuit '{circuit}'");
        }
        for (path, contents) in &generated.files {
            let module = path
                .strip_prefix("circuit/")
                .and_then(|s| s.strip_suffix(".v"))
                .with_context(|| format!("invalid generated source path '{path}'"))?;
            crate::synthesis::validate_identifier(module)?;
            if contents.trim().is_empty() {
                bail!("empty generated Verilog for '{module}'");
            }
        }
        Self::start_run(
            board,
            top,
            out,
            sources,
            freq_mhz,
            Some(circuit),
            generated.files,
            None,
        )
    }

    /// Rebuild a trusted Verilog snapshot. Hashes detect drift, not authorship.
    pub fn replay(manifest: &Path, out: &Path) -> Result<Self> {
        check_file(manifest)?;
        let manifest = manifest.canonicalize()?;
        let dir = manifest.parent().context("invalid manifest path")?;
        let destination = std::path::absolute(out)?;
        for ancestor in destination.ancestors() {
            if ancestor.try_exists()? {
                ensure!(
                    !ancestor.canonicalize()?.starts_with(dir),
                    "replay output must be outside the original snapshot"
                );
                break;
            }
            ensure!(ancestor.file_name().is_some(), "invalid replay destination");
        }
        let run: Replay = serde_json::from_slice(&fs::read(&manifest)?)
            .context("invalid FPGA replay manifest (requires a successful version 1 build)")?;
        ensure!(
            run.schema_version == 1 && run.status == "succeeded",
            "expected successful FPGA run schema version 1"
        );
        ensure!(
            run.seed == ROUTE_SEED && run.board_profile == "board.json",
            "unsupported seed or board profile path"
        );
        ensure!(
            run.bitstream_sha256.len() == 64
                && run.bitstream_sha256.bytes().all(|c| c.is_ascii_hexdigit()),
            "invalid bitstream SHA256"
        );
        let mut sources = Vec::new();
        let mut generated = BTreeMap::new();
        for name in &run.sources {
            if let Some(module) = name
                .strip_prefix("circuit/")
                .and_then(|p| p.strip_suffix(".v"))
            {
                crate::synthesis::validate_identifier(module)?;
                ensure!(
                    dir.join("circuit").symlink_metadata()?.is_dir(),
                    "invalid circuit snapshot directory"
                );
                ensure!(
                    sources.is_empty() && generated.last_key_value().is_none_or(|(k, _)| k < name),
                    "invalid generated source order"
                );
                check_file(&dir.join(name))?;
                generated.insert(name.clone(), fs::read_to_string(dir.join(name))?);
            } else {
                ensure!(
                    name == &format!("{}.v", sources.len()),
                    "invalid replay source path {name}"
                );
                sources.push(dir.join(name));
            }
        }
        if let Some(circuit) = &run.source_circuit {
            crate::synthesis::validate_identifier(circuit)?;
            ensure!(
                generated.contains_key(&format!("circuit/{circuit}.v")),
                "missing source circuit"
            );
        } else {
            ensure!(generated.is_empty(), "generated source without circuit");
        }
        ensure!(
            inputs(dir, &run.sources)? == run.input_sha256,
            "snapshot input SHA256 mismatch"
        );
        ensure!(
            run.snapshot_sha256
                == snapshot_sha256(
                    &run.top,
                    run.frequency_mhz,
                    run.source_circuit.as_deref(),
                    &run.sources,
                    &run.input_sha256
                )?,
            "snapshot settings SHA256 mismatch"
        );
        let profile = dir.join("board.json");
        let board = profile.to_str().context("board path must be UTF-8")?;
        Self::start_run(
            board,
            &run.top,
            out,
            &sources,
            Some(run.frequency_mhz),
            run.source_circuit.as_deref(),
            generated,
            Some(&run),
        )
    }

    fn start_run(
        board: &str,
        top: &str,
        out: &Path,
        sources: &[PathBuf],
        freq_mhz: Option<u32>,
        source_circuit: Option<&str>,
        generated: BTreeMap<String, String>,
        replay: Option<&Replay>,
    ) -> Result<Self> {
        crate::synthesis::validate_identifier(top)?;
        let board_info = crate::boards::Board::lookup(board)?;
        let freq = freq_mhz.unwrap_or(board_info.frequency);
        if freq == 0 {
            bail!("target frequency must be greater than 0 MHz");
        }
        if sources.is_empty() && generated.is_empty() {
            bail!("at least one Verilog source file is required");
        }
        for src in sources {
            if !src.is_file() {
                bail!(
                    "Verilog source '{}' does not exist or is not a regular file",
                    src.display()
                );
            }
        }
        let mut tool_versions = Strings::new();
        if let Some(run) = replay {
            ensure!(
                run.bitstream == format!("bitstream.{}", board_info.extension),
                "invalid replay bitstream name"
            );
            tool_versions = crate::toolcheck::versions(&board_info);
            ensure!(
                tool_versions == run.tool_versions
                    && !tool_versions.values().any(|v| v == "unavailable"),
                "FPGA tool version mismatch or unavailable tool"
            );
        }
        if out.symlink_metadata().is_ok() {
            bail!("output directory '{}' already exists", out.display());
        }

        if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).with_context(|| {
                format!("failed to create parent directory for '{}'", out.display())
            })?;
        }
        fs::create_dir(out)
            .with_context(|| format!("failed to create output directory '{}'", out.display()))?;

        board_info.write_profile(&out.join("board.json"))?;
        let mut copied_sources = Vec::with_capacity(sources.len() + generated.len());
        if !generated.is_empty() {
            fs::create_dir(out.join("circuit"))?;
            for (path, contents) in generated {
                File::create_new(out.join(&path))?.write_all(contents.as_bytes())?;
                copied_sources.push(path);
            }
        }
        for (idx, src) in sources.iter().enumerate() {
            let name = format!("{idx}.v");
            let dest = out.join(&name);
            fs::copy(src, &dest).with_context(|| {
                format!(
                    "failed to copy Verilog source '{}' to '{}'",
                    src.display(),
                    dest.display()
                )
            })?;
            copied_sources.push(name);
        }

        let input_sha256 = inputs(out, &copied_sources)?;
        if let Some(run) = replay {
            ensure!(
                input_sha256 == run.input_sha256,
                "snapshot input SHA256 changed during replay"
            );
        }
        let synth_script = build_synth_script(&copied_sources, board_info.synth, top);
        fs::write(out.join("synth.ys"), synth_script)
            .context("failed to write Yosys synthesis script")?;

        let probe = if replay.is_none() {
            let board = board_info.clone();
            Some(std::thread::Builder::new().spawn(move || crate::toolcheck::versions(&board))?)
        } else {
            None
        };
        let mut job = Self {
            input_sha256,
            bitstream_sha256: None,
            expected_bitstream: replay.map(|r| r.bitstream_sha256.clone()),
            tool_versions,
            probe,
            board_name: board.to_string(),
            board: board_info,
            top: top.to_string(),
            out: out.to_path_buf(),
            freq,
            copied_sources,
            source_circuit: source_circuit.map(str::to_owned),
            stage: StageKind::Synth,
            child: None,
            stages: Vec::new(),
            overall_status: "running",
            error_message: None,
            timing_report: None,
            source_locations: Vec::new(),
            bitstream_file: None,
        };

        let synth_args = vec!["-s".to_string(), "synth.ys".to_string()];
        if let Err(err) = job.spawn_stage("synth", "yosys", synth_args) {
            let _ = job.record_failure(&format!("{err:#}"));
            return Err(err);
        }

        Ok(job)
    }

    /// Snapshot-relative source lines for the routed critical path, when available.
    pub fn source_locations(&self) -> &[String] {
        &self.source_locations
    }

    /// Polls the active build stage without blocking and advances through
    /// synthesis, constraints generation, routing, timing checks, and packing.
    pub fn poll(&mut self) -> Result<Option<String>> {
        if self.child.is_none() {
            bail!("build job has already completed");
        }
        let result = self.advance();
        if let Err(err) = &result {
            if let Err(write_err) = self.record_failure(&format!("{err:#}")) {
                return result.context(format!("could not record build failure: {write_err:#}"));
            }
        }
        result
    }

    fn advance(&mut self) -> Result<Option<String>> {
        if let Some(probe) = &self.probe {
            if !probe.is_finished() {
                return Ok(None);
            }
            self.tool_versions = self
                .probe
                .take()
                .unwrap()
                .join()
                .map_err(|_| anyhow::anyhow!("FPGA tool version probe failed"))?;
        }
        let child = self.child.as_mut().context("no active build stage")?;

        let status = match child
            .try_wait()
            .context("failed to poll build subprocess")?
        {
            None => return Ok(None),
            Some(status) => status,
        };

        self.child = None;
        let current_stage = self.stage;
        let stage_name = self.stages.last().map_or("unknown", |r| r.name);

        if let Some(record) = self.stages.last_mut() {
            record.exit_code = status.code();
            record.status = if status.success() {
                StageStatus::Succeeded
            } else {
                StageStatus::Failed
            };
        }

        if current_stage == StageKind::Route {
            let assessment = crate::reports::assess(&self.out, self.freq);
            let verdict = match assessment {
                Ok((mut summary, verdict)) => {
                    // Source attribution is optional and cannot change the timing verdict.
                    self.source_locations = crate::reports::source_locations(
                        &self.out,
                        &self.top,
                        &self.copied_sources,
                        self.freq,
                    )
                    .unwrap_or_default();
                    if !self.source_locations.is_empty() {
                        summary.push_str("\nSources: ");
                        summary.push_str(&self.source_locations.join(", "));
                    }
                    self.timing_report = Some(summary);
                    verdict
                }
                Err(err) => Err(err),
            };
            let summary = self.timing_report.as_deref().unwrap_or("");
            if !status.success() {
                let log = self.read_last_stage_log().unwrap_or_default();
                let reason = verdict.err().map(|e| format!("{e:#}")).unwrap_or_default();
                bail!("route stage failed ({status}): {reason}\n{summary}\n{log}");
            }
            if let Err(err) = verdict {
                bail!("timing check failed before packing: {err:#}\n{summary}");
            }
        }
        if !status.success() {
            let log = self.read_last_stage_log().unwrap_or_default();
            let err_msg = if log.is_empty() {
                format!("{stage_name} stage failed ({status})")
            } else {
                format!("{stage_name} stage failed ({status}):\n{log}")
            };
            bail!("{err_msg}");
        }

        match current_stage {
            StageKind::Synth => {
                self.board
                    .write_constraints(&self.out, &self.top)
                    .context("failed to write FPGA constraints after synthesis")?;
                self.stage = StageKind::Route;
                self.spawn_stage("route", self.board.router, self.board.route_args(self.freq))?;
                Ok(None)
            }
            StageKind::Route => {
                for (tool, version) in &self.tool_versions {
                    ensure!(
                        version != "unavailable",
                        "FPGA tool unavailable or version probe failed: {tool}"
                    );
                }
                self.stage = StageKind::Pack;
                self.spawn_stage(
                    "pack",
                    self.board.packer,
                    vec!["routed.config".into(), "pending.bin".into()],
                )?;
                Ok(None)
            }
            StageKind::Pack => {
                let pending_path = self.out.join("pending.bin");
                let meta = pending_path
                    .symlink_metadata()
                    .context("packer did not produce pending.bin")?;
                if !meta.is_file() || meta.len() == 0 {
                    bail!("packer produced an empty or invalid bitstream");
                }
                ensure!(
                    inputs(&self.out, &self.copied_sources)? == self.input_sha256,
                    "FPGA inputs changed during build"
                );
                let digest = sha256(&pending_path)?;
                if let Some(expected) = &self.expected_bitstream {
                    ensure!(
                        &digest == expected,
                        "replay bitstream SHA256 mismatch: expected {expected}, got {digest}"
                    );
                }
                self.bitstream_sha256 = Some(digest);
                let final_name = format!("bitstream.{}", self.board.extension);
                let final_path = self.out.join(&final_name);
                // Publish the successful manifest last so readers never see a
                // successful run without its bitstream.
                fs::rename(&pending_path, &final_path).context("failed to publish bitstream")?;
                self.overall_status = "succeeded";
                self.bitstream_file = Some(final_name);
                if let Err(err) = self.write_run_json() {
                    fs::remove_file(&final_path)
                        .with_context(|| format!("failed to roll back bitstream after {err:#}"))?;
                    return Err(err);
                }
                self.stage = StageKind::Done;
                let timing = self.timing_report.as_deref().unwrap_or("");
                if timing.is_empty() {
                    Ok(Some(format!("Bitstream: {}", final_path.display())))
                } else {
                    Ok(Some(format!(
                        "Bitstream: {}\nTiming:\n{}",
                        final_path.display(),
                        timing
                    )))
                }
            }
            StageKind::Done | StageKind::Failed => {
                bail!("build job has already completed");
            }
        }
    }

    fn spawn_stage(
        &mut self,
        stage_name: &'static str,
        program: &str,
        args: Vec<String>,
    ) -> Result<()> {
        let stdout_log = format!("{stage_name}.stdout.log");
        let stderr_log = format!("{stage_name}.stderr.log");
        self.stages.push(StageRecord {
            name: stage_name,
            command: program.to_string(),
            args: args.clone(),
            status: StageStatus::Running,
            exit_code: None,
            stdout_log: stdout_log.clone(),
            stderr_log: stderr_log.clone(),
        });

        let stdout_file = File::create(self.out.join(&stdout_log))
            .with_context(|| format!("failed to create log file '{stdout_log}'"))?;
        let stderr_file = File::create(self.out.join(&stderr_log))
            .with_context(|| format!("failed to create log file '{stderr_log}'"))?;

        let mut command = Command::new(program);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let child = command
            .args(&args)
            .current_dir(&self.out)
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout_file))
            .stderr(Stdio::from(stderr_file))
            .spawn()
            .with_context(|| format!("failed to spawn {program} subprocess"))?;

        self.child = Some(child);
        self.write_run_json()
    }

    fn record_failure(&mut self, msg: &str) -> Result<()> {
        if let Some(child) = self.child.take() {
            stop_stage(child);
        }
        if self.stage == StageKind::Pack {
            let _ = fs::remove_file(self.out.join("pending.bin"));
        }
        self.bitstream_file = None;
        self.bitstream_sha256 = None;
        self.stage = StageKind::Failed;
        self.overall_status = "failed";
        self.error_message = Some(msg.to_string());
        if let Some(last) = self.stages.last_mut() {
            last.status = StageStatus::Failed;
        }
        self.write_run_json()
    }

    fn read_last_stage_log(&self) -> Result<String> {
        let Some(record) = self.stages.last() else {
            return Ok(String::new());
        };
        let stdout = fs::read_to_string(self.out.join(&record.stdout_log)).unwrap_or_default();
        let stderr = fs::read_to_string(self.out.join(&record.stderr_log)).unwrap_or_default();
        if stderr.trim().is_empty() {
            Ok(stdout)
        } else if stdout.trim().is_empty() {
            Ok(stderr)
        } else {
            Ok(format!("{stdout}\n{stderr}"))
        }
    }

    fn write_run_json(&self) -> Result<()> {
        let stages_json: Vec<Value> = self.stages.iter().map(StageRecord::to_json).collect();
        let mut payload = json!({
            "schema_version": 1,
            "seed": ROUTE_SEED,
            "snapshot_sha256": snapshot_sha256(&self.top, self.freq, self.source_circuit.as_deref(), &self.copied_sources, &self.input_sha256)?,
            "input_sha256": self.input_sha256,
            "bitstream_sha256": self.bitstream_sha256,
            "tool_versions": self.tool_versions,
            "board": self.board_name,
            "board_profile": "board.json",
            "top": self.top,
            "frequency_mhz": self.freq,
            "sources": self.copied_sources,
            "status": self.overall_status,
            "error": self.error_message,
            "bitstream": self.bitstream_file,
            "timing": self.timing_report,
            "source_locations": self.source_locations,
            "stages": stages_json,
        });
        if let Some(circuit) = &self.source_circuit {
            payload["source_circuit"] = json!(circuit);
        }
        let mut tmp =
            tempfile::NamedTempFile::new_in(&self.out).context("creating temporary run.json")?;
        serde_json::to_writer_pretty(&mut tmp, &payload).context("writing run.json")?;
        tmp.persist(self.out.join("run.json"))
            .context("publishing run.json")?;
        Ok(())
    }
}

// Yosys can start ABC and other workers in the same process group.
fn stop_stage(mut child: Child) {
    #[cfg(unix)]
    let _ = Command::new("/bin/kill")
        .args(["-KILL", "--", &format!("-{}", child.id())])
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();
}

impl Drop for BuildJob {
    fn drop(&mut self) {
        if let Some(child) = self.child.take() {
            stop_stage(child);
            if let Some(last) = self.stages.last_mut() {
                if last.status == StageStatus::Running {
                    last.status = StageStatus::Cancelled;
                }
            }
            if self.stage == StageKind::Pack {
                let _ = fs::remove_file(self.out.join("pending.bin"));
            }
            self.stage = StageKind::Failed;
            self.overall_status = "cancelled";
            let _ = self.write_run_json();
        }
    }
}

fn build_synth_script(sources: &[String], synth_cmd: &str, top: &str) -> String {
    let mut script = String::new();
    for src in sources {
        script.push_str(&format!("read_verilog {src}\n"));
    }
    script.push_str(&format!("{synth_cmd} -top {top} -json design.json\n"));
    script
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_rejects_invalid_inputs_without_creating_output() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().join("snapshot");
        fs::create_dir(&dir)?;
        let manifest = dir.join("run.json");
        let out = tmp.path().join("new");
        let sources = vec!["0.v".to_string()];
        fs::write(dir.join("0.v"), b"module top; endmodule")?;
        fs::write(dir.join("board.json"), b"{}")?;
        let hashes = inputs(&dir, &sources)?;
        let snapshot = json!({
            "schema_version": 1, "status": "succeeded", "top":"top", "frequency_mhz":12,
            "seed":ROUTE_SEED, "board_profile":"board.json", "bitstream":"bitstream.bin",
            "bitstream_sha256":"a".repeat(64), "input_sha256":hashes, "sources":sources,
            "tool_versions":{}, "snapshot_sha256":snapshot_sha256("top", 12, None, &sources, &hashes)?
        });
        let reject = |run: &Value, msg: &str| -> Result<()> {
            fs::write(&manifest, serde_json::to_vec(run)?)?;
            let err = BuildJob::replay(&manifest, &out).err().expect("rejected");
            assert!(err.to_string().contains(msg), "{err:#}");
            assert!(!out.exists());
            Ok(())
        };
        for (field, value, message) in [
            ("status", json!("failed"), "successful"),
            ("frequency_mhz", json!(13), "settings SHA256"),
            ("top", json!("new_top"), "settings SHA256"),
            ("seed", json!(2), "seed"),
            ("sources", json!(["../escape.v"]), "source path"),
        ] {
            let mut invalid = snapshot.clone();
            invalid[field] = value;
            reject(&invalid, message)?;
        }
        assert!(BuildJob::replay(&manifest, &dir.join("new"))
            .err()
            .unwrap()
            .to_string()
            .contains("outside"));
        fs::write(dir.join("0.v"), b"changed")?;
        reject(&snapshot, "input SHA256")?;
        #[cfg(unix)]
        {
            fs::rename(dir.join("0.v"), dir.join("redirect"))?;
            std::os::unix::fs::symlink("redirect", dir.join("0.v"))?;
            reject(&snapshot, "regular snapshot file")?;
        }
        Ok(())
    }

    #[test]
    fn project_build_validates_before_creation_and_keeps_generated_names() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let out = dir.path().join("run");
        let project = logisim_core::project::ProjectFile::new("logic_block");
        let start = |circuit| {
            BuildJob::start_project("icestick-hx1k", circuit, &out, &[], None, &project, circuit)
        };
        for invalid in ["../escape", "missing"] {
            assert!(start(invalid).is_err());
            assert!(!out.exists());
        }
        drop(start("logic_block")?);
        let run: Value = serde_json::from_slice(&fs::read(out.join("run.json"))?)?;
        assert_eq!(run["source_circuit"], "logic_block");
        assert_eq!(run["sources"], json!(["circuit/logic_block.v"]));
        let path = out.join("circuit/logic_block.v");
        let source = fs::read_to_string(&path)?;
        assert!(source.contains("module logic_block("));
        assert!(start("logic_block").is_err());
        assert_eq!(source, fs::read_to_string(path)?);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_stops_delayed_stage_workers() -> Result<()> {
        use std::time::Duration;
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("top.v");
        fs::write(&source, "module top(); endmodule")?;
        let out = dir.path().join("run");
        let mut job = BuildJob::start("icestick-hx1k", "top", &out, &[source], None)?;
        stop_stage(job.child.take().unwrap());
        job.spawn_stage(
            "worker",
            "/bin/sh",
            vec![
                "-c".into(),
                "(touch ready; sleep 0.3; touch late) & wait".into(),
            ],
        )?;
        for _ in 0..200 {
            if out.join("ready").exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(out.join("ready").exists());
        drop(job);
        std::thread::sleep(Duration::from_millis(500));
        assert!(!out.join("late").exists());
        Ok(())
    }

    #[test]
    fn drop_records_cancellation_without_publishing_a_bitstream() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("top.v");
        fs::write(
            &source,
            "module top(input clki,output led1); assign led1=clki; endmodule",
        )?;
        let out = dir.path().join("run");
        let job = BuildJob::start("icestick-hx1k", "top", &out, &[source], None)?;
        drop(job);
        let run: Value = serde_json::from_slice(&fs::read(out.join("run.json"))?)?;
        assert_eq!(run["board_profile"], "board.json");
        let profile: Value = serde_json::from_slice(&fs::read(out.join("board.json"))?)?;
        assert_eq!(profile["board"], "icestick-hx1k");
        assert_eq!(run["status"], "cancelled");
        assert_eq!(run["stages"][0]["status"], "cancelled");
        assert!(run["bitstream"].is_null());
        assert!(!out.join("bitstream.bin").exists());
        Ok(())
    }
}
