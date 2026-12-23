pub mod arith;
pub mod base;
pub mod bfh;
pub mod extra_io;
pub mod fparith;
pub mod gates;
pub mod io;
pub mod memory;
pub mod plexers;
pub mod ttl;
pub mod wiring;

use logisim_core::FactoryRegistry;

/// Registers all built-in Logisim-evolution component libraries:
/// Base, Wiring (with Splitter), Gates, Plexers, Arithmetic, FPArithmetic,
/// Memory, I/O, TTL (all 85 74-series ICs), HDL-IP, TCL, BFH-Praktika,
/// Input/Output-Extra, Soc, and Analog (LTspice/SPICE).
pub fn register_all_builtin(reg: &mut FactoryRegistry) {
    base::register_base_library(reg);
    wiring::register_wiring_library(reg);
    gates::register_gates_library(reg);
    plexers::register_plexers_library(reg);
    arith::register_arithmetic_library(reg);
    fparith::register_fp_arithmetic_library(reg);
    memory::register_memory_library(reg);
    io::register_io_library(reg);
    ttl::register_ttl_library(reg);
    logisim_hdl::register_hdl_and_tcl_libraries(reg);
    bfh::register_bfh_library(reg);
    extra_io::register_extra_io_library(reg);
    logisim_soc::register_soc_library(reg);
    logisim_spice::register_analog_library(reg);
}

/// Builds a fresh `FactoryRegistry` populated with all built-in libraries.
pub fn create_builtin_registry() -> FactoryRegistry {
    let mut reg = FactoryRegistry::new();
    register_all_builtin(&mut reg);
    reg
}
