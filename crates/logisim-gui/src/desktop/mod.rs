mod text_edit;
use text_edit::TextSelection;
mod icons;
mod paint;
mod schematic;
mod sidebar;
mod theme;
mod tools;
mod window;

use theme::Theme;

use crate::{CanvasKey, IdeController, MouseBtn};
use gpui::{
    canvas, div, prelude::*, px, size, App, Application, Bounds, ClickEvent, ContentMask, Context,
    Div, FocusHandle, KeyDownEvent, MouseButton, PathPromptOptions, Pixels, Point, PromptLevel,
    Render, Stateful, Window, WindowBounds, WindowOptions,
};
use logisim_data::prefs::AppPreferences;
use serde::Deserialize;
use std::{collections::HashSet, path::PathBuf, time::Duration};

pub(super) fn launch(files: Vec<PathBuf>, prefs: AppPreferences) -> anyhow::Result<()> {
    let mut prefs = prefs;
    let previous_canvas_colors = [
        logisim_data::Color::rgb(43, 43, 43),
        logisim_data::Color::rgb(16, 22, 30),
    ];
    if prefs.dark_theme && previous_canvas_colors.contains(&prefs.colors.canvas_bg) {
        prefs.colors.canvas_bg = logisim_data::prefs::ThemeColors::dark().canvas_bg;
    }
    let result = std::rc::Rc::new(std::cell::RefCell::new(Ok(())));
    let launch_result = result.clone();
    Application::new()
        .with_assets(icons::Icons)
        .run(move |cx: &mut App| {
            cx.set_global(Theme::new(prefs.dark_theme));
            // GPUI already stops both Linux event loops on last-window removal.
            // Calling quit here re-enters X11 while it owns the client borrow.
            #[cfg(not(target_os = "linux"))]
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let mut files = files.into_iter().map(Some).peekable();
            let empty = files.peek().is_none();
            for path in files.chain(empty.then_some(None)) {
                let opened = open_window(path.as_slice(), prefs.clone(), cx);
                if let Err(error) = opened {
                    *launch_result.borrow_mut() = Err(error);
                }
            }
            if cx.windows().is_empty() {
                cx.quit();
            } else {
                cx.activate(false);
            }
        });
    result.replace(Ok(()))
}

fn open_window(files: &[PathBuf], prefs: AppPreferences, cx: &mut App) -> anyhow::Result<()> {
    let bounds = Bounds::centered(
        None,
        size(
            px(prefs.window_width as f32),
            px(prefs.window_height as f32),
        ),
        cx,
    );
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(640.), px(480.))),
            window_decorations: Some(gpui::WindowDecorations::Client),
            app_id: Some("dev.logisim.evolution".into()),
            ..Default::default()
        },
        |window, cx| cx.new(|cx| Workbench::new(files, prefs, window, cx)),
    )?;
    Ok(())
}

#[derive(Clone, Copy)]
enum Command {
    New,
    Open,
    Save,
    SaveAs,
    Recover,
    Quit,
    Step,
    Reset,
    Frequency(f32),
    Preferences,
    TestVector,
    Soc,
    Fpga,
    MoveCircuitUp,
    MoveCircuitDown,
    SetMain,
    Undo,
    Redo,
    Copy,
    Cut,
    Paste,
    Duplicate,
    SelectAll,
    Delete,
    Rotate,
    AddCircuit,
    Tick,
    Cycle,
    AutoTick,
    Grid,
    Crosshair,
    Rulers,
    Mode(&'static str),
    ZoomIn,
    ZoomOut,
    Fit,
    About,
    Filter,
    FullScreen,
    Spice,
    Minimize,
    Maximize,
    ToggleTheme,
    SetZoom(u16),
    Analyze,
    Chronogram,
    Statistics,
    ToggleSidebar,
    PreviousCircuit,
    NextCircuit,
}

#[derive(Deserialize)]
struct Attribute {
    key: String,
    label: String,
    kind: String,
    value: String,
    options: Vec<String>,
}

#[derive(Deserialize, Default)]
struct Inspector {
    target_name: String,
    target_subtitle: String,
    groups: Vec<PropertyGroup>,
}

#[derive(Deserialize)]
struct PropertyGroup {
    title: String,
    rows: Vec<Attribute>,
}

#[derive(Deserialize, Default)]
struct SignalState {
    signals: Vec<Signal>,
}

#[derive(Deserialize)]
struct Signal {
    label: String,
    value: String,
}

use crate::synthesis::VerilogAction;

#[derive(Clone)]
enum EntryTarget {
    Circuit,
    SpiceAnalysis,
    SpiceDeck,
    SpiceRaw,
    SaveRaw,
    SaveCsv,
    Attribute(String),
    OpenPath,
    SavePath(Option<Command>),
    FpgaBoard,
    FpgaOutput,
    VerilogSource(VerilogAction),
    VerilogTop(VerilogAction),
    BuildProfile,
    BuildSources {
        board: String,
        label: &'static str,
    },
    BuildTop {
        board: String,
        label: &'static str,
        sources: Vec<PathBuf>,
    },
    BuildOutput {
        board: String,
        label: &'static str,
        sources: Vec<PathBuf>,
        top: String,
    },
    HexWord(String),
    VectorPath,
    RunOutput,
    AssemblyPath,
    PlaPath,
}

struct Entry {
    target: EntryTarget,
    label: String,
    text: String,
    error: Option<String>,
    options: Vec<String>,
    selection: TextSelection,
}

struct Workbench {
    editor: IdeController,
    focus: FocusHandle,
    overlay_focus: FocusHandle,
    circuit_tab_scroll: gpui::ScrollHandle,
    circuit_tab_focus: Vec<FocusHandle>,
    placement_scroll: gpui::ScrollHandle,
    placement_focus: Vec<(FocusHandle, usize)>,
    inspector_scroll: gpui::ScrollHandle,
    inspector_fields: Vec<(FocusHandle, usize)>,
    revealed_tab: Option<(String, usize, Pixels)>,
    viewport: Bounds<Pixels>,
    fit_on_layout: bool,
    raster_images: paint::RasterImages,
    expanded: HashSet<String>,
    menu: Option<window::Popup>,
    build_scroll: gpui::ScrollHandle,
    popup_scroll: gpui::ScrollHandle,
    popup_focus: Vec<FocusHandle>,
    resizing: Option<sidebar::Divider>,
    zoom_drag: bool,
    filter_focus: FocusHandle,
    filter_selection: TextSelection,
    zoom_track: Bounds<Pixels>,
    entry: Option<Entry>,
    simulation_tab: bool,
    state_tab: bool,
    confirm_discard: Option<Command>,
    pointer_button: Option<MouseBtn>,
    keyboard_cursor: Option<logisim_data::Location>,
    ticker: Option<gpui::Task<()>>,
    _autosave: Option<gpui::Task<()>>,
    spice_timer: Option<gpui::Task<()>>,
    synthesis_timer: Option<gpui::Task<()>>,
    build_timer: Option<gpui::Task<()>>,
    tool_window: Option<tools::ToolWindow>,
}

impl Workbench {
    fn new(
        files: &[PathBuf],
        prefs: AppPreferences,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window);
        let view = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            view.update(cx, |this, cx| {
                if !this.editor.project.dirty {
                    this.save_window_size(window);
                    return true;
                }
                this.request_discard(Command::Quit, window, cx);
                false
            })
            .unwrap_or(true)
        });
        let mut editor = IdeController::new(files, prefs);
        let autosave = editor.prefs.autosave_enabled.then(|| {
            let timer = cx.background_executor().clone();
            let interval = Duration::from_secs(editor.prefs.autosave_interval_secs.clamp(1, 86400));
            cx.spawn(async move |view, cx| loop {
                timer.timer(interval).await;
                if view
                    .update(cx, |this, cx| {
                        if let Err(error) = this.editor.autosave() {
                            this.editor.status_msg = format!("Autosave failed: {error}");
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            })
        });
        editor.tick_hz = 1.;
        editor.canvas.show_sheet_frame = false;
        editor.canvas.show_grid = editor.prefs.workspace.show_grid;
        editor.canvas.show_crosshair = editor.prefs.workspace.show_crosshair;
        editor.canvas.show_rulers = editor.prefs.workspace.show_rulers;
        editor.sidebar_visible = editor.prefs.workspace.sidebar_visible;
        let workspace = &mut editor.prefs.workspace;
        workspace.sidebar_width = workspace.sidebar_width.clamp(150., 1024.);
        workspace.inspector_width = workspace.inspector_width.clamp(200., 1024.);
        workspace.sidebar_split = workspace.sidebar_split.clamp(0.20, 0.72);
        Self {
            editor,
            focus,
            overlay_focus: cx.focus_handle().tab_index(100).tab_stop(false),
            circuit_tab_scroll: gpui::ScrollHandle::new(),
            circuit_tab_focus: Vec::new(),
            placement_scroll: gpui::ScrollHandle::new(),
            placement_focus: Vec::new(),
            inspector_scroll: gpui::ScrollHandle::new(),
            inspector_fields: Vec::new(),
            revealed_tab: None,
            viewport: Bounds::default(),
            fit_on_layout: !files.is_empty(),
            raster_images: paint::RasterImages::default(),
            expanded: HashSet::new(),
            menu: None,
            build_scroll: gpui::ScrollHandle::new(),
            popup_scroll: gpui::ScrollHandle::new(),
            popup_focus: Vec::new(),
            resizing: None,
            zoom_drag: false,
            filter_focus: cx.focus_handle().tab_stop(true),
            filter_selection: TextSelection::default(),
            zoom_track: Bounds::default(),
            entry: None,
            simulation_tab: false,
            state_tab: false,
            confirm_discard: None,
            pointer_button: None,
            keyboard_cursor: None,
            ticker: None,
            _autosave: autosave,
            spice_timer: None,
            synthesis_timer: None,
            build_timer: None,
            tool_window: None,
        }
    }

    fn save_window_size(&self, window: &Window) {
        let WindowBounds::Windowed(bounds) = window.inner_window_bounds() else {
            return;
        };
        let mut prefs = AppPreferences::load_or_default();
        prefs.window_width = f32::from(bounds.size.width).round() as u32;
        prefs.window_height = f32::from(bounds.size.height).round() as u32;
        if let Err(error) = prefs.save() {
            eprintln!("Could not save window size: {error}");
        }
    }

    fn persist_preferences(&mut self, update: impl FnOnce(&mut AppPreferences)) {
        let mut prefs = AppPreferences::load_or_default();
        update(&mut prefs);
        if let Err(error) = prefs.save() {
            self.editor.status_msg = format!("Could not save preferences: {error}");
        }
    }

    fn command(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window);
        self.menu = None;
        match command {
            Command::Open | Command::Quit if self.editor.project.dirty => {
                self.request_discard(command, window, cx);
            }
            Command::New | Command::Open | Command::Quit => {
                self.replace_project(command, window, cx)
            }
            Command::Recover => match self.editor.recover() {
                Ok(()) => self.fit_on_layout = true,
                Err(error) => {
                    Self::show_file_error(window, cx, "Recovery unavailable", &error.to_string())
                }
            },
            Command::Save if self.editor.has_saved_path() => {
                if !self.editor.save_current() {
                    Self::show_file_error(
                        window,
                        cx,
                        "Could not save the circuit",
                        &self.editor.dialog_status,
                    );
                }
            }
            Command::Save | Command::SaveAs => self.save_as(None, window, cx),
            Command::Undo => {
                self.editor.project.undo();
            }
            Command::Redo => {
                self.editor.project.redo();
            }
            Command::Copy => {
                self.editor.copy_selection();
            }
            Command::Cut => {
                if self.editor.copy_selection() {
                    self.editor
                        .canvas
                        .delete_selection(&mut self.editor.project);
                }
            }
            Command::Paste => self.editor.paste_selection(),
            Command::Duplicate => {
                if self.editor.copy_selection() {
                    self.editor.paste_selection();
                }
            }
            Command::SelectAll => self.editor.select_all(),
            Command::Delete => {
                self.editor.canvas_key_press(CanvasKey::Delete as u8, "");
            }
            Command::Rotate => {
                self.editor.canvas_key_press(CanvasKey::KeyR as u8, "");
            }
            Command::AddCircuit => {
                self.begin_entry(EntryTarget::Circuit, "Circuit name", String::new(), window)
            }
            Command::Step => {
                let project = &mut self.editor.project;
                project
                    .simulator
                    .step(&mut project.file.circuits, &mut project.root_state);
            }
            Command::Reset => {
                let project = &mut self.editor.project;
                project
                    .simulator
                    .reset(&mut project.file.circuits, &mut project.root_state);
            }
            Command::Frequency(hz) => {
                self.editor.tick_hz = hz;
                self.restart_timer(cx);
            }
            Command::MoveCircuitUp => self.editor.move_circuit_up(),
            Command::MoveCircuitDown => self.editor.move_circuit_down(),
            Command::SetMain => self.editor.set_main_circuit(),
            Command::Preferences => self.tool_window = Some(tools::ToolWindow::Preferences),
            Command::TestVector => self.show_workspace("vectors"),
            Command::Soc => self.tool_window = Some(tools::ToolWindow::Soc),
            Command::Fpga => self.tool_window = Some(tools::ToolWindow::Fpga),
            Command::Tick => {
                self.editor.project.tick(1);
            }
            Command::Cycle => {
                self.editor.project.tick(2);
            }
            Command::AutoTick => self.toggle_auto_tick(cx),
            Command::Filter => {
                self.editor.sidebar_visible = true;
                self.simulation_tab = false;
                self.filter_selection.end_typing();
                self.filter_focus.focus(window);
            }
            Command::FullScreen => window.toggle_fullscreen(),
            Command::Spice => self.tool_window = Some(tools::ToolWindow::Spice),
            Command::Minimize => window.minimize_window(),
            Command::Maximize if window.is_fullscreen() => window.toggle_fullscreen(),
            Command::Maximize => window.zoom_window(),
            Command::SetZoom(percent) => self.editor.set_zoom_percent(i32::from(percent)),
            Command::Grid => {
                self.editor.toggle_canvas_opt("grid");
                let visible = self.editor.canvas.show_grid;
                self.editor.prefs.workspace.show_grid = visible;
                self.persist_preferences(|prefs| prefs.workspace.show_grid = visible);
            }
            Command::Crosshair => {
                self.editor.toggle_canvas_opt("crosshair");
                let visible = self.editor.canvas.show_crosshair;
                self.editor.prefs.workspace.show_crosshair = visible;
                self.persist_preferences(|prefs| prefs.workspace.show_crosshair = visible);
            }
            Command::Rulers => {
                self.editor.toggle_canvas_opt("rulers");
                let visible = self.editor.canvas.show_rulers;
                self.editor.prefs.workspace.show_rulers = visible;
                self.persist_preferences(|prefs| prefs.workspace.show_rulers = visible);
            }
            Command::Mode(mode) => self.editor.set_mode(mode),
            Command::ZoomIn => self.editor.canvas.zoom_in(&self.editor.project),
            Command::ZoomOut => self.editor.canvas.zoom_out(&self.editor.project),
            Command::Fit => self.editor.canvas.fit_circuit_to_view(&self.editor.project),
            Command::ToggleTheme => {
                self.editor.toggle_theme();
                cx.set_global(Theme::new(self.editor.prefs.dark_theme));
                cx.refresh_windows();
                let dark = self.editor.prefs.dark_theme;
                self.persist_preferences(|prefs| prefs.set_dark_theme(dark));
            }
            Command::ToggleSidebar => {
                self.revealed_tab = None;
                self.editor.toggle_sidebar();
                let visible = self.editor.sidebar_visible;
                self.editor.prefs.workspace.sidebar_visible = visible;
                self.persist_preferences(|prefs| prefs.workspace.sidebar_visible = visible);
            }
            Command::PreviousCircuit | Command::NextCircuit => {
                let tabs = &self.editor.open_tabs;
                if let Some(index) = tabs
                    .iter()
                    .position(|name| name == &self.editor.project.current_circuit)
                {
                    let next = if matches!(command, Command::PreviousCircuit) {
                        (index + tabs.len() - 1) % tabs.len()
                    } else {
                        (index + 1) % tabs.len()
                    };
                    let name = tabs[next].clone();
                    self.editor.switch_circuit(&name);
                }
            }
            Command::Analyze => {
                self.editor.analyze_current();
                self.tool_window = Some(tools::ToolWindow::Analyze);
            }
            Command::Chronogram => {
                self.editor.chrono_auto_add();
                self.tool_window = Some(tools::ToolWindow::Chronogram);
            }
            Command::Statistics => self.tool_window = Some(tools::ToolWindow::Statistics),
            Command::About => {
                drop(window.prompt(
                    PromptLevel::Info,
                    "Logisim-evolution",
                    Some("Native Rust circuit editor and digital logic simulator"),
                    &["OK"],
                    cx,
                ));
            }
        }
        cx.notify();
    }

    fn request_discard(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirm_discard.is_none() {
            self.confirm_discard = Some(command);
            self.overlay_focus.focus(window);
            cx.notify();
        }
    }

    fn resolve_discard(&mut self, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(command) = self.confirm_discard.take() else {
            return;
        };
        self.focus.focus(window);
        if !save || (self.editor.has_saved_path() && self.editor.save_current()) {
            self.replace_project(command, window, cx);
        } else if !self.editor.has_saved_path() {
            self.save_as(Some(command), window, cx);
        } else {
            Self::show_file_error(
                window,
                cx,
                "Could not save the circuit",
                &self.editor.dialog_status,
            );
        }
        cx.notify();
    }

    fn replace_project(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            Command::New => {
                if let Err(error) = open_window(&[], self.editor.prefs.clone(), cx) {
                    Self::show_file_error(
                        window,
                        cx,
                        "Could not create a project window",
                        &error.to_string(),
                    );
                }
            }
            Command::Quit => {
                self.save_window_size(window);
                window.remove_window();
            }
            Command::Open => {
                let chosen = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("Open Circuit".into()),
                });
                cx.spawn_in(window, async move |view, cx| {
                    let response = chosen.await;
                    let _ = view.update_in(cx, |this, window, cx| {
                        match response {
                            Ok(Ok(Some(paths))) => {
                                if let Some(path) = paths.first() {
                                    if !this.open_path(path) {
                                        Self::show_file_error(
                                            window,
                                            cx,
                                            "Could not open the circuit",
                                            &this.editor.dialog_status,
                                        );
                                    }
                                }
                            }
                            Ok(Err(_)) | Err(_) => this.begin_entry(
                                EntryTarget::OpenPath,
                                "Open Circuit — File Path",
                                String::new(),
                                window,
                            ),
                            Ok(Ok(None)) => {}
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            _ => unreachable!(),
        }
    }

    fn show_file_error(window: &mut Window, cx: &mut Context<Self>, title: &str, error: &str) {
        drop(window.prompt(PromptLevel::Warning, title, Some(error), &["OK"], cx));
    }

    fn save_as(
        &mut self,
        after_save: Option<Command>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let directory = self
            .editor
            .project
            .file
            .file_path
            .as_deref()
            .and_then(std::path::Path::parent)
            .map(ToOwned::to_owned)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let chosen = cx.prompt_for_new_path(&directory, Some("untitled.circ"));
        cx.spawn_in(window, async move |view, cx| {
            let response = chosen.await;
            let _ = view.update_in(cx, |this, window, cx| {
                match response {
                    Ok(Ok(Some(path))) => {
                        if this.save_path(path) {
                            if let Some(command) = after_save {
                                this.replace_project(command, window, cx);
                            }
                        } else {
                            Self::show_file_error(
                                window,
                                cx,
                                "Could not save the circuit",
                                &this.editor.dialog_status,
                            );
                        }
                    }
                    Ok(Err(_)) | Err(_) => this.begin_entry(
                        EntryTarget::SavePath(after_save),
                        "Save Circuit — New File Path",
                        directory
                            .join("untitled.circ")
                            .to_string_lossy()
                            .into_owned(),
                        window,
                    ),
                    Ok(Ok(None)) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_auto_tick(&mut self, cx: &mut Context<Self>) {
        self.editor.auto_tick_enabled = !self.editor.auto_tick_enabled;
        self.restart_timer(cx);
    }

    fn run_verilog(
        &mut self,
        action: VerilogAction,
        top: &str,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let fpga = &mut self.editor.fpga;
        if fpga.build.is_some() || fpga.verilog_job.is_some() {
            anyhow::bail!("An FPGA job is already running");
        }
        let job = crate::synthesis::VerilogJob::start(action, &fpga.verilog_path, top)?;
        let label = action.label();
        self.editor.yosys_top_module = top.to_owned();
        fpga.verilog_job = Some(job);
        fpga.status = format!("{label} · {top}…");
        fpga.synthesis_report.clear();
        fpga.build_report.clear();
        fpga.build_excerpts.clear();
        fpga.selected_excerpt = None;
        fpga.review_profile = false;
        fpga.build_snapshot = None;
        fpga.build_failed = false;
        let timer = cx.background_executor().clone();
        self.synthesis_timer = Some(cx.spawn(async move |view, cx| loop {
            timer.timer(Duration::from_millis(100)).await;
            if view
                .update(cx, |this, cx| {
                    let fpga = &mut this.editor.fpga;
                    let Some(job) = fpga.verilog_job.as_mut() else {
                        return true;
                    };
                    let top = &this.editor.yosys_top_module;
                    match job.poll() {
                        Ok(None) => return false,
                        Ok(Some(report)) => {
                            fpga.status = format!("{label} · {top} · {}", fpga.verilog_path);
                            fpga.synthesis_report = report;
                        }
                        Err(e) => {
                            fpga.status = format!("{label} failed · {top}");
                            fpga.synthesis_report = format!("{e:#}");
                        }
                    }
                    fpga.verilog_job = None;
                    cx.notify();
                    true
                })
                .unwrap_or(true)
            {
                break;
            }
        }));
        Ok(())
    }

    fn begin_build_sources(&mut self, window: &mut Window) {
        let Some((board, _)) = self.editor.fpga.selected_profile.clone() else {
            return;
        };
        if self.editor.fpga.confirm_profile(&board).is_err() {
            return;
        }
        let label = match board.as_str() {
            "icestick-hx1k" => "iCEstick",
            "ulx3s-85f" => "ULX3S",
            _ => "Custom profile",
        };
        let (prompt, paths) = if self.editor.fpga.build_schematic {
            (
                format!("{label} — Optional wrapper .v paths (; separated)"),
                String::new(),
            )
        } else {
            (
                format!("{label} — Verilog source paths (; separated)"),
                self.editor.fpga.build_sources.clone(),
            )
        };
        self.begin_entry(
            EntryTarget::BuildSources {
                board: board.to_owned(),
                label,
            },
            prompt,
            paths,
            window,
        );
    }

    fn build_fpga(
        &mut self,
        board: &str,
        label: &'static str,
        sources: &[PathBuf],
        top: &str,
        out_dir: &str,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        if self.editor.fpga.verilog_job.is_some() || self.editor.fpga.build.is_some() {
            anyhow::bail!("An FPGA job is already running");
        }
        let out = std::path::Path::new(out_dir);
        let fpga = &mut self.editor.fpga;
        let project = &self.editor.project;
        if fpga.confirm_profile(board).is_err() {
            // Dismiss the output prompt so the changed mapping can be reviewed first.
            return Ok(());
        }
        let job = if fpga.build_schematic {
            logisim_hdl::flow::BuildJob::start_project(
                board,
                top,
                out,
                sources,
                None,
                &project.file,
                &project.current_circuit,
            )?
        } else {
            logisim_hdl::flow::BuildJob::start(board, top, out, sources, None)?
        };
        fpga.build_snapshot = fpga
            .build_schematic
            .then(|| (project.current_circuit.clone(), project.revision));
        fpga.review_profile = false;
        fpga.built_profile = fpga
            .selected_profile
            .as_ref()
            .map(|(_, board)| board.clone());
        fpga.build = Some(job);
        fpga.build_failed = false;
        fpga.status = format!("Building {top} for {label}…");
        fpga.build_report.clear();
        fpga.build_excerpts.clear();
        fpga.selected_excerpt = None;
        fpga.synthesis_report.clear();
        let top_name = top.to_owned();
        let out_label = out_dir.to_owned();
        let timer = cx.background_executor().clone();
        self.build_timer = Some(cx.spawn(async move |view, cx| loop {
            timer.timer(Duration::from_millis(100)).await;
            if view
                .update(cx, |this, cx| {
                    let fpga = &mut this.editor.fpga;
                    let Some(job) = fpga.build.as_mut() else {
                        return true;
                    };
                    match job.poll() {
                        Ok(None) => return false,
                        Ok(Some(report)) => {
                            fpga.build_failed = false;
                            fpga.status = format!("{label} · {top_name} · {out_label}");
                            fpga.build_report = report;
                        }
                        Err(e) => {
                            fpga.build_failed = true;
                            fpga.status = format!("{label} build failed · {top_name}");
                            fpga.build_report = format!("{e:#}");
                        }
                    }
                    fpga.build_excerpts = crate::synthesis::excerpts(
                        std::path::Path::new(&out_label),
                        job.source_locations(),
                    );
                    fpga.build = None;
                    cx.notify();
                    true
                })
                .unwrap_or(true)
            {
                break;
            }
        }));
        Ok(())
    }

    fn run_spice(&mut self, path: Option<&std::path::Path>, cx: &mut Context<Self>) {
        if let Err(e) = self.editor.start_spice(path) {
            self.editor.spice_store_error(&e.to_string());
            return;
        }
        let timer = cx.background_executor().clone();
        self.spice_timer = Some(cx.spawn(async move |view, cx| loop {
            timer.timer(Duration::from_millis(80)).await;
            if view
                .update(cx, |this, cx| {
                    match this.editor.poll_spice() {
                        Ok(false) => return false,
                        Ok(true) => {}
                        Err(error) => {
                            this.editor.spice.job = None;
                            this.editor.spice_store_error(&error.to_string());
                        }
                    }
                    cx.notify();
                    true
                })
                .unwrap_or(true)
            {
                break;
            }
        }));
    }

    fn restart_timer(&mut self, cx: &mut Context<Self>) {
        self.ticker = self.editor.auto_tick_enabled.then(|| {
            let timer = cx.background_executor().clone();
            let interval = Duration::from_secs_f32(0.5 / self.editor.tick_hz.clamp(0.0625, 2048.0));
            cx.spawn(async move |view, cx| loop {
                timer.timer(interval).await;
                if view
                    .update(cx, |this, cx| {
                        this.editor.project.tick(1);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            })
        });
    }

    fn open_path(&mut self, path: &std::path::Path) -> bool {
        let Some(path) = path.to_str() else {
            self.editor.dialog_status = "The file path is not valid UTF-8".into();
            self.editor.status_msg = self.editor.dialog_status.clone();
            return false;
        };
        let opened = self.editor.open_file(path);
        if opened {
            self.revealed_tab = None;
            self.placement_scroll = gpui::ScrollHandle::new();
            self.editor.set_mode("edit");
            self.editor.canvas.fit_circuit_to_view(&self.editor.project);
        }
        opened
    }

    fn save_path(&mut self, mut path: PathBuf) -> bool {
        if path.extension().is_none() {
            path.set_extension("circ");
        }
        self.editor.save_as(&path.to_string_lossy())
    }

    fn submit_entry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .entry
            .as_ref()
            .is_some_and(|entry| entry.selection.is_composing())
        {
            return;
        }
        self.focus.focus(window);
        let Some(mut entry) = self.entry.take() else {
            return;
        };
        let typed = entry.text.trim();
        let message =
            match &entry.target {
                EntryTarget::Circuit => {
                    if typed.is_empty() || self.editor.project.file.circuits.contains_key(typed) {
                        Some("Enter a unique circuit name".into())
                    } else {
                        self.editor.add_circuit(typed);
                        None
                    }
                }
                EntryTarget::SpiceAnalysis => {
                    self.editor.spice.analysis_cmd =
                        if typed.is_empty() { "auto" } else { typed }.into();
                    self.run_spice(None, cx);
                    None
                }
                EntryTarget::SpiceDeck => {
                    self.run_spice(Some(std::path::Path::new(typed)), cx);
                    None
                }
                EntryTarget::SaveRaw => (!self.editor.spice_export_raw(typed))
                    .then(|| self.editor.dialog_status.clone()),
                EntryTarget::SaveCsv => (!self.editor.spice_export_csv(typed))
                    .then(|| self.editor.dialog_status.clone()),
                EntryTarget::SpiceRaw => {
                    (!self.editor.spice_load_raw(typed)).then(|| self.editor.dialog_status.clone())
                }
                EntryTarget::VerilogSource(action) => {
                    if typed.is_empty()
                        || (*action == VerilogAction::Synthesize
                            && !std::path::Path::new(typed).is_file())
                    {
                        Some("Choose a Verilog source file".into())
                    } else {
                        self.editor.fpga.verilog_path = typed.to_string();
                        self.begin_entry(
                            EntryTarget::VerilogTop(*action),
                            if *action == VerilogAction::Simulate {
                                "Testbench top module"
                            } else {
                                "Verilog top module"
                            },
                            self.editor.yosys_top_module.clone(),
                            window,
                        );
                        None
                    }
                }
                EntryTarget::VerilogTop(action) => self
                    .run_verilog(*action, typed, cx)
                    .err()
                    .map(|e| format!("{e:#}")),
                EntryTarget::BuildProfile => {
                    if !typed.ends_with(".json") || !std::path::Path::new(typed).is_file() {
                        Some("Choose a .json board profile file".into())
                    } else {
                        self.editor
                            .fpga
                            .select_profile(typed)
                            .err()
                            .map(|error| format!("{error:#}"))
                    }
                }
                EntryTarget::BuildSources { board, label } => {
                    let sources: Vec<PathBuf> = typed
                        .split(';')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(PathBuf::from)
                        .collect();
                    if sources.is_empty() && !self.editor.fpga.build_schematic {
                        Some("Enter one or more Verilog source files".into())
                    } else if let Some(missing) = sources.iter().find(|path| !path.is_file()) {
                        Some(format!("Verilog source not found: {}", missing.display()))
                    } else {
                        let default_top = if self.editor.fpga.build_schematic {
                            if sources.is_empty() {
                                self.editor.project.current_circuit.clone()
                            } else {
                                String::new()
                            }
                        } else {
                            self.editor.fpga.build_sources = typed.to_string();
                            self.editor.fpga.build_top.clone()
                        };
                        self.begin_entry(
                            EntryTarget::BuildTop {
                                board: board.clone(),
                                label: *label,
                                sources,
                            },
                            format!("{label} — Verilog top module"),
                            default_top,
                            window,
                        );
                        None
                    }
                }
                EntryTarget::BuildTop {
                    board,
                    label,
                    sources,
                } => {
                    if typed.is_empty() {
                        Some("Enter a Verilog top module name".into())
                    } else {
                        if !self.editor.fpga.build_schematic {
                            self.editor.fpga.build_top = typed.to_string();
                        }
                        self.begin_entry(
                            EntryTarget::BuildOutput {
                                board: board.clone(),
                                label: *label,
                                sources: sources.clone(),
                                top: typed.to_string(),
                            },
                            format!("{label} — Fresh output directory"),
                            String::new(),
                            window,
                        );
                        None
                    }
                }
                EntryTarget::BuildOutput {
                    board,
                    label,
                    sources,
                    top,
                } => {
                    if typed.is_empty() {
                        Some("Enter a fresh output directory".into())
                    } else if std::path::Path::new(typed).symlink_metadata().is_ok() {
                        Some("Output directory already exists. Choose a fresh directory.".into())
                    } else {
                        self.build_fpga(board, label, sources, top, typed, cx)
                            .err()
                            .map(|e| format!("{e:#}"))
                    }
                }
                EntryTarget::FpgaBoard => {
                    self.editor.fpga_load_board(typed);
                    None
                }
                EntryTarget::RunOutput => self
                    .editor
                    .export_vector_run(std::path::Path::new(typed))
                    .map(|()| self.editor.status_msg = format!("Exported run to {typed}"))
                    .err()
                    .map(|e| e.to_string()),
                EntryTarget::FpgaOutput => export_hdl(typed, &self.editor.fpga.generated_files)
                    .map(|()| self.editor.fpga.status = format!("Exported HDL to {typed}"))
                    .err()
                    .map(|error| error.to_string()),
                EntryTarget::VectorPath | EntryTarget::AssemblyPath | EntryTarget::PlaPath => {
                    match std::fs::read_to_string(typed) {
                        Ok(text) => match entry.target {
                            EntryTarget::VectorPath => {
                                self.editor.tv.path = typed.into();
                                self.editor.tv_run(&text);
                                None
                            }
                            EntryTarget::AssemblyPath => {
                                self.editor.soc_assemble(self.editor.soc.asm_arch, &text);
                                None
                            }
                            EntryTarget::PlaPath => (!self.editor.apply_pla(&text))
                                .then(|| self.editor.dialog_status.clone()),
                            _ => unreachable!(),
                        },
                        Err(error) => Some(error.to_string()),
                    }
                }
                EntryTarget::HexWord(address) => {
                    self.editor.hex_set_word(address, typed);
                    None
                }
                EntryTarget::Attribute(key) => {
                    self.editor.set_inspector_attribute(key, &entry.text).err()
                }
                EntryTarget::OpenPath if typed.is_empty() => Some("Enter a file path".into()),
                EntryTarget::OpenPath => (!self.open_path(std::path::Path::new(typed)))
                    .then(|| self.editor.dialog_status.clone()),
                EntryTarget::SavePath(_) if typed.is_empty() => Some("Enter a file path".into()),
                EntryTarget::SavePath(after_save) => {
                    let mut path = PathBuf::from(typed);
                    if path.extension().is_none() {
                        path.set_extension("circ");
                    }
                    if !path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("circ"))
                    {
                        Some("Choose a .circ file name".into())
                    } else {
                        match write_new_circuit(&self.editor.project.file, &path) {
                            Ok(()) => {
                                self.editor.project.file.file_path = Some(path.clone());
                                self.editor.checkpoint = None;
                                self.editor.project.dirty = false;
                                self.editor.status_msg = format!("Saved {}", path.display());
                                if let Some(command) = after_save {
                                    self.replace_project(*command, window, cx);
                                }
                                None
                            }
                            Err(error) => Some(error.to_string()),
                        }
                    }
                }
            };
        if message.is_some() {
            entry.error = message;
            self.entry = Some(entry);
        }
    }

    fn begin_entry(
        &mut self,
        target: EntryTarget,
        label: impl Into<String>,
        text: String,
        window: &mut Window,
    ) {
        self.entry = Some(Entry {
            target,
            label: label.into(),
            selection: TextSelection::at_end(&text),
            text,
            error: None,
            options: Vec::new(),
        });
        self.focus.focus(window);
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let shortcut = key.modifiers.control || key.modifiers.platform;
        if key.key.eq_ignore_ascii_case("f11") {
            self.menu = None;
            window.toggle_fullscreen();
            cx.notify();
            return;
        }
        if self.confirm_discard.is_some()
            || self.entry.is_some()
            || self.tool_window.is_some()
            || self.menu.is_some()
        {
            match key.key.as_str() {
                "escape"
                    if self.overlay_focus.is_focused(window)
                        && self
                            .entry
                            .as_mut()
                            .is_some_and(|entry| entry.selection.cancel_composition()) => {}
                "escape" => {
                    if self.confirm_discard.take().is_none()
                        && self.entry.take().is_none()
                        && self.menu.take().is_none()
                    {
                        self.tool_window = None;
                    }
                    self.focus.focus(window);
                }
                "tab" | "down" | "up" if key.key == "tab" || self.entry.is_none() => {
                    if let Some(entry) = &mut self.entry {
                        entry.selection.cancel_composition();
                        entry.selection.end_typing();
                    }
                    let backward = key.modifiers.shift || key.key == "up";
                    let previous = window.focused(cx);
                    if backward {
                        window.focus_prev();
                    } else {
                        window.focus_next();
                    }
                    if !self.overlay_focus.contains_focused(window, cx) {
                        if backward {
                            if let Some(previous) = previous {
                                previous.focus(window);
                            }
                        } else {
                            self.overlay_focus.focus(window);
                            window.focus_next();
                        }
                    }
                    if self.menu.is_some() {
                        if let Some(index) = self
                            .popup_focus
                            .iter()
                            .position(|item| item.is_focused(window))
                        {
                            let slider = usize::from(self.menu == Some(window::Popup::Zoom));
                            self.popup_scroll.scroll_to_item(index + slider);
                        }
                    }
                }
                "enter"
                    if self.confirm_discard.is_none()
                        && self.entry.is_some()
                        && self.overlay_focus.is_focused(window) =>
                {
                    self.submit_entry(window, cx);
                }
                _ if self.confirm_discard.is_none() && self.overlay_focus.is_focused(window) => {
                    if let Some(entry) = &mut self.entry {
                        if entry.options.is_empty() {
                            entry.selection.edit(&mut entry.text, key, cx);
                        }
                    }
                }
                _ => {}
            }
            cx.notify();
            return;
        }
        if self.filter_focus.is_focused(window) {
            match key.key.as_str() {
                "escape" if self.filter_selection.cancel_composition() => {}
                "escape" => self.focus.focus(window),
                "enter" if self.filter_selection.is_composing() => {}
                "enter" => {
                    let query = self.editor.explorer_filter.trim().to_lowercase();
                    if !query.is_empty() {
                        let registry = &self.editor.project.registry;
                        let query = query.as_str();
                        let mut matches = registry.library_ids().iter().flat_map(|library| {
                            registry
                                .tools_in_library(library)
                                .iter()
                                .filter_map(move |part| {
                                    part.to_lowercase()
                                        .contains(query)
                                        .then_some((library, part))
                                })
                        });
                        if let (Some((library, part)), None) = (matches.next(), matches.next()) {
                            let (library, part) = (library.clone(), part.clone());
                            self.editor.select_component_tool(&library, &part);
                            self.focus.focus(window);
                        }
                    }
                }
                "tab" => {
                    self.filter_selection.cancel_composition();
                    self.filter_selection.end_typing();
                    self.focus_next_control(key.modifiers.shift, window, cx);
                }
                _ => self
                    .filter_selection
                    .edit(&mut self.editor.explorer_filter, key, cx),
            }
            cx.notify();
            return;
        }
        if key.key == "tab" && !shortcut {
            self.focus_next_control(key.modifiers.shift, window, cx);
            return;
        }
        if key.modifiers.alt {
            if let Some(tab) = match key.key.as_str() {
                "1" => Some("design"),
                "2" => Some("vectors"),
                "3" => Some("waveforms"),
                "4" => Some("build"),
                _ => None,
            } {
                self.show_workspace(tab);
                self.focus.focus(window);
                cx.notify();
                return;
            }
        }
        if shortcut {
            let command = match key.key.as_str() {
                "1" => Command::Mode("edit"),
                "2" => Command::Mode("wire"),
                "3" => Command::Mode("poke"),
                "4" => Command::Mode("text"),
                "pageup" => Command::PreviousCircuit,
                "pagedown" => Command::NextCircuit,
                "f" => Command::Filter,
                "i" => Command::Tick,
                "k" => Command::Cycle,
                "t" => Command::AutoTick,
                "n" => Command::New,
                "o" => Command::Open,
                "s" if key.modifiers.shift => Command::SaveAs,
                "s" => Command::Save,
                "z" if key.modifiers.shift => Command::Redo,
                "z" => Command::Undo,
                "y" => Command::Redo,
                "a" => Command::SelectAll,
                "c" => Command::Copy,
                "v" => Command::Paste,
                "x" => Command::Cut,
                "d" => Command::Duplicate,
                "q" => Command::Quit,
                "=" | "+" => Command::ZoomIn,
                "-" => Command::ZoomOut,
                _ => return,
            };
            self.command(command, window, cx);
            return;
        }
        if self.keyboard_canvas_key(key, window, cx) {
            return;
        }
        if !self.focus.is_focused(window) {
            return;
        }
        let canvas_key = match key.key.as_str() {
            "escape" => {
                self.menu = None;
                CanvasKey::Escape
            }
            "delete" | "backspace" => CanvasKey::Delete,
            "r" => CanvasKey::KeyR,
            "left" => CanvasKey::ArrowLeft,
            "right" => CanvasKey::ArrowRight,
            "up" => CanvasKey::ArrowUp,
            "down" => CanvasKey::ArrowDown,
            _ => CanvasKey::Char,
        };
        self.editor
            .canvas_key_press(canvas_key as u8, key.key_char.as_deref().unwrap_or(""));
        cx.notify();
    }

    fn local(&self, position: Point<Pixels>) -> (f32, f32) {
        let local = position - self.viewport.origin;
        (local.x.into(), local.y.into())
    }

    fn focus_next_control(&self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        if backwards {
            window.focus_prev();
        } else {
            window.focus_next();
        }
        if let Some((_, index)) = self
            .inspector_fields
            .iter()
            .find(|(field, _)| field.is_focused(window))
        {
            self.inspector_scroll.scroll_to_item(*index);
            cx.notify();
        }
        if let Some(index) = self
            .circuit_tab_focus
            .iter()
            .position(|tab| tab.is_focused(window))
        {
            self.circuit_tab_scroll.scroll_to_item(index);
            cx.notify();
        }
        if let Some((_, index)) = self
            .placement_focus
            .iter()
            .find(|(tool, _)| tool.is_focused(window))
        {
            self.placement_scroll.scroll_to_item(*index);
            cx.notify();
        }
    }
}

fn write_new_circuit(
    file: &logisim_core::project::ProjectFile,
    path: &std::path::Path,
) -> std::io::Result<()> {
    use std::io::Write;
    let directory = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let xml = logisim_file::write_circ_str(file, Some(directory));
    let mut pending = tempfile::NamedTempFile::new_in(directory)?;
    pending.write_all(xml.as_bytes())?;
    pending.as_file().sync_all()?;
    pending.persist_noclobber(path)?;
    Ok(())
}

fn export_hdl(
    directory: &str,
    files: &std::collections::BTreeMap<String, String>,
) -> std::io::Result<()> {
    use std::{
        io::{Error, ErrorKind, Write},
        path::{Component, Path},
    };
    let directory = Path::new(directory);
    if files.is_empty()
        || files.keys().any(|name| {
            name.is_empty()
                || Path::new(name)
                    .components()
                    .any(|part| !matches!(part, Component::Normal(_)))
        })
    {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "No HDL files or an invalid output name",
        ));
    }
    std::fs::create_dir(directory)?;
    for (name, data) in files {
        let file = directory.join(name);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(file)?
            .write_all(data.as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn profile_change_requires_review_before_build() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("profile.json");
        let key = file.to_str().unwrap();
        let base = include_str!("../../../../boards/icestick-hx1k.json");
        std::fs::write(&file, base)?;
        let mut state = crate::controller::FpgaState::default();
        state.select_profile(key)?;
        state.confirm_profile(key)?;
        state.built_profile = state
            .selected_profile
            .as_ref()
            .map(|(_, board)| board.clone());
        std::fs::write(&file, base.replace("led1", "ready"))?;
        assert!(state.confirm_profile(key).is_err());
        let selected = &state.selected_profile.as_ref().unwrap().1;
        assert_ne!(Some(selected), state.built_profile.as_ref());
        assert!(selected
            .assignments()
            .any(|entry| entry == ("ready", "output", "99")));
        state.confirm_profile(key)?;
        std::fs::write(&file, "{}")?;
        assert!(state.confirm_profile(key).is_err());
        assert!(state.selected_profile.is_none());
        Ok(())
    }

    use super::{export_hdl, write_new_circuit};
    use logisim_core::project::ProjectFile;

    #[test]
    fn hdl_export_requires_a_new_directory_and_relative_names() -> std::io::Result<()> {
        let root = tempfile::tempdir()?;
        let output = root.path().join("hdl");
        let path = output.to_str().unwrap();
        let files = [("vhdl/main.vhd".into(), "content".into())].into();
        export_hdl(path, &files)?;
        assert_eq!(
            std::fs::read_to_string(output.join("vhdl/main.vhd"))?,
            "content"
        );
        assert_eq!(
            export_hdl(path, &files).unwrap_err().kind(),
            std::io::ErrorKind::AlreadyExists
        );
        let escaping = [("../outside".into(), "content".into())].into();
        assert_eq!(
            export_hdl(path, &escaping).unwrap_err().kind(),
            std::io::ErrorKind::InvalidInput
        );
        Ok(())
    }

    #[test]
    fn manual_save_preserves_existing_files() -> std::io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("example.circ");
        std::fs::write(&path, "existing contents")?;
        let project = ProjectFile::new("main");
        let error = write_new_circuit(&project, &path).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(path)?, "existing contents");
        Ok(())
    }
}

fn button(
    cx: &App,
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    active: bool,
) -> Stateful<Div> {
    let theme = cx.global::<Theme>();
    let (hover, selection, focus) = (theme.hover, theme.selection, theme.focus);
    div()
        .id(id)
        .focusable()
        .tab_stop(true)
        .focus(move |style| style.border_1().border_color(focus))
        .px_2()
        .h(px(24.))
        .flex()
        .items_center()
        .cursor_pointer()
        .when(active, |this| this.bg(selection))
        .hover(move |this| this.bg(hover))
        .child(label.into())
}
