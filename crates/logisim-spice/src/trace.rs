use crate::{SpiceSimulationReport, TraceSeriesJson};
use thevenin_types::VectorData;

#[derive(Default)]
pub struct TraceWindow {
    pub trace: usize,
    pub cursor: usize,
    pub anchor: Option<usize>,
    pub zoom: u32,
}

impl SpiceSimulationReport {
    pub fn trace_points(&self, trace: &TraceSeriesJson) -> Vec<(f64, f64)> {
        let Some(plot) = self.result.plots.iter().find(|p| p.name == trace.plot_name) else {
            return vec![];
        };
        let Some(signal) = plot.vector(&trace.name) else {
            return vec![];
        };
        let Some(axis) = plot.vecs.first() else {
            return vec![];
        };
        (0..signal.len().min(axis.len()))
            .map(|i| {
                let x = match &axis.data {
                    VectorData::Real(v) => v[i],
                    VectorData::Complex(v) => v[i].re,
                };
                let y = match &signal.data {
                    VectorData::Real(v) => v[i],
                    VectorData::Complex(v) => 20. * v[i].magnitude().max(1e-30).log10(),
                };
                (x, y)
            })
            .collect()
    }
}

impl TraceWindow {
    pub fn range(&self, len: usize) -> std::ops::Range<usize> {
        let span = (len >> self.zoom.min(30)).max(2).min(len);
        let start = self.cursor.saturating_sub(span / 2).min(len - span);
        start..start + span
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zoom_tracks_endpoints_and_raw_indices() {
        let mut view = TraceWindow::default();
        assert_eq!(view.range(0), 0..0);
        view.zoom = 3;
        assert_eq!(view.range(800), 0..100);
        view.cursor = 799;
        assert_eq!(view.range(800), 700..800);
        view.cursor = 250;
        assert_eq!(view.range(800), 200..300);
        let report = crate::simulate_netlist(
            "* sweep\nV1 in 0 0\nR1 in out 1k\nR2 out 0 1k\n.dc V1 0 800 1\n.end\n",
            None,
            crate::SolverBackend::Thevenin,
        )
        .unwrap();
        let summary = report.to_json_summary();
        let signal = summary
            .traces
            .iter()
            .find(|t| t.name == "v(out)" && t.points_preview.len() > 1)
            .unwrap();
        let pts = report.trace_points(signal);
        assert_eq!(pts.len(), 801);
        assert!(pts.len() > signal.points_preview.len());
        assert!((pts[251].1 - 125.5).abs() < 1e-4);
    }
}
