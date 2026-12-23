use logisim_core::component::{ComponentFactory, PaintContext, ShapeCmd};
use logisim_core::logging::SignalModel;
use logisim_core::project::Project;
use logisim_core::state::StateId;
use logisim_core::{Circuit, Wire};
use logisim_data::prefs::ThemeColors;
use logisim_data::{Color, Location, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PaintCmdKind {
    FillRect = 0,
    Line = 1,
    Poly = 2,
    Oval = 3,
    Arc = 4,
    QuadCurve = 5,
    Text = 6,
    RgbaImage = 7,
    Points = 8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaintPoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaintImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaintCmd {
    pub kind: u8,
    pub flags: u8, // bit 0: closed poly, bit 1: monospace, bit 2: bold, bits 3..4: h_align (0=center,1=left,2=right), bits 5..6: v_align (0=center,1=top,2=bottom)
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub x2: f32,
    pub y2: f32,
    pub cx: f32,
    pub cy: f32,
    pub radius: f32,
    pub stroke_width: f32,
    pub fill_rgba: u32,
    pub stroke_rgba: u32,
    pub pts_start: u32,
    pub pts_len: u32,
    pub img_idx: u32,
    pub text: String,
}

impl Default for PaintCmd {
    fn default() -> Self {
        Self {
            kind: 0,
            flags: 0,
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            x2: 0.0,
            y2: 0.0,
            cx: 0.0,
            cy: 0.0,
            radius: 0.0,
            stroke_width: 0.0,
            fill_rgba: 0,
            stroke_rgba: 0,
            pts_start: 0,
            pts_len: 0,
            img_idx: 0,
            text: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaintScene {
    pub bg_rgba: u32,
    pub cmds: Vec<PaintCmd>,
    pub pts: Vec<PaintPoint>,
    pub images: Vec<PaintImage>,
}

#[inline]
pub const fn pack_rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

#[inline]
pub fn color_to_argb(c: Color) -> u32 {
    pack_rgba(c.r, c.g, c.b, c.a)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewTransform {
    pub origin_x: f32,
    pub origin_y: f32,
    pub zoom: f32,
}

impl Default for ViewTransform {
    fn default() -> Self {
        Self {
            origin_x: 120.0,
            origin_y: 120.0,
            zoom: 1.0,
        }
    }
}

impl ViewTransform {
    #[inline]
    pub fn world_to_screen(&self, wx: f32, wy: f32) -> (f32, f32) {
        (
            self.origin_x + wx * self.zoom,
            self.origin_y + wy * self.zoom,
        )
    }

    #[inline]
    pub fn screen_to_world(&self, sx: f32, sy: f32) -> (f32, f32) {
        (
            (sx - self.origin_x) / self.zoom,
            (sy - self.origin_y) / self.zoom,
        )
    }

    #[inline]
    pub fn snap_world(&self, sx: f32, sy: f32) -> Location {
        let (wx, wy) = self.screen_to_world(sx, sy);
        Location::new(((wx / 10.0).round() as i32) * 10, ((wy / 10.0).round() as i32) * 10)
    }
}

pub fn wire_color(v: Value, theme: &ThemeColors) -> Color {
    if v.width() == 0 {
        theme.nil_color
    } else if v.is_error_value() {
        theme.error_color
    } else if v.is_unknown() {
        theme.unknown_color
    } else if v.width() > 1 {
        theme.bus_color
    } else if v == Value::TRUE {
        theme.true_color
    } else {
        theme.false_color
    }
}

#[allow(clippy::too_many_arguments)]
fn push_text_cmd(
    scene: &mut PaintScene,
    x: f32,
    y: f32,
    text: impl Into<String>,
    font_px: f32,
    color: u32,
    h_align: i8,
    v_align: i8,
    monospace: bool,
    bold: bool,
) {
    let ha_bits: u8 = if h_align < 0 { 1 } else if h_align > 0 { 2 } else { 0 };
    let va_bits: u8 = if v_align < 0 { 1 } else if v_align > 0 { 2 } else { 0 };
    let mut flags = (ha_bits << 3) | (va_bits << 5);
    if monospace {
        flags |= 1 << 1;
    }
    if bold {
        flags |= 1 << 2;
    }
    scene.cmds.push(PaintCmd {
        kind: PaintCmdKind::Text as u8,
        flags,
        x,
        y,
        w: font_px,
        stroke_rgba: color,
        text: text.into(),
        ..Default::default()
    });
}

pub fn paint_grid(scene: &mut PaintScene, width: f32, height: f32, vt: ViewTransform, dark: bool) {
    paint_grid_in_rect(scene, width, height, vt, dark, None);
}

pub fn paint_grid_in_rect(
    scene: &mut PaintScene,
    width: f32,
    height: f32,
    vt: ViewTransform,
    dark: bool,
    clip_world: Option<(f32, f32, f32, f32)>,
) {
    let fine_step = 10.0 * vt.zoom;
    if fine_step <= 0.0 || width <= 1.0 || height <= 1.0 {
        return;
    }
    let fine = fine_step >= 5.0 && (width / fine_step + 2.) * (height / fine_step + 2.) <= 22_000.;
    let spacing = if fine { 10. } else { 50. };
    let step = spacing * vt.zoom;
    if step < 4.5 {
        return;
    }

    let mut x0 = (-vt.origin_x / step).floor() as i32;
    let mut x1 = ((width - vt.origin_x) / step).ceil() as i32;
    let mut y0 = (-vt.origin_y / step).floor() as i32;
    let mut y1 = ((height - vt.origin_y) / step).ceil() as i32;
    if let Some((cx0, cy0, cx1, cy1)) = clip_world {
        x0 = x0.max((cx0 / spacing).ceil() as i32);
        x1 = x1.min((cx1 / spacing).floor() as i32);
        y0 = y0.max((cy0 / spacing).ceil() as i32);
        y1 = y1.min((cy1 / spacing).floor() as i32);
    }
    let count = x1.saturating_sub(x0).saturating_add(1)
        .saturating_mul(y1.saturating_sub(y0).saturating_add(1));
    if x1 < x0 || y1 < y0 || count > 22_000 {
        return;
    }

    let minor_color = if dark {
        color_to_argb(ThemeColors::dark().grid_dot)
    } else {
        pack_rgba(150, 150, 150, 255)
    };
    let major_color = if dark {
        pack_rgba(105, 116, 128, 255)
    } else {
        pack_rgba(90, 90, 90, 255)
    };
    let mut major_points = Vec::new();
    let minor_start = scene.pts.len();
    for gx in x0..=x1 {
        for gy in y0..=y1 {
            let point = PaintPoint {
                x: vt.origin_x + gx as f32 * step,
                y: vt.origin_y + gy as f32 * step,
            };
            if !fine || (gx % 5 == 0 && gy % 5 == 0) {
                major_points.push(point);
            } else {
                scene.pts.push(point);
            }
        }
    }
    let major_start = scene.pts.len();
    scene.pts.extend(major_points);
    for (color, start, end) in [
        (minor_color, minor_start, major_start),
        (major_color, major_start, scene.pts.len()),
    ] {
        if end > start {
            scene.cmds.push(PaintCmd {
                kind: PaintCmdKind::Points as u8,
                stroke_rgba: color,
                stroke_width: 1.0,
                pts_start: start as u32,
                pts_len: (end - start) as u32,
                ..Default::default()
            });
        }
    }

}

pub fn paint_port_reticle(scene: &mut PaintScene, vt: ViewTransform, loc: Location, active_wire: bool) {
    let (sx, sy) = vt.world_to_screen(loc.x as f32, loc.y as f32);
    let (r, g, b) = if active_wire {
        (61, 220, 132)
    } else {
        (78, 148, 235)
    };
    let radius = (5.8 * vt.zoom).clamp(4.2, 9.5);
    scene.cmds.push(PaintCmd {
        kind: PaintCmdKind::Oval as u8,
        x: sx - radius,
        y: sy - radius,
        w: radius * 2.0,
        h: radius * 2.0,
        fill_rgba: pack_rgba(r, g, b, 30),
        stroke_rgba: pack_rgba(r, g, b, 255),
        stroke_width: 1.4,
        ..Default::default()
    });
}

pub fn paint_wire_preview(
    scene: &mut PaintScene,
    vt: ViewTransform,
    anchor: Location,
    elbow: Location,
    end: Location,
) {
    let (x0, y0) = vt.world_to_screen(anchor.x as f32, anchor.y as f32);
    let (xe, ye) = vt.world_to_screen(elbow.x as f32, elbow.y as f32);
    let (x1, y1) = vt.world_to_screen(end.x as f32, end.y as f32);
    let col = pack_rgba(61, 220, 132, 240);
    let stroke_w = (2.2 * vt.zoom).max(1.2);
    if anchor != elbow {
        scene.cmds.push(PaintCmd {
            kind: PaintCmdKind::Line as u8,
            x: x0,
            y: y0,
            x2: xe,
            y2: ye,
            stroke_rgba: col,
            stroke_width: stroke_w,
            ..Default::default()
        });
    }
    if elbow != end {
        scene.cmds.push(PaintCmd {
            kind: PaintCmdKind::Line as u8,
            x: xe,
            y: ye,
            x2: x1,
            y2: y1,
            stroke_rgba: col,
            stroke_width: stroke_w,
            ..Default::default()
        });
    }
    let nr = (3.0 * vt.zoom).clamp(2.2, 5.0);
    scene.cmds.push(PaintCmd {
        kind: PaintCmdKind::Oval as u8,
        x: x0 - nr,
        y: y0 - nr,
        w: nr * 2.0,
        h: nr * 2.0,
        fill_rgba: col,
        ..Default::default()
    });
}

pub fn paint_marquee(scene: &mut PaintScene, ax: f32, ay: f32, bx: f32, by: f32) {
    let x = ax.min(bx);
    let y = ay.min(by);
    let w = (ax - bx).abs();
    let h = (ay - by).abs();
    scene.cmds.push(PaintCmd {
        kind: PaintCmdKind::FillRect as u8,
        x,
        y,
        w,
        h,
        fill_rgba: pack_rgba(78, 148, 235, 24),
        stroke_rgba: pack_rgba(78, 148, 235, 220),
        stroke_width: 1.1,
        ..Default::default()
    });
}

pub fn paint_poke_tooltip(scene: &mut PaintScene, vt: ViewTransform, loc: Location, val: Value, dark: bool) {
    let (sx, sy) = vt.world_to_screen(loc.x as f32 + 8.0, loc.y as f32 - 8.0);
    let col = if dark {
        pack_rgba(245, 196, 81, 255)
    } else {
        pack_rgba(180, 83, 9, 255)
    };
    push_text_cmd(scene, sx, sy, format!("{val}"), 11.5, col, -1, 1, true, true);
}

#[allow(clippy::too_many_arguments)]
fn push_rect_cmd(
    scene: &mut PaintScene,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fill_rgba: u32,
    stroke_rgba: u32,
    stroke_width: f32,
) {
    scene.cmds.push(PaintCmd {
        kind: PaintCmdKind::FillRect as u8,
        x,
        y,
        w,
        h,
        fill_rgba,
        stroke_rgba,
        stroke_width,
        ..Default::default()
    });
}

fn push_line_cmd(scene: &mut PaintScene, x: f32, y: f32, x2: f32, y2: f32, stroke_rgba: u32, stroke_width: f32) {
    scene.cmds.push(PaintCmd {
        kind: PaintCmdKind::Line as u8,
        x,
        y,
        x2,
        y2,
        stroke_rgba,
        stroke_width,
        ..Default::default()
    });
}

/// Renders an ISO-style schematic sheet border, reference zones (`1..6`, `A..D`),
/// and engineering title block around `sheet_world = (min_x, min_y, max_x, max_y)`.
#[allow(clippy::too_many_arguments)]
pub fn paint_sheet_frame(
    scene: &mut PaintScene,
    vt: ViewTransform,
    dark: bool,
    sheet_world: (f32, f32, f32, f32),
) {
    let (wx0, wy0, wx1, wy1) = sheet_world;
    let (sx0, sy0) = vt.world_to_screen(wx0, wy0);
    let (sx1, sy1) = vt.world_to_screen(wx1, wy1);
    let sw = sx1 - sx0;
    let sh = sy1 - sy0;
    if sw < 24.0 || sh < 24.0 {
        return;
    }

    let (sheet_fill, border_outer, border_inner, zone_text) = if dark {
        (
            pack_rgba(21, 24, 30, 255),
            pack_rgba(52, 58, 70, 255),
            pack_rgba(40, 45, 55, 255),
            pack_rgba(138, 148, 168, 255),
        )
    } else {
        (
            pack_rgba(255, 255, 255, 255),
            pack_rgba(164, 174, 190, 255),
            pack_rgba(198, 206, 218, 255),
            pack_rgba(78, 86, 102, 255),
        )
    };

    // Sheet surface + outer frame
    push_rect_cmd(scene, sx0, sy0, sw, sh, sheet_fill, border_outer, 1.2);

    // Inner drafting margin band
    let pad = (12.0 * vt.zoom).clamp(5.0, 18.0);
    if sw > pad * 4.0 && sh > pad * 4.0 {
        let ix0 = sx0 + pad;
        let iy0 = sy0 + pad;
        let iw = sw - pad * 2.0;
        let ih = sh - pad * 2.0;
        push_rect_cmd(scene, ix0, iy0, iw, ih, 0, border_inner, 1.0);

        let show_zones = vt.zoom >= 0.45 && iw > 180.0 && ih > 120.0;
        if show_zones {
            let zone_fs = (8.5 * vt.zoom).clamp(6.5, 10.5);
            let h_cols = 6;
            for i in 1..h_cols {
                let zx = ix0 + iw * (i as f32 / h_cols as f32);
                push_line_cmd(scene, zx, sy0, zx, iy0, border_inner, 0.9);
                push_line_cmd(scene, zx, iy0 + ih, zx, sy1, border_inner, 0.9);
            }
            for i in 0..h_cols {
                let cx = ix0 + iw * ((i as f32 + 0.5) / h_cols as f32);
                let label = format!("{}", i + 1);
                push_text_cmd(scene, cx, sy0 + pad * 0.5, label.clone(), zone_fs, zone_text, 0, 0, true, false);
                push_text_cmd(scene, cx, iy0 + ih + pad * 0.5, label, zone_fs, zone_text, 0, 0, true, false);
            }

            let v_rows = 4;
            for j in 1..v_rows {
                let zy = iy0 + ih * (j as f32 / v_rows as f32);
                push_line_cmd(scene, sx0, zy, ix0, zy, border_inner, 0.9);
                push_line_cmd(scene, ix0 + iw, zy, sx1, zy, border_inner, 0.9);
            }
            for j in 0..v_rows {
                let cy = iy0 + ih * ((j as f32 + 0.5) / v_rows as f32);
                let ch = ((b'A' + j as u8) as char).to_string();
                push_text_cmd(scene, sx0 + pad * 0.5, cy, ch.clone(), zone_fs, zone_text, 0, 0, true, false);
                push_text_cmd(scene, ix0 + iw + pad * 0.5, cy, ch, zone_fs, zone_text, 0, 0, true, false);
            }
        }
    }
}

/// Renders opaque ISO 7200 engineering title block cleanly on top of sheet grid lines.
#[allow(clippy::too_many_arguments)]
pub fn paint_sheet_title_block(
    scene: &mut PaintScene,
    vt: ViewTransform,
    dark: bool,
    circuit_name: &str,
    comp_count: usize,
    wire_count: usize,
    dirty: bool,
    sheet_world: (f32, f32, f32, f32),
) {
    let (wx0, wy0, wx1, wy1) = sheet_world;
    let (sx0, sy0) = vt.world_to_screen(wx0, wy0);
    let (sx1, sy1) = vt.world_to_screen(wx1, wy1);
    let sw = sx1 - sx0;
    let sh = sy1 - sy0;
    let pad = (12.0 * vt.zoom).clamp(5.0, 18.0);
    let iw = sw - pad * 2.0;
    let ih = sh - pad * 2.0;
    let tb_w = (264.0 * vt.zoom).clamp(150.0, 320.0);
    let tb_h = (52.0 * vt.zoom).clamp(32.0, 64.0);
    if iw <= tb_w + 40.0 || ih <= tb_h + 40.0 {
        return;
    }

    let (border_outer, border_inner, tb_fill, tb_text, tb_muted) = if dark {
        (
            pack_rgba(52, 58, 70, 255),
            pack_rgba(40, 45, 55, 255),
            pack_rgba(24, 28, 35, 250),
            pack_rgba(224, 229, 238, 255),
            pack_rgba(146, 156, 176, 255),
        )
    } else {
        (
            pack_rgba(164, 174, 190, 255),
            pack_rgba(198, 206, 218, 255),
            pack_rgba(248, 250, 253, 250),
            pack_rgba(24, 28, 36, 255),
            pack_rgba(78, 86, 102, 255),
        )
    };

    let ix0 = sx0 + pad;
    let iy0 = sy0 + pad;
    let tx = ix0 + iw - tb_w;
    let ty = iy0 + ih - tb_h;
    push_rect_cmd(scene, tx, ty, tb_w, tb_h, tb_fill, border_outer, 1.0);
    let mid_y = ty + tb_h * 0.54;
    let split_x = tx + tb_w * 0.62;
    push_line_cmd(scene, tx, mid_y, tx + tb_w, mid_y, border_inner, 0.9);
    push_line_cmd(scene, split_x, ty, split_x, ty + tb_h, border_inner, 0.9);

    let title_fs = (10.5 * vt.zoom).clamp(7.5, 13.0);
    let meta_fs = (8.5 * vt.zoom).clamp(6.5, 10.5);
    let pad_x = (7.0 * vt.zoom).clamp(4.0, 9.0);
    let sheet_lbl = if dirty {
        format!("SHEET: {circuit_name} *")
    } else {
        format!("SHEET: {circuit_name}")
    };
    push_text_cmd(scene, tx + pad_x, (ty + mid_y) * 0.5, sheet_lbl, title_fs, tb_text, -1, 0, true, true);
    push_text_cmd(scene, split_x + pad_x, (ty + mid_y) * 0.5, "REV 5.2-rs", meta_fs, tb_muted, -1, 0, true, false);
    push_text_cmd(
        scene,
        tx + pad_x,
        (mid_y + ty + tb_h) * 0.5,
        format!("GRID 10u · {}%", (vt.zoom * 100.0).round() as i32),
        meta_fs,
        tb_muted,
        -1,
        0,
        true,
        false,
    );
    push_text_cmd(
        scene,
        split_x + pad_x,
        (mid_y + ty + tb_h) * 0.5,
        format!("{comp_count}C · {wire_count}W"),
        meta_fs,
        tb_muted,
        -1,
        0,
        true,
        false,
    );
}

/// Renders full-viewport orthogonal CAD crosshair lines centered around cursor world point.
pub fn paint_crosshair(
    scene: &mut PaintScene,
    width: f32,
    height: f32,
    vt: ViewTransform,
    hover_world: Location,
    dark: bool,
    active_tool: bool,
) {
    let (sx, sy) = vt.world_to_screen(hover_world.x as f32, hover_world.y as f32);
    if sx < 0.0 || sy < 0.0 || sx > width || sy > height {
        return;
    }
    let col = match (dark, active_tool) {
        (true, true) => pack_rgba(92, 162, 245, 92),
        (true, false) => pack_rgba(145, 160, 185, 42),
        (false, true) => pack_rgba(26, 94, 200, 88),
        (false, false) => pack_rgba(88, 102, 128, 44),
    };
    let gap = 9.0;
    if sx - gap > 0.0 {
        push_line_cmd(scene, 0.0, sy, sx - gap, sy, col, 1.0);
    }
    if sx + gap < width {
        push_line_cmd(scene, sx + gap, sy, width, sy, col, 1.0);
    }
    if sy - gap > 0.0 {
        push_line_cmd(scene, sx, 0.0, sx, sy - gap, col, 1.0);
    }
    if sy + gap < height {
        push_line_cmd(scene, sx, sy + gap, sx, height, col, 1.0);
    }
}

/// Renders top (`20px`) & left (`28px`) world-coordinate CAD rulers with live tracking markers.
pub fn paint_rulers(
    scene: &mut PaintScene,
    width: f32,
    height: f32,
    vt: ViewTransform,
    hover_world: Option<Location>,
    dark: bool,
) {
    let ruler_h = 20.0;
    let ruler_w = 36.0;
    if width <= ruler_w + 16.0 || height <= ruler_h + 16.0 {
        return;
    }

    let (bg, border, tick_col, lbl_col, cursor_col) = if dark {
        (
            pack_rgba(24, 27, 33, 248),
            pack_rgba(46, 51, 62, 255),
            pack_rgba(82, 90, 106, 255),
            pack_rgba(142, 150, 168, 255),
            pack_rgba(78, 148, 235, 255),
        )
    } else {
        (
            pack_rgba(240, 242, 246, 248),
            pack_rgba(202, 209, 222, 255),
            pack_rgba(148, 158, 176, 255),
            pack_rgba(76, 84, 98, 255),
            pack_rgba(26, 94, 200, 255),
        )
    };

    // Ruler gutters
    push_rect_cmd(scene, ruler_w, 0.0, width - ruler_w, ruler_h, bg, 0, 0.0);
    push_rect_cmd(scene, 0.0, ruler_h, ruler_w, height - ruler_h, bg, 0, 0.0);

    let px_per_10 = 10.0 * vt.zoom;
    let major_step = if px_per_10 * 10.0 >= 65.0 {
        100
    } else if px_per_10 * 20.0 >= 65.0 {
        200
    } else {
        500
    };
    let minor_step = if px_per_10 >= 8.0 {
        10
    } else if px_per_10 * 5.0 >= 12.0 {
        50
    } else {
        major_step
    };

    // Top horizontal ticks
    let wx_start = (((ruler_w - vt.origin_x) / vt.zoom) / minor_step as f32).floor() as i32 * minor_step;
    let wx_end = (((width - vt.origin_x) / vt.zoom) / minor_step as f32).ceil() as i32 * minor_step;
    let mut wx = wx_start;
    while wx <= wx_end {
        let sx = vt.origin_x + (wx as f32) * vt.zoom;
        if sx >= ruler_w && sx <= width {
            let is_major = wx.rem_euclid(major_step) == 0;
            let is_mid = wx.rem_euclid(50) == 0;
            let th = if is_major { 6.0 } else if is_mid { 4.0 } else { 2.5 };
            push_line_cmd(scene, sx, ruler_h - th, sx, ruler_h, tick_col, 1.0);
            if is_major && sx >= ruler_w + 6.0 {
                push_text_cmd(scene, sx + 3.0, 2.0, format!("{wx}"), 9.0, lbl_col, -1, -1, true, false);
            }
        }
        wx += minor_step;
    }

    // Left vertical ticks
    let wy_start = (((ruler_h - vt.origin_y) / vt.zoom) / minor_step as f32).floor() as i32 * minor_step;
    let wy_end = (((height - vt.origin_y) / vt.zoom) / minor_step as f32).ceil() as i32 * minor_step;
    let mut wy = wy_start;
    while wy <= wy_end {
        let sy = vt.origin_y + (wy as f32) * vt.zoom;
        if sy >= ruler_h && sy <= height {
            let is_major = wy.rem_euclid(major_step) == 0;
            let is_mid = wy.rem_euclid(50) == 0;
            let tw = if is_major { 6.0 } else if is_mid { 4.0 } else { 2.5 };
            push_line_cmd(scene, ruler_w - tw, sy, ruler_w, sy, tick_col, 1.0);
            if is_major && sy >= ruler_h + 6.0 {
                push_text_cmd(scene, ruler_w - 8.0, sy + 2.0, format!("{wy}"), 8.5, lbl_col, 1, -1, true, false);
            }
        }
        wy += minor_step;
    }

    // Live cursor tracking indicators on rulers
    if let Some(loc) = hover_world {
        let (sx, sy) = vt.world_to_screen(loc.x as f32, loc.y as f32);
        if sx >= ruler_w && sx <= width {
            push_line_cmd(scene, sx, 2.0, sx, ruler_h, cursor_col, 1.8);
        }
        if sy >= ruler_h && sy <= height {
            push_line_cmd(scene, 2.0, sy, ruler_w, sy, cursor_col, 1.8);
        }
    }

    // Corner unit cell & borders (drawn last over ticks cleanly)
    push_rect_cmd(scene, 0.0, 0.0, ruler_w, ruler_h, bg, 0, 0.0);
    push_text_cmd(scene, ruler_w * 0.5, ruler_h * 0.5, "10u", 8.5, lbl_col, 0, 0, true, true);
    push_line_cmd(scene, ruler_w, 0.0, ruler_w, height, border, 1.0);
    push_line_cmd(scene, 0.0, ruler_h, width, ruler_h, border, 1.0);
}

#[allow(clippy::too_many_arguments)]
pub fn paint_circuit_scene(
    scene: &mut PaintScene,
    project: &Project,
    preview: Option<&Circuit>,
    vt: ViewTransform,
    theme: &ThemeColors,
    gate_shape: logisim_data::GateShape,
    selected_comps: &[u64],
    selected_wires: &[Wire],
    show_halo: bool,
) {
    paint_visible_circuit_scene(scene, project, preview, (f32::INFINITY, f32::INFINITY),
        vt, theme, gate_shape, selected_comps, selected_wires, show_halo);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_visible_circuit_scene(
    scene: &mut PaintScene,
    project: &Project,
    preview: Option<&Circuit>,
    viewport: (f32, f32),
    vt: ViewTransform,
    theme: &ThemeColors,
    gate_shape: logisim_data::GateShape,
    selected_comps: &[u64],
    selected_wires: &[Wire],
    show_halo: bool,
) {
    let Some(circ) = preview.or_else(|| project.file.circuits.get(&project.current_circuit)) else {
        return;
    };
    let state_node = project.root_state.node(StateId(0));

    // Keep strokes and handles visible near the clip edge.
    let pad = if viewport.0.is_infinite() { f32::INFINITY } else { 10.0 * vt.zoom.max(1.0) };
    let (left, top) = vt.screen_to_world(-pad, -pad);
    let (right, bottom) = vt.screen_to_world(viewport.0 + pad, viewport.1 + pad);
    let outside = |x0: i32, y0: i32, x1: i32, y1: i32| {
        (x1 as f32) < left || (y1 as f32) < top || x0 as f32 > right || y0 as f32 > bottom
    };

    // 1. Wires + junction dots
    let mut endpoint_counts: std::collections::HashMap<Location, usize> =
        std::collections::HashMap::with_capacity(circ.wires.len() * 2);
    let mut visible_wires = Vec::new();
    for w in &circ.wires {
        if outside(w.e0.x.min(w.e1.x), w.e0.y.min(w.e1.y), w.e0.x.max(w.e1.x), w.e0.y.max(w.e1.y)) {
            continue;
        }
        visible_wires.push(w);
        *endpoint_counts.entry(w.e0).or_insert(0) += 1;
        *endpoint_counts.entry(w.e1).or_insert(0) += 1;

        let val = state_node.value_at(w.e0);
        let invalid_width = state_node
            .wires
            .connectivity
            .point_to_bundle
            .get(&w.e0)
            .is_some_and(|&b| !state_node.wires.connectivity.bundles[b].valid);
        let col = if invalid_width {
            theme.width_error_color
        } else {
            wire_color(val, theme)
        };
        let (x0, y0) = vt.world_to_screen(w.e0.x as f32, w.e0.y as f32);
        let (x1, y1) = vt.world_to_screen(w.e1.x as f32, w.e1.y as f32);
        let base_w = if val.width() > 1 { 4.4 } else { 2.8 };
        if selected_wires.contains(w) {
            scene.cmds.push(PaintCmd {
                kind: PaintCmdKind::Line as u8,
                x: x0,
                y: y0,
                x2: x1,
                y2: y1,
                stroke_rgba: pack_rgba(56, 117, 214, 110),
                stroke_width: (base_w + 3.4) * vt.zoom,
                ..Default::default()
            });
        }
        scene.cmds.push(PaintCmd {
            kind: PaintCmdKind::Line as u8,
            x: x0,
            y: y0,
            x2: x1,
            y2: y1,
            stroke_rgba: color_to_argb(col),
            stroke_width: (base_w * vt.zoom).max(1.2),
            ..Default::default()
        });
    }

    for (loc, cnt) in &endpoint_counts {
        if *cnt >= 3 {
            let val = state_node.value_at(*loc);
            let col = color_to_argb(wire_color(val, theme));
            let (sx, sy) = vt.world_to_screen(loc.x as f32, loc.y as f32);
            let jr = (3.8 * vt.zoom).clamp(2.5, 6.2);
            scene.cmds.push(PaintCmd {
                kind: PaintCmdKind::Oval as u8,
                x: sx - jr,
                y: sy - jr,
                w: jr * 2.0,
                h: jr * 2.0,
                fill_rgba: col,
                ..Default::default()
            });
        }
    }

    // 2. Components
    let dark_bodies = theme.canvas_bg.r < 128;
    for comp in &circ.components {
        // Labels may extend beyond the symbol bounds.
        if comp.label().is_empty() {
            let b = comp.bounds();
            if outside(b.x, b.y, b.x + b.width, b.y + b.height) {
                continue;
            }
        }
        let port_defs = comp.factory.ports(&comp.attrs);
        let port_vals: Vec<Value> = port_defs
            .iter()
            .map(|p| {
                let loc = comp.location.translate(p.location.x, p.location.y);
                state_node.value_at(loc)
            })
            .collect();

        let pctx = PaintContext {
            location: comp.location,
            attrs: &comp.attrs,
            state: state_node.component_states.get(&comp.id).map(|b| b.as_ref()),
            port_values: &port_vals,
            gate_shape,
            stroke_color: theme.stroke_color,
            false_color: theme.false_color,
            true_color: theme.true_color,
            unknown_color: theme.unknown_color,
            error_color: theme.error_color,
            multi_color: theme.bus_color,
            show_ghost: false,
        };
        let mut cmds = Vec::new();
        comp.factory.paint(&pctx, &mut cmds);
        push_shape_cmds(scene, &cmds, vt, dark_bodies);

        // Subtle Logisim port dots only on unconnected pins so wired nets stay crisp
        for p in &port_defs {
            let loc = comp.location.translate(p.location.x, p.location.y);
            if endpoint_counts.contains_key(&loc) {
                continue;
            }
            let touches_wire = visible_wires.iter().any(|w| {
                (w.e0.x == w.e1.x && w.e0.x == loc.x && loc.y >= w.e0.y.min(w.e1.y) && loc.y <= w.e0.y.max(w.e1.y))
                    || (w.e0.y == w.e1.y && w.e0.y == loc.y && loc.x >= w.e0.x.min(w.e1.x) && loc.x <= w.e0.x.max(w.e1.x))
            });
            if touches_wire {
                continue;
            }
            let (sx, sy) = vt.world_to_screen(loc.x as f32, loc.y as f32);
            let dot_col = if p.kind.is_input() && !p.kind.is_output() {
                if dark_bodies { pack_rgba(77, 158, 255, 235) } else { pack_rgba(0, 100, 235, 235) }
            } else if p.kind.is_output() && !p.kind.is_input() {
                if dark_bodies { pack_rgba(51, 210, 102, 235) } else { pack_rgba(0, 160, 48, 235) }
            } else if dark_bodies {
                pack_rgba(180, 186, 196, 230)
            } else {
                pack_rgba(90, 96, 108, 230)
            };
            let pr = (1.9 * vt.zoom).clamp(1.4, 3.4);
            scene.cmds.push(PaintCmd {
                kind: PaintCmdKind::Oval as u8,
                x: sx - pr,
                y: sy - pr,
                w: pr * 2.0,
                h: pr * 2.0,
                fill_rgba: dot_col,
                ..Default::default()
            });
        }

        // Component label
        let lbl = comp.attrs.get_str(logisim_data::StandardAttrs::LABEL, "");
        if !lbl.is_empty() {
            let b = comp.bounds();
            let (x, y, horizontal, vertical) = if matches!(comp.factory.special_kind(),
                logisim_core::ComponentSpecialKind::Pin | logisim_core::ComponentSpecialKind::Clock) {
                use logisim_data::Direction;
                match comp.attrs.get_direction(logisim_data::StandardAttrs::FACING, Direction::East) {
                    Direction::East => (b.x - 6, b.center_y(), 1, 0),
                    Direction::West => (b.x + b.width + 6, b.center_y(), -1, 0),
                    Direction::North => (b.center_x(), b.y + b.height + 6, 0, -1),
                    Direction::South => (b.center_x(), b.y - 6, 0, 1),
                }
            } else {
                (b.center_x(), b.y - 6, 0, 1)
            };
            let (lx, ly) = vt.world_to_screen(x as f32, y as f32);
            push_text_cmd(
                scene,
                lx,
                ly,
                lbl,
                (11.0 * vt.zoom).clamp(7.0, 22.0),
                color_to_argb(theme.stroke_color),
                horizontal,
                vertical,
                true,
                false,
            );
        }

        // Authentic Logisim corner selection handles + crisp hairline outline
        if selected_comps.contains(&comp.id.0) {
            let b = comp.bounds();
            let (x0, y0) = vt.world_to_screen((b.x - 3) as f32, (b.y - 3) as f32);
            let (x1, y1) = vt.world_to_screen((b.x + b.width + 3) as f32, (b.y + b.height + 3) as f32);
            let sel_col = if dark_bodies {
                pack_rgba(92, 160, 240, 255)
            } else {
                pack_rgba(56, 117, 214, 255)
            };
            scene.cmds.push(PaintCmd {
                kind: PaintCmdKind::FillRect as u8,
                x: x0,
                y: y0,
                w: x1 - x0,
                h: y1 - y0,
                radius: 0.0,
                fill_rgba: pack_rgba(56, 117, 214, 14),
                stroke_rgba: sel_col,
                stroke_width: 1.0,
                ..Default::default()
            });
            let hs = 4.5_f32;
            for (hx, hy) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
                push_rect_cmd(scene, hx - hs * 0.5, hy - hs * 0.5, hs, hs, sel_col, 0, 0.0);
            }
        }
    }

    // 3. Oscillation halo points
    if show_halo && project.simulator.propagator.is_oscillating() {
        for &(sid, loc) in project.simulator.propagator.oscillating_points() {
            if sid == StateId(0) {
                let (sx, sy) = vt.world_to_screen(loc.x as f32, loc.y as f32);
                let r = 9.0 * vt.zoom;
                scene.cmds.push(PaintCmd {
                    kind: PaintCmdKind::Oval as u8,
                    x: sx - r,
                    y: sy - r,
                    w: r * 2.0,
                    h: r * 2.0,
                    stroke_rgba: pack_rgba(240, 84, 84, 255),
                    stroke_width: 2.2,
                    ..Default::default()
                });
            }
        }
    }
}

pub fn paint_ghost(
    scene: &mut PaintScene,
    factory: &dyn ComponentFactory,
    loc: Location,
    attrs: &logisim_data::AttributeSet,
    vt: ViewTransform,
    gate_shape: logisim_data::GateShape,
    dark_theme: bool,
) {
    let pctx = PaintContext {
        location: loc,
        attrs,
        state: None,
        port_values: &[],
        gate_shape,
        stroke_color: Color::rgba(78, 148, 235, 210),
        false_color: Color::rgba(61, 220, 132, 180),
        true_color: Color::rgba(61, 220, 132, 180),
        unknown_color: Color::rgba(78, 148, 235, 180),
        error_color: Color::rgba(240, 84, 84, 180),
        multi_color: Color::GRAY,
        show_ghost: true,
    };
    let mut cmds = Vec::new();
    factory.paint(&pctx, &mut cmds);
    push_shape_cmds(scene, &cmds, vt, dark_theme);
}

fn resolve_body_fill(fill: Color, has_stroke: bool, adapt_bodies: bool) -> u32 {
    if adapt_bodies && has_stroke && fill == Color::WHITE {
        pack_rgba(44, 49, 56, 255)
    } else {
        color_to_argb(fill)
    }
}

pub fn push_shape_cmds(scene: &mut PaintScene, cmds: &[ShapeCmd], vt: ViewTransform, dark_theme: bool) {
    let has_black_text = cmds.iter().any(|cmd| {
        matches!(
            cmd,
            ShapeCmd::Text { color, .. }
                if *color == Color::BLACK || (color.r < 40 && color.g < 40 && color.b < 40)
        )
    });
    let adapt_bodies = dark_theme && !has_black_text;

    for cmd in cmds {
        match cmd {
            ShapeCmd::Rect {
                x,
                y,
                w,
                h,
                fill,
                stroke,
                radius,
            } => {
                let (x0, y0) = vt.world_to_screen(*x, *y);
                let (x1, y1) = vt.world_to_screen(*x + *w, *y + *h);
                scene.cmds.push(PaintCmd {
                    kind: PaintCmdKind::FillRect as u8,
                    x: x0,
                    y: y0,
                    w: x1 - x0,
                    h: y1 - y0,
                    radius: (*radius * vt.zoom).max(0.0),
                    fill_rgba: fill.map_or(0, |c| resolve_body_fill(c, stroke.is_some(), adapt_bodies)),
                    stroke_rgba: stroke.map_or(0, |(c, _)| color_to_argb(c)),
                    stroke_width: stroke.map_or(0.0, |(_, sw)| (sw * vt.zoom).max(0.9)),
                    ..Default::default()
                });
            }
            ShapeCmd::Oval {
                cx,
                cy,
                rx,
                ry,
                fill,
                stroke,
            } => {
                let (sx, sy) = vt.world_to_screen(*cx, *cy);
                let sr_x = (*rx * vt.zoom).max(1.0);
                let sr_y = (*ry * vt.zoom).max(1.0);
                scene.cmds.push(PaintCmd {
                    kind: PaintCmdKind::Oval as u8,
                    x: sx - sr_x,
                    y: sy - sr_y,
                    w: sr_x * 2.0,
                    h: sr_y * 2.0,
                    fill_rgba: fill.map_or(0, |c| resolve_body_fill(c, stroke.is_some(), adapt_bodies)),
                    stroke_rgba: stroke.map_or(0, |(c, _)| color_to_argb(c)),
                    stroke_width: stroke.map_or(0.0, |(_, sw)| (sw * vt.zoom).max(0.9)),
                    ..Default::default()
                });
            }
            ShapeCmd::Line {
                x0,
                y0,
                x1,
                y1,
                width,
                color,
            } => {
                let (sx0, sy0) = vt.world_to_screen(*x0, *y0);
                let (sx1, sy1) = vt.world_to_screen(*x1, *y1);
                scene.cmds.push(PaintCmd {
                    kind: PaintCmdKind::Line as u8,
                    x: sx0,
                    y: sy0,
                    x2: sx1,
                    y2: sy1,
                    stroke_rgba: color_to_argb(*color),
                    stroke_width: (*width * vt.zoom).max(0.9),
                    ..Default::default()
                });
            }
            ShapeCmd::Poly {
                points,
                closed,
                fill,
                stroke,
            } => {
                if points.len() < 2 {
                    continue;
                }
                let start = scene.pts.len() as u32;
                for &(px, py) in points {
                    let (sx, sy) = vt.world_to_screen(px, py);
                    scene.pts.push(PaintPoint { x: sx, y: sy });
                }
                let len = scene.pts.len() as u32 - start;
                scene.cmds.push(PaintCmd {
                    kind: PaintCmdKind::Poly as u8,
                    flags: if *closed { 1 } else { 0 },
                    fill_rgba: if *closed {
                        fill.map_or(0, |c| resolve_body_fill(c, stroke.is_some(), adapt_bodies))
                    } else {
                        0
                    },
                    stroke_rgba: stroke.map_or(0, |(c, _)| color_to_argb(c)),
                    stroke_width: stroke.map_or(0.0, |(_, sw)| (sw * vt.zoom).max(0.9)),
                    pts_start: start,
                    pts_len: len,
                    ..Default::default()
                });
            }
            ShapeCmd::Arc {
                cx,
                cy,
                rx,
                ry,
                start_deg,
                extent_deg,
                stroke,
                width,
            } => {
                let (sx, sy) = vt.world_to_screen(*cx, *cy);
                let srx = (*rx * vt.zoom).max(0.5);
                let sry = (*ry * vt.zoom).max(0.5);
                scene.cmds.push(PaintCmd {
                    kind: PaintCmdKind::Arc as u8,
                    x: sx - srx,
                    y: sy - sry,
                    w: srx * 2.0,
                    h: sry * 2.0,
                    x2: *start_deg,
                    y2: *extent_deg,
                    stroke_rgba: color_to_argb(*stroke),
                    stroke_width: (*width * vt.zoom).max(0.9),
                    ..Default::default()
                });
            }
            ShapeCmd::Text {
                x,
                y,
                text,
                font,
                color,
                h_align,
                v_align,
            } => {
                if text.is_empty() {
                    continue;
                }
                let (sx, sy) = vt.world_to_screen(*x, *y);
                let size = ((font.size as f32).max(9.0) * vt.zoom).clamp(7.0, 28.0);
                push_text_cmd(
                    scene,
                    sx,
                    sy,
                    text.clone(),
                    size,
                    color_to_argb(*color),
                    *h_align,
                    *v_align,
                    true,
                    matches!(
                        font.style,
                        logisim_data::FontStyle::Bold | logisim_data::FontStyle::BoldItalic
                    ),
                );
            }
            ShapeCmd::QuadCurve {
                x0,
                y0,
                cx,
                cy,
                x1,
                y1,
                stroke,
                width,
            } => {
                let (sx0, sy0) = vt.world_to_screen(*x0, *y0);
                let (scx, scy) = vt.world_to_screen(*cx, *cy);
                let (sx1, sy1) = vt.world_to_screen(*x1, *y1);
                scene.cmds.push(PaintCmd {
                    kind: PaintCmdKind::QuadCurve as u8,
                    x: sx0,
                    y: sy0,
                    cx: scx,
                    cy: scy,
                    x2: sx1,
                    y2: sy1,
                    stroke_rgba: color_to_argb(*stroke),
                    stroke_width: (*width * vt.zoom).max(0.9),
                    ..Default::default()
                });
            }
            ShapeCmd::RgbaImage {
                x,
                y,
                w,
                h,
                img_w,
                img_h,
                pixels,
            } => {
                let (x0, y0) = vt.world_to_screen(*x, *y);
                let (x1, y1) = vt.world_to_screen(*x + *w, *y + *h);
                if *img_w > 0 && *img_h > 0 && pixels.len() >= (*img_w as usize) * (*img_h as usize) * 4 {
                    let img_idx = scene.images.len() as u32;
                    scene.images.push(PaintImage {
                        width: *img_w,
                        height: *img_h,
                        rgba: pixels[..(*img_w as usize) * (*img_h as usize) * 4].to_vec(),
                    });
                    scene.cmds.push(PaintCmd {
                        kind: PaintCmdKind::RgbaImage as u8,
                        x: x0,
                        y: y0,
                        w: x1 - x0,
                        h: y1 - y0,
                        img_idx,
                        ..Default::default()
                    });
                } else {
                    scene.cmds.push(PaintCmd {
                        kind: PaintCmdKind::FillRect as u8,
                        x: x0,
                        y: y0,
                        w: x1 - x0,
                        h: y1 - y0,
                        stroke_rgba: pack_rgba(128, 134, 148, 255),
                        stroke_width: 1.0,
                        ..Default::default()
                    });
                }
            }
        }
    }
}

pub fn paint_chrono_scene(
    scene: &mut PaintScene,
    width: f32,
    height: f32,
    model: &SignalModel,
    dark: bool,
) {
    scene.bg_rgba = if dark {
        pack_rgba(28, 32, 38, 255)
    } else {
        pack_rgba(250, 251, 252, 255)
    };
    let row_h = 28.0;
    let label_w = 128.0;
    let wave_w = (width - label_w - 16.0).max(40.0);
    let total_t = model.elapsed.max(1) as f32;
    let label_col = if dark {
        pack_rgba(220, 226, 233, 255)
    } else {
        pack_rgba(24, 26, 31, 255)
    };
    let sep_col = if dark {
        pack_rgba(69, 76, 86, 255)
    } else {
        pack_rgba(218, 222, 230, 255)
    };

    // Vertical label divider
    scene.cmds.push(PaintCmd {
        kind: PaintCmdKind::Line as u8,
        x: label_w - 6.0,
        y: 0.0,
        x2: label_w - 6.0,
        y2: height,
        stroke_rgba: sep_col,
        stroke_width: 1.0,
        ..Default::default()
    });

    if model.signals.is_empty() {
        push_text_cmd(
            scene,
            width * 0.5,
            height * 0.5,
            "No signals sampled. Use Add Signals, then Step.",
            12.0,
            if dark {
                pack_rgba(162, 172, 184, 255)
            } else {
                pack_rgba(82, 91, 107, 255)
            },
            0,
            0,
            false,
            false,
        );
        return;
    }

    for (idx, sig) in model.signals.iter().enumerate() {
        let y0 = 8.0 + (idx as f32) * row_h;
        let ym = y0 + row_h * 0.5;
        let y_high = y0 + 5.0;
        let y_low = y0 + row_h - 5.0;

        scene.cmds.push(PaintCmd {
            kind: PaintCmdKind::Line as u8,
            x: 0.0,
            y: y0 + row_h,
            x2: width,
            y2: y0 + row_h,
            stroke_rgba: sep_col,
            stroke_width: 1.0,
            ..Default::default()
        });

        push_text_cmd(
            scene,
            10.0,
            ym,
            sig.info.label.clone(),
            11.5,
            label_col,
            -1,
            0,
            true,
            false,
        );

        let mut x = label_w;
        let mut prev_y: Option<f32> = None;
        for run in &sig.runs {
            let w = ((run.duration as f32) / total_t) * wave_w;
            let x_next = x + w.max(2.0);
            let (dark_stroke, light_stroke) = if run.value.is_error_value() {
                (0xfff05454, 0xffb72b3c)
            } else if run.value.is_unknown() {
                (0xff5a98eb, 0xff2862a7)
            } else if run.value.width() > 1 {
                (0xff50c8b4, 0xff357d74)
            } else if run.value == Value::TRUE {
                (0xff3ddc84, 0xff007848)
            } else {
                (0xff238752, 0xff205e3d)
            };
            let col = if dark { dark_stroke } else { light_stroke };

            if run.value.width() > 1 {
                scene.cmds.push(PaintCmd {
                    kind: PaintCmdKind::FillRect as u8,
                    x,
                    y: y_high,
                    w: (x_next - x).max(2.0),
                    h: y_low - y_high,
                    stroke_rgba: col,
                    stroke_width: 1.4,
                    ..Default::default()
                });
                if x_next - x > 22.0 {
                    push_text_cmd(
                        scene,
                        (x + x_next) * 0.5,
                        ym,
                        format!("{:X}", run.value.value_bits()),
                        10.0,
                        label_col,
                        0,
                        0,
                        true,
                        false,
                    );
                }
                prev_y = None;
            } else {
                let y_sig = if run.value == Value::TRUE {
                    y_high
                } else if run.value == Value::FALSE {
                    y_low
                } else {
                    ym
                };
                if let Some(py) = prev_y {
                    if (py - y_sig).abs() > 0.5 {
                        scene.cmds.push(PaintCmd {
                            kind: PaintCmdKind::Line as u8,
                            x,
                            y: py,
                            x2: x,
                            y2: y_sig,
                            stroke_rgba: col,
                            stroke_width: 1.8,
                            ..Default::default()
                        });
                    }
                }
                scene.cmds.push(PaintCmd {
                    kind: PaintCmdKind::Line as u8,
                    x,
                    y: y_sig,
                    x2: x_next,
                    y2: y_sig,
                    stroke_rgba: col,
                    stroke_width: 1.8,
                    ..Default::default()
                });
                prev_y = Some(y_sig);
            }
            x = x_next;
        }
    }
}

/// Renders any component factory (or subcircuit) centered inside `size_px x size_px`
/// for authentic Logisim-style crisp vector toolbar & explorer icons.
pub fn paint_component_icon_scene(
    project: &Project,
    lib_id: &str,
    name: &str,
    gate_shape: logisim_data::GateShape,
    dark: bool,
    size_px: i32,
) -> PaintScene {
    let s = (size_px.max(16)) as f32;
    let theme = if dark {
        ThemeColors::dark()
    } else {
        ThemeColors::light()
    };

    if name == "Output Pin" || name == "Input Pin" {
        if let Some(pin_f) = project.registry.get(Some("Wiring"), "Pin") {
            let mut pin_attrs = pin_f.default_attributes();
            if name == "Output Pin" {
                pin_attrs.set("type", logisim_data::AttributeValue::Option("output".into()));
                pin_attrs.set(
                    logisim_data::StandardAttrs::FACING,
                    logisim_data::AttributeValue::Direction(logisim_data::Direction::West),
                );
            } else {
                pin_attrs.set("type", logisim_data::AttributeValue::Option("input".into()));
            }
            return paint_factory_icon(&*pin_f, &pin_attrs, &theme, gate_shape, dark, s);
        }
    }

    let lib_opt = if lib_id.is_empty() { None } else { Some(lib_id) };
    let Some(factory) = project.registry.get(lib_opt, name) else {
        return PaintScene {
            bg_rgba: 0,
            ..Default::default()
        };
    };
    let mut attrs = factory.default_attributes();
    if name == "Pin" {
        attrs.set("type", logisim_data::AttributeValue::Option("input".into()));
    }
    paint_factory_icon(&*factory, &attrs, &theme, gate_shape, dark, s)
}

fn paint_factory_icon(
    factory: &dyn ComponentFactory,
    attrs: &logisim_data::AttributeSet,
    theme: &ThemeColors,
    gate_shape: logisim_data::GateShape,
    dark: bool,
    size_px: f32,
) -> PaintScene {
    let mut scene = PaintScene {
        bg_rgba: 0,
        ..Default::default()
    };
    let pctx = PaintContext {
        location: Location::ORIGIN,
        attrs,
        state: None,
        port_values: &[],
        gate_shape,
        stroke_color: theme.stroke_color,
        false_color: theme.false_color,
        true_color: theme.true_color,
        unknown_color: theme.unknown_color,
        error_color: theme.error_color,
        multi_color: theme.bus_color,
        show_ghost: false,
    };
    let mut cmds = Vec::new();
    factory.paint(&pctx, &mut cmds);
    let b = factory.offset_bounds(attrs);
    let bw = (b.width.max(10)) as f32;
    let bh = (b.height.max(10)) as f32;
    let pad = (size_px * 0.14).max(3.0);
    let zoom = ((size_px - pad * 2.0) / bw)
        .min((size_px - pad * 2.0) / bh)
        .clamp(0.12, 1.8);
    let cx = b.x as f32 + bw * 0.5;
    let cy = b.y as f32 + bh * 0.5;
    let vt = ViewTransform {
        origin_x: size_px * 0.5 - cx * zoom,
        origin_y: size_px * 0.5 - cy * zoom,
        zoom,
    };
    push_shape_cmds(&mut scene, &cmds, vt, dark);
    scene
}
