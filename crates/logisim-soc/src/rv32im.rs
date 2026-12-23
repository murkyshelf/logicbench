use crate::peripherals::{parse_asm_number, split_asm_tokens};
use logisim_core::{
    impl_component_state, ComponentFactory, ComponentSpecialKind, InstanceState, PaintContext,
    Port, ShapeCmd, SocBusAccessWidth, SocBusDispatcher, SocBusError, SocBusTransaction,
};
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, Bounds, Color, FontSpec, FontStyle,
    StandardAttrs, Value,
};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const PLIC_DEFAULT_BASE: u32 = 0x0C00_0000;
pub const PLIC_MMIO_SIZE: u32 = 0x0040_0000;

/// Full RV32IM + Zicsr + PLIC processor state (`Rv32im`).
#[derive(Clone, Debug)]
pub struct Rv32imProcessorState {
    pub regs: [u32; 32],
    pub pc: u32,
    pub reset_vector: u32,
    pub csrs: BTreeMap<u16, u32>,
    pub plic_pending: [u32; 2],
    pub plic_enable: [u32; 2],
    pub plic_threshold: u32,
    pub plic_priority: [u32; 64],
    pub halted: bool,
    pub last_error: Option<String>,
    pub breakpoints: HashSet<u32>,
    pub last_clk: Value,
    pub pending_step: bool,
    pub irq_lines: u32,
    pub instr_count: u64,
}

impl Default for Rv32imProcessorState {
    fn default() -> Self {
        Self::new(0)
    }
}

impl Rv32imProcessorState {
    pub fn new(reset_vector: u32) -> Self {
        let mut csrs = BTreeMap::new();
        for addr in [
            0xF11u16, 0xF12, 0xF13, 0xF14, 0x300, 0x301, 0x304, 0x305, 0x340, 0x341, 0x342, 0x343,
            0x344, 0x7B0, 0x7B1, 0x7A0, 0x7A1, 0x7A2, 0x7A4,
        ] {
            csrs.insert(addr, 0);
        }
        csrs.insert(0x301, 0x4000_1100); // RV32IM MISA
        Self {
            regs: [0; 32],
            pc: reset_vector,
            reset_vector,
            csrs,
            plic_pending: [0; 2],
            plic_enable: [0; 2],
            plic_threshold: 0,
            plic_priority: [1; 64],
            halted: false,
            last_error: None,
            breakpoints: HashSet::new(),
            last_clk: Value::FALSE,
            pending_step: false,
            irq_lines: 0,
            instr_count: 0,
        }
    }

    pub fn reset(&mut self) {
        let bps = self.breakpoints.clone();
        *self = Self::new(self.reset_vector);
        self.breakpoints = bps;
    }

    pub fn set_reg(&mut self, idx: usize, val: u32) {
        if idx != 0 && idx < 32 {
            self.regs[idx] = val;
        }
    }

    /// Executes a single RV32IM instruction cycle across `bus`.
    pub fn step(&mut self, bus_id: &str, bus: &mut dyn SocBusDispatcher) {
        if self.halted {
            return;
        }

        // Check external PLIC interrupt delivery (MSTATUS.MIE bit 3 && MIE.MEIE bit 11)
        let mstatus = *self.csrs.get(&0x300).unwrap_or(&0);
        let mie = *self.csrs.get(&0x304).unwrap_or(&0);
        let plic_fire = (self.plic_pending[0] & self.plic_enable[0]) != 0
            || (self.plic_pending[1] & self.plic_enable[1]) != 0;
        if plic_fire && (mstatus & (1 << 3)) != 0 && (mie & (1 << 11)) != 0 {
            let mip = *self.csrs.get(&0x344).unwrap_or(&0) | (1 << 11);
            self.csrs.insert(0x344, mip);
            self.trap(0x8000_000B, 0);
            return;
        }

        if self.breakpoints.contains(&self.pc) && self.instr_count > 0 {
            self.halted = true;
            return;
        }

        // Instruction fetch
        let mut ftr = SocBusTransaction::read(self.pc, SocBusAccessWidth::Word, "Rv32im");
        bus.dispatch_transaction(bus_id, &mut ftr);
        if ftr.has_error() {
            self.halted = true;
            self.last_error = Some(format!(
                "Instruction fetch error at 0x{:08x}: {}",
                self.pc,
                ftr.error.as_str()
            ));
            return;
        }

        let instr = ftr.read_data;
        self.execute_word(instr, bus_id, bus);
        self.regs[0] = 0;
        self.instr_count += 1;
    }

    fn trap(&mut self, mcause: u32, mtval: u32) {
        let mstatus = *self.csrs.get(&0x300).unwrap_or(&0);
        let mie_bit = (mstatus >> 3) & 1;
        let next_mstatus = (mstatus & !((1 << 3) | (1 << 7))) | (mie_bit << 7);
        self.csrs.insert(0x300, next_mstatus);
        self.csrs.insert(0x341, self.pc);
        self.csrs.insert(0x342, mcause);
        self.csrs.insert(0x343, mtval);
        let mtvec = *self.csrs.get(&0x305).unwrap_or(&0);
        self.pc = mtvec & !3;
    }

    fn execute_word(&mut self, instr: u32, bus_id: &str, bus: &mut dyn SocBusDispatcher) {
        let opcode = instr & 0x7F;
        let rd = ((instr >> 7) & 0x1F) as usize;
        let funct3 = (instr >> 12) & 0x7;
        let rs1 = ((instr >> 15) & 0x1F) as usize;
        let rs2 = ((instr >> 20) & 0x1F) as usize;
        let funct7 = (instr >> 25) & 0x7F;
        let mut next_pc = self.pc.wrapping_add(4);

        match opcode {
            // LUI
            0x37 => self.set_reg(rd, instr & 0xFFFF_F000),
            // AUIPC
            0x17 => self.set_reg(rd, self.pc.wrapping_add(instr & 0xFFFF_F000)),
            // JAL
            0x6F => {
                let imm = decode_j_imm(instr);
                self.set_reg(rd, next_pc);
                next_pc = self.pc.wrapping_add(imm as u32);
            }
            // JALR
            0x67 => {
                let imm = decode_i_imm(instr);
                let target = (self.regs[rs1].wrapping_add(imm as u32)) & !1;
                self.set_reg(rd, next_pc);
                next_pc = target;
            }
            // BRANCH
            0x63 => {
                let imm = decode_b_imm(instr);
                let a = self.regs[rs1];
                let b = self.regs[rs2];
                let take = match funct3 {
                    0 => a == b,
                    1 => a != b,
                    4 => (a as i32) < (b as i32),
                    5 => (a as i32) >= (b as i32),
                    6 => a < b,
                    7 => a >= b,
                    _ => false,
                };
                if take {
                    next_pc = self.pc.wrapping_add(imm as u32);
                }
            }
            // LOAD
            0x03 => {
                let addr = self.regs[rs1].wrapping_add(decode_i_imm(instr) as u32);
                let width = match funct3 {
                    0 | 4 => SocBusAccessWidth::Byte,
                    1 | 5 => SocBusAccessWidth::HalfWord,
                    2 => SocBusAccessWidth::Word,
                    _ => {
                        self.trap(2, instr);
                        return;
                    }
                };
                let mut tr = SocBusTransaction::read(addr, width, "Rv32im");
                bus.dispatch_transaction(bus_id, &mut tr);
                if tr.has_error() {
                    self.trap(5, addr);
                    return;
                }
                let val = match funct3 {
                    0 => ((tr.read_data as i8) as i32) as u32,
                    1 => ((tr.read_data as i16) as i32) as u32,
                    2 => tr.read_data,
                    4 => tr.read_data & 0xFF,
                    5 => tr.read_data & 0xFFFF,
                    _ => tr.read_data,
                };
                self.set_reg(rd, val);
            }
            // STORE
            0x23 => {
                let addr = self.regs[rs1].wrapping_add(decode_s_imm(instr) as u32);
                let width = match funct3 {
                    0 => SocBusAccessWidth::Byte,
                    1 => SocBusAccessWidth::HalfWord,
                    2 => SocBusAccessWidth::Word,
                    _ => {
                        self.trap(2, instr);
                        return;
                    }
                };
                let mut tr = SocBusTransaction::write(addr, self.regs[rs2], width, "Rv32im");
                bus.dispatch_transaction(bus_id, &mut tr);
                if tr.has_error() {
                    self.trap(7, addr);
                    return;
                }
            }
            // OP-IMM
            0x13 => {
                let imm = decode_i_imm(instr);
                let uimm = imm as u32;
                let shamt = rs2 as u32;
                let a = self.regs[rs1];
                let res = match funct3 {
                    0 => a.wrapping_add(uimm),
                    1 => a.wrapping_shl(shamt),
                    2 => u32::from((a as i32) < imm),
                    3 => u32::from(a < uimm),
                    4 => a ^ uimm,
                    5 => {
                        if (funct7 & 0x20) != 0 {
                            ((a as i32).wrapping_shr(shamt)) as u32
                        } else {
                            a.wrapping_shr(shamt)
                        }
                    }
                    6 => a | uimm,
                    7 => a & uimm,
                    _ => 0,
                };
                self.set_reg(rd, res);
            }
            // OP (RV32I + M)
            0x33 => {
                let a = self.regs[rs1];
                let b = self.regs[rs2];
                let res = if funct7 == 0x01 {
                    // M extension
                    match funct3 {
                        0 => a.wrapping_mul(b),
                        1 => ((((a as i32) as i64) * ((b as i32) as i64)) >> 32) as u32,
                        2 => ((((a as i32) as i64) * (b as u64 as i64)) >> 32) as u32,
                        3 => (((a as u64) * (b as u64)) >> 32) as u32,
                        4 => {
                            let sa = a as i32;
                            let sb = b as i32;
                            if sb == 0 {
                                u32::MAX
                            } else if sa == i32::MIN && sb == -1 {
                                sa as u32
                            } else {
                                (sa / sb) as u32
                            }
                        }
                        5 => {
                            if b == 0 {
                                u32::MAX
                            } else {
                                a / b
                            }
                        }
                        6 => {
                            let sa = a as i32;
                            let sb = b as i32;
                            if sb == 0 {
                                a
                            } else if sa == i32::MIN && sb == -1 {
                                0
                            } else {
                                (sa % sb) as u32
                            }
                        }
                        7 => {
                            if b == 0 {
                                a
                            } else {
                                a % b
                            }
                        }
                        _ => 0,
                    }
                } else {
                    match (funct3, funct7) {
                        (0, 0x00) => a.wrapping_add(b),
                        (0, 0x20) => a.wrapping_sub(b),
                        (1, 0x00) => a.wrapping_shl(b & 0x1F),
                        (2, 0x00) => u32::from((a as i32) < (b as i32)),
                        (3, 0x00) => u32::from(a < b),
                        (4, 0x00) => a ^ b,
                        (5, 0x00) => a.wrapping_shr(b & 0x1F),
                        (5, 0x20) => ((a as i32).wrapping_shr(b & 0x1F)) as u32,
                        (6, 0x00) => a | b,
                        (7, 0x00) => a & b,
                        _ => {
                            self.trap(2, instr);
                            return;
                        }
                    }
                };
                self.set_reg(rd, res);
            }
            // FENCE
            0x0F => {}
            // SYSTEM / CSR
            0x73 => {
                if funct3 == 0 {
                    match instr >> 20 {
                        0 => self.trap(11, 0), // ECALL
                        1 => {
                            self.halted = true; // EBREAK
                            return;
                        }
                        0x302 => {
                            // MRET
                            let mstatus = *self.csrs.get(&0x300).unwrap_or(&0);
                            let mpie = (mstatus >> 7) & 1;
                            let next_ms = (mstatus & !(1 << 3)) | (mpie << 3) | (1 << 7);
                            self.csrs.insert(0x300, next_ms);
                            next_pc = *self.csrs.get(&0x341).unwrap_or(&0);
                        }
                        0x105 => {} // WFI
                        _ => {}
                    }
                } else {
                    let csr = ((instr >> 20) & 0xFFF) as u16;
                    let old = *self.csrs.get(&csr).unwrap_or(&0);
                    let src = if (funct3 & 4) != 0 {
                        rs1 as u32
                    } else {
                        self.regs[rs1]
                    };
                    let ro = matches!(csr, 0xF11..=0xF14 | 0x7A4);
                    let new_val = match funct3 & 3 {
                        1 => Some(src),
                        2 => if src != 0 { Some(old | src) } else { None },
                        3 => if src != 0 { Some(old & !src) } else { None },
                        _ => None,
                    };
                    self.set_reg(rd, old);
                    if let Some(nv) = new_val {
                        if !ro {
                            self.csrs.insert(csr, nv);
                        }
                    }
                }
            }
            _ => {
                self.halted = true;
                self.last_error = Some(format!(
                    "Illegal RV32IM instruction 0x{instr:08x} at 0x{:08x}",
                    self.pc
                ));
                return;
            }
        }
        self.pc = next_pc;
    }
}

impl_component_state!(Rv32imProcessorState);

#[inline]
fn decode_i_imm(instr: u32) -> i32 {
    (instr as i32) >> 20
}

#[inline]
fn decode_s_imm(instr: u32) -> i32 {
    let raw = (((instr >> 25) & 0x7F) << 5) | ((instr >> 7) & 0x1F);
    ((raw << 20) as i32) >> 20
}

#[inline]
fn decode_b_imm(instr: u32) -> i32 {
    let raw = (((instr >> 31) & 1) << 12)
        | (((instr >> 7) & 1) << 11)
        | (((instr >> 25) & 0x3F) << 5)
        | (((instr >> 8) & 0xF) << 1);
    ((raw << 19) as i32) >> 19
}

#[inline]
fn decode_j_imm(instr: u32) -> i32 {
    let raw = (((instr >> 31) & 1) << 20)
        | (((instr >> 12) & 0xFF) << 12)
        | (((instr >> 20) & 1) << 11)
        | (((instr >> 21) & 0x3FF) << 1);
    ((raw << 11) as i32) >> 11
}

// ---------------------------------------------------------------------------
// RV32IM Disassembler & Assembler
// ---------------------------------------------------------------------------

pub fn disassemble_rv32im(word: u32, pc: u32) -> String {
    let opcode = word & 0x7F;
    let rd = ((word >> 7) & 0x1F) as usize;
    let f3 = (word >> 12) & 0x7;
    let rs1 = ((word >> 15) & 0x1F) as usize;
    let rs2 = ((word >> 20) & 0x1F) as usize;
    let f7 = (word >> 25) & 0x7F;
    let r = reg_abi_name;

    match opcode {
        0x37 => format!("lui {}, 0x{:x}", r(rd), (word >> 12) & 0xF_FFFF),
        0x17 => format!("auipc {}, 0x{:x}", r(rd), (word >> 12) & 0xF_FFFF),
        0x6F => {
            let target = pc.wrapping_add(decode_j_imm(word) as u32);
            format!("jal {}, 0x{target:x}", r(rd))
        }
        0x67 => format!("jalr {}, {}({})", r(rd), decode_i_imm(word), r(rs1)),
        0x63 => {
            let target = pc.wrapping_add(decode_b_imm(word) as u32);
            let op = match f3 {
                0 => "beq",
                1 => "bne",
                4 => "blt",
                5 => "bge",
                6 => "bltu",
                7 => "bgeu",
                _ => "b?",
            };
            format!("{op} {}, {}, 0x{target:x}", r(rs1), r(rs2))
        }
        0x03 => {
            let op = match f3 {
                0 => "lb",
                1 => "lh",
                2 => "lw",
                4 => "lbu",
                5 => "lhu",
                _ => "l?",
            };
            format!("{op} {}, {}({})", r(rd), decode_i_imm(word), r(rs1))
        }
        0x23 => {
            let op = match f3 {
                0 => "sb",
                1 => "sh",
                2 => "sw",
                _ => "s?",
            };
            format!("{op} {}, {}({})", r(rs2), decode_s_imm(word), r(rs1))
        }
        0x13 => {
            if word == 0x0000_0013 {
                return "nop".to_string();
            }
            let imm = decode_i_imm(word);
            let op = match f3 {
                0 => "addi",
                1 => return format!("slli {}, {}, {}", r(rd), r(rs1), rs2),
                2 => "slti",
                3 => "sltiu",
                4 => "xori",
                5 => {
                    return format!(
                        "{} {}, {}, {}",
                        if (f7 & 0x20) != 0 { "srai" } else { "srli" },
                        r(rd),
                        r(rs1),
                        rs2
                    )
                }
                6 => "ori",
                7 => "andi",
                _ => "?",
            };
            format!("{op} {}, {}, {imm}", r(rd), r(rs1))
        }
        0x33 => {
            let op = if f7 == 0x01 {
                match f3 {
                    0 => "mul",
                    1 => "mulh",
                    2 => "mulhsu",
                    3 => "mulhu",
                    4 => "div",
                    5 => "divu",
                    6 => "rem",
                    7 => "remu",
                    _ => "m?",
                }
            } else {
                match (f3, f7) {
                    (0, 0x00) => "add",
                    (0, 0x20) => "sub",
                    (1, 0x00) => "sll",
                    (2, 0x00) => "slt",
                    (3, 0x00) => "sltu",
                    (4, 0x00) => "xor",
                    (5, 0x00) => "srl",
                    (5, 0x20) => "sra",
                    (6, 0x00) => "or",
                    (7, 0x00) => "and",
                    _ => "op?",
                }
            };
            format!("{op} {}, {}, {}", r(rd), r(rs1), r(rs2))
        }
        0x73 => match word {
            0x0000_0073 => "ecall".to_string(),
            0x0010_0073 => "ebreak".to_string(),
            0x3020_0073 => "mret".to_string(),
            0x1050_0073 => "wfi".to_string(),
            _ => format!(".word 0x{word:08x}"),
        },
        _ => format!(".word 0x{word:08x}"),
    }
}

pub fn reg_abi_name(idx: usize) -> &'static str {
    const NAMES: [&str; 32] = [
        "zero", "ra", "sp", "gp", "tp", "t0", "t1", "t2", "s0", "s1", "a0", "a1", "a2", "a3",
        "a4", "a5", "a6", "a7", "s2", "s3", "s4", "s5", "s6", "s7", "s8", "s9", "s10", "s11",
        "t3", "t4", "t5", "t6",
    ];
    NAMES.get(idx).copied().unwrap_or("x?")
}

fn parse_rv32_reg(tok: &str) -> Result<u32, String> {
    let low = tok.trim().to_ascii_lowercase();
    if let Some(num) = low.strip_prefix('x') {
        if let Ok(n) = num.parse::<u32>() {
            if n < 32 {
                return Ok(n);
            }
        }
    }
    match low.as_str() {
        "zero" => Ok(0),
        "ra" => Ok(1),
        "sp" => Ok(2),
        "gp" => Ok(3),
        "tp" => Ok(4),
        "t0" => Ok(5),
        "t1" => Ok(6),
        "t2" => Ok(7),
        "s0" | "fp" => Ok(8),
        "s1" => Ok(9),
        "a0" => Ok(10),
        "a1" => Ok(11),
        "a2" => Ok(12),
        "a3" => Ok(13),
        "a4" => Ok(14),
        "a5" => Ok(15),
        "a6" => Ok(16),
        "a7" => Ok(17),
        "s2" => Ok(18),
        "s3" => Ok(19),
        "s4" => Ok(20),
        "s5" => Ok(21),
        "s6" => Ok(22),
        "s7" => Ok(23),
        "s8" => Ok(24),
        "s9" => Ok(25),
        "s10" => Ok(26),
        "s11" => Ok(27),
        "t3" => Ok(28),
        "t4" => Ok(29),
        "t5" => Ok(30),
        "t6" => Ok(31),
        _ => Err(format!("unknown RV32 register '{tok}'")),
    }
}

#[derive(Clone, Debug)]
pub struct AssembledProgram {
    pub base_addr: u32,
    pub bytes: Vec<u8>,
    pub labels: BTreeMap<String, u32>,
}

/// Two-pass RV32IM assembler supporting labels, `.word`/`.byte`/`.asciz`/`.equ`, and pseudo-ops.
pub fn assemble_rv32im(source: &str, base_addr: u32) -> Result<AssembledProgram, String> {
    let mut labels: BTreeMap<String, u32> = BTreeMap::new();
    let mut equs: HashMap<String, i64> = HashMap::new();
    let mut items: Vec<(u32, String, Vec<String>)> = Vec::new();
    let mut pc = base_addr;

    for raw_line in source.lines() {
        let mut tokens = split_asm_tokens(raw_line);
        while let Some(first) = tokens.first() {
            if let Some(lbl) = first.strip_suffix(':') {
                if labels.insert(lbl.to_string(), pc).is_some() {
                    return Err(format!("duplicate label '{lbl}'"));
                }
                tokens.remove(0);
            } else {
                break;
            }
        }
        if tokens.is_empty() {
            continue;
        }
        let op = tokens[0].to_ascii_lowercase();
        let args = tokens[1..].to_vec();
        match op.as_str() {
            ".text" | ".data" | ".globl" | ".global" => {}
            ".equ" => {
                if args.len() >= 2 {
                    equs.insert(args[0].clone(), parse_asm_number(&args[1])?);
                }
            }
            ".org" => {
                if let Some(a) = args.first() {
                    pc = parse_asm_number(a)? as u32;
                }
            }
            ".align" => {
                let n = args.first().map(|s| parse_asm_number(s)).transpose()?.unwrap_or(2) as u32;
                let align = 1u32 << n.min(12);
                pc = (pc + align - 1) & !(align - 1);
            }
            ".word" => {
                let sz = (args.len() as u32) * 4;
                items.push((pc, op, args));
                pc += sz;
            }
            ".half" => {
                let sz = (args.len() as u32) * 2;
                items.push((pc, op, args));
                pc += sz;
            }
            ".byte" => {
                let sz = args.len() as u32;
                items.push((pc, op, args));
                pc += sz;
            }
            ".asciz" | ".string" => {
                let s = unquote_str(args.first().map(String::as_str).unwrap_or(""));
                let sz = s.len() as u32 + 1;
                items.push((pc, op, args));
                pc += sz;
            }
            ".space" | ".zero" => {
                let n = args.first().map(|s| parse_asm_number(s)).transpose()?.unwrap_or(0) as u32;
                items.push((pc, op, args));
                pc += n;
            }
            "li" => {
                // Worst-case 2 instructions (lui + addi) when constant doesn't fit 12-bit signed
                let val = resolve_imm_or_equ(&args[1], &equs).ok();
                let count = match val {
                    Some(v) if (-2048..=2047).contains(&v) => 1,
                    _ => 2,
                };
                items.push((pc, op, args));
                pc += count * 4;
            }
            "la" | "call" => {
                items.push((pc, op, args));
                pc += 8;
            }
            _ => {
                items.push((pc, op, args));
                pc += 4;
            }
        }
    }

    let mut bytes = Vec::new();
    for (cur_pc, op, args) in items {
        while bytes.len() < (cur_pc - base_addr) as usize {
            bytes.push(0);
        }
        let resolve = |tok: &str| -> Result<i64, String> {
            if let Some(&v) = labels.get(tok) {
                return Ok(v as i64);
            }
            if let Some(&v) = equs.get(tok) {
                return Ok(v);
            }
            parse_asm_number(tok)
        };

        let emit_word = |buf: &mut Vec<u8>, w: u32| {
            buf.extend_from_slice(&w.to_le_bytes());
        };

        match op.as_str() {
            ".word" => {
                for a in &args {
                    emit_word(&mut bytes, resolve(a)? as u32);
                }
            }
            ".half" => {
                for a in &args {
                    bytes.extend_from_slice(&(resolve(a)? as u16).to_le_bytes());
                }
            }
            ".byte" => {
                for a in &args {
                    bytes.push(resolve(a)? as u8);
                }
            }
            ".asciz" | ".string" => {
                let s = unquote_str(args.first().map(String::as_str).unwrap_or(""));
                bytes.extend_from_slice(s.as_bytes());
                bytes.push(0);
            }
            ".space" | ".zero" => {
                let n = resolve(&args[0])? as usize;
                bytes.resize(bytes.len() + n, 0);
            }
            "nop" => emit_word(&mut bytes, 0x0000_0013),
            "ret" => emit_word(&mut bytes, enc_i(0x67, 0, 0, 1, 0)),
            "ecall" => emit_word(&mut bytes, 0x0000_0073),
            "ebreak" => emit_word(&mut bytes, 0x0010_0073),
            "mret" => emit_word(&mut bytes, 0x3020_0073),
            "wfi" => emit_word(&mut bytes, 0x1050_0073),
            "mv" => {
                let rd = parse_rv32_reg(&args[0])?;
                let rs = parse_rv32_reg(&args[1])?;
                emit_word(&mut bytes, enc_i(0x13, rd, 0, rs, 0));
            }
            "not" => {
                let rd = parse_rv32_reg(&args[0])?;
                let rs = parse_rv32_reg(&args[1])?;
                emit_word(&mut bytes, enc_i(0x13, rd, 4, rs, -1));
            }
            "neg" => {
                let rd = parse_rv32_reg(&args[0])?;
                let rs = parse_rv32_reg(&args[1])?;
                emit_word(&mut bytes, enc_r(0x33, rd, 0, 0, rs, 0x20));
            }
            "seqz" => {
                let rd = parse_rv32_reg(&args[0])?;
                let rs = parse_rv32_reg(&args[1])?;
                emit_word(&mut bytes, enc_i(0x13, rd, 3, rs, 1));
            }
            "snez" => {
                let rd = parse_rv32_reg(&args[0])?;
                let rs = parse_rv32_reg(&args[1])?;
                emit_word(&mut bytes, enc_r(0x33, rd, 3, 0, rs, 0));
            }
            "j" => {
                let target = resolve(&args[0])?;
                let off = (target - cur_pc as i64) as i32;
                emit_word(&mut bytes, enc_j(0x6F, 0, off));
            }
            "jr" => {
                let rs = parse_rv32_reg(&args[0])?;
                emit_word(&mut bytes, enc_i(0x67, 0, 0, rs, 0));
            }
            "li" => {
                let rd = parse_rv32_reg(&args[0])?;
                let v = resolve(&args[1])? as i32;
                if (-2048..=2047).contains(&v) {
                    emit_word(&mut bytes, enc_i(0x13, rd, 0, 0, v));
                } else {
                    let hi = ((v.wrapping_add(0x800)) >> 12) & 0xF_FFFF;
                    let lo = (v << 20) >> 20;
                    emit_word(&mut bytes, enc_u(0x37, rd, hi as u32));
                    emit_word(&mut bytes, enc_i(0x13, rd, 0, rd, lo));
                }
            }
            "la" => {
                let rd = parse_rv32_reg(&args[0])?;
                let target = resolve(&args[1])?;
                let delta = (target - cur_pc as i64) as i32;
                let hi = ((delta.wrapping_add(0x800)) >> 12) & 0xF_FFFF;
                let lo = (delta << 20) >> 20;
                emit_word(&mut bytes, enc_u(0x17, rd, hi as u32));
                emit_word(&mut bytes, enc_i(0x13, rd, 0, rd, lo));
            }
            "call" => {
                let target = resolve(&args[0])?;
                let delta = (target - cur_pc as i64) as i32;
                let hi = ((delta.wrapping_add(0x800)) >> 12) & 0xF_FFFF;
                let lo = (delta << 20) >> 20;
                emit_word(&mut bytes, enc_u(0x17, 1, hi as u32));
                emit_word(&mut bytes, enc_i(0x67, 1, 0, 1, lo));
            }
            "lui" => {
                let rd = parse_rv32_reg(&args[0])?;
                let imm = resolve(&args[1])? as u32;
                emit_word(&mut bytes, enc_u(0x37, rd, imm));
            }
            "auipc" => {
                let rd = parse_rv32_reg(&args[0])?;
                let imm = resolve(&args[1])? as u32;
                emit_word(&mut bytes, enc_u(0x17, rd, imm));
            }
            "jal" => {
                if args.len() == 1 {
                    let off = (resolve(&args[0])? - cur_pc as i64) as i32;
                    emit_word(&mut bytes, enc_j(0x6F, 1, off));
                } else {
                    let rd = parse_rv32_reg(&args[0])?;
                    let off = (resolve(&args[1])? - cur_pc as i64) as i32;
                    emit_word(&mut bytes, enc_j(0x6F, rd, off));
                }
            }
            "jalr" => {
                if args.len() == 1 {
                    let rs1 = parse_rv32_reg(&args[0])?;
                    emit_word(&mut bytes, enc_i(0x67, 1, 0, rs1, 0));
                } else if args.len() == 4 && args[2] == "(" {
                    // jalr rd, imm(rs1) -> args: [rd, imm, "(", rs1, ")"]
                    let rd = parse_rv32_reg(&args[0])?;
                    let imm = resolve(&args[1])? as i32;
                    let rs1 = parse_rv32_reg(&args[3])?;
                    emit_word(&mut bytes, enc_i(0x67, rd, 0, rs1, imm));
                } else {
                    let rd = parse_rv32_reg(&args[0])?;
                    let rs1 = parse_rv32_reg(&args[1])?;
                    let imm = args.get(2).map(|s| resolve(s)).transpose()?.unwrap_or(0) as i32;
                    emit_word(&mut bytes, enc_i(0x67, rd, 0, rs1, imm));
                }
            }
            "beq" | "bne" | "blt" | "bge" | "bltu" | "bgeu" => {
                let f3 = match op.as_str() {
                    "beq" => 0,
                    "bne" => 1,
                    "blt" => 4,
                    "bge" => 5,
                    "bltu" => 6,
                    _ => 7,
                };
                let rs1 = parse_rv32_reg(&args[0])?;
                let rs2 = parse_rv32_reg(&args[1])?;
                let off = (resolve(&args[2])? - cur_pc as i64) as i32;
                emit_word(&mut bytes, enc_b(0x63, f3, rs1, rs2, off));
            }
            "beqz" | "bnez" | "blez" | "bgez" | "bltz" | "bgtz" => {
                let rs = parse_rv32_reg(&args[0])?;
                let off = (resolve(&args[1])? - cur_pc as i64) as i32;
                let w = match op.as_str() {
                    "beqz" => enc_b(0x63, 0, rs, 0, off),
                    "bnez" => enc_b(0x63, 1, rs, 0, off),
                    "blez" => enc_b(0x63, 5, 0, rs, off),
                    "bgez" => enc_b(0x63, 5, rs, 0, off),
                    "bltz" => enc_b(0x63, 4, rs, 0, off),
                    _ => enc_b(0x63, 4, 0, rs, off),
                };
                emit_word(&mut bytes, w);
            }
            "bgt" | "ble" | "bgtu" | "bleu" => {
                let f3 = match op.as_str() {
                    "bgt" => 4,
                    "ble" => 5,
                    "bgtu" => 6,
                    _ => 7,
                };
                let rs1 = parse_rv32_reg(&args[0])?;
                let rs2 = parse_rv32_reg(&args[1])?;
                let off = (resolve(&args[2])? - cur_pc as i64) as i32;
                emit_word(&mut bytes, enc_b(0x63, f3, rs2, rs1, off));
            }
            "lb" | "lh" | "lw" | "lbu" | "lhu" => {
                let f3 = match op.as_str() {
                    "lb" => 0,
                    "lh" => 1,
                    "lw" => 2,
                    "lbu" => 4,
                    _ => 5,
                };
                let rd = parse_rv32_reg(&args[0])?;
                let (imm, rs1) = parse_mem_operand(&args[1..], &resolve)?;
                emit_word(&mut bytes, enc_i(0x03, rd, f3, rs1, imm));
            }
            "sb" | "sh" | "sw" => {
                let f3 = match op.as_str() {
                    "sb" => 0,
                    "sh" => 1,
                    _ => 2,
                };
                let rs2 = parse_rv32_reg(&args[0])?;
                let (imm, rs1) = parse_mem_operand(&args[1..], &resolve)?;
                emit_word(&mut bytes, enc_s(0x23, f3, rs1, rs2, imm));
            }
            "addi" | "slti" | "sltiu" | "xori" | "ori" | "andi" | "slli" | "srli" | "srai" => {
                let rd = parse_rv32_reg(&args[0])?;
                let rs1 = parse_rv32_reg(&args[1])?;
                let imm = resolve(&args[2])? as i32;
                let w = match op.as_str() {
                    "addi" => enc_i(0x13, rd, 0, rs1, imm),
                    "slti" => enc_i(0x13, rd, 2, rs1, imm),
                    "sltiu" => enc_i(0x13, rd, 3, rs1, imm),
                    "xori" => enc_i(0x13, rd, 4, rs1, imm),
                    "ori" => enc_i(0x13, rd, 6, rs1, imm),
                    "andi" => enc_i(0x13, rd, 7, rs1, imm),
                    "slli" => enc_i(0x13, rd, 1, rs1, imm & 0x1F),
                    "srli" => enc_i(0x13, rd, 5, rs1, imm & 0x1F),
                    _ => enc_i(0x13, rd, 5, rs1, (imm & 0x1F) | 0x400),
                };
                emit_word(&mut bytes, w);
            }
            "add" | "sub" | "sll" | "slt" | "sltu" | "xor" | "srl" | "sra" | "or" | "and"
            | "mul" | "mulh" | "mulhsu" | "mulhu" | "div" | "divu" | "rem" | "remu" => {
                let rd = parse_rv32_reg(&args[0])?;
                let rs1 = parse_rv32_reg(&args[1])?;
                let rs2 = parse_rv32_reg(&args[2])?;
                let (f3, f7) = match op.as_str() {
                    "add" => (0, 0x00),
                    "sub" => (0, 0x20),
                    "sll" => (1, 0x00),
                    "slt" => (2, 0x00),
                    "sltu" => (3, 0x00),
                    "xor" => (4, 0x00),
                    "srl" => (5, 0x00),
                    "sra" => (5, 0x20),
                    "or" => (6, 0x00),
                    "and" => (7, 0x00),
                    "mul" => (0, 0x01),
                    "mulh" => (1, 0x01),
                    "mulhsu" => (2, 0x01),
                    "mulhu" => (3, 0x01),
                    "div" => (4, 0x01),
                    "divu" => (5, 0x01),
                    "rem" => (6, 0x01),
                    _ => (7, 0x01),
                };
                emit_word(&mut bytes, enc_r(0x33, rd, f3, rs1, rs2, f7));
            }
            _ => return Err(format!("unsupported RV32IM instruction '{op}'")),
        }
    }

    Ok(AssembledProgram {
        base_addr,
        bytes,
        labels,
    })
}

fn resolve_imm_or_equ(tok: &str, equs: &HashMap<String, i64>) -> Result<i64, String> {
    if let Some(&v) = equs.get(tok) {
        Ok(v)
    } else {
        parse_asm_number(tok)
    }
}

fn parse_mem_operand(
    args: &[String],
    resolve: &impl Fn(&str) -> Result<i64, String>,
) -> Result<(i32, u32), String> {
    if args.len() >= 4 && args[1] == "(" && args[3] == ")" {
        let imm = resolve(&args[0])? as i32;
        let reg = parse_rv32_reg(&args[2])?;
        Ok((imm, reg))
    } else if args.len() >= 3 && args[0] == "(" && args[2] == ")" {
        let reg = parse_rv32_reg(&args[1])?;
        Ok((0, reg))
    } else if args.len() == 1 {
        let reg = parse_rv32_reg(&args[0])?;
        Ok((0, reg))
    } else {
        Err(format!("invalid memory operand {args:?}"))
    }
}

fn unquote_str(s: &str) -> String {
    s.trim().trim_matches('"').to_string()
}

fn enc_r(opcode: u32, rd: u32, f3: u32, rs1: u32, rs2: u32, f7: u32) -> u32 {
    (f7 << 25) | (rs2 << 20) | (rs1 << 15) | (f3 << 12) | (rd << 7) | opcode
}

fn enc_i(opcode: u32, rd: u32, f3: u32, rs1: u32, imm: i32) -> u32 {
    (((imm as u32) & 0xFFF) << 20) | (rs1 << 15) | (f3 << 12) | (rd << 7) | opcode
}

fn enc_s(opcode: u32, f3: u32, rs1: u32, rs2: u32, imm: i32) -> u32 {
    let u = imm as u32;
    (((u >> 5) & 0x7F) << 25) | (rs2 << 20) | (rs1 << 15) | (f3 << 12) | ((u & 0x1F) << 7) | opcode
}

fn enc_b(opcode: u32, f3: u32, rs1: u32, rs2: u32, imm: i32) -> u32 {
    let u = imm as u32;
    (((u >> 12) & 1) << 31)
        | (((u >> 5) & 0x3F) << 25)
        | (rs2 << 20)
        | (rs1 << 15)
        | (f3 << 12)
        | (((u >> 1) & 0xF) << 8)
        | (((u >> 11) & 1) << 7)
        | opcode
}

fn enc_u(opcode: u32, rd: u32, imm20: u32) -> u32 {
    ((imm20 & 0xF_FFFF) << 12) | (rd << 7) | opcode
}

fn enc_j(opcode: u32, rd: u32, imm: i32) -> u32 {
    let u = imm as u32;
    (((u >> 20) & 1) << 31)
        | (((u >> 1) & 0x3FF) << 21)
        | (((u >> 11) & 1) << 20)
        | (((u >> 12) & 0xFF) << 12)
        | (rd << 7)
        | opcode
}

// ---------------------------------------------------------------------------
// Rv32imFactory
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct Rv32imFactory;

impl ComponentFactory for Rv32imFactory {
    fn library_id(&self) -> &'static str {
        "Soc"
    }
    fn name(&self) -> &'static str {
        "Rv32im"
    }
    fn display_name(&self) -> String {
        "RISC-V (RV32IM)".to_string()
    }
    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::SocMaster
    }
    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "ResetVector",
                "Reset Vector",
                AttributeKind::HexU32,
                AttributeValue::HexU32(0),
            ),
            AttributeDef::new(
                "NrOfIrqs",
                "Number of IRQs",
                AttributeKind::IntRange { min: 0, max: 32 },
                AttributeValue::Int(0),
            ),
            AttributeDef::new(
                "SocBusSelection",
                "SoC Bus",
                AttributeKind::String,
                AttributeValue::String("SocBus".to_string()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL,
                "Label",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL_VISIBILITY,
                "Label Visible",
                AttributeKind::Bool,
                AttributeValue::Bool(true),
            ),
        ])
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let irqs = attrs.get_int("NrOfIrqs", 0).max(0);
        Bounds::new(0, 0, 180, (120 + irqs * 10).max(120))
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let irqs = attrs.get_int("NrOfIrqs", 0).clamp(0, 32);
        let mut ports = vec![
            Port::input(0, 20, 1).with_tooltip("Reset"),
            Port::input(0, 40, 1).with_tooltip("Clock"),
        ];
        for i in 0..irqs {
            ports.push(Port::input(0, 60 + i * 10, 1).with_tooltip(format!("IRQ{i}")));
        }
        ports
    }
    fn propagate(&self, state: &mut InstanceState<'_>) {
        let rst_vec = state.attrs.get_u64("ResetVector", 0) as u32;
        let rst = state.get_port_value(0);
        let clk = state.get_port_value(1);
        let mut irq_bits = 0u32;
        let irqs = state.attrs.get_int("NrOfIrqs", 0).clamp(0, 32) as usize;
        for i in 0..irqs {
            if state.get_port_value(2 + i) == Value::TRUE {
                irq_bits |= 1u32 << i;
            }
        }
        let cpu = state.get_or_init_data(|| Rv32imProcessorState::new(rst_vec));
        cpu.reset_vector = rst_vec;
        cpu.irq_lines = irq_bits;
        cpu.plic_pending[0] = irq_bits;
        if rst == Value::TRUE {
            cpu.reset();
        } else if cpu.last_clk == Value::FALSE && clk == Value::TRUE {
            cpu.pending_step = true;
        }
        cpu.last_clk = clk;
    }

    fn soc_bus_dispatch_hook(
        &self,
        state: &mut InstanceState<'_>,
        bus: &mut dyn SocBusDispatcher,
    ) {
        let bus_id = state.attrs.get_str("SocBusSelection", "SocBus").to_string();
        if let Some(cpu) = state.data_mut::<Rv32imProcessorState>() {
            if cpu.pending_step {
                cpu.pending_step = false;
                cpu.step(&bus_id, bus);
            }
        }
    }

    fn can_handle_soc_bus_transaction(
        &self,
        _state: Option<&dyn logisim_core::ComponentState>,
        _attrs: &AttributeSet,
        trans: &SocBusTransaction,
    ) -> bool {
        trans.address >= PLIC_DEFAULT_BASE && trans.address < PLIC_DEFAULT_BASE + PLIC_MMIO_SIZE
    }

    fn handle_soc_bus_transaction(
        &self,
        state: &mut dyn logisim_core::ComponentState,
        _attrs: &AttributeSet,
        trans: &mut SocBusTransaction,
    ) -> bool {
        let Some(cpu) = state.as_any_mut().downcast_mut::<Rv32imProcessorState>() else {
            return false;
        };
        if trans.access != SocBusAccessWidth::Word || (trans.address & 3) != 0 {
            trans.error = SocBusError::AccessTypeNotSupported;
            return true;
        }
        let off = trans.address - PLIC_DEFAULT_BASE;
        match off {
            0x1000 => {
                if trans.is_read {
                    trans.read_data = cpu.plic_pending[0];
                }
            }
            0x1004 => {
                if trans.is_read {
                    trans.read_data = cpu.plic_pending[1];
                }
            }
            0x2000 => {
                if trans.is_read {
                    trans.read_data = cpu.plic_enable[0];
                }
                if trans.is_write {
                    cpu.plic_enable[0] = trans.write_data;
                }
            }
            0x2004 => {
                if trans.is_read {
                    trans.read_data = cpu.plic_enable[1];
                }
                if trans.is_write {
                    cpu.plic_enable[1] = trans.write_data;
                }
            }
            0x20_0000 => {
                if trans.is_read {
                    trans.read_data = cpu.plic_threshold;
                }
                if trans.is_write {
                    cpu.plic_threshold = trans.write_data;
                }
            }
            0x20_0004 => {
                if trans.is_read {
                    let active = cpu.plic_pending[0] & cpu.plic_enable[0];
                    trans.read_data = if active != 0 {
                        active.trailing_zeros() + 1
                    } else {
                        0
                    };
                }
                if trans.is_write {
                    let id = trans.write_data;
                    if id > 0 && id <= 32 {
                        cpu.plic_pending[0] &= !(1u32 << (id - 1));
                    }
                }
            }
            _ => {}
        }
        true
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let b = self.offset_bounds(ctx.attrs);
        let x = ctx.location.x as f32 + b.x as f32;
        let y = ctx.location.y as f32 + b.y as f32;
        cmds.push(ShapeCmd::Rect {
            x,
            y,
            w: b.width as f32,
            h: b.height as f32,
            fill: Some(Color::rgb(230, 240, 252)),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 4.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + b.width as f32 / 2.0,
            y: y + 26.0,
            text: "RV32IM CPU".to_string(),
            font: FontSpec::new("SansSerif", FontStyle::Bold, 14),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
        if let Some(st) = ctx
            .state
            .and_then(|s| s.as_any().downcast_ref::<Rv32imProcessorState>())
        {
            cmds.push(ShapeCmd::Text {
                x: x + b.width as f32 / 2.0,
                y: y + 54.0,
                text: format!("PC: 0x{:08x}", st.pc),
                font: FontSpec::new("Monospaced", FontStyle::Plain, 12),
                color: ctx.stroke_color,
                h_align: 0,
                v_align: 0,
            });
        }
    }
}
