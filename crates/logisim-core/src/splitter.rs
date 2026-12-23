use crate::component::{
    ComponentFactory, ComponentSpecialKind, PaintContext, Port, PortKind, ShapeCmd,
};
use crate::state::InstanceState;
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, BitWidth, Bounds, Direction,
    Location, StandardAttrs,
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitterAppearance {
    Left,
    Right,
    Center,
    Legacy,
}

impl SplitterAppearance {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Center => "center",
            Self::Legacy => "legacy",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim() {
            "right" => Self::Right,
            "center" => Self::Center,
            "legacy" => Self::Legacy,
            _ => Self::Left,
        }
    }
}

/// Geometry parameters matching `com.cburch.logisim.circuit.SplitterParameters`.
#[derive(Clone, Copy, Debug)]
pub struct SplitterParameters {
    pub dx_end0: i32,
    pub dy_end0: i32,
    pub dx_end: i32,
    pub dy_end: i32,
    pub dx_end_spine: i32,
    pub dy_end_spine: i32,
    pub dx_spine0: i32,
    pub dy_spine0: i32,
    pub dx_spine1: i32,
    pub dy_spine1: i32,
    pub text_horiz_align: i8,
    pub text_vert_align: i8,
}

impl SplitterParameters {
    pub fn compute(attrs: &AttributeSet) -> Self {
        let appear = SplitterAppearance::parse(attrs.get_str("appear", "left"));
        let fanout = attrs.get_int("fanout", 2).max(1);
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        let spacing = attrs.get_int("spacing", 1).clamp(1, 9);

        let justify = match appear {
            SplitterAppearance::Center | SplitterAppearance::Legacy => 0,
            SplitterAppearance::Right => 1,
            SplitterAppearance::Left => -1,
        };
        let width = 20;
        let gap = spacing * 10;
        let offs = 6;

        if facing == Direction::North || facing == Direction::South {
            let m = if facing == Direction::North { 1 } else { -1 };
            let dx_end0 = if justify == 0 {
                gap * ((fanout + 1) / 2 - 1)
            } else if m * justify < 0 {
                -10
            } else {
                10 + gap * (fanout - 1)
            };
            Self {
                dx_end0,
                dy_end0: -m * width,
                dx_end: -gap,
                dy_end: 0,
                dx_end_spine: 0,
                dy_end_spine: m * (width - offs),
                dx_spine0: m * justify * (10 + gap * (fanout - 1) - 1),
                dy_spine0: -m * offs,
                dx_spine1: m * justify * offs,
                dy_spine1: -m * offs,
                text_horiz_align: if m > 0 { 1 } else { -1 },
                text_vert_align: 0,
            }
        } else {
            let m = if facing == Direction::West { -1 } else { 1 };
            let dy_end0 = if justify == 0 {
                -gap * (fanout / 2)
            } else if m * justify > 0 {
                10
            } else {
                -(10 + gap * (fanout - 1))
            };
            Self {
                dx_end0: m * width,
                dy_end0,
                dx_end: 0,
                dy_end: gap,
                dx_end_spine: -m * (width - offs),
                dy_end_spine: 0,
                dx_spine0: m * offs,
                dy_spine0: m * justify * (10 + gap * (fanout - 1) - 1),
                dx_spine1: m * offs,
                dy_spine1: m * justify * offs,
                text_horiz_align: if m > 0 { -1 } else { 1 },
                text_vert_align: if m * justify < 0 { -1 } else { 0 },
            }
        }
    }

    pub fn end_location(&self, index: usize) -> Location {
        if index == 0 {
            Location::ORIGIN
        } else {
            let k = (index - 1) as i32;
            Location::new(self.dx_end0 + k * self.dx_end, self.dy_end0 + k * self.dy_end)
        }
    }
}

/// Bit-thread mapping computed for a configured `Splitter`.
#[derive(Clone, Debug)]
pub struct SplitterBitMap {
    pub incoming: u8,
    pub fanout: u8,
    /// `bit_end[bit]`: `0` if unconnected (`none`), `1..=fanout` for split end index.
    pub bit_end: Vec<u8>,
    /// `bit_thread[bit]`: local bit index inside split end `bit_end[bit]`.
    pub bit_thread: Vec<u8>,
    /// Width of each end `0..=fanout` (`end_width[0] == incoming`).
    pub end_width: Vec<u8>,
}

impl SplitterBitMap {
    pub fn from_attrs(attrs: &AttributeSet) -> Self {
        let incoming = attrs
            .get_width("incoming", BitWidth::create(2))
            .width()
            .clamp(1, 64);
        let fanout = attrs.get_int("fanout", 2).clamp(1, 64) as u8;
        let mut bit_end = Vec::with_capacity(incoming as usize);
        let mut end_width = vec![0u8; fanout as usize + 1];
        end_width[0] = incoming;
        let mut bit_thread = vec![0u8; incoming as usize];

        for i in 0..incoming as usize {
            let attr_name = format!("bit{i}");
            let default_end = ((i % fanout as usize) + 1) as u8;
            let assigned = match attrs.get(&attr_name) {
                Some(AttributeValue::Option(s)) => {
                    if s == "none" {
                        0
                    } else {
                        s.parse::<u8>().unwrap_or(default_end).min(fanout)
                    }
                }
                Some(AttributeValue::Int(v)) => (*v).clamp(0, fanout as i32) as u8,
                _ => default_end,
            };
            bit_end.push(assigned);
            if assigned > 0 {
                let pos = end_width[assigned as usize];
                bit_thread[i] = pos;
                end_width[assigned as usize] = pos + 1;
            }
        }

        Self {
            incoming,
            fanout,
            bit_end,
            bit_thread,
            end_width,
        }
    }
}

#[derive(Debug)]
pub struct SplitterFactory;

impl SplitterFactory {
    pub fn arc() -> Arc<dyn ComponentFactory> {
        Arc::new(Self)
    }
}

impl ComponentFactory for SplitterFactory {
    fn library_id(&self) -> &'static str {
        "Wiring"
    }

    fn name(&self) -> &'static str {
        "Splitter"
    }

    fn display_name(&self) -> String {
        "Splitter".to_string()
    }

    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::Splitter
    }

    fn default_attributes(&self) -> AttributeSet {
        let fanout = 2;
        let incoming = 2;
        let mut defs = vec![
            AttributeDef::new(
                StandardAttrs::FACING,
                "Facing",
                AttributeKind::Direction,
                AttributeValue::Direction(Direction::East),
            ),
            AttributeDef::new(
                "fanout",
                "Fan Out",
                AttributeKind::IntRange { min: 1, max: 64 },
                AttributeValue::Int(fanout),
            ),
            AttributeDef::new(
                "incoming",
                "Bit Width In",
                AttributeKind::BitWidth { min: 1, max: 64 },
                AttributeValue::BitWidth(BitWidth::create(incoming)),
            ),
            AttributeDef::new(
                "appear",
                "Appearance",
                AttributeKind::Option(vec![
                    "left".to_string(),
                    "right".to_string(),
                    "center".to_string(),
                    "legacy".to_string(),
                ]),
                AttributeValue::Option("left".to_string()),
            ),
            AttributeDef::new(
                "spacing",
                "Spacing",
                AttributeKind::IntRange { min: 1, max: 9 },
                AttributeValue::Int(1),
            ),
        ];
        add_bit_defs(&mut defs, incoming, fanout);
        AttributeSet::new(defs)
    }

    fn configure(&self, attrs: &mut AttributeSet, changed: Option<&str>) {
        let fanout = attrs.get_int("fanout", 2).clamp(1, 64) as u8;
        let incoming = attrs
            .get_width("incoming", BitWidth::create(2))
            .width()
            .clamp(1, 64);

        let mut opts = Vec::with_capacity(fanout as usize + 1);
        opts.push("none".to_string());
        for f in 1..=fanout {
            opts.push(f.to_string());
        }

        for i in 0..incoming as usize {
            let name = format!("bit{i}");
            let default_val = (((i % fanout as usize) + 1) as u8).to_string();
            let def = AttributeDef::new(
                name.clone(),
                format!("Bit {i}"),
                AttributeKind::Option(opts.clone()),
                AttributeValue::Option(default_val.clone()),
            );
            attrs.upsert_def(def);
            if changed == Some("fanout") {
                if let Some(AttributeValue::Option(cur)) = attrs.get(&name).cloned() {
                    if cur != "none" {
                        if let Ok(v) = cur.parse::<u8>() {
                            if v > fanout {
                                attrs.set(name, AttributeValue::Option(fanout.to_string()));
                            }
                        }
                    }
                }
            }
        }
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let params = SplitterParameters::compute(attrs);
        let fanout = attrs.get_int("fanout", 2).clamp(1, 64) as usize;
        let mut b = Bounds::from_location(Location::ORIGIN);
        for i in 1..=fanout {
            b = b.add_location(params.end_location(i));
        }
        b.add_location(Location::new(params.dx_spine0, params.dy_spine0))
            .expand(4)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let params = SplitterParameters::compute(attrs);
        let map = SplitterBitMap::from_attrs(attrs);
        let mut ports = Vec::with_capacity(map.fanout as usize + 1);
        for i in 0..=map.fanout as usize {
            let loc = params.end_location(i);
            let w = map.end_width[i];
            ports.push(Port::new(loc, PortKind::InOut, BitWidth::create(w)));
        }
        ports
    }

    fn propagate(&self, _state: &mut InstanceState<'_>) {
        // Zero-delay routing handled by CircuitWires
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let params = SplitterParameters::compute(ctx.attrs);
        let map = SplitterBitMap::from_attrs(ctx.attrs);
        let x = ctx.location.x as f32;
        let y = ctx.location.y as f32;

        // Spine bar
        cmds.push(ShapeCmd::Line {
            x0: x + params.dx_spine0 as f32,
            y0: y + params.dy_spine0 as f32,
            x1: x + params.dx_spine1 as f32,
            y1: y + params.dy_spine1 as f32,
            width: 3.0,
            color: ctx.stroke_color,
        });
        // Trunk from origin (0,0) to spine1
        cmds.push(ShapeCmd::Line {
            x0: x,
            y0: y,
            x1: x + params.dx_spine1 as f32,
            y1: y + params.dy_spine1 as f32,
            width: 3.0,
            color: ctx.stroke_color,
        });

        for i in 1..=map.fanout as usize {
            let ep = params.end_location(i);
            let ex = x + ep.x as f32;
            let ey = y + ep.y as f32;
            cmds.push(ShapeCmd::Line {
                x0: ex + params.dx_end_spine as f32,
                y0: ey + params.dy_end_spine as f32,
                x1: ex,
                y1: ey,
                width: 2.0,
                color: ctx.stroke_color,
            });
        }
    }
}

fn add_bit_defs(defs: &mut Vec<AttributeDef>, incoming: u8, fanout: i32) {
    let mut opts = Vec::with_capacity(fanout as usize + 1);
    opts.push("none".to_string());
    for f in 1..=fanout {
        opts.push(f.to_string());
    }
    for i in 0..incoming as usize {
        let def_end = ((i % fanout as usize) + 1).to_string();
        defs.push(AttributeDef::new(
            format!("bit{i}"),
            format!("Bit {i}"),
            AttributeKind::Option(opts.clone()),
            AttributeValue::Option(def_end),
        ));
    }
}
