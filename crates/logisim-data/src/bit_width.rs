use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;

/// Maximum supported bit width in Logisim-evolution.
pub const MAX_WIDTH: u8 = 64;
/// Minimum non-zero bit width.
pub const MIN_WIDTH: u8 = 1;

#[derive(Debug, Error)]
#[error("invalid bit width: {0}")]
pub struct BitWidthError(pub String);

/// Represents a bus/signal bit width in `[0, 64]`, where `0` is `UNKNOWN` (adaptive).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BitWidth(u8);

impl BitWidth {
    /// Adaptive/unspecified width (`0`).
    pub const UNKNOWN: Self = Self(0);
    /// Single-bit width (`1`).
    pub const ONE: Self = Self(1);

    /// Creates a `BitWidth` in `0..=64`, panicking if out of range.
    pub fn create(width: u8) -> Self {
        Self::try_create(width).expect("bit width out of range (0..=64)")
    }

    /// Creates a `BitWidth` in `0..=64`.
    pub fn try_create(width: u8) -> Result<Self, BitWidthError> {
        if width <= MAX_WIDTH {
            Ok(Self(width))
        } else {
            Err(BitWidthError(format!("width {width} exceeds MAX_WIDTH ({MAX_WIDTH})")))
        }
    }

    /// Parses a bit width string (with optional leading `/`), matching Java `BitWidth.parse`.
    pub fn parse(s: &str) -> Result<Self, BitWidthError> {
        let trimmed = s.trim();
        let raw = trimmed.strip_prefix('/').unwrap_or(trimmed);
        let parsed: i32 = raw
            .parse()
            .map_err(|_| BitWidthError(format!("cannot parse bit width '{s}'")))?;
        if !(0..=MAX_WIDTH as i32).contains(&parsed) {
            return Err(BitWidthError(format!("bit width {parsed} out of range 0..=64")));
        }
        Ok(Self(parsed as u8))
    }

    /// Returns the numeric width in bits.
    #[inline]
    pub const fn width(self) -> u8 {
        self.0
    }

    /// Returns the bitmask covering `0..self.width()`.
    #[inline]
    pub const fn mask(self) -> u64 {
        if self.0 == 0 {
            0
        } else if self.0 >= 64 {
            u64::MAX
        } else {
            (1u64 << self.0) - 1
        }
    }

    /// Standard dropdown preset widths (`1..=8, 16, 24, 32, 64`).
    pub const STANDARD_CHOICES: &'static [u8] = &[1, 2, 3, 4, 5, 6, 7, 8, 16, 24, 32, 64];
}

impl Default for BitWidth {
    fn default() -> Self {
        Self::ONE
    }
}

impl fmt::Display for BitWidth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}
