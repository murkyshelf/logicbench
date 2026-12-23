use gpui::{rgb, Global, Rgba};

pub(super) struct Theme {
    pub dark: bool,
    pub background: Rgba,
    pub panel: Rgba,
    pub header: Rgba,
    pub field: Rgba,
    pub border: Rgba,
    pub line: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub active_signal: Rgba,
    pub idle_signal: Rgba,
    pub selection: Rgba,
    pub hover: Rgba,
    pub focus: Rgba,
    pub tool: Rgba,
    pub tool_bg: Rgba,
    pub error: Rgba,
}

impl Global for Theme {}

impl Theme {
    pub fn new(dark: bool) -> Self {
        let pick = |light, night| rgb(if dark { night } else { light });
        Self {
            dark,
            background: pick(0xf2f2f2, 0x222529),
            panel: pick(0xf8f8f8, 0x2a2d31),
            header: pick(0xeceff2, 0x191b1e),
            field: pick(0xffffff, 0x14171a),
            border: pick(0xc6c6c6, 0x3b4046),
            line: pick(0xe5e5e5, 0x30343a),
            text: pick(0x202020, 0xe5e7eb),
            muted: pick(0x505e71, 0xa9afb8),
            active_signal: pick(0x176644, 0x84dfbf),
            idle_signal: pick(0x865106, 0xeec283),
            selection: pick(0xcde2fb, 0x293e47),
            hover: pick(0xdbe9fa, 0x33383e),
            focus: pick(0x4075b5, 0x9ed4e0),
            tool: pick(0x794d0c, 0xf1be78),
            tool_bg: pick(0xffe8c6, 0x483724),
            error: pick(0xa33b27, 0xff9d9d),
        }
    }
}
