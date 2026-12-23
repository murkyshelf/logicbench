use logisim_core::{SocBusAccessWidth, SocBusDispatcher, SocBusTransaction};
use std::collections::BTreeMap;
use thiserror::Error;

pub const EM_OPENRISC: u16 = 92;
pub const EM_INTEL_NIOS2: u16 = 113;
pub const EM_RISCV: u16 = 243;
pub const ET_EXEC: u16 = 2;
pub const PT_LOAD: u32 = 1;

#[derive(Debug, Error)]
#[error("ELF error: {0}")]
pub struct ElfError(pub String);

#[derive(Clone, Debug)]
pub struct ElfProgramSegment {
    pub paddr: u32,
    pub vaddr: u32,
    pub data: Vec<u8>,
    pub memsz: u32,
}

#[derive(Clone, Debug)]
pub struct ElfSectionInfo {
    pub name: String,
    pub addr: u32,
    pub size: u32,
    pub flags: u32,
}

#[derive(Clone, Debug)]
pub struct Elf32Image {
    pub machine: u16,
    pub little_endian: bool,
    pub entry_point: u32,
    pub segments: Vec<ElfProgramSegment>,
    pub sections: Vec<ElfSectionInfo>,
    pub symbols: BTreeMap<u32, String>,
}

impl Elf32Image {
    pub fn parse(bytes: &[u8], expected_machine: Option<u16>) -> Result<Self, ElfError> {
        if bytes.len() < 52 {
            return Err(ElfError("ELF file too short".to_string()));
        }
        if &bytes[0..4] != b"\x7fELF" {
            return Err(ElfError("Invalid ELF magic".to_string()));
        }
        if bytes[4] != 1 {
            return Err(ElfError("Only 32-bit ELF (EI_CLASS=1) is supported".to_string()));
        }
        let little_endian = match bytes[5] {
            1 => true,
            2 => false,
            other => return Err(ElfError(format!("Unsupported EI_DATA={other}"))),
        };
        let e_type = read_u16(bytes, 16, little_endian);
        if e_type != ET_EXEC {
            return Err(ElfError(format!(
                "ELF e_type must be ET_EXEC (2), found {e_type}"
            )));
        }
        let machine = read_u16(bytes, 18, little_endian);
        if let Some(exp) = expected_machine {
            if machine != exp {
                return Err(ElfError(format!(
                    "ELF machine mismatch: expected {exp}, found {machine}"
                )));
            }
        }
        let entry_point = read_u32(bytes, 24, little_endian);
        let e_phoff = read_u32(bytes, 28, little_endian) as usize;
        let e_shoff = read_u32(bytes, 32, little_endian) as usize;
        let e_phentsize = read_u16(bytes, 42, little_endian) as usize;
        let e_phnum = read_u16(bytes, 44, little_endian) as usize;
        let e_shentsize = read_u16(bytes, 46, little_endian) as usize;
        let e_shnum = read_u16(bytes, 48, little_endian) as usize;
        let e_shstrndx = read_u16(bytes, 50, little_endian) as usize;

        let mut segments = Vec::new();
        for i in 0..e_phnum {
            let off = e_phoff + i * e_phentsize;
            if off + 32 > bytes.len() {
                break;
            }
            let p_type = read_u32(bytes, off, little_endian);
            if p_type != PT_LOAD {
                continue;
            }
            let p_offset = read_u32(bytes, off + 4, little_endian) as usize;
            let p_vaddr = read_u32(bytes, off + 8, little_endian);
            let p_paddr = read_u32(bytes, off + 12, little_endian);
            let p_filesz = read_u32(bytes, off + 16, little_endian) as usize;
            let p_memsz = read_u32(bytes, off + 20, little_endian);
            let end = (p_offset + p_filesz).min(bytes.len());
            let data = if p_offset < end {
                bytes[p_offset..end].to_vec()
            } else {
                Vec::new()
            };
            segments.push(ElfProgramSegment {
                paddr: p_paddr,
                vaddr: p_vaddr,
                data,
                memsz: p_memsz,
            });
        }

        // Section headers & symbol table
        let mut raw_sections = Vec::new();
        for i in 0..e_shnum {
            let off = e_shoff + i * e_shentsize;
            if off + 40 > bytes.len() {
                break;
            }
            raw_sections.push((
                read_u32(bytes, off, little_endian) as usize,
                read_u32(bytes, off + 4, little_endian),
                read_u32(bytes, off + 8, little_endian),
                read_u32(bytes, off + 12, little_endian),
                read_u32(bytes, off + 16, little_endian) as usize,
                read_u32(bytes, off + 20, little_endian),
                read_u32(bytes, off + 24, little_endian) as usize,
                read_u32(bytes, off + 36, little_endian) as usize,
            ));
        }

        let shstr = raw_sections.get(e_shstrndx).and_then(|s| {
            let start = s.4;
            let end = (start + s.5 as usize).min(bytes.len());
            bytes.get(start..end)
        });

        let mut sections = Vec::new();
        let mut symbols = BTreeMap::new();
        for &(sh_name, sh_type, sh_flags, sh_addr, sh_off, sh_size, sh_link, sh_entsize) in
            &raw_sections
        {
            let name = shstr
                .map(|tbl| read_cstr(tbl, sh_name))
                .unwrap_or_default();
            sections.push(ElfSectionInfo {
                name,
                addr: sh_addr,
                size: sh_size,
                flags: sh_flags,
            });
            // SHT_SYMTAB = 2
            if sh_type == 2 && sh_entsize >= 16 {
                let str_slice = raw_sections.get(sh_link).and_then(|s| {
                    let st = s.4;
                    let en = (st + s.5 as usize).min(bytes.len());
                    bytes.get(st..en)
                });
                let count = (sh_size as usize) / sh_entsize;
                for idx in 0..count {
                    let eoff = sh_off + idx * sh_entsize;
                    if eoff + 16 > bytes.len() {
                        break;
                    }
                    let st_name = read_u32(bytes, eoff, little_endian) as usize;
                    let st_value = read_u32(bytes, eoff + 4, little_endian);
                    if let Some(tbl) = str_slice {
                        let sname = read_cstr(tbl, st_name);
                        if !sname.is_empty() {
                            symbols.insert(st_value, sname);
                        }
                    }
                }
            }
        }

        Ok(Self {
            machine,
            little_endian,
            entry_point,
            segments,
            sections,
            symbols,
        })
    }
}

pub fn load_elf32_into_bus(
    img: &Elf32Image,
    bus_id: &str,
    dispatcher: &mut dyn SocBusDispatcher,
) -> Result<(), ElfError> {
    for seg in &img.segments {
        for (i, &byte) in seg.data.iter().enumerate() {
            let mut tr = SocBusTransaction::write(
                seg.paddr.wrapping_add(i as u32),
                byte as u32,
                SocBusAccessWidth::Byte,
                "elf",
            )
            .hidden();
            dispatcher.dispatch_transaction(bus_id, &mut tr);
            if tr.has_error() {
                return Err(ElfError(format!(
                    "ELF load failed at 0x{:08x}: {}",
                    tr.address,
                    tr.error.as_str()
                )));
            }
        }
        for i in seg.data.len()..(seg.memsz as usize) {
            let mut tr = SocBusTransaction::write(
                seg.paddr.wrapping_add(i as u32),
                0,
                SocBusAccessWidth::Byte,
                "elf",
            )
            .hidden();
            dispatcher.dispatch_transaction(bus_id, &mut tr);
            if tr.has_error() {
                return Err(ElfError(format!(
                    "ELF BSS zero failed at 0x{:08x}: {}",
                    tr.address,
                    tr.error.as_str()
                )));
            }
        }
    }
    Ok(())
}

fn read_u16(b: &[u8], off: usize, le: bool) -> u16 {
    if le {
        u16::from_le_bytes([b[off], b[off + 1]])
    } else {
        u16::from_be_bytes([b[off], b[off + 1]])
    }
}

fn read_u32(b: &[u8], off: usize, le: bool) -> u32 {
    if le {
        u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
    } else {
        u32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
    }
}

fn read_cstr(tbl: &[u8], off: usize) -> String {
    if off >= tbl.len() {
        return String::new();
    }
    let end = tbl[off..]
        .iter()
        .position(|&c| c == 0)
        .map(|p| off + p)
        .unwrap_or(tbl.len());
    String::from_utf8_lossy(&tbl[off..end]).into_owned()
}
