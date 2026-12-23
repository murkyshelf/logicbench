use super::Workbench;
use gpui::{
    canvas, div, point, prelude::*, App, Bounds, ClipboardItem, Context, Div, ElementInputHandler,
    EntityInputHandler, FocusHandle, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, Point, Rgba, ShapedLine, TextRun, TextStyle, UTF16Selection, Window,
};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

const UNDO_LIMIT: usize = 64;

struct TextSnapshot {
    text: String,
    anchor: usize,
    cursor: usize,
}

struct Composition {
    text: String,
    marked: Range<usize>,
    selection: Range<usize>,
}

#[derive(Default)]
pub(super) struct TextSelection {
    anchor: usize,
    cursor: usize,
    undo: VecDeque<TextSnapshot>,
    redo: Vec<TextSnapshot>,
    last_typed: Option<Instant>,
    composition: Option<Composition>,
    scroll: gpui::ScrollHandle,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    style: Rc<RefCell<TextStyle>>,
    dragging: bool,
}

impl TextSelection {
    pub fn at_end(text: &str) -> Self {
        Self {
            anchor: text.len(),
            cursor: text.len(),
            ..Self::default()
        }
    }

    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    pub fn field(
        &self,
        text: &str,
        selection_color: Rgba,
        focus: &FocusHandle,
        focused: bool,
        placeholder: &str,
        cx: &Context<Workbench>,
    ) -> Div {
        let view = cx.entity();
        let paint_focus = focus.clone();
        let pointer_focus = focus.clone();
        let bounds_ref = self.bounds.clone();
        let style_ref = self.style.clone();
        let line = div()
            .id("text-field-line")
            .track_scroll(&self.scroll)
            .overflow_x_scroll()
            .min_w_0()
            .w_full()
            .flex()
            .items_center();
        let plain = |part: &str| div().flex_shrink_0().child(part.to_owned());
        let caret = || plain("▏");
        let content = if !focused {
            line.child(plain(if text.is_empty() { placeholder } else { text }))
        } else if let Some(composition) = &self.composition {
            let text = &composition.text;
            let marked = &composition.marked;
            let selection = &composition.selection;
            self.scroll.scroll_to_item(3);
            line.child(plain(&text[..marked.start]))
                .child(plain(&text[marked.start..selection.start]).underline())
                .child(
                    plain(&text[selection.clone()])
                        .underline()
                        .bg(selection_color),
                )
                .child(caret())
                .child(plain(&text[selection.end..marked.end]).underline())
                .child(plain(&text[marked.end..]))
        } else {
            let range = self.range();
            let selected = plain(&text[range.clone()]).bg(selection_color);
            let line = line.child(plain(&text[..range.start]));
            if self.cursor < self.anchor {
                self.scroll.scroll_to_item(1);
                line.child(caret()).child(selected)
            } else {
                self.scroll.scroll_to_item(2);
                line.child(selected).child(caret())
            }
            .child(plain(&text[range.end..]))
        };
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .child(content)
            .cursor(gpui::CursorStyle::IBeam)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        bounds_ref.set(bounds);
                        *style_ref.borrow_mut() = window.text_style();
                        window.handle_input(
                            &paint_focus,
                            ElementInputHandler::new(bounds, view),
                            cx,
                        );
                    },
                )
                .absolute()
                .inset_0(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    pointer_focus.focus(window);
                    if let Some((text, selection)) = this.input_field_mut(window) {
                        selection.cancel_composition();
                        selection.end_typing();
                        selection.dragging = true;
                        selection.cursor = selection.index_at(text, event.position.x, window);
                        if !event.modifiers.shift {
                            selection.anchor = selection.cursor;
                        }
                        cx.notify();
                        cx.stop_propagation();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if let Some((text, selection)) = this.input_field_mut(window) {
                    if event.pressed_button == Some(MouseButton::Left) && selection.dragging {
                        selection.cursor = selection.index_at(text, event.position.x, window);
                        cx.notify();
                    } else {
                        selection.dragging = false;
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, window, _| {
                    if let Some((_, selection)) = this.input_field_mut(window) {
                        selection.dragging = false;
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, window, _| {
                    if let Some((_, selection)) = this.input_field_mut(window) {
                        selection.dragging = false;
                    }
                }),
            )
    }

    fn index_at(&self, text: &str, x: Pixels, window: &Window) -> usize {
        let line = shape_text(text, &self.style.borrow(), window);
        let relative_x = x - self.bounds.get().left() - self.scroll.offset().x;
        let index = line.closest_index_for_x(relative_x);
        text.grapheme_indices(true)
            .find(|(boundary, _)| *boundary >= index)
            .map_or(text.len(), |(boundary, _)| boundary)
    }

    pub fn edit(&mut self, text: &mut String, key: &Keystroke, cx: &App) {
        let shortcut = key.modifiers.control || key.modifiers.platform;
        if self.is_composing() {
            return;
        }
        let range = self.range();
        match key.key.as_str() {
            "a" if shortcut => {
                self.end_typing();
                self.anchor = 0;
                self.cursor = text.len();
            }
            "z" if shortcut && !key.modifiers.shift => self.undo(text),
            "z" | "y" if shortcut => self.redo(text),
            "c" | "x" if shortcut => {
                self.end_typing();
                if !range.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        text[range.clone()].to_owned(),
                    ));
                    if key.key == "x" {
                        self.replace(text, range, "");
                    }
                }
            }
            "v" if shortcut => {
                self.end_typing();
                if let Some(value) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    let value: String = value.chars().filter(|ch| !ch.is_control()).collect();
                    self.replace(text, range, &value);
                }
            }
            "left" | "right" | "home" | "end" => {
                self.end_typing();
                let extend = key.modifiers.shift;
                self.cursor = match key.key.as_str() {
                    "home" => 0,
                    "end" => text.len(),
                    "left" if !extend && !range.is_empty() => range.start,
                    "right" if !extend && !range.is_empty() => range.end,
                    "left" => self.previous_boundary(text, shortcut),
                    _ => self.next_boundary(text, shortcut),
                };
                if !extend {
                    self.anchor = self.cursor;
                }
            }
            "backspace" | "delete" => {
                let range = if !range.is_empty() {
                    range
                } else if key.key == "backspace" {
                    self.previous_boundary(text, shortcut)..self.cursor
                } else {
                    self.cursor..self.next_boundary(text, shortcut)
                };
                self.replace(text, range, "");
            }
            _ => {}
        }
    }

    pub fn clear(&mut self, text: &mut String) {
        self.cancel_composition();
        self.replace(text, 0..text.len(), "");
    }

    pub fn end_typing(&mut self) {
        self.last_typed = None;
    }

    pub fn is_composing(&self) -> bool {
        self.composition.is_some()
    }

    pub fn cancel_composition(&mut self) -> bool {
        self.composition.take().is_some()
    }

    fn display_text<'a>(&'a self, text: &'a str) -> &'a str {
        self.composition
            .as_ref()
            .map_or(text, |composition| &composition.text)
    }

    fn mark(
        &mut self,
        text: &str,
        range: Option<Range<usize>>,
        value: &str,
        selection: Option<Range<usize>>,
    ) {
        self.end_typing();
        if value.is_empty() {
            self.cancel_composition();
            return;
        }
        let (mut display, marked) = match self.composition.take() {
            Some(composition) => (composition.text, composition.marked),
            None => (text.to_owned(), self.range()),
        };
        let range = range.map_or(marked, |range| utf16_range(&display, range));
        let start = range.start;
        display.replace_range(range, value);
        let selection =
            selection.map_or(value.len()..value.len(), |range| utf16_range(value, range));
        self.composition = Some(Composition {
            text: display,
            marked: start..start + value.len(),
            selection: start + selection.start..start + selection.end,
        });
    }

    fn input(&mut self, text: &mut String, range: Option<Range<usize>>, value: &str) {
        let value: String = value.chars().filter(|ch| !ch.is_control()).collect();
        if let Some(mut composition) = self.composition.take() {
            let range = range.map_or_else(
                || composition.marked.clone(),
                |range| utf16_range(&composition.text, range),
            );
            // GPUI clears cancelled Linux preedit by deleting its marked range.
            if value.is_empty() && range == composition.marked {
                return;
            }
            let caret = range.start + value.len();
            composition.text.replace_range(range, &value);
            self.replace(text, 0..text.len(), &composition.text);
            self.collapse_at(text, caret);
        } else if let Some(range) = range {
            self.replace(text, utf16_range(text, range), &value);
        } else if !value.is_empty() {
            let continues = self
                .last_typed
                .is_some_and(|last| last.elapsed() < Duration::from_millis(750));
            let changed = self.replace_text(text, self.range(), &value, continues);
            self.last_typed = changed.then(Instant::now);
        }
    }

    fn previous_boundary(&self, text: &str, word: bool) -> usize {
        let prefix = &text[..self.cursor];
        if word {
            prefix
                .unicode_word_indices()
                .next_back()
                .map_or(0, |(i, _)| i)
        } else {
            prefix
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        }
    }

    fn next_boundary(&self, text: &str, word: bool) -> usize {
        let suffix = &text[self.cursor..];
        self.cursor
            + if word {
                suffix
                    .unicode_word_indices()
                    .next()
                    .map_or(suffix.len(), |(i, word)| i + word.len())
            } else {
                suffix.graphemes(true).next().map_or(0, str::len)
            }
    }

    fn replace(&mut self, text: &mut String, range: Range<usize>, value: &str) {
        self.end_typing();
        self.replace_text(text, range, value, false);
    }

    fn replace_text(
        &mut self,
        text: &mut String,
        range: Range<usize>,
        value: &str,
        continues_typing: bool,
    ) -> bool {
        let start = range.start;
        let changed = &text[range.clone()] != value;
        if changed {
            if !continues_typing || self.undo.is_empty() {
                if self.undo.len() == UNDO_LIMIT {
                    self.undo.pop_front();
                }
                self.undo.push_back(TextSnapshot {
                    text: text.clone(),
                    anchor: self.anchor,
                    cursor: self.cursor,
                });
            }
            self.redo.clear();
            text.replace_range(range, value);
        }
        self.collapse_at(text, start + value.len());
        changed
    }

    fn collapse_at(&mut self, text: &str, cursor: usize) {
        self.cursor = text
            .grapheme_indices(true)
            .find(|(index, _)| *index >= cursor)
            .map_or(text.len(), |(index, _)| index);
        self.anchor = self.cursor;
    }

    fn swap_snapshot(&mut self, text: &mut String, mut snapshot: TextSnapshot) -> TextSnapshot {
        std::mem::swap(text, &mut snapshot.text);
        std::mem::swap(&mut self.anchor, &mut snapshot.anchor);
        std::mem::swap(&mut self.cursor, &mut snapshot.cursor);
        snapshot
    }

    fn undo(&mut self, text: &mut String) {
        self.end_typing();
        if let Some(snapshot) = self.undo.pop_back() {
            let current = self.swap_snapshot(text, snapshot);
            self.redo.push(current);
        }
    }

    fn redo(&mut self, text: &mut String) {
        self.end_typing();
        if let Some(snapshot) = self.redo.pop() {
            let current = self.swap_snapshot(text, snapshot);
            self.undo.push_back(current);
        }
    }
}

fn utf16_offset(text: &str, index: usize) -> usize {
    text[..index].encode_utf16().count()
}

fn shape_text(text: &str, style: &TextStyle, window: &Window) -> ShapedLine {
    window.text_system().shape_line(
        text.to_owned().into(),
        style.font_size.to_pixels(window.rem_size()),
        &[TextRun {
            len: text.len(),
            font: style.font(),
            color: style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        }],
        None,
    )
}

fn utf16_range(text: &str, range: Range<usize>) -> Range<usize> {
    let byte_offset = |offset| {
        let mut units = 0;
        for (index, ch) in text.char_indices() {
            units += ch.len_utf16();
            if units > offset {
                return index;
            }
        }
        text.len()
    };
    byte_offset(range.start)..byte_offset(range.end.max(range.start))
}

impl Workbench {
    fn entry_accepts_input(&self, window: &Window) -> bool {
        self.confirm_discard.is_none()
            && self.overlay_focus.is_focused(window)
            && self
                .entry
                .as_ref()
                .is_some_and(|entry| entry.options.is_empty())
    }

    fn input_field(&self, window: &Window) -> Option<(&str, &TextSelection)> {
        if self.entry_accepts_input(window) {
            self.entry
                .as_ref()
                .map(|entry| (entry.text.as_str(), &entry.selection))
        } else if self.filter_focus.is_focused(window) {
            Some((&self.editor.explorer_filter, &self.filter_selection))
        } else {
            None
        }
    }

    fn input_field_mut(&mut self, window: &Window) -> Option<(&mut String, &mut TextSelection)> {
        if self.entry_accepts_input(window) {
            self.entry
                .as_mut()
                .map(|entry| (&mut entry.text, &mut entry.selection))
        } else if self.filter_focus.is_focused(window) {
            Some((&mut self.editor.explorer_filter, &mut self.filter_selection))
        } else {
            None
        }
    }
}

impl EntityInputHandler for Workbench {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let (text, selection) = self.input_field(window)?;
        let text = selection.display_text(text);
        let range = utf16_range(text, range);
        *adjusted = Some(utf16_offset(text, range.start)..utf16_offset(text, range.end));
        Some(text[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let (text, selection) = self.input_field(window)?;
        let range = selection.composition.as_ref().map_or_else(
            || selection.range(),
            |composition| composition.selection.clone(),
        );
        let text = selection.display_text(text);
        Some(UTF16Selection {
            range: utf16_offset(text, range.start)..utf16_offset(text, range.end),
            reversed: !selection.is_composing() && selection.cursor < selection.anchor,
        })
    }

    fn marked_text_range(
        &self,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        let (_, selection) = self.input_field(window)?;
        let composition = selection.composition.as_ref()?;
        Some(
            utf16_offset(&composition.text, composition.marked.start)
                ..utf16_offset(&composition.text, composition.marked.end),
        )
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, selection)) = self.input_field_mut(window) {
            selection.cancel_composition();
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((text, selection)) = self.input_field_mut(window) {
            selection.input(text, range, value);
            cx.notify();
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        value: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((text, selection)) = self.input_field_mut(window) {
            selection.mark(text, range, value, selected);
            cx.notify();
        }
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (text, selection) = self.input_field(window)?;
        let text = selection.display_text(text);
        let range = utf16_range(text, range);
        let line = shape_text(text, &selection.style.borrow(), window);
        let origin = bounds.left() + selection.scroll.offset().x;
        let left = (origin + line.x_for_index(range.start)).clamp(bounds.left(), bounds.right());
        let right = (origin + line.x_for_index(range.end)).clamp(bounds.left(), bounds.right());
        Some(Bounds::from_corners(
            point(left.min(right), bounds.top()),
            point(left.max(right), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let (text, selection) = self.input_field(window)?;
        selection.bounds.get().localize(&point)?;
        let text = selection.display_text(text);
        Some(utf16_offset(
            text,
            selection.index_at(text, point.x, window),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{utf16_range, TextSelection};

    #[test]
    fn boundaries_preserve_combining_characters_and_emoji() {
        let text = "cafe\u{301} 👍🏽 東京";
        let at_start = TextSelection::default();
        assert_eq!(&text[..at_start.next_boundary(text, true)], "cafe\u{301}");
        let after_emoji = TextSelection::at_end("cafe\u{301} 👍🏽");
        assert_eq!(
            &text[after_emoji.previous_boundary(text, false)..after_emoji.cursor],
            "👍🏽"
        );
        let before_emoji = TextSelection::at_end("cafe\u{301} ");
        assert_eq!(
            &text[before_emoji.cursor..before_emoji.next_boundary(text, false)],
            "👍🏽"
        );
        assert_eq!(before_emoji.previous_boundary(text, true), 0);
    }

    #[test]
    fn undo_restores_selection_and_new_edits_clear_redo() {
        let mut text = String::from("AND Gate");
        let mut selection = TextSelection::at_end(&text);
        selection.cursor = 4;
        selection.replace(&mut text, selection.range(), "gate");
        assert_eq!(text, "AND gate");
        selection.undo(&mut text);
        assert_eq!(text, "AND Gate");
        assert_eq!((selection.anchor, selection.cursor), (8, 4));
        selection.redo(&mut text);
        assert_eq!(text, "AND gate");
        selection.undo(&mut text);
        selection.clear(&mut text);
        selection.redo(&mut text);
        assert!(text.is_empty());
        selection.undo(&mut text);
        assert_eq!(text, "AND Gate");
    }

    #[test]
    fn uninterrupted_typing_undoes_as_one_edit() {
        let mut text = String::from("bad Gate");
        let mut selection = TextSelection {
            cursor: 3,
            ..Default::default()
        };
        selection.replace_text(&mut text, selection.range(), "A", false);
        selection.replace_text(&mut text, selection.range(), "N", true);
        selection.replace_text(&mut text, selection.range(), "D", true);
        assert_eq!(text, "AND Gate");
        selection.undo(&mut text);
        assert_eq!(text, "bad Gate");
        assert_eq!(selection.range(), 0..3);
    }

    #[test]
    fn ime_preview_is_cancelled_or_committed_as_one_edit() {
        let mut text = String::from("🧪 old label");
        let start = "🧪 ".len();
        let mut selection = TextSelection {
            anchor: start,
            cursor: start + 3,
            ..Default::default()
        };
        selection.mark(&text, None, "你", None);
        selection.mark(&text, None, "你好", Some(1..2));
        assert_eq!(text, "🧪 old label");
        assert_eq!(selection.display_text(&text), "🧪 你好 label");
        let marked_utf16 = 3..5;
        assert_eq!(
            &selection.display_text(&text)
                [utf16_range(selection.display_text(&text), marked_utf16.clone())],
            "你好",
        );
        selection.input(&mut text, Some(marked_utf16), "");
        assert_eq!(text, "🧪 old label");
        assert_eq!(selection.range(), start..start + 3);
        assert!(selection.undo.is_empty());

        selection.mark(&text, None, "你", None);
        selection.input(&mut text, None, "你好");
        assert_eq!(text, "🧪 你好 label");
        assert_eq!(selection.cursor, start + "你好".len());
        selection.undo(&mut text);
        assert_eq!(text, "🧪 old label");
        assert_eq!(selection.range(), start..start + 3);
    }
}
