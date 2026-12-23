//! Release performance verification against the proposed budgets in `RELEASE_STATUS.md`.
//!
//! Run with:
//! ```sh
//! cargo test --release --locked -p logisim-gui --test performance -- --ignored --nocapture
//! ```
//!
//! ## Scope
//! - **Open 10,000-component schematic**: measures `IdeController::new` (1 warmup + 20 samples,
//!   reporting p95) on a deterministic 10,000-gate `.circ` fixture generated in O(n) time.
//!   Proposed budget: `< 2000 ms`.
//! - **Drag + paint-scene**: measures `canvas_mouse_move` + `build_schematic_scene` (1 warmup + 20
//!   samples, reporting p95) while dragging a gate in the 10,000-component schematic at 1200x800.
//!   Proposed budget: `< 50 ms`.
//! - **Analog navigation**: pan and zoom a 100,000-sample RAW trace using the inspector's
//!   trace extraction and visible range logic. Budget: p95 `< 50 ms`.
//! - **100 repeated vector runs & Linux RSS growth**: runs `tv_run` 100 times on a deterministic
//!   FIFO and 13-row test vector (replacing results each run) and reports `VmRSS` growth from
//!   `/proc/self/status` between run 1 and run 100. Proposed budget: `< 50 MiB`.
//!
//! ## Out of scope
//! - Digital signal history, GPUI event dispatch and waveform rendering are excluded.
//! - **OS/GPU window rasterization** is not covered; `build_schematic_scene` measures offscreen
//!   `PaintScene` construction via the public controller API.

use logisim_data::prefs::AppPreferences;
use logisim_gui::{IdeController, MouseBtn};
use logisim_spice::trace::TraceWindow;
use std::fmt::Write as _;
use std::hint::black_box;
use std::time::{Duration, Instant};

const GRID_COLS: usize = 100;
const GRID_ROWS: usize = 100;
const WARMUP_RUNS: usize = 1;
const TIMED_SAMPLES: usize = 20;
const VECTOR_REPEAT_RUNS: usize = 100;

/// Generates a deterministic 10,000-component `.circ` XML document in O(n) time.
fn generate_10k_schematic_circ() -> String {
    let total_comps = GRID_COLS * GRID_ROWS;
    let mut xml = String::with_capacity(total_comps * 140 + 512);
    xml.push_str(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <project source=\"5.2.0-dev\" version=\"1.0\">\n\
         \x20 <lib desc=\"#Wiring\" name=\"0\"/>\n\
         \x20 <lib desc=\"#Gates\" name=\"1\"/>\n\
         \x20 <main name=\"main\"/>\n\
         \x20 <circuit name=\"main\">\n\
         \x20   <a name=\"circuit\" val=\"main\"/>\n",
    );

    for row in 0..GRID_ROWS {
        let y = 200 + (row as i32) * 60;
        for col in 0..GRID_COLS {
            let x = 400 + (col as i32) * 100;
            let _ = writeln!(
                xml,
                "    <comp lib=\"1\" loc=\"({x},{y})\" name=\"AND Gate\">\n\
                 \x20     <a name=\"inputs\" val=\"2\"/>\n\
                 \x20     <a name=\"size\" val=\"30\"/>\n\
                 \x20   </comp>"
            );
            if col > 0 {
                let prev_x = x - 100;
                let in_x = x - 30;
                let in_y = y - 10;
                let _ = writeln!(
                    xml,
                    "    <wire from=\"({prev_x},{y})\" to=\"({in_x},{y})\"/>"
                );
                let _ = writeln!(
                    xml,
                    "    <wire from=\"({in_x},{y})\" to=\"({in_x},{in_y})\"/>"
                );
            }
        }
    }

    xml.push_str("  </circuit>\n</project>\n");
    xml
}

fn p95_duration(samples: &[Duration]) -> Duration {
    assert!(!samples.is_empty());
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let idx = ((sorted.len() as f64) * 0.95).ceil() as usize;
    sorted[idx.saturating_sub(1).min(sorted.len() - 1)]
}

fn waveform_navigation_p95(ctrl: &mut IdeController, path: &std::path::Path) -> Duration {
    const N: usize = 100_000;
    let mut raw = format!(
        "Title: Navigation\nPlotname: Transient Analysis\nFlags: real\nNo. Variables: 2\n\
         No. Points: {N}\nVariables:\n\t0\ttime\ttime\n\t1\tv(out)\tvoltage\nBinary:\n"
    )
    .into_bytes();
    for i in 0..N {
        raw.extend_from_slice(&(i as f64).to_le_bytes());
        raw.extend_from_slice(&((i % 101) as f64).to_le_bytes());
    }
    std::fs::write(path, raw).unwrap();
    assert!(
        ctrl.spice_load_raw(path.to_str().unwrap()),
        "{}",
        ctrl.spice.status
    );
    let report = ctrl.spice.report.as_ref().unwrap();
    let summary = report.to_json_summary();
    let trace = &summary.traces[0];
    let mut view = TraceWindow::default();
    let mut samples = Vec::with_capacity(TIMED_SAMPLES);
    for i in 0..WARMUP_RUNS + TIMED_SAMPLES {
        let t0 = Instant::now();
        view.cursor = (view.cursor + view.range(N).len() / 4) % N;
        view.zoom = (i % 5) as u32;
        let points = report.trace_points(trace);
        let range = view.range(points.len());
        black_box(&points[range.clone()]);
        let elapsed = t0.elapsed();
        assert_eq!(points.len(), N);
        assert!(range.contains(&view.cursor));
        assert_eq!(
            points[view.cursor],
            (view.cursor as f64, (view.cursor % 101) as f64)
        );
        if i >= WARMUP_RUNS {
            samples.push(elapsed);
        }
    }
    p95_duration(&samples)
}

fn read_linux_rss_bytes() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
                return Some(kb * 1024);
            }
        }
        None
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

#[test]
#[ignore = "release performance benchmark; run with --release -- --ignored --nocapture"]
fn release_performance_budgets() {
    let temp = tempfile::tempdir().expect("create tempdir");
    let schematic_path = temp.path().join("schematic_10k.circ");
    std::fs::write(&schematic_path, generate_10k_schematic_circ()).expect("write 10k schematic");

    // 1. Open 10,000-component schematic: 1 warmup + 20 timed samples.
    for _ in 0..WARMUP_RUNS {
        let ctrl = IdeController::new(
            std::slice::from_ref(&schematic_path),
            AppPreferences::default(),
        );
        assert_eq!(
            ctrl.project.file.circuits["main"].components.len(),
            GRID_COLS * GRID_ROWS
        );
        black_box(&ctrl);
    }

    let mut open_samples = Vec::with_capacity(TIMED_SAMPLES);
    let mut last_ctrl = None;
    for _ in 0..TIMED_SAMPLES {
        let t0 = Instant::now();
        let ctrl = IdeController::new(
            std::slice::from_ref(&schematic_path),
            AppPreferences::default(),
        );
        let elapsed = t0.elapsed();
        assert_eq!(
            ctrl.project.file.circuits["main"].components.len(),
            GRID_COLS * GRID_ROWS
        );
        open_samples.push(elapsed);
        last_ctrl = Some(ctrl);
    }
    let open_p95 = p95_duration(&open_samples);

    // 2. Drag + paint-scene on the 10,000-component schematic: 1 warmup + 20 timed samples.
    let mut ctrl = last_ctrl.expect("controller from open phase");
    ctrl.canvas_set_viewport(1200.0, 800.0);
    // Start midway through the first 30-unit gate, clear of pins and wire endpoints.
    let (x, y) = ctrl.canvas.view.world_to_screen(385.0, 200.0);
    let step = ctrl.canvas.view.zoom * 10.0;
    ctrl.canvas_mouse_move(x, y, false);
    ctrl.canvas_mouse_press(x, y, MouseBtn::Primary as u8, false);
    assert!(
        ctrl.canvas.dragging_selection,
        "expected gate selection drag"
    );
    assert_eq!(ctrl.canvas.selected_comps.len(), 1);

    // Warmup drag step + paint-scene (alternating snapped x guarantees drag_offset changes each step).
    ctrl.canvas_mouse_move(x + step, y, false);
    let warmup_scene = ctrl.build_schematic_scene();
    assert!(!warmup_scene.cmds.is_empty());
    black_box(&warmup_scene);

    let mut drag_paint_samples = Vec::with_capacity(TIMED_SAMPLES);
    for i in 0..TIMED_SAMPLES {
        let target_x = x + if i % 2 == 0 { 2.0 * step } else { step };
        let t0 = Instant::now();
        ctrl.canvas_mouse_move(target_x, y, false);
        let scene = ctrl.build_schematic_scene();
        let elapsed = t0.elapsed();
        assert!(!scene.cmds.is_empty());
        black_box(&scene);
        drag_paint_samples.push(elapsed);
    }
    ctrl.canvas_mouse_release(x + step, y, MouseBtn::Primary as u8, false);
    let drag_paint_p95 = p95_duration(&drag_paint_samples);
    drop(ctrl);

    // 3. 100 repeated vector runs with results replaced & Linux RSS growth.
    let vec_path = temp.path().join("vector_dut.circ");
    std::fs::write(
        &vec_path,
        include_str!("../../../examples/fifo/elastic_fifo.circ"),
    )
    .unwrap();
    let vec_text = include_str!("../../../examples/fifo/fifo_pass.vec");
    let mut vec_ctrl =
        IdeController::new(std::slice::from_ref(&vec_path), AppPreferences::default());

    let mut baseline_rss: Option<u64> = None;
    let mut final_rss: Option<u64> = None;
    let mut vec_samples = Vec::with_capacity(VECTOR_REPEAT_RUNS);
    for run in 0..VECTOR_REPEAT_RUNS {
        let t0 = Instant::now();
        vec_ctrl.tv_run(vec_text);
        vec_samples.push(t0.elapsed());
        let report = vec_ctrl.tv.report.as_ref().expect(&vec_ctrl.tv.error);
        assert!(report.passed(), "vector run {run} failed");
        if run == 0 {
            baseline_rss = read_linux_rss_bytes();
        }
        if run + 1 == VECTOR_REPEAT_RUNS {
            final_rss = read_linux_rss_bytes();
        }
    }
    let vec_p95 = p95_duration(&vec_samples);
    let waveform_p95 = waveform_navigation_p95(&mut vec_ctrl, &temp.path().join("trace.raw"));

    eprintln!(
        "open_10k_p95_ms={:.2} (budget < 2000.00 ms)",
        open_p95.as_secs_f64() * 1000.0
    );
    eprintln!(
        "drag_paint_scene_10k_p95_ms={:.2} (budget < 50.00 ms)",
        drag_paint_p95.as_secs_f64() * 1000.0
    );
    eprintln!(
        "vector_100x_p95_ms={:.2}, runs={VECTOR_REPEAT_RUNS}",
        vec_p95.as_secs_f64() * 1000.0
    );
    eprintln!(
        "analog_navigation_100k_p95_ms={:.2} (budget < 50.00 ms)",
        waveform_p95.as_secs_f64() * 1000.0
    );
    match (baseline_rss, final_rss) {
        (Some(base), Some(end)) => {
            let growth_mib = (end.saturating_sub(base)) as f64 / (1024.0 * 1024.0);
            eprintln!(
                "linux_rss_growth_mib={growth_mib:.2} (baseline_mib={:.2}, final_mib={:.2}, budget < 50.00 MiB)",
                base as f64 / (1024.0 * 1024.0),
                end as f64 / (1024.0 * 1024.0)
            );
            assert!(growth_mib < 50.0, "RSS growth was {growth_mib:.2} MiB");
        }
        _ => {
            assert!(!cfg!(target_os = "linux"), "could not measure Linux RSS");
            eprintln!("linux_rss_growth_mib=n/a (non-Linux)");
        }
    }
    assert!(open_p95 < Duration::from_secs(2), "open p95 {open_p95:?}");
    assert!(
        drag_paint_p95 < Duration::from_millis(50),
        "drag p95 {drag_paint_p95:?}"
    );
    assert!(
        waveform_p95 < Duration::from_millis(50),
        "navigation p95 {waveform_p95:?}"
    );
}
