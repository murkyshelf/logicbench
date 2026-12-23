use crate::error::SpiceError;
use crate::ltspice_compat::{
    apply_step_assignment, expand_step_grid, prepare_ltspice_deck, resolve_deck_parameters,
    StepAssignment,
};
use crate::ngspice_ffi::{is_ngspice_available, run_ngspice_shared};
use cirq_spice_import::IncludeOptions;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use thevenin_types::{SimPlot, SimResult, VectorData};

/// Selects which SPICE simulation engine runs a circuit netlist.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SolverBackend {
    /// Use pure-Rust `thevenin` first (with full `.step`/`.meas`/`.control` support), falling
    /// back to host `libngspice` if an exotic netlist construct cannot be lowered by `cirq-spice-import`.
    #[default]
    Auto,
    /// Pure-Rust MNA / Newton-Raphson / sparse LU engine (`cramt/thevenin`).
    Thevenin,
    /// Host `libngspice.so` shared library (`ngspice-42`, `ngbehavior=ltpsa`).
    NgspiceShared,
}

impl SolverBackend {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "thevenin" | "rust" | "builtin" => Self::Thevenin,
            "ngspice" | "ngspice-shared" | "shared" => Self::NgspiceShared,
            _ => Self::Auto,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Thevenin => "thevenin",
            Self::NgspiceShared => "ngspice",
        }
    }
}

/// Scalar `.meas` result or per-node summary metric.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpiceMeasurement {
    pub step_index: usize,
    pub step_label: String,
    pub name: String,
    pub value: f64,
}

/// Complete report returned by running a SPICE or LTspice deck.
#[derive(Clone, Debug)]
pub struct SpiceSimulationReport {
    pub backend_used: &'static str,
    pub normalized_deck: String,
    pub result: SimResult,
    pub step_labels: Vec<String>,
    pub measurements: Vec<SpiceMeasurement>,
    pub warnings: Vec<String>,
    pub console_log: Vec<String>,
}

/// Compact UI/JSON view of one vector inside a simulation plot.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TraceSeriesJson {
    pub plot_name: String,
    #[serde(default)]
    pub axis_name: String,
    pub name: String,
    pub is_complex: bool,
    pub min: f64,
    pub max: f64,
    pub avg: f64,
    pub rms: f64,
    pub points_preview: Vec<(f64, f64)>,
}

/// JSON summary payload suitable for CLI output or QML waveform UI inspection.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SpiceSummaryJson {
    pub backend: String,
    pub ok: bool,
    pub error: String,
    pub analysis_summary: String,
    pub op_nodes: BTreeMap<String, f64>,
    pub measurements: Vec<SpiceMeasurement>,
    pub warnings: Vec<String>,
    pub plot_names: Vec<String>,
    pub traces: Vec<TraceSeriesJson>,
}

impl SpiceSimulationReport {
    /// Extracts key operating-point node voltages & branch currents from the first OP/DC/Tran plot.
    pub fn operating_point_map(&self) -> BTreeMap<String, f64> {
        let mut out = BTreeMap::new();
        let target_plot = self
            .result
            .plots
            .iter()
            .find(|p| p.name.to_ascii_lowercase().starts_with("op"))
            .or_else(|| self.result.plots.first());

        if let Some(plot) = target_plot {
            for vec in &plot.vecs {
                let lower = vec.name.to_ascii_lowercase();
                if lower == "time" || lower == "frequency" || lower == "v-sweep" {
                    continue;
                }
                if let VectorData::Real(vals) = &vec.data {
                    if let Some(&v) = vals.last() {
                        out.insert(vec.name.clone(), v);
                    }
                }
            }
        }
        out
    }

    /// Converts simulation plots, measurements, and OP values into a bounded JSON summary
    /// (downsampling long waveform previews to <= 256 points so Qt/QML stays instantaneous).
    pub fn to_json_summary(&self) -> SpiceSummaryJson {
        let plot_names: Vec<String> = self.result.plots.iter().map(|p| p.name.clone()).collect();
        let mut traces = Vec::new();
        for plot in &self.result.plots {
            if plot.name == "measurements" {
                continue;
            }
            let x_vals: Vec<f64> = plot
                .vecs
                .first()
                .map(|xv| match &xv.data {
                    VectorData::Real(r) => r.clone(),
                    VectorData::Complex(c) => c.iter().map(|z| z.re).collect(),
                })
                .unwrap_or_default();

            for (vidx, vec) in plot.vecs.iter().enumerate() {
                if vidx == 0 && plot.vecs.len() > 1 && vec.len() > 1 {
                    continue; // skip independent sweep axis as separate Y trace
                }
                let (mags, is_complex) = match &vec.data {
                    VectorData::Real(r) => (r.clone(), false),
                    VectorData::Complex(c) => {
                        let db: Vec<f64> = c
                            .iter()
                            .map(|z| {
                                let m = z.magnitude().max(1e-30);
                                20.0 * m.log10()
                            })
                            .collect();
                        (db, true)
                    }
                };
                if mags.is_empty() {
                    continue;
                }
                let min = mags.iter().copied().fold(f64::INFINITY, f64::min);
                let max = mags.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let avg = mags.iter().sum::<f64>() / (mags.len() as f64);
                let rms = (mags.iter().map(|v| v * v).sum::<f64>() / (mags.len() as f64)).sqrt();

                let n = mags.len();
                let stride = (n / 256).max(1);
                let mut points_preview = Vec::with_capacity((n / stride) + 2);
                for i in (0..n).step_by(stride) {
                    let x = x_vals.get(i).copied().unwrap_or(i as f64);
                    points_preview.push((x, mags[i]));
                }
                if n > 1 && (n - 1) % stride != 0 {
                    let x = x_vals.get(n - 1).copied().unwrap_or((n - 1) as f64);
                    points_preview.push((x, mags[n - 1]));
                }

                traces.push(TraceSeriesJson {
                    plot_name: plot.name.clone(),
                    axis_name: plot.vecs.first().map(|axis| axis.name.clone()).unwrap_or_default(),
                    name: vec.name.clone(),
                    is_complex,
                    min,
                    max,
                    avg,
                    rms,
                    points_preview,
                });
            }
        }

        let op_nodes = self.operating_point_map();
        let analysis_summary = format!(
            "{} | {} plot(s), {} trace(s), {} step(s), {} measurement(s)",
            self.backend_used,
            plot_names.len(),
            traces.len(),
            self.step_labels.len().max(1),
            self.measurements.len()
        );

        SpiceSummaryJson {
            backend: self.backend_used.to_string(),
            ok: true,
            error: String::new(),
            analysis_summary,
            op_nodes,
            measurements: self.measurements.clone(),
            warnings: self.warnings.clone(),
            plot_names,
            traces,
        }
    }
}

/// Runs a SPICE / LTspice netlist using `backend`, resolving `.include`/`.lib` paths against
/// `base_dir`, expanding LTspice `.step` parametric sweeps, evaluating `.meas` expressions,
/// and running `.control` blocks when present.
pub fn simulate_netlist(
    raw_deck: &str,
    base_dir: Option<&Path>,
    backend: SolverBackend,
) -> Result<SpiceSimulationReport, SpiceError> {
    let mut prepared = prepare_ltspice_deck(raw_deck);
    let step_grid = expand_step_grid(&prepared.step_axes);

    if step_grid.is_empty() {
        let resolved_deck = resolve_deck_parameters(&prepared.deck, &HashMap::new());
        let (backend_used, result, console_log) =
            run_single_deck(&resolved_deck, base_dir, backend, &mut prepared.warnings)?;
        let measurements = collect_measurements(&result, 0, "");
        return Ok(SpiceSimulationReport {
            backend_used,
            normalized_deck: resolved_deck,
            result,
            step_labels: Vec::new(),
            measurements,
            warnings: prepared.warnings,
            console_log,
        });
    }

    // Parametric `.step` sweep: execute each step and concatenate tagged plots + measurements
    let mut merged_plots: Vec<SimPlot> = Vec::new();
    let mut step_labels: Vec<String> = Vec::with_capacity(step_grid.len());
    let mut all_measurements: Vec<SpiceMeasurement> = Vec::new();
    let mut console_log: Vec<String> = Vec::new();
    let mut backend_used = backend.as_str();

    for (step_idx, assignment) in step_grid.iter().enumerate() {
        let step_deck = apply_step_assignment(&prepared.deck, &prepared.step_axes, assignment);
        let label = assignment.label();
        step_labels.push(label.clone());
        let (used, res, log) = run_single_deck(&step_deck, base_dir, backend, &mut prepared.warnings)?;
        backend_used = used;
        console_log.extend(log);

        all_measurements.extend(collect_measurements(&res, step_idx, &label));
        for mut plot in res.plots {
            plot.name = format!("{}@step{}[{}]", plot.name, step_idx + 1, label);
            merged_plots.push(plot);
        }
    }

    Ok(SpiceSimulationReport {
        backend_used,
        normalized_deck: prepared.deck,
        result: SimResult {
            plots: merged_plots,
        },
        step_labels,
        measurements: all_measurements,
        warnings: prepared.warnings,
        console_log,
    })
}

/// Evaluates an expression/analysis with [`StepAssignment`] summary helper.
pub fn format_step_table(report: &SpiceSimulationReport) -> String {
    if report.measurements.is_empty() {
        return String::new();
    }
    report
        .measurements
        .iter()
        .map(|m| {
            if m.step_label.is_empty() {
                format!("{} = {:.6} ({})", m.name, m.value, thevenin_types::format_si(m.value))
            } else {
                format!("[{}] {} = {:.6} ({})", m.step_label, m.name, m.value, thevenin_types::format_si(m.value))
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn collect_measurements(
    res: &SimResult,
    step_index: usize,
    step_label: &str,
) -> Vec<SpiceMeasurement> {
    let mut out = Vec::new();
    for plot in &res.plots {
        if plot.name.eq_ignore_ascii_case("measurements") {
            for vec in &plot.vecs {
                if let VectorData::Real(vals) = &vec.data {
                    if let Some(&value) = vals.first() {
                        out.push(SpiceMeasurement {
                            step_index,
                            step_label: step_label.to_string(),
                            name: vec.name.clone(),
                            value,
                        });
                    }
                }
            }
        }
    }
    out
}

fn run_single_deck(
    deck: &str,
    base_dir: Option<&Path>,
    backend: SolverBackend,
    warnings: &mut Vec<String>,
) -> Result<(&'static str, SimResult, Vec<String>), SpiceError> {
    match backend {
        SolverBackend::NgspiceShared => {
            let (res, log) = run_ngspice_shared(deck, base_dir)?;
            Ok(("ngspice", res, log))
        }
        SolverBackend::Thevenin => {
            let (res, log) = run_thevenin_deck(deck, base_dir)?;
            Ok(("thevenin", res, log))
        }
        SolverBackend::Auto => match run_thevenin_deck(deck, base_dir) {
            Ok((res, log)) => Ok(("thevenin", res, log)),
            Err(thev_err) => {
                if is_ngspice_available() {
                    warnings.push(format!(
                        "thevenin fell back to host ngspice ({thev_err})"
                    ));
                    let (res, log) = run_ngspice_shared(deck, base_dir)?;
                    Ok(("ngspice", res, log))
                } else {
                    Err(thev_err)
                }
            }
        },
    }
}

fn run_thevenin_deck(
    deck: &str,
    base_dir: Option<&Path>,
) -> Result<(SimResult, Vec<String>), SpiceError> {
    let mut opts = IncludeOptions::new();
    if let Some(dir) = base_dir {
        opts = opts.with_source_dir(dir);
    }

    let circuits = cirq_spice_import::import_spice_with_options(deck, &opts)
        .map_err(|e| SpiceError::Import(e.to_string()))?;

    let mut combined_plots = Vec::new();
    let mut log_lines = Vec::new();

    for circuit in &circuits {
        if thevenin_control::has_control_block_ir(circuit) {
            let ctrl_res = thevenin_control::execute_control_block_ir(circuit)
                .map_err(|e| SpiceError::Sim(format!(".control execution failed: {e}")))?;
            if !ctrl_res.output.trim().is_empty() {
                log_lines.extend(ctrl_res.output.lines().map(str::to_string));
            }
            combined_plots.extend(ctrl_res.sim_result.plots);
        } else {
            let res = thevenin::circuit::simulate(circuit)
                .map_err(|e| SpiceError::Sim(e.to_string()))?;
            combined_plots.extend(res.plots);
        }
    }

    if combined_plots.is_empty() {
        return Err(SpiceError::Sim(
            "SPICE simulation produced no output plots".into(),
        ));
    }

    Ok((SimResult { plots: combined_plots }, log_lines))
}

/// Ensures unused StepAssignment import never warns cleanly when re-exported.
pub type _StepAssignmentMarker = StepAssignment;
