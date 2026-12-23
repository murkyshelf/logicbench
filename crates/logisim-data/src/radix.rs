use crate::Value;
use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;

#[derive(Debug, Error)]
#[error("invalid radix option: '{0}'")]
pub struct RadixError(pub String);

/// Display radix for Pin, Probe, Slider, and Chronogram signals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RadixOption {
    Bin,
    Oct,
    SignedDec,
    UnsignedDec,
    Hex,
    Float,
}

impl RadixOption {
    pub const ALL: [RadixOption; 6] = [
        RadixOption::Bin,
        RadixOption::Oct,
        RadixOption::SignedDec,
        RadixOption::UnsignedDec,
        RadixOption::Hex,
        RadixOption::Float,
    ];

    pub const fn xml_name(self) -> &'static str {
        match self {
            Self::Bin => "2",
            Self::Oct => "8",
            Self::SignedDec => "10signed",
            Self::UnsignedDec => "10unsigned",
            Self::Hex => "16",
            Self::Float => "float",
        }
    }

    pub fn parse(s: &str) -> Result<Self, RadixError> {
        match s.trim() {
            "2" => Ok(Self::Bin),
            "8" => Ok(Self::Oct),
            "10signed" => Ok(Self::SignedDec),
            "10unsigned" => Ok(Self::UnsignedDec),
            "16" => Ok(Self::Hex),
            "float" => Ok(Self::Float),
            other => Err(RadixError(other.to_string())),
        }
    }

    pub fn format_value(self, v: Value) -> String {
        match self {
            Self::Bin => v.to_display_string(),
            Self::Oct => v.to_octal_string(),
            Self::SignedDec => v.to_decimal_string(true),
            Self::UnsignedDec => v.to_decimal_string(false),
            Self::Hex => v.to_hex_string(),
            Self::Float => v.to_float_display_string(),
        }
    }

    /// Maximum character length for width `w` (used for Pin/Probe bounds sizing).
    pub fn max_display_length(self, width: u8) -> usize {
        let w = width as usize;
        match self {
            Self::Bin => {
                if w == 0 {
                    1
                } else {
                    w + (w.saturating_sub(1)) / 4
                }
            }
            Self::Oct => (w + 2) / 3,
            Self::Hex => ((w + 3) / 4).max(1),
            Self::SignedDec => {
                if w <= 1 {
                    1
                } else {
                    let max_val = 1u128 << (w - 1);
                    format!("-{max_val}").len()
                }
            }
            Self::UnsignedDec => {
                if w == 0 {
                    1
                } else {
                    let max_val = if w == 64 { u64::MAX } else { (1u64 << w) - 1 };
                    format!("{max_val}").len()
                }
            }
            Self::Float => 12,
        }
    }
}

impl Default for RadixOption {
    fn default() -> Self {
        Self::Bin
    }
}

impl fmt::Display for RadixOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.xml_name())
    }
}
