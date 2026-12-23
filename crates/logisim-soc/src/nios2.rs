use crate::peripherals::{parse_asm_number, split_asm_tokens};
use crate::rv32im::AssembledProgram;
use logisim_core::{
    impl_component_state, ComponentFactory, ComponentSpecialKind, InstanceState, PaintContext,
    Port, ShapeCmd, SocBusAccessWidth, SocBusDispatcher, SocBusTransaction,
};
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, Bounds, Color, FontSpec, FontStyle,
    StandardAttrs, Value,
};
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Debug)]
pub struct Nios2CustomRequest {
    pub n: u8,
    pub a: u8,
    pub b: u8,
    pub c: u8,
    pub readra: bool,
    pub readrb: bool,
    pub writerc: bool,
    pub dataa: u32,
    pub datab: u32,
}

/// Complete Nios II processor state (`Nios2`).
#[derive(Clone, Debug)]
pub struct Nios2ProcessorState {
    pub regs: [u32; 32],
    pub pc: u32,
    pub reset_vector: u32,
    pub exception_vector: u32,
    pub break_vector: u32,
    /// `ctl0=status, ctl1=estatus, ctl2=bstatus, ctl3=ienable, ctl4=ipending`
    pub ctl: [u32; 32],
    pub irq_lines: u32,
    pub halted: bool,
    pub last_error: Option<String>,
    pub breakpoints: HashSet<u32>,
    pub last_clk: Value,
    pub pending_step: bool,
    pub custom_stall: Option<Nios2CustomRequest>,
    pub custom_done: bool,
    pub custom_result: u32,
    pub instr_count: u64,
}

impl Default for Nios2ProcessorState {
    fn default() -> Self {
        Self::new(0, 0x14, 0x30)
    }
}

impl Nios2ProcessorState {
    pub fn new(reset_vector: u32, exception_vector: u32, break_vector: u32) -> Self {
        Self {
            regs: [0; 32],
            pc: reset_vector,
            reset_vector,
            exception_vector,
            break_vector,
            ctl: [0; 32],
            irq_lines: 0,
            halted: false,
            last_error: None,
            breakpoints: HashSet::new(),
            last_clk: Value::FALSE,
            pending_step: false,
            custom_stall: None,
            custom_done: false,
            custom_result: 0,
            instr_count: 0,
        }
    }

    pub fn reset(&mut self) {
        let bps = self.breakpoints.clone();
        *self = Self::new(self.reset_vector, self.exception_vector, self.break_vector);
        self.breakpoints = bps;
    }

    pub fn set_reg(&mut self, idx: usize, val: u32) {
        if idx != 0 && idx < 32 {
            self.regs[idx] = val;
        }
    }

    pub fn step(&mut self, bus_id: &str, bus: &mut dyn SocBusDispatcher) {
        if self.halted {
            return;
        }

        // Complete pending custom instruction if external DONE asserted
        if let Some(req) = self.custom_stall.clone() {
            if self.custom_done {
                if req.writerc {
                    self.set_reg(req.c as usize, self.custom_result);
                }
                self.custom_stall = None;
                self.pc = self.pc.wrapping_add(4);
            }
            return;
        }

        // Check IRQ (status.PIE bit 0 && ienable & ipending)
        self.ctl[4] = self.irq_lines;
        if (self.ctl[0] & 1) != 0 && (self.ctl[3] & self.ctl[4]) != 0 {
            self.ctl[1] = self.ctl[0];
            self.ctl[0] &= !1;
            self.set_reg(29, self.pc.wrapping_add(4)); // ea
            self.pc = self.exception_vector;
            return;
        }

        if self.breakpoints.contains(&self.pc) && self.instr_count > 0 {
            self.halted = true;
            return;
        }

        let mut ftr = SocBusTransaction::read(self.pc, SocBusAccessWidth::Word, "Nios2");
        bus.dispatch_transaction(bus_id, &mut ftr);
        if ftr.has_error() {
            self.halted = true;
            self.last_error = Some(format!("Nios2 fetch error at 0x{:08x}", self.pc));
            return;
        }
        self.execute_word(ftr.read_data, bus_id, bus);
        self.regs[0] = 0;
        self.instr_count += 1;
    }

    fn execute_word(&mut self, instr: u32, bus_id: &str, bus: &mut dyn SocBusDispatcher) {
        let op = instr & 0x3F;
        let r_a = ((instr >> 27) & 0x1F) as usize;
        let r_b = ((instr >> 22) & 0x1F) as usize;
        let r_c = ((instr >> 17) & 0x1F) as usize;
        let imm16 = ((instr >> 6) & 0xFFFF) as u16;
        let simm16 = (imm16 as i16) as i32;
        let uimm16 = imm16 as u32;
        let mut next_pc = self.pc.wrapping_add(4);

        match op {
            0x00 => {
                // CALL (J-type)
                let imm26 = (instr >> 6) & 0x03FF_FFFF;
                self.set_reg(31, next_pc);
                next_pc = (next_pc & 0xF000_0000) | (imm26 << 2);
            }
            0x01 => {
                // JMPI
                let imm26 = (instr >> 6) & 0x03FF_FFFF;
                next_pc = (next_pc & 0xF000_0000) | (imm26 << 2);
            }
            0x04 => self.set_reg(r_b, self.regs[r_a].wrapping_add(simm16 as u32)), // addi
            0x08 => self.set_reg(r_b, u32::from((self.regs[r_a] as i32) >= simm16)), // cmpgei
            0x0C => self.set_reg(r_b, self.regs[r_a] & uimm16),                    // andi
            0x10 => self.set_reg(r_b, ((self.regs[r_a] as i32) < simm16) as u32), // cmplti
            0x14 => self.set_reg(r_b, self.regs[r_a] | uimm16),                    // ori
            0x18 => self.set_reg(r_b, u32::from(self.regs[r_a] != simm16 as u32)), // cmpnei
            0x1C => self.set_reg(r_b, self.regs[r_a] ^ uimm16),                    // xori
            0x20 => self.set_reg(r_b, u32::from(self.regs[r_a] == simm16 as u32)), // cmpeqi
            0x24 => self.set_reg(r_b, self.regs[r_a].wrapping_mul(simm16 as u32)), // muli
            0x28 => self.set_reg(r_b, u32::from(self.regs[r_a] >= uimm16)),        // cmpgeui
            0x2C => self.set_reg(r_b, self.regs[r_a] & (uimm16 << 16)),            // andhi
            0x30 => self.set_reg(r_b, u32::from(self.regs[r_a] < uimm16)),         // cmpltui
            0x34 => self.set_reg(r_b, self.regs[r_a] | (uimm16 << 16)),            // orhi
            0x3C => self.set_reg(r_b, self.regs[r_a] ^ (uimm16 << 16)),            // xorhi
            // Branches
            0x06 => next_pc = next_pc.wrapping_add(simm16 as u32), // br
            0x0E => {
                if (self.regs[r_a] as i32) >= (self.regs[r_b] as i32) {
                    next_pc = next_pc.wrapping_add(simm16 as u32);
                }
            }
            0x16 => {
                if (self.regs[r_a] as i32) < (self.regs[r_b] as i32) {
                    next_pc = next_pc.wrapping_add(simm16 as u32);
                }
            }
            0x1E => {
                if self.regs[r_a] != self.regs[r_b] {
                    next_pc = next_pc.wrapping_add(simm16 as u32);
                }
            }
            0x26 => {
                if self.regs[r_a] == self.regs[r_b] {
                    next_pc = next_pc.wrapping_add(simm16 as u32);
                }
            }
            0x2E => {
                if self.regs[r_a] >= self.regs[r_b] {
                    next_pc = next_pc.wrapping_add(simm16 as u32);
                }
            }
            0x36 => {
                if self.regs[r_a] < self.regs[r_b] {
                    next_pc = next_pc.wrapping_add(simm16 as u32);
                }
            }
            // Loads (ldbu=0x03, ldb=0x07, ldhu=0x0B, ldh=0x0F, ldw=0x17, ldbuio=0x23, ldbio=0x27, ldhuio=0x2B, ldhio=0x2F, ldwio=0x37)
            0x03 | 0x07 | 0x0B | 0x0F | 0x17 | 0x23 | 0x27 | 0x2B | 0x2F | 0x37 => {
                let addr = self.regs[r_a].wrapping_add(simm16 as u32);
                let width = match op & 0x1F {
                    0x03 | 0x07 => SocBusAccessWidth::Byte,
                    0x0B | 0x0F => SocBusAccessWidth::HalfWord,
                    _ => SocBusAccessWidth::Word,
                };
                let mut tr = SocBusTransaction::read(addr, width, "Nios2");
                bus.dispatch_transaction(bus_id, &mut tr);
                if tr.has_error() {
                    self.halted = true;
                    self.last_error = Some(format!("Nios2 load error at 0x{addr:08x}"));
                    return;
                }
                let val = match op & 0x1F {
                    0x03 => tr.read_data & 0xFF,
                    0x07 => ((tr.read_data as i8) as i32) as u32,
                    0x0B => tr.read_data & 0xFFFF,
                    0x0F => ((tr.read_data as i16) as i32) as u32,
                    _ => tr.read_data,
                };
                self.set_reg(r_b, val);
            }
            // Stores (stb=0x05, sth=0x0D, stw=0x15, stbio=0x25, sthio=0x2D, stwio=0x35)
            0x05 | 0x0D | 0x15 | 0x25 | 0x2D | 0x35 => {
                let addr = self.regs[r_a].wrapping_add(simm16 as u32);
                let width = match op & 0x1F {
                    0x05 => SocBusAccessWidth::Byte,
                    0x0D => SocBusAccessWidth::HalfWord,
                    _ => SocBusAccessWidth::Word,
                };
                let mut tr = SocBusTransaction::write(addr, self.regs[r_b], width, "Nios2");
                bus.dispatch_transaction(bus_id, &mut tr);
                if tr.has_error() {
                    self.halted = true;
                    self.last_error = Some(format!("Nios2 store error at 0x{addr:08x}"));
                    return;
                }
            }
            // Custom instruction (0x32)
            0x32 => {
                let n = ((instr >> 6) & 0xFF) as u8;
                let writerc = ((instr >> 14) & 1) != 0;
                let readrb = ((instr >> 15) & 1) != 0;
                let readra = ((instr >> 16) & 1) != 0;
                self.custom_stall = Some(Nios2CustomRequest {
                    n,
                    a: r_a as u8,
                    b: r_b as u8,
                    c: r_c as u8,
                    readra,
                    readrb,
                    writerc,
                    dataa: self.regs[r_a],
                    datab: self.regs[r_b],
                });
                return; // Keep pc until custom_done
            }
            // R-type (0x3A)
            0x3A => {
                let opx = (instr >> 11) & 0x3F;
                let imm5 = (instr >> 6) & 0x1F;
                let a = self.regs[r_a];
                let b = self.regs[r_b];
                match opx {
                    0x01 => {
                        self.ctl[0] = self.ctl[1];
                        next_pc = self.regs[29];
                    }
                    0x02 => self.set_reg(r_c, a.rotate_left(imm5)), // roli
                    0x03 => self.set_reg(r_c, a.rotate_left(b & 0x1F)), // rol
                    0x05 => next_pc = self.regs[31],                // ret
                    0x06 => self.set_reg(r_c, !(a | b)),            // nor
                    0x07 => self.set_reg(r_c, ((a as u64).wrapping_mul(b as u64) >> 32) as u32), // mulxuu
                    0x08 => self.set_reg(r_c, u32::from((a as i32) >= (b as i32))), // cmpge
                    0x09 => {
                        self.ctl[0] = self.ctl[2];
                        next_pc = self.regs[30]; // bret
                    }
                    0x0B => self.set_reg(r_c, a.rotate_right(b & 0x1F)), // ror
                    0x0D => next_pc = self.regs[r_a],                    // jmp
                    0x0E => self.set_reg(r_c, a & b),                    // and
                    0x10 => self.set_reg(r_c, u32::from((a as i32) < (b as i32))), // cmplt
                    0x12 => self.set_reg(r_c, a.wrapping_shl(imm5)),     // slli
                    0x13 => self.set_reg(r_c, a.wrapping_shl(b & 0x1F)), // sll
                    0x16 => self.set_reg(r_c, a | b),                    // or
                    0x17 => {
                        self.set_reg(r_c, ((((a as i32) as i64) * (b as i64)) >> 32) as u32);
                        // mulxsu
                    }
                    0x18 => self.set_reg(r_c, u32::from(a != b)),        // cmpne
                    0x1A => self.set_reg(r_c, a.wrapping_shr(imm5)),     // srli
                    0x1B => self.set_reg(r_c, a.wrapping_shr(b & 0x1F)), // srl
                    0x1D => {
                        self.set_reg(31, next_pc);
                        next_pc = self.regs[r_a]; // callr
                    }
                    0x1E => self.set_reg(r_c, a ^ b),                  // xor
                    0x1F => self.set_reg(r_c, ((((a as i32) as i64) * ((b as i32) as i64)) >> 32) as u32), // mulxss
                    0x20 => self.set_reg(r_c, u32::from(a == b)),      // cmpeq
                    0x24 => {
                        if b != 0 {
                            self.set_reg(r_c, a / b);
                        }
                    } // divu
                    0x25 => {
                        if b != 0 && !(a as i32 == i32::MIN && b as i32 == -1) {
                            self.set_reg(r_c, ((a as i32) / (b as i32)) as u32);
                        }
                    } // div
                    0x26 => self.set_reg(r_c, self.ctl[imm5 as usize]), // rdctl
                    0x27 => self.set_reg(r_c, a.wrapping_mul(b)),       // mul
                    0x28 => self.set_reg(r_c, u32::from(a >= b)),       // cmpgeu
                    0x2D => {
                        // trap
                        self.ctl[1] = self.ctl[0];
                        self.ctl[0] &= !1;
                        self.set_reg(29, next_pc);
                        next_pc = self.exception_vector;
                    }
                    0x2E => self.ctl[imm5 as usize] = self.regs[r_a],   // wrctl
                    0x30 => self.set_reg(r_c, u32::from(a < b)),        // cmpltu
                    0x31 => self.set_reg(r_c, a.wrapping_add(b)),       // add
                    0x34 => {
                        // break
                        self.halted = true;
                        return;
                    }
                    0x39 => self.set_reg(r_c, a.wrapping_sub(b)),             // sub
                    0x3A => self.set_reg(r_c, ((a as i32).wrapping_shr(imm5)) as u32), // srai
                    0x3B => self.set_reg(r_c, ((a as i32).wrapping_shr(b & 0x1F)) as u32), // sra
                    _ => {}
                }
            }
            _ => {
                self.halted = true;
                self.last_error = Some(format!("Unknown Nios2 opcode 0x{op:02x}"));
                return;
            }
        }
        self.pc = next_pc;
    }
}

impl_component_state!(Nios2ProcessorState);

pub fn disassemble_nios2(word: u32, pc: u32) -> String {
    let op = word & 0x3F;
    let a = (word >> 27) & 0x1F;
    let b = (word >> 22) & 0x1F;
    let c = (word >> 17) & 0x1F;
    let imm16 = ((word >> 6) & 0xFFFF) as u16;
    let simm16 = (imm16 as i16) as i32;
    let next_pc = pc.wrapping_add(4);
    match op {
        0x00 => format!("call 0x{:x}", (next_pc & 0xF000_0000) | (((word >> 6) & 0x03FF_FFFF) << 2)),
        0x01 => format!("jmpi 0x{:x}", (next_pc & 0xF000_0000) | (((word >> 6) & 0x03FF_FFFF) << 2)),
        0x04 => format!("addi r{b}, r{a}, {simm16}"),
        0x06 => format!("br 0x{:x}", next_pc.wrapping_add(simm16 as u32)),
        0x14 => format!("ori r{b}, r{a}, 0x{imm16:x}"),
        0x15 => format!("stw r{b}, {simm16}(r{a})"),
        0x17 => format!("ldw r{b}, {simm16}(r{a})"),
        0x34 => format!("orhi r{b}, r{a}, 0x{imm16:x}"),
        0x3A => {
            let opx = (word >> 11) & 0x3F;
            match opx {
                0x05 => "ret".to_string(),
                0x0D => format!("jmp r{a}"),
                0x31 => format!("add r{c}, r{a}, r{b}"),
                0x34 => "break".to_string(),
                0x39 => format!("sub r{c}, r{a}, r{b}"),
                _ => format!("r_op_{opx:02x} r{c}, r{a}, r{b}"),
            }
        }
        _ => format!(".word 0x{word:08x}"),
    }
}

fn parse_nios2_reg(tok: &str) -> Result<u32, String> {
    let low = tok.trim().to_ascii_lowercase();
    if let Some(rest) = low.strip_prefix('r') {
        if let Ok(n) = rest.parse::<u32>() {
            if n < 32 {
                return Ok(n);
            }
        }
    }
    match low.as_str() {
        "zero" => Ok(0),
        "at" => Ok(1),
        "et" => Ok(24),
        "bt" => Ok(25),
        "gp" => Ok(26),
        "sp" => Ok(27),
        "fp" => Ok(28),
        "ea" => Ok(29),
        "ba" | "sstatus" => Ok(30),
        "ra" => Ok(31),
        _ => Err(format!("unknown Nios2 register '{tok}'")),
    }
}

/// Two-pass Nios II assembler supporting common instructions and pseudo-ops (`mov`, `movi`, `movhi`, `movia`, `nop`, `subi`).
pub fn assemble_nios2(source: &str, base_addr: u32) -> Result<AssembledProgram, String> {
    let mut labels: BTreeMap<String, u32> = BTreeMap::new();
    let mut items: Vec<(u32, String, Vec<String>)> = Vec::new();
    let mut pc = base_addr;

    for raw_line in source.lines() {
        let mut tokens = split_asm_tokens(raw_line);
        while let Some(first) = tokens.first() {
            if let Some(lbl) = first.strip_suffix(':') {
                labels.insert(lbl.to_string(), pc);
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
            ".text" | ".data" | ".global" | ".globl" => {}
            ".word" => {
                let sz = (args.len() as u32) * 4;
                items.push((pc, op, args));
                pc += sz;
            }
            "movia" => {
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
    let enc_i = |op: u32, a: u32, b: u32, imm: i32| -> u32 {
        (a << 27) | (b << 22) | (((imm as u32) & 0xFFFF) << 6) | (op & 0x3F)
    };
    let enc_r = |opx: u32, a: u32, b: u32, c: u32, imm5: u32| -> u32 {
        (a << 27) | (b << 22) | (c << 17) | ((opx & 0x3F) << 11) | ((imm5 & 0x1F) << 6) | 0x3A
    };

    for (cur_pc, op, args) in items {
        let resolve = |tok: &str| -> Result<i64, String> {
            if let Some(&v) = labels.get(tok) {
                Ok(v as i64)
            } else {
                parse_asm_number(tok)
            }
        };
        let mut emit = |w: u32| bytes.extend_from_slice(&w.to_le_bytes());

        match op.as_str() {
            ".word" => {
                for a in &args {
                    emit(resolve(a)? as u32);
                }
            }
            "nop" => emit(enc_r(0x31, 0, 0, 0, 0)),
            "ret" => emit(enc_r(0x05, 31, 0, 0, 0)),
            "break" => emit(enc_r(0x34, 0, 0, 0, 0)),
            "trap" => emit(enc_r(0x2D, 0, 0, 29, 0)),
            "eret" => emit(enc_r(0x01, 29, 30, 0, 0)),
            "mov" => {
                let c = parse_nios2_reg(&args[0])?;
                let a = parse_nios2_reg(&args[1])?;
                emit(enc_r(0x31, a, 0, c, 0));
            }
            "movi" => {
                let b = parse_nios2_reg(&args[0])?;
                let imm = resolve(&args[1])? as i32;
                emit(enc_i(0x04, 0, b, imm));
            }
            "movhi" => {
                let b = parse_nios2_reg(&args[0])?;
                let imm = resolve(&args[1])? as i32;
                emit(enc_i(0x34, 0, b, imm));
            }
            "movia" => {
                let b = parse_nios2_reg(&args[0])?;
                let val = resolve(&args[1])? as u32;
                let hi = (val.wrapping_add(0x8000) >> 16) as i32;
                let lo = (val as i16) as i32;
                emit(enc_i(0x34, 0, b, hi));
                emit(enc_i(0x04, b, b, lo));
            }
            "addi" | "andi" | "ori" | "xori" | "andhi" | "orhi" | "xorhi" | "muli" => {
                let code = match op.as_str() {
                    "addi" => 0x04,
                    "andi" => 0x0C,
                    "ori" => 0x14,
                    "xori" => 0x1C,
                    "andhi" => 0x2C,
                    "orhi" => 0x34,
                    "xorhi" => 0x3C,
                    _ => 0x24,
                };
                let b = parse_nios2_reg(&args[0])?;
                let a = parse_nios2_reg(&args[1])?;
                let imm = resolve(&args[2])? as i32;
                emit(enc_i(code, a, b, imm));
            }
            "subi" => {
                let b = parse_nios2_reg(&args[0])?;
                let a = parse_nios2_reg(&args[1])?;
                let imm = -(resolve(&args[2])? as i32);
                emit(enc_i(0x04, a, b, imm));
            }
            "add" | "sub" | "mul" | "div" | "divu" | "and" | "or" | "xor" | "nor" | "sll"
            | "srl" | "sra" => {
                let opx = match op.as_str() {
                    "add" => 0x31,
                    "sub" => 0x39,
                    "mul" => 0x27,
                    "div" => 0x25,
                    "divu" => 0x24,
                    "and" => 0x0E,
                    "or" => 0x16,
                    "xor" => 0x1E,
                    "nor" => 0x06,
                    "sll" => 0x13,
                    "srl" => 0x1B,
                    _ => 0x3B,
                };
                let c = parse_nios2_reg(&args[0])?;
                let a = parse_nios2_reg(&args[1])?;
                let b = parse_nios2_reg(&args[2])?;
                emit(enc_r(opx, a, b, c, 0));
            }
            "br" => {
                let target = resolve(&args[0])?;
                let off = (target - (cur_pc + 4) as i64) as i32;
                emit(enc_i(0x06, 0, 0, off));
            }
            "beq" | "bne" | "bge" | "blt" | "bgeu" | "bltu" => {
                let code = match op.as_str() {
                    "beq" => 0x26,
                    "bne" => 0x1E,
                    "bge" => 0x0E,
                    "blt" => 0x16,
                    "bgeu" => 0x2E,
                    _ => 0x36,
                };
                let a = parse_nios2_reg(&args[0])?;
                let b = parse_nios2_reg(&args[1])?;
                let off = (resolve(&args[2])? - (cur_pc + 4) as i64) as i32;
                emit(enc_i(code, a, b, off));
            }
            "ldw" | "ldh" | "ldhu" | "ldb" | "ldbu" | "stw" | "sth" | "stb" => {
                let code = match op.as_str() {
                    "ldw" => 0x17,
                    "ldh" => 0x0F,
                    "ldhu" => 0x0B,
                    "ldb" => 0x07,
                    "ldbu" => 0x03,
                    "stw" => 0x15,
                    "sth" => 0x0D,
                    _ => 0x05,
                };
                let b = parse_nios2_reg(&args[0])?;
                let (imm, a) = if args.len() >= 4 && args[2] == "(" {
                    (resolve(&args[1])? as i32, parse_nios2_reg(&args[3])?)
                } else {
                    (0, parse_nios2_reg(&args[2])?)
                };
                emit(enc_i(code, a, b, imm));
            }
            "call" | "jmpi" => {
                let code = if op == "call" { 0x00 } else { 0x01 };
                let target = resolve(&args[0])? as u32;
                emit((((target >> 2) & 0x03FF_FFFF) << 6) | code);
            }
            "jmp" => {
                let a = parse_nios2_reg(&args[0])?;
                emit(enc_r(0x0D, a, 0, 0, 0));
            }
            _ => return Err(format!("unsupported Nios2 instruction '{op}'")),
        }
    }

    Ok(AssembledProgram {
        base_addr,
        bytes,
        labels,
    })
}

// ---------------------------------------------------------------------------
// Nios2Factory
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct Nios2Factory;

impl ComponentFactory for Nios2Factory {
    fn library_id(&self) -> &'static str {
        "Soc"
    }
    fn name(&self) -> &'static str {
        "Nios2"
    }
    fn display_name(&self) -> String {
        "Nios II CPU".to_string()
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
                "ExceptionVector",
                "Exception Vector",
                AttributeKind::HexU32,
                AttributeValue::HexU32(0x14),
            ),
            AttributeDef::new(
                "BreakVector",
                "Break Vector",
                AttributeKind::HexU32,
                AttributeValue::HexU32(0x30),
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
        ])
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let irqs = attrs.get_int("NrOfIrqs", 0).max(0);
        Bounds::new(0, 0, 200, (160 + irqs * 10).max(160))
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let irqs = attrs.get_int("NrOfIrqs", 0).clamp(0, 32);
        let mut ports = vec![
            Port::input(0, 20, 1).with_tooltip("Clock"),
            Port::input(0, 30, 1).with_tooltip("Reset"),
            Port::output(200, 20, 32).with_tooltip("DataA"),
            Port::output(200, 30, 32).with_tooltip("DataB"),
            Port::output(200, 40, 1).with_tooltip("Start"),
            Port::output(200, 50, 8).with_tooltip("N"),
            Port::output(200, 60, 5).with_tooltip("A"),
            Port::output(200, 70, 1).with_tooltip("ReadRA"),
            Port::output(200, 80, 5).with_tooltip("B"),
            Port::output(200, 90, 1).with_tooltip("ReadRB"),
            Port::output(200, 100, 5).with_tooltip("C"),
            Port::output(200, 110, 1).with_tooltip("WriteRC"),
            Port::input(200, 120, 32).with_tooltip("Result"),
            Port::input(200, 130, 1).with_tooltip("Done"),
        ];
        for i in 0..irqs {
            ports.push(Port::input(0, 50 + i * 10, 1).with_tooltip(format!("IRQ{i}")));
        }
        ports
    }
    fn propagate(&self, state: &mut InstanceState<'_>) {
        let rst_vec = state.attrs.get_u64("ResetVector", 0) as u32;
        let exc_vec = state.attrs.get_u64("ExceptionVector", 0x14) as u32;
        let brk_vec = state.attrs.get_u64("BreakVector", 0x30) as u32;
        let clk = state.get_port_value(0);
        let rst = state.get_port_value(1);
        let custom_res = state.get_port_value(12).to_u64().unwrap_or(0) as u32;
        let custom_done = state.get_port_value(13) == Value::TRUE;

        let irqs = state.attrs.get_int("NrOfIrqs", 0).clamp(0, 32) as usize;
        let mut irq_bits = 0u32;
        for i in 0..irqs {
            if state.get_port_value(14 + i) == Value::TRUE {
                irq_bits |= 1u32 << i;
            }
        }

        let cpu = state.get_or_init_data(|| Nios2ProcessorState::new(rst_vec, exc_vec, brk_vec));
        cpu.reset_vector = rst_vec;
        cpu.exception_vector = exc_vec;
        cpu.break_vector = brk_vec;
        cpu.irq_lines = irq_bits;
        cpu.custom_done = custom_done;
        cpu.custom_result = custom_res;

        if rst == Value::TRUE {
            cpu.reset();
        } else if cpu.last_clk == Value::FALSE && clk == Value::TRUE {
            cpu.pending_step = true;
        }
        cpu.last_clk = clk;

        let req = cpu.custom_stall.clone();
        if let Some(r) = req {
            state.set_port(2, Value::create_known_u8(32, r.dataa as u64), 1);
            state.set_port(3, Value::create_known_u8(32, r.datab as u64), 1);
            state.set_port(4, Value::TRUE, 1);
            state.set_port(5, Value::create_known_u8(8, r.n as u64), 1);
            state.set_port(6, Value::create_known_u8(5, r.a as u64), 1);
            state.set_port(7, if r.readra { Value::TRUE } else { Value::FALSE }, 1);
            state.set_port(8, Value::create_known_u8(5, r.b as u64), 1);
            state.set_port(9, if r.readrb { Value::TRUE } else { Value::FALSE }, 1);
            state.set_port(10, Value::create_known_u8(5, r.c as u64), 1);
            state.set_port(11, if r.writerc { Value::TRUE } else { Value::FALSE }, 1);
        } else {
            state.set_port(4, Value::FALSE, 1);
        }
    }

    fn soc_bus_dispatch_hook(
        &self,
        state: &mut InstanceState<'_>,
        bus: &mut dyn SocBusDispatcher,
    ) {
        let bus_id = state.attrs.get_str("SocBusSelection", "SocBus").to_string();
        if let Some(cpu) = state.data_mut::<Nios2ProcessorState>() {
            if cpu.pending_step {
                cpu.pending_step = false;
                cpu.step(&bus_id, bus);
            }
        }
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
            fill: Some(Color::rgb(235, 245, 250)),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 4.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + b.width as f32 / 2.0,
            y: y + 26.0,
            text: "Nios II CPU".to_string(),
            font: FontSpec::new("SansSerif", FontStyle::Bold, 14),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
        if let Some(st) = ctx
            .state
            .and_then(|s| s.as_any().downcast_ref::<Nios2ProcessorState>())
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
