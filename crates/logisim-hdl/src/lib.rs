//! VHDL/BLIF/TCL components, Yosys Verilog/JSON importer, FPGA board XML
//! parser, DRC netlist validation, VHDL/Verilog HDL code generator, and toolchain drivers.

pub mod blif;
pub mod boards;
pub mod flow;
pub mod program;
pub mod reports;
pub mod rtl;
pub mod fpga;
mod hierarchy;
mod sequential;
pub mod synthesis;
pub mod tcl;
pub mod toolcheck;
pub mod verilog;
pub mod vhdl;

use logisim_core::FactoryRegistry;
use std::sync::Arc;

pub use blif::{BlifCircuitComponentFactory, DenseLogicCircuit};
pub use fpga::{
    generate_circuit_hdl, parse_board_xml, run_drc, DrcIssue, DrcSeverity, FpgaBoard,
    FpgaIoComponent, HdlGenerationResult,
};
pub use tcl::{TclConsoleRedsFactory, TclGenericFactory};
pub use verilog::{import_yosys_json, synthesize_verilog, UndefinedPolicy, VerilogImportResult};
pub use vhdl::{parse_vhdl_entity, VhdlEntityComponentFactory, VhdlEntityParsed};

pub fn register_hdl_and_tcl_libraries(reg: &mut FactoryRegistry) {
    reg.register(Arc::new(VhdlEntityComponentFactory));
    reg.register(Arc::new(BlifCircuitComponentFactory));
    reg.register(Arc::new(TclGenericFactory));
    reg.register(Arc::new(TclConsoleRedsFactory));
}
