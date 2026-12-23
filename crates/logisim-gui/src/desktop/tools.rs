use super::{button, paint, Theme, Workbench};
use gpui::{canvas, div, prelude::*, px, ContentMask, Context, Div, FontWeight};
use serde::Deserialize;

#[derive(Clone, Copy)]
pub(super) enum ToolWindow {
    Analyze,
    Spice,
    Chronogram,
    Statistics,
    Preferences,
    Fpga,
    Hex,
    Soc,
}

#[derive(Deserialize, Default)]
struct Analysis {
    status: String,
    in_names: Vec<String>,
    out_names: Vec<String>,
    rows: Vec<Vec<String>>,
    outputs: Vec<Vec<String>>,
    minimal_expr: String,
}

#[derive(Deserialize)]
struct Statistics {
    rows: Vec<StatRow>,
}

#[derive(Deserialize)]
struct StatRow {
    component: String,
    library: String,
    unique: usize,
    recursive: usize,
}

impl Workbench {
    pub(super) fn render_tool_window(&mut self, tool: ToolWindow, cx: &mut Context<Self>) -> Div {
        let (title, content) = match tool {
            ToolWindow::Spice => ("Analog / SPICE", self.spice_panel(cx)),
            ToolWindow::Analyze => ("Combinational Analysis", self.analysis(cx)),
            ToolWindow::Chronogram => ("Chronogram", self.chronogram(cx)),
            ToolWindow::Preferences => ("Preferences", self.preferences(cx)),
            ToolWindow::Fpga => ("FPGA Commander", self.fpga(cx)),
            ToolWindow::Soc => ("SoC Debugger", self.soc(cx)),
            ToolWindow::Hex => ("Hex Editor", self.hex(cx)),
            ToolWindow::Statistics => ("Circuit Statistics", self.statistics(cx)),
        };
        Self::modal_overlay().child(
            div()
                .w_full()
                .max_w(px(820.))
                .max_h_full()
                .h(px(440.))
                .flex()
                .flex_col()
                .bg(cx.global::<Theme>().panel)
                .border_1()
                .border_color(cx.global::<Theme>().border)
                .shadow_md()
                .child(
                    div()
                        .bg(cx.global::<Theme>().header)
                        .h(px(34.))
                        .px_2()
                        .flex()
                        .items_center()
                        .justify_between()
                        .flex_shrink_0()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(
                            button(cx, "close-tool", "Close", false).on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.focus.focus(window);
                                    this.tool_window = None;
                                    cx.notify();
                                },
                            )),
                        ),
                )
                .child(content),
        )
    }

    fn analysis(&self, cx: &mut Context<Self>) -> Div {
        let analysis: Analysis =
            serde_json::from_str(&self.editor.analyze_json()).unwrap_or_default();
        let table = div()
            .id("truth-table")
            .flex_1()
            .overflow_scroll()
            .child(
                div()
                    .flex()
                    .bg(cx.global::<Theme>().header)
                    .font_weight(FontWeight::SEMIBOLD)
                    .children(
                        analysis
                            .in_names
                            .into_iter()
                            .chain(analysis.out_names)
                            .map(|value| cell(value, cx.global::<Theme>().line)),
                    ),
            )
            .children(
                analysis
                    .rows
                    .into_iter()
                    .zip(analysis.outputs)
                    .enumerate()
                    .map(|(row, (inputs, outputs))| {
                        div()
                            .flex()
                            .border_b_1()
                            .border_color(cx.global::<Theme>().line)
                            .children(
                                inputs
                                    .into_iter()
                                    .map(|value| cell(value, cx.global::<Theme>().line)),
                            )
                            .children(outputs.into_iter().enumerate().map(|(column, output)| {
                                button(
                                    cx,
                                    (gpui::SharedString::from(format!("truth-{row}")), column),
                                    output,
                                    false,
                                )
                                .w(px(56.))
                                .flex_shrink_0()
                                .justify_center()
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.editor.analyze_cycle_cell(row, column);
                                        cx.notify();
                                    },
                                ))
                            }))
                    }),
            );
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p_2()
            .gap_2()
            .child(analysis.status)
            .child(table)
            .when(!analysis.minimal_expr.is_empty(), |this| {
                this.child(analysis.minimal_expr)
            })
    }

    fn chronogram(&self, cx: &mut Context<Self>) -> Div {
        let view = cx.entity();
        let waveform = canvas(
            move |bounds, _, cx| {
                view.read(cx)
                    .editor
                    .build_chrono_scene(bounds.size.width.into(), bounds.size.height.into())
            },
            |bounds, scene, window, cx| {
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    paint::paint_scene(&scene, &[], bounds, window, cx);
                });
            },
        )
        .size_full();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .p_1()
                    .gap_1()
                    .child(
                        button(cx, "chrono-scan", "Add Signals", false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.editor.chrono_auto_add();
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        button(cx, "chrono-step", "Step", false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.editor.chrono_step(1);
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        button(cx, "chrono-clear", "Clear", false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.editor.chrono_clear();
                                cx.notify();
                            },
                        )),
                    ),
            )
            .child(div().flex_1().min_h_0().child(waveform))
    }

    fn statistics(&self, cx: &Context<Self>) -> Div {
        let rows = serde_json::from_str::<Statistics>(&self.editor.stats_json())
            .map(|payload| payload.rows)
            .unwrap_or_default();
        let row = |columns: [String; 4]| {
            div()
                .flex()
                .border_b_1()
                .border_color(cx.global::<Theme>().line)
                .h(px(24.))
                .children(columns.map(|label| div().w_1_4().px_2().truncate().child(label)))
        };
        div().flex_1().min_h_0().child(
            div()
                .id("circuit-statistics")
                .size_full()
                .overflow_y_scroll()
                .child(
                    row(["Component", "Library", "This Circuit", "Recursive"].map(String::from))
                        .font_weight(FontWeight::SEMIBOLD)
                        .bg(cx.global::<Theme>().header),
                )
                .children(rows.into_iter().map(|item| {
                    row([
                        item.component,
                        item.library,
                        item.unique.to_string(),
                        item.recursive.to_string(),
                    ])
                })),
        )
    }
}

fn cell(value: String, line: gpui::Rgba) -> Div {
    div()
        .flex()
        .justify_center()
        .items_center()
        .w(px(56.))
        .h(px(24.))
        .flex_shrink_0()
        .border_r_1()
        .border_color(line)
        .child(value)
}

#[derive(Deserialize, Default)]
struct HexTable {
    memories: Vec<MemoryChoice>,
    status: String,
    rows: Vec<HexRow>,
}

#[derive(Deserialize)]
struct MemoryChoice {
    id: String,
    label: String,
    selected: bool,
}

#[derive(Deserialize)]
struct HexRow {
    addr: String,
    words: Vec<String>,
}

impl Workbench {
    fn preferences(&self, cx: &Context<Self>) -> Div {
        use super::Command;
        div()
            .p_3()
            .flex()
            .flex_col()
            .gap_1()
            .child(self.action(
                cx,
                "theme",
                if self.editor.prefs.dark_theme {
                    "☑ Dark Theme"
                } else {
                    "☐ Dark Theme"
                },
                Command::ToggleTheme,
            ))
            .child(self.action(
                cx,
                "grid",
                if self.editor.canvas.show_grid {
                    "☑ Show Grid"
                } else {
                    "☐ Show Grid"
                },
                Command::Grid,
            ))
            .child(
                button(cx, "gate-shape", "Change Gate Shape", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.editor.toggle_gate_shape();
                        let shape = this.editor.prefs.gate_shape;
                        this.persist_preferences(|prefs| prefs.gate_shape = shape);
                        cx.notify();
                    },
                )),
            )
    }

    fn fpga(&self, cx: &Context<Self>) -> Div {
        use super::EntryTarget;
        use crate::synthesis::VerilogAction;
        use logisim_data::prefs::HdlLanguage;
        let state = &self.editor.fpga;
        let selected = state.selected_profile.as_ref().map(|(key, _)| key.as_str());
        let profile = state.selected_profile.as_ref().map(|(_, board)| board);
        let vhdl = state.lang == HdlLanguage::Vhdl;
        let project = &self.editor.project;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p_2()
            .gap_2()
            .when(
                state.verilog_job.is_none() && state.build.is_none(),
                |pane| {
                    pane.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child("Build source")
                            .children(
                                [("Verilog files", false), ("Schematic", true)]
                                    .into_iter()
                                    .map(|(label, schematic)| {
                                        button(cx, label, label, state.build_schematic == schematic)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.editor.fpga.build_schematic = schematic;
                                                cx.notify();
                                            }))
                                    }),
                            )
                            .when(state.build_schematic, |bar| {
                                bar.child(format!(
                                    "{} → Verilog · Choose a board, then add an optional wrapper.",
                                    project.current_circuit
                                ))
                            }),
                    )
                },
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .flex_wrap()
                    .when(state.verilog_job.is_some(), |bar| {
                        bar.child(button(cx, "cancel-verilog", "Cancel", true).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.editor.fpga.verilog_job = None;
                                this.synthesis_timer = None;
                                this.editor.fpga.status = "Verilog job cancelled".into();
                                cx.notify();
                            }),
                        ))
                    })
                    .when(
                        state.verilog_job.is_none() && state.build.is_none(),
                        |bar| {
                            bar.children(
                                [
                                    ("synthesize", "Synthesize .v…", VerilogAction::Synthesize),
                                    ("lint-verilog", "Lint .v…", VerilogAction::Lint),
                                    (
                                        "simulate-verilog",
                                        "Run testbench…",
                                        VerilogAction::Simulate,
                                    ),
                                ]
                                .into_iter()
                                .map(|(id, label, action)| {
                                    button(cx, id, label, false).on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            let prompt = match action {
                                            VerilogAction::Synthesize => "Verilog source path",
                                            VerilogAction::Lint => {
                                                "Trusted Verilog paths (; separated)"
                                            }
                                            VerilogAction::Simulate => {
                                                "Trusted source and testbench paths (; separated)"
                                            }
                                        };
                                            this.begin_entry(
                                                EntryTarget::VerilogSource(action),
                                                prompt,
                                                this.editor.fpga.verilog_path.clone(),
                                                window,
                                            );
                                            cx.notify();
                                        },
                                    ))
                                }),
                            )
                        },
                    )
                    .when(state.build.is_some(), |bar| {
                        bar.child(button(cx, "cancel-build", "Cancel build", true).on_click(
                            cx.listener(|this, _, _, cx| {
                                if this.editor.fpga.build.take().is_some() {
                                    this.build_timer = None;
                                    this.editor.fpga.build_snapshot = None;
                                    this.editor.fpga.status = "FPGA build cancelled".into();
                                }
                                cx.notify();
                            }),
                        ))
                    })
                    .when(
                        state.verilog_job.is_none() && state.build.is_none(),
                        |bar| {
                            bar.children(
                                [
                                    ("icestick-hx1k", "iCEstick 12 MHz"),
                                    ("ulx3s-85f", "ULX3S 25 MHz"),
                                ]
                                .into_iter()
                                .map(|(board, label)| {
                                    button(cx, board, label, selected == Some(board)).on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            if let Err(error) =
                                                this.editor.fpga.select_profile(board)
                                            {
                                                this.editor.fpga.status = error.to_string();
                                            }
                                            cx.notify();
                                        }),
                                    )
                                }),
                            )
                            .child(
                                button(
                                    cx,
                                    "build-profile",
                                    "Custom profile…",
                                    selected.is_some_and(|s| s.ends_with(".json")),
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.begin_entry(
                                            EntryTarget::BuildProfile,
                                            "Board profile (.json) path",
                                            String::new(),
                                            window,
                                        );
                                        cx.notify();
                                    },
                                )),
                            )
                            .when(profile.is_some(), |bar| {
                                bar.child(button(cx, "build-target", "Build…", true).on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.begin_build_sources(window);
                                        cx.notify();
                                    }),
                                ))
                            })
                        },
                    )
                    .child(
                        button(cx, "board", "Load Board XML…", false).on_click(cx.listener(
                            |this, _, window, cx| {
                                this.begin_entry(
                                    EntryTarget::FpgaBoard,
                                    "Board XML path",
                                    this.editor.fpga.board_path.clone(),
                                    window,
                                );
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        button(
                            cx,
                            "language",
                            if vhdl {
                                "VHDL (experimental)"
                            } else {
                                "Verilog"
                            },
                            false,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.editor.fpga.lang = if vhdl {
                                HdlLanguage::Verilog
                            } else {
                                HdlLanguage::Vhdl
                            };
                            cx.notify();
                        })),
                    )
                    .child(button(cx, "drc", "Run DRC", false).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.editor.fpga_run_drc(vhdl);
                            cx.notify();
                        },
                    )))
                    .child(
                        button(cx, "generate", "Generate HDL", false).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.editor.fpga_generate(vhdl);
                                cx.notify();
                            },
                        )),
                    )
                    .when(!state.generated_files.is_empty(), |bar| {
                        bar.child(
                            button(cx, "write", "Export HDL…", false).on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.begin_entry(
                                        EntryTarget::FpgaOutput,
                                        "New export directory",
                                        String::new(),
                                        window,
                                    );
                                    cx.notify();
                                },
                            )),
                        )
                    }),
            )
            .child(state.status.clone())
            .when_some(
                state.build_snapshot.as_ref(),
                |pane, (circuit, revision)| {
                    let stale =
                        *revision != project.revision || circuit != &project.current_circuit;
                    let label = format!("Schematic · {circuit} · revision {revision}");
                    pane.child(if stale {
                        div()
                            .text_color(cx.global::<Theme>().error)
                            .child(format!("STALE · {label} · Rebuild for the current design"))
                    } else {
                        div().child(label)
                    })
                },
            )
            .child(
                div()
                    .id("fpga-output")
                    .track_scroll(&self.build_scroll)
                    .when(
                        !state.build_report.is_empty() && state.built_profile.as_ref() != profile,
                        |body| {
                            body.child(
                                div()
                                    .text_color(cx.global::<Theme>().error)
                                    .child("STALE · Report uses a different board profile"),
                            )
                        },
                    )
                    .when_some(profile.filter(|_| state.review_profile), |body, board| {
                        let theme = cx.global::<Theme>();
                        let row = |port: &str, direction: &str, pin: &str| {
                            div()
                                .flex()
                                .gap_2()
                                .child(div().min_w(px(170.)).child(port.to_owned()))
                                .child(div().w(px(90.)).child(direction.to_owned()))
                                .child(pin.to_owned())
                        };
                        body.child(
                            div()
                                .bg(theme.field)
                                .p_2()
                                .mb_2()
                                .child(format!(
                                    "{}  ·  {} MHz  ·  Profile assignments",
                                    board.id(),
                                    board.frequency
                                ))
                                .child(
                                    row("Port", "Direction", "Package pin").text_color(theme.muted),
                                )
                                .children(board.assignments().map(|(port, dir, pin)| {
                                    row(port, dir, pin).font_family("monospace")
                                })),
                        )
                    })
                    .when(
                        !state.build_excerpts.is_empty() && !state.review_profile,
                        |body| {
                            let theme = cx.global::<Theme>();
                            body.when_some(
                                state
                                    .selected_excerpt
                                    .and_then(|index| state.build_excerpts.get(index)),
                                |body, snippet| {
                                    body.child(
                                        div()
                                            .bg(theme.field)
                                            .p_1()
                                            .font_family("monospace")
                                            .child(format!("Snapshot · {}", snippet.location))
                                            .children(snippet.lines.iter().map(|(line, text)| {
                                                div()
                                                    .when(*line == snippet.target, |row| {
                                                        row.bg(theme.selection)
                                                    })
                                                    .child(format!("{line:>5} │ {text}"))
                                            })),
                                    )
                                },
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .flex_wrap()
                                    .gap_1()
                                    .child("Critical path")
                                    .children(state.build_excerpts.iter().enumerate().map(
                                        |(index, snippet)| {
                                            let active = state.selected_excerpt == Some(index);
                                            button(
                                                cx,
                                                gpui::SharedString::from(format!(
                                                    "fpga-source-{index}"
                                                )),
                                                snippet.location.clone(),
                                                active,
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.editor.fpga.selected_excerpt =
                                                        (!active).then_some(index);
                                                    this.build_scroll
                                                        .set_offset(gpui::point(px(0.), px(0.)));
                                                    cx.notify();
                                                }),
                                            )
                                        },
                                    )),
                            )
                        },
                    )
                    .when(!state.build_report.is_empty(), |body| {
                        let report = div()
                            .font_family("monospace")
                            .child(state.build_report.clone());
                        body.child(if state.build_failed {
                            report.text_color(cx.global::<Theme>().error)
                        } else {
                            report
                        })
                    })
                    .when(!state.synthesis_report.is_empty(), |body| {
                        body.child(
                            div()
                                .font_family("monospace")
                                .child(state.synthesis_report.clone()),
                        )
                    })
                    .flex_1()
                    .min_h_0()
                    .overflow_scroll()
                    .children(
                        state
                            .issues
                            .iter()
                            .map(|issue| div().child(issue.message.clone())),
                    )
                    .children(state.generated_files.keys().cloned().map(|name| {
                        button(
                            cx,
                            gpui::SharedString::from(format!("hdl/{name}")),
                            name.clone(),
                            name == state.selected_file,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.editor.fpga.selected_file = name.clone();
                            cx.notify();
                        }))
                    }))
                    .when_some(
                        state.generated_files.get(&state.selected_file),
                        |body, code| body.child(div().font_family("monospace").child(code.clone())),
                    ),
            )
    }

    fn hex(&mut self, cx: &Context<Self>) -> Div {
        use super::EntryTarget;
        let data: HexTable = serde_json::from_str(&self.editor.hex_json()).unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p_2()
            .gap_1()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .children(data.memories.into_iter().filter_map(|memory| {
                        let id = memory.id.parse::<u64>().ok()?;
                        Some(
                            button(
                                cx,
                                gpui::SharedString::from(format!("memory/{id}")),
                                memory.label,
                                memory.selected,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.editor.hex.target_comp_id = Some(id);
                                    cx.notify();
                                },
                            )),
                        )
                    })),
            )
            .child(data.status)
            .child(
                div()
                    .id("hex-words")
                    .flex_1()
                    .min_h_0()
                    .overflow_scroll()
                    .font_family("monospace")
                    .children(data.rows.into_iter().enumerate().map(|(row, data)| {
                        div()
                            .flex()
                            .gap_1()
                            .items_center()
                            .child(div().w(px(64.)).child(data.addr))
                            .children(data.words.into_iter().enumerate().map(
                                move |(col, value)| {
                                    let addr = format!("{:X}", row * 8 + col);
                                    button(
                                        cx,
                                        (gpui::SharedString::from(format!("hex/{row}")), col),
                                        value.clone(),
                                        false,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            this.begin_entry(
                                                EntryTarget::HexWord(addr.clone()),
                                                format!("Value at {addr}"),
                                                value.clone(),
                                                window,
                                            );
                                            cx.notify();
                                        },
                                    ))
                                },
                            ))
                    })),
            )
    }
}

#[derive(Deserialize, Default)]
struct ProcessorState {
    asm_status: String,
    cpus: Vec<CpuDump>,
    vga_info: String,
}

#[derive(Deserialize)]
struct CpuDump {
    title: String,
    regs: Vec<String>,
}

impl Workbench {
    fn soc(&self, cx: &Context<Self>) -> Div {
        let state: ProcessorState =
            serde_json::from_str(&self.editor.soc_json()).unwrap_or_default();
        let arch = self.editor.soc.asm_arch;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p_2()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        button(
                            cx,
                            "arch",
                            if arch == 0 { "RV32IM" } else { "Nios II" },
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.editor.soc.asm_arch ^= 1;
                            cx.notify();
                        })),
                    )
                    .child(self.path_button(
                        cx,
                        "assembly",
                        "Assemble Source File…",
                        super::EntryTarget::AssemblyPath,
                    ))
                    .child(self.action(cx, "cpu-step", "Step Simulation", super::Command::Step))
                    .child(self.action(cx, "cpu-cycle", "Tick Full Cycle", super::Command::Cycle)),
            )
            .child(
                div()
                    .id("soc-state")
                    .flex_1()
                    .min_h_0()
                    .overflow_scroll()
                    .font_family("monospace")
                    .child(state.asm_status)
                    .child(state.vga_info)
                    .children(state.cpus.into_iter().map(|cpu| {
                        div()
                            .flex()
                            .flex_col()
                            .pb_2()
                            .child(cpu.title)
                            .children(cpu.regs.into_iter().map(|register| div().child(register)))
                    })),
            )
    }

    fn path_button(
        &self,
        cx: &Context<Self>,
        id: &'static str,
        label: &'static str,
        target: super::EntryTarget,
    ) -> gpui::Stateful<Div> {
        button(cx, id, label, false).on_click(cx.listener(move |this, _, window, cx| {
            this.begin_entry(target.clone(), label, String::new(), window);
            cx.notify();
        }))
    }
}

impl Workbench {
    fn spice_panel(&self, cx: &Context<Self>) -> Div {
        use super::EntryTarget;
        let state = &self.editor.spice;
        let summary: logisim_spice::SpiceSummaryJson =
            serde_json::from_str(&state.summary_json).unwrap_or_default();
        let path_action = |id, label, target: EntryTarget| {
            button(cx, id, label, false).on_click(cx.listener(move |this, _, window, cx| {
                this.begin_entry(target.clone(), label, String::new(), window);
                cx.notify();
            }))
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p_2()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .child(
                        button(
                            cx,
                            "spice-run",
                            if state.job.is_some() {
                                "Cancel"
                            } else {
                                "Run Schematic"
                            },
                            state.job.is_some(),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.editor.spice.job.take().is_some() {
                                this.spice_timer = None;
                                this.editor.spice.status = "Simulation cancelled".into();
                            } else {
                                this.run_spice(None, cx);
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            cx,
                            "spice-analysis",
                            format!("Analysis: {}", state.analysis_cmd),
                            false,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.begin_entry(
                                EntryTarget::SpiceAnalysis,
                                "SPICE analysis directive (.op, .tran, .ac, .dc, or auto)",
                                this.editor.spice.analysis_cmd.clone(),
                                window,
                            );
                            cx.notify();
                        })),
                    )
                    .child(
                        button(cx, "solver", format!("Solver · {}", state.backend), false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                let s = &mut this.editor.spice;
                                s.backend = match s.backend.as_str() {
                                    "auto" => "thevenin",
                                    "thevenin" if s.ngspice_available => "ngspice",
                                    _ => "auto",
                                }
                                .into();
                                cx.notify();
                            })),
                    )
                    .child(path_action(
                        "spice-deck",
                        "Run Netlist File…",
                        EntryTarget::SpiceDeck,
                    ))
                    .child(path_action("spice-raw", "Open RAW…", EntryTarget::SpiceRaw))
                    .when(state.report.is_some(), |bar| {
                        bar.child(path_action("save-raw", "Save RAW…", EntryTarget::SaveRaw))
                            .child(path_action("save-csv", "Save CSV…", EntryTarget::SaveCsv))
                    }),
            )
            .child(
                div()
                    .text_color(if summary.error.is_empty() {
                        cx.global::<Theme>().text
                    } else {
                        cx.global::<Theme>().error
                    })
                    .child(state.status.clone()),
            )
            .child(
                div()
                    .id("spice-results")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(
                        summary
                            .warnings
                            .into_iter()
                            .map(|warning| div().child(warning)),
                    )
                    .when(summary.ok, |results| {
                        results
                            .children(summary.op_nodes.into_iter().map(|(name, value)| {
                                div()
                                    .px_2()
                                    .font_family("monospace")
                                    .child(format!("{name}  {value:.6e}"))
                            }))
                            .when(!state.measurement_text.is_empty(), |results| {
                                results.child(
                                    div()
                                        .px_2()
                                        .font_family("monospace")
                                        .child(state.measurement_text.clone()),
                                )
                            })
                            .children(
                                summary
                                    .traces
                                    .into_iter()
                                    .filter(|trace| trace.points_preview.len() > 1)
                                    .enumerate()
                                    .filter(|(i, _)| {
                                        state.trace_view.as_ref().is_none_or(|v| v.trace == *i)
                                    })
                                    .map(|(index, trace)| self.trace_panel(index, trace, cx)),
                            )
                    })
                    .when(!state.netlist_text.is_empty(), |results| {
                        results.child(
                            div()
                                .p_2()
                                .font_family("monospace")
                                .child(state.netlist_text.clone()),
                        )
                    }),
            )
    }
}

impl Workbench {
    fn trace_panel(
        &self,
        index: usize,
        mut trace: logisim_spice::TraceSeriesJson,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.global::<Theme>();
        let state = &self.editor.spice;
        let mut pane = div().flex().flex_col();
        let toggle = button(
            cx,
            ("inspect-trace", index),
            if state.trace_view.is_some() {
                "All signals"
            } else {
                "Inspect"
            },
            false,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            let view = &mut this.editor.spice.trace_view;
            if view.take().is_none() {
                *view = Some(logisim_spice::trace::TraceWindow {
                    trace: index,
                    ..Default::default()
                });
            }
            cx.notify();
        }));
        let mut controls = div().flex().flex_wrap().items_center().child(toggle);
        let mut cursors = Vec::new();
        if let (Some(view), Some(report)) = (&state.trace_view, &state.report) {
            let points = report.trace_points(&trace);
            if let Some(&(x, y)) = points.get(view.cursor) {
                let len = points.len();
                let range = view.range(len);
                let step = (range.len() / 4).max(1);
                let stride = range.len().div_ceil(1000);
                trace.points_preview = points[range.clone()]
                    .iter()
                    .step_by(stride)
                    .copied()
                    .collect();
                if (range.len() - 1) % stride != 0 {
                    trace.points_preview.push(points[range.end - 1]);
                }
                cursors.push(x);
                let mut readout = format!("B   x {x:.5e}    y {y:.5e}");
                if let Some(&(a, b)) = view.anchor.and_then(|i| points.get(i)) {
                    cursors.push(a);
                    readout.push_str(&format!("    Δx {:.5e}    Δy {:.5e}", x - a, y - b));
                }
                for (key, label) in [
                    "−",
                    "+",
                    "←",
                    "→",
                    "Prev sample",
                    "Next sample",
                    "Mark A",
                    "Fit",
                ]
                .into_iter()
                .enumerate()
                {
                    controls =
                        controls.child(button(cx, ("trace-control", key), label, false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                let Some(v) = this.editor.spice.trace_view.as_mut() else {
                                    return;
                                };
                                match key {
                                    0 => v.zoom = v.zoom.saturating_sub(1),
                                    1 => v.zoom = (v.zoom + 1).min(len.ilog2()),
                                    2 => v.cursor = v.cursor.saturating_sub(step),
                                    3 => v.cursor = (v.cursor + step).min(len - 1),
                                    4 => v.cursor = v.cursor.saturating_sub(1),
                                    5 => v.cursor = (v.cursor + 1).min(len - 1),
                                    6 => v.anchor = Some(v.cursor),
                                    _ => v.zoom = 0,
                                }
                                cx.notify();
                            }),
                        ));
                }
                pane = pane.child(div().px_2().font_family("monospace").child(readout));
            }
        }
        pane.child(controls)
            .child(spice_trace(trace, theme, cursors))
    }
}

fn spice_trace(trace: logisim_spice::TraceSeriesJson, theme: &Theme, cursors: Vec<f64>) -> Div {
    let title = format!(
        "{} · {}{}",
        trace.plot_name,
        trace.name,
        if trace.is_complex { " (dB)" } else { "" }
    );
    let bounds = trace
        .points_preview
        .iter()
        .filter(|(x, y)| x.is_finite() && y.is_finite())
        .fold(None, |range, &(x, y)| {
            Some(range.map_or(
                (x, x, y, y),
                |(xmin, xmax, ymin, ymax): (f64, f64, f64, f64)| {
                    (xmin.min(x), xmax.max(x), ymin.min(y), ymax.max(y))
                },
            ))
        });
    let Some((xmin, xmax, ymin, ymax)) = bounds else {
        return div().px_2().child(format!("{title} · No finite samples"));
    };
    let axis_name = match trace.axis_name.to_ascii_lowercase().as_str() {
        "time" => "Time (s)".to_owned(),
        "frequency" => "Frequency (Hz)".to_owned(),
        _ => trace.axis_name,
    };
    let (background, grid, color) = (theme.field, theme.border, theme.focus);
    let midpoint = |min: f64, max: f64| min / 2. + max / 2.;
    let ticks = |min: f64, max: f64| {
        if min == max {
            [String::new(), format!("{min:.3e}"), String::new()]
        } else {
            [
                format!("{min:.3e}"),
                format!("{:.3e}", midpoint(min, max)),
                format!("{max:.3e}"),
            ]
        }
    };
    let y_ticks = ticks(ymin, ymax);
    let x_ticks = ticks(xmin, xmax);
    div()
        .mx_2()
        .my_1()
        .p_2()
        .border_1()
        .border_color(theme.line)
        .child(div().pb_2().font_weight(FontWeight::SEMIBOLD).child(title))
        .child(
            div()
                .flex()
                .gap_2()
                .child(
                    div()
                        .w(px(70.))
                        .h(px(116.))
                        .flex()
                        .flex_col()
                        .justify_between()
                        .font_family("monospace")
                        .text_size(px(11.))
                        .text_color(theme.muted)
                        .children(y_ticks.into_iter().rev().map(|value| div().child(value))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            canvas(
                                |_, _, _| (),
                                move |bounds, (), window, _| {
                                    window.paint_quad(gpui::fill(bounds, background));
                                    for ratio in [0.0_f32, 0.5, 1.0] {
                                        let dx = (bounds.size.width - px(1.)) * ratio;
                                        let dy = (bounds.size.height - px(1.)) * ratio;
                                        let vertical = gpui::Bounds::new(
                                            bounds.origin + gpui::point(dx, px(0.)),
                                            gpui::size(px(1.), bounds.size.height),
                                        );
                                        let horizontal = gpui::Bounds::new(
                                            bounds.origin + gpui::point(px(0.), dy),
                                            gpui::size(bounds.size.width, px(1.)),
                                        );
                                        window.paint_quad(gpui::fill(vertical, grid));
                                        window.paint_quad(gpui::fill(horizontal, grid));
                                    }
                                    window.with_content_mask(
                                        Some(ContentMask { bounds }),
                                        |window| {
                                            let normalize = |v: f64, min: f64, max: f64| {
                                                if min == max {
                                                    0.5
                                                } else {
                                                    ((v / 2. - min / 2.) / (max / 2. - min / 2.))
                                                        as f32
                                                }
                                            };
                                            for &x in &cursors {
                                                if x >= xmin && x <= xmax {
                                                    let dx = px(1.)
                                                        + (bounds.size.width - px(2.))
                                                            * normalize(x, xmin, xmax);
                                                    window.paint_quad(gpui::fill(
                                                        gpui::Bounds::new(
                                                            bounds.origin + gpui::point(dx, px(0.)),
                                                            gpui::size(px(1.), bounds.size.height),
                                                        ),
                                                        color,
                                                    ));
                                                }
                                            }
                                            let mut path = gpui::PathBuilder::stroke(px(1.5));
                                            let mut connected = false;
                                            for &(x, y) in &trace.points_preview {
                                                if !x.is_finite() || !y.is_finite() {
                                                    connected = false;
                                                    continue;
                                                }
                                                let point = bounds.origin
                                                    + gpui::point(
                                                        px(1.)
                                                            + (bounds.size.width - px(2.))
                                                                * normalize(x, xmin, xmax),
                                                        px(1.)
                                                            + (bounds.size.height - px(2.))
                                                                * (1. - normalize(y, ymin, ymax)),
                                                    );
                                                if connected {
                                                    path.line_to(point);
                                                } else {
                                                    path.move_to(point);
                                                }
                                                connected = true;
                                            }
                                            if let Ok(path) = path.build() {
                                                window.paint_path(path, color);
                                            }
                                        },
                                    );
                                },
                            )
                            .w_full()
                            .h(px(116.)),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .font_family("monospace")
                                .text_size(px(11.))
                                .text_color(theme.muted)
                                .children(x_ticks.map(|value| div().child(value))),
                        )
                        .child(div().text_center().text_color(theme.muted).child(axis_name)),
                ),
        )
}

impl Workbench {
    pub(super) fn show_workspace(&mut self, tab: &str) {
        self.editor.bottom_dock_open = tab != "design";
        self.editor.bottom_dock_tab = tab.into();
    }

    pub(super) fn workspace_bar(&self, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let active = if self.editor.bottom_dock_open {
            &self.editor.bottom_dock_tab
        } else {
            "design"
        };
        div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .bg(theme.header)
            .border_b_1()
            .border_color(theme.border)
            .px_2()
            .gap_1()
            .children(
                [
                    ("design", "Design"),
                    ("vectors", "Verify"),
                    ("waveforms", "Analyze"),
                    ("build", "Build"),
                ]
                .into_iter()
                .map(|(tab, label)| {
                    button(cx, tab, label, active == tab)
                        .h(px(30.))
                        .text_color(if active == tab {
                            theme.focus
                        } else {
                            theme.muted
                        })
                        .when(active == tab, |b| b.border_b_2().border_color(theme.focus))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.show_workspace(tab);
                            cx.notify();
                        }))
                }),
            )
            .child(
                div()
                    .id("hierarchy-path")
                    .flex()
                    .items_center()
                    .ml_2()
                    .min_w_0()
                    .overflow_x_scroll()
                    .text_color(theme.muted)
                    .child(div().flex_shrink_0().child(self.editor.project_name()))
                    .children(
                        self.editor
                            .circuit_stack
                            .iter()
                            .enumerate()
                            .map(|(index, name)| {
                                button(cx, ("crumb", index), format!("/  {name}"), false)
                                    .flex_shrink_0()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.editor.navigate_breadcrumb(index);
                                        this.focus.focus(window);
                                        cx.notify();
                                    }))
                            }),
                    ),
            )
    }

    pub(super) fn workspace_panel(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let tv = &self.editor.tv;
        let analyze = self.editor.bottom_dock_tab == "waveforms";
        if self.editor.bottom_dock_tab == "build" {
            return self.fpga(cx);
        }
        if analyze && tv.report.is_none() {
            return self.chronogram(cx);
        }
        let theme = cx.global::<Theme>();
        let stale = tv.revision != self.editor.project.revision;
        let mut bar = div()
            .flex()
            .items_center()
            .gap_2()
            .flex_shrink_0()
            .child(self.path_button(
                cx,
                "load-vector",
                "Run vector…",
                super::EntryTarget::VectorPath,
            ));
        let Some(report) = &tv.report else {
            return div().p_2().child(bar).child(if tv.error.is_empty() {
                div()
                    .text_color(theme.muted)
                    .child("Load a vector file to check the active circuit.")
            } else {
                div().text_color(theme.error).child(tv.error.clone())
            });
        };
        let verdict = if stale {
            "STALE"
        } else if report.passed() {
            "PASS"
        } else {
            "FAIL"
        };
        bar = bar
            .child(self.path_button(
                cx,
                "export-run",
                "Export run…",
                super::EntryTarget::RunOutput,
            ))
            .child(
                button(cx, "rerun", "Rerun", false).on_click(cx.listener(|this, _, _, cx| {
                    let text = this.editor.tv.text.clone();
                    this.editor.switch_circuit(&this.editor.tv.top.clone());
                    this.editor.tv_run(&text);
                    cx.notify();
                })),
            )
            .child(
                div()
                    .text_color(if stale || !report.passed() {
                        theme.error
                    } else {
                        theme.active_signal
                    })
                    .child(format!(
                        "{verdict}  {}/{}",
                        report.passed_rows, report.total_rows
                    )),
            )
            .when(analyze, |bar| {
                bar.child(
                    button(
                        cx,
                        "baseline",
                        if tv.baseline.is_some() {
                            "Unpin"
                        } else {
                            "Pin baseline"
                        },
                        tv.baseline.is_some(),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        let tv = &mut this.editor.tv;
                        if tv.baseline.take().is_none() {
                            tv.baseline = Some((tv.top.clone(), tv.traces.clone()));
                        }
                        cx.notify();
                    })),
                )
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.muted)
                    .child(format!("{}  /  Digital  /  {}", tv.top, tv.path)),
            );
        let mut rows = div().id("run-rows").flex_1().min_h_0().overflow_y_scroll();
        if analyze {
            bar = bar.child(button(cx, "probe-selected", "Probe net", false).on_click(
                cx.listener(|this, _, _, cx| {
                    if let Err(error) = this.editor.probe_selection() {
                        this.editor.status_msg = error.to_string();
                    }
                    cx.notify();
                }),
            ));
            let count = (((width - 160.) / 60.) as usize)
                .max(1)
                .min(report.total_rows);
            let first = tv
                .cursor
                .saturating_sub(count / 2)
                .min(report.total_rows - count);
            let end = first + count;
            let cell = ((width - 160.) / count as f32).min(150.);
            let marker = tv.marker.map_or_else(
                || "Mark A".into(),
                |a| format!("Δ {} rows", tv.cursor.abs_diff(a)),
            );
            rows = rows.child(
                div()
                    .flex()
                    .child(
                        button(cx, "marker", marker, tv.marker.is_some())
                            .w(px(128.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let tv = &mut this.editor.tv;
                                tv.marker = if tv.marker.is_some() {
                                    None
                                } else {
                                    Some(tv.cursor)
                                };
                                cx.notify();
                            })),
                    )
                    .children((first..end).map(|i| {
                        div()
                            .w(px(cell))
                            .px_2()
                            .text_color(if i == tv.cursor || Some(i) == tv.marker {
                                theme.focus
                            } else {
                                theme.muted
                            })
                            .child(format!(
                                "{}{}",
                                if Some(i) == tv.marker { "A · " } else { "" },
                                i + 1
                            ))
                    })),
            );
            for (index, trace) in tv.traces.iter().enumerate() {
                let baseline = tv
                    .baseline
                    .as_ref()
                    .filter(|(top, _)| top == &tv.top)
                    .and_then(|(_, traces)| traces.iter().find(|t| t.name == trace.name));
                rows = rows.child(
                    div()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .w(px(128.))
                                .truncate()
                                .text_color(if index == tv.signal {
                                    theme.focus
                                } else {
                                    theme.text
                                })
                                .child(trace.name.clone()),
                        )
                        .children((first..end).map(|row| {
                            let value = trace.samples[row];
                            let prior = baseline
                                .and_then(|t| t.samples.get(row))
                                .filter(|v| **v != value);
                            let label = prior.map_or_else(
                                || value.to_display_string(),
                                |v| format!("{v}→{value}"),
                            );
                            button(
                                cx,
                                ("sample", index * report.total_rows + row),
                                label,
                                row == tv.cursor,
                            )
                            .w(px(cell))
                            .h(px(26.))
                            .relative()
                            .border_l_1()
                            .border_color(theme.border)
                            .when(Some(row) == tv.marker, |b| b.border_color(theme.focus))
                            .when(
                                value == logisim_data::Value::TRUE
                                    || value == logisim_data::Value::FALSE,
                                |b| {
                                    let high = value == logisim_data::Value::TRUE;
                                    b.child(
                                        div()
                                            .absolute()
                                            .left_0()
                                            .right_0()
                                            .h(px(2.))
                                            .when(high, |line| line.top(px(2.)))
                                            .when(!high, |line| line.bottom(px(2.)))
                                            .bg(theme.active_signal),
                                    )
                                    .when(
                                        row > first && trace.samples[row - 1] != value,
                                        |b| {
                                            b.child(
                                                div()
                                                    .absolute()
                                                    .left_0()
                                                    .top(px(2.))
                                                    .bottom(px(2.))
                                                    .w(px(2.))
                                                    .bg(theme.active_signal),
                                            )
                                        },
                                    )
                                },
                            )
                            .overflow_hidden()
                            .text_color(if prior.is_some() {
                                theme.error
                            } else {
                                theme.active_signal
                            })
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.editor.focus_trace(index, row);
                                    cx.notify();
                                },
                            ))
                        })),
                );
            }
        } else {
            rows = rows.children(report.failures.iter().enumerate().map(|(index, f)| {
                let signal = tv.traces.iter().position(|t| t.name == f.pin_name);
                let row = f.row_index - 1;
                button(
                    cx,
                    ("failure", index),
                    format!(
                        "Row {}    Set {}    Cycle {}    {}    expected {}    actual {}",
                        f.row_index, f.set, f.seq, f.pin_name, f.expected, f.actual
                    ),
                    false,
                )
                .text_color(theme.error)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if signal.is_some_and(|i| this.editor.focus_trace(i, row)) {
                        this.show_workspace("waveforms");
                    }
                    cx.notify();
                }))
            }));
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p_2()
            .gap_1()
            .child(bar)
            .child(rows)
    }
}
