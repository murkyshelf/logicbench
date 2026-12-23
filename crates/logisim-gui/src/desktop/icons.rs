use gpui::{
    div, prelude::*, px, rgb, svg, App, AssetSource, Context, Div, Render, SharedString, Window,
};
use std::borrow::Cow;

pub(super) struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        macro_rules! embedded {
            ($($name:literal),+ $(,)?) => {
                match path {
                    $($name => Some(Cow::Borrowed(&include_bytes!(
                        concat!("../../assets/icons/", $name, ".svg")
                    )[..])),)+
                    _ => None,
                }
            };
        }
        Ok(embedded!(
            "poke",
            "analyze",
            "arrow_up",
            "arrow_down",
            "circuit_add",
            "edit",
            "wire",
            "pin",
            "gate_not",
            "gate_and",
            "gate_or",
            "gate_xor",
            "gate_nand",
            "gate_nor",
            "gate_xnor",
            "clock",
            "splitter",
            "tunnel",
            "mux",
            "chrono",
            "chip",
            "step",
            "reg",
            "sidebar",
            "folder",
            "folder_open",
            "search",
            "save",
            "grid",
            "fit",
            "close",
            "open",
            "plus",
            "crosshair",
            "ruler",
            "zoom_in",
            "zoom_out",
            "undo",
            "redo",
            "play",
            "pause",
            "tick_half",
            "tick_full",
        ))
    }

    fn list(&self, _: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

struct Tooltip(SharedString);

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .bg(rgb(0x282828))
            .text_color(rgb(0xffffff))
            .text_sm()
            .rounded_sm()
            .child(self.0.clone())
    }
}

pub(super) fn button(
    cx: &App,
    id: impl Into<gpui::ElementId>,
    icon: &'static str,
    label: impl Into<SharedString>,
    active: bool,
) -> gpui::Stateful<Div> {
    let theme = cx.global::<super::Theme>();
    let button = super::button(cx, id, "", false)
        .when(active, |button| {
            button.bg(theme.tool_bg).text_color(theme.tool)
        })
        .rounded_sm()
        .w(px(27.))
        .px_0()
        .justify_center();
    let button = if icon == "photo" {
        button.child("▧")
    } else if matches!(icon, "−" | "□" | "❐") {
        button.text_size(px(16.)).child(icon)
    } else if icon == "text" {
        button.font_weight(gpui::FontWeight::SEMIBOLD).child("A")
    } else {
        button.child(svg().path(icon).size(px(17.)).text_color(if active {
            theme.tool
        } else {
            theme.text
        }))
    };
    let label = label.into();
    button.tooltip(move |_, cx: &mut App| cx.new(|_| Tooltip(label.clone())).into())
}
