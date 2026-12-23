use super::*;
use gpui::{svg, MouseDownEvent, MouseMoveEvent, MouseUpEvent, SharedString};

#[derive(Clone, Copy)]
pub(super) enum Divider {
    Sidebar,
    Inspector,
    Properties,
}

const LIBRARIES: &[(&str, &str)] = &[
    ("Wiring", "Wiring"),
    ("Gates", "Gates"),
    ("Plexers", "Plexers"),
    ("Arithmetic", "Arithmetic"),
    ("FPArithmetic", "Floating Point Arithmetic"),
    ("Memory", "Memory"),
    ("I/O", "Input/Output"),
    ("TTL", "TTL"),
    ("TCL", "TCL"),
    ("Base", "Base"),
    ("BFH-Praktika", "BFH-Praktika"),
    ("Input/Output-Extra", "Input/Output Extra"),
    ("Soc", "SoC"),
];

impl Workbench {
    pub(super) fn sidebar(&mut self, window: &Window, wide: bool, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let height = (f32::from(window.viewport_size().height) - 100.).max(140.);
        let explorer = div()
            .flex()
            .flex_col()
            .min_h_0()
            .when(wide, |pane| pane.flex_1())
            .when(!wide, |pane| {
                pane.h(px(height * self.editor.prefs.workspace.sidebar_split))
                    .flex_shrink_0()
            })
            .child(self.tabs(cx, [("Project", false), ("Simulation", true)], true))
            .when(!self.simulation_tab, |pane| {
                pane.child(self.circuit_actions(cx))
                    .child(self.filter(window, cx))
            })
            .child(self.explorer(cx));
        div()
            .flex()
            .flex_shrink_0()
            .w(px(self.editor.prefs.workspace.sidebar_width))
            .max_w_1_3()
            .bg(theme.background)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(explorer)
                    .when(!wide, |column| {
                        column
                            .child(self.divider(Divider::Properties, cx))
                            .child(self.inspector_column(cx))
                    }),
            )
            .child(self.divider(Divider::Sidebar, cx))
    }

    pub(super) fn inspector_column(&mut self, cx: &Context<Self>) -> Div {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.tabs(cx, [("Properties", false), ("Signals", true)], false))
            .child(self.inspector(cx))
    }

    fn tabs(&self, cx: &Context<Self>, tabs: [(&'static str, bool); 2], explorer: bool) -> Div {
        let theme = cx.global::<Theme>();
        div()
            .flex()
            .h(px(36.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(theme.border)
            .children(tabs.map(|(label, value)| {
                let active = if explorer {
                    self.simulation_tab == value
                } else {
                    self.state_tab == value
                };
                button(cx, label, label, false)
                    .h_full()
                    .px_3()
                    .text_color(if active { theme.focus } else { theme.muted })
                    .when(active, |tab| tab.border_b_2().border_color(theme.focus))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if explorer {
                            this.simulation_tab = value;
                        } else {
                            this.state_tab = value;
                        }
                        cx.notify();
                    }))
            }))
    }

    fn circuit_actions(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .h(px(33.))
            .px_2()
            .flex_shrink_0()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .pl_1()
                    .text_color(cx.global::<Theme>().muted)
                    .child("Circuits"),
            )
            .children(
                [
                    ("circuit_add", "Add Circuit", Command::AddCircuit),
                    ("arrow_up", "Move Circuit Up", Command::MoveCircuitUp),
                    ("arrow_down", "Move Circuit Down", Command::MoveCircuitDown),
                    ("analyze", "Analyze Circuit", Command::Analyze),
                ]
                .map(|(icon, label, command)| {
                    icons::button(cx, icon, icon, label, false)
                        .w(px(21.))
                        .on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.command(command, window, cx)
                            }),
                        )
                }),
            )
    }

    fn explorer(&self, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.global::<Theme>();
        let mut tree = div()
            .id("project-tree")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_2()
            .bg(theme.background);
        if self.simulation_tab {
            return tree.child(div().px_2().py_1().child(self.editor.sim_state_text()));
        }
        for name in &self.editor.project.file.circuit_order {
            let name = name.clone();
            let current = name == self.editor.project.current_circuit;
            let label = format!("▤  {name}");
            let current_sheet = &self.editor.project.file.circuits[&name];
            tree = tree.child(
                button(
                    cx,
                    SharedString::from(format!("sheet/{name}")),
                    label,
                    current,
                )
                .h(px(22.))
                .pl(px(21.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .rounded_sm()
                .when(current, |row| row.text_color(theme.focus))
                .on_click(cx.listener(
                    move |this, event: &ClickEvent, window, cx| {
                        if event.modifiers().shift {
                            if name != this.editor.project.current_circuit {
                                this.editor.place_subcircuit(&name);
                            }
                        } else {
                            this.editor.switch_circuit(&name);
                        }
                        this.focus.focus(window);
                        cx.notify();
                    },
                )),
            );
            if current {
                for comp in &current_sheet.components {
                    let Some(target) = comp.factory.subcircuit_name(&comp.attrs) else {
                        continue;
                    };
                    let id = comp.id;
                    let label = if comp.label().is_empty() {
                        format!("{target} @ {},{}", comp.location.x, comp.location.y)
                    } else {
                        format!("{} · {target}", comp.label())
                    };
                    tree = tree.child(
                        button(
                            cx,
                            ("instance", id.0 as usize),
                            format!("↳  {label}"),
                            false,
                        )
                        .pl(px(35.))
                        .truncate()
                        .text_color(theme.muted)
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.editor.enter_instance(id);
                                this.focus.focus(window);
                                cx.notify();
                            },
                        )),
                    );
                }
            }
        }
        tree = tree.child(
            div()
                .mt_2()
                .px_1()
                .py_1()
                .text_color(theme.muted)
                .child("Libraries"),
        );
        let filter = self.editor.explorer_filter.to_lowercase();
        let registry = &self.editor.project.registry;
        let ids = registry.library_ids();
        let libs = LIBRARIES
            .iter()
            .copied()
            .filter(|(id, _)| ids.iter().any(|registered| registered == id))
            .chain(
                ids.iter()
                    .map(String::as_str)
                    .filter(|id| !LIBRARIES.iter().any(|(known, _)| known == id))
                    .map(|id| (id, id)),
            );
        let mut has_results = false;
        for (library, title) in libs {
            let components: Vec<_> = registry
                .tools_in_library(library)
                .into_iter()
                .filter(|part| filter.is_empty() || part.to_lowercase().contains(&filter))
                .collect();
            if components.is_empty() {
                continue;
            }
            has_results = true;
            let expanded = !filter.is_empty() || self.expanded.contains(library);
            let id = library.to_string();
            tree = tree.child(
                button(cx, SharedString::from(format!("library/{id}")), "", false)
                    .px_1()
                    .h(px(22.))
                    .gap_2()
                    .child(if expanded { "▾" } else { "▸" })
                    .child(
                        svg()
                            .path(if expanded { "folder_open" } else { "folder" })
                            .size(px(14.))
                            .text_color(theme.muted),
                    )
                    .child(
                        div()
                            .truncate()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(title.to_string()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.expanded.remove(&id) {
                            this.expanded.insert(id.clone());
                        }
                        cx.notify();
                    })),
            );
            if expanded {
                tree = tree.children(components.into_iter().map(|part| {
                    let library = library.to_string();
                    let part = part.clone();
                    let selected =
                        self.editor.canvas.active_tool_id() == (library.as_str(), part.as_str());
                    button(
                        cx,
                        SharedString::from(format!("{library}/{part}")),
                        "",
                        selected,
                    )
                    .h(px(22.))
                    .pl(px(30.))
                    .gap_2()
                    .rounded_sm()
                    .child(
                        svg()
                            .path(crate::assets::component_icon_key(&library, &part))
                            .size(px(14.))
                            .text_color(if selected { theme.focus } else { theme.muted }),
                    )
                    .child(div().truncate().child(part.clone()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.editor.select_component_tool(&library, &part);
                        this.focus.focus(window);
                        cx.notify();
                    }))
                }));
            }
        }
        tree.when(!has_results && !filter.is_empty(), |tree| {
            tree.child(
                div()
                    .px_2()
                    .py_3()
                    .text_color(theme.muted)
                    .child("No matching components"),
            )
        })
    }

    fn filter(&self, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let query = &self.editor.explorer_filter;
        let empty = query.is_empty();
        let focused = self.filter_focus.is_focused(window);
        div()
            .flex()
            .items_center()
            .px_2()
            .gap_1()
            .h(px(45.))
            .flex_shrink_0()
            .child(
                self.action(cx, "filter", "", Command::Filter)
                    .track_focus(&self.filter_focus)
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .bg(theme.field)
                    .h(px(29.))
                    .gap_2()
                    .rounded_sm()
                    .border_1()
                    .border_color(theme.border)
                    .child(
                        svg()
                            .path("search")
                            .size(px(14.))
                            .flex_shrink_0()
                            .text_color(theme.muted),
                    )
                    .text_color(if empty && !focused {
                        theme.muted
                    } else {
                        theme.text
                    })
                    .child(self.filter_selection.field(
                        query,
                        theme.selection,
                        &self.filter_focus,
                        focused,
                        "Find components",
                        cx,
                    )),
            )
            .when(!empty, |row| {
                row.child(button(cx, "clear-filter", "×", false).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.filter_selection
                            .clear(&mut this.editor.explorer_filter);
                        this.filter_focus.focus(window);
                        cx.notify();
                    },
                )))
            })
    }

    fn inspector(&mut self, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.global::<Theme>();
        let pane = div()
            .id(if self.state_tab {
                "signals"
            } else {
                "inspector"
            })
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_2()
            .bg(theme.background);
        if self.state_tab {
            self.inspector_fields.clear();
            let state: SignalState =
                serde_json::from_str(&self.editor.sim_state_json()).unwrap_or_default();
            if state.signals.is_empty() {
                return pane.child(
                    div()
                        .px_2()
                        .py_3()
                        .text_color(theme.muted)
                        .child("No signals in this circuit"),
                );
            }
            return pane.children(state.signals.into_iter().map(|signal| {
                div()
                    .flex()
                    .justify_between()
                    .px_2()
                    .h(px(22.))
                    .border_b_1()
                    .border_color(theme.line)
                    .child(signal.label)
                    .child(div().font_family("monospace").child(signal.value))
            }));
        }
        let inspector: Inspector =
            serde_json::from_str(&self.editor.inspector_json()).unwrap_or_default();
        let mut pane = pane.track_scroll(&self.inspector_scroll).child(
            div()
                .px_2()
                .pt_3()
                .pb_2()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .truncate()
                        .child(inspector.target_name),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.muted)
                        .truncate()
                        .child(inspector.target_subtitle),
                ),
        );
        let mut child_index = 1;
        let mut field_count = 0;
        for group in inspector.groups {
            pane = pane.child(
                div()
                    .px_2()
                    .py_1()
                    .border_y_1()
                    .border_color(theme.line)
                    .bg(theme.panel)
                    .text_color(theme.muted)
                    .child(group.title),
            );
            child_index += 1;
            for row in group.rows {
                let focus = if row.kind == "readonly" {
                    None
                } else {
                    if field_count == self.inspector_fields.len() {
                        self.inspector_fields
                            .push((cx.focus_handle().tab_stop(true), child_index));
                    }
                    let (focus, index) = &mut self.inspector_fields[field_count];
                    *index = child_index;
                    field_count += 1;
                    Some(&*focus)
                };
                pane = pane.child(Self::property_row(row, focus, cx));
                child_index += 1;
            }
            pane = pane.child(div().h(px(8.)));
            child_index += 1;
        }
        self.inspector_fields.truncate(field_count);
        pane
    }

    fn property_row(row: Attribute, focus: Option<&FocusHandle>, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let label = row.label.clone();
        let field_label = match row.kind.as_str() {
            "bool" if row.value == "true" => "On".into(),
            "bool" => "Off".into(),
            _ => row.value.clone(),
        };
        let field = if let Some(focus) = focus {
            button(
                cx,
                SharedString::from(format!("property/{}", row.key)),
                field_label,
                row.kind == "bool" && row.value == "true",
            )
            .track_focus(focus)
            .w_full()
            .h_full()
            .truncate()
            .on_click(cx.listener(move |this, _, window, cx| {
                match row.kind.as_str() {
                    "bool" => {
                        let value = if row.value == "true" { "false" } else { "true" };
                        if let Err(error) = this.editor.set_inspector_attribute(&row.key, value) {
                            this.editor.status_msg = error;
                        }
                    }
                    "pla" => {
                        this.editor.open_inspector_special("pla");
                        this.begin_entry(
                            EntryTarget::PlaPath,
                            "Load PLA truth table from a file",
                            String::new(),
                            window,
                        );
                    }
                    "mem" => {
                        this.editor.open_inspector_special("mem");
                        this.tool_window = Some(tools::ToolWindow::Hex);
                    }
                    _ => {
                        this.begin_entry(
                            EntryTarget::Attribute(row.key.clone()),
                            row.label.clone(),
                            row.value.clone(),
                            window,
                        );
                        if let Some(entry) = &mut this.entry {
                            entry.options = row.options.clone();
                        }
                    }
                }
                cx.notify();
            }))
            .into_any_element()
        } else {
            div().px_2().truncate().child(row.value).into_any_element()
        };
        div()
            .flex()
            .h(px(27.))
            .items_center()
            .border_b_1()
            .border_color(theme.line)
            .child(
                div()
                    .w_1_2()
                    .px_2()
                    .truncate()
                    .text_color(theme.muted)
                    .child(label),
            )
            .child(
                div()
                    .w_1_2()
                    .h_full()
                    .flex()
                    .items_center()
                    .border_l_1()
                    .border_color(theme.line)
                    .child(field),
            )
    }

    pub(super) fn divider(&self, axis: Divider, cx: &Context<Self>) -> Div {
        div()
            .flex_shrink_0()
            .bg(cx.global::<Theme>().border)
            .when(
                matches!(axis, Divider::Sidebar | Divider::Inspector),
                |bar| bar.w(px(5.)).cursor(gpui::CursorStyle::ResizeLeftRight),
            )
            .when(matches!(axis, Divider::Properties), |bar| {
                bar.h(px(5.)).cursor(gpui::CursorStyle::ResizeUpDown)
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, _| this.resizing = Some(axis)),
            )
    }

    pub(super) fn drag_sidebar(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.zoom_drag {
            self.update_zoom(event.position.x, cx);
        }
        match self.resizing {
            Some(Divider::Sidebar) => {
                self.editor.prefs.workspace.sidebar_width = f32::from(event.position.x).clamp(
                    150.,
                    (f32::from(window.viewport_size().width) / 3.).max(150.),
                );
            }
            Some(Divider::Inspector) => {
                let width = f32::from(window.viewport_size().width);
                self.editor.prefs.workspace.inspector_width =
                    (width - f32::from(event.position.x)).clamp(200., width / 3.);
            }
            Some(Divider::Properties) => {
                let height = (f32::from(window.viewport_size().height) - 100.).max(140.);
                self.editor.prefs.workspace.sidebar_split =
                    ((f32::from(event.position.y) - 72.) / height).clamp(0.20, 0.72);
            }
            None => return,
        }
        cx.notify();
    }

    pub(super) fn stop_sidebar_drag(
        &mut self,
        _: &MouseUpEvent,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        if let Some(divider) = self.resizing.take() {
            self.revealed_tab = None;
            let workspace = self.editor.prefs.workspace;
            self.persist_preferences(|prefs| match divider {
                Divider::Sidebar => prefs.workspace.sidebar_width = workspace.sidebar_width,
                Divider::Inspector => prefs.workspace.inspector_width = workspace.inspector_width,
                Divider::Properties => prefs.workspace.sidebar_split = workspace.sidebar_split,
            });
        }
        self.zoom_drag = false;
    }

    pub(super) fn zoom_slider(&self, cx: &Context<Self>) -> Div {
        let view = cx.entity();
        let accent = cx.global::<Theme>().focus;
        let track = cx.global::<Theme>().border;
        let steps = zoom_steps();
        let zoom_percent = self.editor.canvas.view.zoom * 100.;
        let index = steps.partition_point(|step| (*step as f32) < zoom_percent);
        let position = index as f32 / (steps.len() - 1) as f32;
        div()
            .h(px(22.))
            .px_2()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.zoom_drag = true;
                    this.update_zoom(event.position.x, cx);
                }),
            )
            .child(
                canvas(
                    move |bounds, _, cx| view.update(cx, |this, _| this.zoom_track = bounds),
                    move |bounds, _, window, _| {
                        let width = bounds.size.width;
                        let center = bounds.origin.y + bounds.size.height / 2.;
                        let knob = width * position.clamp(0., 1.);
                        let bar = |width| {
                            Bounds::new(gpui::point(bounds.origin.x, center), size(width, px(2.)))
                        };
                        window.paint_quad(gpui::fill(bar(width), track));
                        window.paint_quad(gpui::fill(bar(knob), accent));
                        window.paint_quad(gpui::quad(
                            Bounds::new(
                                gpui::point(bounds.origin.x + knob - px(5.), center - px(4.)),
                                size(px(11.), px(11.)),
                            ),
                            px(6.),
                            accent,
                            px(0.),
                            accent,
                            gpui::BorderStyle::Solid,
                        ));
                    },
                )
                .size_full(),
            )
    }

    fn update_zoom(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let width = f32::from(self.zoom_track.size.width);
        if width > 0. {
            let progress = (f32::from(x - self.zoom_track.origin.x) / width).clamp(0., 1.);
            let steps = zoom_steps();
            let index = (progress * (steps.len() - 1) as f32).round() as usize;
            self.editor.set_zoom_percent(steps[index]);
            cx.notify();
        }
    }
}

fn zoom_steps() -> [i32; 65] {
    std::array::from_fn(|index| match index as i32 {
        index @ 0..=9 => 5 * (index + 1),
        index @ 10..=24 => 50 + 10 * (index - 9),
        index => 200 + 20 * (index - 24),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn zoom_steps_match_java_layout() {
        let steps = super::zoom_steps();
        assert_eq!(
            [steps[0], steps[9], steps[14], steps[24], steps[64]],
            [5, 50, 100, 200, 1000]
        );
        assert!(steps.windows(2).all(|pair| pair[0] < pair[1]));
    }
}
