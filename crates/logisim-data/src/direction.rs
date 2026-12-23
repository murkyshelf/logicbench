use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;

#[derive(Debug, Error)]
#[error("invalid direction: '{0}'")]
pub struct DirectionError(pub String);

/// Cardinal schematic orientation in Logisim-evolution.
///
/// Numeric IDs match Java (`East=0, North=1, West=2, South=3`) so screen-coordinate
/// rotation `(to - from) mod 360` behaves identically.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Direction {
    East = 0,
    North = 1,
    West = 2,
    South = 3,
}

impl Direction {
    pub const CARDINALS: [Direction; 4] = [
        Direction::East,
        Direction::North,
        Direction::West,
        Direction::South,
    ];

    /// Parses lowercase `"east"`, `"north"`, `"west"`, `"south"`.
    pub fn parse(s: &str) -> Result<Self, DirectionError> {
        match s.trim() {
            "east" => Ok(Self::East),
            "north" => Ok(Self::North),
            "west" => Ok(Self::West),
            "south" => Ok(Self::South),
            other => Err(DirectionError(other.to_string())),
        }
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::East => "east",
            Self::North => "north",
            Self::West => "west",
            Self::South => "south",
        }
    }

    #[inline]
    pub const fn from_id(id: u8) -> Self {
        match id % 4 {
            0 => Self::East,
            1 => Self::North,
            2 => Self::West,
            _ => Self::South,
        }
    }

    #[inline]
    pub const fn id(self) -> u8 {
        self as u8
    }

    /// Rotates 90 degrees counter-clockwise (`East -> North`).
    #[inline]
    pub const fn left(self) -> Self {
        Self::from_id((self as u8 + 1) % 4)
    }

    /// Rotates 90 degrees clockwise (`East -> South`).
    #[inline]
    pub const fn right(self) -> Self {
        Self::from_id((self as u8 + 3) % 4)
    }

    /// Rotates 180 degrees.
    #[inline]
    pub const fn reverse(self) -> Self {
        Self::from_id((self as u8 + 2) % 4)
    }

    #[inline]
    pub const fn to_degrees(self) -> i32 {
        (self as i32) * 90
    }

    #[inline]
    pub fn to_radians(self) -> f64 {
        (self as i32 as f64) * std::f64::consts::FRAC_PI_2
    }

    /// Unit step `(dx, dy)` in screen coordinates (`+x` east, `+y` south).
    #[inline]
    pub const fn unit_vector(self) -> (i32, i32) {
        match self {
            Self::East => (1, 0),
            Self::North => (0, -1),
            Self::West => (-1, 0),
            Self::South => (0, 1),
        }
    }
}

impl Default for Direction {
    fn default() -> Self {
        Self::East
    }
}

impl fmt::Display for Direction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
