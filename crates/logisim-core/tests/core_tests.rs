use logisim_core::component::{ComponentFactory, ComponentSpecialKind, PaintContext, Port, ShapeCmd};
use logisim_core::logging::{LogGranularity, LogMode, SignalHistory, SignalModel, SignalPath};
use logisim_core::move_connect::KeepConnectedMove;
use logisim_core::project::{Options, Project, ProjectFile};
use logisim_core::registry::FactoryRegistry;
use logisim_core::splitter::SplitterFactory;
use logisim_core::state::{CircuitState, InstanceState, StateId};
use logisim_core::wire::Wire;
use logisim_core::Circuit;
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, BitWidth, Bounds, Location,
    RadixOption, StandardAttrs, Value,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug)]
struct TestConst(u8, u64);

impl ComponentFactory for TestConst {
    fn library_id(&self) -> &'static str {
        "Test"
    }
    fn name(&self) -> &'static str {
        "TestConst"
    }
    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::default()
    }
    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(-10, -10, 10, 20)
    }
    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![Port::output(0, 0, self.0)]
    }
    fn propagate(&self, state: &mut InstanceState<'_>) {
        state.set_port(0, Value::create_known_u8(self.0, self.1), 1);
    }
    fn paint(&self, _ctx: &PaintContext<'_>, _cmds: &mut Vec<ShapeCmd>) {}
}

#[derive(Debug)]
struct TestInverter;

impl ComponentFactory for TestInverter {
    fn library_id(&self) -> &'static str {
        "Test"
    }
    fn name(&self) -> &'static str {
        "TestInv"
    }
    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::default()
    }
    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(-20, -10, 20, 20)
    }
    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        vec![Port::output(0, 0, 1), Port::input(-20, 0, 1)]
    }
    fn propagate(&self, state: &mut InstanceState<'_>) {
        // Real ring oscillator behavior when initialized from unknown -> FALSE -> TRUE -> FALSE
        let inv = match state.get_port_value(1) {
            v if v == Value::TRUE => Value::FALSE,
            _ => Value::TRUE,
        };
        state.set_port(0, inv, 1);
    }
    fn paint(&self, _ctx: &PaintContext<'_>, _cmds: &mut Vec<ShapeCmd>) {}
}

#[test]
fn splitter_routes_bits_without_delay() {
    let mut circ = Circuit::new("main");
    let c_id = circ.add_component(
        Arc::new(TestConst(4, 0b1010)),
        Location::new(0, 0),
        AttributeSet::default(),
    );
    let _ = c_id;

    let sf = SplitterFactory;
    let mut sattrs = sf.default_attributes();
    sattrs.set("incoming", AttributeValue::BitWidth(BitWidth::create(4)));
    sattrs.set("fanout", AttributeValue::Int(2));
    sf.configure(&mut sattrs, None);
    sattrs.set("bit0", AttributeValue::Option("1".to_string()));
    sattrs.set("bit1", AttributeValue::Option("1".to_string()));
    sattrs.set("bit2", AttributeValue::Option("2".to_string()));
    sattrs.set("bit3", AttributeValue::Option("2".to_string()));

    let sp_id = circ.add_component(Arc::new(sf), Location::new(40, 0), sattrs.clone());
    circ.add_wire(Wire::new(Location::new(0, 0), Location::new(40, 0)));

    let sp_ports = circ.get_component(sp_id).unwrap().ports();
    let end1 = sp_ports[1].location;
    let end2 = sp_ports[2].location;

    let mut pf = ProjectFile::new("main");
    pf.add_circuit(circ);
    let proj = Project::new(pf, Arc::new(FactoryRegistry::new()));

    assert_eq!(proj.root_state.value_at(StateId(0), Location::new(40, 0)), Value::create_known_u8(4, 0b1010));
    assert_eq!(proj.root_state.value_at(StateId(0), end1), Value::create_known_u8(2, 0b10));
    assert_eq!(proj.root_state.value_at(StateId(0), end2), Value::create_known_u8(2, 0b10));
}

#[test]
fn ring_oscillator_triggers_oscillation_detection() {
    let mut circ = Circuit::new("osc");
    circ.add_component(Arc::new(TestInverter), Location::new(20, 0), AttributeSet::default());
    // Feedback loop from (20,0) back to (0,0)
    circ.add_wires_raw([
        Wire::new(Location::new(20, 0), Location::new(20, 20)),
        Wire::new(Location::new(20, 20), Location::new(0, 20)),
        Wire::new(Location::new(0, 20), Location::new(0, 0)),
    ]);

    let mut pf = ProjectFile::new("osc");
    pf.options = Options {
        sim_limit: 50,
        ..Options::default()
    };
    pf.add_circuit(circ);
    let proj = Project::new(pf, Arc::new(FactoryRegistry::new()));
    assert!(proj.simulator.propagator.is_oscillating());
    assert!(!proj.simulator.propagator.oscillating_points().is_empty());
}

#[test]
fn wire_repair_merges_and_splits_t_junctions() {
    let mut circ = Circuit::new("wires");
    circ.add_wire(Wire::new(Location::new(0, 0), Location::new(50, 0)));
    circ.add_wire(Wire::new(Location::new(50, 0), Location::new(100, 0)));
    // Vertical branch at (30, 0) creates a T-junction -> splits horizontal wire at x=30
    circ.add_wire(Wire::new(Location::new(30, 0), Location::new(30, 40)));

    assert!(circ.wires.iter().any(|w| w.e0 == Location::new(0, 0) && w.e1 == Location::new(30, 0)));
    assert!(circ.wires.iter().any(|w| w.e0 == Location::new(30, 0) && w.e1 == Location::new(100, 0)));
}

#[test]
fn keep_connected_move_routes_around_move() {
    let mut circ = Circuit::new("move");
    let c1 = circ.add_component(
        Arc::new(TestConst(1, 1)),
        Location::new(20, 20),
        AttributeSet::default(),
    );
    circ.add_wire(Wire::new(Location::new(20, 20), Location::new(80, 20)));

    let mut moving = HashSet::new();
    moving.insert(c1);
    let res = KeepConnectedMove::route(&circ, &moving, 0, 30);
    assert!(!res.added_wires.is_empty());
    // Must connect original anchor (80, 20) to new loc (20, 50)
    assert!(res.added_wires.iter().any(|w| w.e0 == Location::new(80, 20) || w.e1 == Location::new(80, 20)));
    assert!(res.added_wires.iter().any(|w| w.e0 == Location::new(20, 50) || w.e1 == Location::new(20, 50)));
}

#[test]
fn undo_redo_and_cycle_detection() {
    let mut pf = ProjectFile::new("main");
    let sub = Circuit::new("sub");
    pf.add_circuit(sub);
    assert!(!pf.would_create_cycle("main", "sub"));
    assert!(pf.would_create_cycle("main", "main"));

    let mut proj = Project::new(pf, Arc::new(FactoryRegistry::new()));
    assert!(!proj.can_undo());
    proj.apply_edit("main", |c| {
        c.add_wire(Wire::new(Location::new(0, 0), Location::new(40, 0)));
    });
    assert_eq!(proj.file.circuits["main"].wires.len(), 1);
    assert!(proj.can_undo());
    assert!(proj.undo());
    assert_eq!(proj.file.circuits["main"].wires.len(), 0);
    assert!(proj.redo());
    assert_eq!(proj.file.circuits["main"].wires.len(), 1);
}

#[test]
fn signal_history_wavedrom_export() {
    let mut model = SignalModel {
        mode: LogMode::Step,
        granularity: LogGranularity::Coarse,
        signals: vec![SignalHistory::new(
            SignalPath {
                label: "clk".to_string(),
                state_idx: 0,
                comp_id: logisim_core::ComponentId(1),
                location: Location::ORIGIN,
                radix: RadixOption::Bin,
            },
            400,
        )],
        elapsed: 0,
    };
    model.signals[0].record(Value::FALSE, 1);
    model.signals[0].record(Value::TRUE, 2);
    model.signals[0].record(Value::FALSE, 1);
    let json = model.export_wavedrom_json();
    assert!(json.contains("\"wave\": \"01.0\""));
}

fn _ensure_unused_warn_free() {
    let _ = ComponentSpecialKind::Normal;
    let _ = StandardAttrs::LABEL;
    let _ = std::marker::PhantomData::<(CircuitState, HashMap<String, String>)>;
    let _ = AttributeDef::new("x", "x", AttributeKind::Bool, AttributeValue::Bool(false));
}

#[test]
fn keep_connected_move_translates_wire_between_moving_components() {
    let mut circuit = Circuit::new("group");
    let a = Location::new(20, 20);
    let b = Location::new(80, 20);
    let moving = [a, b].map(|location| {
        circuit.add_component(Arc::new(TestConst(1, 1)), location, AttributeSet::default())
    });
    let wire = Wire::new(a, b);
    circuit.add_wire(wire);
    let result = KeepConnectedMove::route(&circuit, &HashSet::from(moving), 10, 30);
    assert_eq!(result.removed_wires, vec![wire]);
    assert_eq!(
        result.added_wires,
        vec![Wire::new(a.translate(10, 30), b.translate(10, 30))]
    );
}

#[test]
fn wire_repair_keeps_crossings_separate_until_a_port_is_added() {
    let vertical = Wire::new(Location::new(-10, -60), Location::new(-10, 60));
    let horizontal = Wire::new(Location::new(-40, 0), Location::new(30, 0));
    let wires = vec![vertical, horizontal, vertical];
    let mut ports = std::collections::BTreeSet::new();
    let crossing = logisim_core::wire::repair_wires(wires.clone(), &ports);
    assert_eq!(crossing, vec![horizontal, vertical]);
    let junction = Location::new(-10, 0);
    ports.insert(junction);
    let joined = logisim_core::wire::repair_wires(wires, &ports);
    assert_eq!(joined.len(), 4);
    assert!(joined.iter().all(|w| w.e0 == junction || w.e1 == junction));
    assert_eq!(logisim_core::wire::repair_wires(joined.clone(), &ports), joined);
}
