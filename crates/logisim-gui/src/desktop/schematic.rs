use super::*;

impl Workbench {
    pub(super) fn keyboard_canvas_key(
        &mut self,
        key: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let width = f32::from(self.viewport.size.width);
        let height = f32::from(self.viewport.size.height);
        if key.key.eq_ignore_ascii_case("f6") {
            if self.keyboard_cursor.take().is_none() {
                self.focus.focus(window);
                self.keyboard_cursor =
                    Some(self.editor.canvas.view.snap_world(width / 2., height / 2.));
            } else {
                self.editor.canvas_hover_leave();
            }
            cx.notify();
            return true;
        }
        let Some(cursor) = self
            .keyboard_cursor
            .filter(|_| self.focus.is_focused(window))
        else {
            return false;
        };
        let step = if key.modifiers.shift { 50 } else { 10 };
        let next = match key.key.as_str() {
            "left" => cursor.translate(-step, 0),
            "right" => cursor.translate(step, 0),
            "up" => cursor.translate(0, -step),
            "down" => cursor.translate(0, step),
            "enter" => {
                let (x, y) = self
                    .editor
                    .canvas
                    .view
                    .world_to_screen(cursor.x as f32, cursor.y as f32);
                self.editor
                    .canvas_mouse_press(x, y, MouseBtn::Primary as u8, key.modifiers.shift);
                self.editor.canvas_mouse_release(
                    x,
                    y,
                    MouseBtn::Primary as u8,
                    key.modifiers.shift,
                );
                cx.notify();
                return true;
            }
            "escape" => {
                self.keyboard_cursor = None;
                self.editor.canvas_hover_leave();
                return false;
            }
            _ => return false,
        };
        let (x, y) = self
            .editor
            .canvas
            .view
            .world_to_screen(next.x as f32, next.y as f32);
        if x < 40. || y < 24. || x >= width - 8. || y >= height - 8. {
            self.editor.focus_world_point(next.x, next.y);
        }
        let (x, y) = self
            .editor
            .canvas
            .view
            .world_to_screen(next.x as f32, next.y as f32);
        self.keyboard_cursor = Some(next);
        self.editor.canvas_mouse_move(x, y, false);
        cx.notify();
        true
    }

    pub(super) fn schematic(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let view = cx.entity();
        let border = cx.global::<Theme>().line;
        let scene = canvas(
            move |bounds, window, cx| {
                view.update(cx, |this, _| {
                    this.viewport = bounds;
                    this.editor
                        .canvas_set_viewport(bounds.size.width.into(), bounds.size.height.into());
                    if std::mem::take(&mut this.fit_on_layout) {
                        this.editor.canvas.fit_circuit_to_view(&this.editor.project);
                    }
                    let mut scene = this.editor.build_schematic_scene();
                    if let Some(cursor) = this.keyboard_cursor {
                        crate::render::paint_port_reticle(
                            &mut scene,
                            this.editor.canvas.view,
                            cursor,
                            this.editor.canvas.wire_anchor.is_some(),
                        );
                    }
                    let images = this
                        .raster_images
                        .update(std::mem::take(&mut scene.images), window);
                    (scene, images)
                })
            },
            move |bounds, (scene, images), window, cx| {
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    paint::paint_scene(&scene, &images, bounds, window, cx);
                    window.paint_quad(gpui::quad(
                        bounds,
                        px(0.),
                        gpui::rgba(0),
                        px(1.),
                        border,
                        gpui::BorderStyle::Solid,
                    ));
                });
            },
        )
        .size_full();
        let cursor = match self.editor.cursor_shape() {
            crate::CanvasCursor::Arrow => gpui::CursorStyle::Arrow,
            crate::CanvasCursor::Cross => gpui::CursorStyle::Crosshair,
            crate::CanvasCursor::PointingHand => gpui::CursorStyle::PointingHand,
            crate::CanvasCursor::ClosedHand => gpui::CursorStyle::ClosedHand,
            crate::CanvasCursor::IBeam => gpui::CursorStyle::IBeam,
        };
        let mut surface = div()
            .id("schematic")
            .relative()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .cursor(cursor)
            .child(scene)
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _, cx| {
                if this.pointer_button.is_some() || this.viewport.contains(&event.position) {
                    this.keyboard_cursor = None;
                    let (x, y) = this.local(event.position);
                    this.editor.canvas_mouse_move(x, y, event.modifiers.shift);
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|this, inside: &bool, _, cx| {
                if !inside && this.pointer_button.is_none() {
                    this.editor.canvas_hover_leave();
                    cx.notify();
                }
            }))
            .on_scroll_wheel(cx.listener(|this, event: &gpui::ScrollWheelEvent, _, cx| {
                let (x, y) = this.local(event.position);
                let delta = event.delta.pixel_delta(px(40.)).y;
                this.editor.canvas_wheel(x, y, delta.into());
                cx.notify();
            }));
        for (button, native) in [
            (MouseButton::Left, MouseBtn::Primary),
            (MouseButton::Right, MouseBtn::Secondary),
            (MouseButton::Middle, MouseBtn::Middle),
        ] {
            surface = surface.on_mouse_down(
                button,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    if this.pointer_button.is_none() && this.entry.is_none() {
                        this.focus.focus(window);
                        this.keyboard_cursor = None;
                        this.pointer_button = Some(native);
                        let (x, y) = this.local(event.position);
                        this.editor
                            .canvas_mouse_press(x, y, native as u8, event.modifiers.shift);
                        cx.notify();
                    }
                }),
            );
            let release = move |this: &mut Self,
                                event: &gpui::MouseUpEvent,
                                _: &mut Window,
                                cx: &mut Context<Self>| {
                if this.pointer_button == Some(native) {
                    this.pointer_button = None;
                    let (x, y) = this.local(event.position);
                    this.editor
                        .canvas_mouse_release(x, y, native as u8, event.modifiers.shift);
                    cx.notify();
                }
            };
            surface = surface
                .on_mouse_up(button, cx.listener(release))
                .on_mouse_up_out(button, cx.listener(release));
        }
        surface
    }
}
