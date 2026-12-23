use crate::Value;
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::fmt;

pub const PAGE_SIZE_BITS: u8 = 12;
pub const PAGE_SIZE: usize = 1 << PAGE_SIZE_BITS;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum MemPage {
    U8(Vec<u8>),
    U16(Vec<u16>),
    U32(Vec<u32>),
    U64(Vec<u64>),
}

impl MemPage {
    fn new_filled(data_bits: u8, len: usize, fill: u64) -> Self {
        match data_bits {
            1..=8 => Self::U8(vec![fill as u8; len]),
            9..=16 => Self::U16(vec![fill as u16; len]),
            17..=32 => Self::U32(vec![fill as u32; len]),
            _ => Self::U64(vec![fill; len]),
        }
    }

    fn new_random(data_bits: u8, len: usize) -> Self {
        let mut rng = rand::rng();
        let mask = Value::mask_for(data_bits);
        match data_bits {
            1..=8 => Self::U8((0..len).map(|_| (rng.random::<u8>()) & (mask as u8)).collect()),
            9..=16 => Self::U16((0..len).map(|_| (rng.random::<u16>()) & (mask as u16)).collect()),
            17..=32 => Self::U32((0..len).map(|_| (rng.random::<u32>()) & (mask as u32)).collect()),
            _ => Self::U64((0..len).map(|_| rng.random::<u64>() & mask).collect()),
        }
    }

    #[inline]
    fn get(&self, offset: usize) -> u64 {
        match self {
            Self::U8(v) => v[offset] as u64,
            Self::U16(v) => v[offset] as u64,
            Self::U32(v) => v[offset] as u64,
            Self::U64(v) => v[offset],
        }
    }

    #[inline]
    fn set(&mut self, offset: usize, value: u64) {
        match self {
            Self::U8(v) => v[offset] = value as u8,
            Self::U16(v) => v[offset] = value as u16,
            Self::U32(v) => v[offset] = value as u32,
            Self::U64(v) => v[offset] = value,
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::U8(v) => v.len(),
            Self::U16(v) => v.len(),
            Self::U32(v) => v.len(),
            Self::U64(v) => v.len(),
        }
    }
}

/// Paged memory backing RAM, ROM, and DualRAM (`addr_bits` `2..=24`, `data_bits` `1..=64`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemContents {
    addr_bits: u8,
    data_bits: u8,
    randomize_uninit: bool,
    pages: Vec<Option<MemPage>>,
}

impl MemContents {
    pub fn new(addr_bits: u8, data_bits: u8, randomize_uninit: bool) -> Self {
        let a = addr_bits.clamp(2, 24);
        let d = data_bits.clamp(1, 64);
        let page_count = if a <= PAGE_SIZE_BITS {
            1
        } else {
            1usize << (a - PAGE_SIZE_BITS)
        };
        let mut pages = vec![None; page_count];
        if randomize_uninit {
            let page_len = if a < PAGE_SIZE_BITS { 1usize << a } else { PAGE_SIZE };
            for slot in &mut pages {
                *slot = Some(MemPage::new_random(d, page_len));
            }
        }
        Self {
            addr_bits: a,
            data_bits: d,
            randomize_uninit,
            pages,
        }
    }

    #[inline]
    pub fn addr_bits(&self) -> u8 {
        self.addr_bits
    }

    #[inline]
    pub fn data_bits(&self) -> u8 {
        self.data_bits
    }

    #[inline]
    pub fn mask(&self) -> u64 {
        Value::mask_for(self.data_bits)
    }

    #[inline]
    pub fn len(&self) -> usize {
        1usize << self.addr_bits
    }

    #[inline]
    pub fn last_offset(&self) -> usize {
        self.len() - 1
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        false
    }

    #[inline]
    pub fn page_len(&self) -> usize {
        if self.addr_bits < PAGE_SIZE_BITS {
            1usize << self.addr_bits
        } else {
            PAGE_SIZE
        }
    }

    #[inline]
    pub fn get(&self, addr: usize) -> u64 {
        if addr >= self.len() {
            return 0;
        }
        let page_idx = addr >> PAGE_SIZE_BITS;
        let offset = addr & (PAGE_SIZE - 1);
        match &self.pages[page_idx] {
            Some(page) => page.get(offset) & self.mask(),
            None => 0,
        }
    }

    pub fn set(&mut self, addr: usize, value: u64) {
        if addr >= self.len() {
            return;
        }
        let val = value & self.mask();
        let page_idx = addr >> PAGE_SIZE_BITS;
        let offset = addr & (PAGE_SIZE - 1);
        if self.pages[page_idx].is_none() {
            if val == 0 {
                return;
            }
            let plen = self.page_len();
            self.pages[page_idx] = Some(MemPage::new_filled(self.data_bits, plen, 0));
        }
        if let Some(page) = &mut self.pages[page_idx] {
            page.set(offset, val);
        }
    }

    pub fn fill_value(&mut self, start: usize, len: usize, value: u64) {
        let end = (start + len).min(self.len());
        let masked = value & self.mask();
        for addr in start..end {
            self.set(addr, masked);
        }
    }

    pub fn fill_slice(&mut self, start: usize, values: &[u64]) {
        let max_len = self.len().saturating_sub(start);
        for (i, &v) in values.iter().take(max_len).enumerate() {
            self.set(start + i, v);
        }
    }

    pub fn clear(&mut self) {
        if self.randomize_uninit {
            let plen = self.page_len();
            for slot in &mut self.pages {
                *slot = Some(MemPage::new_random(self.data_bits, plen));
            }
        } else {
            for slot in &mut self.pages {
                *slot = None;
            }
        }
    }

    pub fn clear_zero(&mut self) {
        for slot in &mut self.pages {
            *slot = None;
        }
    }

    pub fn is_clear(&self) -> bool {
        self.pages.iter().all(|p| match p {
            None => true,
            Some(page) => (0..page.len()).all(|i| page.get(i) == 0),
        })
    }

    /// Returns the index past the last non-zero element (for compact saving).
    pub fn trimmed_len(&self) -> usize {
        for page_idx in (0..self.pages.len()).rev() {
            if let Some(page) = &self.pages[page_idx] {
                for off in (0..page.len()).rev() {
                    if (page.get(off) & self.mask()) != 0 {
                        return page_idx * PAGE_SIZE + off + 1;
                    }
                }
            }
        }
        0
    }

    pub fn set_dimensions(&mut self, new_addr_bits: u8, new_data_bits: u8) {
        let a = new_addr_bits.clamp(2, 24);
        let d = new_data_bits.clamp(1, 64);
        if a == self.addr_bits && d == self.data_bits {
            return;
        }
        let mut next = Self::new(a, d, self.randomize_uninit);
        let copy_len = self.len().min(next.len());
        for page_idx in 0..self.pages.len() {
            let base = page_idx * PAGE_SIZE;
            if base >= copy_len {
                break;
            }
            if let Some(page) = &self.pages[page_idx] {
                let end = (base + page.len()).min(copy_len);
                for addr in base..end {
                    let v = page.get(addr - base);
                    if v != 0 || self.randomize_uninit {
                        next.set(addr, v);
                    }
                }
            }
        }
        *self = next;
    }

    pub fn set_randomize_uninit(&mut self, randomize: bool) {
        self.randomize_uninit = randomize;
    }
}

impl Default for MemContents {
    fn default() -> Self {
        Self::new(8, 8, false)
    }
}

impl fmt::Display for MemContents {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "MemContents({}x{})",
            1usize << self.addr_bits,
            self.data_bits
        )
    }
}
