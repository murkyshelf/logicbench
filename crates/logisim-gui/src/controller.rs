use crate::assets::component_icon_key;
use crate::canvas::{ActiveTool, CanvasCursor, CanvasKey, CanvasState, MouseBtn};
use crate::render::{paint_chrono_scene, paint_component_icon_scene, PaintScene};
use logisim_analyze::{
    analyze_circuit, build_circuit, compute_kmap_groups, parse_expression, AnalyzerModel, Entry,
    Notation, OutputFormat, Var, VariableList,
};
use logisim_core::circuit::{assign_pin_labels, SubcircuitFactory};
use logisim_core::component::{ComponentId, ComponentSpecialKind};
use logisim_core::logging::{SignalHistory, SignalModel, SignalPath};
use logisim_core::project::{FileStatistics, Project, ProjectFile};
use logisim_core::state::StateId;
use logisim_core::test_runner::{TestVectorReport, TestVectorRunner};
use logisim_core::{Circuit, ComponentFactory};
use logisim_data::hex_file::{parse_hex_text, save_hex_text, HexFileFormat};
use logisim_data::prefs::{AppPreferences, CircuitAppearanceKind, GateShape, HdlLanguage};
use logisim_data::{
    AttributeKind, AttributeSet, AttributeValue, BitWidth, Direction, PlaTable, RadixOption,
    Location, StandardAttrs, TestVector, Value,
};
use logisim_file::{ensure_vhdl_compatibility, open_project, save_lsebdl, save_project};
use logisim_hdl::fpga::{generate_circuit_hdl, parse_board_xml, run_drc_for_language, DrcIssue, DrcSeverity, FpgaBoard};
use logisim_hdl::verilog::{import_yosys_json, UndefinedPolicy};
use logisim_spice::{
    export_circuit_to_asc, extract_spice_netlist, format_step_table, import_asc_file,
    is_ngspice_available, read_raw_file, run_project_spice, simulate_netlist,
    validate_analog_erc, write_csv_bytes, write_raw_binary, SolverBackend, SpiceRunOptions,
    SpiceSimulationReport, SpiceSummaryJson,
};
use logisim_soc::nios2::{assemble_nios2, disassemble_nios2, Nios2ProcessorState};
use logisim_soc::rv32im::{assemble_rv32im, disassemble_rv32im, reg_abi_name, Rv32imProcessorState};
use logisim_soc::SocVgaState;
use logisim_std::create_builtin_registry;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

pub fn strip_file_uri(input: &str) -> PathBuf {
    let trimmed = input.trim();
    let raw = trimmed.strip_prefix("file://").unwrap_or(trimmed);
    let mut bytes = Vec::with_capacity(raw.len());
    let b = raw.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(s) = std::str::from_utf8(&b[i + 1..i + 3]) {
                if let Ok(v) = u8::from_str_radix(s, 16) {
                    bytes.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        bytes.push(b[i]);
        i += 1;
    }
    PathBuf::from(String::from_utf8_lossy(&bytes).into_owned())
}

pub struct AnalyzeState {
    pub open: bool,
    pub model: AnalyzerModel,
    pub selected_out_col: usize,
    pub expr_input: String,
    pub notation: Notation,
    pub two_inputs_only: bool,
    pub nand_only: bool,
    pub synth_circuit_name: String,
    pub status: String,
}

impl Default for AnalyzeState {
    fn default() -> Self {
        let mut ins = VariableList::default();
        let _ = ins.push(Var::new("A", 1));
        let _ = ins.push(Var::new("B", 1));
        let mut outs = VariableList::default();
        let _ = outs.push(Var::new("Y", 1));
        let mut model = AnalyzerModel::new();
        model.reset_variables(ins, outs);
        model.table.set(1, 0, Entry::One);
        model.table.set(2, 0, Entry::One);
        model.recompute_minimal_all();
        Self {
            open: false,
            model,
            selected_out_col: 0,
            expr_input: "A ^ B".into(),
            notation: Notation::Mathematical,
            two_inputs_only: false,
            nand_only: false,
            synth_circuit_name: "analyzed".into(),
            status: String::new(),
        }
    }
}

#[derive(Default)]
pub struct ChronoState {
    pub open: bool,
    pub model: SignalModel,
    pub export_preview: String,
}

#[derive(Default)]
pub struct HexEditorState {
    pub open: bool,
    pub target_comp_id: Option<u64>,
    pub io_path: String,
    pub status: String,
}

#[derive(Clone)]
pub struct VectorTrace {
    pub instances: Vec<ComponentId>,
    pub name: String,
    pub location: Location,
    pub samples: Vec<Value>,
}

pub struct TestVectorState {
    pub(crate) snapshot: String,
    pub traces: Vec<VectorTrace>,
    pub probes: Vec<VectorTrace>,
    pub top: String,
    pub revision: u64,
    pub cursor: usize,
    pub marker: Option<usize>,
    pub signal: usize,
    pub path: String,
    pub baseline: Option<(String, Vec<VectorTrace>)>,
    pub open: bool,
    pub text: String,
    pub report: Option<TestVectorReport>,
    pub error: String,
}

impl Default for TestVectorState {
    fn default() -> Self {
        Self {
            open: false,
            snapshot: String::new(),
            traces: Vec::new(),
            probes: Vec::new(),
            top: String::new(),
            revision: 0,
            cursor: 0,
            marker: None,
            signal: 0,
            path: String::new(),
            baseline: None,
            text: "a b y\n0 0 0\n0 1 1\n1 0 1\n1 1 0\n".into(),
            report: None,
            error: String::new(),
        }
    }
}

pub struct SocDebugState {
    pub open: bool,
    pub asm_source: String,
    pub asm_arch: u8,
    pub asm_status: String,
}

impl Default for SocDebugState {
    fn default() -> Self {
        Self {
            open: false,
            asm_source: "addi x1, x0, 5\naddi x2, x0, 7\nadd x3, x1, x2\nebreak\n".into(),
            asm_arch: 0,
            asm_status: String::new(),
        }
    }
}

pub struct FpgaState {
    pub(crate) verilog_job: Option<crate::synthesis::VerilogJob>,
    pub synthesis_report: String,
    pub verilog_path: String,
    pub(crate) build: Option<logisim_hdl::flow::BuildJob>,
    pub(crate) review_profile: bool,
    pub(crate) selected_profile: Option<(String, logisim_hdl::boards::Board)>,
    pub(crate) built_profile: Option<logisim_hdl::boards::Board>,
    pub(crate) build_schematic: bool,
    pub(crate) build_snapshot: Option<(String, u64)>,
    pub build_sources: String,
    pub build_top: String,
    pub(crate) build_excerpts: Vec<crate::synthesis::SourceExcerpt>,
    pub(crate) selected_excerpt: Option<usize>,
    pub build_report: String,
    pub build_failed: bool,
    pub open: bool,
    pub board_path: String,
    pub loaded_board: Option<FpgaBoard>,
    pub lang: HdlLanguage,
    pub out_dir: String,
    pub issues: Vec<DrcIssue>,
    pub generated_files: BTreeMap<String, String>,
    pub selected_file: String,
    pub status: String,
}

impl Default for FpgaState {
    fn default() -> Self {
        Self {
            open: false,
            verilog_job: None,
            synthesis_report: String::new(),
            verilog_path: String::new(),
            build: None,
            review_profile: false,
            selected_profile: None,
            built_profile: None,
            build_schematic: false,
            build_snapshot: None,
            build_sources: String::new(),
            build_top: String::new(),
            build_excerpts: Vec::new(),
            selected_excerpt: None,
            build_report: String::new(),
            build_failed: false,
            board_path: String::new(),
            loaded_board: None,
            lang: HdlLanguage::Verilog,
            out_dir: "/tmp/logisim_fpga_out".into(),
            issues: Vec::new(),
            generated_files: BTreeMap::new(),
            selected_file: String::new(),
            status: String::new(),
        }
    }
}

impl FpgaState {
    pub(crate) fn select_profile(&mut self, key: &str) -> anyhow::Result<()> {
        let board = logisim_hdl::boards::Board::lookup(key)?;
        self.review_profile = true;
        self.selected_profile = Some((key.to_owned(), board));
        self.status = "Review the pin assignments, then choose Build.".into();
        Ok(())
    }

    pub(crate) fn confirm_profile(&mut self, key: &str) -> anyhow::Result<()> {
        let current = logisim_hdl::boards::Board::lookup(key);
        if let Ok(ref board) = current {
            if self.selected_profile.as_ref().is_some_and(|(id, old)| id == key && old == board) {
                return Ok(());
            }
        }
        self.review_profile = true;
        self.selected_profile = current.ok().map(|board| (key.to_owned(), board));
        self.status = if self.selected_profile.is_some() {
            "Profile changed. Review the new assignments and choose Build again.".into()
        } else {
            "Profile unavailable or invalid. Select a valid board.".into()
        };
        anyhow::bail!("{}", self.status);
    }
}

#[derive(Clone, Serialize)]
pub struct ConsoleEntry {
    pub seq: usize,
    pub level: String,
    pub source: String,
    pub message: String,
}

#[derive(Clone, Serialize)]
pub struct DiagnosticRow {
    pub severity: String,
    pub code: String,
    pub source: String,
    pub message: String,
    pub x: i32,
    pub y: i32,
    pub has_loc: bool,
}

pub struct SpiceControllerState {
    pub(crate) job: Option<crate::spice_job::Job>,
    pub report: Option<SpiceSimulationReport>,
    pub trace_view: Option<logisim_spice::trace::TraceWindow>,
    pub open: bool,
    pub analysis_cmd: String,
    pub backend: String,
    pub status: String,
    pub netlist_text: String,
    pub measurement_text: String,
    pub summary_json: String,
    pub ngspice_available: bool,
}

impl Default for SpiceControllerState {
    fn default() -> Self {
        Self {
            open: false,
            report: None,
            job: None,
            trace_view: None,
            analysis_cmd: "auto".into(),
            backend: "auto".into(),
            status: "Ready for LTspice / SPICE simulation".into(),
            netlist_text: String::new(),
            measurement_text: String::new(),
            summary_json: String::new(),
            ngspice_available: is_ngspice_available(),
        }
    }
}

pub struct IdeController {
    pub(crate) checkpoint: Option<u64>,
    pub(crate) clipboard: crate::workflows::Selection,
    pub project: Project,
    pub prefs: AppPreferences,
    pub canvas: CanvasState,
    pub explorer_filter: String,
    pub auto_tick_enabled: bool,
    pub tick_hz: f32,
    pub status_msg: String,
    pub open_tabs: Vec<String>,
    pub circuit_stack: Vec<String>,
    pub(crate) instances: Vec<(ComponentId, crate::render::ViewTransform)>,
    pub console_entries: Vec<ConsoleEntry>,
    pub console_seq: usize,
    pub bottom_dock_open: bool,
    pub bottom_dock_tab: String,
    pub command_palette_open: bool,
    pub sidebar_visible: bool,
    pub about_open: bool,
    pub analyze: AnalyzeState,
    pub chrono: ChronoState,
    pub hex: HexEditorState,
    pub tv: TestVectorState,
    pub soc: SocDebugState,
    pub fpga: FpgaState,
    pub spice: SpiceControllerState,
    pub prefs_open: bool,
    pub stats_open: bool,
    pub pla_open: bool,
    pub pla_text: String,
    pub pla_target_comp: Option<u64>,
    pub dialog_status: String,
    pub yosys_top_module: String,
}

impl IdeController {
    pub fn new(initial_files: &[PathBuf], mut prefs: AppPreferences) -> Self {
        let registry = Arc::new(create_builtin_registry());
        let mut status_msg = "Ready".to_string();
        let project = if let Some(first) = initial_files.first() {
            match open_project(first, &registry) {
                Ok(pf) => {
                    prefs.record_recent_file(first.to_string_lossy().to_string());
                    status_msg = format!("Loaded {}", first.display());
                    Project::new(pf, registry.clone())
                }
                Err(e) => {
                    status_msg = format!("Failed to open {}: {e}", first.display());
                    Project::new(ProjectFile::new("main"), registry.clone())
                }
            }
        } else {
            Project::new(ProjectFile::new("main"), registry.clone())
        };

        let open_tabs = project.file.circuit_order.clone();
        let initial_circuit = project.current_circuit.clone();
        let mut ctrl = Self {
            checkpoint: None,
            clipboard: Default::default(),
            project,
            prefs,
            canvas: CanvasState::default(),
            explorer_filter: String::new(),
            auto_tick_enabled: false,
            tick_hz: 4.0,
            status_msg: status_msg.clone(),
            open_tabs,
            circuit_stack: vec![initial_circuit],
            instances: Vec::new(),
            console_entries: Vec::new(),
            console_seq: 0,
            bottom_dock_open: false,
            bottom_dock_tab: "waveforms".into(),
            command_palette_open: false,
            sidebar_visible: true,
            about_open: false,
            analyze: AnalyzeState::default(),
            chrono: ChronoState::default(),
            hex: HexEditorState::default(),
            tv: TestVectorState::default(),
            soc: SocDebugState::default(),
            fpga: FpgaState::default(),
            spice: SpiceControllerState::default(),
            prefs_open: false,
            stats_open: false,
            pla_open: false,
            pla_text: String::new(),
            pla_target_comp: None,
            dialog_status: String::new(),
            yosys_top_module: String::new(),
        };
        ctrl.check_recovery();
        ctrl.log_console("info", "Workbench", status_msg);
        ctrl
    }

    pub fn log_console(&mut self, level: &str, source: &str, msg: impl Into<String>) {
        self.console_seq += 1;
        let m = msg.into();
        self.console_entries.push(ConsoleEntry {
            seq: self.console_seq,
            level: level.to_string(),
            source: source.to_string(),
            message: m,
        });
        if self.console_entries.len() > 250 {
            let drain = self.console_entries.len() - 250;
            self.console_entries.drain(0..drain);
        }
    }

    pub fn sync_open_tabs(&mut self) {
        self.open_tabs
            .retain(|n| self.project.file.circuits.contains_key(n));
        if !self.open_tabs.iter().any(|n| n == &self.project.current_circuit)
            && self.project.file.circuits.contains_key(&self.project.current_circuit)
        {
            self.open_tabs.push(self.project.current_circuit.clone());
        }
        if self.open_tabs.is_empty() {
            self.open_tabs = self.project.file.circuit_order.clone();
        }
    }

    pub fn build_schematic_scene(&self) -> PaintScene {
        self.canvas.build_scene(&self.project, &self.prefs)
    }

    pub fn build_chrono_scene(&self, w: f32, h: f32) -> PaintScene {
        let mut scene = PaintScene::default();
        paint_chrono_scene(&mut scene, w, h, &self.chrono.model, self.prefs.dark_theme);
        scene
    }

    pub fn build_component_icon_scene(&self, lib: &str, name: &str, dark: bool, size_px: i32) -> PaintScene {
        paint_component_icon_scene(&self.project, lib, name, self.prefs.gate_shape, dark, size_px)
    }

    pub fn project_name(&self) -> String {
        self.project
            .file
            .file_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("Untitled")
            .to_string()
    }

    pub fn toggle_sidebar(&mut self) {
        self.sidebar_visible = !self.sidebar_visible;
    }

    pub fn set_zoom_percent(&mut self, pct: i32) {
        self.canvas.set_zoom_percent(pct, &self.project);
    }

    pub fn select_pin_tool(&mut self, output: bool) {
        if let Some(factory) = self.project.registry.get(Some("Wiring"), "Pin") {
            let mut attrs = factory.default_attributes();
            if output {
                attrs.set("type", AttributeValue::Option("output".into()));
                attrs.set(StandardAttrs::FACING, AttributeValue::Direction(Direction::West));
            } else {
                attrs.set("type", AttributeValue::Option("input".into()));
                attrs.set(StandardAttrs::FACING, AttributeValue::Direction(Direction::East));
            }
            self.canvas.wire_anchor = None;
            self.canvas.edit_wiring = false;
            self.canvas.tool = ActiveTool::AddComponent { factory, attrs };
        }
    }

    pub fn move_circuit_up(&mut self) {
        let cur = &self.project.current_circuit;
        if let Some(pos) = self.project.file.circuit_order.iter().position(|n| n == cur) {
            if pos > 0 {
                self.project.file.circuit_order.swap(pos, pos - 1);
                self.project.mark_changed();
            }
        }
    }

    pub fn move_circuit_down(&mut self) {
        let cur = &self.project.current_circuit;
        if let Some(pos) = self.project.file.circuit_order.iter().position(|n| n == cur) {
            if pos + 1 < self.project.file.circuit_order.len() {
                self.project.file.circuit_order.swap(pos, pos + 1);
                self.project.mark_changed();
            }
        }
    }

    pub fn remove_circuit(&mut self, name: &str) {
        if self.project.file.circuits.len() <= 1 || !self.project.file.circuits.contains_key(name) {
            self.status_msg = "Cannot remove the only remaining circuit".into();
            return;
        }
        self.project.file.circuits.remove(name);
        self.project.file.circuit_order.retain(|n| n != name);
        self.open_tabs.retain(|n| n != name);
        if self.project.file.main_circuit == name {
            if let Some(first) = self.project.file.circuit_order.first().cloned() {
                self.project.file.main_circuit = first;
            }
        }
        if self.project.current_circuit == name {
            if let Some(first) = self.project.file.circuit_order.first().cloned() {
                self.project.switch_circuit(&first);
                self.instances.clear();
                self.circuit_stack = vec![first];
            }
        }
        self.canvas.selected_comps.clear();
        self.canvas.selected_wires.clear();
        self.project.mark_changed();
        self.sync_open_tabs();
        self.status_msg = format!("Removed circuit '{name}'");
    }

    pub fn canvas_set_viewport(&mut self, w: f32, h: f32) {
        self.canvas.set_viewport(w, h);
    }

    pub fn canvas_mouse_press(&mut self, x: f32, y: f32, btn: u8, shift: bool) -> bool {
        let b = match btn {
            1 => MouseBtn::Secondary,
            2 => MouseBtn::Middle,
            _ => MouseBtn::Primary,
        };
        self.canvas.pointer_press(x, y, b, shift, &mut self.project)
    }

    pub fn canvas_mouse_move(&mut self, x: f32, y: f32, shift: bool) -> bool {
        self.canvas
            .pointer_move(x, y, shift, &mut self.project, self.prefs.move_keep_connect)
    }

    pub fn canvas_mouse_release(&mut self, x: f32, y: f32, btn: u8, shift: bool) -> bool {
        let b = match btn {
            1 => MouseBtn::Secondary,
            2 => MouseBtn::Middle,
            _ => MouseBtn::Primary,
        };
        self.canvas.pointer_release(x, y, b, shift, &mut self.project, self.prefs.move_keep_connect)
    }

    pub fn canvas_hover_leave(&mut self) {
        self.canvas.hover_leave();
    }

    pub fn canvas_wheel(&mut self, x: f32, y: f32, delta_y: f32) -> bool {
        self.canvas.wheel(x, y, delta_y, &self.project)
    }

    pub fn canvas_key_press(&mut self, key_code: u8, text: &str) -> bool {
        let k = match key_code {
            0 => CanvasKey::Escape,
            1 => CanvasKey::KeyR,
            2 => CanvasKey::Delete,
            3 => CanvasKey::ArrowLeft,
            4 => CanvasKey::ArrowRight,
            5 => CanvasKey::ArrowUp,
            6 => CanvasKey::ArrowDown,
            _ => CanvasKey::Char,
        };
        self.canvas
            .key_press(k, text, &mut self.project, self.prefs.move_keep_connect)
    }

    pub fn cursor_shape(&self) -> CanvasCursor {
        self.canvas.cursor_shape()
    }

    pub fn tool_hint(&self) -> String {
        match &self.canvas.tool {
            ActiveTool::AddComponent { factory, .. } => format!(
                "Placing {} · Click to place · R: rotate · Right-click / Esc: cancel",
                factory.name()
            ),
            ActiveTool::Edit => {
                if let Some(pin) = self.canvas.hovered_pin {
                    format!("Pin ({},{}) · Drag directly from pin to wire", pin.x, pin.y)
                } else {
                    "Edit · Click or drag components · Drag from any pin to wire · Del: delete"
                        .to_string()
                }
            }
            ActiveTool::Wiring => {
                "Wire · Drag or click points (Shift flips elbow) · Right-click / Esc: cancel"
                    .to_string()
            }
            ActiveTool::Poke => "Poke · Click pins, switches, or buttons to toggle values".to_string(),
            ActiveTool::Text => "Text · Click canvas to place label · Right-click / Esc: cancel"
                .to_string(),
        }
    }

    pub fn hover_coord_text(&self) -> String {
        match self.canvas.hover_world {
            Some(loc) => format!("{:>4}, {:<4}", loc.x, loc.y),
            None => "   —, —   ".to_string(),
        }
    }

    pub fn hover_delta_text(&self) -> String {
        match self.canvas.hover_delta() {
            Some((dx, dy)) => format!("dX:{:+4} dY:{:+4}", dx, dy),
            None => String::new(),
        }
    }

    pub fn sim_state_text(&self) -> String {
        if self.project.simulator.propagator.is_oscillating() {
            "OSC HALT".to_string()
        } else if self.auto_tick_enabled {
            format!("RUN {:.1} Hz", self.tick_hz)
        } else {
            "IDLE".to_string()
        }
    }

    pub fn toggle_canvas_opt(&mut self, which: &str) {
        match which {
            "grid" => self.canvas.show_grid = !self.canvas.show_grid,
            "rulers" => self.canvas.show_rulers = !self.canvas.show_rulers,
            "sheet" => self.canvas.show_sheet_frame = !self.canvas.show_sheet_frame,
            "crosshair" => self.canvas.show_crosshair = !self.canvas.show_crosshair,
            _ => {}
        }
    }

    pub fn toggle_bottom_dock(&mut self, tab: &str) {
        if tab.is_empty() {
            self.bottom_dock_open = !self.bottom_dock_open;
            return;
        }
        if self.bottom_dock_open && self.bottom_dock_tab == tab {
            self.bottom_dock_open = false;
        } else {
            self.bottom_dock_tab = tab.to_string();
            self.bottom_dock_open = true;
        }
    }

    pub fn close_bottom_dock(&mut self) {
        self.bottom_dock_open = false;
    }

    pub fn focus_world_point(&mut self, wx: i32, wy: i32) {
        self.canvas.center_on_world(wx, wy);
    }

    pub fn set_mode(&mut self, mode: &str) {
        self.canvas.cancel_selection_drag();
        self.canvas.wire_anchor = None;
        self.canvas.edit_wiring = false;
        self.canvas.tool = match mode {
            "poke" => ActiveTool::Poke,
            "wire" => ActiveTool::Wiring,
            "text" => ActiveTool::Text,
            _ => ActiveTool::Edit,
        };
    }

    pub fn select_component_tool(&mut self, library_id: &str, name: &str) {
        let lib_opt = if library_id.is_empty() { None } else { Some(library_id) };
        if let Some(factory) = self.project.registry.get(lib_opt, name) {
            let attrs = factory.default_attributes();
            self.canvas.wire_anchor = None;
            self.canvas.edit_wiring = false;
            self.canvas.tool = ActiveTool::AddComponent { factory, attrs };
        }
    }

    pub fn new_project(&mut self) {
        self.checkpoint = None;
        self.spice = Default::default();
        self.fpga = Default::default();
        self.clipboard = Default::default();
        self.tv = TestVectorState::default();
        self.project = Project::new(ProjectFile::new("main"), self.project.registry.clone());
        self.canvas.selected_comps.clear();
        self.canvas.selected_wires.clear();
        self.canvas.tool = ActiveTool::Edit;
        self.open_tabs = vec!["main".into()];
        self.instances.clear();
        self.circuit_stack = vec!["main".into()];
        self.status_msg = "New project created".into();
        self.log_console("info", "Project", "Created new empty project");
    }

    pub fn open_file(&mut self, raw_path: &str) -> bool {
        let path = strip_file_uri(raw_path);
        match open_project(&path, &self.project.registry) {
            Ok(pf) => {
                self.prefs.record_recent_file(path.to_string_lossy().to_string());
                self.checkpoint = None;
                self.spice = Default::default();
                self.fpga = Default::default();
                self.clipboard = Default::default();
                self.tv = TestVectorState::default();
                self.project = Project::new(pf, self.project.registry.clone());
                self.canvas.selected_comps.clear();
                self.canvas.selected_wires.clear();
                self.open_tabs = self.project.file.circuit_order.clone();
                self.instances.clear();
                self.circuit_stack = vec![self.project.current_circuit.clone()];
                self.status_msg = format!("Opened {}", path.display());
                self.check_recovery();
                self.dialog_status.clear();
                self.log_console("info", "File", format!("Opened {}", path.display()));
                true
            }
            Err(e) => {
                self.dialog_status = e.to_string();
                self.status_msg = format!("Open failed: {e}");
                self.log_console("error", "File", format!("Open failed: {e}"));
                false
            }
        }
    }

    pub fn has_saved_path(&self) -> bool {
        self.project.file.file_path.is_some()
    }

    pub fn save_current(&mut self) -> bool {
        let Some(path) = self.project.file.file_path.clone() else { return false };
        self.save_to_path(path)
    }

    pub fn save_as(&mut self, raw_path: &str) -> bool {
        self.save_to_path(strip_file_uri(raw_path))
    }

    fn save_to_path(&mut self, p: PathBuf) -> bool {
        let recovery = self.recovery_path().filter(|_| self.checkpoint.is_some());
        match save_project(&mut self.project.file, &p) {
            Ok(()) => {
                self.checkpoint = None;
                self.project.dirty = false;
                self.status_msg = format!("Saved {}", p.display());
                self.dialog_status.clear();
                if let Some(path) = recovery.filter(|path| path != &p) {
                    if let Err(error) = std::fs::remove_file(path) {
                        if error.kind() != std::io::ErrorKind::NotFound {
                            self.status_msg.push_str(&format!(" · Could not clear autosave: {error}"));
                        }
                    }
                }
                true
            }
            Err(e) => {
                self.dialog_status = e.to_string();
                self.status_msg = format!("Save failed: {e}");
                false
            }
        }
    }

    pub fn export_bundle(&mut self, raw_path: &str) -> bool {
        let p = strip_file_uri(raw_path);
        match save_lsebdl(&self.project.file, &p, "project.circ", None) {
            Ok(()) => {
                self.status_msg = format!("Exported {}", p.display());
                self.dialog_status.clear();
                true
            }
            Err(e) => {
                self.dialog_status = e.to_string();
                false
            }
        }
    }

    pub fn import_verilog(&mut self, raw_path: &str, top_module: &str) -> bool {
        let p = strip_file_uri(raw_path);
        let top = if top_module.trim().is_empty() {
            None
        } else {
            Some(top_module.trim())
        };
        match std::fs::read_to_string(&p)
            .map_err(|e| e.to_string())
            .and_then(|j| import_yosys_json(&j, top, UndefinedPolicy::Error, &self.project.registry).map_err(|e| e.to_string()))
        {
            Ok(res) => {
                self.checkpoint = None;
                self.spice = Default::default();
                self.fpga = Default::default();
                self.clipboard = Default::default();
                self.tv = TestVectorState::default();
                self.project = Project::new(res.project, self.project.registry.clone());
                self.canvas.selected_comps.clear();
                self.canvas.selected_wires.clear();
                self.status_msg = format!("Imported {}", p.display());
                self.dialog_status.clear();
                true
            }
            Err(e) => {
                self.dialog_status = e;
                false
            }
        }
    }

    pub fn add_circuit(&mut self, name: &str) {
        let trimmed = name.trim();
        if !trimmed.is_empty() && !self.project.file.circuits.contains_key(trimmed) {
            self.project.file.add_circuit(Circuit::new(trimmed));
            self.project.mark_changed();
            self.switch_circuit(trimmed);
            self.status_msg = format!("Added circuit '{trimmed}'");
            self.log_console("info", "Project", format!("Added schematic sheet '{trimmed}'"));
        }
    }

    pub fn switch_circuit(&mut self, name: &str) {
        if self.project.current_circuit != name && self.project.file.circuits.contains_key(name) {
            self.canvas.cancel_selection_drag();
            self.project.switch_circuit(name);
            self.canvas.selected_comps.clear();
            self.canvas.selected_wires.clear();
            self.canvas.wire_anchor = None;
            self.canvas.edit_wiring = false;
            self.canvas.focused_kbd_comp = None;
            self.canvas_hover_leave();
            self.sync_open_tabs();
            self.instances.clear();
            self.circuit_stack = vec![name.to_string()];
        }
    }

    pub fn close_sheet_tab(&mut self, name: &str) {
        self.sync_open_tabs();
        if self.open_tabs.len() <= 1 {
            return;
        }
        if let Some(pos) = self.open_tabs.iter().position(|t| t == name) {
            self.open_tabs.remove(pos);
            if self.project.current_circuit == name {
                let next_idx = pos.min(self.open_tabs.len().saturating_sub(1));
                if let Some(next_name) = self.open_tabs.get(next_idx).cloned() {
                    self.project.switch_circuit(&next_name);
                    self.canvas.selected_comps.clear();
                    self.canvas.selected_wires.clear();
                    self.instances.clear();
                    self.circuit_stack = vec![next_name];
                }
            }
        }
    }

    pub fn enter_instance(&mut self, id: ComponentId) {
        let Some(target) = self.project.file.circuits[&self.project.current_circuit]
            .get_component(id).and_then(|c| c.factory.subcircuit_name(&c.attrs)) else { return };
        if self.circuit_stack.contains(&target) || !self.project.file.circuits.contains_key(&target) {
            self.status_msg = format!("Cannot enter recursive or missing circuit {target}");
            return;
        }
        let mut stack = std::mem::take(&mut self.circuit_stack);
        let mut instances = std::mem::take(&mut self.instances);
        instances.push((id, self.canvas.view));
        stack.push(target.clone());
        self.set_mode("edit");
        self.switch_circuit(&target);
        self.instances = instances;
        self.circuit_stack = stack;
        self.canvas.fit_circuit_to_view(&self.project);
    }

    pub fn navigate_breadcrumb(&mut self, idx: usize) {
        let Some(&(id, view)) = self.instances.get(idx) else { return };
        let target = self.circuit_stack[idx].clone();
        if !self.project.file.circuits.contains_key(&target) { return; }
        let mut stack = std::mem::take(&mut self.circuit_stack);
        let mut instances = std::mem::take(&mut self.instances);
        stack.truncate(idx + 1);
        instances.truncate(idx);
        self.set_mode("edit");
        self.switch_circuit(&target);
        self.instances = instances;
        self.circuit_stack = stack;
        self.canvas.view = view;
        if self.project.file.circuits[&target].get_component(id).is_some() {
            self.canvas.selected_comps = vec![id.0];
        }
    }

    pub fn place_subcircuit(&mut self, name: &str) {
        if self.project.file.would_create_cycle(&self.project.current_circuit, name) {
            self.set_mode("edit");
            self.status_msg = format!("Cannot place {name} here. This would create a recursive circuit.");
            return;
        }
        if let Some(sub_c) = self.project.file.circuits.get(name) {
            let sf = Arc::new(SubcircuitFactory::from_circuit(sub_c, Direction::East));
            let attrs = sf.default_attributes();
            self.canvas.tool = ActiveTool::AddComponent { factory: sf, attrs };
        }
    }

    pub fn set_main_circuit(&mut self) {
        if self.project.file.main_circuit != self.project.current_circuit {
            self.project.file.main_circuit = self.project.current_circuit.clone();
            self.project.mark_changed();
        }
        self.status_msg = format!("Main circuit set to '{}'", self.project.current_circuit);
    }

    pub fn sanitize_vhdl(&mut self) {
        ensure_vhdl_compatibility(&mut self.project.file);
        self.status_msg = "Sanitized labels to VHDL identifier rules".into();
    }

    pub fn select_all(&mut self) {
        if let Some(c) = self.project.file.circuits.get(&self.project.current_circuit) {
            self.canvas.selected_comps = c.components.iter().map(|x| x.id.0).collect();
            self.canvas.selected_wires = c.wires.clone();
        }
    }

    pub fn toggle_theme(&mut self) {
        let next = !self.prefs.dark_theme;
        self.prefs.set_dark_theme(next);
    }

    pub fn toggle_gate_shape(&mut self) {
        self.prefs.gate_shape = match self.prefs.gate_shape {
            GateShape::Shaped => GateShape::Rectangular,
            GateShape::Rectangular => GateShape::Shaped,
        };
    }

    pub fn inspector_target_label(&self) -> String {
        if let Some(&cid_u64) = self.canvas.selected_comps.first() {
            if let Some(c) = self
                .project
                .file
                .circuits
                .get(&self.project.current_circuit)
                .and_then(|c| c.get_component(ComponentId(cid_u64)))
            {
                return c.factory.name().to_string();
            }
        }
        if let ActiveTool::AddComponent { ref factory, .. } = self.canvas.tool {
            return factory.name().to_string();
        }
        String::new()
    }

    pub fn circuits_json(&self) -> String {
        #[derive(Serialize)]
        struct CircuitRow {
            name: String,
            is_current: bool,
            is_main: bool,
            comp_count: usize,
            wire_count: usize,
        }
        let rows: Vec<CircuitRow> = self
            .project
            .file
            .circuit_order
            .iter()
            .map(|cname| {
                let (cc, wc) = self
                    .project
                    .file
                    .circuits
                    .get(cname)
                    .map(|c| (c.components.len(), c.wires.len()))
                    .unwrap_or((0, 0));
                CircuitRow {
                    name: cname.clone(),
                    is_current: cname == &self.project.current_circuit,
                    is_main: cname == &self.project.file.main_circuit,
                    comp_count: cc,
                    wire_count: wc,
                }
            })
            .collect();
        serde_json::to_string(&rows).unwrap_or_else(|_| "[]".into())
    }

    pub fn sheet_tabs_json(&self) -> String {
        #[derive(Serialize)]
        struct TabRow {
            name: String,
            is_current: bool,
            is_main: bool,
            comp_count: usize,
            wire_count: usize,
            can_close: bool,
        }
        let mut names: Vec<String> = self
            .open_tabs
            .iter()
            .filter(|n| self.project.file.circuits.contains_key(*n))
            .cloned()
            .collect();
        if !names.iter().any(|n| n == &self.project.current_circuit)
            && self.project.file.circuits.contains_key(&self.project.current_circuit)
        {
            names.push(self.project.current_circuit.clone());
        }
        if names.is_empty() {
            names = self.project.file.circuit_order.clone();
        }
        let can_close = names.len() > 1;
        let rows: Vec<TabRow> = names
            .into_iter()
            .map(|name| {
                let (cc, wc) = self
                    .project
                    .file
                    .circuits
                    .get(&name)
                    .map(|c| (c.components.len(), c.wires.len()))
                    .unwrap_or((0, 0));
                TabRow {
                    is_current: name == self.project.current_circuit,
                    is_main: name == self.project.file.main_circuit,
                    name,
                    comp_count: cc,
                    wire_count: wc,
                    can_close,
                }
            })
            .collect();
        serde_json::to_string(&rows).unwrap_or_else(|_| "[]".into())
    }

    pub fn breadcrumbs_json(&self) -> String {
        #[derive(Serialize)]
        struct Crumb {
            index: usize,
            name: String,
            active: bool,
        }
        let stack = if self.circuit_stack.is_empty() {
            vec![self.project.current_circuit.clone()]
        } else {
            self.circuit_stack.clone()
        };
        let last = stack.len().saturating_sub(1);
        let crumbs: Vec<Crumb> = stack
            .into_iter()
            .enumerate()
            .map(|(index, name)| Crumb {
                index,
                name,
                active: index == last,
            })
            .collect();
        serde_json::to_string(&crumbs).unwrap_or_else(|_| "[]".into())
    }

    pub fn libraries_json(&self) -> String {
        #[derive(Serialize)]
        struct ToolItem {
            library: String,
            name: String,
            icon: &'static str,
            selected: bool,
        }
        #[derive(Serialize)]
        struct LibraryGroup {
            id: String,
            count: usize,
            expanded_default: bool,
            tools: Vec<ToolItem>,
        }
        let (sel_lib, sel_name) = self.canvas.active_tool_id();
        let filter_lc = self.explorer_filter.trim().to_ascii_lowercase();
        let mut groups = Vec::new();
        for lid in self.project.registry.library_ids() {
            let tools = self.project.registry.tools_in_library(lid);
            let mut items = Vec::new();
            for tname in tools {
                if filter_lc.is_empty() || tname.to_ascii_lowercase().contains(&filter_lc) {
                    items.push(ToolItem {
                        library: lid.clone(),
                        name: tname.clone(),
                        icon: component_icon_key(lid, tname),
                        selected: sel_lib == lid && sel_name == tname,
                    });
                }
            }
            if !items.is_empty() {
                groups.push(LibraryGroup {
                    id: lid.clone(),
                    count: items.len(),
                    expanded_default: !filter_lc.is_empty() || lid == "Gates",
                    tools: items,
                });
            }
        }
        serde_json::to_string(&groups).unwrap_or_else(|_| "[]".into())
    }

    pub fn inspector_json(&self) -> String {
        #[derive(Serialize)]
        struct PropRow {
            key: String,
            label: String,
            group: String,
            kind: String, // "bool", "int", "option", "string", "hex", "mem", "pla", "readonly"
            value: String,
            bool_val: bool,
            int_val: i32,
            min_val: i32,
            max_val: i32,
            options: Vec<String>,
        }
        #[derive(Serialize)]
        struct PropGroup {
            title: String,
            rows: Vec<PropRow>,
        }
        #[derive(Serialize)]
        struct InspectorPayload {
            target_id: String,
            target_name: String,
            target_subtitle: String,
            rows: Vec<PropRow>,
            groups: Vec<PropGroup>,
        }

        fn classify_group(key: &str, kind: &str) -> &'static str {
            if matches!(key, "facing" | "size" | "appear") {
                "Geometry & Appearance"
            } else if matches!(key, "label" | "labelfont" | "labelcolor" | "tooltip") {
                "Identification"
            } else if matches!(kind, "mem" | "pla" | "hex") || key == "radix" {
                "Data & Memory"
            } else {
                "Electrical & Logic"
            }
        }

        let mut target_id = String::new();
        let mut target_name = String::new();
        let mut target_subtitle = String::new();
        let mut attrs_opt: Option<&AttributeSet> = None;

        if let Some(&cid_u64) = self.canvas.selected_comps.first() {
            if let Some(comp) = self
                .project
                .file
                .circuits
                .get(&self.project.current_circuit)
                .and_then(|c| c.get_component(ComponentId(cid_u64)))
            {
                target_id = format!("comp:{cid_u64}");
                target_name = comp.factory.name().to_string();
                target_subtitle = format!("@{} ({}, {})", comp.factory.library_id(), comp.location.x, comp.location.y);
                attrs_opt = Some(&comp.attrs);
            }
        }
        if attrs_opt.is_none() {
            if let ActiveTool::AddComponent { ref factory, ref attrs } = self.canvas.tool {
                target_id = format!("tool:{}:{}", factory.library_id(), factory.name());
                target_name = factory.name().to_string();
                target_subtitle = format!("Preset · {}", factory.library_id());
                attrs_opt = Some(attrs);
            }
        }

        let mut rows = Vec::new();
        if let Some(attrs) = attrs_opt {
            for def in attrs.defs() {
                if def.hidden {
                    continue;
                }
                let Some(cur) = attrs.get(&def.name) else {
                    continue;
                };
                let mut row = PropRow {
                    key: def.name.clone(),
                    label: def.display_name.clone(),
                    group: String::new(),
                    kind: "readonly".into(),
                    value: cur.to_standard_string(),
                    bool_val: false,
                    int_val: 0,
                    min_val: 0,
                    max_val: 0,
                    options: Vec::new(),
                };
                match (&def.kind, cur) {
                    (_, AttributeValue::Bool(b)) => {
                        row.kind = "bool".into();
                        row.bool_val = *b;
                    }
                    (AttributeKind::IntRange { min, max }, AttributeValue::Int(i)) => {
                        row.kind = "int".into();
                        row.int_val = *i;
                        row.min_val = *min;
                        row.max_val = *max;
                    }
                    (AttributeKind::BitWidth { min, max }, AttributeValue::BitWidth(bw)) => {
                        row.kind = "int".into();
                        row.int_val = bw.width() as i32;
                        row.min_val = *min as i32;
                        row.max_val = *max as i32;
                    }
                    (_, AttributeValue::Direction(d)) => {
                        row.kind = "option".into();
                        row.value = d.as_str().to_string();
                        row.options = ["east", "west", "north", "south"].map(String::from).to_vec();
                    }
                    (AttributeKind::Option(opts), AttributeValue::Option(cur_s)) => {
                        row.kind = "option".into();
                        row.value = cur_s.clone();
                        row.options = opts.clone();
                    }
                    (_, AttributeValue::Radix(r)) => {
                        row.kind = "option".into();
                        row.value = format!("{r:?}");
                        row.options = ["Bin", "Oct", "SignedDec", "UnsignedDec", "Hex", "Float"]
                            .map(String::from)
                            .to_vec();
                    }
                    (AttributeKind::Int, AttributeValue::Int(_))
                    | (AttributeKind::Double | AttributeKind::Engineering { .. }, AttributeValue::Double(_))
                    | (AttributeKind::Color, AttributeValue::Color(_))
                    | (AttributeKind::FilePath, AttributeValue::FilePath(_)) => {
                        row.kind = "string".into();
                    }
                    (_, AttributeValue::String(s)) => {
                        row.kind = "string".into();
                        row.value = s.clone();
                    }
                    (_, AttributeValue::HexU64(v)) => {
                        row.kind = "hex".into();
                        row.value = format!("0x{v:X}");
                    }
                    (_, AttributeValue::HexU32(v)) => {
                        row.kind = "hex".into();
                        row.value = format!("0x{v:X}");
                    }
                    (_, AttributeValue::MemContents(_)) => {
                        row.kind = "mem".into();
                        row.value = "Edit Memory...".into();
                    }
                    (_, AttributeValue::PlaTable(_)) => {
                        row.kind = "pla".into();
                        row.value = "Edit PLA...".into();
                    }
                    _ => {}
                }
                row.group = classify_group(&row.key, &row.kind).to_string();
                rows.push(row);
            }
        } else {
            target_id = "sheet".into();
            target_name = self.project.current_circuit.clone();
            target_subtitle = "Active Sheet Summary".into();
            let (cc, wc) = self
                .project
                .file
                .circuits
                .get(&self.project.current_circuit)
                .map(|c| (c.components.len(), c.wires.len()))
                .unwrap_or((0, 0));
            let ro = |key: &str, label: &str, val: String, group: &str| PropRow {
                key: key.into(),
                label: label.into(),
                group: group.into(),
                kind: "readonly".into(),
                value: val,
                bool_val: false,
                int_val: 0,
                min_val: 0,
                max_val: 0,
                options: Vec::new(),
            };
            rows.push(ro("sheet_name", "Sheet Name", self.project.current_circuit.clone(), "Sheet Properties"));
            rows.push(ro("main_circ", "Entry Sheet", self.project.file.main_circuit.clone(), "Sheet Properties"));
            rows.push(ro("comp_count", "Components", cc.to_string(), "Sheet Properties"));
            rows.push(ro("wire_count", "Wire Segments", wc.to_string(), "Sheet Properties"));
            rows.push(ro("gate_std", "Gate Standard", match self.prefs.gate_shape {
                GateShape::Shaped => "ANSI Shaped",
                GateShape::Rectangular => "IEC Rectangular",
            }.into(), "Simulation"));
            rows.push(ro("sim_limit", "Osc. Iteration Limit", self.project.file.options.sim_limit.to_string(), "Simulation"));
        }

        let mut groups: Vec<PropGroup> = Vec::new();
        for row in &rows {
            if let Some(g) = groups.iter_mut().find(|g| g.title == row.group) {
                g.rows.push(PropRow {
                    key: row.key.clone(),
                    label: row.label.clone(),
                    group: row.group.clone(),
                    kind: row.kind.clone(),
                    value: row.value.clone(),
                    bool_val: row.bool_val,
                    int_val: row.int_val,
                    min_val: row.min_val,
                    max_val: row.max_val,
                    options: row.options.clone(),
                });
            } else {
                groups.push(PropGroup {
                    title: row.group.clone(),
                    rows: vec![PropRow {
                        key: row.key.clone(),
                        label: row.label.clone(),
                        group: row.group.clone(),
                        kind: row.kind.clone(),
                        value: row.value.clone(),
                        bool_val: row.bool_val,
                        int_val: row.int_val,
                        min_val: row.min_val,
                        max_val: row.max_val,
                        options: row.options.clone(),
                    }],
                });
            }
        }

        serde_json::to_string(&InspectorPayload {
            target_id,
            target_name,
            target_subtitle,
            rows,
            groups,
        })
        .unwrap_or_else(|_| r#"{"target_id":"","target_name":"","target_subtitle":"","rows":[],"groups":[]}"#.into())
    }

    pub fn sim_state_json(&self) -> String {
        #[derive(Serialize)]
        struct SignalStateRow {
            label: String,
            kind: String,
            value: String,
            tone: String,
            coords: String,
        }
        #[derive(Serialize)]
        struct SimStatePayload {
            engine_state: String,
            auto_propagate: bool,
            tick_hz: String,
            half_cycles: u64,
            sim_tick: u64,
            sim_limit: u32,
            circuit_name: String,
            signals: Vec<SignalStateRow>,
        }

        let engine_state = self.sim_state_text();
        let auto_propagate = self.project.simulator.auto_propagating;
        let state_node = self.project.root_state.node(StateId(0));
        let mut signals = Vec::new();

        if let Some(circ) = self.project.file.circuits.get(&self.project.current_circuit) {
            for comp in &circ.components {
                let cname = comp.factory.name();
                let lbl = comp.attrs.get_str(StandardAttrs::LABEL, "");
                let is_io_or_stateful = matches!(
                    cname,
                    "Pin" | "Clock" | "Probe" | "LED" | "Button" | "Switch" | "Constant" | "Register" | "Counter"
                ) || !lbl.is_empty();
                if !is_io_or_stateful {
                    continue;
                }
                let ports = comp.factory.ports(&comp.attrs);
                let val_opt = ports.first().map(|p| {
                    let pt = comp.location.translate(p.location.x, p.location.y);
                    state_node.value_at(pt)
                });
                let (val_str, tone) = match val_opt {
                    Some(v) if v.is_error_value() => (format!("{v}"), "error"),
                    Some(v) if v.is_unknown() => (format!("{v}"), "unknown"),
                    Some(v) if v.width() > 1 => (format!("{v}"), "bus"),
                    Some(v) if v == Value::TRUE => ("1".into(), "high"),
                    Some(_) => ("0".into(), "low"),
                    None => ("—".into(), "unknown"),
                };
                let display = if lbl.is_empty() {
                    format!("{cname} ({}, {})", comp.location.x, comp.location.y)
                } else {
                    lbl.to_string()
                };
                signals.push(SignalStateRow {
                    label: display,
                    kind: cname.to_string(),
                    value: val_str,
                    tone: tone.to_string(),
                    coords: format!("{}, {}", comp.location.x, comp.location.y),
                });
            }
        }

        serde_json::to_string(&SimStatePayload {
            engine_state,
            auto_propagate,
            tick_hz: format!("{:.1} Hz", self.tick_hz),
            half_cycles: self.project.root_state.half_clock_cycles,
            sim_tick: self.project.root_state.sim_tick,
            sim_limit: self.project.file.options.sim_limit,
            circuit_name: self.project.current_circuit.clone(),
            signals,
        })
        .unwrap_or_else(|_| "{}".into())
    }

    pub fn set_inspector_attribute(&mut self, key: &str, raw_val: &str) -> Result<(), String> {
        let parse = |attrs: &AttributeSet| {
            let def = attrs.get_def(key).filter(|def| !def.hidden)
                .ok_or_else(|| format!("Property '{key}' is unavailable"))?;
            let value = match (&def.kind, raw_val) {
                (AttributeKind::Radix, "Bin") => "2",
                (AttributeKind::Radix, "Oct") => "8",
                (AttributeKind::Radix, "SignedDec") => "10signed",
                (AttributeKind::Radix, "UnsignedDec") => "10unsigned",
                (AttributeKind::Radix, "Hex") => "16",
                (AttributeKind::Radix, "Float") => "float",
                _ => raw_val,
            };
            let parsed = if matches!(def.kind, AttributeKind::HexU32) {
                let value = logisim_data::attribute::parse_hex_like_u64(value)
                    .map_err(|error| error.to_string())?;
                AttributeValue::HexU32(u32::try_from(value)
                    .map_err(|_| "Enter a hexadecimal value from 0 to 0xFFFFFFFF".to_string())?)
            } else {
                def.kind.parse(value).map_err(|error| error.to_string())?
            };
            if let AttributeValue::Double(number) = parsed {
                if !number.is_finite() {
                    return Err("Enter a finite number".to_string());
                }
            }
            Ok(parsed)
        };

        if let Some(&id) = self.canvas.selected_comps.first() {
            let cid = ComponentId(id);
            let circuit = self.project.current_circuit.clone();
            if let Some(component) = self.project.file.circuits.get(&circuit)
                .and_then(|circuit| circuit.get_component(cid))
            {
                let value = parse(&component.attrs)?;
                if component.attrs.get(key) == Some(&value) {
                    return Ok(());
                }
                let mut attrs = component.attrs.clone();
                attrs.set(key, value);
                component.factory.configure(&mut attrs, None);
                self.project.apply_edit(&circuit, |circuit| {
                    if let Some(component) = circuit.get_component_mut(cid) {
                        component.attrs = attrs;
                    }
                });
                return Ok(());
            }
        }
        if let ActiveTool::AddComponent { factory, attrs } = &mut self.canvas.tool {
            let value = parse(attrs)?;
            attrs.set(key, value);
            factory.configure(attrs, None);
            return Ok(());
        }
        Err("Select a component first".into())
    }

    pub fn open_inspector_special(&mut self, kind: &str) {
        let comp_id = self.canvas.selected_comps.first().copied();
        match kind {
            "mem" => {
                self.hex.target_comp_id = comp_id;
                self.hex.open = true;
            }
            "pla" => {
                if let Some(cid) = comp_id {
                    if let Some(comp) = self
                        .project
                        .file
                        .circuits
                        .get(&self.project.current_circuit)
                        .and_then(|c| c.get_component(ComponentId(cid)))
                    {
                        if let Some(AttributeValue::PlaTable(t)) = comp.attrs.get("table") {
                            self.pla_target_comp = Some(cid);
                            self.pla_text = t.to_standard_string();
                            self.dialog_status.clear();
                            self.pla_open = true;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // --- Combinational Analysis ---
    pub fn analyze_current(&mut self) {
        match analyze_circuit(&self.project, &self.project.current_circuit) {
            Ok(mut m) => {
                m.recompute_minimal_all();
                self.analyze.model = m;
                self.analyze.selected_out_col = 0;
                self.analyze.status = format!("Analyzed '{}'", self.project.current_circuit);
            }
            Err(e) => self.analyze.status = format!("Analyze error: {e}"),
        }
    }

    pub fn analyze_add_var(&mut self, is_input: bool, name: &str, width: u8) {
        let mut ins = self.analyze.model.inputs.clone();
        let mut outs = self.analyze.model.outputs.clone();
        let res = if is_input {
            ins.push(Var::new(name.trim(), width.clamp(1, 6)))
        } else {
            outs.push(Var::new(name.trim(), width.clamp(1, 6)))
        };
        if res.is_ok() {
            self.analyze.model.reset_variables(ins, outs);
            self.analyze.model.recompute_minimal_all();
        }
    }

    pub fn analyze_remove_var(&mut self, is_input: bool) {
        let mut ins = self.analyze.model.inputs.clone();
        let mut outs = self.analyze.model.outputs.clone();
        if is_input {
            if !ins.vars.is_empty() {
                ins.vars.pop();
            }
        } else if !outs.vars.is_empty() {
            outs.vars.pop();
        }
        self.analyze.model.reset_variables(ins, outs);
        self.analyze.model.recompute_minimal_all();
    }

    pub fn analyze_cycle_cell(&mut self, row: usize, col: usize) {
        let e = self.analyze.model.table.get(row, col);
        let nxt = match e {
            Entry::Zero => Entry::One,
            Entry::One => Entry::DontCare,
            Entry::DontCare | Entry::BusError | Entry::OscillateError => Entry::Zero,
        };
        self.analyze.model.table.set(row, col, nxt);
        self.analyze.model.recompute_minimal_all();
    }

    pub fn analyze_apply_expr(&mut self, expr_str: &str) {
        self.analyze.expr_input = expr_str.to_string();
        match parse_expression(expr_str) {
            Ok(expr) => {
                let col = self.analyze.selected_out_col;
                if col < self.analyze.model.expressions.len() {
                    self.analyze.model.expressions[col] = Some(expr);
                    self.analyze.model.apply_expression_to_table(col);
                    self.analyze.model.recompute_minimal_all();
                    self.analyze.status = "Expression applied".into();
                }
            }
            Err(e) => self.analyze.status = format!("Parse error: {e}"),
        }
    }

    pub fn analyze_set_format(&mut self, sop: bool) {
        if let Some(fmt) = self
            .analyze
            .model
            .output_formats
            .get_mut(self.analyze.selected_out_col)
        {
            *fmt = if sop {
                OutputFormat::SumOfProducts
            } else {
                OutputFormat::ProductOfSums
            };
        }
        self.analyze.model.recompute_minimal_all();
    }

    pub fn analyze_build(&mut self, name: &str, two_inputs_only: bool, nand_only: bool) {
        self.analyze.two_inputs_only = two_inputs_only;
        self.analyze.nand_only = nand_only;
        let cname = if name.trim().is_empty() {
            "analyzed"
        } else {
            name.trim()
        };
        self.analyze.synth_circuit_name = cname.to_string();
        match build_circuit(
            &self.analyze.model,
            cname,
            &self.project.registry,
            two_inputs_only,
            nand_only,
        ) {
            Ok(circ) => {
                let built = circ.name.clone();
                self.project.file.add_circuit(circ);
                self.project.mark_changed();
                self.switch_circuit(&built);
                self.canvas.selected_comps.clear();
                self.canvas.selected_wires.clear();
                self.analyze.status = format!("Built circuit '{built}'");
            }
            Err(e) => self.analyze.status = format!("Build error: {e}"),
        }
    }

    pub fn analyze_json(&self) -> String {
        #[derive(Serialize)]
        struct AnalyzePayload {
            status: String,
            in_names: Vec<String>,
            out_names: Vec<String>,
            selected_out_col: usize,
            rows: Vec<Vec<String>>,
            outputs: Vec<Vec<String>>,
            minimal_expr: String,
            is_sop: bool,
            kmap_rows: usize,
            kmap_cols: usize,
            kmap_cells: Vec<String>,
            kmap_groups: usize,
            expr_input: String,
            synth_circuit_name: String,
            two_inputs_only: bool,
            nand_only: bool,
        }
        let in_names = self.analyze.model.inputs.bit_names();
        let out_names = self.analyze.model.outputs.bit_names();
        let in_bits = in_names.len();
        let out_bits = out_names.len();
        let row_cnt = self.analyze.model.table.row_count().min(64);
        let mut rows = Vec::with_capacity(row_cnt);
        let mut outputs = Vec::with_capacity(row_cnt);
        for r in 0..row_cnt {
            rows.push(
                (0..in_bits)
                    .map(|c| {
                        if logisim_analyze::TruthTable::is_input_set(r, c, in_bits) {
                            "1".into()
                        } else {
                            "0".into()
                        }
                    })
                    .collect(),
            );
            outputs.push(
                (0..out_bits)
                    .map(|c| self.analyze.model.table.get(r, c).to_string())
                    .collect(),
            );
        }
        let minimal_expr = self
            .analyze
            .model
            .minimal_expressions
            .get(self.analyze.selected_out_col)
            .and_then(|e| e.as_ref())
            .map(|e| e.format(self.analyze.notation))
            .unwrap_or_default();
        let is_sop = self
            .analyze
            .model
            .output_formats
            .get(self.analyze.selected_out_col)
            .is_none_or(|f| *f == OutputFormat::SumOfProducts);

        let mut kmap_rows = 0;
        let mut kmap_cols = 0;
        let mut kmap_cells = Vec::new();
        let mut kmap_groups = 0;
        if (2..=4).contains(&in_bits) && self.analyze.selected_out_col < out_bits {
            kmap_rows = if in_bits >= 3 { 4 } else { 2 };
            kmap_cols = if in_bits >= 4 { 4 } else { 2 };
            let gray = [0usize, 1, 3, 2];
            let shift = if in_bits >= 4 { 2 } else { 1 };
            for gr in 0..kmap_rows {
                for gc in 0..kmap_cols {
                    let tt_idx = (gray[gr] << shift) | gray[gc];
                    kmap_cells.push(
                        self.analyze
                            .model
                            .table
                            .get(tt_idx, self.analyze.selected_out_col)
                            .to_string(),
                    );
                }
            }
            kmap_groups = compute_kmap_groups(
                &self.analyze.model.table,
                self.analyze.selected_out_col,
                &in_names,
                OutputFormat::SumOfProducts,
            )
            .len();
        }

        serde_json::to_string(&AnalyzePayload {
            status: self.analyze.status.clone(),
            in_names,
            out_names,
            selected_out_col: self.analyze.selected_out_col,
            rows,
            outputs,
            minimal_expr,
            is_sop,
            kmap_rows,
            kmap_cols,
            kmap_cells,
            kmap_groups,
            expr_input: self.analyze.expr_input.clone(),
            synth_circuit_name: self.analyze.synth_circuit_name.clone(),
            two_inputs_only: self.analyze.two_inputs_only,
            nand_only: self.analyze.nand_only,
        })
        .unwrap_or_else(|_| "{}".into())
    }

    // --- Chronogram ---
    pub fn chrono_auto_add(&mut self) {
        self.chrono.model.signals.clear();
        if let Some(circ) = self.project.file.circuits.get(&self.project.current_circuit) {
            let labels = assign_pin_labels(circ);
            for c in &circ.components {
                if matches!(
                    c.factory.special_kind(),
                    ComponentSpecialKind::Pin | ComponentSpecialKind::Clock
                ) {
                    let lbl = labels
                        .get(&c.id)
                        .cloned()
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| format!("{}@{}", c.factory.name(), c.location));
                    self.chrono.model.signals.push(SignalHistory::new(
                        SignalPath {
                            label: lbl,
                            state_idx: 0,
                            comp_id: c.id,
                            location: c.location,
                            radix: RadixOption::Hex,
                        },
                        4096,
                    ));
                }
            }
        }
        self.chrono.model.sample(&self.project.root_state, 1);
    }

    pub fn chrono_step(&mut self, half_ticks: usize) {
        for _ in 0..half_ticks {
            self.project.tick(1);
            self.chrono.model.sample(&self.project.root_state, 1);
        }
    }

    pub fn chrono_clear(&mut self) {
        self.chrono.model.clear_history();
        self.chrono.export_preview.clear();
    }

    pub fn chrono_json(&self) -> String {
        #[derive(Serialize)]
        struct ChronoPayload {
            signal_count: usize,
            elapsed: u64,
            export_preview: String,
        }
        serde_json::to_string(&ChronoPayload {
            signal_count: self.chrono.model.signals.len(),
            elapsed: self.chrono.model.elapsed,
            export_preview: self.chrono.export_preview.clone(),
        })
        .unwrap_or_else(|_| "{}".into())
    }

    // --- Hex Memory Editor ---
    pub fn hex_json(&mut self) -> String {
        #[derive(Serialize)]
        struct MemEntry {
            id: String,
            label: String,
            selected: bool,
        }
        #[derive(Serialize)]
        struct HexRow {
            addr: String,
            words: Vec<String>,
        }
        #[derive(Serialize)]
        struct HexPayload {
            memories: Vec<MemEntry>,
            io_path: String,
            status: String,
            rows: Vec<HexRow>,
        }
        let cname = self.project.current_circuit.clone();
        let mut mems = Vec::new();
        let mut ids = Vec::new();
        if let Some(circ) = self.project.file.circuits.get(&cname) {
            for c in &circ.components {
                if matches!(c.factory.name(), "RAM" | "ROM" | "DualRAM") {
                    let lbl = if c.label().is_empty() {
                        format!("{} @ {}", c.factory.name(), c.location)
                    } else {
                        format!("{} '{}'", c.factory.name(), c.label())
                    };
                    ids.push(c.id.0);
                    mems.push((c.id.0, lbl));
                }
            }
        }
        if self.hex.target_comp_id.is_none() || self.hex.target_comp_id.is_some_and(|id| !ids.contains(&id)) {
            self.hex.target_comp_id = ids.first().copied();
        }
        let entries = mems
            .into_iter()
            .map(|(id, label)| MemEntry {
                id: id.to_string(),
                label,
                selected: self.hex.target_comp_id == Some(id),
            })
            .collect();

        let mut rows = Vec::new();
        if let Some(cid) = self.hex.target_comp_id {
            if let Some(circ) = self.project.file.circuits.get(&cname) {
                if let Some(comp) = circ.get_component(ComponentId(cid)) {
                    let st = self
                        .project
                        .root_state
                        .nodes[0]
                        .component_states
                        .get(&comp.id)
                        .map(|b| b.as_ref());
                    if let Some(mc) = comp.factory.mem_contents(&comp.attrs, st) {
                        let total = mc.len().min(2048);
                        let hex_w = (mc.data_bits() as usize).div_ceil(4);
                        let mut r = 0usize;
                        while r < total {
                            let mut words = Vec::with_capacity(8);
                            for c in 0..8usize {
                                if r + c < total {
                                    words.push(format!("{:0w$X}", mc.get(r + c), w = hex_w));
                                }
                            }
                            rows.push(HexRow {
                                addr: format!("{r:04X}"),
                                words,
                            });
                            r += 8;
                        }
                    }
                }
            }
        }

        serde_json::to_string(&HexPayload {
            memories: entries,
            io_path: self.hex.io_path.clone(),
            status: self.hex.status.clone(),
            rows,
        })
        .unwrap_or_else(|_| "{}".into())
    }

    pub fn hex_load(&mut self, raw_path: &str) {
        let p = strip_file_uri(raw_path);
        self.hex.io_path = p.to_string_lossy().to_string();
        let cname = self.project.current_circuit.clone();
        if let Some(cid) = self.hex.target_comp_id {
            match std::fs::read_to_string(&p) {
                Ok(text) => {
                    if let Some(circ) = self.project.file.circuits.get_mut(&cname) {
                        if let Some(comp) = circ.get_component_mut(ComponentId(cid)) {
                            let st = self
                                .project
                                .root_state
                                .nodes[0]
                                .component_states
                                .get_mut(&comp.id)
                                .map(|b| b.as_mut());
                            if let Some(mc) = comp.factory.mem_contents_mut(&mut comp.attrs, st) {
                                match parse_hex_text(&text, mc) {
                                    Ok(_) => self.hex.status = format!("Loaded {}", p.display()),
                                    Err(e) => self.hex.status = format!("Error: {e}"),
                                }
                            }
                        }
                    }
                    self.project.root_state.nodes[0].mark_component_dirty(ComponentId(cid));
                    self.project.propagate();
                }
                Err(e) => self.hex.status = format!("Read error: {e}"),
            }
        }
    }

    pub fn hex_save(&mut self, raw_path: &str) {
        let p = strip_file_uri(raw_path);
        self.hex.io_path = p.to_string_lossy().to_string();
        let cname = self.project.current_circuit.clone();
        if let Some(cid) = self.hex.target_comp_id {
            if let Some(circ) = self.project.file.circuits.get(&cname) {
                if let Some(comp) = circ.get_component(ComponentId(cid)) {
                    let st = self
                        .project
                        .root_state
                        .nodes[0]
                        .component_states
                        .get(&comp.id)
                        .map(|b| b.as_ref());
                    if let Some(mc) = comp.factory.mem_contents(&comp.attrs, st) {
                        let out = save_hex_text(mc, HexFileFormat::WordsPlainV3);
                        match std::fs::write(&p, out) {
                            Ok(()) => self.hex.status = format!("Saved {}", p.display()),
                            Err(e) => self.hex.status = format!("Write error: {e}"),
                        }
                    }
                }
            }
        }
    }

    pub fn hex_set_word(&mut self, addr_str: &str, val_str: &str) {
        let cname = self.project.current_circuit.clone();
        if let (Some(cid), Ok(a), Ok(v)) = (
            self.hex.target_comp_id,
            u64::from_str_radix(addr_str.trim().trim_start_matches("0x").trim_start_matches("0X"), 16),
            u64::from_str_radix(val_str.trim().trim_start_matches("0x").trim_start_matches("0X"), 16),
        ) {
            if let Some(circ) = self.project.file.circuits.get_mut(&cname) {
                if let Some(comp) = circ.get_component_mut(ComponentId(cid)) {
                    let st = self
                        .project
                        .root_state
                        .nodes[0]
                        .component_states
                        .get_mut(&comp.id)
                        .map(|b| b.as_mut());
                    if let Some(mc) = comp.factory.mem_contents_mut(&mut comp.attrs, st) {
                        mc.set(a as usize, v);
                        self.hex.status = format!("Wrote [0x{a:X}] = 0x{v:X}");
                    }
                }
            }
            self.project.root_state.nodes[0].mark_component_dirty(ComponentId(cid));
            self.project.propagate();
        } else {
            self.hex.status = "Invalid hex address or value".into();
        }
    }

    pub fn hex_clear_zero(&mut self) {
        let cname = self.project.current_circuit.clone();
        if let Some(cid) = self.hex.target_comp_id {
            if let Some(circ) = self.project.file.circuits.get_mut(&cname) {
                if let Some(comp) = circ.get_component_mut(ComponentId(cid)) {
                    let st = self
                        .project
                        .root_state
                        .nodes[0]
                        .component_states
                        .get_mut(&comp.id)
                        .map(|b| b.as_mut());
                    if let Some(mc) = comp.factory.mem_contents_mut(&mut comp.attrs, st) {
                        mc.clear_zero();
                        self.hex.status = "Memory cleared to zero".into();
                    }
                }
            }
            self.project.root_state.nodes[0].mark_component_dirty(ComponentId(cid));
            self.project.propagate();
        }
    }

    // --- Test Vectors ---
    pub fn tv_run(&mut self, text: &str) {
        self.tv.text = text.to_string();
        self.tv.error.clear();
        self.tv.report = None;
        self.tv.traces.clear();
        self.tv.signal = 0;
        self.tv.cursor = 0;
        self.tv.marker = None;
        if self.tv.top != self.project.current_circuit || self.tv.revision != self.project.revision {
            self.tv.probes.clear();
        }
        self.tv.top = self.project.current_circuit.clone();
        self.tv.revision = self.project.revision;
        let result = TestVector::parse(text).map_err(|e| e.to_string()).and_then(|tv| {
            if tv.rows.is_empty() {
                return Err("No vector rows to run".into());
            }
            // Verification must not reset a live simulation or overwrite its memory.
            let mut sandbox = Project::new(self.project.file.clone(), self.project.registry.clone());
            sandbox.file.main_circuit = self.tv.top.clone();
            self.tv.snapshot = logisim_file::write_circ_str(&sandbox.file, None);
            let mut traces: Vec<_> = tv.columns.iter().map(|column| VectorTrace {
                instances: Vec::new(),
                name: column.name.clone(),
                location: Location::ORIGIN,
                samples: Vec::with_capacity(tv.rows.len()),
            }).collect();
            let mut probes = self.tv.probes.clone();
            let report = TestVectorRunner::run_observed(&mut sandbox, &self.tv.top, &tv,
                |index, location, value| {
                    traces[index].location = location;
                    traces[index].samples.push(value);
                }, |state| {
                    for probe in &mut probes {
                        let mut node = state.root();
                        for id in &probe.instances {
                            let child = node.substates.get(id)
                                .ok_or_else(|| format!("Missing instance for {}", probe.name))?;
                            node = state.node(*child);
                        }
                        probe.samples.push(node.value_at(probe.location));
                    }
                    Ok(())
                })?;
            traces.extend(probes);
            self.tv.traces = traces;
            Ok(report)
        });
        match result {
            Ok(report) => self.tv.report = Some(report),
            Err(error) => self.tv.error = error,
        }
    }

    pub fn focus_trace(&mut self, signal: usize, row: usize) -> bool {
        let Some(trace) = self.tv.traces.get(signal) else { return false };
        if self.tv.revision != self.project.revision || row >= trace.samples.len() {
            return false;
        }
        let loc = trace.location;
        let path = trace.instances.clone();
        self.tv.signal = signal;
        self.tv.cursor = row;
        self.switch_circuit(&self.tv.top.clone());
        for id in path { self.enter_instance(id); }
        let connectivity = &self.project.root_state.root().wires.connectivity;
        let circuit = &self.project.file.circuits[&self.project.current_circuit];
        self.canvas.selected_comps = circuit.components.iter()
            .filter(|c| c.location == loc).map(|c| c.id.0).collect();
        self.canvas.selected_wires = circuit.wires.iter().filter(|wire| {
            connectivity.point_to_bundle.get(&loc).is_some_and(|bundle|
                connectivity.point_to_bundle.get(&wire.e0) == Some(bundle))
        }).copied().collect();
        self.focus_world_point(loc.x, loc.y);
        true
    }

    pub fn test_vector_json(&self) -> String {
        #[derive(Serialize)]
        struct TvPayload {
            text: String,
            error: String,
            summary: String,
            passed: bool,
            failures: Vec<String>,
        }
        let (summary, passed, failures) = if let Some(rep) = &self.tv.report {
            (
                format!(
                    "{}/{} rows passed ({} failures)",
                    rep.passed_rows,
                    rep.total_rows,
                    rep.failures.len()
                ),
                rep.passed(),
                rep.failures
                    .iter()
                    .map(|f| {
                        format!(
                            "row {} (set={} seq={}) pin '{}': expected {}, actual {}",
                            f.row_index, f.set, f.seq, f.pin_name, f.expected, f.actual
                        )
                    })
                    .collect(),
            )
        } else {
            (String::new(), true, Vec::new())
        };
        serde_json::to_string(&TvPayload {
            text: self.tv.text.clone(),
            error: self.tv.error.clone(),
            summary,
            passed,
            failures,
        })
        .unwrap_or_else(|_| "{}".into())
    }

    // --- SoC Debugger ---
    pub fn soc_assemble(&mut self, arch: u8, src: &str) {
        self.soc.asm_arch = arch;
        self.soc.asm_source = src.to_string();
        let res = if arch == 0 {
            assemble_rv32im(src, 0).map(|p| {
                p.bytes
                    .chunks_exact(4)
                    .enumerate()
                    .map(|(i, c)| {
                        let w = u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
                        let addr = p.base_addr.wrapping_add((i * 4) as u32);
                        format!("0x{addr:04X}: {w:08X}  {}", disassemble_rv32im(w, addr))
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
        } else {
            assemble_nios2(src, 0).map(|p| {
                p.bytes
                    .chunks_exact(4)
                    .enumerate()
                    .map(|(i, c)| {
                        let w = u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
                        let addr = p.base_addr.wrapping_add((i * 4) as u32);
                        format!("0x{addr:04X}: {w:08X}  {}", disassemble_nios2(w, addr))
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
        };
        self.soc.asm_status = match res {
            Ok(s) => s,
            Err(e) => format!("Assemble error: {e}"),
        };
    }

    pub fn soc_json(&self) -> String {
        #[derive(Serialize)]
        struct CpuDump {
            title: String,
            regs: Vec<String>,
        }
        #[derive(Serialize)]
        struct SocPayload {
            asm_arch: u8,
            asm_source: String,
            asm_status: String,
            cpus: Vec<CpuDump>,
            vga_info: String,
        }
        let mut cpus = Vec::new();
        let mut vga_info = String::new();
        let node = self.project.root_state.node(StateId(0));
        if let Some(circ) = self.project.file.circuits.get(&self.project.current_circuit) {
            for c in &circ.components {
                if let Some(st) = node.component_states.get(&c.id) {
                    if let Some(rv) = st.as_any().downcast_ref::<Rv32imProcessorState>() {
                        cpus.push(CpuDump {
                            title: format!("RV32IM '{}' (PC = 0x{:08X})", c.label(), rv.pc),
                            regs: (0..32)
                                .map(|r| format!("{:>4}: {:08X}", reg_abi_name(r), rv.regs[r]))
                                .collect(),
                        });
                    } else if let Some(n2) = st.as_any().downcast_ref::<Nios2ProcessorState>() {
                        cpus.push(CpuDump {
                            title: format!("Nios II '{}' (PC = 0x{:08X})", c.label(), n2.pc),
                            regs: (0..32)
                                .map(|r| format!("r{r:02}: {:08X}", n2.regs[r]))
                                .collect(),
                        });
                    } else if let Some(vga) = st.as_any().downcast_ref::<SocVgaState>() {
                        vga_info = format!(
                            "SoC VGA Display ({}x{}) — {} pixels buffered",
                            vga.width,
                            vga.height,
                            vga.pixels_rgba.len() / 4
                        );
                    }
                }
            }
        }
        serde_json::to_string(&SocPayload {
            asm_arch: self.soc.asm_arch,
            asm_source: self.soc.asm_source.clone(),
            asm_status: self.soc.asm_status.clone(),
            cpus,
            vga_info,
        })
        .unwrap_or_else(|_| "{}".into())
    }

    // --- FPGA Commander ---
    pub fn fpga_load_board(&mut self, raw_path: &str) {
        let p = strip_file_uri(raw_path);
        self.fpga.board_path = p.to_string_lossy().to_string();
        match std::fs::read_to_string(&p)
            .map_err(|e| e.to_string())
            .and_then(|s| parse_board_xml(&s).map_err(|e| e.to_string()))
        {
            Ok(b) => {
                self.fpga.status = format!("Loaded board {} ({})", b.name, b.chip.family);
                self.fpga.loaded_board = Some(b);
            }
            Err(e) => self.fpga.status = format!("Board error: {e}"),
        }
    }

    pub fn fpga_run_drc(&mut self, vhdl: bool) {
        self.fpga.lang = if vhdl { HdlLanguage::Vhdl } else { HdlLanguage::Verilog };
        self.fpga.issues = run_drc_for_language(&self.project.file, &self.project.current_circuit, self.fpga.lang);
        self.fpga.status = format!("DRC finished: {} issues", self.fpga.issues.len());
    }

    pub fn fpga_generate(&mut self, vhdl: bool) {
        self.fpga.lang = if vhdl { HdlLanguage::Vhdl } else { HdlLanguage::Verilog };
        let res = generate_circuit_hdl(
            &self.project.file,
            &self.project.current_circuit,
            self.fpga.lang,
            self.fpga.loaded_board.as_ref(),
            self.prefs.vhdl_keywords_upper,
        );
        self.fpga.issues = res.drc_issues;
        self.fpga.generated_files = res.files;
        if let Some(first) = self.fpga.generated_files.keys().next() {
            self.fpga.selected_file = first.clone();
        }
        self.fpga.status = format!("Generated {} HDL files", self.fpga.generated_files.len());
    }

    pub fn fpga_write_files(&mut self, out_dir: &str) {
        let dir = strip_file_uri(out_dir);
        self.fpga.out_dir = dir.to_string_lossy().to_string();
        for (rel, txt) in &self.fpga.generated_files {
            let p = dir.join(rel);
            if let Some(parent) = p.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(p, txt);
        }
        self.fpga.status = format!("Wrote {} files to {}", self.fpga.generated_files.len(), dir.display());
    }

    pub fn fpga_json(&self) -> String {
        #[derive(Serialize)]
        struct IssueRow {
            severity: String,
            is_error: bool,
            text: String,
        }
        #[derive(Serialize)]
        struct FpgaPayload {
            board_path: String,
            out_dir: String,
            is_vhdl: bool,
            status: String,
            issues: Vec<IssueRow>,
            file_names: Vec<String>,
            selected_file: String,
            file_content: String,
        }
        let issues = self
            .fpga
            .issues
            .iter()
            .map(|i| IssueRow {
                severity: format!("{:?}", i.severity),
                is_error: matches!(i.severity, DrcSeverity::Fatal | DrcSeverity::Error),
                text: format!("[{:?}] {}: {}", i.severity, i.circuit_name, i.message),
            })
            .collect();
        let file_names: Vec<String> = self.fpga.generated_files.keys().cloned().collect();
        let file_content = self
            .fpga
            .generated_files
            .get(&self.fpga.selected_file)
            .cloned()
            .unwrap_or_default();
        serde_json::to_string(&FpgaPayload {
            board_path: self.fpga.board_path.clone(),
            out_dir: self.fpga.out_dir.clone(),
            is_vhdl: self.fpga.lang == HdlLanguage::Vhdl,
            status: self.fpga.status.clone(),
            issues,
            file_names,
            selected_file: self.fpga.selected_file.clone(),
            file_content,
        })
        .unwrap_or_else(|_| "{}".into())
    }

    // --- Stats / Prefs / PLA ---
    pub fn stats_json(&self) -> String {
        #[derive(Serialize)]
        struct StatRow {
            component: String,
            library: String,
            unique: usize,
            recursive: usize,
        }
        #[derive(Serialize)]
        struct StatsPayload {
            rows: Vec<StatRow>,
            total_unique_without: usize,
            total_recursive_without: usize,
            total_unique_with: usize,
            total_recursive_with: usize,
        }
        let stats = FileStatistics::compute(&self.project.file, &self.project.current_circuit);
        let rows = stats
            .rows
            .iter()
            .map(|r| StatRow {
                component: r.factory_name.clone(),
                library: r.library_name.clone(),
                unique: r.unique_count,
                recursive: r.recursive_count,
            })
            .collect();
        serde_json::to_string(&StatsPayload {
            rows,
            total_unique_without: stats.total_unique_without,
            total_recursive_without: stats.total_recursive_without,
            total_unique_with: stats.total_unique_with,
            total_recursive_with: stats.total_recursive_with,
        })
        .unwrap_or_else(|_| "{}".into())
    }

    pub fn prefs_json(&self) -> String {
        #[derive(Serialize)]
        struct PrefsPayload {
            dark_theme: bool,
            move_keep_connect: bool,
            show_halo: bool,
            vhdl_keywords_upper: bool,
            shaped_gates: bool,
            evolution_appearance: bool,
            sim_limit: u32,
        }
        serde_json::to_string(&PrefsPayload {
            dark_theme: self.prefs.dark_theme,
            move_keep_connect: self.prefs.move_keep_connect,
            show_halo: self.prefs.show_halo,
            vhdl_keywords_upper: self.prefs.vhdl_keywords_upper,
            shaped_gates: self.prefs.gate_shape == GateShape::Shaped,
            evolution_appearance: self.prefs.default_appearance == CircuitAppearanceKind::Evolution,
            sim_limit: self.project.file.options.sim_limit,
        })
        .unwrap_or_else(|_| "{}".into())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prefs_update(
        &mut self,
        dark_theme: bool,
        move_keep_connect: bool,
        show_halo: bool,
        vhdl_keywords_upper: bool,
        shaped_gates: bool,
        evolution_appearance: bool,
        sim_limit: u32,
    ) {
        if self.prefs.dark_theme != dark_theme {
            self.prefs.set_dark_theme(dark_theme);
        }
        self.prefs.move_keep_connect = move_keep_connect;
        self.prefs.show_halo = show_halo;
        self.prefs.vhdl_keywords_upper = vhdl_keywords_upper;
        self.prefs.gate_shape = if shaped_gates {
            GateShape::Shaped
        } else {
            GateShape::Rectangular
        };
        self.prefs.default_appearance = if evolution_appearance {
            CircuitAppearanceKind::Evolution
        } else {
            CircuitAppearanceKind::Classic
        };
        self.project.file.options.sim_limit = sim_limit.clamp(50, 50_000);
    }

    pub fn apply_pla(&mut self, text: &str) -> bool {
        self.pla_text = text.to_string();
        if let Some(cid) = self.pla_target_comp {
            let cname = self.project.current_circuit.clone();
            let mut result_msg = String::new();
            let mut ok = false;
            self.project.apply_edit(&cname, |circ| {
                if let Some(comp) = circ.get_component_mut(ComponentId(cid)) {
                    let iw = comp.attrs.get_width("in_width", BitWidth::create(2)).width();
                    let ow = comp.attrs.get_width("out_width", BitWidth::create(2)).width();
                    match PlaTable::parse(iw, ow, text) {
                        Ok(table) => {
                            let row_count = table.rows.len();
                            comp.attrs.set("table", AttributeValue::PlaTable(table));
                            ok = true;
                            result_msg = format!("Applied PLA truth table ({row_count} row(s)).");
                        }
                        Err(e) => {
                            result_msg = format!("Error: {e}");
                        }
                    }
                } else {
                    result_msg = "Error: Target PLA component no longer exists in circuit.".into();
                }
            });
            self.dialog_status = result_msg;
            return ok;
        }
        self.dialog_status = "Error: Select a PLA component first to edit its table.".into();
        false
    }

    // --- LTspice / Analog & Mixed-Signal SPICE Engine ---
    pub fn spice_run(&mut self, analysis_cmd: &str, backend_str: &str) {
        let trimmed_cmd = analysis_cmd.trim();
        if !trimmed_cmd.is_empty() {
            self.spice.analysis_cmd = trimmed_cmd.to_string();
        }
        let backend = SolverBackend::parse(if backend_str.trim().is_empty() {
            &self.spice.backend
        } else {
            backend_str
        });
        self.spice.backend = backend.as_str().to_string();

        let mut opts = SpiceRunOptions {
            backend,
            digital_vdd: 5.0,
            analysis_override: None,
        };
        let cmd = self.spice.analysis_cmd.trim().to_string();
        if !cmd.is_empty() && !cmd.eq_ignore_ascii_case("auto") {
            let dot_cmd = if cmd.starts_with('.') { cmd } else { format!(".{cmd}") };
            opts.analysis_override = Some(dot_cmd);
        }
        let base_dir = self
            .project
            .file
            .file_path
            .as_deref()
            .and_then(|p| p.parent())
            .map(PathBuf::from);

        match run_project_spice(&mut self.project, base_dir.as_deref(), &opts) {
            Ok((extracted, report)) => {
                self.spice.netlist_text = extracted.deck;
                self.store_spice_report(report);
                self.log_console("info", "LTspice", self.spice.status.clone());
            }
            Err(e) => {
                self.spice_store_error(&e.to_string());
                self.log_console("error", "LTspice", self.spice.status.clone());
            }
        }
    }

    pub fn spice_simulate_deck(&mut self, deck: &str, backend_str: &str) {
        let backend = SolverBackend::parse(backend_str);
        self.spice.backend = backend.as_str().to_string();
        let base_dir = self
            .project
            .file
            .file_path
            .as_deref()
            .and_then(|p| p.parent())
            .map(PathBuf::from);
        match simulate_netlist(deck, base_dir.as_deref(), backend) {
            Ok(report) => {
                self.spice.netlist_text = deck.to_string();
                self.store_spice_report(report);
                self.log_console("info", "LTspice", self.spice.status.clone());
            }
            Err(e) => {
                self.spice_store_error(&e.to_string());
                self.log_console("error", "LTspice", self.spice.status.clone());
            }
        }
    }

    pub fn spice_import_asc(&mut self, raw_path: &str) -> bool {
        let path = strip_file_uri(raw_path);
        match import_asc_file(&path, &self.project.registry) {
            Ok(pf) => {
                self.prefs.record_recent_file(path.to_string_lossy().to_string());
                self.checkpoint = None;
                self.spice = Default::default();
                self.fpga = Default::default();
                self.clipboard = Default::default();
                self.tv = TestVectorState::default();
                self.project = Project::new(pf, self.project.registry.clone());
                self.canvas.selected_comps.clear();
                self.canvas.selected_wires.clear();
                self.open_tabs = self.project.file.circuit_order.clone();
                self.instances.clear();
                self.circuit_stack = vec![self.project.current_circuit.clone()];
                self.status_msg = format!("Imported LTspice {}", path.display());
                self.spice.status = self.status_msg.clone();
                self.log_console("info", "LTspice", self.status_msg.clone());
                true
            }
            Err(e) => {
                self.spice_store_error(&e.to_string());
                false
            }
        }
    }

    pub fn spice_export_asc(&mut self, raw_path: &str) -> bool {
        let path = strip_file_uri(raw_path);
        let Some(circ) = self.project.file.circuits.get(&self.project.current_circuit) else {
            return false;
        };
        let asc = export_circuit_to_asc(circ);
        match std::fs::write(&path, asc) {
            Ok(()) => {
                self.status_msg = format!("Exported LTspice {}", path.display());
                self.spice.status = self.status_msg.clone();
                true
            }
            Err(e) => {
                self.spice_store_error(&e.to_string());
                false
            }
        }
    }

    pub fn spice_export_netlist(&mut self, raw_path: &str) -> bool {
        let path = strip_file_uri(raw_path);
        let Some(circ) = self.project.file.circuits.get(&self.project.current_circuit) else {
            return false;
        };
        let opts = SpiceRunOptions::default();
        match extract_spice_netlist(circ, Some(&self.project.root_state), &opts) {
            Ok(ext) => {
                self.spice.netlist_text = ext.deck.clone();
                match std::fs::write(&path, &ext.deck) {
                    Ok(()) => {
                        self.status_msg = format!("Exported SPICE netlist {}", path.display());
                        self.spice.status = self.status_msg.clone();
                        true
                    }
                    Err(e) => {
                        self.spice_store_error(&e.to_string());
                        false
                    }
                }
            }
            Err(e) => {
                self.spice_store_error(&e.to_string());
                false
            }
        }
    }

    pub fn spice_load_raw(&mut self, raw_path: &str) -> bool {
        let path = strip_file_uri(raw_path);
        match read_raw_file(&path) {
            Ok(res) => {
                let rep = SpiceSimulationReport {
                    backend_used: "rawfile",
                    normalized_deck: String::new(),
                    result: res,
                    step_labels: Vec::new(),
                    measurements: Vec::new(),
                    warnings: Vec::new(),
                    console_log: vec![format!("Loaded {}", path.display())],
                };
                self.spice.netlist_text.clear();
                self.store_spice_report(rep);
                true
            }
            Err(e) => {
                self.spice_store_error(&e.to_string());
                false
            }
        }
    }

    pub fn spice_export_raw(&mut self, path: &str) -> bool {
        self.export_spice_result(path, false)
    }

    pub fn spice_export_csv(&mut self, path: &str) -> bool {
        self.export_spice_result(path, true)
    }

    fn export_spice_result(&mut self, path: &str, csv: bool) -> bool {
        use std::io::Write;
        let result = (|| -> anyhow::Result<()> {
            let report = self.spice.report.as_ref()
                .ok_or_else(|| anyhow::anyhow!("Run an analysis or load a RAW file first"))?;
            let bytes = if csv {
                write_csv_bytes(&report.result)?
            } else {
                write_raw_binary(&report.result, &self.project.current_circuit)?
            };
            let path = strip_file_uri(path);
            let mut temp = tempfile::NamedTempFile::new_in(path.parent()
                .filter(|p| !p.as_os_str().is_empty()).unwrap_or(std::path::Path::new(".")))?;
            temp.write_all(&bytes)?;
            temp.as_file().sync_all()?;
            temp.persist_noclobber(path)?;
            Ok(())
        })();
        match result {
            Ok(()) => {
                self.spice.status = format!("Exported {path}");
                self.dialog_status.clear();
                true
            }
            Err(error) => {
                self.dialog_status = error.to_string();
                self.spice.status = format!("Export failed: {error}");
                false
            }
        }
    }

    pub fn spice_json(&self) -> String {
        #[derive(Serialize)]
        struct SpiceUiPayload {
            open: bool,
            analysis_cmd: String,
            backend: String,
            ngspice_available: bool,
            status: String,
            netlist: String,
            measurements: String,
            summary: serde_json::Value,
        }
        let summary_val = if self.spice.summary_json.is_empty() {
            serde_json::to_value(SpiceSummaryJson::default()).unwrap_or_default()
        } else {
            serde_json::from_str(&self.spice.summary_json).unwrap_or_default()
        };
        serde_json::to_string(&SpiceUiPayload {
            open: self.spice.open,
            analysis_cmd: self.spice.analysis_cmd.clone(),
            backend: self.spice.backend.clone(),
            ngspice_available: self.spice.ngspice_available,
            status: self.spice.status.clone(),
            netlist: self.spice.netlist_text.clone(),
            measurements: self.spice.measurement_text.clone(),
            summary: summary_val,
        })
        .unwrap_or_else(|_| "{}".into())
    }

    pub(crate) fn store_spice_report(&mut self, report: SpiceSimulationReport) {
        let sum = report.to_json_summary();
        self.spice.measurement_text = format_step_table(&report);
        self.spice.trace_view = None;
        self.spice.report = Some(report);
        self.dialog_status.clear();
        self.spice.status = sum.analysis_summary.clone();
        self.status_msg = format!("LTspice: {}", sum.analysis_summary);
        self.spice.summary_json = serde_json::to_string(&sum).unwrap_or_else(|_| "{}".into());
    }

    pub(crate) fn spice_store_error(&mut self, err: &str) {
        self.spice.status = format!("SPICE error: {err}");
        self.status_msg = self.spice.status.clone();
        self.dialog_status = err.to_string();
        if self.spice.report.is_some() {
            self.spice.status.push_str(" · Showing previous result");
            return;
        }
        let sum = SpiceSummaryJson {
            backend: self.spice.backend.clone(),
            ok: false,
            error: err.to_string(),
            ..Default::default()
        };
        self.spice.summary_json = serde_json::to_string(&sum).unwrap_or_else(|_| "{}".into());
    }

    pub fn diagnostics_report(&self) -> (usize, Vec<DiagnosticRow>) {
        let mut items = Vec::new();
        let state_node = self.project.root_state.node(StateId(0));

        if self.project.simulator.propagator.is_oscillating() {
            for &(sid, loc) in self.project.simulator.propagator.oscillating_points() {
                if sid == StateId(0) {
                    items.push(DiagnosticRow {
                        severity: "error".into(),
                        code: "ERC-OSC".into(),
                        source: format!("Net @({}, {})", loc.x, loc.y),
                        message: "Oscillation detected at net node; simulation halted".into(),
                        x: loc.x,
                        y: loc.y,
                        has_loc: true,
                    });
                }
            }
        }

        if let Some(circ) = self.project.file.circuits.get(&self.project.current_circuit) {
            let wire_touches = |loc: logisim_data::Location| -> bool {
                circ.wires.iter().any(|w| {
                    (w.e0.x == w.e1.x && w.e0.x == loc.x && loc.y >= w.e0.y.min(w.e1.y) && loc.y <= w.e0.y.max(w.e1.y))
                        || (w.e0.y == w.e1.y && w.e0.y == loc.y && loc.x >= w.e0.x.min(w.e1.x) && loc.x <= w.e0.x.max(w.e1.x))
                })
            };

            // Width mismatch bundles
            for (idx, b) in state_node.wires.connectivity.bundles.iter().enumerate() {
                if !b.valid {
                    if let Some(&loc) = state_node
                        .wires
                        .connectivity
                        .point_to_bundle
                        .iter()
                        .find_map(|(p, &bi)| (bi == idx).then_some(p))
                    {
                        items.push(DiagnosticRow {
                            severity: "error".into(),
                            code: "ERC-WID".into(),
                            source: format!("Net @({}, {})", loc.x, loc.y),
                            message: "Incompatible bit widths connected on wire bundle".into(),
                            x: loc.x,
                            y: loc.y,
                            has_loc: true,
                        });
                    }
                }
            }

            // Contention & unconnected gate inputs
            for comp in &circ.components {
                let ports = comp.factory.ports(&comp.attrs);
                let lib = comp.factory.library_id();
                for (pidx, p) in ports.iter().enumerate() {
                    let loc = comp.location.translate(p.location.x, p.location.y);
                    let val = state_node.value_at(loc);
                    if val.is_error_value() {
                        items.push(DiagnosticRow {
                            severity: "error".into(),
                            code: "ERC-ERR".into(),
                            source: format!("{} ({},{})", comp.factory.name(), loc.x, loc.y),
                            message: format!("Pin {} carries contention/error state ({val})", pidx),
                            x: loc.x,
                            y: loc.y,
                            has_loc: true,
                        });
                    } else if lib == "Gates" && p.kind.is_input() && !wire_touches(loc) {
                        let another_comp_here = circ.components.iter().any(|other| {
                            other.id != comp.id
                                && other
                                    .factory
                                    .ports(&other.attrs)
                                    .iter()
                                    .any(|op| other.location.translate(op.location.x, op.location.y) == loc)
                        });
                        if !another_comp_here {
                            items.push(DiagnosticRow {
                                severity: "warning".into(),
                                code: "ERC-FLT".into(),
                                source: format!("{} ({},{})", comp.factory.name(), comp.location.x, comp.location.y),
                                message: format!("Unconnected input pin at ({}, {})", loc.x, loc.y),
                                x: loc.x,
                                y: loc.y,
                                has_loc: true,
                            });
                        }
                    }
                }
            }
            for issue in validate_analog_erc(circ) {
                items.push(DiagnosticRow {
                    severity: issue.severity,
                    code: issue.code,
                    source: issue.source,
                    message: issue.message,
                    x: issue.x,
                    y: issue.y,
                    has_loc: issue.has_loc,
                });
            }
        }

        let issue_count = items.len();
        (issue_count, items)
    }

    pub fn diagnostics_json(&self) -> String {
        #[derive(Serialize)]
        struct DiagnosticsPayload {
            error_count: usize,
            warning_count: usize,
            total_count: usize,
            summary: String,
            items: Vec<DiagnosticRow>,
        }
        let (total_count, items) = self.diagnostics_report();
        let error_count = items.iter().filter(|i| i.severity == "error").count();
        let warning_count = items.iter().filter(|i| i.severity == "warning").count();
        let summary = if total_count == 0 {
            format!("ERC clean — 0 errors, 0 warnings on '{}'", self.project.current_circuit)
        } else {
            format!("{error_count} error(s), {warning_count} warning(s) on '{}'", self.project.current_circuit)
        };
        serde_json::to_string(&DiagnosticsPayload {
            error_count,
            warning_count,
            total_count,
            summary,
            items,
        })
        .unwrap_or_else(|_| r#"{"error_count":0,"warning_count":0,"total_count":0,"summary":"","items":[]}"#.into())
    }

    pub fn console_json(&self) -> String {
        serde_json::to_string(&self.console_entries).unwrap_or_else(|_| "[]".into())
    }

    pub fn command_items_json(&self, query: &str) -> String {
        #[derive(Serialize)]
        struct CmdEntry {
            kind: String,    // "action" | "component"
            key: String,     // action id OR "lib::name"
            title: String,
            subtitle: String,
            icon: String,
        }
        let q = query.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        let actions = [
            ("mode:edit", "Switch to Edit / Select Tool", "Drafting Tool (Esc)", "edit"),
            ("mode:wire", "Switch to Wire Tool", "Drafting Tool (W)", "wire"),
            ("mode:poke", "Switch to Poke Tool", "Simulation Probe", "poke"),
            ("mode:text", "Switch to Text Label Tool", "Annotation Tool", "text"),
            ("opt:grid", "Toggle Coordinate Grid", "Canvas Display", "grid"),
            ("opt:rulers", "Toggle World Coordinate Rulers", "Canvas Display", "ruler"),
            ("opt:sheet", "Toggle ISO Sheet Frame & Title Block", "Canvas Display", "sheet_frame"),
            ("opt:crosshair", "Toggle Drafting Crosshair", "Canvas Display", "crosshair"),
            ("view:fit", "Fit Circuit to Viewport", "Viewport Navigation", "fit"),
            ("view:theme", "Toggle Light / Dark Drafting Theme", "Workbench Theme", if self.prefs.dark_theme { "sun" } else { "moon" }),
            ("view:shape", "Toggle ANSI / IEC Gate Shapes", "Gate Standard", "gate_and"),
            ("dock:waveforms", "Open Bottom Waveforms Dock", "Workbench Dock", "chrono"),
            ("dock:diagnostics", "Run ERC Diagnostics Check", "Electrical Rules Check", "drc"),
            ("dock:vectors", "Open Test Vectors Runner", "Verification", "binary"),
            ("dock:console", "Open Workbench Console Log", "Diagnostics", "terminal"),
            ("dlg:analyze", "Open Combinational Analysis...", "Truth Table & K-Map", "analyze"),
            ("dlg:chrono", "Open Chronogram Window...", "Timing Waveform & Export", "chrono"),
            ("dlg:hex", "Open Hex Memory Editor...", "ROM / RAM Editor", "reg"),
            ("dlg:tv", "Open Test Vector Runner...", "Truth Vector Verification", "binary"),
            ("dlg:fpga", "Open FPGA Commander...", "DRC, VHDL/Verilog, Board XML", "drc"),
            ("dlg:soc", "Open SoC CPU Debugger...", "RV32IM / Nios II Disassembler", "cpu"),
            ("dlg:stats", "Open Project Statistics...", "Hierarchical Component Counts", "chip"),
            ("dlg:pla", "Open PLA Truth Table Editor...", "Selected PLA Matrix", "grid"),
            ("dlg:spice", "Run LTspice / Analog SPICE Analysis", "OP / DC / AC / Transient / Step", "chrono"),
            ("dlg:prefs", "Open Workbench Preferences...", "Configuration", "settings"),
        ];
        for (key, title, sub, icon) in actions {
            if q.is_empty() || title.to_ascii_lowercase().contains(&q) || sub.to_ascii_lowercase().contains(&q) {
                out.push(CmdEntry {
                    kind: "action".into(),
                    key: key.into(),
                    title: title.into(),
                    subtitle: sub.into(),
                    icon: icon.into(),
                });
            }
        }
        for lid in self.project.registry.library_ids() {
            for tname in self.project.registry.tools_in_library(lid) {
                if q.is_empty() || tname.to_ascii_lowercase().contains(&q) || lid.to_ascii_lowercase().contains(&q) {
                    out.push(CmdEntry {
                        kind: "component".into(),
                        key: format!("{lid}::{tname}"),
                        title: tname.clone(),
                        subtitle: format!("Place component · {lid}"),
                        icon: component_icon_key(lid, tname).into(),
                    });
                }
            }
        }
        out.truncate(30);
        serde_json::to_string(&out).unwrap_or_else(|_| "[]".into())
    }
}
