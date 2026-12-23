use crate::circuit::Circuit;
use crate::component::ComponentId;
use crate::wire::Wire;
use logisim_data::{Direction, Location};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

const TURN_PENALTY: i32 = 50;
const CROSSING_PENALTY: i32 = 20;
const STEP_COST: i32 = 10;
const COLLINEAR_EXTEND_COST: i32 = 9;
const MAX_SEARCH_ITERATIONS: usize = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridAllowance {
    AllowBoth,
    AllowHorizontalOnly,
    AllowVerticalOnly,
    AllowNeither,
}

/// 10px grid occupancy map used by `KeepConnectedMove` (`com.cburch.logisim.tools.move.AvoidanceMap`).
#[derive(Clone, Debug, Default)]
pub struct AvoidanceMap {
    cells: HashMap<Location, GridAllowance>,
}

impl AvoidanceMap {
    pub fn build(circuit: &Circuit, moving_ids: &HashSet<ComponentId>, dropped_wires: &[Wire]) -> Self {
        let mut cells = HashMap::new();
        for c in &circuit.components {
            if moving_ids.contains(&c.id) {
                continue;
            }
            let b = c.bounds();
            let x0 = ((b.x + 9) / 10) * 10;
            let y0 = ((b.y + 9) / 10) * 10;
            let x1 = ((b.x + b.width) / 10) * 10;
            let y1 = ((b.y + b.height) / 10) * 10;
            for x in (x0..=x1).step_by(10) {
                for y in (y0..=y1).step_by(10) {
                    cells.insert(Location::new(x, y), GridAllowance::AllowNeither);
                }
            }
            for p in c.ports() {
                cells.insert(p.location, GridAllowance::AllowBoth);
            }
        }
        let dropped_set: HashSet<(Location, Location)> =
            dropped_wires.iter().map(|w| (w.e0, w.e1)).collect();
        for w in &circuit.wires {
            if dropped_set.contains(&(w.e0, w.e1)) {
                continue;
            }
            let allow = if w.is_horizontal() {
                GridAllowance::AllowVerticalOnly
            } else {
                GridAllowance::AllowHorizontalOnly
            };
            if w.is_horizontal() {
                for x in (w.e0.x..=w.e1.x).step_by(10) {
                    Self::merge_cell(&mut cells, Location::new(x, w.e0.y), allow);
                }
            } else if w.is_vertical() {
                for y in (w.e0.y..=w.e1.y).step_by(10) {
                    Self::merge_cell(&mut cells, Location::new(w.e0.x, y), allow);
                }
            }
        }
        Self { cells }
    }

    fn merge_cell(cells: &mut HashMap<Location, GridAllowance>, loc: Location, allow: GridAllowance) {
        let prev = cells.get(&loc).copied().unwrap_or(GridAllowance::AllowBoth);
        let merged = match (prev, allow) {
            (GridAllowance::AllowNeither, _) | (_, GridAllowance::AllowNeither) => {
                GridAllowance::AllowNeither
            }
            (GridAllowance::AllowHorizontalOnly, GridAllowance::AllowVerticalOnly)
            | (GridAllowance::AllowVerticalOnly, GridAllowance::AllowHorizontalOnly) => {
                GridAllowance::AllowNeither
            }
            (GridAllowance::AllowBoth, x) | (x, GridAllowance::AllowBoth) => x,
            (x, _) => x,
        };
        cells.insert(loc, merged);
    }

    pub fn allows(&self, loc: Location, dir: Direction) -> bool {
        match self.cells.get(&loc).copied().unwrap_or(GridAllowance::AllowBoth) {
            GridAllowance::AllowBoth => true,
            GridAllowance::AllowNeither => false,
            GridAllowance::AllowHorizontalOnly => {
                matches!(dir, Direction::East | Direction::West)
            }
            GridAllowance::AllowVerticalOnly => {
                matches!(dir, Direction::North | Direction::South)
            }
        }
    }

    pub fn is_crossing(&self, loc: Location, dir: Direction) -> bool {
        match self.cells.get(&loc).copied().unwrap_or(GridAllowance::AllowBoth) {
            GridAllowance::AllowHorizontalOnly => {
                matches!(dir, Direction::North | Direction::South)
            }
            GridAllowance::AllowVerticalOnly => {
                matches!(dir, Direction::East | Direction::West)
            }
            _ => false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct MoveConnection {
    pub anchor_loc: Location,
    pub moving_loc: Location,
    pub original_dir: Option<Direction>,
}

#[derive(Clone, Debug, Default)]
pub struct MoveResult {
    pub added_wires: Vec<Wire>,
    pub removed_wires: Vec<Wire>,
}

#[derive(Clone, Eq, PartialEq)]
struct SearchNode {
    f_cost: i32,
    g_cost: i32,
    loc: Location,
    dir: Option<Direction>,
}

impl Ord for SearchNode {
    fn cmp(&self, other: &Self) -> Ordering {
        other.f_cost.cmp(&self.f_cost).then_with(|| other.g_cost.cmp(&self.g_cost))
    }
}

impl PartialOrd for SearchNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A* Manhattan keep-connected wire router (`com.cburch.logisim.tools.move.Connector`).
pub struct KeepConnectedMove;

impl KeepConnectedMove {
    /// Computes connecting wires when moving `moving_ids` by `(dx, dy)`.
    pub fn route(
        circuit: &Circuit,
        moving_ids: &HashSet<ComponentId>,
        dx: i32,
        dy: i32,
    ) -> MoveResult {
        Self::route_preview(circuit, moving_ids, dx, dy, &mut None)
    }

    /// Reuse occupancy only while the source circuit and selection remain unchanged.
    pub fn route_preview(
        circuit: &Circuit,
        moving_ids: &HashSet<ComponentId>,
        dx: i32,
        dy: i32,
        occupancy: &mut Option<AvoidanceMap>,
    ) -> MoveResult {
        if dx == 0 && dy == 0 {
            return MoveResult::default();
        }

        let mut port_locs = HashSet::new();
        for c in &circuit.components {
            if moving_ids.contains(&c.id) {
                for p in c.ports() {
                    port_locs.insert(p.location);
                }
            }
        }

        let mut connections = Vec::new();
        let mut removed = Vec::new();
        let mut added = Vec::new();
        for w in &circuit.wires {
            let e0_in = port_locs.contains(&w.e0);
            let e1_in = port_locs.contains(&w.e1);
            if e0_in && !e1_in {
                removed.push(*w);
                connections.push(MoveConnection {
                    anchor_loc: w.e1,
                    moving_loc: w.e0.translate(dx, dy),
                    original_dir: infer_dir(w.e1, w.e0),
                });
            } else if e1_in && !e0_in {
                removed.push(*w);
                connections.push(MoveConnection {
                    anchor_loc: w.e0,
                    moving_loc: w.e1.translate(dx, dy),
                    original_dir: infer_dir(w.e0, w.e1),
                });
            } else if e0_in && e1_in {
                removed.push(*w);
                added.push(
                    Wire::new(w.e0.translate(dx, dy), w.e1.translate(dx, dy))
                        .with_bus_width_pos(w.bus_width_pos),
                );
            }
        }

        // Each new route marks temporary crossings. Keep the original obstacles immutable.
        let mut avoid = occupancy
            .get_or_insert_with(|| AvoidanceMap::build(circuit, moving_ids, &removed))
            .clone();

        for conn in connections {
            if conn.anchor_loc == conn.moving_loc {
                continue;
            }
            let path = Self::astar_path(&avoid, conn.anchor_loc, conn.moving_loc, conn.original_dir);
            let wires = points_to_wires(&path);
            for w in &wires {
                let allow = if w.is_horizontal() {
                    GridAllowance::AllowVerticalOnly
                } else {
                    GridAllowance::AllowHorizontalOnly
                };
                if w.is_horizontal() {
                    for x in (w.e0.x..=w.e1.x).step_by(10) {
                        AvoidanceMap::merge_cell(&mut avoid.cells, Location::new(x, w.e0.y), allow);
                    }
                } else if w.is_vertical() {
                    for y in (w.e0.y..=w.e1.y).step_by(10) {
                        AvoidanceMap::merge_cell(&mut avoid.cells, Location::new(w.e0.x, y), allow);
                    }
                }
            }
            added.extend(wires);
        }

        MoveResult {
            added_wires: added,
            removed_wires: removed,
        }
    }

    fn astar_path(
        avoid: &AvoidanceMap,
        start: Location,
        goal: Location,
        init_dir: Option<Direction>,
    ) -> Vec<Location> {
        let mut heap = BinaryHeap::new();
        let mut best_g = HashMap::<(Location, Option<Direction>), i32>::new();
        let mut parent = HashMap::<(Location, Option<Direction>), (Location, Option<Direction>)>::new();

        heap.push(SearchNode {
            f_cost: start.manhattan_distance(goal),
            g_cost: 0,
            loc: start,
            dir: init_dir,
        });
        best_g.insert((start, init_dir), 0);

        let mut iters = 0usize;
        let mut found_state = None;

        while let Some(cur) = heap.pop() {
            if cur.loc == goal {
                found_state = Some((cur.loc, cur.dir));
                break;
            }
            iters += 1;
            if iters >= MAX_SEARCH_ITERATIONS {
                break;
            }
            if best_g.get(&(cur.loc, cur.dir)).is_some_and(|&g| cur.g_cost > g) {
                continue;
            }

            for dir in Direction::CARDINALS {
                let (vx, vy) = dir.unit_vector();
                let next = cur.loc.translate(vx * 10, vy * 10);
                if next != goal && !avoid.allows(next, dir) {
                    continue;
                }
                let turn = match cur.dir {
                    Some(prev) if prev == dir => 0,
                    Some(prev) if prev == dir.reverse() => TURN_PENALTY * 2,
                    Some(_) => TURN_PENALTY,
                    None => 0,
                };
                let step = if cur.dir == Some(dir) && cur.loc == start {
                    COLLINEAR_EXTEND_COST
                } else {
                    STEP_COST
                };
                let cross = if avoid.is_crossing(next, dir) {
                    CROSSING_PENALTY
                } else {
                    0
                };
                let ng = cur.g_cost + step + turn + cross;
                let key = (next, Some(dir));
                if best_g.get(&key).is_none_or(|&prev| ng < prev) {
                    best_g.insert(key, ng);
                    parent.insert(key, (cur.loc, cur.dir));
                    let h = next.manhattan_distance(goal);
                    heap.push(SearchNode {
                        f_cost: ng + h,
                        g_cost: ng,
                        loc: next,
                        dir: Some(dir),
                    });
                }
            }
        }

        if let Some(mut cur_key) = found_state {
            let mut pts = vec![cur_key.0];
            while let Some(&prev) = parent.get(&cur_key) {
                pts.push(prev.0);
                cur_key = prev;
            }
            pts.reverse();
            pts
        } else {
            // Clean L-shaped fallback if search budget exhausted
            let mid = Location::new(goal.x, start.y);
            vec![start, mid, goal]
        }
    }
}

fn infer_dir(from: Location, to: Location) -> Option<Direction> {
    if from.y == to.y {
        if to.x > from.x {
            Some(Direction::East)
        } else if to.x < from.x {
            Some(Direction::West)
        } else {
            None
        }
    } else if from.x == to.x {
        if to.y < from.y {
            Some(Direction::North)
        } else if to.y > from.y {
            Some(Direction::South)
        } else {
            None
        }
    } else {
        None
    }
}

fn points_to_wires(pts: &[Location]) -> Vec<Wire> {
    let mut out = Vec::new();
    if pts.len() < 2 {
        return out;
    }
    let mut seg_start = pts[0];
    let mut seg_dir = infer_dir(pts[0], pts[1]);
    for i in 1..pts.len() - 1 {
        let next_dir = infer_dir(pts[i], pts[i + 1]);
        if next_dir != seg_dir {
            let w = Wire::new(seg_start, pts[i]);
            if !w.is_zero_length() {
                out.push(w);
            }
            seg_start = pts[i];
            seg_dir = next_dir;
        }
    }
    let last_w = Wire::new(seg_start, *pts.last().unwrap());
    if !last_w.is_zero_length() {
        out.push(last_w);
    }
    out
}
