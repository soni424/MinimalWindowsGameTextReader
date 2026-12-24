//! The controls of the app.
use super::{canvas::{Color, R}, edit::Editor, id, key, text::{Family, Flow, Font}, Cursor, Id, Item, Node, Role, Ui};
use std::hash::Hash;

/// Symbols from the icon font of Windows.
pub mod icon {
    pub const PLAY: &str = "\u{F5B0}";
    pub const PAUSE: &str = "\u{F8AE}";
    pub const STOP: &str = "\u{EE95}";
    pub const PREVIOUS: &str = "\u{F8AC}";
    pub const NEXT: &str = "\u{F8AD}";
    pub const AGAIN: &str = "\u{E72C}";
    pub const BOX: &str = "\u{F407}";
    pub const SNIP: &str = "\u{E7A8}";
    pub const EYE: &str = "\u{E7B3}";
    pub const COPY: &str = "\u{E8C8}";
    pub const CUT: &str = "\u{E8C6}";
    pub const PASTE: &str = "\u{E77F}";
    pub const DELETE: &str = "\u{E74D}";
    pub const EDIT: &str = "\u{E70F}";
    pub const ADD: &str = "\u{E710}";
    pub const MORE: &str = "\u{E712}";
    pub const CHECK: &str = "\u{E73E}";
    pub const CLOSE: &str = "\u{E711}";
    pub const DOWN: &str = "\u{E70D}";
    pub const SEARCH: &str = "\u{E721}";
    pub const SOUND: &str = "\u{E767}";
    pub const SUN: &str = "\u{E706}";
    pub const MOON: &str = "\u{E708}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const TEXT: &str = "\u{E8D2}";
    pub const SPELL: &str = "\u{F87B}";
    pub const COMPACT: &str = "\u{EE49}";
    pub const EXPAND: &str = "\u{EE47}";
    pub const GAME: &str = "\u{E7FC}";
    pub const WARNING: &str = "\u{E7BA}";
    pub const INFO: &str = "\u{E946}";
    pub const FOLDER: &str = "\u{E8B7}";
    pub const UNDO: &str = "\u{E7A7}";
    pub const REDO: &str = "\u{E7A6}";
    pub const LOCK: &str = "\u{E72E}";
    pub const KEYBOARD: &str = "\u{E765}";
    pub const PICTURE: &str = "\u{E8B9}";
    pub const SELECT_ALL: &str = "\u{E8B3}";
    pub const MINIMIZE: &str = "\u{E921}";
    pub const MAXIMIZE: &str = "\u{E922}";
    pub const RESTORE: &str = "\u{E923}";
    pub const CLOSE_WINDOW: &str = "\u{E8BB}";
    pub const REPLACE: &str = "\u{E8AB}";
}

pub const BODY: Font = Font::ui(14);
pub const STRONG: Font = Font::ui(14).bold();
pub const SMALL: Font = Font::ui(12);
pub const TITLE: Font = Font::ui(16).bold();
pub const CONTROL: f32 = 34.0;
pub const RADIUS: f32 = 7.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The main action of a view.
    Main,
    Normal,
    /// No frame until the mouse is over it.
    Quiet,
    Danger,
}
pub struct Button<'a> {
    pub icon: &'a str,
    pub label: &'a str,
    pub tip: &'a str,
    /// Shown at the right side, for example a shortcut.
    pub hint: &'a str,
    pub look: Look,
    pub enabled: bool,
    /// For icon-only buttons: what screen readers say.
    pub name: &'a str,
    pub on: bool,
}
impl<'a> Button<'a> {
    pub fn new(icon: &'a str, label: &'a str) -> Button<'a> {
        Button { icon, label, tip: "", hint: "", look: Look::Normal, enabled: true, name: label, on: false }
    }
    /// A button that shows only a symbol.
    pub fn symbol(icon: &'a str, name: &'a str) -> Button<'a> {
        Button { tip: name, name, look: Look::Quiet, ..Button::new(icon, "") }
    }
    pub fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }
    pub fn tip(mut self, tip: &'a str) -> Self {
        self.tip = tip;
        self
    }
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = hint;
        self
    }
    pub fn when(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    /// The width this button needs.
    pub fn width(&self, ui: &Ui) -> f32 {
        let label = if self.label.is_empty() { 0.0 } else { ui.fonts.width(self.label, STRONG) };
        let icon = if self.icon.is_empty() { 0.0 } else { 16.0 };
        let hint = if self.hint.is_empty() { 0.0 } else { ui.fonts.width(self.hint, SMALL) + 12.0 };
        (label + icon + hint + if label > 0.0 && icon > 0.0 { 8.0 } else { 0.0 } + if label > 0.0 { 28.0 } else { 18.0 }).ceil()
    }
    pub fn show(self, ui: &mut Ui, key: impl Hash, area: &R) -> bool {
        let id = id(key);
        let t = ui.touch(id, area, self.enabled, Cursor::Hand);
        let theme = ui.theme;
        let warm = ui.glide(id, if t.held { 2.0 } else if t.over { 1.0 } else { 0.0 });
        let lift = |c: Color, by: f32| c.mix(if theme.dark { Color::new(0xFFFFFF) } else { Color::new(0) }, by * warm);
        let (fill, ink) = match self.look {
            Look::Main => (Some(lift(theme.accent, 0.07)), theme.on_accent),
            Look::Danger => (Some(lift(theme.raised, 0.05)), theme.bad),
            Look::Normal => (Some(lift(theme.raised, 0.05)), theme.text),
            Look::Quiet if self.on => (Some(theme.accent.fade(0.18)), theme.text),
            Look::Quiet => ((warm > 0.0).then(|| theme.text.fade(0.07 * warm)), theme.text),
        };
        let dim = if self.enabled { 1.0 } else { 0.38 };
        if let Some(fill) = fill {
            ui.canvas.round(area, RADIUS, if self.enabled { fill } else if self.look == Look::Main { theme.raised } else { fill.fade(0.55) });
        }
        let ink = if self.enabled { ink } else { theme.muted };
        let mut inner = area.pad(if self.label.is_empty() { 0.0 } else { 13.0 }, 0.0);
        let fonts = ui.fonts.clone();
        if self.label.is_empty() {
            ui.icon(self.icon, 16, area, ink.fade(dim));
        } else {
            // The label matters more than the hint when there is no room for both.
            let needed = fonts.width(self.label, STRONG) + fonts.width(self.hint, SMALL) + if self.icon.is_empty() { 8.0 } else { 32.0 };
            if !self.hint.is_empty() && needed <= inner.w {
                let hint = inner.take_right(fonts.width(self.hint, SMALL), 8.0);
                ui.canvas.text(&fonts, self.hint, SMALL, &hint, 1.0, ink.fade(dim * 0.75));
            } else {
                // Without a hint the content sits in the middle.
                let content = fonts.width(self.label, STRONG) + if self.icon.is_empty() { 0.0 } else { 24.0 };
                let spare = ((inner.w - content) / 2.0).max(0.0);
                inner = R::new(inner.x + spare, inner.y, inner.w - spare, inner.h);
            }
            if !self.icon.is_empty() {
                let place = inner.take_left(16.0, 8.0);
                ui.icon(self.icon, 16, &place, ink.fade(dim));
            }
            ui.canvas.text(&fonts, self.label, STRONG, &inner, 0.0, ink.fade(dim));
        }
        if ui.shows_focus(t.focused) {
            ui.focus_ring(area, RADIUS);
        }
        ui.tip(id, area, self.tip);
        // A button that shows only a symbol is named by its explanation.
        let name = if self.name.is_empty() { self.tip } else { self.name };
        ui.describe(Node { id, role: Role::Button, name: name.into(), value: None, area: *area, enabled: self.enabled, focusable: true, on: self.on.then_some(true), number: None });
        t.clicked && self.enabled
    }
}

impl Ui<'_, '_> {
    pub fn label(&mut self, text: &str, font: Font, area: &R, align: f32, color: Color) -> f32 {
        let fonts = self.fonts.clone();
        let w = self.canvas.text(&fonts, text, font, area, align, color);
        if !text.is_empty() && font.family != Family::Icon {
            self.describe(Node { id: id((text, area.x as i32, area.y as i32)), role: Role::Label, name: text.into(), value: None, area: *area, enabled: true, focusable: false, on: None, number: None });
        }
        w
    }
    pub fn icon(&mut self, symbol: &str, size: u16, area: &R, color: Color) {
        if symbol == icon::STOP {
            // The icon font of Windows 10 lacks this one.
            let side = f32::from(size) * 0.72;
            return self.canvas.round(&area.center(side, side), side * 0.17, color);
        }
        let fonts = self.fonts.clone();
        self.canvas.text(&fonts, symbol, Font::icon(size), area, 0.5, color);
    }
    /// Wrapped text at the top of `area`; the space it used is cut off.
    pub fn note(&mut self, text: &str, font: Font, area: &mut R, gap: f32, color: Color) {
        let fonts = self.fonts.clone();
        let h = self.canvas.paragraph(&fonts, text, font, area, color).ceil();
        let place = area.take_top(h, gap);
        self.describe(Node { id: id((text, place.x as i32, place.y as i32)), role: Role::Label, name: text.into(), value: None, area: place, enabled: true, focusable: false, on: None, number: None });
    }
    /// Like `note`, with some parts (as byte ranges) in other colours.
    pub fn marked_note(&mut self, text: &str, font: Font, area: &mut R, gap: f32, color: Color, marks: &[(std::ops::Range<usize>, Color)]) {
        let (fonts, theme) = (self.fonts.clone(), self.theme);
        let units: Vec<u16> = text.encode_utf16().collect();
        let layout = fonts.layout(&units, font, area.w, Flow::Wrap);
        let place = area.take_top(layout.size().1.ceil(), gap);
        for (range, ink) in marks {
            let Some(before) = text.get(..range.start) else { continue };
            let start = before.encode_utf16().count() as u32;
            let part = start..start + text.get(range.clone()).map_or(0, |t| t.encode_utf16().count() as u32);
            layout.set_color(&part, *ink);
            for a in layout.areas(&part) {
                self.canvas.round(&R::new(place.x + a.x - 1.5, place.y + a.y, a.w + 3.0, a.h), 3.0, ink.fade(if theme.dark { 0.16 } else { 0.12 }));
            }
        }
        self.canvas.draw(&fonts, &layout, place.x, place.y, color, false);
        self.describe(Node { id: id((text, place.x as i32, place.y as i32)), role: Role::Label, name: text.into(), value: None, area: place, enabled: true, focusable: false, on: None, number: None });
    }
    pub fn note_height(&self, text: &str, font: Font, width: f32) -> f32 {
        self.fonts.label(text, font, width, Flow::Wrap).size().1.ceil()
    }
    pub fn card(&mut self, area: &R) {
        let theme = self.theme;
        self.canvas.round(area, 10.0, theme.card);
        self.canvas.outline(area, 10.0, 1.0, theme.line);
    }
    pub fn heading(&mut self, text: &str, area: &R) {
        let (fonts, color) = (self.fonts.clone(), self.theme.text);
        self.canvas.text(&fonts, text, TITLE, area, 0.0, color);
        self.describe(Node { id: id(("heading", text)), role: Role::Heading, name: text.into(), value: None, area: *area, enabled: true, focusable: false, on: None, number: None });
    }

    /// An on/off switch with its label. Returns true when it was flipped.
    pub fn switch(&mut self, key: impl Hash, label: &str, on: bool, area: &R) -> bool {
        let (fonts, color) = (self.fonts.clone(), self.theme.text);
        let mut inner = *area;
        inner.take_right(40.0, 12.0);
        self.canvas.text(&fonts, label, BODY, &inner, 0.0, color);
        self.toggle(key, label, on, area)
    }
    /// A switch whose meaning is clear from what is beside it. `name` is for screen readers.
    pub fn toggle(&mut self, key: impl Hash, name: &str, on: bool, area: &R) -> bool {
        let id = id(key);
        let t = self.touch(id, area, true, Cursor::Hand);
        let theme = self.theme;
        let part = self.glide(id, if on { 1.0 } else { 0.0 });
        let place = area.clone().take_right(40.0, 0.0).center(40.0, 22.0);
        let track = theme.raised.mix(theme.accent, part);
        self.canvas.round(&place, 11.0, track);
        if part < 1.0 {
            self.canvas.outline(&place, 11.0, 1.0, theme.muted.fade(0.7 * (1.0 - part)));
        }
        let knob = theme.muted.mix(theme.on_accent, part);
        self.canvas.circle(place.x + 11.0 + 18.0 * part, place.y + 11.0, if t.over { 8.0 } else { 7.0 }, knob);
        if self.shows_focus(t.focused) {
            self.focus_ring(&place, 11.0);
        }
        self.describe(Node { id, role: Role::Switch, name: name.into(), value: None, area: *area, enabled: true, focusable: true, on: Some(on), number: None });
        t.clicked
    }

    /// A row of exclusive choices. Returns the new choice.
    pub fn choices(&mut self, key: impl Hash, name: &str, labels: &[&str], chosen: usize, area: &R) -> Option<usize> {
        let group = id(key);
        let theme = self.theme;
        self.canvas.round(area, RADIUS + 1.0, theme.raised);
        let inner = area.inset(3.0);
        let width = inner.w / labels.len() as f32;
        let slide = self.glide(group, chosen as f32);
        let marker = R::new(inner.x + slide * width, inner.y, width, inner.h);
        self.canvas.round(&marker, RADIUS - 1.0, if theme.dark { theme.raised.mix(theme.text, 0.16) } else { theme.card });
        let mut result = None;
        for (i, label) in labels.iter().enumerate() {
            let place = R::new(inner.x + i as f32 * width, inner.y, width, inner.h);
            let own = group.wrapping_add(i as u64 + 1) | 1 << 63;
            // Only the chosen one is reached with Tab; the arrow keys move between them.
            let t = if i == chosen {
                self.touch(own, &place, true, Cursor::Hand)
            } else {
                let keep = self.memory.next_order.len();
                let t = self.touch(own, &place, true, Cursor::Hand);
                self.memory.next_order.truncate(keep);
                t
            };
            if t.clicked && i != chosen {
                result = Some(i);
            }
            if i == chosen && t.focused {
                let step = i32::from(self.key(key::RIGHT)) - i32::from(self.key(key::LEFT));
                if step != 0 {
                    let to = (i as i32 + step).rem_euclid(labels.len() as i32) as usize;
                    result = Some(to);
                    self.memory.focus = Some(group.wrapping_add(to as u64 + 1) | 1 << 63);
                }
            }
            let fonts = self.fonts.clone();
            let color = if i == chosen || t.over { theme.text } else { theme.muted };
            self.canvas.text(&fonts, label, if i == chosen { STRONG } else { BODY }, &place, 0.5, color);
            if self.shows_focus(t.focused) {
                self.focus_ring(&place, RADIUS - 1.0);
            }
            self.describe(Node { id: own, role: Role::Radio, name: format!("{name}: {label}"), value: None, area: place, enabled: true, focusable: true, on: Some(i == chosen), number: None });
        }
        result
    }

    /// A value on a line. Returns the new value while it is moved.
    pub fn slider(&mut self, key: impl Hash, name: &str, value: f64, range: (f64, f64), step: f64, area: &R) -> Option<f64> {
        let id = id(key);
        let t = self.touch(id, area, true, Cursor::Hand);
        let theme = self.theme;
        let (low, high) = range;
        let line = R::new(area.x + 8.0, area.y + area.h / 2.0 - 2.0, area.w - 16.0, 4.0);
        let snap = |v: f64| ((v / step).round() * step).clamp(low, high);
        let mut new = value;
        if t.held {
            if let Some((x, _)) = self.input.mouse {
                new = snap(low + f64::from(((x - line.x) / line.w).clamp(0.0, 1.0)) * (high - low));
            }
        }
        if t.focused {
            for (code, by) in [(key::LEFT, -1.0), (key::DOWN, -1.0), (key::RIGHT, 1.0), (key::UP, 1.0), (key::PAGE_DOWN, -5.0), (key::PAGE_UP, 5.0)] {
                if self.key(code) {
                    new = snap(new + by * step);
                }
            }
            if self.key(key::HOME) {
                new = low;
            }
            if self.key(key::END) {
                new = high;
            }
        }
        match self.input.set.take_if(|s| s.0 == id).map(|s| s.1) {
            Some(super::Value::Number(v)) => new = snap(v),
            Some(super::Value::Step(by)) => new = snap(new + by * step),
            _ => {}
        }
        let part = ((new - low) / (high - low)) as f32;
        self.canvas.round(&line, 2.0, theme.text.fade(0.2));
        self.canvas.round(&R::new(line.x, line.y, line.w * part, line.h), 2.0, theme.accent);
        let size = self.glide(id, if t.held { 9.0 } else if t.over { 8.5 } else { 7.5 });
        let knob = (line.x + line.w * part, line.y + 2.0);
        self.canvas.circle(knob.0, knob.1, size + 1.0, theme.card);
        self.canvas.circle(knob.0, knob.1, size, theme.accent);
        if self.shows_focus(t.focused) {
            self.focus_ring(&R::new(knob.0 - 9.0, knob.1 - 9.0, 18.0, 18.0), 9.0);
        }
        self.describe(Node { id, role: Role::Slider, name: name.into(), value: None, area: *area, enabled: true, focusable: true, on: None, number: Some((new, low, high)) });
        let changed = (new - value).abs() > 1e-9;
        self.again |= changed;
        changed.then_some(new)
    }

    /// A field that opens a list. Returns the new choice.
    pub fn dropdown(&mut self, key: impl Hash, name: &str, shown: &str, area: &R, items: impl FnOnce() -> Vec<Item>) -> Option<usize> {
        let id = id(key);
        let t = self.touch(id, area, true, Cursor::Hand);
        let theme = self.theme;
        let open = self.menu_is_open(id);
        let warm = self.glide(id, if t.over || open { 1.0 } else { 0.0 });
        self.canvas.round(area, RADIUS, theme.raised.mix(theme.text, 0.05 * warm));
        let mut inner = area.pad(12.0, 0.0);
        let arrow = inner.take_right(14.0, 8.0);
        self.icon(icon::DOWN, 10, &arrow, theme.muted);
        let fonts = self.fonts.clone();
        self.canvas.text(&fonts, shown, BODY, &inner, 0.0, theme.text);
        if self.shows_focus(t.focused) {
            self.focus_ring(area, RADIUS);
        }
        self.describe(Node { id, role: Role::ComboBox, name: name.into(), value: Some(shown.into()), area: *area, enabled: true, focusable: true, on: Some(open), number: None });
        if t.clicked || t.focused && !open && (self.key(key::DOWN) || self.key(key::UP)) {
            if open {
                self.memory.popup = None;
            } else {
                self.open_menu(id, *area, items(), true);
            }
        }
        self.picked(id)
    }

    /// A one-line text field. Returns true when its text changed.
    pub fn field(&mut self, key: impl Hash, name: &str, placeholder: &str, text: &mut String, area: &R) -> bool {
        let id = id(key);
        let theme = self.theme;
        let mut editor = self.memory.fields.remove(&id).unwrap_or_else(|| Editor::single(BODY));
        if editor.text() != *text {
            editor.set_text(text);
            editor.select_all();
        }
        let focused = self.has_focus(id);
        self.canvas.round(area, RADIUS, if theme.dark { theme.back } else { theme.card });
        self.canvas.outline(area, RADIUS, if focused { 1.5 } else { 1.0 }, if focused { theme.accent } else { theme.line.mix(theme.muted, 0.35) });
        let inner = area.pad(10.0, 0.0);
        if text.is_empty() {
            let fonts = self.fonts.clone();
            self.canvas.text(&fonts, placeholder, BODY, &inner, 0.0, theme.muted.fade(0.8));
        }
        let events = editor.show(self, id, name, &inner, None);
        if events.changed {
            *text = editor.text();
            self.again = true;
        }
        self.memory.fields.insert(id, editor);
        events.changed
    }

    /// Scrolls content that is taller than its place. `draw` gets the place shifted upwards and returns the height used.
    pub fn scroll_area(&mut self, key: impl Hash, area: &R, draw: impl FnOnce(&mut Self, R) -> f32) {
        let id = id(key);
        let offset = self.memory.scrolls.entry(id).or_default().now;
        let old = self.canvas.clip(area);
        let height = draw(self, R::new(area.x, area.y - offset, area.w, 1e5));
        self.canvas.unclip(old);
        self.scroll_bar(id, area, height);
    }
    /// Handles the wheel and the bar at the right side. Returns the current offset.
    pub fn scroll_bar(&mut self, id: Id, area: &R, height: f32) -> f32 {
        let limit = (height - area.h).max(0.0);
        let mut s = self.memory.scrolls.remove(&id).unwrap_or_default();
        let before = s.now;
        if self.over(area) && self.input.wheel != 0.0 && !self.input.ctrl {
            s.goal += self.input.wheel * 40.0;
            self.input.wheel = 0.0;
        }
        if limit > 0.0 {
            let lane = R::new(area.right() - 10.0, area.y, 10.0, area.h);
            let size = (area.h * area.h / height).max(28.0);
            let travel = area.h - size;
            let bar = R::new(lane.x + 2.0, area.y + travel * (s.now / limit).clamp(0.0, 1.0), 6.0, size);
            let own = id.wrapping_mul(31) | 1 << 63;
            let keep = self.memory.next_order.len();
            let focus = self.memory.focus;
            let t = self.touch(own, &lane, true, Cursor::Arrow);
            self.memory.next_order.truncate(keep); // the bar is for the mouse only
            if t.held || t.clicked {
                self.memory.focus = focus;
            }
            if let (true, Some((_, y))) = (t.held, self.input.mouse) {
                if self.input.pressed {
                    s.grab = Some(if bar.contains(bar.x, y) { y - bar.y } else { size / 2.0 });
                }
                if let Some(grab) = s.grab {
                    s.goal = (y - grab - area.y) / travel.max(1.0) * limit;
                    s.now = s.goal;
                }
            } else {
                s.grab = None;
            }
            let color = self.theme.text.fade(if t.held { 0.5 } else if t.over { 0.38 } else { 0.22 });
            self.canvas.round(&bar, 3.0, color);
        }
        s.goal = s.goal.clamp(0.0, limit);
        let gap = s.goal - s.now;
        if !self.animate || gap.abs() < 0.5 {
            s.now = s.goal;
        } else {
            s.now += gap * (1.0 - (-self.step * 24.0).exp());
            self.keep_moving();
        }
        s.now = s.now.clamp(0.0, limit);
        // The content was drawn before the bar.
        self.again |= !self.animate && s.now != before;
        let now = s.now;
        self.memory.scrolls.insert(id, s);
        now
    }
    pub fn scroll_to(&mut self, id: Id, goal: f32, at_once: bool) {
        let s = self.memory.scrolls.entry(id).or_default();
        s.goal = goal.max(0.0);
        if at_once {
            s.now = s.goal;
        }
    }
    pub fn scrolled(&self, id: Id) -> f32 {
        self.memory.scrolls.get(&id).map_or(0.0, |s| s.now)
    }

    /// A panel in the middle of a dimmed window. Returns what `draw` returns; `Escape` is left to it.
    pub fn dialog<T>(&mut self, name: &str, width: f32, height: f32, draw: impl FnOnce(&mut Self, R) -> T) -> T {
        self.above(|ui| {
            ui.nodes.clear(); // what lies below cannot be used now
            let window = ui.size();
            ui.canvas.fill(&window, Color::new(0).fade(if ui.theme.dark { 0.55 } else { 0.35 }));
            let area = window.center(width.min(window.w - 24.0), height.min(window.h - 24.0));
            ui.canvas.shadow(&area, 12.0, 0.5);
            let theme = ui.theme;
            ui.canvas.round(&area, 12.0, theme.card);
            ui.canvas.outline(&area, 12.0, 1.0, theme.line);
            ui.describe(Node { id: id(("dialog", name)), role: Role::Dialog, name: name.into(), value: None, area, enabled: true, focusable: false, on: None, number: None });
            let mut inner = area.inset(22.0);
            let title = inner.take_top(26.0, 12.0);
            ui.heading(name, &title);
            draw(ui, inner)
        })
    }
}

const ROW: f32 = 32.0;
/// The open menu or dropdown list.
pub(super) fn popup(ui: &mut Ui) {
    let Some(mut p) = ui.memory.popup.take() else { return };
    let (window, theme, fonts) = (ui.size(), ui.theme, ui.fonts.clone());
    let width_of = |i: &Item| fonts.width(&i.label, BODY) + if i.hint.is_empty() { 0.0 } else { fonts.width(&i.hint, SMALL) + 24.0 };
    let symbols = p.items.iter().any(|i| !i.icon.is_empty() || i.chosen);
    let lines = p.items.iter().filter(|i| i.divided).count() as f32 * 9.0;
    let content = p.items.iter().map(width_of).fold(0.0, f32::max) + 32.0 + if symbols { 26.0 } else { 0.0 };
    let width = content.max(if p.wide { p.anchor.w } else { 170.0 }).min(window.w - 16.0);
    let full = p.items.len() as f32 * ROW + lines + 10.0;
    let (below, above) = (window.h - p.anchor.bottom() - 12.0, p.anchor.y - 12.0);
    let down = below >= full.min(260.0) || below >= above;
    let height = full.min(if down { below } else { above }).max(ROW + 10.0);
    let area = R::new(p.anchor.x.min(window.w - width - 8.0).max(8.0), if down { p.anchor.bottom() + 4.0 } else { p.anchor.y - height - 4.0 }, width, height);
    ui.canvas.shadow(&area, 9.0, 0.45);
    ui.canvas.round(&area, 9.0, if theme.dark { theme.raised } else { theme.card });
    ui.canvas.outline(&area, 9.0, 1.0, theme.line.mix(theme.muted, 0.25));

    let step = i32::from(ui.key(key::DOWN)) - i32::from(ui.key(key::UP));
    let mut moved = step != 0;
    if step != 0 {
        let n = p.items.len() as i32;
        let mut at = p.marked.map_or(if step > 0 { -1 } else { n }, |m| m as i32);
        for _ in 0..n {
            at = (at + step).rem_euclid(n);
            if p.items[at as usize].enabled {
                break;
            }
        }
        p.marked = Some(at as usize);
    }
    // Typing a letter goes to the next entry that starts with it.
    if let Some(c) = ui.input.typed.chars().next().filter(|c| c.is_alphanumeric()) {
        let n = p.items.len();
        let start = p.marked.map_or(0, |m| m + 1);
        if let Some(hit) = (0..n).map(|i| (start + i) % n).find(|&i| p.items[i].label.to_lowercase().starts_with(&c.to_lowercase().to_string())) {
            p.marked = Some(hit);
            moved = true;
        }
    }
    if ui.over(&area) {
        p.scroll += ui.input.wheel * 40.0;
        ui.input.wheel = 0.0;
    }
    let inner = area.pad(5.0, 5.0);
    let mut chosen = (ui.key(key::ENTER) || ui.key(key::SPACE)).then_some(p.marked).flatten().filter(|m| p.items[*m].enabled);
    let mut tops = Vec::with_capacity(p.items.len());
    let mut y = 0.0;
    for i in &p.items {
        y += if i.divided { 9.0 } else { 0.0 };
        tops.push(y);
        y += ROW;
    }
    if let (true, Some(m)) = (moved, p.marked) {
        p.scroll = p.scroll.clamp(tops[m] + ROW - inner.h, tops[m]);
    }
    p.scroll = p.scroll.clamp(0.0, (y - inner.h).max(0.0));
    let old = ui.canvas.clip(&inner);
    for (n, item) in p.items.iter().enumerate() {
        let row = R::new(inner.x, inner.y + tops[n] - p.scroll, inner.w, ROW);
        if item.divided {
            ui.canvas.fill(&R::new(row.x + 6.0, row.y - 5.0, row.w - 12.0, 1.0), theme.line.mix(theme.muted, 0.3));
        }
        if !ui.canvas.shows(&row) {
            continue;
        }
        let own = p.entry(n);
        ui.spot(own, &row);
        let over = ui.over(&row);
        if over && item.enabled {
            ui.memory.hot = Some(own);
            p.marked = Some(n);
            ui.cursor = Cursor::Hand;
            if ui.input.released {
                chosen = Some(n);
            }
        }
        if ui.input.invoke == Some(own) && item.enabled {
            chosen = Some(n);
        }
        if p.marked == Some(n) && item.enabled {
            ui.canvas.round(&row, 6.0, theme.text.fade(0.09));
        }
        let mut text = row.pad(10.0, 0.0);
        let ink = if item.enabled { theme.text } else { theme.muted.fade(0.6) };
        if symbols {
            let place = text.take_left(16.0, 10.0);
            ui.icon(if item.chosen { icon::CHECK } else { item.icon }, 14, &place, if item.chosen { theme.accent.mix(theme.text, 0.35) } else { ink });
        }
        if !item.hint.is_empty() {
            let hint = text.take_right(fonts.width(&item.hint, SMALL), 12.0);
            ui.canvas.text(&fonts, &item.hint, SMALL, &hint, 1.0, theme.muted);
        }
        ui.canvas.text(&fonts, &item.label, BODY, &text, 0.0, ink);
        ui.describe(Node { id: own, role: Role::MenuItem, name: item.label.clone(), value: None, area: row, enabled: item.enabled, focusable: true, on: item.chosen.then_some(true), number: None });
    }
    ui.canvas.unclip(old);
    if let Some(n) = chosen {
        ui.memory.picked = Some((p.owner, n));
        ui.again = true;
        return;
    }
    let fresh = std::mem::take(&mut p.fresh);
    let outside = (ui.input.pressed || ui.input.right_pressed) && !fresh && !ui.over(&area);
    if outside || ui.key(key::ESCAPE) {
        ui.again = true;
        return;
    }
    ui.memory.popup = Some(p);
}
/// The small explanation beside a control.
pub(super) fn tip(ui: &mut Ui, text: &str, near: &R) {
    let (window, theme, fonts) = (ui.size(), ui.theme, ui.fonts.clone());
    let layout = fonts.label(text, SMALL, 280.0, Flow::Wrap);
    let (w, h) = layout.size();
    let (w, h) = (w.ceil() + 18.0, h.ceil() + 12.0);
    let below = near.bottom() + 8.0 + h < window.h;
    let area = R::new((near.x + near.w / 2.0 - w / 2.0).clamp(6.0, (window.w - w - 6.0).max(6.0)), if below { near.bottom() + 8.0 } else { near.y - h - 8.0 }, w, h);
    ui.canvas.shadow(&area, 6.0, 0.3);
    ui.canvas.round(&area, 6.0, if theme.dark { Color::new(0x323A49) } else { Color::new(0x2A3342) });
    ui.canvas.draw(&fonts, &layout, area.x + 9.0, area.y + 6.0, Color::new(0xF4F6FA), false);
}
