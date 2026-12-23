use crate::shapes::CanvasObject;
use logisim_data::{Bounds, Direction, Location};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppearancePort {
    pub location: Location,
    pub is_input: bool,
    pub pin_location: Location,
}

impl AppearancePort {
    pub const INPUT_RADIUS: i32 = 4;
    pub const OUTPUT_RADIUS: i32 = 5;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppearanceAnchor {
    pub location: Location,
    pub facing: Direction,
}

impl Default for AppearanceAnchor {
    fn default() -> Self {
        Self {
            location: Location::ORIGIN,
            facing: Direction::East,
        }
    }
}

/// Custom or default vector appearance of a subcircuit (`CircuitAppearance`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CircuitAppearance {
    pub objects: Vec<CanvasObject>,
    pub ports: Vec<AppearancePort>,
    pub anchor: AppearanceAnchor,
    pub is_custom: bool,
}

impl CircuitAppearance {
    pub fn offset_bounds(&self, facing: Direction) -> Bounds {
        let mut b = Bounds::EMPTY;
        for obj in &self.objects {
            b = b.add(obj.bounds());
        }
        for p in &self.ports {
            b = b.add_location(p.location);
        }
        if b == Bounds::EMPTY {
            b = Bounds::new(0, 0, 200, 40);
        }
        let ax = self.anchor.location.x;
        let ay = self.anchor.location.y;
        let shifted = b.translate(-ax, -ay);
        shifted.rotate(self.anchor.facing, facing, 0, 0)
    }

    pub fn translate_all(&mut self, dx: i32, dy: i32) {
        for obj in &mut self.objects {
            obj.translate(dx, dy);
        }
        for port in &mut self.ports {
            port.location = port.location.translate(dx, dy);
        }
        self.anchor.location = self.anchor.location.translate(dx, dy);
    }
}
