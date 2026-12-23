//! LTspice / SPICE analog and mixed-signal simulation support for Logisim-evolution.
//!
//! Built on top of existing open-source crates (`thevenin`, `thevenin-types`,
//! `cirq-spice-import`, `thevenin-control`, `dune-raw`) plus runtime `libngspice` FFI.

pub mod asc;
pub mod components;
pub mod error;
pub mod ltspice_compat;
pub mod netlist;
pub mod ngspice_ffi;
pub mod rawfile;
pub mod solver;
pub mod trace;

pub use asc::{
    export_circuit_to_asc, import_asc_file, import_asc_schematic, parse_asc_bytes, parse_asc_str,
    parse_asy_str, AscFlag, AscSchematic, AscSymbol, AscText, AsySymbolDef,
};
pub use components::{register_analog_library, AnalogRuntimeState, ANALOG_LIBRARY_ID};
pub use error::SpiceError;
pub use ltspice_compat::{
    decode_ltspice_bytes, format_spice_si, parse_spice_value, prepare_ltspice_deck, PreparedDeck,
    StepAssignment, StepAxis,
};
pub use netlist::{
    apply_spice_solution_to_project, extract_spice_netlist, run_project_spice,
    validate_analog_erc, AnalogErcIssue, ExtractedNetlist, SpiceRunOptions,
};
pub use ngspice_ffi::{is_ngspice_available, run_ngspice_shared};
pub use rawfile::{
    dune_from_sim_result, parse_raw_bytes, read_raw_file, sim_result_from_dune, write_csv_bytes,
    write_raw_ascii, write_raw_binary,
};
pub use solver::{
    format_step_table, simulate_netlist, SolverBackend, SpiceMeasurement, SpiceSimulationReport,
    SpiceSummaryJson, TraceSeriesJson,
};
