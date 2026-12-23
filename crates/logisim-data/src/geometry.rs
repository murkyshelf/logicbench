use crate::Direction;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fmt;
use thiserror::Error;

#[derive(Debug, Error)]
#[error("invalid location: '{0}'")]
pub struct LocationError(pub String);

/// Immutable 2D coordinate `(x, y)` in Logisim schematic units (10px standard grid, 5px half-grid).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Location {
    pub x: i32,
    pub y: i32,
}

impl Location {
    pub const ORIGIN: Self = Self { x: 0, y: 0 };

    #[inline]
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    /// Creates a location optionally snapped to the 5px half-grid matching Java
    /// `Location.create(x, y, true)` (`(x / 5) * 5`).
    #[inline]
    pub const fn create(x: i32, y: i32, snap: bool) -> Self {
        if snap {
            Self {
                x: (x / 5) * 5,
                y: (y / 5) * 5,
            }
        } else {
            Self { x, y }
        }
    }

    /// Snaps to the standard 10px grid (`((v + 5) / 10) * 10` for positive, `round` to nearest 10).
    #[inline]
    pub fn snap_to_grid(x: i32, y: i32) -> Self {
        Self {
            x: ((x as f64 / 10.0).round() as i32) * 10,
            y: ((y as f64 / 10.0).round() as i32) * 10,
        }
    }

    /// Parses `"(x,y)"` or `"x,y"` or `"x y"`, snapping to 5px like Java `Location.parse`.
    pub fn parse(value: &str) -> Result<Self, LocationError> {
        let mut s = value.trim();
        if s.starts_with('(') {
            s = s.strip_prefix('(').unwrap().trim_start();
        }
        if s.ends_with(')') {
            s = s.strip_suffix(')').unwrap().trim_end();
        }
        let parts: Vec<&str> = s
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|p| !p.is_empty())
            .collect();
        if parts.len() != 2 {
            return Err(LocationError(value.to_string()));
        }
        let x: i32 = parts[0]
            .parse()
            .map_err(|_| LocationError(value.to_string()))?;
        let y: i32 = parts[1]
            .parse()
            .map_err(|_| LocationError(value.to_string()))?;
        Ok(Self::create(x, y, true))
    }

    /// Parses exact unsnapped coordinates `(x,y)` (e.g. for custom appearances / shapes).
    pub fn parse_exact(value: &str) -> Result<Self, LocationError> {
        let mut s = value.trim();
        if let Some(rest) = s.strip_prefix('(') {
            s = rest.trim_start();
        }
        if let Some(rest) = s.strip_suffix(')') {
            s = rest.trim_end();
        }
        let parts: Vec<&str> = s
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|p| !p.is_empty())
            .collect();
        if parts.len() != 2 {
            return Err(LocationError(value.to_string()));
        }
        let x: i32 = parts[0]
            .parse()
            .map_err(|_| LocationError(value.to_string()))?;
        let y: i32 = parts[1]
            .parse()
            .map_err(|_| LocationError(value.to_string()))?;
        Ok(Self::new(x, y))
    }

    #[inline]
    pub const fn translate(self, dx: i32, dy: i32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
        }
    }

    /// Translates along `dir` by `dist` pixels (matching Java `Location.translate(dir, dist, 0)`).
    #[inline]
    pub const fn translate_dir(self, dir: Direction, dist: i32) -> Self {
        self.translate_dir_right(dir, dist, 0)
    }

    /// Translates `dist` forward along `dir` and `right` to its right (Java `Location.translate`).
    #[inline]
    pub const fn translate_dir_right(self, dir: Direction, dist: i32, right: i32) -> Self {
        match dir {
            Direction::East => Self::new(self.x + dist, self.y + right),
            Direction::North => Self::new(self.x + right, self.y - dist),
            Direction::West => Self::new(self.x - dist, self.y - right),
            Direction::South => Self::new(self.x - right, self.y + dist),
        }
    }

    /// Rotates around `(xc, yc)` from `from` orientation to `to` orientation.
    pub const fn rotate(self, from: Direction, to: Direction, xc: i32, yc: i32) -> Self {
        let mut deg = to.to_degrees() - from.to_degrees();
        while deg < 0 {
            deg += 360;
        }
        deg %= 360;
        let dx = self.x - xc;
        let dy = self.y - yc;
        match deg {
            90 => Self::new(xc + dy, yc - dx),
            180 => Self::new(xc - dx, yc - dy),
            270 => Self::new(xc - dy, yc + dx),
            _ => self,
        }
    }

    #[inline]
    pub const fn manhattan_distance(self, other: Self) -> i32 {
        (self.x - other.x).abs() + (self.y - other.y).abs()
    }

    #[inline]
    pub fn cmp_vertical(self, other: Self) -> Ordering {
        self.y.cmp(&other.y).then_with(|| self.x.cmp(&other.x))
    }

    #[inline]
    pub fn cmp_horizontal(self, other: Self) -> Ordering {
        self.x.cmp(&other.x).then_with(|| self.y.cmp(&other.y))
    }
}

impl Ord for Location {
    fn cmp(&self, other: &Self) -> Ordering {
        self.x.cmp(&other.x).then_with(|| self.y.cmp(&other.y))
    }
}

impl PartialOrd for Location {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({},{})", self.x, self.y)
    }
}

/// Immutable axis-aligned bounding box `(x, y, width, height)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Bounds {
    pub const EMPTY: Self = Self {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    };

    #[inline]
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[inline]
    pub const fn from_location(loc: Location) -> Self {
        Self {
            x: loc.x,
            y: loc.y,
            width: 1,
            height: 1,
        }
    }

    #[inline]
    pub const fn center_x(self) -> i32 {
        self.x + self.width / 2
    }

    #[inline]
    pub const fn center_y(self) -> i32 {
        self.y + self.height / 2
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    #[inline]
    pub const fn contains(self, loc: Location) -> bool {
        self.contains_xy(loc.x, loc.y, 0)
    }

    #[inline]
    pub const fn contains_xy(self, px: i32, py: i32, allowed_error: i32) -> bool {
        px >= self.x - allowed_error
            && px < self.x + self.width + allowed_error
            && py >= self.y - allowed_error
            && py < self.y + self.height + allowed_error
    }

    pub const fn border_contains(self, px: i32, py: i32, fudge: i32) -> bool {
        let x1 = self.x + self.width - 1;
        let y1 = self.y + self.height - 1;
        if (px - self.x).abs() <= fudge || (px - x1).abs() <= fudge {
            py >= self.y - fudge && py <= y1 + fudge
        } else if (py - self.y).abs() <= fudge || (py - y1).abs() <= fudge {
            px >= self.x - fudge && px <= x1 + fudge
        } else {
            false
        }
    }

    #[inline]
    pub const fn translate(self, dx: i32, dy: i32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            width: self.width,
            height: self.height,
        }
    }

    #[inline]
    pub const fn expand(self, d: i32) -> Self {
        Self {
            x: self.x - d,
            y: self.y - d,
            width: self.width + 2 * d,
            height: self.height + 2 * d,
        }
    }

    pub fn add(self, other: Self) -> Self {
        if self == Self::EMPTY {
            return other;
        }
        if other == Self::EMPTY {
            return self;
        }
        let min_x = self.x.min(other.x);
        let min_y = self.y.min(other.y);
        let max_x = (self.x + self.width).max(other.x + other.width);
        let max_y = (self.y + self.height).max(other.y + other.height);
        Self::new(min_x, min_y, max_x - min_x, max_y - min_y)
    }

    pub fn add_location(self, loc: Location) -> Self {
        if self == Self::EMPTY {
            return Self::from_location(loc);
        }
        let min_x = self.x.min(loc.x);
        let min_y = self.y.min(loc.y);
        let max_x = (self.x + self.width).max(loc.x + 1);
        let max_y = (self.y + self.height).max(loc.y + 1);
        Self::new(min_x, min_y, max_x - min_x, max_y - min_y)
    }

    pub fn intersect(self, other: Self) -> Self {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = (self.x + self.width).min(other.x + other.width);
        let y1 = (self.y + self.height).min(other.y + other.height);
        if x1 <= x0 || y1 <= y0 {
            Self::EMPTY
        } else {
            Self::new(x0, y0, x1 - x0, y1 - y0)
        }
    }

    pub fn overlaps(self, other: Self) -> bool {
        !self.intersect(other).is_empty()
    }

    /// Rotates bounding box around `(xc, yc)` matching Java `Bounds.rotate(from, to, xc, yc)`.
    pub fn rotate(self, from: Direction, to: Direction, xc: i32, yc: i32) -> Self {
        let mut deg = to.to_degrees() - from.to_degrees();
        while deg < 0 {
            deg += 360;
        }
        deg %= 360;
        let dx = self.x - xc;
        let dy = self.y - yc;
        match deg {
            90 => Self::new(xc + dy, yc - dx - self.width, self.height, self.width),
            180 => Self::new(
                xc - dx - self.width,
                yc - dy - self.height,
                self.width,
                self.height,
            ),
            270 => Self::new(xc - dy - self.height, yc + dx, self.height, self.width),
            _ => self,
        }
    }
}
