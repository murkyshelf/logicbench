use logisim_core::component::{ComponentFactory, ComponentSpecialKind, PaintContext, Port, ShapeCmd};
use logisim_core::state::InstanceState;
use logisim_core::FactoryRegistry;
use logisim_data::{
    AttributeDef, AttributeKind, AttributeSet, AttributeValue, Bounds, Color, FontSpec,
    StandardAttrs,
};
use std::sync::Arc;

/// Annotation text component (`Base` library, `_ID = "Text"`).
#[derive(Debug, Default)]
pub struct TextFactory;

impl ComponentFactory for TextFactory {
    fn library_id(&self) -> &'static str {
        "Base"
    }

    fn name(&self) -> &'static str {
        "Text"
    }

    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::Text
    }

    fn should_snap(&self) -> bool {
        false
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "text",
                "Text",
                AttributeKind::MultilineString,
                AttributeValue::String(String::new()),
            ),
            AttributeDef::new(
                "font",
                "Font",
                AttributeKind::Font,
                AttributeValue::Font(FontSpec::default()),
            ),
            AttributeDef::new(
                "halign",
                "Horizontal Alignment",
                AttributeKind::Option(vec![
                    "left".to_string(),
                    "center".to_string(),
                    "right".to_string(),
                ]),
                AttributeValue::Option("center".to_string()),
            ),
            AttributeDef::new(
                "valign",
                "Vertical Alignment",
                AttributeKind::Option(vec![
                    "top".to_string(),
                    "base".to_string(),
                    "bottom".to_string(),
                    "center".to_string(),
                ]),
                AttributeValue::Option("base".to_string()),
            ),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let text = attrs.get_str("text", "");
        let font = attrs.get_font("font");
        let lines: Vec<&str> = if text.is_empty() { vec![""] } else { text.lines().collect() };
        let max_cols = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0).max(2);
        let char_w = (font.size as i32 * 6 / 10).max(6);
        let line_h = (font.size as i32 + 4).max(12);
        let w = (max_cols as i32) * char_w;
        let h = (lines.len() as i32) * line_h;
        let x = match attrs.get_str("halign", "center") {
            "left" => 0,
            "right" => -w,
            _ => -w / 2,
        };
        let y = match attrs.get_str("valign", "base") {
            "top" => 0,
            "bottom" => -h,
            "center" => -h / 2,
            _ => -h + 4,
        };
        Bounds::new(x, y, w.max(10), h.max(10))
    }

    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        Vec::new()
    }

    fn propagate(&self, _state: &mut InstanceState<'_>) {}

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let text = ctx.attrs.get_str("text", "");
        let font = ctx.attrs.get_font("font");
        let h_align = match ctx.attrs.get_str("halign", "center") {
            "left" => -1,
            "right" => 1,
            _ => 0,
        };
        let v_align = match ctx.attrs.get_str("valign", "base") {
            "top" => -1,
            "center" => 0,
            _ => 1,
        };
        let x = ctx.location.x as f32;
        let mut y = ctx.location.y as f32;
        let line_h = (font.size as f32 * 1.2).max(12.0);
        let display = if text.is_empty() && ctx.show_ghost {
            "Text"
        } else {
            text
        };
        for line in display.lines() {
            cmds.push(ShapeCmd::Text {
                x,
                y,
                text: line.to_string(),
                font: font.clone(),
                color: ctx.stroke_color,
                h_align,
                v_align,
            });
            y += line_h;
        }
    }
}

/// Embedded raster image component (`Base` library, `_ID = "Image"`).
#[derive(Debug, Default)]
pub struct ImageFactory;

impl ComponentFactory for ImageFactory {
    fn library_id(&self) -> &'static str {
        "Base"
    }

    fn name(&self) -> &'static str {
        "Image"
    }

    fn special_kind(&self) -> ComponentSpecialKind {
        ComponentSpecialKind::Image
    }

    fn should_snap(&self) -> bool {
        false
    }

    fn default_attributes(&self) -> AttributeSet {
        AttributeSet::new(vec![
            AttributeDef::new(
                "width",
                "Width",
                AttributeKind::IntRange { min: 1, max: 10_000 },
                AttributeValue::Int(100),
            ),
            AttributeDef::new(
                "height",
                "Height",
                AttributeKind::IntRange { min: 1, max: 10_000 },
                AttributeValue::Int(100),
            ),
            AttributeDef::new(
                "scale",
                "Scale",
                AttributeKind::Double,
                AttributeValue::Double(1.0),
            ),
            AttributeDef::new(
                "license",
                "License",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
            AttributeDef::new(
                "attribution",
                "Attribution",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
            AttributeDef::new(
                "dataSize",
                "Data Size",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            ),
            AttributeDef::new(
                "data",
                "Image Data",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            )
            .with_hidden(true),
            AttributeDef::new(
                StandardAttrs::LABEL,
                "Label",
                AttributeKind::String,
                AttributeValue::String(String::new()),
            )
            .with_hidden(true),
        ])
    }

    fn offset_bounds(&self, attrs: &AttributeSet) -> Bounds {
        let scale = attrs.get_double("scale", 1.0).max(0.05);
        let w = ((attrs.get_int("width", 100) as f64) * scale).round() as i32;
        let h = ((attrs.get_int("height", 100) as f64) * scale).round() as i32;
        Bounds::new(0, 0, w.max(10), h.max(10))
    }

    fn ports(&self, _attrs: &AttributeSet) -> Vec<Port> {
        Vec::new()
    }

    fn propagate(&self, _state: &mut InstanceState<'_>) {}

    fn paint(&self, ctx: &PaintContext<'_>, cmds: &mut Vec<ShapeCmd>) {
        let bds = self.offset_bounds(ctx.attrs);
        let x = ctx.location.x as f32 + bds.x as f32;
        let y = ctx.location.y as f32 + bds.y as f32;
        cmds.push(ShapeCmd::Rect {
            x,
            y,
            w: bds.width as f32,
            h: bds.height as f32,
            fill: Some(Color::WHITE),
            stroke: Some((ctx.stroke_color, 1.5)),
            radius: 2.0,
        });
        let lic = ctx.attrs.get_str("attribution", "");
        let caption = if lic.is_empty() {
            format!("Image ({}x{})", bds.width, bds.height)
        } else {
            format!("Image: {lic}")
        };
        cmds.push(ShapeCmd::Text {
            x: x + bds.width as f32 * 0.5,
            y: y + bds.height as f32 * 0.5,
            text: caption,
            font: FontSpec::default(),
            color: ctx.stroke_color,
            h_align: 0,
            v_align: 0,
        });
    }
}

pub fn register_base_library(reg: &mut FactoryRegistry) {
    reg.register(Arc::new(TextFactory));
    reg.register(Arc::new(ImageFactory));
}
