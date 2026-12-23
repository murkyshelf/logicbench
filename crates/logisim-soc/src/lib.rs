//! Logisim-evolution SoC library: RV32IM RISC-V & Nios II CPUs, assemblers,
//! disassemblers, ELF32 loader, SocBus, SocMemory, SocPio, SocDma, SocVga, and JtagUart.

pub mod elf;
pub mod nios2;
pub mod peripherals;
pub mod rv32im;

use logisim_core::FactoryRegistry;
use std::sync::Arc;

pub use elf::{load_elf32_into_bus, Elf32Image, ElfError};
pub use nios2::{Nios2Factory, Nios2ProcessorState};
pub use peripherals::{
    JtagUartFactory, JtagUartState, SocBusFactory, SocDmaFactory, SocDmaState, SocMemoryFactory,
    SocMemoryState, SocPioFactory, SocPioState, SocVgaFactory, SocVgaState,
};
pub use rv32im::{Rv32imFactory, Rv32imProcessorState};

pub fn register_soc_library(reg: &mut FactoryRegistry) {
    reg.register(Arc::new(Rv32imFactory));
    reg.register(Arc::new(Nios2Factory));
    reg.register(Arc::new(SocBusFactory));
    reg.register(Arc::new(SocMemoryFactory));
    reg.register(Arc::new(SocPioFactory));
    reg.register(Arc::new(SocVgaFactory));
    reg.register(Arc::new(SocDmaFactory));
    reg.register(Arc::new(JtagUartFactory));
}
