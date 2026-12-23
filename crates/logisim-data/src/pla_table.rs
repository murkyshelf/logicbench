use crate::Value;
use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;

#[derive(Debug, Error)]
#[error("invalid PLA table: {0}")]
pub struct PlaTableError(pub String);

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PlaRow {
    /// Bitmask of care inputs (`1` for `'0'` or `'1'`, `0` for `'x'`).
    pub in_care_mask: u64,
    /// Expected input bits (`1` for `'1'`, `0` for `'0'` or `'x'`).
    pub in_bits: u64,
    /// Output bits (`1` for `'1'`, `0` for `'0'`).
    pub out_bits: u64,
    pub comment: String,
}

impl PlaRow {
    #[inline]
    pub fn matches(&self, input: u64) -> bool {
        (input & self.in_care_mask) == self.in_bits
    }

    pub fn format_line(&self, in_width: u8, out_width: u8) -> String {
        let mut s = String::with_capacity(in_width as usize + out_width as usize + 8);
        for i in (0..in_width as usize).rev() {
            let bit = 1u64 << i;
            if (self.in_care_mask & bit) == 0 {
                s.push('x');
            } else if (self.in_bits & bit) != 0 {
                s.push('1');
            } else {
                s.push('0');
            }
        }
        s.push(' ');
        for i in (0..out_width as usize).rev() {
            let bit = 1u64 << i;
            s.push(if (self.out_bits & bit) != 0 { '1' } else { '0' });
        }
        if !self.comment.is_empty() {
            s.push_str(" # ");
            s.push_str(&self.comment);
        }
        s
    }
}

/// Truth-table specification for Logisim `Gates/PLA`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PlaTable {
    pub in_width: u8,
    pub out_width: u8,
    pub rows: Vec<PlaRow>,
}

impl PlaTable {
    pub fn new(in_width: u8, out_width: u8) -> Self {
        Self {
            in_width: in_width.clamp(1, 64),
            out_width: out_width.clamp(1, 64),
            rows: Vec::new(),
        }
    }

    /// Evaluates the PLA table top-to-bottom for an unsigned input value (returning `0` on no match).
    pub fn value_for(&self, input: u64) -> u64 {
        let masked = input & Value::mask_for(self.in_width);
        for row in &self.rows {
            if row.matches(masked) {
                return row.out_bits & Value::mask_for(self.out_width);
            }
        }
        0
    }

    /// Resizes widths while preserving existing row bits (masked to new widths).
    pub fn resize(&mut self, in_width: u8, out_width: u8) {
        self.in_width = in_width.clamp(1, 64);
        self.out_width = out_width.clamp(1, 64);
        let in_mask = Value::mask_for(self.in_width);
        let out_mask = Value::mask_for(self.out_width);
        for row in &mut self.rows {
            row.in_care_mask &= in_mask;
            row.in_bits &= row.in_care_mask;
            row.out_bits &= out_mask;
        }
    }

    /// Parses PLA text format (compact `[01x]+ [01]+` or pipe-separated `... || ...`, `#` comments).
    pub fn parse(in_width: u8, out_width: u8, text: &str) -> Result<Self, PlaTableError> {
        let mut table = Self::new(in_width, out_width);
        for (line_no, raw_line) in text.lines().enumerate() {
            let (code_part, comment) = match raw_line.find('#') {
                Some(idx) => (&raw_line[..idx], raw_line[idx + 1..].trim().to_string()),
                None => (raw_line, String::new()),
            };
            let trimmed = code_part.trim();
            if trimmed.is_empty() {
                continue;
            }
            let (in_str, out_str) = if let Some(idx) = trimmed.find("||") {
                let left: String = trimmed[..idx]
                    .chars()
                    .filter(|c| !c.is_whitespace() && *c != '|')
                    .collect();
                let right: String = trimmed[idx + 2..]
                    .chars()
                    .filter(|c| !c.is_whitespace() && *c != '|')
                    .collect();
                (left, right)
            } else {
                let tokens: Vec<&str> = trimmed.split_whitespace().collect();
                if tokens.len() != 2 {
                    return Err(PlaTableError(format!(
                        "line {}: expected '<inputs> <outputs>'",
                        line_no + 1
                    )));
                }
                (tokens[0].to_string(), tokens[1].to_string())
            };

            if in_str.len() != in_width as usize || out_str.len() != out_width as usize {
                return Err(PlaTableError(format!(
                    "line {}: expected {} input bits and {} output bits, got {} and {}",
                    line_no + 1,
                    in_width,
                    out_width,
                    in_str.len(),
                    out_str.len()
                )));
            }

            let mut in_care_mask = 0u64;
            let mut in_bits = 0u64;
            for (idx, ch) in in_str.chars().rev().enumerate() {
                let bit = 1u64 << idx;
                match ch {
                    '0' => {
                        in_care_mask |= bit;
                    }
                    '1' => {
                        in_care_mask |= bit;
                        in_bits |= bit;
                    }
                    'x' | 'X' | '-' => {}
                    other => {
                        return Err(PlaTableError(format!(
                            "line {}: invalid input char '{other}'",
                            line_no + 1
                        )));
                    }
                }
            }

            let mut out_bits = 0u64;
            for (idx, ch) in out_str.chars().rev().enumerate() {
                let bit = 1u64 << idx;
                match ch {
                    '0' => {}
                    '1' => out_bits |= bit,
                    other => {
                        return Err(PlaTableError(format!(
                            "line {}: invalid output char '{other}'",
                            line_no + 1
                        )));
                    }
                }
            }

            table.rows.push(PlaRow {
                in_care_mask,
                in_bits,
                out_bits,
                comment,
            });
        }
        Ok(table)
    }

    pub fn to_standard_string(&self) -> String {
        self.rows
            .iter()
            .map(|r| r.format_line(self.in_width, self.out_width))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl Default for PlaTable {
    fn default() -> Self {
        Self::new(2, 2)
    }
}

impl fmt::Display for PlaTable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_standard_string())
    }
}
