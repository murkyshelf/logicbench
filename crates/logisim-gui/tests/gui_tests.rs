use logisim_core::Wire;
use logisim_data::prefs::AppPreferences;
use logisim_data::Location;
use logisim_gui::{ActiveTool, CanvasKey, IdeController, MouseBtn};
use std::path::PathBuf;

fn click(ctrl: &mut IdeController, x: f32, y: f32, btn: MouseBtn) {
    ctrl.canvas_mouse_move(x, y, false);
    ctrl.canvas_mouse_press(x, y, btn as u8, false);
    ctrl.canvas_mouse_release(x, y, btn as u8, false);
}

#[test]
fn gui_renders_all_panels_and_tool_windows_offscreen() {
    let fixture = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../logisim-evolution/src/test/resources/fpga/splitter-same-source.circ",
    ));
    let mut ctrl = IdeController::new(&[fixture], AppPreferences::default());
    assert!(ctrl.has_saved_path(), "{}", ctrl.status_msg);
    ctrl.canvas_set_viewport(1200.0, 800.0);
    ctrl.analyze.open = true;
    ctrl.chrono.open = true;
    ctrl.chrono_auto_add();
    ctrl.chrono_step(2);

    let scene = ctrl.build_schematic_scene();
    assert!(!scene.cmds.is_empty(), "expected non-empty schematic scene paint commands");
    let chrono_scene = ctrl.build_chrono_scene(720.0, 260.0);
    assert!(!chrono_scene.cmds.is_empty(), "expected non-empty chronogram paint commands");

    assert_eq!(ctrl.project.current_circuit, "main");
    assert!(!ctrl.circuits_json().is_empty());
    assert!(!ctrl.libraries_json().is_empty());
    assert!(!ctrl.inspector_json().is_empty());
    assert!(!ctrl.analyze_json().is_empty());
    assert!(!ctrl.chrono_json().is_empty());
    assert!(!ctrl.hex_json().is_empty());
    assert!(!ctrl.test_vector_json().is_empty());
    assert!(!ctrl.soc_json().is_empty());
    assert!(!ctrl.fpga_json().is_empty());
    assert!(!ctrl.stats_json().is_empty());
    assert!(!ctrl.prefs_json().is_empty());
}

#[test]
fn place_multiple_gates_then_right_click_or_escape_cancels() {
    let mut ctrl = IdeController::new(&[], AppPreferences::default());
    ctrl.canvas_set_viewport(1200.0, 800.0);
    ctrl.select_component_tool("Gates", "AND Gate");

    click(&mut ctrl, 600.0, 300.0, MouseBtn::Primary);
    assert_eq!(ctrl.project.file.circuits["main"].components.len(), 1);
    assert!(
        matches!(ctrl.canvas.tool, ActiveTool::AddComponent { .. }),
        "Placement tool should remain active so user can place another gate"
    );

    click(&mut ctrl, 700.0, 400.0, MouseBtn::Primary);
    assert_eq!(ctrl.project.file.circuits["main"].components.len(), 2);
    assert!(matches!(ctrl.canvas.tool, ActiveTool::AddComponent { .. }));

    let origin_before = (ctrl.canvas.view.origin_x, ctrl.canvas.view.origin_y);
    click(&mut ctrl, 750.0, 450.0, MouseBtn::Secondary);
    assert_eq!(ctrl.canvas.tool, ActiveTool::Edit, "Right-click should cancel to Edit tool");
    assert_eq!(ctrl.project.file.circuits["main"].components.len(), 2);
    assert_eq!(
        (ctrl.canvas.view.origin_x, ctrl.canvas.view.origin_y),
        origin_before,
        "Cancel right-click should not pan canvas"
    );

    ctrl.select_component_tool("Gates", "AND Gate");
    assert!(matches!(ctrl.canvas.tool, ActiveTool::AddComponent { .. }));
    assert!(ctrl.canvas_key_press(CanvasKey::Escape as u8, ""));
    assert_eq!(ctrl.canvas.tool, ActiveTool::Edit);
}

#[test]
fn wiring_drag_starts_at_press_origin_and_click_to_click_works() {
    let mut ctrl = IdeController::new(&[], AppPreferences::default());
    ctrl.canvas_set_viewport(1200.0, 800.0);
    ctrl.set_mode("wire");

    // Default origin is (120, 120): screen (420, 300) == world (300, 180)
    ctrl.canvas_mouse_move(420.0, 300.0, false);
    ctrl.canvas_mouse_press(420.0, 300.0, MouseBtn::Primary as u8, false);
    ctrl.canvas_mouse_move(440.0, 300.0, false);
    ctrl.canvas_mouse_move(500.0, 300.0, false);
    ctrl.canvas_mouse_release(500.0, 300.0, MouseBtn::Primary as u8, false);

    assert_eq!(
        ctrl.project.file.circuits["main"].wires,
        vec![Wire::new(Location::new(300, 180), Location::new(380, 180))],
        "Wire drag should anchor at press origin (300, 180)"
    );

    // Click-to-click wiring: click (420, 340) then click (500, 340)
    click(&mut ctrl, 420.0, 340.0, MouseBtn::Primary);
    click(&mut ctrl, 500.0, 340.0, MouseBtn::Primary);
    assert_eq!(ctrl.project.file.circuits["main"].wires.len(), 2);
}

#[test]
fn edit_mode_dragging_on_pin_draws_wire_without_moving_gate() {
    let mut ctrl = IdeController::new(&[], AppPreferences::default());
    ctrl.canvas_set_viewport(1200.0, 800.0);

    let and_f = ctrl.project.registry.get(Some("Gates"), "AND Gate").unwrap();
    let gate_loc = Location::new(400, 200);
    let attrs = and_f.default_attributes();
    ctrl.project.apply_edit("main", |circ| {
        circ.add_component(and_f, gate_loc, attrs);
    });
    assert_eq!(ctrl.canvas.tool, ActiveTool::Edit);

    // Gate output pin at world (400, 200) -> screen (520, 320)
    ctrl.canvas_mouse_move(520.0, 320.0, false);
    ctrl.canvas_mouse_press(520.0, 320.0, MouseBtn::Primary as u8, false);
    ctrl.canvas_mouse_move(540.0, 320.0, false);
    ctrl.canvas_mouse_move(600.0, 320.0, false);
    ctrl.canvas_mouse_release(600.0, 320.0, MouseBtn::Primary as u8, false);

    assert_eq!(
        ctrl.project.file.circuits["main"].components[0].location, gate_loc,
        "Gate should stay stationary when dragging from its pin in Edit mode"
    );
    assert_eq!(
        ctrl.project.file.circuits["main"].wires,
        vec![Wire::new(Location::new(400, 200), Location::new(480, 200))],
        "Dragging from pin in Edit mode should draw a wire cleanly"
    );
}

#[test]
fn kicad_freecad_workbench_features_and_diagnostics_work() {
    let mut ctrl = IdeController::new(&[], AppPreferences::default());
    ctrl.canvas_set_viewport(1100.0, 760.0);

    // 1. Sheet summary inspector when empty + grouped properties when gate placed
    let sheet_insp = ctrl.inspector_json();
    assert!(sheet_insp.contains("Sheet Properties"), "expected Sheet Summary group: {sheet_insp}");

    let and_f = ctrl.project.registry.get(Some("Gates"), "AND Gate").unwrap();
    let attrs = and_f.default_attributes();
    ctrl.project.apply_edit("main", |circ| {
        circ.add_component(and_f, Location::new(300, 200), attrs);
    });
    // Select gate -> grouped inspector & floating inputs detected by ERC diagnostics
    ctrl.canvas_mouse_press(400.0, 320.0, MouseBtn::Primary as u8, false);
    ctrl.canvas_mouse_release(400.0, 320.0, MouseBtn::Primary as u8, false);
    let gate_insp = ctrl.inspector_json();
    assert!(gate_insp.contains("Geometry & Appearance"));
    assert!(gate_insp.contains("Electrical & Logic"));

    let (erc_cnt, erc_items) = ctrl.diagnostics_report();
    assert!(erc_cnt >= 2, "expected floating input ERC warnings on unconnected AND gate, got {erc_cnt}");
    assert!(erc_items.iter().any(|i| i.code == "ERC-FLT"));

    // 2. Sheet tabs + add/close tab
    ctrl.add_circuit("alu_4");
    let tabs = ctrl.sheet_tabs_json();
    assert!(tabs.contains("alu_4") && tabs.contains("main"));
    ctrl.close_sheet_tab("alu_4");
    assert_eq!(ctrl.project.current_circuit, "main");

    // 3. Zoom/pan invariants, optional CAD overlays & hover delta during wiring
    assert!((ctrl.canvas.view.zoom - 1.0).abs() < 1e-4, "empty circuit should start at 100% zoom");

    // Wheel zoom around cursor (600, 400) keeps underlying world point pinned under cursor
    let world_before = ctrl.canvas.view.screen_to_world(600.0, 400.0);
    assert!(ctrl.canvas_wheel(600.0, 400.0, 120.0));
    let world_after = ctrl.canvas.view.screen_to_world(600.0, 400.0);
    assert!((world_before.0 - world_after.0).abs() < 0.01 && (world_before.1 - world_after.1).abs() < 0.01);

    // Middle-mouse drag pans origin by exact screen delta
    let origin_pre_pan = (ctrl.canvas.view.origin_x, ctrl.canvas.view.origin_y);
    ctrl.canvas_mouse_press(500.0, 300.0, MouseBtn::Middle as u8, false);
    ctrl.canvas_mouse_move(545.0, 325.0, false);
    ctrl.canvas_mouse_release(545.0, 325.0, MouseBtn::Middle as u8, false);
    assert!((ctrl.canvas.view.origin_x - (origin_pre_pan.0 + 45.0)).abs() < 0.01);
    assert!((ctrl.canvas.view.origin_y - (origin_pre_pan.1 + 25.0)).abs() < 0.01);

    // Fit on a small circuit never shrinks below 100%
    ctrl.canvas.fit_circuit_to_view(&ctrl.project);
    assert!((ctrl.canvas.view.zoom - 1.0).abs() < 1e-4, "small circuit fit should remain at 100% zoom, got {}", ctrl.canvas.view.zoom);

    ctrl.set_mode("wire");
    ctrl.canvas_mouse_move(420.0, 300.0, false);
    ctrl.canvas_mouse_press(420.0, 300.0, MouseBtn::Primary as u8, false);
    ctrl.canvas_mouse_move(470.0, 320.0, false);
    assert!(ctrl.hover_delta_text().contains("+50"), "expected dX delta during wiring, got {}", ctrl.hover_delta_text());
    ctrl.toggle_canvas_opt("sheet");
    ctrl.toggle_canvas_opt("rulers");
    let scene = ctrl.build_schematic_scene();
    assert!(scene.cmds.iter().any(|c| c.text.contains("SHEET: main")));
    assert!(scene.cmds.iter().any(|c| c.text == "10u"));

    // 4. Simulation state JSON, command launcher filter, dialog discovery & PLA status feedback
    let sim_state = ctrl.sim_state_json();
    assert!(sim_state.contains("IDLE"));
    let cmds = ctrl.command_items_json("AND Gate");
    assert!(cmds.contains("AND Gate"));
    let all_cmds = ctrl.command_items_json("Open ");
    for key in ["dlg:analyze", "dlg:chrono", "dlg:hex", "dlg:tv", "dlg:fpga", "dlg:soc", "dlg:stats", "dlg:pla", "dlg:prefs"] {
        assert!(all_cmds.contains(key), "missing dialog command '{key}' in {all_cmds}");
    }
    assert!(!ctrl.apply_pla("00 1"));
    assert!(ctrl.dialog_status.contains("Select a PLA component"));
    ctrl.focus_world_point(300, 200);
}

#[test]
fn controller_ltspice_workflow_and_analog_render() {
    let mut ctrl = IdeController::new(&[], AppPreferences::default());
    ctrl.canvas_set_viewport(1200.0, 800.0);

    // Ensure Analog library is indexed in UI libraries JSON
    let libs_json = ctrl.libraries_json();
    assert!(libs_json.contains("\"id\":\"Analog\""), "Analog library missing from {libs_json}");

    // Run direct deck simulation and verify structured waveform/OP summary JSON
    let deck = "* GUI SPICE Deck\nV1 in 0 10\nR1 in out 1k\nR2 out 0 4k\n.op\n.end\n";
    ctrl.spice_simulate_deck(deck, "thevenin");
    let json = ctrl.spice_json();
    assert!(json.contains("\"ok\":true"), "spice_json failed: {json}");
    assert!(json.contains("v(out)"), "v(out) missing in {json}");

    // Place Analog components via active tool and verify clean scene rendering + ERC reporting
    ctrl.select_component_tool("Analog", "Resistor");
    click(&mut ctrl, 500.0, 300.0, MouseBtn::Primary);
    ctrl.select_component_tool("Analog", "Op-Amp");
    click(&mut ctrl, 640.0, 300.0, MouseBtn::Primary);
    let scene = ctrl.build_schematic_scene();
    assert!(!scene.cmds.is_empty());

    let (_, erc) = ctrl.diagnostics_report();
    assert!(
        erc.iter().any(|i| i.code == "SPICE-GND"),
        "expected missing SPICE ground diagnostic in {:?}",
        erc.iter().map(|i| &i.code).collect::<Vec<_>>()
    );
}


#[test]
fn drafting_grid_keeps_major_reference_points_when_zoomed_out() {
    use logisim_gui::render::{paint_grid, PaintScene, ViewTransform};
    let mut scene = PaintScene::default();
    let mut view = ViewTransform { origin_x: 0., origin_y: 0., zoom: 1. };
    paint_grid(&mut scene, 100., 100., view, true);
    assert_eq!(scene.cmds.len(), 2);
    assert_eq!(scene.cmds[1].pts_len, 9);

    view.zoom = 0.25;
    let mut scene = PaintScene::default();
    paint_grid(&mut scene, 100., 100., view, true);
    assert_eq!(scene.cmds.len(), 1);
    assert_eq!(scene.pts.len(), 81);
    assert!(scene.pts.iter().any(|pt| pt.x == 12.5 && pt.y == 12.5));
}


#[test]
fn switching_circuit_cancels_pending_wire_but_reselecting_current_circuit_does_not() {
    let mut ctrl = IdeController::new(&[], AppPreferences::default());
    ctrl.add_circuit("secondary");
    let anchor = Location::new(10, 20);
    ctrl.canvas.wire_anchor = Some(anchor);

    ctrl.switch_circuit("secondary");
    assert_eq!(ctrl.canvas.wire_anchor, Some(anchor));

    ctrl.switch_circuit("main");
    assert_eq!(ctrl.project.current_circuit, "main");
    assert!(ctrl.canvas.wire_anchor.is_none());
}

#[test]
fn moving_a_wired_gate_uses_only_the_final_drag_position() {
    fn run_drag(path: &[(f32, f32)]) -> Vec<Wire> {
        let mut ctrl = IdeController::new(&[], AppPreferences::default());
        ctrl.prefs.move_keep_connect = true;
        let gate = ctrl.project.registry.get(Some("Gates"), "AND Gate").unwrap();
        let start = Location::new(400, 200);
        let wire = Wire::new(start, Location::new(480, 200));
        ctrl.project.apply_edit("main", |circuit| {
            circuit.add_component(gate.clone(), start, gate.default_attributes());
            circuit.wires.push(wire);
        });

        ctrl.canvas_mouse_press(495., 320., MouseBtn::Primary as u8, false);
        for &(x, y) in path {
            ctrl.canvas_mouse_move(x, y, false);
            assert_eq!(ctrl.project.file.circuits["main"].wires, [wire]);
            assert_eq!(ctrl.project.file.circuits["main"].components[0].location, start);
        }
        ctrl.canvas_mouse_release(465., 370., MouseBtn::Primary as u8, false);
        let circuit = &ctrl.project.file.circuits["main"];
        let end = Location::new(370, 250);
        assert_eq!(circuit.components[0].location, end);
        assert!(circuit.wires.iter().any(|wire| wire.e0 == end || wire.e1 == end));
        let final_wires = circuit.wires.clone();
        assert!(ctrl.project.undo());
        assert_eq!(ctrl.project.file.circuits["main"].components[0].location, start);
        assert_eq!(ctrl.project.file.circuits["main"].wires, [wire]);
        final_wires
    }

    assert_eq!(
        run_drag(&[(465., 370.)]),
        run_drag(&[(495., 400.), (565., 400.), (565., 370.), (465., 370.)]),
    );
}

#[test]
fn inspector_rejects_invalid_input_without_adding_an_undo_step() {
    let mut ctrl = IdeController::new(&[], AppPreferences::default());
    ctrl.select_component_tool("Gates", "AND Gate");
    click(&mut ctrl, 490., 350., MouseBtn::Primary);
    let old = ctrl.project.file.circuits["main"].components[0].attrs.clone();

    assert!(ctrl.set_inspector_attribute("inputs", "too many").is_err());
    assert!(ctrl.set_inspector_attribute("inputs", "999").is_err());
    assert_eq!(ctrl.project.file.circuits["main"].components[0].attrs, old);

    ctrl.set_inspector_attribute("inputs", "3").unwrap();
    ctrl.set_inspector_attribute("inputs", "3").unwrap();
    assert_eq!(ctrl.project.file.circuits["main"].components[0].attrs.get_int("inputs", 0), 3);
    assert!(ctrl.project.undo());
    assert_eq!(ctrl.project.file.circuits["main"].components[0].attrs, old);
    assert!(ctrl.project.undo());
    assert!(ctrl.project.file.circuits["main"].components.is_empty());
}

#[test]
fn fifo_verdicts_navigate_live_nets_and_invalidate_after_edit() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/fifo");
    let mut ctrl = IdeController::new(&[root.join("elastic_fifo.circ")], AppPreferences::default());
    ctrl.tv_run(include_str!("../../../examples/fifo/fifo_fail.vec"));
    let report = ctrl.tv.report.as_ref().expect(&ctrl.tv.error);
    assert_eq!((report.passed_rows, report.total_rows), (4, 6));
    let failures: Vec<_> = report.failures.iter().map(|f| (f.seq, f.pin_name.as_str())).collect();
    assert_eq!(failures, [(4, "in_ready"), (6, "out_data")]);
    let data = ctrl.tv.traces.iter().position(|t| t.name == "out_data").unwrap();
    assert_eq!(ctrl.tv.traces[data].samples[5].to_display_string(), "1010");
    ctrl.switch_circuit("fifo_ctrl");
    assert!(ctrl.focus_trace(data, 5));
    assert_eq!(ctrl.project.current_circuit, "main");
    assert_eq!(ctrl.canvas.selected_comps.len(), 1);
    assert_eq!(ctrl.canvas.selected_wires.len(), 1);
    ctrl.add_circuit("other");
    assert!(!ctrl.focus_trace(data, 5));
    ctrl.switch_circuit("main");
    ctrl.tv_run(include_str!("../../../examples/fifo/fifo_pass.vec"));
    let report = ctrl.tv.report.as_ref().expect(&ctrl.tv.error);
    assert_eq!((report.passed_rows, report.total_rows), (13, 13));
    ctrl.tv_run("bad\n1");
    assert!(ctrl.tv.report.is_none() && ctrl.tv.traces.is_empty() && !ctrl.tv.error.is_empty());
}

#[test]
fn clipboard_recovery_and_replay_preserve_fifo() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("test.circ");
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"),"/../../examples/fifo/elastic_fifo.circ"), &path).unwrap();
    let open = || IdeController::new(std::slice::from_ref(&path), AppPreferences::default());
    let mut ctrl = open();
    ctrl.tv_run(include_str!("../../../examples/fifo/fifo_fail.vec"));
    let original = ctrl.project.file.circuits["main"].components.len();
    ctrl.select_all();
    assert!(ctrl.copy_selection());
    ctrl.paste_selection();
    assert_eq!(ctrl.project.file.circuits["main"].components.len(), original * 2);
    assert!(ctrl.project.undo());
    assert_eq!(ctrl.project.file.circuits["main"].components.len(), original);
    assert!(ctrl.project.redo());
    ctrl.autosave().unwrap();
    let run = temp.path().join("run");
    ctrl.export_vector_run(&run).unwrap();
    assert!(ctrl.export_vector_run(&run).is_err());
    let mut replay = IdeController::new(&[run.join("design.circ")], AppPreferences::default());
    replay.tv_run(&std::fs::read_to_string(run.join("test.vec")).unwrap());
    assert_eq!(replay.tv.report.unwrap().failures, ctrl.tv.report.unwrap().failures);
    let mut recovered = open();
    assert_eq!(recovered.project.file.circuits["main"].components.len(), original);
    recovered.recover().unwrap();
    assert_eq!(recovered.project.file.circuits["main"].components.len(), original * 2);
    assert!(recovered.project.dirty);
    assert!(recovered.save_current());
    assert!(!recovered.recovery_path().unwrap().exists());
}

#[test]
fn raw_import_exports_real_samples_without_a_deck() {
    let temp = tempfile::tempdir().unwrap();
    let raw = temp.path().join("sweep.raw");
    let csv = temp.path().join("sweep.csv");
    let mut ctrl = IdeController::new(&[], AppPreferences::default());
    ctrl.spice_simulate_deck("* sweep\nV1 in 0 0\nR1 in out 1k\nR2 out 0 1k\n.dc V1 0 4 1\n.end\n", "thevenin");
    assert!(ctrl.spice_export_raw(raw.to_str().unwrap()), "{}", ctrl.dialog_status);
    let mut viewer = IdeController::new(&[], AppPreferences::default());
    assert!(viewer.spice_load_raw(raw.to_str().unwrap()));
    assert!(viewer.spice_export_csv(csv.to_str().unwrap()), "{}", viewer.dialog_status);
    let data = std::fs::read_to_string(&csv).unwrap();
    assert!(data.contains("v(out)") && data.lines().count() >= 6, "{data}");
    assert!(!viewer.spice_export_csv(csv.to_str().unwrap()));
    assert_eq!(std::fs::read_to_string(&csv).unwrap(), data);
}

#[test]
fn nested_instance_breadcrumb_restores_view_and_prevents_cycles() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/fifo/elastic_fifo.circ");
    let mut ctrl = IdeController::new(&[path], AppPreferences::default());
    ctrl.canvas_set_viewport(800.,600.);
    let view = ctrl.canvas.view;
    let child = |ctrl: &IdeController| ctrl.project.file.circuits[&ctrl.project.current_circuit]
        .components.iter().find(|c| c.factory.subcircuit_name(&c.attrs).is_some()).unwrap().id;
    let id = child(&ctrl);
    ctrl.enter_instance(id);
    ctrl.enter_instance(child(&ctrl));
    assert_eq!(ctrl.circuit_stack, ["main","elastic_fifo_1entry","fifo_ctrl"]);
    ctrl.place_subcircuit("main");
    assert!(matches!(ctrl.canvas.tool, ActiveTool::Edit));
    ctrl.navigate_breadcrumb(0);
    assert_eq!(ctrl.circuit_stack, ["main"]);
    assert_eq!(ctrl.canvas.view, view);
    assert_eq!(ctrl.canvas.selected_comps, [id.0]);
}

#[test]
fn fifo_probe_samples_nested_controller_output() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/fifo/elastic_fifo.circ");
    let mut ctrl = IdeController::new(&[path], AppPreferences::default());
    ctrl.tv_run(include_str!("../../../examples/fifo/fifo_fail.vec"));
    for name in ["main","elastic_fifo_1entry"] {
        let id = ctrl.project.file.circuits[name].components.iter()
            .find(|c| c.factory.subcircuit_name(&c.attrs).is_some()).unwrap().id;
        ctrl.enter_instance(id);
    }
    ctrl.canvas.selected_comps = vec![ctrl.project.file.circuits["fifo_ctrl"].components.iter()
        .find(|c| c.label() == "out_valid").unwrap().id.0];
    ctrl.probe_selection().unwrap();
    let nested = ctrl.tv.traces.last().unwrap();
    assert_eq!(nested.instances.len(), 2);
    assert_eq!(nested.samples,ctrl.tv.traces.iter().find(|t|t.name=="out_valid").unwrap().samples);
    assert_eq!(ctrl.project.current_circuit,"fifo_ctrl");
}
