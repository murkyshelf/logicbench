use crate::error::SpiceError;
use crate::ltspice_compat::decode_ltspice_bytes;
use dune_raw::{Data as DuneData, Format as DuneFormat, Plot as DunePlot, Rawfile, VarType, Variable};
use num_complex::Complex64;
use std::path::Path;
use thevenin_types::{Complex, SimPlot, SimResult, SimVector, VectorData};

/// Parses a SPICE3, ngspice, OR LTspice `.raw` file (ASCII or binary; UTF-8 or UTF-16LE).
///
/// Delegates standard SPICE3/ngspice ASCII & binary `.raw` files directly to [`dune_raw::Rawfile`],
/// with seamless fallback for LTspice XVII/24 UTF-16LE headers, `float32` non-time binary values,
/// and `Offset:` header metadata.
pub fn parse_raw_bytes(bytes: &[u8]) -> Result<SimResult, SpiceError> {
    // Fast path: standard SPICE3 / ngspice ASCII or UTF-8 binary rawfile via `dune-raw`
    if let Ok(rf) = Rawfile::parse(bytes) {
        return Ok(sim_result_from_dune(&rf));
    }

    // LTspice XVII+ rawfile fallback (UTF-16LE header + optional Binary float64/float32 interleaved)
    parse_ltspice_raw_bytes(bytes)
}

/// Reads and parses a `.raw` waveform file from disk.
pub fn read_raw_file(path: impl AsRef<Path>) -> Result<SimResult, SpiceError> {
    let bytes = std::fs::read(path.as_ref())?;
    parse_raw_bytes(&bytes)
}

/// Writes a [`SimResult`] in SPICE3/ngspice ASCII `.raw` format via [`dune_raw`].
pub fn write_raw_ascii(result: &SimResult, title: &str) -> Result<Vec<u8>, SpiceError> {
    let rf = dune_from_sim_result(result, title);
    Ok(rf.to_bytes(DuneFormat::Ascii))
}

/// Writes a [`SimResult`] in SPICE3/ngspice little-endian IEEE754 `f64` binary `.raw` format via [`dune_raw`].
pub fn write_raw_binary(result: &SimResult, title: &str) -> Result<Vec<u8>, SpiceError> {
    let rf = dune_from_sim_result(result, title);
    Ok(rf.to_bytes(DuneFormat::Binary))
}

/// Writes the primary plot of a [`SimResult`] as CSV using [`thevenin::raw_output::write_csv`].
pub fn write_csv_bytes(result: &SimResult) -> Result<Vec<u8>, SpiceError> {
    let mut out = Vec::new();
    thevenin::raw_output::write_csv(&mut out, result)
        .map_err(|e| SpiceError::Rawfile(e.to_string()))?;
    Ok(out)
}

/// Converts a [`dune_raw::Rawfile`] into a [`SimResult`].
pub fn sim_result_from_dune(rf: &Rawfile) -> SimResult {
    let plots = rf
        .plots
        .iter()
        .map(|p| {
            let vecs = match &p.data {
                DuneData::Real(cols) => p
                    .variables
                    .iter()
                    .zip(cols.iter())
                    .map(|(v, col)| SimVector::real(v.name.clone(), col.clone()))
                    .collect(),
                DuneData::Complex(cols) => p
                    .variables
                    .iter()
                    .zip(cols.iter())
                    .map(|(v, col)| {
                        SimVector::complex(
                            v.name.clone(),
                            col.iter().map(|c| Complex::new(c.re, c.im)).collect(),
                        )
                    })
                    .collect(),
            };
            SimPlot {
                name: p.name.clone(),
                vecs,
            }
        })
        .collect();
    SimResult { plots }
}

/// Converts a [`SimResult`] into a [`dune_raw::Rawfile`] for ASCII/binary serialization.
pub fn dune_from_sim_result(res: &SimResult, title: &str) -> Rawfile {
    let plots = res
        .plots
        .iter()
        .map(|p| {
            let is_complex = p.vecs.iter().any(|v| v.data.is_complex());
            let variables: Vec<Variable> = p
                .vecs
                .iter()
                .map(|v| {
                    let vtype = infer_var_type(&v.name);
                    Variable::new(v.name.clone(), vtype)
                })
                .collect();
            let data = if is_complex {
                let cols = p
                    .vecs
                    .iter()
                    .map(|v| match &v.data {
                        VectorData::Complex(cs) => {
                            cs.iter().map(|c| Complex64::new(c.re, c.im)).collect()
                        }
                        VectorData::Real(rs) => {
                            rs.iter().map(|&r| Complex64::new(r, 0.0)).collect()
                        }
                    })
                    .collect();
                DuneData::Complex(cols)
            } else {
                let cols = p
                    .vecs
                    .iter()
                    .map(|v| match &v.data {
                        VectorData::Real(rs) => rs.clone(),
                        VectorData::Complex(cs) => cs.iter().map(|c| c.re).collect(),
                    })
                    .collect();
                DuneData::Real(cols)
            };
            DunePlot {
                title: title.to_string(),
                date: String::new(),
                name: p.name.clone(),
                padded: false,
                commands: Vec::new(),
                options: Vec::new(),
                dimensions: None,
                variables,
                data,
            }
        })
        .collect();

    Rawfile {
        plots,
        warnings: Vec::new(),
    }
}

fn infer_var_type(name: &str) -> VarType {
    let lower = name.to_ascii_lowercase();
    if lower == "time" {
        VarType::Time
    } else if lower == "frequency" || lower == "freq" {
        VarType::Frequency
    } else if lower.contains("#branch") || lower.starts_with("i(") {
        VarType::Current
    } else if lower.starts_with("v(") {
        VarType::Voltage
    } else {
        VarType::Voltage
    }
}

/// Parses LTspice XVII / IV `.raw` files that use UTF-16LE headers, `Offset:` lines,
/// or mixed `(f64 scale + f32 signal)` binary payloads.
fn parse_ltspice_raw_bytes(bytes: &[u8]) -> Result<SimResult, SpiceError> {
    // Locate the `Binary:\n` or `Values:\n` marker in either UTF-8 or UTF-16LE
    let marker_utf16 = find_subslice(bytes, b"B\x00i\x00n\x00a\x00r\x00y\x00:\x00\n\x00");
    let marker_utf8 = find_subslice(bytes, b"Binary:\n");
    let values_utf16 = find_subslice(bytes, b"V\x00a\x00l\x00u\x00e\x00s\x00:\x00\n\x00");
    let values_utf8 = find_subslice(bytes, b"Values:\n");

    let (header_end, data_start, is_binary) = if let Some(idx) = marker_utf16 {
        (idx, idx + 16, true)
    } else if let Some(idx) = marker_utf8 {
        (idx, idx + 8, true)
    } else if let Some(idx) = values_utf16 {
        (idx, idx + 16, false)
    } else if let Some(idx) = values_utf8 {
        (idx, idx + 8, false)
    } else {
        return Err(SpiceError::Rawfile(
            "Unable to locate `Binary:` or `Values:` marker in LTspice .raw file".into(),
        ));
    };

    let header = decode_ltspice_bytes(&bytes[..header_end]);
    let mut plot_name = "Transient Analysis".to_string();
    let mut flags = String::new();
    let mut nvars = 0usize;
    let mut npoints = 0usize;
    let mut var_names: Vec<String> = Vec::new();
    let mut in_vars = false;

    for raw_line in header.lines() {
        let line = raw_line.trim_end_matches('\r');
        if in_vars {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 2 && cols[0].parse::<usize>().is_ok() {
                var_names.push(cols[1].to_string());
                continue;
            } else if !line.trim().is_empty() && !line.contains(':') {
                continue;
            }
            in_vars = false;
        }
        if let Some((k, v)) = line.split_once(':') {
            match k.trim().to_ascii_lowercase().as_str() {
                "plotname" => plot_name = v.trim().to_string(),
                "flags" => flags = v.trim().to_ascii_lowercase(),
                "no. variables" => nvars = v.trim().parse().unwrap_or(0),
                "no. points" => npoints = v.trim().parse().unwrap_or(0),
                "variables" => in_vars = true,
                _ => {}
            }
        }
    }

    if nvars == 0 {
        nvars = var_names.len();
    }
    if nvars == 0 || var_names.len() < nvars {
        return Err(SpiceError::Rawfile(
            "No variables declared in LTspice .raw header".into(),
        ));
    }

    let is_complex = flags.contains("complex");
    let is_double = flags.contains("double");
    let payload = &bytes[data_start..];

    if !is_binary {
        // ASCII text fallback after UTF-16LE header
        let body = decode_ltspice_bytes(payload);
        let mut normalized = header.clone();
        normalized.push_str("\nValues:\n");
        normalized.push_str(&body);
        let rf = Rawfile::parse(normalized.as_bytes())
            .map_err(|e| SpiceError::Rawfile(format!("LTspice ASCII .raw parse failed: {e}")))?;
        return Ok(sim_result_from_dune(&rf));
    }

    let mut real_cols: Vec<Vec<f64>> = vec![Vec::with_capacity(npoints); nvars];
    let mut complex_cols: Vec<Vec<Complex>> = vec![Vec::with_capacity(npoints); nvars];

    if is_complex {
        let row_bytes = nvars * 16;
        let actual_pts = if npoints > 0 {
            npoints.min(payload.len() / row_bytes.max(1))
        } else {
            payload.len() / row_bytes.max(1)
        };
        for pt in 0..actual_pts {
            let base = pt * row_bytes;
            for v in 0..nvars {
                let off = base + v * 16;
                let re = f64::from_le_bytes(payload[off..off + 8].try_into().unwrap());
                let im = f64::from_le_bytes(payload[off + 8..off + 16].try_into().unwrap());
                complex_cols[v].push(Complex::new(re, im));
            }
        }
        let vecs = var_names
            .into_iter()
            .zip(complex_cols)
            .map(|(n, d)| SimVector::complex(n, d))
            .collect();
        return Ok(SimResult {
            plots: vec![SimPlot {
                name: plot_name,
                vecs,
            }],
        });
    }

    // LTspice stores variable 0 (`time`) as `f64` (8 bytes) and remaining signals as `f32`
    // unless `Flags: ... double` is set (then every variable is `f64`).
    let row_bytes_mixed = 8 + (nvars.saturating_sub(1)) * 4;
    let row_bytes_f64 = nvars * 8;
    let use_all_f64 = is_double
        || (npoints > 0 && payload.len() >= npoints * row_bytes_f64 && payload.len() != npoints * row_bytes_mixed);

    if use_all_f64 {
        let pts = payload.len() / row_bytes_f64.max(1);
        for pt in 0..pts {
            let base = pt * row_bytes_f64;
            for v in 0..nvars {
                let off = base + v * 8;
                let val = f64::from_le_bytes(payload[off..off + 8].try_into().unwrap());
                real_cols[v].push(val);
            }
        }
    } else {
        let pts = payload.len() / row_bytes_mixed.max(1);
        for pt in 0..pts {
            let base = pt * row_bytes_mixed;
            let t = f64::from_le_bytes(payload[base..base + 8].try_into().unwrap()).abs();
            real_cols[0].push(t);
            for v in 1..nvars {
                let off = base + 8 + (v - 1) * 4;
                let val = f32::from_le_bytes(payload[off..off + 4].try_into().unwrap()) as f64;
                real_cols[v].push(val);
            }
        }
    }

    let vecs = var_names
        .into_iter()
        .zip(real_cols)
        .map(|(n, d)| SimVector::real(n, d))
        .collect();
    Ok(SimResult {
        plots: vec![SimPlot {
            name: plot_name,
            vecs,
        }],
    })
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}
