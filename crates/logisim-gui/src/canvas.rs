use crate::render::{
    color_to_argb, pack_rgba, paint_visible_circuit_scene, paint_crosshair, paint_ghost,
    paint_grid_in_rect, paint_marquee, paint_poke_tooltip, paint_port_reticle, paint_rulers,
    paint_sheet_frame, paint_sheet_title_block, paint_wire_preview, PaintScene, ViewTransform,
};
use logisim_core::component::ComponentFactory;
use logisim_core::move_connect::{AvoidanceMap, KeepConnectedMove};
use logisim_core::project::Project;
use logisim_core::state::StateId;
use logisim_core::{Circuit, ComponentId, Wire};
use logisim_data::prefs::AppPreferences;
use logisim_data::{AttributeSet, AttributeValue, Direction, Location, StandardAttrs};
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MouseBtn {
    Primary = 0,
    Secondary = 1,
    Middle = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CanvasKey {
    Escape = 0,
    KeyR = 1,
    Delete = 2,
    ArrowLeft = 3,
    ArrowRight = 4,
    ArrowUp = 5,
    ArrowDown = 6,
    Char = 7,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CanvasCursor {
    Arrow = 0,
    Cross = 1,
    PointingHand = 2,
    ClosedHand = 3,
    IBeam = 4,
}

#[derive(Clone, Debug)]
pub enum ActiveTool {
    Poke,
    Edit,
    Wiring,
    Text,
    AddComponent {
        factory: Arc<dyn ComponentFactory>,
        attrs: AttributeSet,
    },
}

impl PartialEq for ActiveTool {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Poke, Self::Poke)
            | (Self::Edit, Self::Edit)
            | (Self::Wiring, Self::Wiring)
            | (Self::Text, Self::Text) => true,
            (
                Self::AddComponent { factory: a, .. },
                Self::AddComponent { factory: b, .. },
            ) => a.library_id() == b.library_id() && a.name() == b.name(),
            _ => false,
        }
    }
}

struct DragPreview {
    circuit: Circuit,
    revision: u64,
    selection: Vec<u64>,
    occupancy: Option<AvoidanceMap>,
}

pub struct CanvasState {
    pub view: ViewTransform,
    pub viewport_w: f32,
    pub viewport_h: f32,
    pub tool: ActiveTool,
    pub selected_comps: Vec<u64>,
    pub selected_wires: Vec<Wire>,
    pub wire_anchor: Option<Location>,
    pub show_grid: bool,
    pub show_rulers: bool,
    pub show_sheet_frame: bool,
    pub show_crosshair: bool,
    pub edit_wiring: bool,
    pub drag_start_world: Option<Location>,
    pub dragging_selection: bool,
    drag_offset: Location,
    drag_preview: Option<DragPreview>,
    pub box_select_start: Option<(f32, f32)>,
    pub hover_screen: Option<(f32, f32)>,
    pub hover_world: Option<Location>,
    pub hovered_pin: Option<Location>,
    pub focused_kbd_comp: Option<u64>,
    pub shift_down: bool,
    primary_down: bool,
    press_screen: Option<(f32, f32)>,
    last_pointer: Option<(f32, f32)>,
    moved_since_press: bool,
    middle_panning: bool,
    secondary_panning: bool,
    suppress_secondary_pan: bool,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            view: ViewTransform::default(),
            viewport_w: 1000.0,
            viewport_h: 720.0,
            tool: ActiveTool::Edit,
            selected_comps: Vec::new(),
            selected_wires: Vec::new(),
            wire_anchor: None,
            edit_wiring: false,
            drag_start_world: None,
            dragging_selection: false,
            drag_offset: Location::ORIGIN,
            drag_preview: None,
            box_select_start: None,
            hover_screen: None,
            hover_world: None,
            hovered_pin: None,
            focused_kbd_comp: None,
            shift_down: false,
            show_grid: true,
            show_rulers: false,
            show_sheet_frame: false,
            show_crosshair: false,
            primary_down: false,
            press_screen: None,
            last_pointer: None,
            moved_since_press: false,
            middle_panning: false,
            secondary_panning: false,
            suppress_secondary_pan: false,
        }
    }
}

impl CanvasState {
    pub fn set_viewport(&mut self, w: f32, h: f32) {
        if w > 1.0 && h > 1.0 {
            self.viewport_w = w;
            self.viewport_h = h;
        }
    }

    pub fn tool_kind_str(&self) -> &'static str {
        match &self.tool {
            ActiveTool::Poke => "poke",
            ActiveTool::Edit => "edit",
            ActiveTool::Wiring => "wire",
            ActiveTool::Text => "text",
            ActiveTool::AddComponent { .. } => "add",
        }
    }

    pub fn active_tool_id(&self) -> (&'static str, &'static str) {
        match &self.tool {
            ActiveTool::AddComponent { factory, .. } => (factory.library_id(), factory.name()),
            _ => ("", ""),
        }
    }

    pub fn cursor_shape(&self) -> CanvasCursor {
        if self.middle_panning || self.secondary_panning {
            return CanvasCursor::ClosedHand;
        }
        if self.edit_wiring || matches!(self.tool, ActiveTool::Wiring | ActiveTool::AddComponent { .. }) {
            return CanvasCursor::Cross;
        }
        match self.tool {
            ActiveTool::Poke => CanvasCursor::PointingHand,
            ActiveTool::Text => CanvasCursor::IBeam,
            ActiveTool::Edit => {
                if self.hovered_pin.is_some() {
                    CanvasCursor::Cross
                } else {
                    CanvasCursor::Arrow
                }
            }
            ActiveTool::AddComponent { .. } | ActiveTool::Wiring => CanvasCursor::Cross,
        }
    }

    fn update_hover(&mut self, sx: f32, sy: f32, project: &Project) {
        self.hover_screen = Some((sx, sy));
        self.hovered_pin = if matches!(self.tool, ActiveTool::Edit | ActiveTool::Wiring) {
            self.nearest_pin_or_endpoint(project, sx, sy, 9.0)
        } else {
            None
        };
        self.hover_world = Some(self.hovered_pin.unwrap_or_else(|| self.view.snap_world(sx, sy)));
    }

    pub fn hover_leave(&mut self) {
        self.hover_screen = None;
        self.hover_world = None;
        self.hovered_pin = None;
    }

    pub fn zoom_by(&mut self, factor: f32, anchor_x: f32, anchor_y: f32, project: &Project) -> bool {
        if (factor - 1.0).abs() <= 1e-4 {
            return false;
        }
        let old_z = self.view.zoom;
        let new_z = (old_z * factor).clamp(0.05, 10.0);
        if (new_z - old_z).abs() <= 1e-4 {
            return false;
        }
        let (wx, wy) = self.view.screen_to_world(anchor_x, anchor_y);
        self.view.zoom = new_z;
        self.view.origin_x = anchor_x - wx * new_z;
        self.view.origin_y = anchor_y - wy * new_z;
        self.update_hover(anchor_x, anchor_y, project);
        true
    }

    pub fn wheel(&mut self, sx: f32, sy: f32, delta_y: f32, project: &Project) -> bool {
        if delta_y.abs() <= 0.01 {
            return false;
        }
        let factor = (1.0 + delta_y * 0.0018).clamp(0.75, 1.35);
        self.zoom_by(factor, sx, sy, project)
    }

    pub fn zoom_in(&mut self, project: &Project) {
        let ax = self.viewport_w * 0.5;
        let ay = self.viewport_h * 0.5;
        self.zoom_by(1.2, ax, ay, project);
    }

    pub fn zoom_out(&mut self, project: &Project) {
        let ax = self.viewport_w * 0.5;
        let ay = self.viewport_h * 0.5;
        self.zoom_by(1.0 / 1.2, ax, ay, project);
    }

    pub fn set_zoom_percent(&mut self, pct: i32, project: &Project) {
        let target = (pct as f32 / 100.0).clamp(0.05, 10.0);
        if self.view.zoom <= 0.001 {
            return;
        }
        let factor = target / self.view.zoom;
        let ax = self.viewport_w * 0.5;
        let ay = self.viewport_h * 0.5;
        self.zoom_by(factor, ax, ay, project);
    }

    pub fn zoom_reset(&mut self, project: &Project) {
        self.view.zoom = 1.0;
        if let Some((min_x, min_y, max_x, max_y)) = Self::circuit_content_bounds(project) {
            let left_gutter = if self.show_rulers { 36.0 } else { 0.0 };
            let top_gutter = if self.show_rulers { 20.0 } else { 0.0 };
            let center_x = left_gutter + (self.viewport_w - left_gutter) * 0.5;
            let center_y = top_gutter + (self.viewport_h - top_gutter) * 0.5;
            self.view.origin_x = center_x - (min_x + max_x) * 0.5;
            self.view.origin_y = center_y - (min_y + max_y) * 0.5;
        } else {
            self.view = ViewTransform::default();
        }
    }

    pub fn pointer_press(
        &mut self,
        sx: f32,
        sy: f32,
        btn: MouseBtn,
        shift: bool,
        project: &mut Project,
    ) -> bool {
        self.shift_down = shift;
        self.update_hover(sx, sy, project);
        self.last_pointer = Some((sx, sy));

        if btn == MouseBtn::Secondary {
            if matches!(self.tool, ActiveTool::AddComponent { .. } | ActiveTool::Text) {
                self.tool = ActiveTool::Edit;
                self.suppress_secondary_pan = true;
                self.secondary_panning = false;
                return true;
            }
            if self.edit_wiring {
                self.wire_anchor = None;
                self.edit_wiring = false;
                self.suppress_secondary_pan = true;
                self.secondary_panning = false;
                return true;
            }
            if matches!(self.tool, ActiveTool::Wiring) {
                if self.wire_anchor.take().is_none() {
                    self.tool = ActiveTool::Edit;
                }
                self.suppress_secondary_pan = true;
                self.secondary_panning = false;
                return true;
            }
            self.suppress_secondary_pan = false;
            self.secondary_panning = true;
            return true;
        }

        if btn == MouseBtn::Middle {
            self.middle_panning = true;
            return true;
        }

        self.cancel_selection_drag();
        // Primary press
        self.primary_down = true;
        self.press_screen = Some((sx, sy));
        self.moved_since_press = false;

        match &self.tool.clone() {
            ActiveTool::Poke => {
                self.poke_at(sx, sy, project);
            }
            ActiveTool::Edit => {
                if let Some(pin_loc) = self.nearest_pin_or_endpoint(project, sx, sy, 7.0) {
                    self.wire_anchor = Some(pin_loc);
                    self.edit_wiring = true;
                    self.dragging_selection = false;
                    self.box_select_start = None;
                } else {
                    let snapped = self.view.snap_world(sx, sy);
                    self.drag_start_world = Some(snapped);
                    let (wx, wy) = self.view.screen_to_world(sx, sy);
                    let pt = Location::new(wx.round() as i32, wy.round() as i32);
                    let cname = project.current_circuit.clone();
                    if let Some(circ) = project.file.circuits.get(&cname) {
                        if let Some(comp) = circ.components.iter().rev().find(|c| c.bounds().contains(pt)) {
                            if !self.selected_comps.contains(&comp.id.0) {
                                self.selected_comps = vec![comp.id.0];
                                self.selected_wires.clear();
                            }
                            self.dragging_selection = true;
                            self.box_select_start = None;
                        } else if let Some(wire) = circ.wires.iter().find(|w| wire_near_point(w, pt, 5)) {
                            self.selected_wires = vec![*wire];
                            self.selected_comps.clear();
                            self.dragging_selection = false;
                            self.box_select_start = None;
                        } else {
                            self.selected_comps.clear();
                            self.selected_wires.clear();
                            self.box_select_start = Some((sx, sy));
                            self.dragging_selection = true;
                        }
                    }
                }
            }
            ActiveTool::Wiring => {
                // Keep anchor from click-to-click mode if already waiting for second click; otherwise anchor at press origin.
                if self.wire_anchor.is_none() {
                    self.wire_anchor = Some(self.snap_wire_point(project, sx, sy));
                }
            }
            ActiveTool::Text => {
                if let Some(loc) = self.hover_world {
                    if let Some(text_f) = project.registry.get(Some("Base"), "Text") {
                        let mut attrs = text_f.default_attributes();
                        attrs.set("text", AttributeValue::String("Label".to_string()));
                        let cname = project.current_circuit.clone();
                        project.apply_edit(&cname, |circ| {
                            let id = circ.add_component(text_f, loc, attrs);
                            self.selected_comps = vec![id.0];
                            self.selected_wires.clear();
                        });
                        self.tool = ActiveTool::Edit;
                    }
                }
            }
            ActiveTool::AddComponent { factory, attrs } => {
                if let Some(loc) = self.hover_world {
                    let f = factory.clone();
                    let a = attrs.clone();
                    let cname = project.current_circuit.clone();
                    if f.subcircuit_name(&a).is_some_and(|target|
                        !project.file.circuits.contains_key(&target) || project.file.would_create_cycle(&cname, &target)) {
                        self.tool = ActiveTool::Edit;
                        return true;
                    }
                    project.apply_edit(&cname, |circ| {
                        let id = circ.add_component(f, loc, a);
                        self.selected_comps = vec![id.0];
                        self.selected_wires.clear();
                    });
                }
            }
        }
        true
    }

    pub fn pointer_move(
        &mut self,
        sx: f32,
        sy: f32,
        shift: bool,
        project: &mut Project,
        keep_connected: bool,
    ) -> bool {
        self.shift_down = shift;
        if let Some((lx, ly)) = self.last_pointer {
            let dx_scr = sx - lx;
            let dy_scr = sy - ly;
            if self.middle_panning || (self.secondary_panning && !self.suppress_secondary_pan) {
                self.view.origin_x += dx_scr;
                self.view.origin_y += dy_scr;
            }
        }
        self.last_pointer = Some((sx, sy));
        self.update_hover(sx, sy, project);

        if self.primary_down {
            if let Some((px, py)) = self.press_screen {
                let d2 = (sx - px) * (sx - px) + (sy - py) * (sy - py);
                if d2 > 16.0 {
                    self.moved_since_press = true;
                }
            }
            if matches!(self.tool, ActiveTool::Edit)
                && !self.edit_wiring
                && self.dragging_selection
                && !self.selected_comps.is_empty()
                && self.moved_since_press
            {
                if let Some(offset) = self.selection_offset(sx, sy) {
                    if offset != self.drag_offset {
                        self.drag_offset = offset;
                        if let Some(source) = project.file.circuits.get(&project.current_circuit) {
                            let mut preview = self.drag_preview.take()
                                .filter(|p| p.revision == project.revision
                                    && p.circuit.name == source.name && p.selection == self.selected_comps)
                                .unwrap_or_else(|| DragPreview {
                                    circuit: source.clone(),
                                    revision: project.revision,
                                    selection: self.selected_comps.clone(),
                                    occupancy: None,
                                });
                            // Restore from the original on every move. Attributes never change
                            // during a drag, and apply_edit repairs all wires on release.
                            preview.circuit.wires.clone_from(&source.wires);
                            for (c, original) in preview.circuit.components.iter_mut().zip(&source.components) {
                                c.location = original.location;
                            }
                            self.translate_selection(&mut preview.circuit, offset.x, offset.y, keep_connected, &mut preview.occupancy);
                            self.drag_preview = Some(preview);
                        }
                    }
                }
            }
        }
        true
    }

    pub fn pointer_release(
        &mut self,
        sx: f32,
        sy: f32,
        btn: MouseBtn,
        shift: bool,
        project: &mut Project,
        keep_connected: bool,
    ) -> bool {
        self.shift_down = shift;
        self.update_hover(sx, sy, project);

        if btn == MouseBtn::Middle {
            self.middle_panning = false;
            return true;
        }
        if btn == MouseBtn::Secondary {
            self.secondary_panning = false;
            self.suppress_secondary_pan = false;
            return true;
        }
        if btn != MouseBtn::Primary {
            return false;
        }

        self.primary_down = false;
        let was_drag = self.moved_since_press;
        self.moved_since_press = false;
        self.press_screen = None;

        if self.edit_wiring {
            let end_loc = self.hover_world.unwrap_or_else(|| self.snap_wire_point(project, sx, sy));
            if let Some(anchor) = self.wire_anchor.take() {
                if was_drag && anchor != end_loc {
                    self.commit_wire(project, anchor, end_loc, shift);
                }
            }
            self.edit_wiring = false;
            return true;
        }

        match self.tool {
            ActiveTool::Edit => {
                if self.dragging_selection && self.box_select_start.is_some() && was_drag {
                    if let Some((ax, ay)) = self.box_select_start {
                        let (wax, way) = self.view.screen_to_world(ax, ay);
                        let (wbx, wby) = self.view.screen_to_world(sx, sy);
                        let min_x = wax.min(wbx) as i32;
                        let max_x = wax.max(wbx) as i32;
                        let min_y = way.min(wby) as i32;
                        let max_y = way.max(wby) as i32;
                        if let Some(circ) = project.file.circuits.get(&project.current_circuit) {
                            self.selected_comps = circ
                                .components
                                .iter()
                                .filter(|c| {
                                    let cb = c.bounds();
                                    cb.x >= min_x
                                        && cb.x + cb.width <= max_x
                                        && cb.y >= min_y
                                        && cb.y + cb.height <= max_y
                                })
                                .map(|c| c.id.0)
                                .collect();
                        }
                    }
                }
                if was_drag && self.dragging_selection && self.box_select_start.is_none() {
                    if let Some(offset) = self.selection_offset(sx, sy) {
                        if offset != Location::ORIGIN {
                            self.move_selection_by(project, offset.x, offset.y, keep_connected);
                        }
                    }
                }
                self.cancel_selection_drag();
            }
            ActiveTool::Wiring => {
                let end_loc = self.hover_world.unwrap_or_else(|| self.snap_wire_point(project, sx, sy));
                if let Some(anchor) = self.wire_anchor {
                    if was_drag {
                        self.wire_anchor = None;
                        if anchor != end_loc {
                            self.commit_wire(project, anchor, end_loc, shift);
                        }
                    } else if anchor != end_loc {
                        // Click-to-click completion on second click
                        self.wire_anchor = None;
                        self.commit_wire(project, anchor, end_loc, shift);
                    }
                }
            }
            _ => {}
        }
        true
    }

    pub fn key_press(&mut self, key: CanvasKey, text: &str, project: &mut Project, keep_connected: bool) -> bool {
        match key {
            CanvasKey::Escape => {
                if self.dragging_selection {
                    self.cancel_selection_drag();
                    return true;
                }
                if matches!(self.tool, ActiveTool::AddComponent { .. } | ActiveTool::Text) {
                    self.tool = ActiveTool::Edit;
                    return true;
                }
                if self.edit_wiring {
                    self.wire_anchor = None;
                    self.edit_wiring = false;
                    return true;
                }
                if matches!(self.tool, ActiveTool::Wiring) {
                    if self.wire_anchor.take().is_none() {
                        self.tool = ActiveTool::Edit;
                    }
                    return true;
                }
                if !self.selected_comps.is_empty() || !self.selected_wires.is_empty() {
                    self.selected_comps.clear();
                    self.selected_wires.clear();
                    return true;
                }
                false
            }
            CanvasKey::KeyR => {
                self.rotate_selection_or_tool(project);
                true
            }
            CanvasKey::Delete => {
                self.delete_selection(project);
                true
            }
            CanvasKey::ArrowLeft => {
                self.move_selection_by(project, -10, 0, keep_connected);
                true
            }
            CanvasKey::ArrowRight => {
                self.move_selection_by(project, 10, 0, keep_connected);
                true
            }
            CanvasKey::ArrowUp => {
                self.move_selection_by(project, 0, -10, keep_connected);
                true
            }
            CanvasKey::ArrowDown => {
                self.move_selection_by(project, 0, 10, keep_connected);
                true
            }
            CanvasKey::Char => {
                if let Some(cid) = self.focused_kbd_comp {
                    for ch in text.chars() {
                        self.send_key_to_comp(project, ComponentId(cid), ch);
                    }
                    return !text.is_empty();
                }
                false
            }
        }
    }

    pub fn hover_delta(&self) -> Option<(i32, i32)> {
        let cur = self.hover_world?;
        if (matches!(self.tool, ActiveTool::Wiring) || self.edit_wiring) && self.wire_anchor.is_some() {
            let anchor = self.wire_anchor?;
            return Some((cur.x - anchor.x, cur.y - anchor.y));
        }
        if self.dragging_selection && !self.selected_comps.is_empty() {
            let start = self.drag_start_world?;
            return Some((cur.x - start.x, cur.y - start.y));
        }
        None
    }

    pub fn sheet_world_bounds(&self, project: &Project) -> (f32, f32, f32, f32) {
        let mut min_x = -40.0_f32;
        let mut min_y = -40.0_f32;
        let mut max_x = 880.0_f32;
        let mut max_y = 560.0_f32;
        if let Some(circ) = project.file.circuits.get(&project.current_circuit) {
            for c in &circ.components {
                let b = c.bounds();
                min_x = min_x.min(((b.x - 80) as f32 / 100.0).floor() * 100.0 - 40.0);
                min_y = min_y.min(((b.y - 80) as f32 / 100.0).floor() * 100.0 - 40.0);
                max_x = max_x.max((((b.x + b.width + 120) as f32) / 100.0).ceil() * 100.0 - 20.0);
                max_y = max_y.max((((b.y + b.height + 120) as f32) / 100.0).ceil() * 100.0 - 40.0);
            }
            for w in &circ.wires {
                min_x = min_x.min(((w.e0.x.min(w.e1.x) - 80) as f32 / 100.0).floor() * 100.0 - 40.0);
                min_y = min_y.min(((w.e0.y.min(w.e1.y) - 80) as f32 / 100.0).floor() * 100.0 - 40.0);
                max_x = max_x.max((((w.e0.x.max(w.e1.x) + 120) as f32) / 100.0).ceil() * 100.0 - 20.0);
                max_y = max_y.max((((w.e0.y.max(w.e1.y) + 120) as f32) / 100.0).ceil() * 100.0 - 40.0);
            }
        }
        (min_x, min_y, max_x, max_y)
    }

    pub fn build_scene(&self, project: &Project, prefs: &AppPreferences) -> PaintScene {
        let well_bg = if self.show_sheet_frame {
            if prefs.dark_theme {
                pack_rgba(16, 18, 22, 255)
            } else {
                pack_rgba(234, 237, 242, 255)
            }
        } else {
            color_to_argb(prefs.colors.canvas_bg)
        };
        let mut scene = PaintScene {
            bg_rgba: well_bg,
            ..Default::default()
        };

        let sheet_bounds = if self.show_sheet_frame { self.sheet_world_bounds(project) } else { (0., 0., 0., 0.) };
        let (comp_count, wire_count) = project
            .file
            .circuits
            .get(&project.current_circuit)
            .map(|c| (c.components.len(), c.wires.len()))
            .unwrap_or((0, 0));

        if self.show_sheet_frame {
            paint_sheet_frame(&mut scene, self.view, prefs.dark_theme, sheet_bounds);
        }

        if self.show_grid {
            let clip_rect = if self.show_sheet_frame {
                Some((
                    sheet_bounds.0 + 12.0,
                    sheet_bounds.1 + 12.0,
                    sheet_bounds.2 - 12.0,
                    sheet_bounds.3 - 12.0,
                ))
            } else {
                None
            };
            paint_grid_in_rect(
                &mut scene,
                self.viewport_w,
                self.viewport_h,
                self.view,
                prefs.dark_theme,
                clip_rect,
            );
        }

        if self.show_sheet_frame {
            paint_sheet_title_block(
                &mut scene,
                self.view,
                prefs.dark_theme,
                &project.current_circuit,
                comp_count,
                wire_count,
                project.dirty,
                sheet_bounds,
            );
        }

        if let ActiveTool::AddComponent { ref factory, ref attrs } = self.tool {
            if let Some(loc) = self.hover_world {
                paint_ghost(
                    &mut scene,
                    factory.as_ref(),
                    loc,
                    attrs,
                    self.view,
                    prefs.gate_shape,
                    prefs.dark_theme,
                );
            }
        }

        paint_visible_circuit_scene(
            &mut scene,
            project,
            self.drag_preview.as_ref().map(|p| &p.circuit),
            (self.viewport_w, self.viewport_h),
            self.view,
            &prefs.colors,
            prefs.gate_shape,
            &self.selected_comps,
            &self.selected_wires,
            prefs.show_halo,
        );

        if (matches!(self.tool, ActiveTool::Wiring) || self.edit_wiring) && self.wire_anchor.is_some() {
            if let (Some(anchor), Some(cur)) = (self.wire_anchor, self.hover_world) {
                let elbow = Self::elbow_point(anchor, cur, self.shift_down);
                paint_wire_preview(&mut scene, self.view, anchor, elbow, cur);
            }
        }

        if let Some(pin_loc) = self.hovered_pin {
            paint_port_reticle(&mut scene, self.view, pin_loc, self.wire_anchor.is_some());
        }

        if matches!(self.tool, ActiveTool::Poke) {
            if let Some(loc) = self.hover_world {
                let val = project.root_state.value_at(StateId(0), loc);
                if val.width() > 0 {
                    paint_poke_tooltip(&mut scene, self.view, loc, val, prefs.dark_theme);
                }
            }
        }

        if let (Some((ax, ay)), Some((bx, by))) = (self.box_select_start, self.hover_screen) {
            if self.dragging_selection
                && !self.edit_wiring
                && self.selected_comps.is_empty()
                && self.moved_since_press
                && matches!(self.tool, ActiveTool::Edit)
            {
                paint_marquee(&mut scene, ax, ay, bx, by);
            }
        }

        if self.show_crosshair {
            if let Some(hw) = self.hover_world {
                let active = matches!(
                    self.tool,
                    ActiveTool::AddComponent { .. } | ActiveTool::Wiring | ActiveTool::Text
                ) || self.edit_wiring;
                paint_crosshair(
                    &mut scene,
                    self.viewport_w,
                    self.viewport_h,
                    self.view,
                    hw,
                    prefs.dark_theme,
                    active,
                );
            }
        }

        if self.show_rulers {
            paint_rulers(
                &mut scene,
                self.viewport_w,
                self.viewport_h,
                self.view,
                self.hover_world,
                prefs.dark_theme,
            );
        }

        scene
    }

    fn poke_at(&mut self, sx: f32, sy: f32, project: &mut Project) {
        let (wx, wy) = self.view.screen_to_world(sx, sy);
        let click_loc = Location::new(wx.round() as i32, wy.round() as i32);
        let cname = project.current_circuit.clone();
        let hit = project.file.circuits.get(&cname).and_then(|circ| {
            circ.components.iter().rev().find_map(|c| {
                if c.bounds().contains(click_loc) {
                    Some((
                        c.id,
                        Location::new(click_loc.x - c.location.x, click_loc.y - c.location.y),
                    ))
                } else {
                    None
                }
            })
        });
        if let Some((cid, local)) = hit {
            self.focused_kbd_comp = Some(cid.0);
            if let Some(circ) = project.file.circuits.get_mut(&cname) {
                if let Some(comp) = circ.get_component_mut(cid) {
                    let ports = comp.factory.ports(&comp.attrs);
                    let mut comp_state = project.root_state.nodes[0].component_states.remove(&cid);
                    let mut dummy_dirty = false;
                    let mut pending = Vec::new();
                    let changed = {
                        let mut inst = logisim_core::state::InstanceState {
                            state_id: StateId(0),
                            comp_id: cid,
                            location: comp.location,
                            attrs: &mut comp.attrs,
                            ports: &ports,
                            options: &project.file.options,
                            half_clock_cycles: project.root_state.half_clock_cycles,
                            sim_tick: project.root_state.sim_tick,
                            node_point_values: &project.root_state.nodes[0].point_values,
                            wires: &project.root_state.nodes[0].wires,
                            component_state: &mut comp_state,
                            pending_outputs: &mut pending,
                            tty_stdout_hook: None,
                            dirty_flag: &mut dummy_dirty,
                            soc_bus: None,
                        };
                        comp.factory.poke(&mut inst, local, true)
                    };
                    if let Some(st) = comp_state {
                        project.root_state.nodes[0].component_states.insert(cid, st);
                    }
                    if changed || dummy_dirty || !pending.is_empty() {
                        let node = &mut project.root_state.nodes[0];
                        node.mark_component_dirty(cid);
                        for ev in pending {
                            node.wires.update_driver(
                                ev.comp_id,
                                ev.port_index,
                                ev.value,
                                &mut node.dirty_buses,
                            );
                        }
                        project.propagate();
                    }
                }
            }
        }
    }

    fn circuit_content_bounds(project: &Project) -> Option<(f32, f32, f32, f32)> {
        let circ = project.file.circuits.get(&project.current_circuit)?;
        if circ.components.is_empty() && circ.wires.is_empty() {
            return None;
        }
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;
        for c in &circ.components {
            let b = c.bounds();
            min_x = min_x.min(b.x as f32);
            min_y = min_y.min(b.y as f32);
            max_x = max_x.max((b.x + b.width) as f32);
            max_y = max_y.max((b.y + b.height) as f32);
        }
        for w in &circ.wires {
            min_x = min_x.min(w.e0.x.min(w.e1.x) as f32);
            min_y = min_y.min(w.e0.y.min(w.e1.y) as f32);
            max_x = max_x.max(w.e0.x.max(w.e1.x) as f32);
            max_y = max_y.max(w.e0.y.max(w.e1.y) as f32);
        }
        Some((min_x, min_y, max_x, max_y))
    }

    pub fn fit_circuit_to_view(&mut self, project: &Project) {
        let Some((min_x, min_y, max_x, max_y)) = Self::circuit_content_bounds(project) else {
            self.view = ViewTransform::default();
            return;
        };
        let left_gutter = if self.show_rulers { 36.0 } else { 0.0 };
        let top_gutter = if self.show_rulers { 20.0 } else { 0.0 };
        let cw = (max_x - min_x).max(60.0);
        let ch = (max_y - min_y).max(60.0);
        let pad = 64.0;
        let avail_w = (self.viewport_w - left_gutter - pad).max(120.0);
        let avail_h = (self.viewport_h - top_gutter - pad).max(120.0);
        // Never shrink or inflate small circuits needlessly; scale below 1.0 only when larger than viewport
        let zoom = (avail_w / cw).min(avail_h / ch).clamp(0.05, 1.0);
        self.view.zoom = zoom;
        let center_x = left_gutter + (self.viewport_w - left_gutter) * 0.5;
        let center_y = top_gutter + (self.viewport_h - top_gutter) * 0.5;
        self.view.origin_x = center_x - ((min_x + max_x) * 0.5) * zoom;
        self.view.origin_y = center_y - ((min_y + max_y) * 0.5) * zoom;
    }

    pub fn center_on_world(&mut self, wx: i32, wy: i32) {
        let left_gutter = if self.show_rulers { 36.0 } else { 0.0 };
        let top_gutter = if self.show_rulers { 20.0 } else { 0.0 };
        let center_x = left_gutter + (self.viewport_w - left_gutter) * 0.5;
        let center_y = top_gutter + (self.viewport_h - top_gutter) * 0.5;
        self.view.origin_x = center_x - (wx as f32) * self.view.zoom;
        self.view.origin_y = center_y - (wy as f32) * self.view.zoom;
    }

    fn nearest_pin_or_endpoint(&self, project: &Project, sx: f32, sy: f32, radius_world: f32) -> Option<Location> {
        let circ = project.file.circuits.get(&project.current_circuit)?;
        let (wx, wy) = self.view.screen_to_world(sx, sy);
        let max_d2 = radius_world * radius_world;
        let mut best: Option<(f32, Location)> = None;
        let mut consider = |loc: Location| {
            let dx = loc.x as f32 - wx;
            let dy = loc.y as f32 - wy;
            let d2 = dx * dx + dy * dy;
            if d2 <= max_d2 && best.is_none_or(|(bd2, _)| d2 < bd2) {
                best = Some((d2, loc));
            }
        };
        for comp in &circ.components {
            for p in comp.factory.ports(&comp.attrs) {
                consider(comp.location.translate(p.location.x, p.location.y));
            }
        }
        for w in &circ.wires {
            consider(w.e0);
            consider(w.e1);
        }
        best.map(|(_, loc)| loc)
    }

    fn snap_wire_point(&self, project: &Project, sx: f32, sy: f32) -> Location {
        self.nearest_pin_or_endpoint(project, sx, sy, 9.0)
            .unwrap_or_else(|| self.view.snap_world(sx, sy))
    }

    fn elbow_point(anchor: Location, end: Location, vertical_first: bool) -> Location {
        if vertical_first {
            Location::new(anchor.x, end.y)
        } else {
            Location::new(end.x, anchor.y)
        }
    }

    fn commit_wire(&self, project: &mut Project, anchor: Location, end: Location, vertical_first: bool) {
        if anchor == end {
            return;
        }
        let cname = project.current_circuit.clone();
        project.apply_edit(&cname, |circ| {
            let elbow = Self::elbow_point(anchor, end, vertical_first);
            if anchor != elbow {
                circ.add_wire(Wire::new(anchor, elbow));
            }
            if elbow != end {
                circ.add_wire(Wire::new(elbow, end));
            }
        });
    }

    fn move_selection_by(
        &mut self,
        project: &mut Project,
        dx: i32,
        dy: i32,
        keep_connected: bool,
    ) {
        if self.selected_comps.is_empty() && self.selected_wires.is_empty() {
            return;
        }
        let cname = project.current_circuit.clone();
        project.apply_edit(&cname, |circuit| self.translate_selection(circuit, dx, dy, keep_connected, &mut None));
    }

    fn selection_offset(&self, sx: f32, sy: f32) -> Option<Location> {
        let start = self.drag_start_world?;
        let cursor = self.view.snap_world(sx, sy);
        Some(Location::new(cursor.x - start.x, cursor.y - start.y))
    }

    pub(crate) fn cancel_selection_drag(&mut self) {
        self.dragging_selection = false;
        self.box_select_start = None;
        self.drag_start_world = None;
        self.drag_offset = Location::ORIGIN;
        self.drag_preview = None;
    }

    fn translate_selection(&self, circ: &mut Circuit, dx: i32, dy: i32, keep_connected: bool, occupancy: &mut Option<AvoidanceMap>) {
        let sel_ids: HashSet<ComponentId> = self.selected_comps.iter().copied().map(ComponentId).collect();
        let routed = if keep_connected && !sel_ids.is_empty() {
            Some(KeepConnectedMove::route_preview(circ, &sel_ids, dx, dy, occupancy))
        } else {
            None
        };
        for c in &mut circ.components {
            if sel_ids.contains(&c.id) {
                c.location = c.location.translate(dx, dy);
            }
        }
        if let Some(extra) = &routed {
            for wire in &extra.removed_wires {
                circ.remove_wire(wire);
            }
        }
        for wire in &mut circ.wires {
            if self.selected_wires.contains(wire) {
                *wire = Wire::new(wire.e0.translate(dx, dy), wire.e1.translate(dx, dy))
                    .with_bus_width_pos(wire.bus_width_pos);
            }
        }
        if let Some(extra) = routed {
            circ.wires.extend(extra.added_wires);
        }
    }

    pub fn delete_selection(&mut self, project: &mut Project) {
        if self.selected_comps.is_empty() && self.selected_wires.is_empty() {
            return;
        }
        let ids = self.selected_comps.clone();
        let wires = self.selected_wires.clone();
        let cname = project.current_circuit.clone();
        project.apply_edit(&cname, |circ| {
            for id in ids {
                circ.remove_component(ComponentId(id));
            }
            for w in wires {
                circ.remove_wire(&w);
            }
        });
        self.selected_comps.clear();
        self.selected_wires.clear();
    }

    pub fn rotate_selection_or_tool(&mut self, project: &mut Project) {
        let rotate_cw = |d: Direction| match d {
            Direction::East => Direction::South,
            Direction::South => Direction::West,
            Direction::West => Direction::North,
            Direction::North => Direction::East,
        };
        if let ActiveTool::AddComponent { ref mut attrs, .. } = self.tool {
            let cur = attrs.get_direction(StandardAttrs::FACING, Direction::East);
            attrs.set(StandardAttrs::FACING, AttributeValue::Direction(rotate_cw(cur)));
            return;
        }
        if !self.selected_comps.is_empty() {
            let sel = self.selected_comps.clone();
            let cname = project.current_circuit.clone();
            project.apply_edit(&cname, |circ| {
                for id in sel {
                    if let Some(c) = circ.get_component_mut(ComponentId(id)) {
                        if c.attrs.contains(StandardAttrs::FACING) {
                            let cur = c.attrs.get_direction(StandardAttrs::FACING, Direction::East);
                            c.attrs.set(StandardAttrs::FACING, AttributeValue::Direction(rotate_cw(cur)));
                        }
                    }
                }
            });
        }
    }

    fn send_key_to_comp(&mut self, project: &mut Project, cid: ComponentId, ch: char) {
        let cname = project.current_circuit.clone();
        let Some(circ) = project.file.circuits.get_mut(&cname) else {
            return;
        };
        let Some(comp) = circ.get_component_mut(cid) else {
            return;
        };
        let ports = comp.factory.ports(&comp.attrs);
        let mut comp_state = project.root_state.nodes[0].component_states.remove(&cid);
        let mut dummy_dirty = false;
        let mut pending = Vec::new();
        let changed = {
            let mut inst = logisim_core::state::InstanceState {
                state_id: StateId(0),
                comp_id: cid,
                location: comp.location,
                attrs: &mut comp.attrs,
                ports: &ports,
                options: &project.file.options,
                half_clock_cycles: project.root_state.half_clock_cycles,
                sim_tick: project.root_state.sim_tick,
                node_point_values: &project.root_state.nodes[0].point_values,
                wires: &project.root_state.nodes[0].wires,
                component_state: &mut comp_state,
                pending_outputs: &mut pending,
                tty_stdout_hook: None,
                dirty_flag: &mut dummy_dirty,
                soc_bus: None,
            };
            comp.factory.key_typed(&mut inst, ch)
        };
        if let Some(st) = comp_state {
            project.root_state.nodes[0].component_states.insert(cid, st);
        }
        if changed || dummy_dirty {
            project.root_state.nodes[0].mark_component_dirty(cid);
            project.propagate();
        }
    }
}

fn wire_near_point(w: &Wire, pt: Location, tol: i32) -> bool {
    let min_x = w.e0.x.min(w.e1.x) - tol;
    let max_x = w.e0.x.max(w.e1.x) + tol;
    let min_y = w.e0.y.min(w.e1.y) - tol;
    let max_y = w.e0.y.max(w.e1.y) + tol;
    pt.x >= min_x && pt.x <= max_x && pt.y >= min_y && pt.y <= max_y
}
