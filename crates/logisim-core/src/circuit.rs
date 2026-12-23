use crate::component::{
    ComponentFactory, ComponentId, ComponentSpecialKind, PaintContext, Port, PortKind, ShapeCmd,
};
use crate::state::InstanceState;
use crate::wire::{repair_wires, Wire};
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, BitWidth, Bounds, Color,
    CircuitAppearanceKind, Direction, FontSpec, Location, StandardAttrs,
};
use logisim_draw::CircuitAppearance;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct ComponentInstance {
    pub id: ComponentId,
    pub factory: Arc<dyn ComponentFactory>,
    pub location: Location,
    pub attrs: AttributeSet,
    /// Optional explicit XML `lib` index/id recorded when loaded.
    pub library_hint: Option<String>,
}

impl ComponentInstance {
    pub fn new(
        id: ComponentId,
        factory: Arc<dyn ComponentFactory>,
        location: Location,
        mut attrs: AttributeSet,
    ) -> Self {
        factory.configure(&mut attrs, None);
        Self {
            id,
            factory,
            location,
            attrs,
            library_hint: None,
        }
    }

    pub fn ports(&self) -> Vec<Port> {
        self.factory
            .ports(&self.attrs)
            .into_iter()
            .map(|mut p| {
                p.location = p.location.translate(self.location.x, self.location.y);
                p
            })
            .collect()
    }

    pub fn bounds(&self) -> Bounds {
        self.factory
            .offset_bounds(&self.attrs)
            .translate(self.location.x, self.location.y)
    }

    pub fn label(&self) -> &str {
        self.attrs.get_str(StandardAttrs::LABEL, "")
    }
}

#[derive(Clone, Debug)]
pub struct CircuitAttributes;

impl CircuitAttributes {
    pub fn create_static_attrs(name: &str) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "circuit",
                "Circuit Name",
                AttributeKind::String,
                AttributeValue::String(name.to_string()),
            ),
            AttributeDef::new(
                "clabel",
                "Shared Label",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
            AttributeDef::new(
                "clabelup",
                "Shared Label Facing",
                AttributeKind::Direction,
                AttributeValue::Direction(Direction::East),
            ),
            AttributeDef::new(
                "clabelfont",
                "Shared Label Font",
                AttributeKind::Font,
                AttributeValue::Font(FontSpec::default_label_font()),
            ),
            AttributeDef::new(
                StandardAttrs::APPEARANCE,
                "Appearance",
                AttributeKind::Option(vec![
                    "classic".to_string(),
                    "logisim_evolution".to_string(),
                    "evolution".to_string(),
                    "custom".to_string(),
                ]),
                AttributeValue::Option("logisim_evolution".to_string()),
            ),
            AttributeDef::new(
                "circuitnamedboxfixedsize",
                "Fixed-Size Circuit Box",
                AttributeKind::Bool,
                AttributeValue::Bool(true),
            ),
            AttributeDef::new(
                "simulationFrequency",
                "Simulation Frequency",
                AttributeKind::Double,
                AttributeValue::Double(1.0),
            ),
            AttributeDef::new(
                "downloadFrequency",
                "Download Frequency",
                AttributeKind::Double,
                AttributeValue::Double(-1.0),
            ),
            AttributeDef::new(
                "downloadBoard",
                "Download Board",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
        ])
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardMappingEntry {
    pub key: String,
    pub attrs: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardMapData {
    pub board_name: String,
    pub mappings: Vec<BoardMappingEntry>,
}

#[derive(Clone, Debug)]
pub enum CircuitEvent {
    ComponentAdded(ComponentId),
    ComponentRemoved(ComponentId),
    ComponentReplaced(ComponentId, ComponentId),
    WiresChanged,
    Cleared,
}

/// Schematic circuit containing non-wire components, wires, static attributes, and appearance.
#[derive(Clone, Debug)]
pub struct Circuit {
    pub name: String,
    pub static_attrs: AttributeSet,
    pub components: Vec<ComponentInstance>,
    pub wires: Vec<Wire>,
    pub appearance: CircuitAppearance,
    pub board_map: Option<BoardMapData>,
    next_id: u64,
}

impl Circuit {
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        let static_attrs = CircuitAttributes::create_static_attrs(&name);
        Self {
            name,
            static_attrs,
            components: Vec::new(),
            wires: Vec::new(),
            appearance: CircuitAppearance::default(),
            board_map: None,
            next_id: 1,
        }
    }

    pub fn alloc_id(&mut self) -> ComponentId {
        let id = ComponentId(self.next_id);
        self.next_id += 1;
        id
    }

    pub fn add_component(
        &mut self,
        factory: Arc<dyn ComponentFactory>,
        location: Location,
        attrs: AttributeSet,
    ) -> ComponentId {
        let id = self.alloc_id();
        self.components
            .push(ComponentInstance::new(id, factory, location, attrs));
        id
    }

    pub fn add_component_with_hint(
        &mut self,
        factory: Arc<dyn ComponentFactory>,
        location: Location,
        attrs: AttributeSet,
        library_hint: Option<String>,
    ) -> ComponentId {
        let id = self.alloc_id();
        let mut comp = ComponentInstance::new(id, factory, location, attrs);
        comp.library_hint = library_hint;
        self.components.push(comp);
        id
    }

    pub fn remove_component(&mut self, id: ComponentId) -> Option<ComponentInstance> {
        let pos = self.components.iter().position(|c| c.id == id)?;
        Some(self.components.remove(pos))
    }

    pub fn get_component(&self, id: ComponentId) -> Option<&ComponentInstance> {
        self.components.iter().find(|c| c.id == id)
    }

    pub fn get_component_mut(&mut self, id: ComponentId) -> Option<&mut ComponentInstance> {
        self.components.iter_mut().find(|c| c.id == id)
    }

    pub fn add_wire(&mut self, w: Wire) {
        if !w.is_zero_length() {
            self.wires.push(w);
            self.repair_wires();
        }
    }

    pub fn add_wires_raw(&mut self, ws: impl IntoIterator<Item = Wire>) {
        for w in ws {
            if !w.is_zero_length() {
                self.wires.push(w);
            }
        }
        self.repair_wires();
    }

    pub fn remove_wire(&mut self, w: &Wire) -> bool {
        if let Some(pos) = self.wires.iter().position(|x| x.e0 == w.e0 && x.e1 == w.e1) {
            self.wires.remove(pos);
            true
        } else {
            false
        }
    }

    pub fn repair_wires(&mut self) {
        let mut port_pts = BTreeSet::new();
        for c in &self.components {
            for p in c.ports() {
                port_pts.insert(p.location);
            }
        }
        let raw = std::mem::take(&mut self.wires);
        self.wires = repair_wires(raw, &port_pts);
    }

    pub fn appearance_kind(&self) -> CircuitAppearanceKind {
        if self.appearance.is_custom {
            return CircuitAppearanceKind::Custom;
        }
        CircuitAppearanceKind::parse(
            self.static_attrs
                .get_str(StandardAttrs::APPEARANCE, "logisim_evolution"),
        )
        .unwrap_or(CircuitAppearanceKind::Evolution)
    }

    /// Returns all top-level Pin components sorted top-to-bottom, left-to-right.
    pub fn pins(&self) -> Vec<&ComponentInstance> {
        let mut pins: Vec<&ComponentInstance> = self
            .components
            .iter()
            .filter(|c| c.factory.special_kind() == ComponentSpecialKind::Pin)
            .collect();
        pins.sort_by(|a, b| a.location.cmp_vertical(b.location));
        pins
    }

    /// Computes canonical subcircuit pin offsets `(pin_offset_loc, pin_id, is_input, width, label)`.
    pub fn subcircuit_ports(&self, facing: Direction) -> Vec<(Location, ComponentId, bool, BitWidth, String)> {
        let pins = self.pins();
        if self.appearance.is_custom && !self.appearance.ports.is_empty() {
            let mut out = Vec::new();
            let ax = self.appearance.anchor.location.x;
            let ay = self.appearance.anchor.location.y;
            let base_dir = self.appearance.anchor.facing;
            for ap in &self.appearance.ports {
                if let Some(pin) = pins.iter().find(|p| p.location == ap.pin_location) {
                    let rel = Location::new(ap.location.x - ax, ap.location.y - ay)
                        .rotate(base_dir, facing, 0, 0);
                    let is_in = pin.attrs.get_str("type", "input") == "input";
                    let w = pin.attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
                    let lbl = pin.label().to_string();
                    out.push((rel, pin.id, is_in, w, lbl));
                }
            }
            if !out.is_empty() {
                return out;
            }
        }

        // Default Logisim-evolution appearance: inputs on West edge, outputs on East edge
        let mut inputs = Vec::new();
        let mut outputs = Vec::new();
        for p in pins {
            let is_in = p.attrs.get_str("type", "input") == "input";
            if is_in {
                inputs.push(p);
            } else {
                outputs.push(p);
            }
        }
        let rows = inputs.len().max(outputs.len()).max(1);
        let box_w = if self.static_attrs.get_bool("circuitnamedboxfixedsize", true) {
            200
        } else {
            140
        };
        let box_h = (rows as i32) * 20 + 40;
        let anchor_y = if !outputs.is_empty() { 30 } else { 30 };
        let anchor_x = box_w;
        let mut res = Vec::new();

        for (i, pin) in outputs.iter().enumerate() {
            let rel = Location::new(box_w - anchor_x, 30 + (i as i32) * 20 - anchor_y)
                .rotate(Direction::East, facing, 0, 0);
            let w = pin.attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
            res.push((rel, pin.id, false, w, pin.label().to_string()));
        }
        for (i, pin) in inputs.iter().enumerate() {
            let rel = Location::new(-anchor_x, 30 + (i as i32) * 20 - anchor_y)
                .rotate(Direction::East, facing, 0, 0);
            let w = pin.attrs.get_width(StandardAttrs::WIDTH, BitWidth::ONE);
            res.push((rel, pin.id, true, w, pin.label().to_string()));
        }
        let _ = box_h;
        res
    }

    pub fn subcircuit_bounds(&self, facing: Direction) -> Bounds {
        if self.appearance.is_custom && !self.appearance.objects.is_empty() {
            return self.appearance.offset_bounds(facing);
        }
        let pins = self.pins();
        let in_cnt = pins
            .iter()
            .filter(|p| p.attrs.get_str("type", "input") == "input")
            .count();
        let out_cnt = pins.len() - in_cnt;
        let rows = in_cnt.max(out_cnt).max(1) as i32;
        let box_w = if self.static_attrs.get_bool("circuitnamedboxfixedsize", true) {
            200
        } else {
            140
        };
        let box_h = rows * 20 + 40;
        Bounds::new(-box_w, -30, box_w, box_h).rotate(Direction::East, facing, 0, 0)
    }

    pub fn clear(&mut self) {
        self.components.clear();
        self.wires.clear();
    }

    pub fn clocks(&self) -> Vec<ComponentId> {
        self.components
            .iter()
            .filter(|c| c.factory.special_kind() == ComponentSpecialKind::Clock)
            .map(|c| c.id)
            .collect()
    }
}

/// Mutation snapshot for undo/redo of circuit edits.
#[derive(Clone, Debug)]
pub struct CircuitMutation {
    pub circuit_name: String,
    pub before_components: Vec<ComponentInstance>,
    pub before_wires: Vec<Wire>,
    pub after_components: Vec<ComponentInstance>,
    pub after_wires: Vec<Wire>,
}

/// Factory wrapping a subcircuit inside the same project (`name` = circuit name).
#[derive(Debug)]
pub struct SubcircuitFactory {
    pub circuit_name: String,
    pub ports_cache: Vec<Port>,
    pub bounds_cache: Bounds,
}

impl SubcircuitFactory {
    pub fn from_circuit(circ: &Circuit, facing: Direction) -> Self {
        let sub_ports = circ.subcircuit_ports(facing);
        let ports_cache = sub_ports
            .into_iter()
            .map(|(loc, _, is_in, w, lbl)| {
                Port::new(
                    loc,
                    if is_in { PortKind::Input } else { PortKind::Output },
                    w,
                )
                .with_tooltip(lbl)
            })
            .collect();
        let bounds_cache = circ.subcircuit_bounds(facing);
        Self {
            circuit_name: circ.name.clone(),
            ports_cache,
            bounds_cache,
        }
    }

    pub fn arc_from_circuit(circ: &Circuit) -> Arc<dyn ComponentFactory> {
        Arc::new(Self::from_circuit(circ, Direction::East))
    }
}

impl ComponentFactory for SubcircuitFactory {
    fn library_id(&self) -> &'static str {
        ""
    }

    fn name(&self) -> &'static str {
        // Note: callers identify subcircuits via `subcircuit_name()`
        "Subcircuit"
    }

    fn display_name(&self) -> String {
        self.circuit_name.clone()
    }

    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::Subcircuit
    }

    fn subcircuit_name(&self, _attrs: &AttributeSet) -> Option<String> {
        Some(self.circuit_name.clone())
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                StandardAttrs::FACING,
                "Facing",
                AttributeKind::Direction,
                AttributeValue::Direction(Direction::East),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL,
                "Label",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL_LOC,
                "Label Location",
                AttributeKind::Option(vec![
                    "north".to_string(),
                    "south".to_string(),
                    "east".to_string(),
                    "west".to_string(),
                    "center".to_string(),
                ]),
                AttributeValue::Option("north".to_string()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL_FONT,
                "Label Font",
                AttributeKind::Font,
                AttributeValue::Font(FontSpec::default_label_font()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL_VISIBILITY,
                "Label Visible",
                AttributeKind::Bool,
                AttributeValue::Bool(true),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        self.bounds_cache.rotate(Direction::East, facing, 0, 0)
    }

    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let facing = attrs.get_direction(StandardAttrs::FACING, Direction::East);
        self.ports_cache
            .iter()
            .cloned()
            .map(|mut p| {
                p.location = p.location.rotate(Direction::East, facing, 0, 0);
                p
            })
            .collect()
    }

    fn propagate(&self, _state: &mut InstanceState<'_>) {
        // Subcircuit signal forwarding is handled directly by Propagator / CircuitState
    }

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let b = self.offset_bounds(ctx.attrs);
        let x = ctx.location.x as f32 + b.x as f32;
        let y = ctx.location.y as f32 + b.y as f32;
        let w = b.width as f32;
        let h = b.height as f32;
        cmds.push(ShapeCmd::Rect {
            x,
            y,
            w,
            h,
            fill: Some(if ctx.stroke_color.g > 128 {
                Color::rgb(34, 43, 53)
            } else {
                Color::rgb(245, 245, 250)
            }),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 0.0,
        });
        for port in self.ports(ctx.attrs) {
            let px = ctx.location.x as f32 + port.location.x as f32;
            let py = ctx.location.y as f32 + port.location.y as f32;
            if port.tooltip.is_empty() || (px != x && px != x + w) || py >= y + h - 20.0 {
                continue;
            }
            let left = px == x;
            cmds.push(ShapeCmd::Text {
                x: px + if left { 8.0 } else { -8.0 },
                y: py,
                text: port.tooltip.chars().take((w / 14.0) as usize).collect(),
                font: FontSpec::new("SansSerif", logisim_data::FontStyle::Plain, 11),
                color: ctx.stroke_color,
                h_align: if left { -1 } else { 1 },
                v_align: 0,
            });
        }
        cmds.push(ShapeCmd::Rect {
            x,
            y: y + h - 20.0,
            w,
            h: 20.0,
            fill: Some(Color::rgb(60, 65, 80)),
            stroke: None,
            radius: 0.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + w / 2.0,
            y: y + h - 10.0,
            text: self.circuit_name.clone(),
            font: FontSpec::new("SansSerif", logisim_data::FontStyle::Bold, 12),
            color: Color::WHITE,
            h_align: 0,
            v_align: 0,
        });
    }
}

/// Assigns canonical display/CLI pin labels (top-down, left-right, with fallback `a..h`/`x..t`).
pub fn assign_pin_labels(circuit: &Circuit) -> BTreeMap<ComponentId, String> {
    let pins = circuit.pins();
    let mut map = BTreeMap::new();
    let mut used = HashMap::<String, usize>::new();
    let in_defaults = ["a", "b", "c", "d", "e", "f", "g", "h"];
    let out_defaults = ["x", "y", "z", "u", "v", "w", "s", "t"];
    let mut in_idx = 0usize;
    let mut out_idx = 0usize;

    for pin in pins {
        let raw = pin.label().trim();
        let mut base = if !raw.is_empty() {
            raw.to_string()
        } else if pin.attrs.get_str("type", "input") == "input" {
            let s = if in_idx < in_defaults.len() {
                in_defaults[in_idx].to_string()
            } else {
                format!("in{in_idx}")
            };
            in_idx += 1;
            s
        } else {
            let s = if out_idx < out_defaults.len() {
                out_defaults[out_idx].to_string()
            } else {
                format!("out{out_idx}")
            };
            out_idx += 1;
            s
        };
        let count = used.entry(base.clone()).or_insert(0);
        if *count > 0 {
            base = format!("{base}_{}", *count);
        }
        *count += 1;
        map.insert(pin.id, base);
    }
    map
}
