//! Parser and validator for nextpnr timing reports (`timing.json`).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct TimingReport {
    fmax: BTreeMap<String, ClockTiming>,
    utilization: BTreeMap<String, ResourceUtilization>,
    critical_paths: Vec<CriticalPath>,
}

#[derive(Debug, Deserialize)]
struct ClockTiming {
    achieved: f64,
    constraint: f64,
}

#[derive(Debug, Deserialize)]
struct ResourceUtilization {
    available: u64,
    used: u64,
}

#[derive(Debug, Deserialize)]
struct CriticalPath {
    from: String,
    to: String,
    path: Vec<PathSegment>,
}

#[derive(Debug, Deserialize)]
struct PathSegment {
    delay: f64,
    from: PathEndpoint,
    to: PathEndpoint,
}

#[derive(Debug, Deserialize)]
struct PathEndpoint {
    cell: String,
    port: String,
}

/// Reads and validates `out/timing.json` from a nextpnr run against `freq` MHz,
/// returning a human-readable summary of clock timing, resource utilization,
/// and the longest applicable critical path.
pub fn timing(out: &Path, freq: u32) -> Result<String> {
    let (summary, verdict) = assess(out, freq)?;
    verdict?;
    Ok(summary)
}

// Separate a valid report that missed its target from malformed router output.
pub(crate) fn assess(out: &Path, freq: u32) -> Result<(String, Result<()>)> {
    let report = read_report(out)?;
    Ok((
        format_report(&report, freq)?,
        check_targets(&report.fmax, freq),
    ))
}

fn read_report(out: &Path) -> Result<TimingReport> {
    let report_path = out.join("timing.json");
    let file = File::open(&report_path)
        .with_context(|| format!("failed to open timing report '{}'", report_path.display()))?;
    let reader = BufReader::new(file);
    let report: TimingReport = serde_json::from_reader(reader)
        .with_context(|| format!("failed to parse timing report '{}'", report_path.display()))?;

    validate_utilization(&report.utilization)?;
    validate_critical_paths(&report.critical_paths)?;
    let fmax = &report.fmax;
    if fmax.is_empty() {
        bail!("timing report has empty fmax section");
    }

    for (clock, timing) in fmax {
        if clock.trim().is_empty() {
            bail!("timing report contains an empty clock name");
        }
        if !timing.achieved.is_finite() || timing.achieved <= 0.0 {
            bail!(
                "clock '{clock}' has non-positive achieved frequency {}",
                timing.achieved
            );
        }
        if !timing.constraint.is_finite() || timing.constraint <= 0.0 {
            bail!(
                "clock '{clock}' has non-positive constraint frequency {}",
                timing.constraint
            );
        }
    }
    Ok(report)
}

fn check_targets(fmax: &BTreeMap<String, ClockTiming>, requested_mhz: u32) -> Result<()> {
    let requested = f64::from(requested_mhz);
    for (clock, timing) in fmax {
        if timing.constraint < requested {
            bail!(
                "clock '{clock}' constraint {:.2} MHz is below requested {requested_mhz} MHz",
                timing.constraint
            );
        }
        if timing.achieved < requested {
            bail!(
                "clock '{clock}' achieved {:.2} MHz is below requested {requested_mhz} MHz",
                timing.achieved
            );
        }
        if timing.achieved < timing.constraint {
            bail!(
                "clock '{clock}' failed timing: achieved {:.2} MHz < constraint {:.2} MHz",
                timing.achieved,
                timing.constraint
            );
        }
    }

    Ok(())
}

fn validate_utilization(utilization: &BTreeMap<String, ResourceUtilization>) -> Result<()> {
    if utilization.is_empty() {
        bail!("timing report has empty utilization section");
    }

    for (resource, counts) in utilization {
        if resource.trim().is_empty() {
            bail!("timing report contains an empty resource name");
        }
        if counts.used > counts.available {
            bail!(
                "resource '{resource}' used ({}) exceeds available ({})",
                counts.used,
                counts.available
            );
        }
    }

    Ok(())
}

fn validate_critical_paths(critical_paths: &[CriticalPath]) -> Result<()> {
    if critical_paths.is_empty() {
        bail!("timing report has empty critical_paths section");
    }

    for (idx, cp) in critical_paths.iter().enumerate() {
        if cp.from.trim().is_empty() || cp.to.trim().is_empty() {
            bail!("critical path {idx} has empty endpoints");
        }
        if cp.path.is_empty() {
            bail!("critical path {idx} has empty path segments");
        }
        for (seg_idx, seg) in cp.path.iter().enumerate() {
            if !seg.delay.is_finite() || seg.delay < 0.0 {
                bail!(
                    "critical path {idx} segment {seg_idx} has invalid delay {}",
                    seg.delay
                );
            }
            if seg.from.cell.trim().is_empty() || seg.from.port.trim().is_empty() {
                bail!("critical path {idx} segment {seg_idx} has empty source endpoint");
            }
            if seg.to.cell.trim().is_empty() || seg.to.port.trim().is_empty() {
                bail!("critical path {idx} segment {seg_idx} has empty destination endpoint");
            }
        }
    }

    Ok(())
}

fn critical_path(
    report: &TimingReport,
    requested_mhz: u32,
) -> Result<Option<(&CriticalPath, f64)>> {
    // nextpnr also reports unconstrained IO paths. Never attribute those to
    // a clock failure. Match the exact domain, including generated clock names.
    let failed =
        |t: &ClockTiming| t.achieved < t.constraint || t.constraint < f64::from(requested_mhz);
    let failing = report.fmax.values().any(failed);
    fn domain(edge: &str) -> &str {
        edge.strip_prefix("posedge ")
            .or_else(|| edge.strip_prefix("negedge "))
            .unwrap_or(edge)
    }
    let best = report
        .critical_paths
        .iter()
        .filter(|cp| {
            domain(&cp.from) == domain(&cp.to)
                && report
                    .fmax
                    .get(domain(&cp.to))
                    .is_some_and(|t| !failing || failed(t))
        })
        .map(|cp| (cp, cp.path.iter().map(|seg| seg.delay).sum::<f64>()))
        .max_by(|a, b| a.1.total_cmp(&b.1));
    let Some((critical, total_delay)) = best else {
        if failing {
            return Ok(None);
        }
        bail!("no critical path matches a reported clock");
    };
    if !total_delay.is_finite() {
        bail!("invalid critical path delay");
    }
    Ok(Some((critical, total_delay)))
}

/// Resolve only actual Yosys source attributes, in routed path order.
pub(crate) fn source_locations(
    out: &Path,
    top: &str,
    sources: &[String],
    freq: u32,
) -> Result<Vec<String>> {
    let report = read_report(out)?;
    let mut result = Vec::new();
    let Some((critical, _)) = critical_path(&report, freq)? else {
        return Ok(result);
    };
    let design: serde_json::Value =
        serde_json::from_reader(BufReader::new(File::open(out.join("design.json"))?))?;
    let Some(cells) = design["modules"][top]["cells"].as_object() else {
        return Ok(result);
    };
    for name in critical
        .path
        .iter()
        .flat_map(|s| [&s.from.cell, &s.to.cell])
    {
        let Some(cell) = cells
            .get(name)
            .or_else(|| cells.get(name.strip_suffix("_LC")?))
        else {
            continue;
        };
        let Some(src) = cell["attributes"]["src"].as_str() else {
            continue;
        };
        for span in src.split('|') {
            let Some((path, range)) = span.split_once(':') else {
                continue;
            };
            if !sources.iter().any(|s| s == path) {
                continue;
            }
            let Some(line) = range
                .split('.')
                .next()
                .and_then(|v| v.parse::<u32>().ok())
                .filter(|v| *v > 0)
            else {
                continue;
            };
            let location = format!("{path}:{line}");
            if !result.contains(&location) {
                result.push(location);
            }
        }
    }
    Ok(result)
}

fn format_report(report: &TimingReport, requested_mhz: u32) -> Result<String> {
    let mut lines = Vec::new();
    lines.push(format!(
        "Timing summary (requested >= {requested_mhz} MHz):"
    ));

    lines.push("Clocks:".to_string());
    for (clock, timing) in &report.fmax {
        lines.push(format!(
            "  {clock}: achieved {:.2} MHz, constraint {:.2} MHz",
            timing.achieved, timing.constraint
        ));
    }

    lines.push("Resources:".to_string());
    for (resource, counts) in &report.utilization {
        lines.push(format!(
            "  {resource}: {}/{}",
            counts.used, counts.available
        ));
    }

    let Some((critical, total_delay)) = critical_path(report, requested_mhz)? else {
        lines.push("No reported critical path for the failing clock".into());
        return Ok(lines.join("\n"));
    };
    let first_seg = critical
        .path
        .first()
        .context("critical path has empty path segments")?;
    let last_seg = critical
        .path
        .last()
        .context("critical path has empty path segments")?;

    lines.push("Critical path:".to_string());
    lines.push(format!(
        "  {} -> {} ({}.{} -> {}.{}), delay {:.3} ns ({} segments)",
        critical.from,
        critical.to,
        first_seg.from.cell,
        first_seg.from.port,
        last_seg.to.cell,
        last_seg.to.port,
        total_delay,
        critical.path.len()
    ));

    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn write_timing_json(contents: &str) -> TempDir {
        let dir = TempDir::new().expect("create temp dir");
        fs::write(dir.path().join("timing.json"), contents).expect("write timing.json");
        dir
    }

    #[test]
    fn failed_report_preserves_longest_failing_clock_path() {
        let dir = write_timing_json(
            r#"{
          "fmax":{"fast":{"achieved":100,"constraint":500},"ok":{"achieved":600,"constraint":500}},
          "utilization":{"LUT":{"used":3,"available":10}},
          "critical_paths":[
          {"from":"posedge ok","to":"posedge ok","path":[{"delay":11,"from":{"cell":"a","port":"O"},"to":{"cell":"b","port":"D"}}]},
          {"from":"posedge ok","to":"posedge fast","path":[{"delay":25,"from":{"cell":"cross","port":"O"},"to":{"cell":"b","port":"D"}}]},
          {"from":"posedge fast","to":"<async>","path":[{"delay":20,"from":{"cell":"a","port":"O"},"to":{"cell":"b","port":"D"}}]},
          {"from":"posedge fast","to":"posedge fast","path":[{"delay":9,"from":{"cell":"a","port":"O"},"to":{"cell":"b","port":"D"}}]},
          {"from":"posedge fast","to":"posedge fast","path":[{"delay":10,"from":{"cell":"q","port":"O"},"to":{"cell":"z","port":"D"}}]}
          ]}"#,
        );
        let (summary, verdict) = assess(dir.path(), 500).unwrap();
        assert!(verdict.is_err());
        assert!(summary.contains("fast: achieved 100.00 MHz, constraint 500.00 MHz"));
        assert!(summary.contains("LUT: 3/10"));
        assert!(summary.contains("q.O -> z.D), delay 10.000 ns"));
    }

    #[test]
    fn resolves_only_copied_verilog_on_selected_path() {
        let dir = write_timing_json(
            r#"{
          "fmax":{"clk":{"achieved":100,"constraint":500},"ok":{"achieved":600,"constraint":500}},
          "utilization":{"LUT":{"used":3,"available":10}},
          "critical_paths":[
          {"from":"posedge ok","to":"posedge ok","path":[{"delay":11,"from":{"cell":"other","port":"O"},"to":{"cell":"other","port":"D"}}]},
          {"from":"posedge clk","to":"posedge clk","path":[
            {"delay":5,"from":{"cell":"raw_LC","port":"O"},"to":{"cell":"mid_X","port":"D"}},
            {"delay":5,"from":{"cell":"mid_X","port":"O"},"to":{"cell":"gen_LC","port":"D"}}]}
          ]}"#,
        );
        fs::write(
            dir.path().join("design.json"),
            r#"{"modules":{"top":{"cells":{
            "raw":{"attributes":{"src":"1.v:18.15-18.25|/lib/map.v:40.1|1.v:18.25|../1.v:2.1"}},
            "gen_LC":{"attributes":{"src":"circuit/fifo.v:7.1|1.v:0.0"}},
            "gen":{"attributes":{"src":"1.v:20.1"}},
            "mid":{"attributes":{"src":"1.v:10.1"}},
            "other":{"attributes":{"src":"1.v:11.1"}}
        }}}}"#,
        )
        .unwrap();
        let paths = source_locations(
            dir.path(),
            "top",
            &["1.v".into(), "circuit/fifo.v".into()],
            500,
        )
        .unwrap();
        assert_eq!(paths, ["1.v:18", "circuit/fifo.v:7"]);
    }

    #[test]
    fn valid_report_returns_readable_summary() {
        let dir = write_timing_json(
            r#"{
                "fmax": {
                    "clk": {"achieved": 120, "constraint": 12}
                },
                "utilization": {
                    "SB_IO": {"available": 112, "used": 6},
                    "ICESTORM_LC": {"available": 1280, "used": 55}
                },
                "critical_paths": [
                    {
                        "from": "posedge clk",
                        "to": "posedge clk",
                        "path": [
                            {"delay": 0.5, "from": {"cell": "a", "port": "Q"}, "to": {"cell": "b", "port": "D"}}
                        ]
                    }
                ]
            }"#,
        );

        let summary = timing(dir.path(), 12).expect("valid report should succeed");
        assert!(summary.contains("clk: achieved 120.00 MHz, constraint 12.00 MHz"));
        assert!(summary.contains("SB_IO: 6/112"));
        assert!(summary.contains("ICESTORM_LC: 55/1280"));
        assert!(summary.contains("posedge clk -> posedge clk"));
        assert!(summary.contains("a.Q -> b.D"));
        assert!(summary.contains("0.500 ns"));
    }

    #[test]
    fn rejects_missing_or_malformed_json() {
        let empty_dir = TempDir::new().expect("create temp dir");
        assert!(timing(empty_dir.path(), 12).is_err());

        let invalid_json = write_timing_json("{not valid json");
        assert!(timing(invalid_json.path(), 12).is_err());
    }

    #[test]
    fn rejects_empty_required_sections() {
        let empty_fmax = write_timing_json(
            r#"{
                "fmax": {},
                "utilization": {"SB_IO": {"available": 112, "used": 6}},
                "critical_paths": [{"from": "posedge clk", "to": "posedge clk", "path": [{"delay": 0.5, "from": {"cell": "a", "port": "Q"}, "to": {"cell": "b", "port": "D"}}]}]
            }"#,
        );
        assert!(timing(empty_fmax.path(), 12).is_err());

        let empty_util = write_timing_json(
            r#"{
                "fmax": {"clk": {"achieved": 120, "constraint": 12}},
                "utilization": {},
                "critical_paths": [{"from": "posedge clk", "to": "posedge clk", "path": [{"delay": 0.5, "from": {"cell": "a", "port": "Q"}, "to": {"cell": "b", "port": "D"}}]}]
            }"#,
        );
        assert!(timing(empty_util.path(), 12).is_err());

        let empty_paths = write_timing_json(
            r#"{
                "fmax": {"clk": {"achieved": 120, "constraint": 12}},
                "utilization": {"SB_IO": {"available": 112, "used": 6}},
                "critical_paths": []
            }"#,
        );
        assert!(timing(empty_paths.path(), 12).is_err());

        let empty_segments = write_timing_json(
            r#"{
                "fmax": {"clk": {"achieved": 120, "constraint": 12}},
                "utilization": {"SB_IO": {"available": 112, "used": 6}},
                "critical_paths": [{"from": "posedge clk", "to": "posedge clk", "path": []}]
            }"#,
        );
        assert!(timing(empty_segments.path(), 12).is_err());
    }

    #[test]
    fn rejects_invalid_clock_values_and_timing_failures() {
        let cases = [
            (
                r#"{"fmax":{"clk":{"achieved":0,"constraint":12}},"utilization":{"SB_IO":{"available":112,"used":6}},"critical_paths":[{"from":"posedge clk","to":"posedge clk","path":[{"delay":0.5,"from":{"cell":"a","port":"Q"},"to":{"cell":"b","port":"D"}}]}]}"#,
                12,
            ),
            (
                r#"{"fmax":{"clk":{"achieved":-10,"constraint":12}},"utilization":{"SB_IO":{"available":112,"used":6}},"critical_paths":[{"from":"posedge clk","to":"posedge clk","path":[{"delay":0.5,"from":{"cell":"a","port":"Q"},"to":{"cell":"b","port":"D"}}]}]}"#,
                12,
            ),
            (
                r#"{"fmax":{"clk":{"achieved":"120","constraint":12}},"utilization":{"SB_IO":{"available":112,"used":6}},"critical_paths":[{"from":"posedge clk","to":"posedge clk","path":[{"delay":0.5,"from":{"cell":"a","port":"Q"},"to":{"cell":"b","port":"D"}}]}]}"#,
                12,
            ),
            (
                r#"{"fmax":{"clk":{"achieved":120,"constraint":0}},"utilization":{"SB_IO":{"available":112,"used":6}},"critical_paths":[{"from":"posedge clk","to":"posedge clk","path":[{"delay":0.5,"from":{"cell":"a","port":"Q"},"to":{"cell":"b","port":"D"}}]}]}"#,
                12,
            ),
            (
                r#"{"fmax":{"clk":{"achieved":10,"constraint":12}},"utilization":{"SB_IO":{"available":112,"used":6}},"critical_paths":[{"from":"posedge clk","to":"posedge clk","path":[{"delay":0.5,"from":{"cell":"a","port":"Q"},"to":{"cell":"b","port":"D"}}]}]}"#,
                12,
            ),
            (
                r#"{"fmax":{"clk":{"achieved":50,"constraint":50}},"utilization":{"SB_IO":{"available":112,"used":6}},"critical_paths":[{"from":"posedge clk","to":"posedge clk","path":[{"delay":0.5,"from":{"cell":"a","port":"Q"},"to":{"cell":"b","port":"D"}}]}]}"#,
                60,
            ),
            (
                r#"{"fmax":{"clk":{"achieved":50,"constraint":10}},"utilization":{"SB_IO":{"available":112,"used":6}},"critical_paths":[{"from":"posedge clk","to":"posedge clk","path":[{"delay":0.5,"from":{"cell":"a","port":"Q"},"to":{"cell":"b","port":"D"}}]}]}"#,
                12,
            ),
            (
                r#"{"fmax":{"clk":{"achieved":15,"constraint":20}},"utilization":{"SB_IO":{"available":112,"used":6}},"critical_paths":[{"from":"posedge clk","to":"posedge clk","path":[{"delay":0.5,"from":{"cell":"a","port":"Q"},"to":{"cell":"b","port":"D"}}]}]}"#,
                12,
            ),
        ];

        for (json, freq) in cases {
            let dir = write_timing_json(json);
            assert!(
                timing(dir.path(), freq).is_err(),
                "expected failure for freq={freq}, json={json}"
            );
        }
    }

    #[test]
    fn rejects_malformed_utilization_and_critical_path_fields() {
        let bad_cases = [
            r#"{"fmax":{"clk":{"achieved":120,"constraint":12}},"utilization":{"SB_IO":{"available":5,"used":6}},"critical_paths":[{"from":"posedge clk","to":"posedge clk","path":[{"delay":0.5,"from":{"cell":"a","port":"Q"},"to":{"cell":"b","port":"D"}}]}]}"#,
            r#"{"fmax":{"clk":{"achieved":120,"constraint":12}},"utilization":{"SB_IO":{"available":112,"used":"6"}},"critical_paths":[{"from":"posedge clk","to":"posedge clk","path":[{"delay":0.5,"from":{"cell":"a","port":"Q"},"to":{"cell":"b","port":"D"}}]}]}"#,
            r#"{"fmax":{"clk":{"achieved":120,"constraint":12}},"utilization":{"SB_IO":{"available":112,"used":6}},"critical_paths":[{"from":"posedge clk","to":"posedge clk","path":[{"delay":-0.1,"from":{"cell":"a","port":"Q"},"to":{"cell":"b","port":"D"}}]}]}"#,
            r#"{"fmax":{"clk":{"achieved":120,"constraint":12}},"utilization":{"SB_IO":{"available":112,"used":6}},"critical_paths":[{"from":"","to":"posedge clk","path":[{"delay":0.5,"from":{"cell":"a","port":"Q"},"to":{"cell":"b","port":"D"}}]}]}"#,
            r#"{"fmax":{"clk":{"achieved":120,"constraint":12}},"utilization":{"SB_IO":{"available":112,"used":6}},"critical_paths":[{"from":"posedge clk","to":"posedge clk","path":[{"delay":0.5,"from":{"cell":"","port":"Q"},"to":{"cell":"b","port":"D"}}]}]}"#,
        ];

        for json in bad_cases {
            let dir = write_timing_json(json);
            assert!(
                timing(dir.path(), 12).is_err(),
                "expected malformed report failure for json={json}"
            );
        }
    }
}
