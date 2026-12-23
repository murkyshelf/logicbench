use logisim_core::project::{Project, ProjectFile};
use logisim_core::{ComponentFactory, FactoryRegistry};
use logisim_data::{AttributeValue, Location, StandardAttrs, Value};
use logisim_soc::elf::{load_elf32_into_bus, Elf32Image, EM_RISCV};
use logisim_soc::nios2::{assemble_nios2, disassemble_nios2, Nios2ProcessorState};
use logisim_soc::rv32im::{assemble_rv32im, disassemble_rv32im, Rv32imProcessorState};
use logisim_soc::{register_soc_library, JtagUartFactory, Rv32imFactory, SocBusFactory, SocMemoryFactory, SocPioFactory};
use std::sync::Arc;

struct DirectMemoryBus {
    mem: logisim_soc::SocMemoryState,
}

impl logisim_core::SocBusDispatcher for DirectMemoryBus {
    fn dispatch_transaction(&mut self, _bus_id: &str, trans: &mut logisim_core::SocBusTransaction) {
        if trans.is_write {
            match trans.access {
                logisim_core::SocBusAccessWidth::Byte => self.mem.write_byte(trans.address, trans.write_data as u8),
                logisim_core::SocBusAccessWidth::HalfWord => {
                    let b = (trans.write_data as u16).to_le_bytes();
                    self.mem.write_byte(trans.address, b[0]);
                    self.mem.write_byte(trans.address + 1, b[1]);
                }
                logisim_core::SocBusAccessWidth::Word => self.mem.write_word(trans.address, trans.write_data),
            }
        }
        if trans.is_read {
            trans.read_data = match trans.access {
                logisim_core::SocBusAccessWidth::Byte => self.mem.read_byte(trans.address) as u32,
                logisim_core::SocBusAccessWidth::HalfWord => {
                    u16::from_le_bytes([self.mem.read_byte(trans.address), self.mem.read_byte(trans.address + 1)]) as u32
                }
                logisim_core::SocBusAccessWidth::Word => self.mem.read_word(trans.address),
            };
        }
    }
}

#[test]
fn rv32im_assemble_disassemble_and_execute() {
    let asm = r#"
        li a0, 0
        li t0, 1
        li t1, 6
    loop:
        mul t2, t0, t0
        add a0, a0, t2
        addi t0, t0, 1
        blt t0, t1, loop
        ebreak
    "#;
    let prog = assemble_rv32im(asm, 0).unwrap();
    let first_word = u32::from_le_bytes(prog.bytes[0..4].try_into().unwrap());
    assert!(disassemble_rv32im(first_word, 0).contains("addi a0"));

    let mut bus = DirectMemoryBus {
        mem: logisim_soc::SocMemoryState::default(),
    };
    for (i, &b) in prog.bytes.iter().enumerate() {
        bus.mem.write_byte(i as u32, b);
    }

    let mut cpu = Rv32imProcessorState::new(0);
    for _ in 0..100 {
        if cpu.halted {
            break;
        }
        cpu.step("SocBus", &mut bus);
    }
    assert!(cpu.halted);
    // 1^2 + 2^2 + 3^2 + 4^2 + 5^2 = 55
    assert_eq!(cpu.regs[10], 55);
}

#[test]
fn nios2_assemble_disassemble_and_execute() {
    let asm = r#"
        movi r2, 0
        movi r3, 10
        movi r4, 5
        add r2, r3, r4
        subi r2, r2, 3
        break
    "#;
    let prog = assemble_nios2(asm, 0).unwrap();
    let w0 = u32::from_le_bytes(prog.bytes[0..4].try_into().unwrap());
    assert!(disassemble_nios2(w0, 0).contains("addi r2"));

    let mut bus = DirectMemoryBus {
        mem: logisim_soc::SocMemoryState::default(),
    };
    for (i, &b) in prog.bytes.iter().enumerate() {
        bus.mem.write_byte(i as u32, b);
    }
    let mut cpu = Nios2ProcessorState::default();
    for _ in 0..20 {
        if cpu.halted {
            break;
        }
        cpu.step("SocBus", &mut bus);
    }
    assert!(cpu.halted);
    assert_eq!(cpu.regs[2], 12);
}

#[test]
fn elf32_minimal_image_parse_and_load() {
    // Construct a minimal valid ET_EXEC EM_RISCV 32-bit ELF with 1 PT_LOAD segment
    let mut elf = vec![0u8; 52 + 32 + 4];
    elf[0..4].copy_from_slice(b"\x7fELF");
    elf[4] = 1; // EI_CLASS = 32-bit
    elf[5] = 1; // EI_DATA = little endian
    elf[6] = 1;
    elf[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC
    elf[18..20].copy_from_slice(&EM_RISCV.to_le_bytes());
    elf[24..28].copy_from_slice(&0x1000u32.to_le_bytes()); // e_entry
    elf[28..32].copy_from_slice(&52u32.to_le_bytes()); // e_phoff
    elf[42..44].copy_from_slice(&32u16.to_le_bytes()); // e_phentsize
    elf[44..46].copy_from_slice(&1u16.to_le_bytes()); // e_phnum

    // Program header at offset 52
    elf[52..56].copy_from_slice(&1u32.to_le_bytes()); // PT_LOAD
    elf[56..60].copy_from_slice(&84u32.to_le_bytes()); // p_offset
    elf[60..64].copy_from_slice(&0x1000u32.to_le_bytes()); // p_vaddr
    elf[64..68].copy_from_slice(&0x1000u32.to_le_bytes()); // p_paddr
    elf[68..72].copy_from_slice(&4u32.to_le_bytes()); // p_filesz
    elf[72..76].copy_from_slice(&8u32.to_le_bytes()); // p_memsz (4 bytes BSS)
    elf[84..88].copy_from_slice(&0x0010_0073u32.to_le_bytes()); // ebreak

    let img = Elf32Image::parse(&elf, Some(EM_RISCV)).unwrap();
    assert_eq!(img.entry_point, 0x1000);
    let mut bus = DirectMemoryBus {
        mem: logisim_soc::SocMemoryState::default(),
    };
    load_elf32_into_bus(&img, "SocBus", &mut bus).unwrap();
    assert_eq!(bus.mem.read_word(0x1000), 0x0010_0073);
    assert_eq!(bus.mem.read_word(0x1004), 0);
}

#[test]
fn soc_circuit_bus_integration() {
    let mut reg = FactoryRegistry::new();
    register_soc_library(&mut reg);

    let mut pf = ProjectFile::new("soc_test");
    let circ = pf.circuits.get_mut("soc_test").unwrap();

    let bus_f = Arc::new(SocBusFactory);
    circ.add_component(bus_f.clone(), Location::new(0, 0), bus_f.default_attributes());

    let mem_f = Arc::new(SocMemoryFactory);
    circ.add_component(mem_f.clone(), Location::new(250, 0), mem_f.default_attributes());

    let pio_f = Arc::new(SocPioFactory);
    let mut pio_attrs = pio_f.default_attributes();
    pio_attrs.set("Direction", AttributeValue::Option("outputonly".to_string()));
    let pio_id = circ.add_component(pio_f, Location::new(450, 0), pio_attrs);

    let cpu_f = Arc::new(Rv32imFactory);
    let cpu_id = circ.add_component(cpu_f.clone(), Location::new(0, 200), cpu_f.default_attributes());

    let _ = (JtagUartFactory, StandardAttrs::LABEL, Value::TRUE);

    let mut proj = Project::new(pf, Arc::new(reg));
    // Load small RV32IM program that writes 0xA5 to PIO (0x10000000) and breaks
    let prog = assemble_rv32im(
        "lui t0, 0x10000\nli t1, 0xA5\nsw t1, 0(t0)\nebreak",
        0,
    )
    .unwrap();

    // Populate SocMemory directly inside root_state
    let mem_comp_id = proj.file.circuits["soc_test"].components[1].id;
    let mem_st = proj.root_state.nodes[0]
        .component_states
        .get_mut(&mem_comp_id)
        .unwrap()
        .as_any_mut()
        .downcast_mut::<logisim_soc::SocMemoryState>()
        .unwrap();
    for (i, &b) in prog.bytes.iter().enumerate() {
        mem_st.write_byte(i as u32, b);
    }

    // Drive clock pulses directly on CPU & check PIO output port
    for _ in 0..20 {
        let cpu_st = proj.root_state.nodes[0]
            .component_states
            .get_mut(&cpu_id)
            .unwrap()
            .as_any_mut()
            .downcast_mut::<Rv32imProcessorState>()
            .unwrap();
        if cpu_st.halted {
            break;
        }
        cpu_st.pending_step = true;
        proj.root_state.nodes[0].mark_component_dirty(cpu_id);
        proj.propagate();
    }

    let pio_out_loc = proj.file.circuits["soc_test"]
        .get_component(pio_id)
        .unwrap()
        .ports()[3]
        .location;
    assert_eq!(
        proj.root_state.value_at(logisim_core::state::StateId(0), pio_out_loc),
        Value::create_known_u8(8, 0xA5)
    );
}
