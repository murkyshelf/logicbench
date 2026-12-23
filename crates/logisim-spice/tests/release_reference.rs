use logisim_spice::{is_ngspice_available, simulate_netlist, SolverBackend};
use thevenin_types::{SimPlot, SimResult, VectorData};

fn find_plot<'a>(res: &'a SimResult, prefix: &str) -> &'a SimPlot {
    res.plots
        .iter()
        .find(|p| p.name.to_ascii_lowercase().starts_with(prefix))
        .unwrap_or_else(|| {
            panic!(
                "plot '{prefix}' not found in {:?}",
                res.plots.iter().map(|p| &p.name).collect::<Vec<_>>()
            )
        })
}

fn get_op_scalar(res: &SimResult, vec_name: &str) -> f64 {
    let plot = find_plot(res, "op");
    let vec = plot
        .vecs
        .iter()
        .find(|v| v.name.eq_ignore_ascii_case(vec_name))
        .unwrap_or_else(|| panic!("vector '{vec_name}' not found in '{}'", plot.name));
    match &vec.data {
        VectorData::Real(r) => *r.last().expect("empty real vector"),
        VectorData::Complex(c) => c.last().expect("empty complex vector").magnitude(),
    }
}

fn interp_linear(xs: &[f64], ys: &[f64], x: f64) -> f64 {
    assert_eq!(xs.len(), ys.len());
    assert!(!xs.is_empty());
    if x <= xs[0] {
        return ys[0];
    }
    for w in 0..xs.len() - 1 {
        let (x0, x1) = (xs[w], xs[w + 1]);
        if x >= x0 && x <= x1 {
            let span = x1 - x0;
            if span.abs() < 1e-18 {
                return ys[w];
            }
            let t = (x - x0) / span;
            return ys[w] + t * (ys[w + 1] - ys[w]);
        }
    }
    *ys.last().unwrap()
}

#[test]
fn phase4_divider_op_matches_theory() {
    // 12V source across 2k + 3k + 5k = 10k ladder:
    // V(mid) = 12 * (3k + 5k) / 10k = 9.6 V
    // V(out) = 12 * 5k / 10k = 6.0 V
    let deck = "\
* Phase 4 Voltage Divider Reference
V1 in 0 12
R1 in mid 2k
R2 mid out 3k
R3 out 0 5k
.op
.end
";
    let thev = simulate_netlist(deck, None, SolverBackend::Thevenin).unwrap();
    let v_in = get_op_scalar(&thev.result, "v(in)");
    let v_mid = get_op_scalar(&thev.result, "v(mid)");
    let v_out = get_op_scalar(&thev.result, "v(out)");

    assert!((v_in - 12.0).abs() < 1e-6, "v(in)={v_in}");
    assert!((v_mid - 9.6).abs() < 1e-5, "v(mid)={v_mid}, expected 9.6");
    assert!((v_out - 6.0).abs() < 1e-5, "v(out)={v_out}, expected 6.0");

    if is_ngspice_available() {
        let ng = simulate_netlist(deck, None, SolverBackend::NgspiceShared).unwrap();
        let ng_mid = get_op_scalar(&ng.result, "v(mid)");
        let ng_out = get_op_scalar(&ng.result, "v(out)");
        assert!((ng_mid - v_mid).abs() < 1e-5, "ng={ng_mid} vs thev={v_mid}");
        assert!((ng_out - v_out).abs() < 1e-5, "ng={ng_out} vs thev={v_out}");
    }
}

#[test]
fn phase4_rc_transient_matches_theory() {
    // RC step response: V0 = 5V, R = 1k, C = 1uF => tau = 1ms.
    // V(out, t) = V0 * (1 - exp(-t / tau))
    let deck = "\
* Phase 4 RC Transient Reference
V1 in 0 PULSE(0 5 0 1n 1n 10m 20m)
R1 in out 1k
C1 out 0 1u IC=0
.tran 10u 5m
.end
";
    let thev = simulate_netlist(deck, None, SolverBackend::Thevenin).unwrap();
    let plot = find_plot(&thev.result, "tran");
    let time = plot.vecs[0].data.as_real();
    let vout = plot.vector("v(out)").unwrap().data.as_real();
    assert!(time.len() > 50, "expected dense transient samples, got {}", time.len());

    let v0 = 5.0_f64;
    let tau = 1e-3_f64;
    for &t in &[0.5e-3, 1.0e-3, 2.0e-3, 3.0e-3, 5.0e-3] {
        let sim_v = interp_linear(time, vout, t);
        let theory_v = v0 * (1.0 - (-t / tau).exp());
        assert!(
            (sim_v - theory_v).abs() < 0.05,
            "t={t}: sim={sim_v:.4}V vs theory={theory_v:.4}V"
        );
    }

    if is_ngspice_available() {
        let ng = simulate_netlist(deck, None, SolverBackend::NgspiceShared).unwrap();
        let ng_plot = find_plot(&ng.result, "tran");
        let ng_time = ng_plot.vecs[0].data.as_real();
        let ng_vout = ng_plot.vector("v(out)").unwrap().data.as_real();
        for &t in &[1.0e-3, 2.0e-3, 5.0e-3] {
            let v_t = interp_linear(time, vout, t);
            let v_n = interp_linear(ng_time, ng_vout, t);
            assert!(
                (v_t - v_n).abs() < 0.05,
                "tran parity at t={t}: thev={v_t:.4}V vs ng={v_n:.4}V"
            );
        }
    }
}

#[test]
fn phase4_rc_ac_sweep_matches_theory() {
    // First-order RC low-pass: R = 1k, C = 159.1549nF => fc = 1 / (2*pi*R*C) ≈ 1kHz.
    // |H(f)| = 1 / sqrt(1 + (f / fc)^2)
    let r = 1000.0_f64;
    let c = 159.1549e-9_f64;
    let fc = 1.0 / (2.0 * std::f64::consts::PI * r * c);

    let deck = "\
* Phase 4 RC AC Sweep Reference
Vin in 0 AC 1
R1 in out 1k
C1 out 0 159.1549n
.ac dec 20 10 100k
.end
";
    let thev = simulate_netlist(deck, None, SolverBackend::Thevenin).unwrap();
    let plot = find_plot(&thev.result, "ac");
    let freqs = plot.vecs[0].data.magnitude();
    let mags = plot.vector("v(out)").unwrap().data.magnitude();
    assert_eq!(freqs.len(), mags.len());
    assert!(freqs.len() >= 60, "expected >=60 AC points, got {}", freqs.len());

    for (&f, &m) in freqs.iter().zip(mags.iter()) {
        let theory = 1.0 / (1.0 + (f / fc).powi(2)).sqrt();
        assert!(
            (m - theory).abs() < 1e-3,
            "AC mismatch at f={f:.2}Hz: sim={m:.6} vs theory={theory:.6}"
        );
    }

    if is_ngspice_available() {
        let ng = simulate_netlist(deck, None, SolverBackend::NgspiceShared).unwrap();
        let ng_plot = find_plot(&ng.result, "ac");
        let ng_mags = ng_plot.vector("v(out)").unwrap().data.magnitude();
        assert_eq!(ng_mags.len(), mags.len());
        for (i, (&m_t, &m_n)) in mags.iter().zip(ng_mags.iter()).enumerate() {
            assert!(
                (m_t - m_n).abs() < 1e-3,
                "AC parity mismatch at idx={i} (f={}Hz): thev={m_t} vs ng={m_n}",
                freqs[i]
            );
        }
    }
}

#[test]
fn phase4_dc_sweep_matches_theory() {
    // Superposition divider:
    // G1 = 1/2k = 0.5mS (to V1), G2 = 1/3k (to 0), G3 = 1/6k (to V2 = 2V).
    // G_total = 0.5 + 1/3 + 1/6 = 1.0mS.
    // V(out) = 0.5 * V1 + 1/3.
    let deck = "\
* Phase 4 DC Sweep Reference
V1 in 0 0
V2 ref 0 2
R1 in out 2k
R2 out 0 3k
R3 out ref 6k
.dc V1 0 10 0.5
.end
";
    let thev = simulate_netlist(deck, None, SolverBackend::Thevenin).unwrap();
    let plot = find_plot(&thev.result, "dc");
    let sweep = plot.vecs[0].data.as_real();
    let vout = plot.vector("v(out)").unwrap().data.as_real();
    assert_eq!(sweep.len(), 21, "expected 21 DC sweep points (0..10 step 0.5)");
    assert_eq!(vout.len(), sweep.len());

    for (&v_in, &v_sim) in sweep.iter().zip(vout.iter()) {
        let v_theory = 0.5 * v_in + 1.0 / 3.0;
        assert!(
            (v_sim - v_theory).abs() < 1e-5,
            "DC sweep at V1={v_in}: sim={v_sim:.6}V vs theory={v_theory:.6}V"
        );
    }

    if is_ngspice_available() {
        let ng = simulate_netlist(deck, None, SolverBackend::NgspiceShared).unwrap();
        let ng_plot = find_plot(&ng.result, "dc");
        let ng_vout = ng_plot.vector("v(out)").unwrap().data.as_real();
        assert_eq!(ng_vout.len(), vout.len());
        for (i, (&v_t, &v_n)) in vout.iter().zip(ng_vout.iter()).enumerate() {
            assert!(
                (v_t - v_n).abs() < 1e-5,
                "DC sweep parity at idx={i}: thev={v_t} vs ng={v_n}"
            );
        }
    }
}

#[test]
fn phase4_nested_divider_sweep_matches_each_label_and_voltage() {
    let deck = "\
* Supply and load sweep
.param supply=3 load=1k
V1 in 0 {supply}
R1 in out 2k
R2 out 0 {load}
.step param supply list 3 5
.step param load list 1k 4k
.op
.end
";
    let corners = [(3., 1000.), (3., 4000.), (5., 1000.), (5., 4000.)];
    for backend in [SolverBackend::Thevenin, SolverBackend::NgspiceShared] {
        if backend == SolverBackend::NgspiceShared && !is_ngspice_available() {
            continue;
        }
        let report = simulate_netlist(deck, None, backend).unwrap();
        assert_eq!(report.step_labels.len(), corners.len());
        assert_eq!(report.result.plots.len(), corners.len());
        for (i, (supply, load)) in corners.into_iter().enumerate() {
            let label = format!(
                "supply={}, load={}",
                thevenin_types::format_si(supply),
                thevenin_types::format_si(load)
            );
            assert_eq!(report.step_labels[i], label);
            let plot = &report.result.plots[i];
            assert!(plot.name.ends_with(&format!("@step{}[{label}]", i + 1)));
            let samples = plot.vector("v(out)").unwrap().data.as_real();
            assert_eq!(samples.len(), 1);
            let expected = supply * load / (2000.0 + load);
            assert!(
                (samples[0] - expected).abs() < 1e-5,
                "{label}: got {} V, expected {expected} V",
                samples[0]
            );
        }
    }
}
