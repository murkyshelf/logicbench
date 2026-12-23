use super::*;
use gpui::{svg, SharedString};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Popup {
    Menu(usize),
    Circuits,
    Frequency,
    Zoom,
}

const MENUS: &[(&str, f32, &[(&str, Command)])] = &[
    (
        "File",
        40.,
        &[
            ("New", Command::New),
            ("Open…", Command::Open),
            ("Save", Command::Save),
            ("Save As…", Command::SaveAs),
            ("Recover Autosave", Command::Recover),
            ("Preferences…", Command::Preferences),
            ("Quit", Command::Quit),
        ],
    ),
    (
        "Edit",
        42.,
        &[
            ("Undo", Command::Undo),
            ("Redo", Command::Redo),
            ("Cut", Command::Cut),
            ("Copy", Command::Copy),
            ("Paste", Command::Paste),
            ("Duplicate", Command::Duplicate),
            ("Delete", Command::Delete),
            ("Select All", Command::SelectAll),
            ("Rotate", Command::Rotate),
        ],
    ),
    (
        "Project",
        62.,
        &[
            ("Add Circuit…", Command::AddCircuit),
            ("Move Circuit Up", Command::MoveCircuitUp),
            ("Move Circuit Down", Command::MoveCircuitDown),
            ("Set as Main Circuit", Command::SetMain),
            ("Analyze Circuit…", Command::Analyze),
            ("Circuit Statistics…", Command::Statistics),
        ],
    ),
    (
        "Simulate",
        75.,
        &[
            ("Step Simulation", Command::Step),
            ("Reset Simulation", Command::Reset),
            ("Tick Half Cycle", Command::Tick),
            ("Tick Full Cycle", Command::Cycle),
            ("Auto-Ticks Enabled", Command::AutoTick),
            ("Analog / SPICE…", Command::Spice),
            ("Chronogram…", Command::Chronogram),
            ("Test Vector…", Command::TestVector),
        ],
    ),
    ("FPGA", 49., &[("FPGA Commander…", Command::Fpga)]),
    (
        "Window",
        70.,
        &[
            ("Minimize", Command::Minimize),
            ("Maximize / Restore", Command::Maximize),
            ("Fullscreen (F11)", Command::FullScreen),
            ("Show Sidebar", Command::ToggleSidebar),
            ("Previous Circuit (Ctrl+PgUp)", Command::PreviousCircuit),
            ("Next Circuit (Ctrl+PgDn)", Command::NextCircuit),
            ("Show Grid", Command::Grid),
            ("Show Rulers", Command::Rulers),
            ("Show Crosshair", Command::Crosshair),
            ("Fit Circuit", Command::Fit),
            ("Dark / Light Theme", Command::ToggleTheme),
            ("SoC Debugger…", Command::Soc),
        ],
    ),
    ("Help", 44., &[("About Logisim-evolution", Command::About)]),
];

impl Render for Workbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_overlay = self.confirm_discard.is_some()
            || self.entry.is_some()
            || self.tool_window.is_some()
            || self.menu.is_some();
        if has_overlay && !self.overlay_focus.contains_focused(window, cx) {
            self.overlay_focus.focus(window);
        } else if !has_overlay && self.overlay_focus.is_focused(window) {
            self.focus.focus(window);
        }
        if !self.filter_focus.is_focused(window) {
            self.filter_selection.cancel_composition();
        }
        if !self.overlay_focus.is_focused(window) {
            if let Some(entry) = &mut self.entry {
                entry.selection.cancel_composition();
            }
        }
        let theme = cx.global::<Theme>();
        if self.editor.prefs.dark_theme != theme.dark {
            self.editor.prefs.set_dark_theme(theme.dark);
        }
        let wide = window.viewport_size().width >= px(1180.);
        let background = theme.background;
        let (dock_border, dock_panel) = (theme.border, theme.panel);
        if let Some(index) = self
            .editor
            .open_tabs
            .iter()
            .position(|name| name == &self.editor.project.current_circuit)
        {
            let tab = (
                self.editor.project.current_circuit.clone(),
                index,
                window.viewport_size().width,
            );
            if self.revealed_tab.as_ref() != Some(&tab) {
                self.circuit_tab_scroll.scroll_to_item(index);
                self.revealed_tab = Some(tab);
            }
        }
        window.set_window_title(&format!(
            "{} of {}{} — Logisim-evolution",
            self.editor.project.current_circuit,
            self.editor.project_name(),
            if self.editor.project.dirty { " *" } else { "" },
        ));
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(Self::drag_sidebar))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::stop_sidebar_drag))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::stop_sidebar_drag))
            .bg(theme.background)
            .text_color(theme.text)
            .text_size(px(13.))
            .child(self.menu_strip(window, cx))
            .child(self.workspace_bar(cx))
            .child(self.header(window.viewport_size().width, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(self.editor.sidebar_visible, |row| {
                        row.child(self.sidebar(window, wide, cx))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(self.circuit_tabs(cx))
                            .child(self.toolbar(cx))
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_h_0()
                                    .child(self.drafting_tools(
                                        window.viewport_size().height < px(560.),
                                        cx,
                                    ))
                                    .child(self.schematic(cx)),
                            ),
                    )
                    .when(wide && self.editor.sidebar_visible, |row| {
                        row.child(self.divider(sidebar::Divider::Inspector, cx))
                            .child(
                                div()
                                    .w(px(self.editor.prefs.workspace.inspector_width))
                                    .max_w_1_3()
                                    .flex_shrink_0()
                                    .flex()
                                    .flex_col()
                                    .bg(background)
                                    .child(self.inspector_column(cx)),
                            )
                    }),
            )
            .when(self.editor.bottom_dock_open, |root| {
                let height = f32::from(window.viewport_size().height);
                let fraction = if self.editor.bottom_dock_tab == "waveforms" {
                    0.45
                } else {
                    0.32
                };
                root.child(
                    div()
                        .h(px((height * fraction).min(height - 315.)))
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .border_t_1()
                        .border_color(dock_border)
                        .bg(dock_panel)
                        .child(self.workspace_panel(window.viewport_size().width.into(), cx)),
                )
            })
            .child(self.status_bar(cx))
            .when(
                matches!(
                    window.window_decorations(),
                    gpui::Decorations::Client { .. }
                ) && !window.is_maximized()
                    && !window.is_fullscreen(),
                |root| root.children(Self::window_resize_handles()),
            )
            .when_some(
                self.menu.filter(|_| {
                    self.confirm_discard.is_none()
                        && self.entry.is_none()
                        && self.tool_window.is_none()
                }),
                |root, popup| {
                    root.child(
                        self.popup(popup, window.viewport_size().height, cx)
                            .track_focus(&self.overlay_focus)
                            .tab_index(100)
                            .tab_group()
                            .tab_stop(false),
                    )
                },
            )
            .when_some(self.tool_window, |root, tool| {
                let dialog = self.render_tool_window(tool, cx);
                root.child(dialog.when(
                    self.entry.is_none() && self.confirm_discard.is_none(),
                    |dialog| {
                        dialog
                            .track_focus(&self.overlay_focus)
                            .tab_index(100)
                            .tab_group()
                            .tab_stop(false)
                    },
                ))
            })
            .when_some(self.entry.as_ref(), |root, entry| {
                root.child(
                    self.entry_dialog(entry, self.overlay_focus.is_focused(window), cx)
                        .when(self.confirm_discard.is_none(), |dialog| {
                            dialog
                                .track_focus(&self.overlay_focus)
                                .tab_index(100)
                                .tab_group()
                                .tab_stop(false)
                        }),
                )
            })
            .when(self.confirm_discard.is_some(), |root| {
                root.child(
                    self.unsaved_dialog(cx)
                        .track_focus(&self.overlay_focus)
                        .tab_index(100)
                        .tab_group()
                        .tab_stop(false),
                )
            })
    }
}

impl Workbench {
    fn window_resize_handles() -> [Div; 8] {
        use gpui::{CursorStyle, ResizeEdge};

        let edge = px(5.);
        let corner = px(9.);
        [
            (
                ResizeEdge::Top,
                CursorStyle::ResizeUpDown,
                div().top_0().left(corner).right(corner).h(edge),
            ),
            (
                ResizeEdge::Bottom,
                CursorStyle::ResizeUpDown,
                div().bottom_0().left(corner).right(corner).h(edge),
            ),
            (
                ResizeEdge::Left,
                CursorStyle::ResizeLeftRight,
                div().left_0().top(corner).bottom(corner).w(edge),
            ),
            (
                ResizeEdge::Right,
                CursorStyle::ResizeLeftRight,
                div().right_0().top(corner).bottom(corner).w(edge),
            ),
            (
                ResizeEdge::TopLeft,
                CursorStyle::ResizeUpLeftDownRight,
                div().top_0().left_0().size(corner),
            ),
            (
                ResizeEdge::TopRight,
                CursorStyle::ResizeUpRightDownLeft,
                div().top_0().right_0().size(corner),
            ),
            (
                ResizeEdge::BottomLeft,
                CursorStyle::ResizeUpRightDownLeft,
                div().bottom_0().left_0().size(corner),
            ),
            (
                ResizeEdge::BottomRight,
                CursorStyle::ResizeUpLeftDownRight,
                div().bottom_0().right_0().size(corner),
            ),
        ]
        .map(|(edge, cursor, handle)| {
            handle.absolute().occlude().cursor(cursor).on_mouse_down(
                MouseButton::Left,
                move |_, window, cx| {
                    window.start_window_resize(edge);
                    cx.stop_propagation();
                },
            )
        })
    }

    pub(super) fn action(
        &self,
        cx: &Context<Self>,
        id: impl Into<gpui::ElementId>,
        text: impl Into<SharedString>,
        command: Command,
    ) -> Stateful<Div> {
        button(cx, id, text, false)
            .on_click(cx.listener(move |this, _, window, cx| this.command(command, window, cx)))
    }

    fn status_bar(&self, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let (mode, tool_name) = match &self.editor.canvas.tool {
            crate::ActiveTool::Edit => ("Select", ""),
            crate::ActiveTool::Wiring => ("Wire", ""),
            crate::ActiveTool::Poke => ("Probe", ""),
            crate::ActiveTool::Text => ("Text", ""),
            crate::ActiveTool::AddComponent { factory, .. } => ("Place", factory.name()),
        };
        let coordinates = self.editor.hover_coord_text();
        let delta = self.editor.hover_delta_text();
        let hint = if self.keyboard_cursor.is_some() {
            "Arrows move cursor · Enter applies tool · F6 exits"
        } else {
            match mode {
                "Select" => "Drag from a pin to wire · F6 for keyboard cursor",
                "Wire" => "Click endpoints, Shift to flip the elbow",
                "Probe" => "Click a pin or switch to change its value",
                "Text" => "Click the schematic to place a label",
                _ => "Click to place, R to rotate",
            }
        };
        let message = &self.editor.status_msg;
        div()
            .flex()
            .h(px(29.))
            .flex_shrink_0()
            .items_center()
            .px_2()
            .gap_3()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.header)
            .text_color(theme.muted)
            .text_size(px(12.))
            .child(
                div()
                    .px_2()
                    .h(px(20.))
                    .flex()
                    .items_center()
                    .rounded_sm()
                    .text_color(theme.tool)
                    .bg(theme.tool_bg)
                    .child(mode),
            )
            .when(!tool_name.is_empty(), |bar| {
                bar.child(
                    div()
                        .max_w(px(165.))
                        .truncate()
                        .text_color(theme.text)
                        .child(tool_name.to_string()),
                )
            })
            .child(div().flex_1().truncate().child(hint))
            .when(message != "Ready", |bar| {
                bar.child(div().max_w_1_3().truncate().child(message.clone()))
            })
            .child(
                div()
                    .font_family("monospace")
                    .flex_shrink_0()
                    .child(if delta.is_empty() {
                        coordinates
                    } else {
                        format!("{coordinates}   {delta}")
                    }),
            )
    }

    fn menu_strip(&self, window: &Window, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .h(px(27.))
            .flex_shrink_0()
            .bg(cx.global::<Theme>().header)
            .border_b_1()
            .border_color(cx.global::<Theme>().border)
            .children(MENUS.iter().enumerate().map(|(index, (label, width, _))| {
                button(
                    cx,
                    ("main-menu", index),
                    *label,
                    matches!(self.menu, Some(Popup::Menu(i)) if index == i),
                )
                .w(px(*width))
                .h_full()
                .on_click(
                    cx.listener(move |this, _, _, cx| this.toggle_popup(Popup::Menu(index), cx)),
                )
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if *hovered && matches!(this.menu, Some(Popup::Menu(i)) if i != index) {
                        this.toggle_popup(Popup::Menu(index), cx);
                    }
                }))
            }))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .on_mouse_down(MouseButton::Left, |event, window, _| {
                        if event.click_count == 2 && !window.is_fullscreen() {
                            window.zoom_window();
                        } else if !window.is_fullscreen() {
                            window.start_window_move();
                        }
                    }),
            )
            .children(
                [
                    (
                        "window-fullscreen",
                        "fit",
                        if window.is_fullscreen() {
                            "Exit Fullscreen"
                        } else {
                            "Fullscreen"
                        },
                        Command::FullScreen,
                    ),
                    ("window-minimize", "−", "Minimize", Command::Minimize),
                    (
                        "window-maximize",
                        if window.is_maximized() || window.is_fullscreen() {
                            "❐"
                        } else {
                            "□"
                        },
                        if window.is_maximized() || window.is_fullscreen() {
                            "Restore"
                        } else {
                            "Maximize"
                        },
                        Command::Maximize,
                    ),
                    ("window-close", "close", "Close", Command::Quit),
                ]
                .map(|(id, icon, label, command)| {
                    icons::button(
                        cx,
                        id,
                        icon,
                        label,
                        id == "window-fullscreen" && window.is_fullscreen(),
                    )
                    .w(px(34.))
                    .h_full()
                    .flex_shrink_0()
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.command(command, window, cx)),
                    )
                }),
            )
    }

    fn toggle_popup(&mut self, popup: Popup, cx: &mut Context<Self>) {
        self.menu = (self.menu != Some(popup)).then_some(popup);
        self.popup_scroll = gpui::ScrollHandle::new();
        self.popup_focus.clear();
        cx.notify();
    }

    fn header(&self, width: Pixels, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let icon = |id, name, label, command| {
            icons::button(cx, id, name, label, false)
                .on_click(cx.listener(move |this, _, window, cx| this.command(command, window, cx)))
        };
        let open = |id, label: String, popup| {
            button(cx, id, format!("{label} ⌄"), false)
                .h(px(28.))
                .bg(theme.panel)
                .border_1()
                .border_color(theme.border)
                .rounded_sm()
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_popup(popup, cx)))
        };
        let running = self.editor.auto_tick_enabled;
        let oscillating = self.editor.project.simulator.propagator.is_oscillating();
        let (status, status_color) = if oscillating {
            ("Oscillating", theme.error)
        } else if running {
            ("Running", theme.active_signal)
        } else {
            ("Paused", theme.idle_signal)
        };
        div()
            .flex()
            .items_center()
            .h(px(45.))
            .flex_shrink_0()
            .bg(theme.header)
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .pl_4()
                    .flex()
                    .gap_2()
                    .child(icon(
                        "sidebar-toggle",
                        "sidebar",
                        "Show Sidebar",
                        Command::ToggleSidebar,
                    ))
                    .child(icon("open", "open", "Open Circuit", Command::Open))
                    .child(icon("save", "save", "Save Circuit", Command::Save))
                    .child(icon("undo", "undo", "Undo", Command::Undo))
                    .child(icon("redo", "redo", "Redo", Command::Redo)),
            )
            .child(
                div()
                    .pl_3()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.muted)
                    .when(width >= px(760.), |label| {
                        label.child(format!(
                            "{}{}",
                            self.editor.project_name(),
                            if self.editor.project.dirty {
                                " •"
                            } else {
                                ""
                            }
                        ))
                    }),
            )
            .child(
                div()
                    .id("circuit-picker")
                    .max_w(px(180.))
                    .overflow_hidden()
                    .mr_4()
                    .child(open("current-circuit", "Circuits".into(), Popup::Circuits)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .border_1()
                    .border_color(theme.border)
                    .rounded_sm()
                    .bg(theme.background)
                    .h(px(35.))
                    .px_2()
                    .gap_1()
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .flex()
                            .items_center()
                            .gap_2()
                            .mr_1()
                            .text_color(status_color)
                            .child(div().size(px(6.)).rounded_full().bg(status_color))
                            .child(status),
                    )
                    .child(icon(
                        "auto-tick",
                        if running { "pause" } else { "play" },
                        "Auto-Ticks",
                        Command::AutoTick,
                    ))
                    .child(icon("step", "step", "Step Simulation", Command::Step))
                    .child(icon(
                        "half-tick",
                        "tick_half",
                        "Tick Half Cycle",
                        Command::Tick,
                    ))
                    .child(icon(
                        "full-tick",
                        "tick_full",
                        "Tick Full Cycle",
                        Command::Cycle,
                    ))
                    .child(open(
                        "tick-frequency",
                        format!("{} Hz", self.editor.tick_hz),
                        Popup::Frequency,
                    )),
            )
            .child(div().mx_2().child(open(
                "header-zoom",
                format!("{:.0}%", self.editor.canvas.view.zoom * 100.),
                Popup::Zoom,
            )))
    }

    fn popup(&mut self, popup: Popup, window_height: Pixels, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let panel = div().absolute();
        let (panel, items): (_, Vec<_>) = match popup {
            Popup::Menu(index) => {
                let left: f32 = MENUS[..index].iter().map(|(_, width, _)| width).sum();
                let (_, _, commands) = MENUS[index];
                (
                    panel.left(px(left)),
                    commands
                        .iter()
                        .map(|(label, cmd)| self.action(cx, *label, *label, *cmd))
                        .collect(),
                )
            }
            Popup::Circuits => (
                panel.right(px(366.)),
                self.editor
                    .project
                    .file
                    .circuit_order
                    .iter()
                    .cloned()
                    .map(|name| {
                        button(
                            cx,
                            SharedString::from(format!("jump/{name}")),
                            name.clone(),
                            self.editor.project.current_circuit == name,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.editor.switch_circuit(&name);
                                this.menu = None;
                                this.focus.focus(window);
                                cx.notify();
                            },
                        ))
                    })
                    .collect(),
            ),
            Popup::Frequency => (
                panel.right(px(87.)),
                [
                    self.action(cx, "reset", "Reset Simulation", Command::Reset),
                    self.action(cx, "toggle-ticks", "Auto-Ticks Enabled", Command::AutoTick),
                ]
                .into_iter()
                .chain(
                    [
                        0.0625, 0.125, 0.25, 0.5, 1., 2., 4., 8., 16., 32., 64., 128., 256., 512.,
                        1024., 2048.,
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, hz)| {
                        let mark = if hz == self.editor.tick_hz {
                            "✓ "
                        } else {
                            ""
                        };
                        self.action(
                            cx,
                            ("frequency", i),
                            format!("{mark}{hz} Hz"),
                            Command::Frequency(hz),
                        )
                    }),
                )
                .collect(),
            ),
            Popup::Zoom => (
                panel.right(px(8.)),
                [
                    ("Zoom In", Command::ZoomIn),
                    ("Zoom Out", Command::ZoomOut),
                    ("Auto Zoom", Command::Fit),
                    ("50%", Command::SetZoom(50)),
                    ("100%", Command::SetZoom(100)),
                    ("200%", Command::SetZoom(200)),
                    ("Toggle Grid", Command::Grid),
                    ("Toggle Rulers", Command::Rulers),
                    ("Toggle Crosshair", Command::Crosshair),
                ]
                .into_iter()
                .map(|(label, cmd)| self.action(cx, label, label, cmd))
                .collect(),
            ),
        };
        self.popup_focus
            .resize_with(items.len(), || cx.focus_handle().tab_stop(true));
        let top = px(if matches!(popup, Popup::Menu(_)) {
            27.
        } else {
            97.
        });
        let list = div()
            .id("popup-items")
            .track_scroll(&self.popup_scroll)
            .w(px(232.))
            .max_h((window_height - top - px(8.)).clamp(px(24.), px(420.)))
            .overflow_y_scroll()
            .py_1()
            .bg(theme.panel)
            .border_1()
            .border_color(theme.border)
            .shadow_md()
            .occlude()
            .when(popup == Popup::Zoom, |list| {
                list.child(self.zoom_slider(cx))
            })
            .children(
                items
                    .into_iter()
                    .zip(&self.popup_focus)
                    .map(|(item, focus)| item.track_focus(focus)),
            );
        let panel = panel.top(top).child(list);
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .id("dismiss-popup")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.menu = None;
                        this.focus.focus(window);
                        cx.notify();
                    })),
            )
            .child(panel)
    }

    fn circuit_tabs(&mut self, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        self.circuit_tab_focus
            .resize_with(self.editor.open_tabs.len(), || {
                cx.focus_handle().tab_stop(true)
            });
        div()
            .flex()
            .items_center()
            .h(px(33.))
            .flex_shrink_0()
            .bg(theme.header)
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .id("circuit-tabs")
                    .track_scroll(&self.circuit_tab_scroll)
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_x_scroll()
                    .children(
                        self.editor
                            .open_tabs
                            .iter()
                            .cloned()
                            .zip(&self.circuit_tab_focus)
                            .map(|(name, focus)| {
                                let selected = name == self.editor.project.current_circuit;
                                button(cx, SharedString::from(format!("tab/{name}")), "", false)
                                    .track_focus(focus)
                                    .h_full()
                                    .min_w(px(92.))
                                    .max_w(px(196.))
                                    .flex_shrink_0()
                                    .gap_2()
                                    .border_r_1()
                                    .border_color(theme.border)
                                    .text_color(if selected { theme.text } else { theme.muted })
                                    .when(selected, |tab| {
                                        tab.bg(theme.background)
                                            .border_t_2()
                                            .border_color(theme.focus)
                                    })
                                    .child(
                                        svg()
                                            .path("chip")
                                            .size(px(15.))
                                            .flex_shrink_0()
                                            .text_color(if selected {
                                                theme.focus
                                            } else {
                                                theme.muted
                                            }),
                                    )
                                    .child(div().truncate().child(name.clone()))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.editor.switch_circuit(&name);
                                        this.focus.focus(window);
                                        cx.notify();
                                    }))
                            }),
                    ),
            )
            .child(
                icons::button(cx, "new-circuit-tab", "plus", "Add Circuit", false)
                    .mx_1()
                    .flex_shrink_0()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.command(Command::AddCircuit, window, cx)
                    })),
            )
    }

    fn drafting_tools(&self, compact: bool, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.global::<Theme>();
        let button_size = px(if compact { 25. } else { 31. });
        let mode = self.editor.canvas.tool_kind_str();
        let tools = [
            ("edit", "edit", "Select (Ctrl+1)"),
            ("wire", "wire", "Wire (Ctrl+2)"),
            ("poke", "poke", "Probe (Ctrl+3)"),
            ("text", "text", "Place Text (Ctrl+4)"),
        ];
        let view = [
            ("fit", "Fit Circuit", Command::Fit, false),
            ("zoom_in", "Zoom In", Command::ZoomIn, false),
            ("zoom_out", "Zoom Out", Command::ZoomOut, false),
            (
                "grid",
                "Toggle Grid",
                Command::Grid,
                self.editor.canvas.show_grid,
            ),
            (
                "ruler",
                "Toggle Rulers",
                Command::Rulers,
                self.editor.canvas.show_rulers,
            ),
            (
                "crosshair",
                "Toggle Crosshair",
                Command::Crosshair,
                self.editor.canvas.show_crosshair,
            ),
        ];
        div()
            .id("drafting-tools")
            .w(px(40.))
            .flex_shrink_0()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(if compact { 2. } else { 4. }))
            .py_1()
            .bg(theme.background)
            .border_r_1()
            .border_color(theme.border)
            .children(tools.map(|(id, icon, label)| {
                icons::button(cx, id, icon, label, mode == id)
                    .size(button_size)
                    .flex_shrink_0()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.command(Command::Mode(id), window, cx)
                    }))
            }))
            .child(
                div()
                    .h(px(1.))
                    .w(px(20.))
                    .my_1()
                    .bg(theme.border)
                    .flex_shrink_0(),
            )
            .children(view.map(|(icon, label, command, active)| {
                icons::button(cx, icon, icon, label, active)
                    .size(button_size)
                    .flex_shrink_0()
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.command(command, window, cx)),
                    )
            }))
    }

    fn toolbar(&mut self, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.global::<Theme>();
        let part = |library, name, icon| {
            icons::button(
                cx,
                name,
                icon,
                name,
                self.editor.canvas.active_tool_id() == (library, name),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.editor.select_component_tool(library, name);
                this.focus.focus(window);
                cx.notify();
            }))
        };
        let bar = div()
            .id("placement-toolbar")
            .track_scroll(&self.placement_scroll)
            .flex()
            .items_center()
            .h(px(33.))
            .flex_shrink_0()
            .overflow_x_scroll()
            .px_1()
            .gap_1()
            .bg(theme.background)
            .border_b_1()
            .border_color(theme.border);
        let tools: Vec<Option<Stateful<Div>>> = if !self.editor.project.file.toolbar.is_empty() {
            use logisim_core::project::ToolbarItem;
            self.editor
                .project
                .file
                .toolbar
                .iter()
                .cloned()
                .enumerate()
                .filter_map(|(index, item)| {
                    let ToolbarItem::Tool {
                        lib_id,
                        tool_name,
                        attrs,
                    } = item
                    else {
                        return Some(None);
                    };
                    if matches!(
                        tool_name.as_str(),
                        "Poke Tool" | "Edit Tool" | "Wiring Tool" | "Text Tool"
                    ) {
                        return None;
                    }
                    let library = lib_id.as_deref().unwrap_or_default();
                    let icon = if tool_name == "Image" {
                        "photo"
                    } else {
                        crate::assets::component_icon_key(library, &tool_name)
                    };
                    let selected =
                        self.editor.canvas.active_tool_id() == (library, tool_name.as_str());
                    Some(Some(
                        icons::button(cx, ("file-tool", index), icon, tool_name.clone(), selected)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(factory) = this
                                    .editor
                                    .project
                                    .registry
                                    .get(lib_id.as_deref(), &tool_name)
                                {
                                    let mut attributes = factory.default_attributes();
                                    for (key, value) in &attrs {
                                        let _ = attributes.set_by_str(key, value);
                                    }
                                    factory.configure(&mut attributes, None);
                                    this.editor.canvas.wire_anchor = None;
                                    this.editor.canvas.edit_wiring = false;
                                    this.editor.canvas.tool = crate::ActiveTool::AddComponent {
                                        factory,
                                        attrs: attributes,
                                    };
                                } else if this.editor.project.file.circuits.contains_key(&tool_name)
                                    && this.editor.project.current_circuit != tool_name
                                {
                                    this.editor.place_subcircuit(&tool_name);
                                }
                                this.focus.focus(window);
                                cx.notify();
                            })),
                    ))
                })
                .collect()
        } else {
            let mut tools = vec![Some(part("Base", "Image", "photo")), None];
            tools.extend(
                [
                    ("input-pin", "Input Pin", false),
                    ("output-pin", "Output Pin", true),
                ]
                .map(|(id, name, output)| {
                    Some(
                        icons::button(cx, id, "pin", name, false).on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.editor.select_pin_tool(output);
                                this.focus.focus(window);
                                cx.notify();
                            },
                        )),
                    )
                }),
            );
            tools.push(None);
            tools.extend(
                [
                    "NOT Gate",
                    "AND Gate",
                    "OR Gate",
                    "XOR Gate",
                    "NAND Gate",
                    "NOR Gate",
                ]
                .map(|name| {
                    Some(part(
                        "Gates",
                        name,
                        crate::assets::component_icon_key("Gates", name),
                    ))
                }),
            );
            tools.extend([
                None,
                Some(part("Memory", "D Flip-Flop", "reg")),
                Some(part("Memory", "Register", "reg")),
            ]);
            tools
        };
        let mut tool_index = 0;
        let bar = bar.children(tools.into_iter().enumerate().map(|(index, tool)| {
            let Some(button) = tool else {
                return div()
                    .h(px(20.))
                    .w(px(1.))
                    .mx_1()
                    .bg(theme.border)
                    .flex_shrink_0()
                    .into_any_element();
            };
            if tool_index == self.placement_focus.len() {
                self.placement_focus
                    .push((cx.focus_handle().tab_stop(true), index));
            }
            let (focus, child_index) = &mut self.placement_focus[tool_index];
            *child_index = index;
            tool_index += 1;
            button.track_focus(focus).flex_shrink_0().into_any_element()
        }));
        self.placement_focus.truncate(tool_index);
        bar
    }

    pub(super) fn modal_overlay() -> Div {
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(gpui::rgba(0x00000058))
            .flex()
            .items_center()
            .justify_center()
            .p_6()
    }

    fn unsaved_dialog(&self, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        Self::modal_overlay().child(
            div()
                .w_full()
                .max_w(px(420.))
                .bg(theme.panel)
                .border_1()
                .border_color(theme.border)
                .shadow_md()
                .child(
                    div()
                        .px_3()
                        .py_2()
                        .bg(theme.header)
                        .border_b_1()
                        .border_color(theme.border)
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child("Save changes?"),
                )
                .child(div().p_3().child(format!(
                    "Keep your changes to {} before continuing?",
                    self.editor.project_name()
                )))
                .child(
                    div()
                        .px_3()
                        .pb_3()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            button(cx, "unsaved-cancel", "Cancel", false).on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.confirm_discard = None;
                                    this.focus.focus(window);
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            button(cx, "unsaved-discard", "Discard Changes", false).on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.resolve_discard(false, window, cx);
                                }),
                            ),
                        )
                        .child(
                            button(cx, "unsaved-save", "Save", true).on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.resolve_discard(true, window, cx);
                                },
                            )),
                        ),
                ),
        )
    }

    fn entry_dialog(&self, entry: &Entry, focused: bool, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        Self::modal_overlay().child(
            div()
                .w(px(400.))
                .bg(theme.panel)
                .border_1()
                .border_color(theme.border)
                .shadow_md()
                .child(
                    div()
                        .bg(theme.header)
                        .border_b_1()
                        .border_color(theme.border)
                        .px_3()
                        .py_2()
                        .child(entry.label.clone()),
                )
                .child(
                    div()
                        .p_3()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .when(entry.options.is_empty(), |body| {
                            body.child(
                                div()
                                    .bg(theme.field)
                                    .border_1()
                                    .border_color(theme.focus)
                                    .px_2()
                                    .py_1()
                                    .overflow_hidden()
                                    .child(entry.selection.field(
                                        &entry.text,
                                        theme.selection,
                                        &self.overlay_focus,
                                        focused,
                                        "",
                                        cx,
                                    )),
                            )
                        })
                        .when(!entry.options.is_empty(), |body| {
                            body.child(
                                div()
                                    .id("property-options")
                                    .max_h(px(260.))
                                    .overflow_y_scroll()
                                    .children(entry.options.iter().cloned().enumerate().map(
                                        |(index, option)| {
                                            button(
                                                cx,
                                                ("option", index),
                                                option.clone(),
                                                option == entry.text,
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, window, cx| {
                                                    if let Some(entry) = &mut this.entry {
                                                        entry.text = option.clone();
                                                    }
                                                    this.submit_entry(window, cx);
                                                    cx.notify();
                                                }),
                                            )
                                        },
                                    )),
                            )
                        })
                        .when_some(entry.error.clone(), |body, error| {
                            body.child(div().text_color(theme.error).child(error))
                        })
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .child(button(cx, "cancel", "Cancel", false).on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.entry = None;
                                        this.focus.focus(window);
                                        cx.notify();
                                    },
                                )))
                                .child(button(cx, "accept", "OK", true).on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.submit_entry(window, cx);
                                        cx.notify();
                                    },
                                ))),
                        ),
                ),
        )
    }
}
