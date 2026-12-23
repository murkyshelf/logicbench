use crate::circuit::{Circuit, CircuitMutation, SubcircuitFactory};
use crate::component::ComponentSpecialKind;
use crate::registry::FactoryRegistry;
use crate::simulator::Simulator;
use crate::state::CircuitState;
use logisim_data::StandardAttrs;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UndefinedGateMode {
    #[default]
    Ignore,
    Error,
}

impl UndefinedGateMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ignore => "ignore",
            Self::Error => "error",
        }
    }

    pub fn parse(s: &str) -> Self {
        if s.trim() == "error" {
            Self::Error
        } else {
            Self::Ignore
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Options {
    pub gate_undefined: UndefinedGateMode,
    pub sim_limit: u32,
    pub sim_rand: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            gate_undefined: UndefinedGateMode::Ignore,
            sim_limit: 1000,
            sim_rand: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolMapping {
    pub lib_id: Option<String>,
    pub tool_name: String,
    pub modifiers: String,
    pub attrs: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolbarItem {
    Tool {
        lib_id: Option<String>,
        tool_name: String,
        attrs: Vec<(String, String)>,
    },
    Separator,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryEntry {
    /// XML `name` attribute (e.g. `"0"`, `"1"`, ...).
    pub name: String,
    /// XML `desc` attribute (e.g. `"#Wiring"`, `"file#sub.circ"`, `"jar#foo.jar#Lib"`).
    pub desc: String,
    /// Tool attribute overrides defined inside `<lib><tool ...>`.
    pub tool_overrides: Vec<(String, Vec<(String, String)>)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VhdlUnit {
    pub name: String,
    pub appearance: String,
    pub content: String,
}

#[derive(Clone, Debug, Default)]
pub struct ProjectFile {
    pub source_version: String,
    pub libraries: Vec<LibraryEntry>,
    pub main_circuit: String,
    pub options: Options,
    pub mappings: Vec<ToolMapping>,
    pub toolbar: Vec<ToolbarItem>,
    pub circuits: HashMap<String, Circuit>,
    pub circuit_order: Vec<String>,
    pub vhdl_units: Vec<VhdlUnit>,
    pub messages: Vec<String>,
    pub file_path: Option<PathBuf>,
}

impl ProjectFile {
    pub fn new(main_name: impl Into<String>) -> Self {
        let name = main_name.into();
        let mut circuits = HashMap::new();
        circuits.insert(name.clone(), Circuit::new(name.clone()));
        Self {
            source_version: "5.2.0-dev".to_string(),
            libraries: default_library_entries(),
            main_circuit: name.clone(),
            options: Options::default(),
            mappings: Vec::new(),
            toolbar: Vec::new(),
            circuits,
            circuit_order: vec![name],
            vhdl_units: Vec::new(),
            messages: Vec::new(),
            file_path: None,
        }
    }

    pub fn add_circuit(&mut self, circuit: Circuit) {
        let name = circuit.name.clone();
        if !self.circuit_order.contains(&name) {
            self.circuit_order.push(name.clone());
        }
        self.circuits.insert(name, circuit);
    }

    /// Refreshes `SubcircuitFactory` port/bounds caches after subcircuits are edited.
    pub fn refresh_subcircuit_factories(&mut self) {
        let snapshots: HashMap<String, Circuit> = self.circuits.clone();
        for circ in self.circuits.values_mut() {
            for comp in &mut circ.components {
                if comp.factory.special_kind() == ComponentSpecialKind::Subcircuit {
                    if let Some(target) = comp.factory.subcircuit_name(&comp.attrs) {
                        if let Some(sub_circ) = snapshots.get(&target) {
                            let facing = comp.attrs.get_direction(
                                StandardAttrs::FACING,
                                logisim_data::Direction::East,
                            );
                            comp.factory =
                                Arc::new(SubcircuitFactory::from_circuit(sub_circ, facing));
                        }
                    }
                }
            }
        }
    }

    /// Checks whether adding a call from `caller` to `callee` would create a subcircuit cycle.
    pub fn would_create_cycle(&self, caller: &str, callee: &str) -> bool {
        if caller == callee {
            return true;
        }
        let mut visited = HashSet::new();
        let mut stack = vec![callee.to_string()];
        while let Some(cur) = stack.pop() {
            if cur == caller {
                return true;
            }
            if !visited.insert(cur.clone()) {
                continue;
            }
            if let Some(circ) = self.circuits.get(&cur) {
                for comp in &circ.components {
                    if comp.factory.special_kind() == ComponentSpecialKind::Subcircuit {
                        if let Some(target) = comp.factory.subcircuit_name(&comp.attrs) {
                            stack.push(target);
                        }
                    }
                }
            }
        }
        false
    }
}

pub fn default_library_entries() -> Vec<LibraryEntry> {
    [
        "Wiring",
        "Gates",
        "Plexers",
        "Arithmetic",
        "FPArithmetic",
        "Memory",
        "I/O",
        "TTL",
        "HDL-IP",
        "TCL",
        "Base",
        "BFH-Praktika",
        "Input/Output-Extra",
        "Soc",
        "Analog",
    ]
    .iter()
    .enumerate()
    .map(|(i, id)| LibraryEntry {
        name: i.to_string(),
        desc: format!("#{id}"),
        tool_overrides: Vec::new(),
    })
    .collect()
}

/// Complete open project state with simulation, current circuit, and undo/redo history (`MAX = 64`).
pub struct Project {
    pub file: ProjectFile,
    pub registry: Arc<FactoryRegistry>,
    pub current_circuit: String,
    pub simulator: Simulator,
    pub root_state: CircuitState,
    undo_stack: Vec<CircuitMutation>,
    redo_stack: Vec<CircuitMutation>,
    pub dirty: bool,
    pub revision: u64,
}

impl Project {
    pub const MAX_UNDO_SIZE: usize = 64;

    pub fn new(mut file: ProjectFile, registry: Arc<FactoryRegistry>) -> Self {
        let current = if file.circuits.contains_key(&file.main_circuit) {
            file.main_circuit.clone()
        } else {
            file.circuit_order
                .first()
                .cloned()
                .unwrap_or_else(|| "main".to_string())
        };
        let mut sim = Simulator::new(&file.options);
        let mut root_state = CircuitState::new_root(&file.circuits, &current, file.options.clone());
        sim.propagator
            .propagate(&mut file.circuits, &mut root_state);
        Self {
            file,
            registry,
            current_circuit: current,
            simulator: sim,
            root_state,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            dirty: false,
            revision: 0,
        }
    }

    pub fn switch_circuit(&mut self, name: &str) {
        if self.file.circuits.contains_key(name) {
            self.current_circuit = name.to_string();
            self.rebuild_state();
        }
    }

    pub fn rebuild_state(&mut self) {
        self.file.refresh_subcircuit_factories();
        self.root_state = CircuitState::new_root(
            &self.file.circuits,
            &self.current_circuit,
            self.file.options.clone(),
        );
        self.simulator
            .propagator
            .propagate(&mut self.file.circuits, &mut self.root_state);
    }

    pub fn apply_edit(&mut self, circuit_name: &str, f: impl FnOnce(&mut Circuit)) {
        let Some(circ) = self.file.circuits.get_mut(circuit_name) else {
            return;
        };
        let before_components = circ.components.clone();
        let before_wires = circ.wires.clone();
        f(circ);
        circ.repair_wires();
        let after_components = circ.components.clone();
        let after_wires = circ.wires.clone();

        if self.undo_stack.len() >= Self::MAX_UNDO_SIZE {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(CircuitMutation {
            circuit_name: circuit_name.to_string(),
            before_components,
            before_wires,
            after_components,
            after_wires,
        });
        self.redo_stack.clear();
        self.mark_changed();
        self.file.refresh_subcircuit_factories();
        self.root_state.rebuild_connectivity(&self.file.circuits);
        if self.simulator.auto_propagating {
            self.simulator
                .propagator
                .propagate(&mut self.file.circuits, &mut self.root_state);
        }
    }

    pub fn mark_changed(&mut self) {
        self.dirty = true;
        self.revision += 1;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(mut m) = self.undo_stack.pop() else {
            return false;
        };
        if let Some(circ) = self.file.circuits.get_mut(&m.circuit_name) {
            std::mem::swap(&mut circ.components, &mut m.before_components);
            std::mem::swap(&mut circ.wires, &mut m.before_wires);
            std::mem::swap(&mut m.after_components, &mut m.before_components);
            std::mem::swap(&mut m.after_wires, &mut m.before_wires);
            self.redo_stack.push(m);
            self.mark_changed();
            self.file.refresh_subcircuit_factories();
            self.root_state.rebuild_connectivity(&self.file.circuits);
            if self.simulator.auto_propagating {
                self.simulator
                    .propagator
                    .propagate(&mut self.file.circuits, &mut self.root_state);
            }
            return true;
        }
        false
    }

    pub fn redo(&mut self) -> bool {
        let Some(mut m) = self.redo_stack.pop() else {
            return false;
        };
        if let Some(circ) = self.file.circuits.get_mut(&m.circuit_name) {
            std::mem::swap(&mut circ.components, &mut m.after_components);
            std::mem::swap(&mut circ.wires, &mut m.after_wires);
            std::mem::swap(&mut m.before_components, &mut m.after_components);
            std::mem::swap(&mut m.before_wires, &mut m.after_wires);
            self.undo_stack.push(m);
            self.mark_changed();
            self.file.refresh_subcircuit_factories();
            self.root_state.rebuild_connectivity(&self.file.circuits);
            if self.simulator.auto_propagating {
                self.simulator
                    .propagator
                    .propagate(&mut self.file.circuits, &mut self.root_state);
            }
            return true;
        }
        false
    }

    pub fn propagate(&mut self) -> bool {
        self.simulator
            .propagator
            .propagate(&mut self.file.circuits, &mut self.root_state)
    }

    pub fn tick(&mut self, half_ticks: u64) -> bool {
        self.simulator
            .tick(&mut self.file.circuits, &mut self.root_state, half_ticks)
    }
}

/// Statistics matching `com.cburch.logisim.file.FileStatistics` (`--tty stats`).
#[derive(Clone, Debug)]
pub struct StatRow {
    pub factory_name: String,
    pub library_name: String,
    pub unique_count: usize,
    pub recursive_count: usize,
}

#[derive(Clone, Debug)]
pub struct FileStatistics {
    pub rows: Vec<StatRow>,
    pub total_unique_without: usize,
    pub total_recursive_without: usize,
    pub total_unique_with: usize,
    pub total_recursive_with: usize,
}

impl FileStatistics {
    pub fn compute(file: &ProjectFile, circuit_name: &str) -> Self {
        let mut counts: BTreeMap<(String, String), (usize, usize)> = BTreeMap::new();
        let mut visited_unique = HashSet::new();
        Self::walk(file, circuit_name, 1, &mut visited_unique, &mut counts);

        let mut rows = Vec::new();
        let mut total_unique_without = 0usize;
        let mut total_recursive_without = 0usize;
        let mut total_unique_with = 0usize;
        let mut total_recursive_with = 0usize;

        for ((lib, name), (uniq, rec)) in counts {
            let is_sub = lib.is_empty() || lib == "-";
            if !is_sub {
                total_unique_without += uniq;
                total_recursive_without += rec;
            }
            total_unique_with += uniq;
            total_recursive_with += rec;
            rows.push(StatRow {
                factory_name: name,
                library_name: if lib.is_empty() { "-".to_string() } else { lib },
                unique_count: uniq,
                recursive_count: rec,
            });
        }

        Self {
            rows,
            total_unique_without,
            total_recursive_without,
            total_unique_with,
            total_recursive_with,
        }
    }

    fn walk(
        file: &ProjectFile,
        circuit_name: &str,
        mult: usize,
        visited_unique: &mut HashSet<String>,
        counts: &mut BTreeMap<(String, String), (usize, usize)>,
    ) {
        let Some(circ) = file.circuits.get(circuit_name) else {
            return;
        };
        let count_unique = visited_unique.insert(circuit_name.to_string());
        for comp in &circ.components {
            if comp.factory.special_kind() == ComponentSpecialKind::Subcircuit {
                let target = comp
                    .factory
                    .subcircuit_name(&comp.attrs)
                    .unwrap_or_else(|| "Subcircuit".to_string());
                let entry = counts
                    .entry(("-".to_string(), target.clone()))
                    .or_insert((0, 0));
                if count_unique {
                    entry.0 += 1;
                }
                entry.1 += mult;
                Self::walk(file, &target, mult, visited_unique, counts);
            } else {
                let lib = comp.factory.library_id().to_string();
                let name = comp.factory.display_name();
                let entry = counts.entry((lib, name)).or_insert((0, 0));
                if count_unique {
                    entry.0 += 1;
                }
                entry.1 += mult;
            }
        }
    }
}

pub fn valid_vhdl_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphabetic() {
        return false;
    }
    if s.ends_with('_') || s.contains("__") {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
