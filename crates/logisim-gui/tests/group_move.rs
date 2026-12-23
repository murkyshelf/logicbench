use logisim_core::Wire;
use logisim_data::prefs::AppPreferences;
use logisim_data::Location;
use logisim_gui::{IdeController, MouseBtn};
use tempfile::tempdir;

fn w2s(ctrl: &IdeController, loc: Location) -> (f32, f32) {
    ctrl.canvas.view.world_to_screen(loc.x as f32, loc.y as f32)
}

fn drag_world(ctrl: &mut IdeController, from: Location, to: Location) {
    let (sx0, sy0) = w2s(ctrl, from);
    let (sx1, sy1) = w2s(ctrl, to);
    ctrl.canvas_mouse_move(sx0, sy0, false);
    ctrl.canvas_mouse_press(sx0, sy0, MouseBtn::Primary as u8, false);
    ctrl.canvas_mouse_move(sx1, sy1, false);
    ctrl.canvas_mouse_release(sx1, sy1, MouseBtn::Primary as u8, false);
}

fn sorted_wire_endpoints(wires: &[Wire]) -> Vec<(Location, Location)> {
    let mut out: Vec<(Location, Location)> = wires.iter().map(|w| (w.e0, w.e1)).collect();
    out.sort_by_key(|(a, b)| (a.x, a.y, b.x, b.y));
    out
}

fn has_wire_endpoint(wires: &[Wire], pt: Location) -> bool {
    wires.iter().any(|w| w.e0 == pt || w.e1 == pt)
}

#[test]
fn repeated_connected_group_moves_undo_redo_save_and_reopen() {
    let mut ctrl = IdeController::new(&[], AppPreferences::default());
    ctrl.canvas_set_viewport(1200.0, 800.0);
    ctrl.prefs.move_keep_connect = true;

    let and_f = ctrl.project.registry.get(Some("Gates"), "AND Gate").unwrap();
    let or_f = ctrl.project.registry.get(Some("Gates"), "OR Gate").unwrap();

    let loc_a0 = Location::new(200, 200);
    let loc_b0 = Location::new(200, 320);
    let loc_c0 = Location::new(450, 260);

    let initial_wires = vec![
        Wire::new(loc_a0, Location::new(400, 200)),
        Wire::new(Location::new(400, 200), Location::new(400, 240)),
        Wire::new(loc_b0, Location::new(400, 320)),
        Wire::new(Location::new(400, 320), Location::new(400, 280)),
    ];

    let (mut id_a, mut id_b, mut id_c) = (None, None, None);
    ctrl.project.apply_edit("main", |circ| {
        id_a = Some(circ.add_component(and_f.clone(), loc_a0, and_f.default_attributes()));
        id_b = Some(circ.add_component(or_f.clone(), loc_b0, or_f.default_attributes()));
        id_c = Some(circ.add_component(and_f.clone(), loc_c0, and_f.default_attributes()));
        for &w in &initial_wires {
            circ.add_wire(w);
        }
    });
    let (id_a, id_b, id_c) = (id_a.unwrap(), id_b.unwrap(), id_c.unwrap());

    // Box-select the two source gates while leaving the downstream gate unselected.
    drag_world(&mut ctrl, Location::new(130, 160), Location::new(230, 360));
    assert_eq!(ctrl.canvas.selected_comps.len(), 2);
    assert!(ctrl.canvas.selected_comps.contains(&id_a.0));
    assert!(ctrl.canvas.selected_comps.contains(&id_b.0));
    assert!(!ctrl.canvas.selected_comps.contains(&id_c.0));

    let comp_loc = |c: &IdeController, id| {
        c.project.file.circuits["main"]
            .get_component(id)
            .expect("component should exist")
            .location
    };

    // Move 1: (+30, -40) by dragging on gate A's body away from its pins.
    drag_world(&mut ctrl, Location::new(175, 200), Location::new(205, 160));
    let loc_a1 = Location::new(230, 160);
    let loc_b1 = Location::new(230, 280);
    assert_eq!(comp_loc(&ctrl, id_a), loc_a1);
    assert_eq!(comp_loc(&ctrl, id_b), loc_b1);
    assert_eq!(comp_loc(&ctrl, id_c), loc_c0);
    let wires_1 = sorted_wire_endpoints(&ctrl.project.file.circuits["main"].wires);
    assert!(has_wire_endpoint(&ctrl.project.file.circuits["main"].wires, loc_a1));
    assert!(has_wire_endpoint(&ctrl.project.file.circuits["main"].wires, loc_b1));
    assert!(has_wire_endpoint(&ctrl.project.file.circuits["main"].wires, Location::new(400, 240)));
    assert!(has_wire_endpoint(&ctrl.project.file.circuits["main"].wires, Location::new(400, 280)));

    // Move 2: (+20, +50) on the still-selected group.
    drag_world(&mut ctrl, Location::new(205, 160), Location::new(225, 210));
    let loc_a2 = Location::new(250, 210);
    let loc_b2 = Location::new(250, 330);
    assert_eq!(comp_loc(&ctrl, id_a), loc_a2);
    assert_eq!(comp_loc(&ctrl, id_b), loc_b2);
    assert_eq!(comp_loc(&ctrl, id_c), loc_c0);
    let wires_2 = sorted_wire_endpoints(&ctrl.project.file.circuits["main"].wires);
    assert!(has_wire_endpoint(&ctrl.project.file.circuits["main"].wires, loc_a2));
    assert!(has_wire_endpoint(&ctrl.project.file.circuits["main"].wires, loc_b2));
    assert!(has_wire_endpoint(&ctrl.project.file.circuits["main"].wires, Location::new(400, 240)));
    assert!(has_wire_endpoint(&ctrl.project.file.circuits["main"].wires, Location::new(400, 280)));

    // Move 3: (-40, +20) on the still-selected group.
    drag_world(&mut ctrl, Location::new(225, 210), Location::new(185, 230));
    let loc_a3 = Location::new(210, 230);
    let loc_b3 = Location::new(210, 350);
    assert_eq!(comp_loc(&ctrl, id_a), loc_a3);
    assert_eq!(comp_loc(&ctrl, id_b), loc_b3);
    assert_eq!(comp_loc(&ctrl, id_c), loc_c0);
    let wires_3 = sorted_wire_endpoints(&ctrl.project.file.circuits["main"].wires);
    assert!(has_wire_endpoint(&ctrl.project.file.circuits["main"].wires, loc_a3));
    assert!(has_wire_endpoint(&ctrl.project.file.circuits["main"].wires, loc_b3));
    assert!(has_wire_endpoint(&ctrl.project.file.circuits["main"].wires, Location::new(400, 240)));
    assert!(has_wire_endpoint(&ctrl.project.file.circuits["main"].wires, Location::new(400, 280)));

    // Undo all three group moves step by step.
    assert!(ctrl.project.undo());
    assert_eq!(comp_loc(&ctrl, id_a), loc_a2);
    assert_eq!(comp_loc(&ctrl, id_b), loc_b2);
    assert_eq!(sorted_wire_endpoints(&ctrl.project.file.circuits["main"].wires), wires_2);

    assert!(ctrl.project.undo());
    assert_eq!(comp_loc(&ctrl, id_a), loc_a1);
    assert_eq!(comp_loc(&ctrl, id_b), loc_b1);
    assert_eq!(sorted_wire_endpoints(&ctrl.project.file.circuits["main"].wires), wires_1);

    assert!(ctrl.project.undo());
    assert_eq!(comp_loc(&ctrl, id_a), loc_a0);
    assert_eq!(comp_loc(&ctrl, id_b), loc_b0);
    assert_eq!(
        sorted_wire_endpoints(&ctrl.project.file.circuits["main"].wires),
        sorted_wire_endpoints(&initial_wires)
    );

    // Redo all three group moves step by step.
    assert!(ctrl.project.redo());
    assert_eq!(comp_loc(&ctrl, id_a), loc_a1);
    assert_eq!(comp_loc(&ctrl, id_b), loc_b1);
    assert_eq!(sorted_wire_endpoints(&ctrl.project.file.circuits["main"].wires), wires_1);

    assert!(ctrl.project.redo());
    assert_eq!(comp_loc(&ctrl, id_a), loc_a2);
    assert_eq!(comp_loc(&ctrl, id_b), loc_b2);
    assert_eq!(sorted_wire_endpoints(&ctrl.project.file.circuits["main"].wires), wires_2);

    assert!(ctrl.project.redo());
    assert_eq!(comp_loc(&ctrl, id_a), loc_a3);
    assert_eq!(comp_loc(&ctrl, id_b), loc_b3);
    assert_eq!(sorted_wire_endpoints(&ctrl.project.file.circuits["main"].wires), wires_3);

    // Save to disk and reopen in a fresh controller.
    let dir = tempdir().unwrap();
    let path = dir.path().join("group_move.circ");
    assert!(ctrl.save_as(&path.to_string_lossy()), "{}", ctrl.status_msg);
    assert!(!ctrl.project.dirty);

    let reopened = IdeController::new(&[path], AppPreferences::default());
    assert!(reopened.has_saved_path(), "{}", reopened.status_msg);
    let circ = &reopened.project.file.circuits["main"];
    assert_eq!(circ.components.len(), 3);
    assert!(circ.components.iter().any(|c| c.location == loc_a3 && c.factory.name() == "AND Gate"));
    assert!(circ.components.iter().any(|c| c.location == loc_b3 && c.factory.name() == "OR Gate"));
    assert!(circ.components.iter().any(|c| c.location == loc_c0 && c.factory.name() == "AND Gate"));
    assert_eq!(sorted_wire_endpoints(&circ.wires), wires_3);
}
