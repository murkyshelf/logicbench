use logisim_data::{Bounds, Color, FontSpec, Location};
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PaintType {
    Stroke,
    Fill,
    StrokeFill,
}

impl Default for PaintType {
    fn default() -> Self {
        Self::Stroke
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HAlign {
    Left,
    Center,
    Right,
}

impl HAlign {
    pub fn svg_anchor(self) -> &'static str {
        match self {
            Self::Left => "start",
            Self::Center => "middle",
            Self::Right => "end",
        }
    }

    pub fn parse_svg(s: &str) -> Self {
        match s.trim() {
            "start" | "left" => Self::Left,
            "end" | "right" => Self::Right,
            _ => Self::Center,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VAlign {
    Top,
    Middle,
    Baseline,
    Bottom,
}

impl VAlign {
    pub fn svg_baseline(self) -> &'static str {
        match self {
            Self::Top => "text-before-edge",
            Self::Middle => "central",
            Self::Baseline => "alphabetic",
            Self::Bottom => "text-after-edge",
        }
    }

    pub fn parse_svg(s: &str) -> Self {
        match s.trim() {
            "text-before-edge" | "top" => Self::Top,
            "central" | "middle" => Self::Middle,
            "text-after-edge" | "bottom" => Self::Bottom,
            _ => Self::Baseline,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ImageScale {
    Fit,
    Cover,
    Stretch,
}

impl ImageScale {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fit => "fit",
            Self::Cover => "cover",
            Self::Stretch => "stretch",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim() {
            "cover" => Self::Cover,
            "stretch" => Self::Stretch,
            _ => Self::Fit,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DynamicKind {
    Led,
    RgbLed,
    HexDigit,
    SevenSegment,
    Register,
    Counter,
    Vga,
    SocCpu,
    Tty,
    DotMatrix,
    LedBar,
    Probe,
}

impl DynamicKind {
    pub fn svg_tag(self) -> &'static str {
        match self {
            Self::Led => "visible-led",
            Self::RgbLed => "visible-rgbled",
            Self::HexDigit => "visible-hexdigit",
            Self::SevenSegment => "visible-sevensegment",
            Self::Register => "visible-register",
            Self::Counter => "visible-counter",
            Self::Vga => "visible-vga",
            Self::SocCpu => "visible-soc-cpu",
            Self::Tty => "visible-tty",
            Self::DotMatrix => "visible-dotmatrix",
            Self::LedBar => "visible-ledbar",
            Self::Probe => "visible-probe",
        }
    }

    pub fn from_svg_tag(tag: &str) -> Option<Self> {
        match tag {
            "visible-led" => Some(Self::Led),
            "visible-rgbled" => Some(Self::RgbLed),
            "visible-hexdigit" => Some(Self::HexDigit),
            "visible-sevensegment" => Some(Self::SevenSegment),
            "visible-register" => Some(Self::Register),
            "visible-counter" => Some(Self::Counter),
            "visible-vga" => Some(Self::Vga),
            "visible-soc-cpu" => Some(Self::SocCpu),
            "visible-tty" => Some(Self::Tty),
            "visible-dotmatrix" => Some(Self::DotMatrix),
            "visible-ledbar" => Some(Self::LedBar),
            "visible-probe" => Some(Self::Probe),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DynamicLabelPos {
    None,
    Top,
    Bottom,
    Left,
    Right,
    Center,
}

impl DynamicLabelPos {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Left => "left",
            Self::Right => "right",
            Self::Center => "center",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim() {
            "top" => Self::Top,
            "bottom" => Self::Bottom,
            "left" => Self::Left,
            "right" => Self::Right,
            "center" => Self::Center,
            _ => Self::None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DynamicPathSegment {
    pub factory_name: String,
    pub location: Location,
}

/// Hierarchical path `/Factory(x,y)/Leaf(x,y)` identifying a live sub-component inside `<appear>`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DynamicPath {
    pub segments: Vec<DynamicPathSegment>,
}

impl DynamicPath {
    pub fn parse(s: &str) -> Self {
        let mut segments = Vec::new();
        let mut cur = String::new();
        let mut chars = s.chars().peekable();
        let mut parts = Vec::new();
        while let Some(c) = chars.next() {
            if c == '\\' {
                if let Some(next) = chars.next() {
                    cur.push(next);
                }
            } else if c == '/' {
                if !cur.is_empty() {
                    parts.push(std::mem::take(&mut cur));
                }
            } else {
                cur.push(c);
            }
        }
        if !cur.is_empty() {
            parts.push(cur);
        }
        for part in parts {
            if let Some(open) = part.rfind('(') {
                if let Ok(loc) = Location::parse_exact(&part[open..]) {
                    segments.push(DynamicPathSegment {
                        factory_name: part[..open].to_string(),
                        location: loc,
                    });
                }
            }
        }
        Self { segments }
    }
}

impl fmt::Display for DynamicPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for seg in &self.segments {
            let escaped = seg.factory_name.replace('\\', "\\\\").replace('/', "\\/");
            write!(f, "/{}{}", escaped, seg.location)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StrokeFill {
    pub paint_type: PaintType,
    pub stroke_width: u16,
    pub stroke_color: Color,
    pub fill_color: Color,
}

impl Default for StrokeFill {
    fn default() -> Self {
        Self {
            paint_type: PaintType::Stroke,
            stroke_width: 1,
            stroke_color: Color::BLACK,
            fill_color: Color::WHITE,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CanvasObject {
    Line {
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        stroke_width: u16,
        stroke_color: Color,
    },
    Curve {
        x0: i32,
        y0: i32,
        cx: i32,
        cy: i32,
        x1: i32,
        y1: i32,
        style: StrokeFill,
    },
    Rectangle {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        style: StrokeFill,
    },
    RoundRectangle {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        radius: i32,
        style: StrokeFill,
    },
    Oval {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        style: StrokeFill,
    },
    Poly {
        points: Vec<Location>,
        closed: bool,
        style: StrokeFill,
    },
    Text {
        x: i32,
        y: i32,
        text: String,
        font: FontSpec,
        halign: HAlign,
        valign: VAlign,
        color: Color,
    },
    Image {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        scale: ImageScale,
        license: String,
        attribution: String,
        href: String,
    },
    Dynamic {
        kind: DynamicKind,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        stroke_width: u16,
        label_pos: DynamicLabelPos,
        label_color: Color,
        path: DynamicPath,
    },
}

impl CanvasObject {
    pub fn bounds(&self) -> Bounds {
        match self {
            Self::Line { x0, y0, x1, y1, .. } => {
                let min_x = (*x0).min(*x1);
                let min_y = (*y0).min(*y1);
                Bounds::new(min_x, min_y, (*x0).max(*x1) - min_x, (*y0).max(*y1) - min_y)
            }
            Self::Curve {
                x0,
                y0,
                cx,
                cy,
                x1,
                y1,
                ..
            } => {
                let min_x = (*x0).min(*cx).min(*x1);
                let min_y = (*y0).min(*cy).min(*y1);
                let max_x = (*x0).max(*cx).max(*x1);
                let max_y = (*y0).max(*cy).max(*y1);
                Bounds::new(min_x, min_y, max_x - min_x, max_y - min_y)
            }
            Self::Rectangle {
                x, y, width, height, ..
            }
            | Self::RoundRectangle {
                x, y, width, height, ..
            }
            | Self::Oval {
                x, y, width, height, ..
            }
            | Self::Image {
                x, y, width, height, ..
            }
            | Self::Dynamic {
                x, y, width, height, ..
            } => Bounds::new(*x, *y, *width, *height),
            Self::Poly { points, .. } => {
                let mut b = Bounds::EMPTY;
                for &p in points {
                    b = b.add_location(p);
                }
                b
            }
            Self::Text {
                x, y, text, font, halign, ..
            } => {
                let w = ((text.len() as i32) * (font.size as i32 * 6 / 10)).max(8);
                let h = (font.size as i32).max(12);
                let bx = match halign {
                    HAlign::Left => *x,
                    HAlign::Center => *x - w / 2,
                    HAlign::Right => *x - w,
                };
                Bounds::new(bx, *y - h, w, h)
            }
        }
    }

    pub fn translate(&mut self, dx: i32, dy: i32) {
        match self {
            Self::Line { x0, y0, x1, y1, .. } => {
                *x0 += dx;
                *y0 += dy;
                *x1 += dx;
                *y1 += dy;
            }
            Self::Curve {
                x0, y0, cx, cy, x1, y1, ..
            } => {
                *x0 += dx;
                *y0 += dy;
                *cx += dx;
                *cy += dy;
                *x1 += dx;
                *y1 += dy;
            }
            Self::Rectangle { x, y, .. }
            | Self::RoundRectangle { x, y, .. }
            | Self::Oval { x, y, .. }
            | Self::Text { x, y, .. }
            | Self::Image { x, y, .. }
            | Self::Dynamic { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
            Self::Poly { points, .. } => {
                for p in points {
                    *p = p.translate(dx, dy);
                }
            }
        }
    }

    pub fn contains(&self, loc: Location, margin: i32) -> bool {
        self.bounds().contains_xy(loc.x, loc.y, margin)
    }
}
