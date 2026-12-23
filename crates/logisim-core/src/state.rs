use crate::circuit::Circuit;
use crate::component::{ComponentId, ComponentSpecialKind, ComponentState};
use crate::project::Options;
use crate::soc_bus::{SocBusDispatcher, SocBusError, SocBusTransaction};
use crate::wires::CircuitWires;
use logisim_data::{AttributeSet, BitWidth, Location, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

/// Index into `CircuitState::nodes` (`StateId(0)` is always the root circuit state).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StateId(pub usize);

#[derive(Clone, Debug)]
pub struct QueuedSetPort {
    pub state_id: StateId,
    pub comp_id: ComponentId,
    pub port_index: usize,
    pub location: Location,
    pub value: Value,
    pub delay: u32,
}

#[derive(Clone, Debug)]
pub struct SocBusTraceEntry {
    pub cycle: u64,
    pub trans: SocBusTransaction,
}

#[derive(Clone, Debug, Default)]
pub struct SocBusManager {
    /// Circular trace history (up to 10,000 entries) per SoC bus ID.
    pub traces: HashMap<String, Vec<SocBusTraceEntry>>,
}

impl SocBusManager {
    pub const MAX_TRACES: usize = 10_000;

    pub fn record_trace(&mut self, bus_id: &str, cycle: u64, trans: &SocBusTransaction) {
        if trans.hidden || trans.has_error() {
            return;
        }
        let ring = self.traces.entry(bus_id.to_string()).or_default();
        if ring.len() >= Self::MAX_TRACES {
            ring.remove(0);
        }
        ring.push(SocBusTraceEntry {
            cycle,
            trans: trans.clone(),
        });
    }
}

#[derive(Clone, Debug)]
pub struct CircuitStateNode {
    pub id: StateId,
    pub circuit_name: String,
    pub parent: Option<(StateId, ComponentId)>,
    pub substates: HashMap<ComponentId, StateId>,
    pub wires: CircuitWires,
    pub point_values: HashMap<Location, Value>,
    pub component_states: HashMap<ComponentId, Box<dyn ComponentState>>,
    pub dirty_buses: BTreeSet<usize>,
    pub dirty_components: Vec<ComponentId>,
    pub soc_manager: SocBusManager,
    /// Pending temporary clock overrides or pin states
    pub dirty_comp_set: HashSet<ComponentId>,
}

impl CircuitStateNode {
    pub fn new(
        id: StateId,
        circuit: &Circuit,
        parent: Option<(StateId, ComponentId)>,
    ) -> Self {
        let wires = CircuitWires::from_circuit(circuit);
        let bus_count = wires.buses.len();
        let dirty_components: Vec<ComponentId> = circuit.components.iter().map(|c| c.id).collect();
        let dirty_comp_set: HashSet<ComponentId> = dirty_components.iter().copied().collect();
        Self {
            id,
            circuit_name: circuit.name.clone(),
            parent,
            substates: HashMap::new(),
            wires,
            point_values: HashMap::new(),
            component_states: HashMap::new(),
            dirty_buses: (0..bus_count).collect(),
            dirty_components,
            soc_manager: SocBusManager::default(),
            dirty_comp_set,
        }
    }

    pub fn mark_component_dirty(&mut self, id: ComponentId) {
        if self.dirty_comp_set.insert(id) {
            self.dirty_components.push(id);
        }
    }

    pub fn value_at(&self, loc: Location) -> Value {
        if let Some(&v) = self.point_values.get(&loc) {
            return v;
        }
        if let Some(v) = self.wires.bus_value_at(loc) {
            return v;
        }
        if let Some(&w) = self.wires.connectivity.point_widths.get(&loc) {
            Value::create_unknown(w)
        } else {
            Value::NIL
        }
    }
}

/// Complete simulation state tree for a root `Circuit` and all nested subcircuits.
#[derive(Clone, Debug)]
pub struct CircuitState {
    pub nodes: Vec<CircuitStateNode>,
    pub options: Options,
    pub half_clock_cycles: u64,
    pub sim_tick: u64,
    pub tty_output_buffer: Vec<char>,
    pub temporary_clock_high: bool,
}

impl CircuitState {
    pub fn new_root(circuits: &HashMap<String, Circuit>, root_name: &str, options: Options) -> Self {
        let mut cs = Self {
            nodes: Vec::new(),
            options,
            half_clock_cycles: 0,
            sim_tick: 0,
            tty_output_buffer: Vec::new(),
            temporary_clock_high: false,
        };
        if let Some(root_circ) = circuits.get(root_name) {
            cs.build_subtree(circuits, root_circ, None);
        }
        cs
    }

    fn build_subtree(
        &mut self,
        circuits: &HashMap<String, Circuit>,
        circuit: &Circuit,
        parent: Option<(StateId, ComponentId)>,
    ) -> StateId {
        let id = StateId(self.nodes.len());
        self.nodes.push(CircuitStateNode::new(id, circuit, parent));
        for comp in &circuit.components {
            if comp.factory.special_kind() == ComponentSpecialKind::Subcircuit {
                if let Some(sub_name) = comp.factory.subcircuit_name(&comp.attrs) {
                    if let Some(sub_circ) = circuits.get(&sub_name) {
                        let child_id = self.build_subtree(circuits, sub_circ, Some((id, comp.id)));
                        self.nodes[id.0].substates.insert(comp.id, child_id);
                    }
                }
            }
        }
        id
    }

    #[inline]
    pub fn root(&self) -> &CircuitStateNode {
        &self.nodes[0]
    }

    #[inline]
    pub fn root_mut(&mut self) -> &mut CircuitStateNode {
        &mut self.nodes[0]
    }

    pub fn node(&self, id: StateId) -> &CircuitStateNode {
        &self.nodes[id.0]
    }

    pub fn node_mut(&mut self, id: StateId) -> &mut CircuitStateNode {
        &mut self.nodes[id.0]
    }

    pub fn rebuild_connectivity(&mut self, circuits: &HashMap<String, Circuit>) {
        for node in &mut self.nodes {
            if let Some(circ) = circuits.get(&node.circuit_name) {
                let old_buses = std::mem::take(&mut node.wires);
                let mut new_wires = CircuitWires::from_circuit(circ);
                // Preserve driven values across connectivity rebuild
                for bus in &old_buses.buses {
                    for conn in &bus.connections {
                        if conn.driven_value.width() > 0 {
                            if let Some(&(nb, nc)) =
                                new_wires.conn_index.get(&(conn.comp_id, conn.port_index))
                            {
                                new_wires.buses[nb].connections[nc].driven_value =
                                    conn.driven_value;
                            }
                        }
                    }
                }
                node.wires = new_wires;
                node.dirty_buses = (0..node.wires.buses.len()).collect();
                for c in &circ.components {
                    node.mark_component_dirty(c.id);
                }
            }
        }
    }

    pub fn value_at(&self, state_id: StateId, loc: Location) -> Value {
        self.nodes[state_id.0].value_at(loc)
    }

    /// Drives an input `Pin` directly (used by `TtyInterface`, `TestVectorRunner`, and `Subcircuit`).
    pub fn set_pin_value(
        &mut self,
        state_id: StateId,
        comp_id: ComponentId,
        val: Value,
        pin_loc: Location,
    ) {
        let node = &mut self.nodes[state_id.0];
        // Update Pin component state if present, or mark component dirty after storing value
        node.component_states.insert(
            comp_id,
            Box::new(PinRuntimeValue {
                intended: val,
                found: node.value_at(pin_loc),
            }),
        );
        node.mark_component_dirty(comp_id);
    }

    /// Executes a synchronous `SocBusTransaction` across all slaves/sniffers on `bus_id` in `state_id`.
    pub fn dispatch_soc_transaction(
        &mut self,
        state_id: StateId,
        circuit: &Circuit,
        bus_id: &str,
        trans: &mut SocBusTransaction,
    ) {
        if bus_id.is_empty() {
            trans.error = SocBusError::NoSocBusConnected;
            return;
        }
        if trans.is_read && trans.is_write && !trans.is_atomic {
            trans.error = SocBusError::NonAtomicReadWrite;
            return;
        }

        // Collect all slave components attached to bus_id
        let mut slaves = Vec::new();
        let mut sniffers = Vec::new();
        for comp in &circuit.components {
            let kind = comp.factory.special_kind();
            if kind == ComponentSpecialKind::SocSlave || kind == ComponentSpecialKind::SocMaster {
                let comp_bus = comp.attrs.get_str("SocBusSelection", "");
                let extra_bus = comp.attrs.get_str("SocControlBus", "");
                if comp_bus == bus_id || extra_bus == bus_id {
                    slaves.push(comp);
                }
            }
            // VGA sniffs writes on master bus
            if comp.factory.name() == "SocVga" {
                let mem_bus = comp.attrs.get_str("SocVgaMemBus", comp.attrs.get_str("SocBusSelection", ""));
                if mem_bus == bus_id {
                    sniffers.push(comp);
                }
            }
        }

        if slaves.is_empty() {
            trans.error = SocBusError::NoSlaves;
            return;
        }

        let mut responders = Vec::new();
        for comp in &slaves {
            let state_ref = self.nodes[state_id.0]
                .component_states
                .get(&comp.id)
                .map(|b| b.as_ref());
            if comp
                .factory
                .can_handle_soc_bus_transaction(state_ref, &comp.attrs, trans)
            {
                responders.push(*comp);
            }
        }

        if responders.is_empty() {
            trans.error = SocBusError::NoResponse;
            return;
        }
        if responders.len() > 1 {
            trans.error = SocBusError::MultipleSlaves;
            return;
        }

        let target = responders[0];
        trans.slave = target.label().to_string();
        let target_has_ports = !target.ports().is_empty();
        let target_id = target.id;
        if let Some(st) = self.nodes[state_id.0].component_states.get_mut(&target_id) {
            target
                .factory
                .handle_soc_bus_transaction(st.as_mut(), &target.attrs, trans);
        }
        if target_has_ports && !trans.has_error() {
            self.nodes[state_id.0].mark_component_dirty(target_id);
        }

        if !trans.has_error() && !trans.hidden {
            let cycle = self.sim_tick;
            self.nodes[state_id.0]
                .soc_manager
                .record_trace(bus_id, cycle, trans);
            for sniffer in sniffers {
                if let Some(st) = self.nodes[state_id.0].component_states.get_mut(&sniffer.id) {
                    sniffer
                        .factory
                        .sniff_soc_bus_transaction(st.as_mut(), &sniffer.attrs, trans);
                }
            }
        }
    }
}

/// Shared minimal runtime state stored for `Wiring/Pin` so `CircuitState` and `logisim-std::Pin`
/// agree seamlessly on pin values across subcircuits and CLI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinRuntimeValue {
    pub intended: Value,
    pub found: Value,
}

crate::impl_component_state!(PinRuntimeValue);

/// Context passed into `ComponentFactory::propagate`, `tick`, `poke`, and `log_value`.
pub struct InstanceState<'a> {
    pub state_id: StateId,
    pub comp_id: ComponentId,
    pub location: Location,
    pub attrs: &'a mut AttributeSet,
    pub ports: &'a [crate::component::Port],
    pub options: &'a Options,
    pub half_clock_cycles: u64,
    pub sim_tick: u64,
    pub node_point_values: &'a HashMap<Location, Value>,
    pub wires: &'a CircuitWires,
    pub component_state: &'a mut Option<Box<dyn ComponentState>>,
    pub pending_outputs: &'a mut Vec<QueuedSetPort>,
    pub tty_stdout_hook: Option<&'a mut Vec<char>>,
    pub dirty_flag: &'a mut bool,
    pub soc_bus: Option<&'a mut dyn SocBusDispatcher>,
}

impl<'a> InstanceState<'a> {
    #[inline]
    pub fn get_port_value(&self, port_index: usize) -> Value {
        let Some(p) = self.ports.get(port_index) else {
            return Value::NIL;
        };
        if let Some(&v) = self.node_point_values.get(&p.location) {
            if v.width() == p.width.width() || p.width.width() == 0 {
                return v;
            }
        }
        if let Some(v) = self.wires.bus_value_at(p.location) {
            return v;
        }
        let w = if p.width.width() > 0 {
            p.width
        } else {
            self.wires
                .connectivity
                .point_widths
                .get(&p.location)
                .copied()
                .unwrap_or(BitWidth::UNKNOWN)
        };
        Value::create_unknown(w)
    }

    #[inline]
    pub fn is_port_connected(&self, port_index: usize) -> bool {
        let Some(p) = self.ports.get(port_index) else {
            return false;
        };
        let Some(&b_idx) = self.wires.connectivity.point_to_bundle.get(&p.location) else {
            return false;
        };
        let b = &self.wires.connectivity.bundles[b_idx];
        b.locations.len() > 1 || b.connections.len() > 1 || b.pull_value.is_some()
    }

    #[inline]
    pub fn set_port(&mut self, port_index: usize, value: Value, delay: u32) {
        let Some(p) = self.ports.get(port_index) else {
            return;
        };
        self.pending_outputs.push(QueuedSetPort {
            state_id: self.state_id,
            comp_id: self.comp_id,
            port_index,
            location: p.location,
            value,
            delay: delay.max(1),
        });
    }

    #[inline]
    pub fn mark_dirty(&mut self) {
        *self.dirty_flag = true;
    }

    pub fn data<T: ComponentState>(&self) -> Option<&T> {
        self.component_state
            .as_ref()
            .and_then(|b| b.as_any().downcast_ref::<T>())
    }

    pub fn data_mut<T: ComponentState>(&mut self) -> Option<&mut T> {
        self.component_state
            .as_mut()
            .and_then(|b| b.as_any_mut().downcast_mut::<T>())
    }

    pub fn set_data<T: ComponentState>(&mut self, val: T) {
        *self.component_state = Some(Box::new(val));
    }

    pub fn get_or_init_data<T: ComponentState>(&mut self, init: impl FnOnce() -> T) -> &mut T {
        if self.component_state.as_ref().and_then(|b| b.as_any().downcast_ref::<T>()).is_none() {
            *self.component_state = Some(Box::new(init()));
        }
        self.component_state
            .as_mut()
            .unwrap()
            .as_any_mut()
            .downcast_mut::<T>()
            .unwrap()
    }

    pub fn emit_tty_char(&mut self, ch: char) {
        if let Some(buf) = self.tty_stdout_hook.as_mut() {
            buf.push(ch);
        }
    }
}
