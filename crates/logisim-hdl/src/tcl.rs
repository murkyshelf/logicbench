use crate::vhdl::{parse_vhdl_entity, VhdlEntityComponentFactory};
use logisim_core::{
    impl_component_state, ComponentFactory, ComponentSpecialKind, InstanceState, PaintContext,
    Port, PortKind, ShapeCmd,
};
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, BitWidth, Bounds, Color, FontSpec,
    FontStyle, Location, StandardAttrs, Value,
};

#[derive(Clone, Debug, Default)]
pub struct TclRuntimeState {
    pub last_sysclk: Value,
    pub output_cache: Vec<Value>,
}

impl_component_state!(TclRuntimeState);

/// `TCL/TclGeneric` component (`_ID = "TclGeneric"`).
#[derive(Debug)]
pub struct TclGenericFactory;

impl ComponentFactory for TclGenericFactory {
    fn library_id(&self) -> &'static str {
        "TCL"
    }
    fn name(&self) -> &'static str {
        "TclGeneric"
    }
    fn display_name(&self) -> String {
        "TCL Generic".to_string()
    }
    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::Tcl
    }
    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "filePath",
                "TCL Script",
                AttributeKind::FilePath,
                AttributeValue::FilePath(String::new()),
            ),
            AttributeDef::new(
                "content",
                "Interface VHDL",
                AttributeKind::MultilineString,
                AttributeValue::String(VhdlEntityComponentFactory::DEFAULT_CONTENT.to_string()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL,
                "Label",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL_FONT,
                "Label Font",
                AttributeKind::Font,
                AttributeValue::Font(FontSpec::default_label_font()),
            ),
        ])
    }
    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let parsed = parse_vhdl_entity(
            attrs.get_str("content", VhdlEntityComponentFactory::DEFAULT_CONTENT),
        )
        .unwrap_or_default();
        let rows = parsed.ports.len().max(2) as i32;
        Bounds::new(0, 0, 160, rows * 20 + 40)
    }
    fn ports(&self, attrs: &AttributeSet) -> Vec<Port> {
        let parsed = parse_vhdl_entity(
            attrs.get_str("content", VhdlEntityComponentFactory::DEFAULT_CONTENT),
        )
        .unwrap_or_default();
        let mut ports = Vec::new();
        let mut iy = 30;
        let mut oy = 30;
        for p in parsed.ports {
            let bw = BitWidth::create(p.width);
            if p.kind == PortKind::Output {
                ports.push(Port::output(160, oy, bw).with_tooltip(p.name));
                oy += 20;
            } else {
                ports.push(Port::new(Location::new(0, iy), p.kind, bw).with_tooltip(p.name));
                iy += 20;
            }
        }
        ports
    }
    fn propagate(&self, state: &mut InstanceState<'_>) {
        let rt = state.get_or_init_data(TclRuntimeState::default);
        let _ = rt;
        for (idx, p) in state.ports.iter().enumerate() {
            if p.kind == PortKind::Output {
                state.set_port(idx, Value::create_unknown(p.width), 1);
            }
        }
    }
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let b = self.offset_bounds(ctx.attrs);
        let x = ctx.location.x as f32 + b.x as f32;
        let y = ctx.location.y as f32 + b.y as f32;
        cmds.push(ShapeCmd::Rect {
            x,
            y,
            w: b.width as f32,
            h: b.height as f32,
            fill: Some(Color::rgb(252, 245, 235)),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 3.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + b.width as f32 / 2.0,
            y: y + 18.0,
            text: "TCL Generic".to_string(),
            font: FontSpec::new("SansSerif", FontStyle::Bold, 12),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

/// `TCL/TclConsoleReds` component (`_ID = "TclConsoleReds"` — 19 outputs + 23 inputs).
#[derive(Debug)]
pub struct TclConsoleRedsFactory;

impl ComponentFactory for TclConsoleRedsFactory {
    fn library_id(&self) -> &'static str {
        "TCL"
    }
    fn name(&self) -> &'static str {
        "TclConsoleReds"
    }
    fn display_name(&self) -> String {
        "REDS Console".to_string()
    }
    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::Tcl
    }
    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "filePath",
                "TCL Script",
                AttributeKind::FilePath,
                AttributeValue::FilePath(String::new()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL,
                "Label",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
            AttributeDef::new(
                StandardAttrs::LABEL_FONT,
                "Label Font",
                AttributeKind::Font,
                AttributeValue::Font(FontSpec::default_label_font()),
            ),
        ])
    }
    fn offset_bounds(&self, _attrs: &AttributeSet) -> Bounds {
        Bounds::new(0, 0, 220, 260)
    }
    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        let mut ports = Vec::with_capacity(42);
        // 19 outputs: S0_sti..S15_sti, Val_A_sti(16), Val_B_sti(16), rst_o
        for i in 0..16 {
            ports.push(Port::output(220, 20 + i * 10, 1).with_tooltip(format!("S{i}_sti")));
        }
        ports.push(Port::output(220, 190, 16).with_tooltip("Val_A_sti"));
        ports.push(Port::output(220, 200, 16).with_tooltip("Val_B_sti"));
        ports.push(Port::output(220, 210, 1).with_tooltip("rst_o"));
        // 23 inputs: Hex0_obs(4), Hex1_obs(4), L0_obs..L15_obs, Result_A_obs(16), Result_B_obs(16), seg7_obs(8), sysclk_i, rst_in
        ports.push(Port::input(0, 20, 4).with_tooltip("Hex0_obs"));
        ports.push(Port::input(0, 30, 4).with_tooltip("Hex1_obs"));
        for i in 0..16 {
            ports.push(Port::input(0, 40 + i * 10, 1).with_tooltip(format!("L{i}_obs")));
        }
        ports.push(Port::input(0, 200, 16).with_tooltip("Result_A_obs"));
        ports.push(Port::input(0, 210, 16).with_tooltip("Result_B_obs"));
        ports.push(Port::input(0, 220, 8).with_tooltip("seg7_obs"));
        ports.push(Port::input(0, 230, 1).with_tooltip("sysclk_i"));
        ports.push(Port::input(0, 240, 1).with_tooltip("rst_in"));
        ports
    }
    fn propagate(&self, state: &mut InstanceState<'_>) {
        for (idx, p) in state.ports.iter().enumerate() {
            if p.kind == logisim_core::PortKind::Output {
                state.set_port(idx, Value::create_known(p.width, 0), 1);
            }
        }
    }
    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let b = self.offset_bounds(ctx.attrs);
        let x = ctx.location.x as f32 + b.x as f32;
        let y = ctx.location.y as f32 + b.y as f32;
        cmds.push(ShapeCmd::Rect {
            x,
            y,
            w: b.width as f32,
            h: b.height as f32,
            fill: Some(Color::rgb(252, 240, 240)),
            stroke: Some((ctx.stroke_color, 2.0)),
            radius: 3.0,
        });
        cmds.push(ShapeCmd::Text {
            x: x + b.width as f32 / 2.0,
            y: y + 18.0,
            text: "REDS Console".to_string(),
            font: FontSpec::new("SansSerif", FontStyle::Bold, 13),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}
