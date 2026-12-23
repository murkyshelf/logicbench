//! FPGA toolchain availability and version inspection.

use crate::boards::Board;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{bail, Result};

/// Probes `yosys`, the board router, and the board packer for availability.
pub fn inspect(board: &str) -> Result<String> {
    inspect_with_path(board, std::env::var_os("PATH").as_deref())
}

fn inspect_with_path(board: &str, path_var: Option<&OsStr>) -> Result<String> {
    let cfg = Board::lookup(board)?;
    let (mut lines, mut missing) = (Vec::new(), Vec::new());
    for (tool, flag) in tools(&cfg) {
        match probe_tool(tool, flag, path_var) {
            Some((exe, version)) => lines.push(format!("{tool}: {} — {version}", exe.display())),
            None => missing.push(tool),
        }
    }
    if !missing.is_empty() {
        bail!(
            "missing FPGA toolchain tools for '{board}': {}",
            missing.join(", ")
        );
    }
    Ok(lines.join("\n"))
}

pub(crate) fn versions(board: &Board) -> BTreeMap<String, String> {
    versions_with_path(board, std::env::var_os("PATH").as_deref())
}

fn versions_with_path(board: &Board, path: Option<&OsStr>) -> BTreeMap<String, String> {
    tools(board)
        .into_iter()
        .map(|(name, flag)| {
            let version = probe_tool(name, flag, path)
                .map(|(_, v)| v)
                .unwrap_or_else(|| "unavailable".into());
            (name.to_owned(), version)
        })
        .collect()
}

fn tools(cfg: &Board) -> [(&'static str, &'static str); 3] {
    let packer_flag = if cfg.packer == "icepack" {
        "-h"
    } else {
        "--version"
    };
    [
        ("yosys", "-V"),
        (cfg.router, "--version"),
        (cfg.packer, packer_flag),
    ]
}

fn probe_tool(tool: &str, flag: &str, path_var: Option<&OsStr>) -> Option<(PathBuf, String)> {
    let exe = find_executable(tool, path_var)?;
    // Avoid waiting for a pipe EOF from a hung tool or one of its descendants.
    let mut log = tempfile::tempfile().ok()?;
    let mut cmd = Command::new(&exe);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd
        .arg(flag)
        .stdin(Stdio::null())
        .stdout(log.try_clone().ok()?)
        .stderr(log.try_clone().ok()?)
        .spawn()
        .ok()?;
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < Duration::from_secs(2) => {
                std::thread::sleep(Duration::from_millis(10))
            }
            _ => {
                #[cfg(unix)]
                let _ = Command::new("/bin/kill")
                    .args(["-KILL", "--", &format!("-{}", child.id())])
                    .stderr(Stdio::null())
                    .status();
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    log.rewind().ok()?;
    let mut output = Vec::new();
    log.take(65536).read_to_end(&mut output).ok()?;
    let (has_usage, version) = parse_output(flag, &output);
    if !status.success() && !(flag == "-h" && has_usage) {
        return None;
    }
    let detail = match version {
        Some(line) => line.replace(exe.to_str()?, tool),
        None => {
            let mut digest = Sha256::new();
            std::io::copy(&mut std::fs::File::open(&exe).ok()?, &mut digest).ok()?;
            format!("sha256:{:x}", digest.finalize())
        }
    };
    Some((exe, detail))
}

fn find_executable(name: &str, path_var: Option<&OsStr>) -> Option<PathBuf> {
    std::env::split_paths(path_var?)
        .map(|d| d.join(name))
        .find(|p| is_executable(p))
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        return path.is_file()
            && path
                .metadata()
                .map(|m| m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false);
    }
    #[cfg(not(unix))]
    path.is_file()
}

fn parse_output(flag: &str, output: &[u8]) -> (bool, Option<String>) {
    let out = String::from_utf8_lossy(output);
    let mut lines = out.lines().map(str::trim).filter(|l| !l.is_empty());
    let first = lines.next();
    let has_usage = first
        .into_iter()
        .chain(lines)
        .any(|l| l.to_ascii_lowercase().starts_with("usage:"));
    let version = first
        .filter(|l| flag != "-h" && !l.to_ascii_lowercase().starts_with("usage:"))
        .map(str::to_string);
    (has_usage, version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[cfg(unix)]
    fn write_exe(dir: &Path, name: &str, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn rejects_unknown_board_and_reports_missing_tools() {
        assert!(inspect_with_path("unknown-board", None).is_err());
        let empty = TempDir::new().unwrap();
        let err = inspect_with_path("icestick-hx1k", Some(empty.path().as_os_str()))
            .unwrap_err()
            .to_string();
        for tool in ["yosys", "nextpnr-ice40", "icepack"] {
            assert!(err.contains(tool), "missing {tool} in: {err}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn inspects_boards_and_ignores_icepack_usage() {
        let dir = TempDir::new().unwrap();
        write_exe(
            dir.path(),
            "yosys",
            "cat >/dev/null; [ \"$1\" = \"-V\" ] && echo 'Yosys 0.33 (test)'",
        );
        write_exe(
            dir.path(),
            "nextpnr-ice40",
            "[ \"$1\" = \"--version\" ] && echo 'nextpnr-ice40 -- 0.6' >&2",
        );
        write_exe(
            dir.path(),
            "icepack",
            "[ \"$1\" = \"-h\" ] && printf 'Usage: icepack [opts]\\n  -u unpack\\n' >&2; exit 1",
        );
        let ice = inspect_with_path("icestick-hx1k", Some(dir.path().as_os_str())).unwrap();
        assert!(
            ice.contains(&dir.path().join("yosys").display().to_string())
                && ice.contains("Yosys 0.33 (test)")
        );
        assert!(
            ice.contains("nextpnr-ice40 -- 0.6")
                && ice.contains(&dir.path().join("icepack").display().to_string())
        );
        assert!(!ice.contains("Usage:") && !ice.contains("unpack"));
        let err = inspect_with_path("ulx3s-85f", Some(dir.path().as_os_str()))
            .unwrap_err()
            .to_string();
        assert!(!err.contains("yosys") && err.contains("nextpnr-ecp5") && err.contains("ecppack"));
        write_exe(
            dir.path(),
            "nextpnr-ecp5",
            "[ \"$1\" = \"--version\" ] && echo 'nextpnr-ecp5 -- 0.7'",
        );
        write_exe(
            dir.path(),
            "ecppack",
            "[ \"$1\" = \"--version\" ] && echo 'Project Trellis ecppack 1.4'",
        );
        assert!(inspect_with_path("ulx3s-85f", Some(dir.path().as_os_str()))
            .unwrap()
            .contains("Project Trellis ecppack 1.4"));
    }

    #[cfg(unix)]
    #[test]
    fn records_portable_versions_and_bounds_stalled_probes() {
        let dir = TempDir::new().unwrap();
        let path = Some(dir.path().as_os_str());
        let board = Board::lookup("icestick-hx1k").unwrap();
        write_exe(dir.path(), "yosys", r#"echo "$0 0.33""#);
        write_exe(dir.path(), "icepack", "echo 'Usage: icepack'; exit 1");
        let versions = versions_with_path(&board, path);
        assert_eq!(versions["yosys"], "yosys 0.33");
        assert_eq!(versions["nextpnr-ice40"], "unavailable");
        let binary = std::fs::read(dir.path().join("icepack")).unwrap();
        assert_eq!(
            versions["icepack"],
            format!("sha256:{:x}", Sha256::digest(binary))
        );
        write_exe(dir.path(), "nextpnr-ice40", "exec /bin/sleep 10");
        let start = Instant::now();
        assert!(probe_tool("nextpnr-ice40", "--version", path).is_none());
        assert!(start.elapsed() < Duration::from_secs(8));
    }
}
