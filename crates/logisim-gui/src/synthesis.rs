use anyhow::Result;
use logisim_hdl::{rtl::RtlJob, synthesis::SynthesisJob};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum VerilogAction {
    Synthesize,
    Lint,
    Simulate,
}

impl VerilogAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Synthesize => "Yosys synthesis",
            Self::Lint => "Verilog lint",
            Self::Simulate => "Testbench simulation",
        }
    }
}

pub(crate) enum VerilogJob {
    Yosys(SynthesisJob),
    Icarus(RtlJob),
}

impl VerilogJob {
    pub fn start(action: VerilogAction, paths: &str, top: &str) -> Result<Self> {
        if action == VerilogAction::Synthesize {
            return SynthesisJob::start(paths, top).map(Self::Yosys);
        }
        let sources: Vec<_> = paths
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect();
        RtlJob::start(&sources, top, action == VerilogAction::Simulate).map(Self::Icarus)
    }

    pub fn poll(&mut self) -> Result<Option<String>> {
        match self {
            Self::Yosys(job) => job.poll(),
            Self::Icarus(job) => job.poll(),
        }
    }
}

/// Freeze a small context at job completion so subsequent edits cannot change the report.
pub(crate) struct SourceExcerpt {
    pub location: String,
    pub target: usize,
    pub lines: Vec<(usize, String)>,
}

pub(crate) fn excerpts(root: &std::path::Path, locations: &[String]) -> Vec<SourceExcerpt> {
    use std::{collections::HashMap, fs, io::Read, path::Path};
    let mut budget = 4 * 1024 * 1024u64;
    let mut files = HashMap::new();
    if !root.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return vec![];
    }
    locations
        .iter()
        .filter_map(|location| {
            let (file, line) = location.rsplit_once(':')?;
            let target = line.parse::<usize>().ok()?.checked_sub(1)?;
            let name = file
                .strip_prefix("circuit/")
                .unwrap_or(file)
                .strip_suffix(".v")?;
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_$".contains(&c))
            {
                return None;
            }
            let contents = files
                .entry(file)
                .or_insert_with(|| {
                    let path = root.join(Path::new(file));
                    if !path.parent()?.symlink_metadata().ok()?.is_dir() {
                        return None;
                    }
                    let meta = path.symlink_metadata().ok()?;
                    if !meta.is_file() || meta.len() > budget {
                        return None;
                    }
                    let mut text = String::new();
                    let bytes = fs::File::open(path)
                        .ok()?
                        .take(budget + 1)
                        .read_to_string(&mut text)
                        .ok()?;
                    budget = budget.checked_sub(bytes as u64)?;
                    Some(text)
                })
                .as_ref()?;
            let start = target.saturating_sub(1);
            let lines: Vec<_> = contents
                .lines()
                .enumerate()
                .skip(start)
                .take(3)
                .map(|(i, line)| (i + 1, line.chars().take(512).collect()))
                .collect();
            if lines.len() <= target - start {
                return None;
            }
            Some(SourceExcerpt {
                location: location.clone(),
                target: target + 1,
                lines,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshot_excerpts_validate_and_freeze_source() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        std::fs::write(root.join("0.v"), "a\nb\nc\nd")?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("0.v"), root.join("1.v"))?;
        let paths = ["0.v:3", "0.v:0", "0.v:5", "../0.v:1", "1.v:2", "/0.v:2"].map(str::to_owned);
        let found = excerpts(root, &paths);
        std::fs::write(root.join("0.v"), "changed")?;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].lines[1], (3, "c".to_string()));
        Ok(())
    }
}
