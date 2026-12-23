use crate::circuit::Circuit;
use crate::component::{ComponentId, ComponentSpecialKind};
use crate::splitter::SplitterBitMap;
use logisim_data::{BitWidth, Location, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WidthIncompatibility {
    pub locations: Vec<Location>,
    pub widths: Vec<BitWidth>,
}

#[derive(Clone, Debug)]
pub struct BusConnection {
    pub comp_id: ComponentId,
    pub port_index: usize,
    pub location: Location,
    pub is_driver: bool,
    pub is_sink: bool,
    pub is_bidirectional: bool,
    pub driven_value: Value,
}

#[derive(Clone, Debug)]
pub struct WireBundleInfo {
    pub width: u8,
    pub valid: bool,
    pub locations: Vec<Location>,
    pub connections: Vec<BusConnectionTemplate>,
    pub pull_value: Option<Value>,
    /// For each bit `0..width`, the `WireThread` index (if `valid` and splitter-connected).
    pub thread_ids: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct BusConnectionTemplate {
    pub comp_id: ComponentId,
    pub port_index: usize,
    pub location: Location,
    pub is_driver: bool,
    pub is_sink: bool,
    pub is_bidirectional: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ThreadStep {
    pub bundle_idx: usize,
    pub bit_pos: u8,
}

#[derive(Clone, Debug, Default)]
pub struct WireThreadInfo {
    pub steps: Vec<ThreadStep>,
    pub pull_up: bool,
    pub pull_down: bool,
    pub pull_error: bool,
}

/// Static connectivity netlist extracted from a `Circuit` (`WireBundle` + `WireThread` graph).
#[derive(Clone, Debug, Default)]
pub struct Connectivity {
    pub bundles: Vec<WireBundleInfo>,
    pub point_to_bundle: HashMap<Location, usize>,
    pub threads: Vec<WireThreadInfo>,
    pub dependent_bundles: Vec<Vec<usize>>,
    pub incompatibilities: Vec<WidthIncompatibility>,
    pub point_widths: HashMap<Location, BitWidth>,
}

struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent[rb] = ra;
        }
    }
}

impl Connectivity {
    pub fn build(circuit: &Circuit) -> Self {
        let mut points = BTreeSet::<Location>::new();
        for w in &circuit.wires {
            points.insert(w.e0);
            points.insert(w.e1);
        }
        for c in &circuit.components {
            for p in c.ports() {
                points.insert(p.location);
            }
        }
        let point_list: Vec<Location> = points.into_iter().collect();
        let pt_idx: HashMap<Location, usize> =
            point_list.iter().enumerate().map(|(i, &p)| (p, i)).collect();

        let mut uf = UnionFind::new(point_list.len());

        // 1. Connect wires
        for w in &circuit.wires {
            if let (Some(&a), Some(&b)) = (pt_idx.get(&w.e0), pt_idx.get(&w.e1)) {
                uf.union(a, b);
            }
        }

        // 2. Connect tunnels sharing identical trimmed non-empty labels
        let mut tunnels_by_label: HashMap<String, Vec<Location>> = HashMap::new();
        for c in &circuit.components {
            if c.factory.special_kind() == ComponentSpecialKind::Tunnel {
                let label = c.label().trim().to_string();
                if !label.is_empty() {
                    tunnels_by_label.entry(label).or_default().push(c.location);
                }
            }
        }
        for locs in tunnels_by_label.values() {
            if let Some(&first_loc) = locs.first() {
                if let Some(&first_idx) = pt_idx.get(&first_loc) {
                    for &loc in &locs[1..] {
                        if let Some(&idx) = pt_idx.get(&loc) {
                            uf.union(first_idx, idx);
                        }
                    }
                }
            }
        }

        // Group points into bundles
        let mut root_to_bundle = HashMap::<usize, usize>::new();
        let mut bundles = Vec::<WireBundleInfo>::new();
        let mut point_to_bundle = HashMap::<Location, usize>::new();

        for (i, &loc) in point_list.iter().enumerate() {
            let root = uf.find(i);
            let b_idx = *root_to_bundle.entry(root).or_insert_with(|| {
                let idx = bundles.len();
                bundles.push(WireBundleInfo {
                    width: 0,
                    valid: true,
                    locations: Vec::new(),
                    connections: Vec::new(),
                    pull_value: None,
                    thread_ids: Vec::new(),
                });
                idx
            });
            bundles[b_idx].locations.push(loc);
            point_to_bundle.insert(loc, b_idx);
        }

        // Attach component ports, pull values, and record declared widths per bundle
        let mut bundle_widths: Vec<BTreeMap<u8, Vec<Location>>> = vec![BTreeMap::new(); bundles.len()];
        let mut point_widths = HashMap::<Location, BitWidth>::new();

        for c in &circuit.components {
            let kind = c.factory.special_kind();
            if kind == ComponentSpecialKind::PullResistor {
                if let Some(pull) = c.factory.pull_value(&c.attrs) {
                    if let Some(&b_idx) = point_to_bundle.get(&c.location) {
                        bundles[b_idx].pull_value = Some(match bundles[b_idx].pull_value {
                            Some(prev) => prev.combine(pull),
                            None => pull,
                        });
                    }
                }
            }

            for (port_idx, p) in c.ports().into_iter().enumerate() {
                if let Some(pull) = p.pull_value {
                    if let Some(&b_idx) = point_to_bundle.get(&p.location) {
                        bundles[b_idx].pull_value = Some(match bundles[b_idx].pull_value {
                            Some(prev) => prev.combine(pull),
                            None => pull,
                        });
                    }
                }
                if p.width.width() > 0 {
                    point_widths.entry(p.location).or_insert(p.width);
                }
                if let Some(&b_idx) = point_to_bundle.get(&p.location) {
                    if p.width.width() > 0 {
                        bundle_widths[b_idx]
                            .entry(p.width.width())
                            .or_default()
                            .push(p.location);
                    }
                    if kind != ComponentSpecialKind::Splitter
                        && kind != ComponentSpecialKind::Tunnel
                        && kind != ComponentSpecialKind::PullResistor
                    {
                        let is_driver = p.kind.is_output();
                        let is_sink = p.kind.is_input() || kind == ComponentSpecialKind::Pin;
                        let is_bidirectional = p.kind.is_bidirectional();
                        bundles[b_idx].connections.push(BusConnectionTemplate {
                            comp_id: c.id,
                            port_index: port_idx,
                            location: p.location,
                            is_driver,
                            is_sink,
                            is_bidirectional,
                        });
                    }
                }
            }
        }

        // Resolve bundle widths & detect width incompatibilities
        let mut incompatibilities = Vec::new();
        for (b_idx, wmap) in bundle_widths.iter().enumerate() {
            if wmap.len() > 1 {
                bundles[b_idx].valid = false;
                bundles[b_idx].width = 0;
                let mut locs = Vec::new();
                let mut widths = Vec::new();
                for (&w, ls) in wmap {
                    widths.push(BitWidth::create(w));
                    if let Some(&first) = ls.first() {
                        locs.push(first);
                    }
                }
                incompatibilities.push(WidthIncompatibility {
                    locations: locs,
                    widths,
                });
            } else if let Some((&w, _)) = wmap.iter().next() {
                bundles[b_idx].width = w;
                for &loc in &bundles[b_idx].locations {
                    point_widths.insert(loc, BitWidth::create(w));
                }
            }
        }

        // Build WireThreads across valid bundles and Splitters
        let mut bundle_thread_base = vec![0usize; bundles.len()];
        let mut total_threads = 0usize;
        for (b_idx, b) in bundles.iter().enumerate() {
            bundle_thread_base[b_idx] = total_threads;
            if b.valid && b.width > 0 {
                total_threads += b.width as usize;
            }
        }
        let mut thread_uf = UnionFind::new(total_threads);

        for c in &circuit.components {
            if c.factory.special_kind() != ComponentSpecialKind::Splitter {
                continue;
            }
            let ports = c.ports();
            if ports.is_empty() {
                continue;
            }
            let map = SplitterBitMap::from_attrs(&c.attrs);
            let Some(&b0) = point_to_bundle.get(&ports[0].location) else {
                continue;
            };
            if !bundles[b0].valid || bundles[b0].width != map.incoming {
                continue;
            }
            for bit in 0..map.incoming as usize {
                let end_idx = map.bit_end[bit] as usize;
                if end_idx == 0 || end_idx >= ports.len() {
                    continue;
                }
                let Some(&be) = point_to_bundle.get(&ports[end_idx].location) else {
                    continue;
                };
                if !bundles[be].valid || bundles[be].width != map.end_width[end_idx] {
                    continue;
                }
                let pos = map.bit_thread[bit] as usize;
                let t0 = bundle_thread_base[b0] + bit;
                let te = bundle_thread_base[be] + pos;
                thread_uf.union(t0, te);
            }
        }

        // Compress thread representatives
        let mut root_to_tid = HashMap::<usize, usize>::new();
        let mut threads = Vec::<WireThreadInfo>::new();
        for (b_idx, b) in bundles.iter_mut().enumerate() {
            if !b.valid || b.width == 0 {
                continue;
            }
            let base = bundle_thread_base[b_idx];
            b.thread_ids.reserve(b.width as usize);
            for bit in 0..b.width as usize {
                let r = thread_uf.find(base + bit);
                let tid = *root_to_tid.entry(r).or_insert_with(|| {
                    let id = threads.len();
                    threads.push(WireThreadInfo::default());
                    id
                });
                b.thread_ids.push(tid);
                threads[tid].steps.push(ThreadStep {
                    bundle_idx: b_idx,
                    bit_pos: bit as u8,
                });
                if let Some(pull) = b.pull_value {
                    if pull == Value::TRUE {
                        threads[tid].pull_up = true;
                    } else if pull == Value::FALSE {
                        threads[tid].pull_down = true;
                    } else if pull == Value::ERROR {
                        threads[tid].pull_error = true;
                    }
                }
            }
        }
        for t in &mut threads {
            if t.pull_up && t.pull_down {
                t.pull_up = false;
                t.pull_down = false;
                t.pull_error = true;
            }
        }

        // Compute dependent_bundles per bundle (other bundles sharing any thread)
        let mut dependent_bundles = vec![Vec::new(); bundles.len()];
        for (b_idx, b) in bundles.iter().enumerate() {
            let mut deps = BTreeSet::new();
            for &tid in &b.thread_ids {
                for step in &threads[tid].steps {
                    if step.bundle_idx != b_idx {
                        deps.insert(step.bundle_idx);
                    }
                }
            }
            dependent_bundles[b_idx] = deps.into_iter().collect();
        }

        Self {
            bundles,
            point_to_bundle,
            threads,
            dependent_bundles,
            incompatibilities,
            point_widths,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ValuedBus {
    pub width: u8,
    pub valid: bool,
    pub connections: Vec<BusConnection>,
    pub local_driven_value: Value,
    pub bus_val: Value,
}

/// Dynamic per-`CircuitState` wire resolution state.
#[derive(Clone, Debug, Default)]
pub struct CircuitWires {
    pub connectivity: Connectivity,
    pub buses: Vec<ValuedBus>,
    /// Index from `(comp_id, port_index)` -> `(bundle_idx, conn_idx)` for fast driver updates.
    pub conn_index: HashMap<(ComponentId, usize), (usize, usize)>,
}

impl CircuitWires {
    pub fn from_circuit(circuit: &Circuit) -> Self {
        let connectivity = Connectivity::build(circuit);
        let mut buses = Vec::with_capacity(connectivity.bundles.len());
        let mut conn_index = HashMap::new();
        for (b_idx, b) in connectivity.bundles.iter().enumerate() {
            let mut conns = Vec::with_capacity(b.connections.len());
            for (c_idx, tmpl) in b.connections.iter().enumerate() {
                conn_index.insert((tmpl.comp_id, tmpl.port_index), (b_idx, c_idx));
                conns.push(BusConnection {
                    comp_id: tmpl.comp_id,
                    port_index: tmpl.port_index,
                    location: tmpl.location,
                    is_driver: tmpl.is_driver,
                    is_sink: tmpl.is_sink,
                    is_bidirectional: tmpl.is_bidirectional,
                    driven_value: Value::NIL,
                });
            }
            let init_val = if b.valid && b.width > 0 {
                Value::create_unknown_u8(b.width)
            } else {
                Value::NIL
            };
            buses.push(ValuedBus {
                width: b.width,
                valid: b.valid,
                connections: conns,
                local_driven_value: init_val,
                bus_val: init_val,
            });
        }
        Self {
            connectivity,
            buses,
            conn_index,
        }
    }

    pub fn update_driver(
        &mut self,
        comp_id: ComponentId,
        port_index: usize,
        val: Value,
        dirty_buses: &mut BTreeSet<usize>,
    ) {
        if let Some(&(b_idx, c_idx)) = self.conn_index.get(&(comp_id, port_index)) {
            let bus = &mut self.buses[b_idx];
            if !Value::equal(bus.connections[c_idx].driven_value, val) {
                bus.connections[c_idx].driven_value = val;
                dirty_buses.insert(b_idx);
                for &dep in &self.connectivity.dependent_bundles[b_idx] {
                    dirty_buses.insert(dep);
                }
            }
        }
    }

    /// Recomputes `local_driven_value` and `bus_val` for dirty buses; returns `(changed_bundle_indices)`.
    pub fn propagate(&mut self, dirty_buses: &BTreeSet<usize>) -> Vec<usize> {
        // Phase 1: Recompute local driven values on directly affected bundles and dependencies
        let mut to_recalc = BTreeSet::new();
        for &b_idx in dirty_buses {
            let bus = &mut self.buses[b_idx];
            if !bus.valid || bus.width == 0 {
                continue;
            }
            let w = bus.width;
            bus.local_driven_value = Value::combine_like_widths(
                w,
                bus.connections
                    .iter()
                    .filter(|c| c.is_driver && c.driven_value.width() == w)
                    .map(|c| c.driven_value),
            );
            to_recalc.insert(b_idx);
            for &dep in &self.connectivity.dependent_bundles[b_idx] {
                to_recalc.insert(dep);
            }
        }

        // Phase 2: Recompute resolved bus values (degenerate vs multi-bundle splitter threads)
        let mut changed = Vec::new();
        for b_idx in to_recalc {
            if !self.buses[b_idx].valid || self.buses[b_idx].width == 0 {
                continue;
            }
            let new_val = if self.connectivity.dependent_bundles[b_idx].is_empty() {
                let mut v = self.buses[b_idx].local_driven_value;
                if let Some(pull) = self.connectivity.bundles[b_idx].pull_value {
                    v = v.pull_each_bit_towards(pull);
                }
                v
            } else {
                let w = self.buses[b_idx].width;
                let mut bits = Vec::with_capacity(w as usize);
                for bit in 0..w as usize {
                    let tid = self.connectivity.bundles[b_idx].thread_ids[bit];
                    let thread = &self.connectivity.threads[tid];
                    let mut v = Value::UNKNOWN;
                    for step in &thread.steps {
                        let drv = self.buses[step.bundle_idx].local_driven_value;
                        if drv.width() > 0 {
                            v = v.combine(drv.get(step.bit_pos as usize));
                        }
                    }
                    if v == Value::UNKNOWN {
                        if thread.pull_error {
                            v = Value::ERROR;
                        } else if thread.pull_up {
                            v = Value::TRUE;
                        } else if thread.pull_down {
                            v = Value::FALSE;
                        }
                    }
                    bits.push(v);
                }
                Value::from_bits(&bits)
            };

            if !Value::equal(self.buses[b_idx].bus_val, new_val) {
                self.buses[b_idx].bus_val = new_val;
                changed.push(b_idx);
            }
        }
        changed
    }

    pub fn bus_value_at(&self, loc: Location) -> Option<Value> {
        let &b_idx = self.connectivity.point_to_bundle.get(&loc)?;
        let bus = &self.buses[b_idx];
        if bus.valid && bus.width > 0 {
            Some(bus.bus_val)
        } else {
            None
        }
    }
}
