//! Flash the bitstream of a successful build onto its board.
//!
//! Nothing recorded in `run.json` is executed: the programmer and its arguments
//! come from the board ID. Replay never calls this module.

use crate::boards::Board;
use anyhow::{bail, ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, io::Write, path::Path, process::Command};

#[derive(serde::Deserialize)]
struct Run {
    schema_version: u32,
    status: String,
    input_sha256: BTreeMap<String, String>,
    bitstream_sha256: String,
}

/// A verified bitstream, held in memory so it cannot change before flashing.
#[derive(Debug)]
pub struct ProgramPlan {
    pub board: String,
    pub programmer: &'static str,
    pub args: &'static [&'static str],
    pub sha256: String,
    extension: &'static str,
    bitstream: Vec<u8>,
}

fn read_regular(path: &Path) -> Result<Vec<u8>> {
    let metadata = path
        .symlink_metadata()
        .with_context(|| format!("missing snapshot file {}", path.display()))?;
    ensure!(
        metadata.is_file(),
        "expected regular snapshot file at {}",
        path.display()
    );
    fs::read(path).with_context(|| format!("reading {}", path.display()))
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

impl ProgramPlan {
    /// Checks the manifest, board profile and bitstream. Touches no hardware.
    pub fn load(manifest: &Path) -> Result<Self> {
        let run: Run = serde_json::from_slice(&read_regular(manifest)?)
            .context("invalid run manifest (requires a successful version 1 build)")?;
        ensure!(
            run.schema_version == 1 && run.status == "succeeded",
            "expected successful FPGA run schema version 1"
        );
        let dir = manifest.canonicalize()?;
        let dir = dir.parent().context("invalid manifest path")?;
        let profile = dir.join("board.json");
        ensure!(
            run.input_sha256.get("board.json") == Some(&digest(&read_regular(&profile)?)),
            "board profile SHA256 mismatch"
        );
        let board = Board::lookup(profile.to_str().context("board path must be UTF-8")?)?;
        let id = board.id().to_owned();
        let (programmer, args, extension): (_, &[&str], _) = match id.as_str() {
            "icestick-hx1k" => ("iceprog", &[], "bin"),
            "ulx3s-85f" => ("openFPGALoader", &["-b", "ulx3s"], "bit"),
            other => bail!("no programmer for board '{other}'"),
        };
        let bitstream = read_regular(&dir.join(format!("bitstream.{extension}")))?;
        let sha256 = digest(&bitstream);
        ensure!(sha256 == run.bitstream_sha256, "bitstream SHA256 mismatch");
        Ok(Self {
            board: id,
            programmer,
            args,
            sha256,
            extension,
            bitstream,
        })
    }

    /// Runs `program` (normally `self.programmer` from `PATH`) on a private copy
    /// of the verified bitstream. `confirm` must be the full bitstream SHA256.
    pub fn flash(&self, program: &Path, confirm: &str) -> Result<()> {
        ensure!(
            confirm.eq_ignore_ascii_case(&self.sha256),
            "confirmation does not match bitstream SHA256 {}",
            self.sha256
        );
        let mut copy = tempfile::Builder::new()
            .suffix(&format!(".{}", self.extension))
            .tempfile()?;
        copy.write_all(&self.bitstream)?;
        copy.flush()?;
        let status = Command::new(program)
            .args(self.args)
            .arg(copy.path())
            .status()
            .with_context(|| format!("failed to run {}", program.display()))?;
        ensure!(status.success(), "{} failed: {status}", self.programmer);
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn snapshot(board: &str, ext: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let profile = match board {
            "icestick-hx1k" => include_str!("../../../boards/icestick-hx1k.json"),
            _ => include_str!("../../../boards/ulx3s-85f.json"),
        };
        fs::write(dir.path().join("board.json"), profile).unwrap();
        fs::write(dir.path().join(format!("bitstream.{ext}")), b"image").unwrap();
        let run = serde_json::json!({
            "schema_version": 1,
            "status": "succeeded",
            "input_sha256": {"board.json": digest(profile.as_bytes())},
            "bitstream_sha256": digest(b"image"),
        });
        fs::write(dir.path().join("run.json"), run.to_string()).unwrap();
        dir
    }

    /// Stands in for the programmer and records what it was given.
    fn fake(dir: &Path, exit: u8) -> std::path::PathBuf {
        let path = dir.join("programmer");
        let log = dir.join("log");
        let script = format!(
            "#!/bin/sh\necho \"$@\" > '{0}'\nfor last; do :; done\ncat \"$last\" >> '{0}'\nexit {exit}\n",
            log.display()
        );
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn flashes_only_after_exact_confirmation() {
        for (board, ext, programmer, flags) in [
            ("icestick-hx1k", "bin", "iceprog", ""),
            ("ulx3s-85f", "bit", "openFPGALoader", "-b ulx3s "),
        ] {
            let dir = snapshot(board, ext);
            let plan = ProgramPlan::load(&dir.path().join("run.json")).unwrap();
            assert_eq!(plan.programmer, programmer);
            let tool = fake(dir.path(), 0);
            assert!(plan.flash(&tool, &plan.sha256[..12]).is_err());
            assert!(!dir.path().join("log").exists());
            plan.flash(&tool, &plan.sha256).unwrap();
            let log = fs::read_to_string(dir.path().join("log")).unwrap();
            assert!(log.starts_with(flags), "{log}");
            assert!(log.ends_with("image"), "{log}");
        }
    }

    #[test]
    fn rejects_changed_files_failed_builds_and_programmer_errors() {
        let dir = snapshot("icestick-hx1k", "bin");
        let manifest = dir.path().join("run.json");
        let plan = ProgramPlan::load(&manifest).unwrap();
        assert!(plan.flash(&fake(dir.path(), 1), &plan.sha256).is_err());

        fs::write(dir.path().join("bitstream.bin"), b"other").unwrap();
        let error = ProgramPlan::load(&manifest).unwrap_err().to_string();
        assert!(error.contains("bitstream SHA256"), "{error}");

        let dir = snapshot("icestick-hx1k", "bin");
        fs::write(dir.path().join("board.json"), "{}").unwrap();
        assert!(ProgramPlan::load(&dir.path().join("run.json")).is_err());

        let dir = snapshot("icestick-hx1k", "bin");
        let manifest = dir.path().join("run.json");
        let failed = fs::read_to_string(&manifest)
            .unwrap()
            .replace("succeeded", "failed");
        fs::write(&manifest, failed).unwrap();
        assert!(ProgramPlan::load(&manifest).is_err());
    }
}
