//! Core circuit model, netlist/splitter resolution, event-driven propagator,
//! simulator controller, undo/redo transactions, keep-connected wire routing,
//! and chronogram signal logging.

pub mod circuit;
pub mod component;
pub mod logging;
pub mod move_connect;
pub mod project;
pub mod propagator;
pub mod registry;
pub mod simulator;
pub mod soc_bus;
pub mod splitter;
pub mod state;
pub mod test_runner;
pub mod wire;
pub mod wires;

pub use circuit::{Circuit, CircuitAttributes, CircuitEvent, CircuitMutation, ComponentInstance};
pub use component::{
    ComponentFactory, ComponentId, ComponentSpecialKind, ComponentState, PaintContext, Port,
    PortKind, ShapeCmd,
};
pub use logging::{LogGranularity, LogMode, SignalHistory, SignalModel, SignalPath};
pub use move_connect::{AvoidanceMap, KeepConnectedMove, MoveConnection, MoveResult};
pub use project::{
    FileStatistics, LibraryEntry, Options, Project, ProjectFile, StatRow, UndefinedGateMode,
    VhdlUnit,
};
pub use propagator::Propagator;
pub use registry::FactoryRegistry;
pub use simulator::Simulator;
pub use soc_bus::{SocBusAccessWidth, SocBusDispatcher, SocBusError, SocBusTransaction};
pub use splitter::{SplitterAppearance, SplitterFactory, SplitterParameters};
pub use state::{CircuitState, InstanceState};
pub use test_runner::{TestBenchResult, TestFailure, TestVectorReport, TestVectorRunner};
pub use wire::{BusWidthPos, Wire};
pub use wires::{CircuitWires, WidthIncompatibility};
