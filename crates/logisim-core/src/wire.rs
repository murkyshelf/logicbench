use logisim_data::{Bounds, Location};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum BusWidthPos {
    #[default]
    None,
    Start,
    Center,
    End,
}

impl BusWidthPos {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Start => "start",
            Self::Center => "center",
            Self::End => "end",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim() {
            "start" => Self::Start,
            "center" => Self::Center,
            "end" => Self::End,
            _ => Self::None,
        }
    }
}

/// Schematic wire segment connecting `e0` to `e1`, canonicalized with `e0 <= e1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Wire {
    pub e0: Location,
    pub e1: Location,
    #[serde(default)]
    pub bus_width_pos: BusWidthPos,
}

impl Wire {
    pub fn new(a: Location, b: Location) -> Self {
        let vertical = a.x == b.x;
        let (e0, e1) = if vertical {
            if a.y <= b.y { (a, b) } else { (b, a) }
        } else if a.x <= b.x {
            (a, b)
        } else {
            (b, a)
        };
        Self {
            e0,
            e1,
            bus_width_pos: BusWidthPos::None,
        }
    }

    pub fn with_bus_width_pos(mut self, pos: BusWidthPos) -> Self {
        self.bus_width_pos = pos;
        self
    }

    #[inline]
    pub fn is_zero_length(&self) -> bool {
        self.e0 == self.e1
    }

    #[inline]
    pub fn is_vertical(&self) -> bool {
        self.e0.x == self.e1.x
    }

    #[inline]
    pub fn is_horizontal(&self) -> bool {
        self.e0.y == self.e1.y
    }

    #[inline]
    pub fn length(&self) -> i32 {
        (self.e1.x - self.e0.x).abs() + (self.e1.y - self.e0.y).abs()
    }

    pub fn other_end(&self, end: Location) -> Location {
        if end == self.e0 {
            self.e1
        } else {
            self.e0
        }
    }

    pub fn contains_point(&self, p: Location) -> bool {
        if self.is_vertical() {
            p.x == self.e0.x && p.y >= self.e0.y && p.y <= self.e1.y
        } else if self.is_horizontal() {
            p.y == self.e0.y && p.x >= self.e0.x && p.x <= self.e1.x
        } else {
            p == self.e0 || p == self.e1
        }
    }

    /// True if `p` lies strictly in the interior of this wire (`p != e0 && p != e1`).
    pub fn strictly_contains_point(&self, p: Location) -> bool {
        p != self.e0 && p != self.e1 && self.contains_point(p)
    }

    pub fn overlaps(&self, other: &Wire, include_endpoints: bool) -> bool {
        if self.is_vertical() && other.is_vertical() && self.e0.x == other.e0.x {
            if include_endpoints {
                self.e0.y <= other.e1.y && other.e0.y <= self.e1.y
            } else {
                self.e0.y < other.e1.y && other.e0.y < self.e1.y
            }
        } else if self.is_horizontal() && other.is_horizontal() && self.e0.y == other.e0.y {
            if include_endpoints {
                self.e0.x <= other.e1.x && other.e0.x <= self.e1.x
            } else {
                self.e0.x < other.e1.x && other.e0.x < self.e1.x
            }
        } else {
            false
        }
    }

    pub fn bounds(&self) -> Bounds {
        let min_x = self.e0.x.min(self.e1.x);
        let min_y = self.e0.y.min(self.e1.y);
        let w = (self.e1.x - self.e0.x).abs();
        let h = (self.e1.y - self.e0.y).abs();
        Bounds::new(min_x - 2, min_y - 2, w + 4, h + 4)
    }
}

/// Repairs a set of circuit wires: drops zero-length wires, splits wires at T-junctions
/// and component port locations, and merges collinear overlapping wires where no junction blocks.
pub fn repair_wires(wires: Vec<Wire>, port_points: &BTreeSet<Location>) -> Vec<Wire> {
    // Index by row and column so each segment visits only its own split points.
    let points = port_points.iter().copied().chain(
        wires.iter().filter(|w| !w.is_zero_length()).flat_map(|w| [w.e0,w.e1])
    );
    let mut rows = Vec::with_capacity(port_points.len() + 2 * wires.len());
    let mut columns = Vec::with_capacity(rows.capacity());
    for p in points {
        rows.push((p.y,p.x));
        columns.push((p.x,p.y));
    }
    for index in [&mut rows, &mut columns] {
        index.sort_unstable();
        index.dedup();
    }

    let mut split_wires = Vec::with_capacity(wires.len());
    for mut wire in wires.into_iter().filter(|w| !w.is_zero_length()) {
        let (index, line, start, end) = if wire.is_horizontal() {
            (&rows, wire.e0.y, wire.e0.x, wire.e1.x)
        } else if wire.is_vertical() {
            (&columns, wire.e0.x, wire.e0.y, wire.e1.y)
        } else {
            split_wires.push(wire);
            continue;
        };
        let first = index.partition_point(|&p| p <= (line,start));
        for &(_,coord) in index[first..].iter().take_while(|&&p| p < (line,end)) {
            let point = if wire.is_horizontal() {
                Location::new(coord,line)
            } else {
                Location::new(line,coord)
            };
            split_wires.push(Wire { e1: point, ..wire });
            wire.e0 = point;
        }
        split_wires.push(wire);
    }

    // Deduplicate identical segments
    split_wires.sort();
    split_wires.dedup_by(|a, b| a.e0 == b.e0 && a.e1 == b.e1);

    // Step 2: Merge collinear segments meeting at a degree-2 point with no component port or orthogonal wire
    let mut point_degree = std::collections::HashMap::<Location, usize>::new();
    for w in &split_wires {
        *point_degree.entry(w.e0).or_insert(0) += 1;
        *point_degree.entry(w.e1).or_insert(0) += 1;
    }

    let mut horiz = Vec::new();
    let mut vert = Vec::new();
    let mut diag = Vec::new();
    for w in split_wires {
        if w.is_horizontal() {
            horiz.push(w);
        } else if w.is_vertical() {
            vert.push(w);
        } else {
            diag.push(w);
        }
    }

    horiz.sort_by_key(|w| (w.e0.y, w.e0.x));
    let mut merged = Vec::new();
    for w in horiz {
        if let Some(prev) = merged.last_mut() {
            let prev: &mut Wire = prev;
            if prev.e1 == w.e0
                && !port_points.contains(&w.e0)
                && point_degree.get(&w.e0).copied().unwrap_or(0) == 2
            {
                prev.e1 = w.e1;
                continue;
            }
        }
        merged.push(w);
    }

    vert.sort_by_key(|w| (w.e0.x, w.e0.y));
    let mut merged_vert: Vec<Wire> = Vec::new();
    for w in vert {
        if let Some(prev) = merged_vert.last_mut() {
            if prev.e1 == w.e0
                && !port_points.contains(&w.e0)
                && point_degree.get(&w.e0).copied().unwrap_or(0) == 2
            {
                prev.e1 = w.e1;
                continue;
            }
        }
        merged_vert.push(w);
    }

    merged.extend(merged_vert);
    merged.extend(diag);
    merged
}
