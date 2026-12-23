use crate::render::{PaintCmd, PaintCmdKind, PaintImage, PaintScene};
use gpui::{
    fill, font, point, px, quad, rgba, size, App, BorderStyle, Bounds, FontWeight, PathBuilder,
    Pixels, Point, RenderImage, Rgba, TextRun, Window,
};
use std::sync::Arc as SharedImage;

pub(super) fn color(argb: u32) -> Rgba {
    rgba(argb.rotate_left(8))
}

#[derive(Default)]
pub(super) struct RasterImages {
    source: Vec<PaintImage>,
    textures: Vec<Option<SharedImage<RenderImage>>>,
}

impl RasterImages {
    pub fn update(
        &mut self,
        source: Vec<PaintImage>,
        window: &mut Window,
    ) -> Vec<Option<SharedImage<RenderImage>>> {
        if self.source != source {
            for image in self.textures.drain(..).flatten() {
                let _ = window.drop_image(image);
            }
            self.textures = source
                .iter()
                .map(|image| {
                    let mut bytes = image.rgba.clone();
                    for pixel in bytes.chunks_exact_mut(4) {
                        pixel.swap(0, 2);
                    }
                    let buffer = image::RgbaImage::from_raw(image.width, image.height, bytes)?;
                    Some(SharedImage::new(RenderImage::new([image::Frame::new(
                        buffer,
                    )])))
                })
                .collect();
            self.source = source;
        }
        self.textures.clone()
    }
}

pub(super) fn paint_scene(
    scene: &PaintScene,
    images: &[Option<SharedImage<RenderImage>>],
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    use PaintCmdKind::*;

    let at = |x, y| bounds.origin + point(px(x), px(y));
    window.paint_quad(fill(bounds, color(scene.bg_rgba)));
    for cmd in &scene.cmds {
        let origin = at(cmd.x, cmd.y);
        let rect = Bounds::new(origin, size(px(cmd.w.max(0.0)), px(cmd.h.max(0.0))));
        let stroke = color(cmd.stroke_rgba);
        let surface = color(cmd.fill_rgba);
        let start = cmd.pts_start as usize;
        let points = scene
            .pts
            .get(start..start.saturating_add(cmd.pts_len as usize));
        match cmd.kind {
            kind if kind == FillRect as u8 => {
                window.paint_quad(quad(
                    rect,
                    px(cmd.radius.max(0.0)),
                    surface,
                    px(cmd.stroke_width.max(0.0)),
                    stroke,
                    BorderStyle::Solid,
                ));
            }
            kind if kind == Points as u8 => {
                let diameter = px(cmd.stroke_width.max(1.0));

                for dot in points.unwrap_or_default() {
                    let dot =
                        Bounds::new(at(dot.x.round(), dot.y.round()), size(diameter, diameter));
                    window.paint_quad(fill(dot, stroke));
                }
            }
            kind if kind == Text as u8 => paint_text(cmd, origin, window, cx),
            kind if kind == RgbaImage as u8 => {
                if let Some(Some(image)) = images.get(cmd.img_idx as usize) {
                    let _ = window.paint_image(rect, Default::default(), image.clone(), 0, false);
                }
            }

            _ => {
                let trace = |builder: &mut PathBuilder| match cmd.kind {
                    kind if kind == Line as u8 => {
                        builder.move_to(origin);
                        builder.line_to(at(cmd.x2, cmd.y2));
                    }
                    kind if kind == QuadCurve as u8 => {
                        builder.move_to(origin);
                        builder.curve_to(at(cmd.x2, cmd.y2), at(cmd.cx, cmd.cy));
                    }
                    kind if kind == Poly as u8 => {
                        let points = points.unwrap_or_default();
                        if let Some((first, rest)) = points.split_first() {
                            builder.move_to(at(first.x, first.y));
                            for p in rest {
                                builder.line_to(at(p.x, p.y));
                            }
                            if cmd.flags & 1 != 0 {
                                builder.close();
                            }
                        }
                    }
                    kind if kind == Oval as u8 || kind == Arc as u8 => {
                        let oval = kind == Oval as u8;
                        let (start, sweep) = if oval { (0.0, 360.0) } else { (cmd.x2, cmd.y2) };
                        let steps = (sweep.abs() / 8.0).ceil().clamp(1.0, 90.0) as usize;
                        let sample = |step| {
                            let angle = (start + sweep * step as f32 / steps as f32).to_radians();
                            at(
                                cmd.x + cmd.w * (1.0 + angle.cos()) / 2.0,
                                cmd.y + cmd.h * (1.0 - angle.sin()) / 2.0,
                            )
                        };
                        builder.move_to(sample(0));
                        for step in 1..=steps {
                            builder.line_to(sample(step));
                        }
                        if oval {
                            builder.close();
                        }
                    }
                    _ => {}
                };
                let closed =
                    cmd.kind == Oval as u8 || (cmd.kind == Poly as u8 && cmd.flags & 1 != 0);
                if closed && surface.a > 0.0 {
                    let mut builder = PathBuilder::fill();
                    trace(&mut builder);
                    if let Ok(path) = builder.build() {
                        window.paint_path(path, surface);
                    }
                }
                if stroke.a > 0.0 && cmd.stroke_width > 0.0 {
                    let mut builder = PathBuilder::stroke(px(cmd.stroke_width));
                    trace(&mut builder);
                    if let Ok(path) = builder.build() {
                        window.paint_path(path, stroke);
                    }
                }
            }
        }
    }
}

fn paint_text(cmd: &PaintCmd, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let mut font = font(if cmd.flags & 2 != 0 {
        "monospace"
    } else {
        "sans-serif"
    });
    if cmd.flags & 4 != 0 {
        font.weight = FontWeight::SEMIBOLD;
    }
    let font_size = px(cmd.w.max(7.0));
    let line_height = font_size * 1.2;
    let rows = cmd.text.lines().count() as f32;
    let height = line_height * rows;
    let top = match (cmd.flags >> 5) & 3 {
        1 => origin.y,
        2 => origin.y - height,
        _ => origin.y - height / 2.0,
    };
    for (i, text) in cmd.text.lines().enumerate() {
        let run = TextRun {
            len: text.len(),
            font: font.clone(),
            color: color(cmd.stroke_rgba).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line =
            window
                .text_system()
                .shape_line(text.to_string().into(), font_size, &[run], None);
        let left = match (cmd.flags >> 3) & 3 {
            1 => origin.x,
            2 => origin.x - line.width,
            _ => origin.x - line.width / 2.0,
        };
        let _ = line.paint(
            point(left, top + line_height * i as f32),
            line_height,
            window,
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn scene_argb_maps_to_gpui_rgba() {
        assert_eq!(super::color(0x80402010), gpui::rgba(0x40201080));
    }
}
