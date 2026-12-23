use crate::circuit::Circuit;
use crate::component::{ComponentId, ComponentSpecialKind};
use crate::project::Options;
use crate::soc_bus::{SocBusDispatcher, SocBusTransaction};
use crate::state::{CircuitState, InstanceState, PinRuntimeValue, QueuedSetPort, StateId};
use logisim_data::{Location, StandardAttrs, Value};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

#[derive(Clone, Debug, Eq, PartialEq)]
struct SimEvent {
    time_key: u64,
    serial: u64,
    state_id: StateId,
    comp_id: ComponentId,
    port_index: usize,
    location: Location,
    value: Value,
}

impl Ord for SimEvent {
    fn cmp(&self, other: &Self) -> Ordering {
        // Reverse ordering for min-heap behavior via BinaryHeap
        other
            .time_key
            .cmp(&self.time_key)
            .then_with(|| other.serial.cmp(&self.serial))
    }
}

impl PartialOrd for SimEvent {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

struct NodeSocDispatcher<'a> {
    state: &'a mut CircuitState,
    state_id: StateId,
    circuit: &'a Circuit,
}

impl<'a> SocBusDispatcher for NodeSocDispatcher<'a> {
    fn dispatch_transaction(&mut self, bus_id: &str, trans: &mut SocBusTransaction) {
        self.state
            .dispatch_soc_transaction(self.state_id, self.circuit, bus_id, trans);
    }
}

/// Event-driven digital logic propagator matching `com.cburch.logisim.circuit.Propagator`.
#[derive(Clone, Debug)]
pub struct Propagator {
    queue: BinaryHeap<SimEvent>,
    clock: u64,
    serial: u64,
    oscillating: bool,
    oscillating_points: HashSet<(StateId, Location)>,
    sim_rand_shift: u32,
    noise_count: u32,
    prng_state: u64,
    pub capture_tty_stdout: bool,
}

impl Propagator {
    pub fn new(options: &Options) -> Self {
        let sim_rand_shift = compute_rand_shift(options.sim_rand);
        Self {
            queue: BinaryHeap::new(),
            clock: 0,
            serial: 0,
            oscillating: false,
            oscillating_points: HashSet::new(),
            sim_rand_shift,
            noise_count: 0,
            prng_state: 0x9E37_79B9_7F4A_7C15,
            capture_tty_stdout: false,
        }
    }

    pub fn is_pending(&self) -> bool {
        !self.queue.is_empty()
    }

    pub fn is_oscillating(&self) -> bool {
        self.oscillating
    }

    pub fn oscillating_points(&self) -> &HashSet<(StateId, Location)> {
        &self.oscillating_points
    }

    pub fn tick_count(&self) -> u64 {
        self.clock
    }

    pub fn reset(&mut self, circuits: &mut HashMap<String, Circuit>, state: &mut CircuitState) {
        self.queue.clear();
        self.clock = 0;
        self.serial = 0;
        self.oscillating = false;
        self.oscillating_points.clear();
        *state = CircuitState::new_root(circuits, &state.root().circuit_name.clone(), state.options.clone());
    }

    pub fn toggle_clocks(&mut self, circuits: &mut HashMap<String, Circuit>, state: &mut CircuitState) {
        state.half_clock_cycles += 1;
        state.temporary_clock_high = !state.temporary_clock_high;
        let half = state.half_clock_cycles;

        for idx in 0..state.nodes.len() {
            let circ_name = state.nodes[idx].circuit_name.clone();
            let Some(circ) = circuits.get_mut(&circ_name) else {
                continue;
            };
            let mut pending = Vec::new();
            for comp in &mut circ.components {
                let kind = comp.factory.special_kind();
                if kind == ComponentSpecialKind::Clock
                    || kind == ComponentSpecialKind::SocMaster
                    || kind == ComponentSpecialKind::SocSlave
                {
                    let ports = comp.factory.ports(&comp.attrs);
                    let mut dummy_dirty = false;
                    let mut comp_state = state.nodes[idx].component_states.remove(&comp.id);
                    let mut inst = InstanceState {
                        state_id: StateId(idx),
                        comp_id: comp.id,
                        location: comp.location,
                        attrs: &mut comp.attrs,
                        ports: &ports,
                        options: &state.options,
                        half_clock_cycles: half,
                        sim_tick: state.sim_tick,
                        node_point_values: &state.nodes[idx].point_values,
                        wires: &state.nodes[idx].wires,
                        component_state: &mut comp_state,
                        pending_outputs: &mut pending,
                        tty_stdout_hook: None,
                        dirty_flag: &mut dummy_dirty,
                        soc_bus: None,
                    };
                    comp.factory.tick(&mut inst, half);
                    if let Some(st) = comp_state {
                        state.nodes[idx].component_states.insert(comp.id, st);
                    }
                    state.nodes[idx].mark_component_dirty(comp.id);
                }
            }
            self.enqueue_all(pending, &state.options);
        }
    }

    /// Runs full event-driven propagation until quiescence or oscillation limit (`sim_limit`).
    /// Returns `true` if oscillation was detected.
    pub fn propagate(
        &mut self,
        circuits: &mut HashMap<String, Circuit>,
        state: &mut CircuitState,
    ) -> bool {
        self.oscillating = false;
        self.oscillating_points.clear();
        self.sim_rand_shift = compute_rand_shift(state.options.sim_rand);

        self.process_all_dirty(circuits, state);

        let osc_threshold = state.options.sim_limit.max(1);
        let log_threshold = (3 * osc_threshold) / 4;
        let mut iters = 0u32;

        while !self.queue.is_empty() {
            iters += 1;
            if iters >= osc_threshold {
                self.oscillating = true;
                return true;
            }
            let record_osc = iters >= log_threshold;
            self.step_internal(circuits, state, record_osc);
        }

        false
    }

    /// Advances propagation by a single `time_key` slice (`step` mode).
    pub fn step(
        &mut self,
        circuits: &mut HashMap<String, Circuit>,
        state: &mut CircuitState,
    ) -> Vec<(StateId, Location)> {
        self.process_all_dirty(circuits, state);
        if self.queue.is_empty() {
            return Vec::new();
        }
        self.step_internal(circuits, state, true)
    }

    fn step_internal(
        &mut self,
        circuits: &mut HashMap<String, Circuit>,
        state: &mut CircuitState,
        record_points: bool,
    ) -> Vec<(StateId, Location)> {
        let mut touched = Vec::new();
        let Some(head) = self.queue.peek() else {
            return touched;
        };
        let target_time = head.time_key;
        self.clock = target_time;

        while let Some(top) = self.queue.peek() {
            if top.time_key != target_time {
                break;
            }
            let ev = self.queue.pop().unwrap();
            if record_points {
                self.oscillating_points.insert((ev.state_id, ev.location));
                touched.push((ev.state_id, ev.location));
            }
            let node = &mut state.nodes[ev.state_id.0];
            node.wires.update_driver(
                ev.comp_id,
                ev.port_index,
                ev.value,
                &mut node.dirty_buses,
            );
        }

        self.process_all_dirty(circuits, state);
        touched
    }

    fn process_all_dirty(
        &mut self,
        circuits: &mut HashMap<String, Circuit>,
        state: &mut CircuitState,
    ) {
        // 1. Resolve dirty wire buses across all state nodes
        for idx in 0..state.nodes.len() {
            if state.nodes[idx].dirty_buses.is_empty() {
                continue;
            }
            let dirty_buses = std::mem::take(&mut state.nodes[idx].dirty_buses);
            let changed_buses = state.nodes[idx].wires.propagate(&dirty_buses);
            let mut subcircuit_notify = Vec::new();

            for b_idx in changed_buses {
                let bus = &state.nodes[idx].wires.buses[b_idx];
                let val = bus.bus_val;
                let locs = state.nodes[idx].wires.connectivity.bundles[b_idx].locations.clone();
                let conns = bus.connections.clone();

                for loc in locs {
                    state.nodes[idx].point_values.insert(loc, val);
                }
                for bc in conns {
                    if bc.is_sink || (bc.is_bidirectional && !Value::equal(val, bc.driven_value)) {
                        state.nodes[idx].mark_component_dirty(bc.comp_id);
                    }
                }
                // Check if output Pin changed -> notify parent subcircuit component
                if let Some((parent_sid, parent_cid)) = state.nodes[idx].parent {
                    subcircuit_notify.push((parent_sid, parent_cid));
                }
            }
            for (psid, pcid) in subcircuit_notify {
                state.nodes[psid.0].mark_component_dirty(pcid);
            }
        }

        // 2. Evaluate dirty components across all state nodes (repeat until no dirty components remain)
        loop {
            let mut any_dirty = false;
            for idx in 0..state.nodes.len() {
                if state.nodes[idx].dirty_components.is_empty() {
                    continue;
                }
                any_dirty = true;
                let dirty_list = std::mem::take(&mut state.nodes[idx].dirty_components);
                state.nodes[idx].dirty_comp_set.clear();
                let circ_name = state.nodes[idx].circuit_name.clone();

                for comp_id in dirty_list {
                    self.propagate_single_component(circuits, state, StateId(idx), &circ_name, comp_id);
                }
            }
            if !any_dirty {
                break;
            }
        }
    }

    fn propagate_single_component(
        &mut self,
        circuits: &mut HashMap<String, Circuit>,
        state: &mut CircuitState,
        state_id: StateId,
        circ_name: &str,
        comp_id: ComponentId,
    ) {
        let Some(comp_snapshot) = circuits
            .get(circ_name)
            .and_then(|c| c.get_component(comp_id))
            .cloned()
        else {
            return;
        };

        let kind = comp_snapshot.factory.special_kind();
        if kind == ComponentSpecialKind::Subcircuit {
            self.propagate_subcircuit(circuits, state, state_id, &comp_snapshot);
            return;
        }

        let ports = comp_snapshot.ports();
        let mut pending = Vec::new();
        let mut self_dirty = false;
        let mut tty_buf = Vec::new();
        let mut comp_state = state.nodes[state_id.0].component_states.remove(&comp_id);

        // Execute component propagate()
        {
            let node = &state.nodes[state_id.0];
            let mut attrs = comp_snapshot.attrs.clone();
            let mut inst = InstanceState {
                state_id,
                comp_id,
                location: comp_snapshot.location,
                attrs: &mut attrs,
                ports: &ports,
                options: &state.options,
                half_clock_cycles: state.half_clock_cycles,
                sim_tick: state.sim_tick,
                node_point_values: &node.point_values,
                wires: &node.wires,
                component_state: &mut comp_state,
                pending_outputs: &mut pending,
                tty_stdout_hook: if self.capture_tty_stdout && kind == ComponentSpecialKind::Tty {
                    Some(&mut tty_buf)
                } else {
                    None
                },
                dirty_flag: &mut self_dirty,
                soc_bus: None,
            };
            comp_snapshot.factory.propagate(&mut inst);

            // Persist any attribute changes (e.g. Probe auto-detected width or DipSwitch)
            if let Some(circ) = circuits.get_mut(circ_name) {
                if let Some(c_mut) = circ.get_component_mut(comp_id) {
                    c_mut.attrs = attrs;
                }
            }
        }

        if let Some(st) = comp_state {
            state.nodes[state_id.0].component_states.insert(comp_id, st);
        }

        // If SoC master/bus-attached component wants to run bus transactions, invoke hook
        if kind == ComponentSpecialKind::SocMaster {
            if let Some(circ_clone) = circuits.get(circ_name).cloned() {
                let mut comp_state_2 = state.nodes[state_id.0].component_states.remove(&comp_id);
                let mut attrs = circuits
                    .get(circ_name)
                    .and_then(|c| c.get_component(comp_id))
                    .map(|c| c.attrs.clone())
                    .unwrap_or_else(|| comp_snapshot.attrs.clone());

                // Temporarily pull node point_values and wires out or read via dummy wrapper
                let node_pv = state.nodes[state_id.0].point_values.clone();
                let node_wires = state.nodes[state_id.0].wires.clone();
                let opts = state.options.clone();
                let half = state.half_clock_cycles;
                let stick = state.sim_tick;
                let mut dispatcher = NodeSocDispatcher {
                    state,
                    state_id,
                    circuit: &circ_clone,
                };
                let mut inst = InstanceState {
                    state_id,
                    comp_id,
                    location: comp_snapshot.location,
                    attrs: &mut attrs,
                    ports: &ports,
                    options: &opts,
                    half_clock_cycles: half,
                    sim_tick: stick,
                    node_point_values: &node_pv,
                    wires: &node_wires,
                    component_state: &mut comp_state_2,
                    pending_outputs: &mut pending,
                    tty_stdout_hook: None,
                    dirty_flag: &mut self_dirty,
                    soc_bus: None,
                };
                comp_snapshot
                    .factory
                    .soc_bus_dispatch_hook(&mut inst, &mut dispatcher);
                if let Some(st) = comp_state_2 {
                    state.nodes[state_id.0].component_states.insert(comp_id, st);
                }
            }
        }

        if !tty_buf.is_empty() {
            state.tty_output_buffer.extend(tty_buf);
        }
        if self_dirty {
            state.nodes[state_id.0].mark_component_dirty(comp_id);
        }
        self.enqueue_all(pending, &state.options);

        // If this is an output Pin inside a substate, notify its parent Subcircuit instance
        if kind == ComponentSpecialKind::Pin && comp_snapshot.attrs.get_str("type", "input") != "input"
        {
            if let Some((parent_sid, parent_cid)) = state.nodes[state_id.0].parent {
                state.nodes[parent_sid.0].mark_component_dirty(parent_cid);
            }
        }
    }

    fn propagate_subcircuit(
        &mut self,
        circuits: &HashMap<String, Circuit>,
        state: &mut CircuitState,
        parent_state_id: StateId,
        comp: &crate::circuit::ComponentInstance,
    ) {
        let Some(sub_name) = comp.factory.subcircuit_name(&comp.attrs) else {
            return;
        };
        let Some(sub_circ) = circuits.get(&sub_name) else {
            return;
        };
        let Some(&child_state_id) = state.nodes[parent_state_id.0].substates.get(&comp.id) else {
            return;
        };
        let facing = comp.attrs.get_direction(StandardAttrs::FACING, logisim_data::Direction::East);
        let sub_ports = sub_circ.subcircuit_ports(facing);

        for (port_idx, (rel_loc, pin_id, is_input, width, _)) in sub_ports.into_iter().enumerate() {
            let abs_loc = rel_loc.translate(comp.location.x, comp.location.y);
            if is_input {
                let mut val = state.nodes[parent_state_id.0].value_at(abs_loc);
                if val.width() == 0 {
                    val = Value::create_unknown(width);
                }
                let current_pin = state.nodes[child_state_id.0]
                    .component_states
                    .get(&pin_id)
                    .and_then(|b| b.as_any().downcast_ref::<PinRuntimeValue>())
                    .map(|p| p.intended)
                    .unwrap_or(Value::NIL);
                if !Value::equal(current_pin, val) {
                    if let Some(pin_comp) = sub_circ.get_component(pin_id) {
                        state.set_pin_value(child_state_id, pin_id, val, pin_comp.location);
                    }
                }
            } else if let Some(pin_comp) = sub_circ.get_component(pin_id) {
                let out_val = state.nodes[child_state_id.0].value_at(pin_comp.location);
                let out_val = if out_val.width() == 0 {
                    Value::create_unknown(width)
                } else {
                    out_val
                };
                self.enqueue_event(
                    QueuedSetPort {
                        state_id: parent_state_id,
                        comp_id: comp.id,
                        port_index: port_idx,
                        location: abs_loc,
                        value: out_val,
                        delay: 1,
                    },
                    &state.options,
                    true,
                );
            }
        }
    }

    fn enqueue_all(&mut self, pending: Vec<QueuedSetPort>, options: &Options) {
        for q in pending {
            self.enqueue_event(q, options, false);
        }
    }

    fn enqueue_event(&mut self, q: QueuedSetPort, options: &Options, is_subcircuit: bool) {
        let mut delay = q.delay.max(1) as u64;
        if self.sim_rand_shift > 0 {
            delay <<= self.sim_rand_shift;
            if !is_subcircuit {
                if self.noise_count == 0 {
                    delay += 1;
                    self.prng_state ^= self.prng_state << 13;
                    self.prng_state ^= self.prng_state >> 7;
                    self.prng_state ^= self.prng_state << 17;
                    let span = 1u32 << self.sim_rand_shift;
                    self.noise_count = (self.prng_state as u32) % span;
                } else {
                    self.noise_count -= 1;
                }
            }
        }
        let time_key = self.clock + delay;
        let serial = self.serial;
        self.serial += 1;
        let _ = options;
        self.queue.push(SimEvent {
            time_key,
            serial,
            state_id: q.state_id,
            comp_id: q.comp_id,
            port_index: q.port_index,
            location: q.location,
            value: q.value,
        });
    }
}

fn compute_rand_shift(sim_rand: u32) -> u32 {
    if sim_rand <= 1 {
        return 0;
    }
    let mut shift = 0u32;
    while (1u32 << shift) < sim_rand && shift < 16 {
        shift += 1;
    }
    shift
}
