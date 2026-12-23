use crate::appearance::{AppearanceAnchor, AppearancePort, CircuitAppearance};
use crate::shapes::{
    CanvasObject, DynamicKind, DynamicLabelPos, DynamicPath, HAlign, ImageScale, PaintType,
    StrokeFill, VAlign,
};
use logisim_data::{Color, Direction, FontSpec, FontStyle, Location};
use roxmltree::Node;
use thiserror::Error;
use xmlwriter::XmlWriter;

#[derive(Debug, Error)]
#[error("SVG appearance error: {0}")]
pub struct SvgAppearError(pub String);

/// Parses `<appear>` XML node into a `CircuitAppearance`.
pub fn parse_appear_node(appear_node: Node) -> Result<CircuitAppearance, SvgAppearError> {
    let mut objects = Vec::new();
    let mut ports = Vec::new();
    let mut anchor = AppearanceAnchor::default();

    for child in appear_node.children().filter(|n| n.is_element()) {
        let tag = child.tag_name().name();
        match tag {
            "circ-anchor" | "circ-origin" => {
                anchor = parse_anchor(child)?;
            }
            "circ-port" => {
                ports.push(parse_port(child)?);
            }
            _ => {
                if let Some(kind) = DynamicKind::from_svg_tag(tag) {
                    objects.push(parse_dynamic(child, kind)?);
                } else if let Some(obj) = parse_svg_shape(child)? {
                    objects.push(obj);
                }
            }
        }
    }

    Ok(CircuitAppearance {
        objects,
        ports,
        anchor,
        is_custom: true,
    })
}

/// Writes `<appear>` element contents using `xmlwriter`.
pub fn write_appear_element(w: &mut XmlWriter, appear: &CircuitAppearance) {
    w.start_element("appear");
    for obj in &appear.objects {
        write_canvas_object(w, obj);
    }
    let mut sorted_ports = appear.ports.clone();
    sorted_ports.sort_by_key(|p| (p.pin_location.y, p.pin_location.x, p.location.y, p.location.x));
    for port in &sorted_ports {
        w.start_element("circ-port");
        w.write_attribute("x", &port.location.x);
        w.write_attribute("y", &port.location.y);
        w.write_attribute("dir", if port.is_input { "in" } else { "out" });
        w.write_attribute("pin", &format!("{},{}", port.pin_location.x, port.pin_location.y));
        w.end_element();
    }
    w.start_element("circ-anchor");
    w.write_attribute("x", &appear.anchor.location.x);
    w.write_attribute("y", &appear.anchor.location.y);
    w.write_attribute("facing", appear.anchor.facing.as_str());
    w.end_element();
    w.end_element();
}

fn parse_anchor(node: Node) -> Result<AppearanceAnchor, SvgAppearError> {
    let facing = node
        .attribute("facing")
        .and_then(|s| Direction::parse(s).ok())
        .unwrap_or(Direction::East);
    let x = parse_f64_attr(node, "x").unwrap_or(0.0);
    let y = parse_f64_attr(node, "y").unwrap_or(0.0);
    let loc = if let (Some(w), Some(h)) = (parse_f64_attr(node, "width"), parse_f64_attr(node, "height")) {
        Location::new((x + w / 2.0).round() as i32, (y + h / 2.0).round() as i32)
    } else {
        Location::new(x.round() as i32, y.round() as i32)
    };
    Ok(AppearanceAnchor {
        location: loc,
        facing,
    })
}

fn parse_port(node: Node) -> Result<AppearancePort, SvgAppearError> {
    let x = parse_f64_attr(node, "x").unwrap_or(0.0);
    let y = parse_f64_attr(node, "y").unwrap_or(0.0);
    let (loc, inferred_input) =
        if let (Some(w), Some(h)) = (parse_f64_attr(node, "width"), parse_f64_attr(node, "height")) {
            let l = Location::new((x + w / 2.0).round() as i32, (y + h / 2.0).round() as i32);
            (l, (w / 2.0).round() as i32 == AppearancePort::INPUT_RADIUS)
        } else {
            (Location::new(x.round() as i32, y.round() as i32), true)
        };
    let is_input = match node.attribute("dir") {
        Some("in") => true,
        Some("out") => false,
        _ => inferred_input,
    };
    let pin_str = node.attribute("pin").unwrap_or("0,0");
    let pin_location = Location::parse_exact(pin_str).unwrap_or(Location::ORIGIN);
    Ok(AppearancePort {
        location: loc,
        is_input,
        pin_location,
    })
}

fn parse_dynamic(node: Node, kind: DynamicKind) -> Result<CanvasObject, SvgAppearError> {
    let x = parse_i32_attr(node, "x").unwrap_or(0);
    let y = parse_i32_attr(node, "y").unwrap_or(0);
    let width = parse_i32_attr(node, "width").unwrap_or(10);
    let height = parse_i32_attr(node, "height").unwrap_or(10);
    let stroke_width = parse_i32_attr(node, "stroke-width").unwrap_or(1).max(1) as u16;
    let label_pos = node
        .attribute("label")
        .map(DynamicLabelPos::parse)
        .unwrap_or(DynamicLabelPos::None);
    let label_color = node
        .attribute("label-color")
        .and_then(|s| Color::parse_hex(s).ok())
        .unwrap_or(Color::BLACK);
    let path = DynamicPath::parse(node.attribute("path").unwrap_or(""));
    Ok(CanvasObject::Dynamic {
        kind,
        x,
        y,
        width,
        height,
        stroke_width,
        label_pos,
        label_color,
        path,
    })
}

fn parse_svg_shape(node: Node) -> Result<Option<CanvasObject>, SvgAppearError> {
    let tag = node.tag_name().name();
    let style = parse_stroke_fill(node);
    let obj = match tag {
        "line" => CanvasObject::Line {
            x0: parse_i32_attr(node, "x1").unwrap_or(0),
            y0: parse_i32_attr(node, "y1").unwrap_or(0),
            x1: parse_i32_attr(node, "x2").unwrap_or(0),
            y1: parse_i32_attr(node, "y2").unwrap_or(0),
            stroke_width: style.stroke_width,
            stroke_color: style.stroke_color,
        },
        "rect" => {
            let x = parse_i32_attr(node, "x").unwrap_or(0);
            let y = parse_i32_attr(node, "y").unwrap_or(0);
            let width = parse_i32_attr(node, "width").unwrap_or(0);
            let height = parse_i32_attr(node, "height").unwrap_or(0);
            if let Some(rx) = parse_i32_attr(node, "rx") {
                CanvasObject::RoundRectangle {
                    x,
                    y,
                    width,
                    height,
                    radius: rx,
                    style,
                }
            } else {
                CanvasObject::Rectangle {
                    x,
                    y,
                    width,
                    height,
                    style,
                }
            }
        }
        "ellipse" => {
            let cx = parse_i32_attr(node, "cx").unwrap_or(0);
            let cy = parse_i32_attr(node, "cy").unwrap_or(0);
            let rx = parse_i32_attr(node, "rx").unwrap_or(0);
            let ry = parse_i32_attr(node, "ry").unwrap_or(0);
            CanvasObject::Oval {
                x: cx - rx,
                y: cy - ry,
                width: rx * 2,
                height: ry * 2,
                style,
            }
        }
        "path" => {
            let d = node.attribute("d").unwrap_or("");
            let nums: Vec<i32> = d
                .split(|c: char| !c.is_ascii_digit() && c != '-')
                .filter(|s| !s.is_empty())
                .filter_map(|s| s.parse().ok())
                .collect();
            if nums.len() >= 6 {
                CanvasObject::Curve {
                    x0: nums[0],
                    y0: nums[1],
                    cx: nums[2],
                    cy: nums[3],
                    x1: nums[4],
                    y1: nums[5],
                    style,
                }
            } else {
                return Ok(None);
            }
        }
        "polyline" | "polygon" => {
            let pts_str = node.attribute("points").unwrap_or("");
            let mut points = Vec::new();
            for pair in pts_str.split_whitespace() {
                if let Ok(loc) = Location::parse_exact(pair) {
                    points.push(loc);
                }
            }
            CanvasObject::Poly {
                points,
                closed: tag == "polygon",
                style,
            }
        }
        "text" => {
            let x = parse_i32_attr(node, "x").unwrap_or(0);
            let y = parse_i32_attr(node, "y").unwrap_or(0);
            let family = node.attribute("font-family").unwrap_or("SansSerif").to_string();
            let size = parse_i32_attr(node, "font-size").unwrap_or(12).max(4) as u16;
            let bold = node.attribute("font-weight") == Some("bold");
            let italic = node.attribute("font-style") == Some("italic");
            let halign = node
                .attribute("text-anchor")
                .map(HAlign::parse_svg)
                .unwrap_or(HAlign::Center);
            let valign = node
                .attribute("dominant-baseline")
                .map(VAlign::parse_svg)
                .unwrap_or(VAlign::Baseline);
            let color = node
                .attribute("fill")
                .and_then(|s| Color::parse_hex(s).ok())
                .unwrap_or(Color::BLACK);
            CanvasObject::Text {
                x,
                y,
                text: node.text().unwrap_or("").to_string(),
                font: FontSpec::new(family, FontStyle::from_flags(bold, italic), size),
                halign,
                valign,
                color,
            }
        }
        "image" => CanvasObject::Image {
            x: parse_i32_attr(node, "x").unwrap_or(0),
            y: parse_i32_attr(node, "y").unwrap_or(0),
            width: parse_i32_attr(node, "width").unwrap_or(16),
            height: parse_i32_attr(node, "height").unwrap_or(16),
            scale: node
                .attribute("scale")
                .map(ImageScale::parse)
                .unwrap_or(ImageScale::Fit),
            license: node.attribute("license").unwrap_or("").to_string(),
            attribution: node.attribute("attribution").unwrap_or("").to_string(),
            href: node
                .attribute("href")
                .or_else(|| node.attribute(("http://www.w3.org/1999/xlink", "href")))
                .unwrap_or("")
                .to_string(),
        },
        _ => return Ok(None),
    };
    Ok(Some(obj))
}

fn parse_stroke_fill(node: Node) -> StrokeFill {
    let stroke_attr = node.attribute("stroke").unwrap_or("#000000");
    let fill_attr = node.attribute("fill").unwrap_or("none");
    let has_stroke = stroke_attr != "none";
    let has_fill = fill_attr != "none";
    let paint_type = match (has_stroke, has_fill) {
        (true, true) => PaintType::StrokeFill,
        (false, true) => PaintType::Fill,
        _ => PaintType::Stroke,
    };
    let mut stroke_color = if has_stroke {
        Color::parse_hex(stroke_attr).unwrap_or(Color::BLACK)
    } else {
        Color::BLACK
    };
    if let Some(op) = parse_f64_attr(node, "stroke-opacity") {
        stroke_color.a = (op.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    let mut fill_color = if has_fill {
        Color::parse_hex(fill_attr).unwrap_or(Color::WHITE)
    } else {
        Color::WHITE
    };
    if let Some(op) = parse_f64_attr(node, "fill-opacity") {
        fill_color.a = (op.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    let stroke_width = parse_i32_attr(node, "stroke-width").unwrap_or(1).max(1) as u16;
    StrokeFill {
        paint_type,
        stroke_width,
        stroke_color,
        fill_color,
    }
}

fn write_canvas_object(w: &mut XmlWriter, obj: &CanvasObject) {
    match obj {
        CanvasObject::Line {
            x0,
            y0,
            x1,
            y1,
            stroke_width,
            stroke_color,
        } => {
            w.start_element("line");
            w.write_attribute("fill", "none");
            w.write_attribute("stroke", &stroke_color.to_rgb_hex());
            w.write_attribute("stroke-width", stroke_width);
            w.write_attribute("x1", x0);
            w.write_attribute("x2", x1);
            w.write_attribute("y1", y0);
            w.write_attribute("y2", y1);
            w.end_element();
        }
        CanvasObject::Curve {
            x0,
            y0,
            cx,
            cy,
            x1,
            y1,
            style,
        } => {
            w.start_element("path");
            w.write_attribute("d", &format!("M{x0},{y0} Q{cx},{cy} {x1},{y1}"));
            write_style_attrs(w, style);
            w.end_element();
        }
        CanvasObject::Rectangle {
            x,
            y,
            width,
            height,
            style,
        } => {
            w.start_element("rect");
            write_style_attrs(w, style);
            w.write_attribute("height", height);
            w.write_attribute("width", width);
            w.write_attribute("x", x);
            w.write_attribute("y", y);
            w.end_element();
        }
        CanvasObject::RoundRectangle {
            x,
            y,
            width,
            height,
            radius,
            style,
        } => {
            w.start_element("rect");
            write_style_attrs(w, style);
            w.write_attribute("height", height);
            w.write_attribute("rx", radius);
            w.write_attribute("ry", radius);
            w.write_attribute("width", width);
            w.write_attribute("x", x);
            w.write_attribute("y", y);
            w.end_element();
        }
        CanvasObject::Oval {
            x,
            y,
            width,
            height,
            style,
        } => {
            w.start_element("ellipse");
            w.write_attribute("cx", &(x + width / 2));
            w.write_attribute("cy", &(y + height / 2));
            write_style_attrs(w, style);
            w.write_attribute("rx", &(width / 2));
            w.write_attribute("ry", &(height / 2));
            w.end_element();
        }
        CanvasObject::Poly {
            points,
            closed,
            style,
        } => {
            w.start_element(if *closed { "polygon" } else { "polyline" });
            write_style_attrs(w, style);
            let pts = points
                .iter()
                .map(|p| format!("{},{}", p.x, p.y))
                .collect::<Vec<_>>()
                .join(" ");
            w.write_attribute("points", &pts);
            w.end_element();
        }
        CanvasObject::Text {
            x,
            y,
            text,
            font,
            halign,
            valign,
            color,
        } => {
            w.start_element("text");
            w.write_attribute("dominant-baseline", valign.svg_baseline());
            w.write_attribute("fill", &color.to_rgb_hex());
            w.write_attribute("font-family", &font.family);
            w.write_attribute("font-size", &font.size);
            if font.style.is_italic() {
                w.write_attribute("font-style", "italic");
            }
            if font.style.is_bold() {
                w.write_attribute("font-weight", "bold");
            }
            w.write_attribute("text-anchor", halign.svg_anchor());
            w.write_attribute("x", x);
            w.write_attribute("y", y);
            w.write_text(text);
            w.end_element();
        }
        CanvasObject::Image {
            x,
            y,
            width,
            height,
            scale,
            license,
            attribution,
            href,
        } => {
            w.start_element("image");
            w.write_attribute("x", x);
            w.write_attribute("y", y);
            w.write_attribute("width", width);
            w.write_attribute("height", height);
            w.write_attribute("scale", scale.as_str());
            if !license.is_empty() {
                w.write_attribute("license", license);
            }
            if !attribution.is_empty() {
                w.write_attribute("attribution", attribution);
            }
            if !href.is_empty() {
                w.write_attribute("href", href);
            }
            w.end_element();
        }
        CanvasObject::Dynamic {
            kind,
            x,
            y,
            width,
            height,
            stroke_width,
            label_pos,
            label_color,
            path,
        } => {
            w.start_element(kind.svg_tag());
            w.write_attribute("x", x);
            w.write_attribute("y", y);
            w.write_attribute("width", width);
            w.write_attribute("height", height);
            if *stroke_width != 1 {
                w.write_attribute("stroke-width", stroke_width);
            }
            if *label_pos != DynamicLabelPos::None {
                w.write_attribute("label", label_pos.as_str());
                w.write_attribute("label-color", &label_color.to_hex_string());
            }
            w.write_attribute("path", &path.to_string());
            w.end_element();
        }
    }
}

fn write_style_attrs(w: &mut XmlWriter, style: &StrokeFill) {
    match style.paint_type {
        PaintType::Stroke => {
            w.write_attribute("fill", "none");
            w.write_attribute("stroke", &style.stroke_color.to_rgb_hex());
            if style.stroke_width != 1 {
                w.write_attribute("stroke-width", &style.stroke_width);
            }
        }
        PaintType::Fill => {
            w.write_attribute("fill", &style.fill_color.to_rgb_hex());
            w.write_attribute("stroke", "none");
        }
        PaintType::StrokeFill => {
            w.write_attribute("fill", &style.fill_color.to_rgb_hex());
            w.write_attribute("stroke", &style.stroke_color.to_rgb_hex());
            if style.stroke_width != 1 {
                w.write_attribute("stroke-width", &style.stroke_width);
            }
        }
    }
}

fn parse_i32_attr(node: Node, name: &str) -> Option<i32> {
    parse_f64_attr(node, name).map(|v| v.round() as i32)
}

fn parse_f64_attr(node: Node, name: &str) -> Option<f64> {
    node.attribute(name)
        .and_then(|s| s.trim().replace(',', ".").parse::<f64>().ok())
}
