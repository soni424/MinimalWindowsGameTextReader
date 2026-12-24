//! A text editor. Positions are UTF-16 units, as in the spoken document and in Windows.
use super::{canvas::R, key, text::{Flow, Font, Layout}, Cursor, Id, Node, Role, Ui};
use crate::clipboard;
use std::{ops::Range, rc::Rc, time::{Duration, Instant}};

const NEW_LINE: u16 = b'\n' as u16;

struct Line {
    start: usize,
    length: usize,
    height: f32,
    /// The height was measured rather than estimated.
    exact: bool,
    layout: Option<Rc<Layout>>,
}
struct Change {
    at: usize,
    removed: Vec<u16>,
    inserted: Vec<u16>,
    before: (usize, usize),
    when: Instant,
}

/// What happened in an editor during one drawing.
#[derive(Clone, Copy, Debug, Default)]
pub struct Events {
    pub changed: bool,
    /// Text was pasted, which may bring formatting with it.
    pub pasted: bool,
    /// Double click: the position that was hit.
    pub chosen: Option<usize>,
    /// Right click: where to open a menu.
    pub menu: Option<(f32, f32)>,
}

pub struct Editor {
    text: Vec<u16>,
    lines: Vec<Line>,
    font: Font,
    single: bool,
    width: f32,
    caret: usize,
    anchor: usize,
    goal: Option<f32>,
    undone: Vec<Change>,
    done: Vec<Change>,
    /// Bring the caret into view with the next drawing.
    reveal_caret: bool,
    reveal_mark: bool,
    mark: Option<Range<u32>>,
    blink: Instant,
    selecting: bool,
    /// The owner scrolled away from the spoken word; following pauses until then.
    look_around: Option<Instant>,
}

fn class(unit: u16) -> u8 {
    match char::from_u32(unit.into()) {
        Some(c) if c.is_whitespace() => 0,
        Some(c) if c.is_alphanumeric() || c == '_' || c == '\'' || c == '’' => 1,
        None => 1, // half of a character outside the basic plane
        _ => 2,
    }
}
fn is_low_half(unit: u16) -> bool {
    (0xDC00..0xE000).contains(&unit)
}

impl Editor {
    pub fn new(font: Font) -> Editor {
        let mut e = Editor { text: Vec::new(), lines: Vec::new(), font, single: false, width: 0.0, caret: 0, anchor: 0, goal: None, undone: Vec::new(), done: Vec::new(), reveal_caret: false, reveal_mark: false, mark: None, blink: Instant::now(), selecting: false, look_around: None };
        e.split_lines();
        e
    }
    pub fn single(font: Font) -> Editor {
        Editor { single: true, ..Editor::new(font) }
    }
    pub fn text(&self) -> String {
        String::from_utf16_lossy(&self.text)
    }
    pub fn len(&self) -> usize {
        self.text.len()
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }
    fn clean(&self, text: &str) -> Vec<u16> {
        let text = text.replace("\r\n", "\n").replace('\r', "\n").replace('\0', "");
        if self.single { text.replace('\n', " ").encode_utf16().collect() } else { text.encode_utf16().collect() }
    }
    /// Replaces everything, without a way back.
    pub fn set_text(&mut self, text: &str) {
        self.text = self.clean(text);
        (self.caret, self.anchor, self.goal, self.mark) = (0, 0, None, None);
        self.done.clear();
        self.undone.clear();
        self.split_lines();
    }
    pub fn set_font(&mut self, font: Font) {
        if self.font != font {
            self.font = font;
            self.forget_layouts();
            self.reveal_mark = true;
        }
    }
    /// Frees what can be made again while the text is not visible.
    pub fn forget_layouts(&mut self) {
        for l in &mut self.lines {
            (l.layout, l.exact) = (None, false);
        }
    }
    pub fn selection(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }
    pub fn selected_text(&self) -> String {
        String::from_utf16_lossy(&self.text[self.selection()])
    }
    pub fn select(&mut self, range: Range<usize>) {
        (self.anchor, self.caret) = (range.start.min(self.text.len()), range.end.min(self.text.len()));
        self.reveal_caret = true;
    }
    pub fn select_all(&mut self) {
        (self.anchor, self.caret) = (0, self.text.len());
    }
    /// The word around a position; empty between words.
    pub fn word_around(&self, at: usize) -> Range<usize> {
        let kind = |i: usize| self.text.get(i).map(|u| class(*u));
        let probe = if kind(at) == Some(1) { at } else if at > 0 && kind(at - 1) == Some(1) { at - 1 } else { return at..at };
        let start = (0..=probe).rev().take_while(|&i| kind(i) == Some(1)).last().unwrap_or(probe);
        let end = (probe..self.text.len()).take_while(|&i| kind(i) == Some(1)).last().map_or(probe, |i| i + 1);
        start..end
    }
    /// Highlights the word that is being spoken.
    pub fn set_mark(&mut self, mark: Option<Range<u32>>) {
        if self.mark != mark {
            self.reveal_mark = mark.is_some();
            self.mark = mark;
        }
    }
    pub fn mark(&self) -> Option<Range<u32>> {
        self.mark.clone()
    }

    fn split_lines(&mut self) {
        self.lines.clear();
        let mut start = 0;
        for (i, _) in self.text.iter().enumerate().filter(|(_, u)| **u == NEW_LINE) {
            self.lines.push(Line { start, length: i - start, height: 0.0, exact: false, layout: None });
            start = i + 1;
        }
        self.lines.push(Line { start, length: self.text.len() - start, height: 0.0, exact: false, layout: None });
    }
    fn line_of(&self, at: usize) -> usize {
        self.lines.partition_point(|l| l.start <= at) - 1
    }
    fn change_text(&mut self, range: Range<usize>, with: &[u16]) -> Vec<u16> {
        let (first, last) = (self.line_of(range.start), self.line_of(range.end));
        let removed: Vec<u16> = self.text.splice(range.clone(), with.iter().copied()).collect();
        // Only the touched lines are made again; the ones after them just move.
        let start = self.lines[first].start;
        let end = self.lines[last].start + self.lines[last].length + with.len() - removed.len();
        let mut fresh = Vec::new();
        let mut from = start;
        for i in (start..end).filter(|&i| self.text[i] == NEW_LINE) {
            fresh.push(Line { start: from, length: i - from, height: 0.0, exact: false, layout: None });
            from = i + 1;
        }
        fresh.push(Line { start: from, length: end - from, height: 0.0, exact: false, layout: None });
        let after = first + fresh.len();
        self.lines.splice(first..=last, fresh);
        for l in &mut self.lines[after..] {
            l.start = l.start + with.len() - removed.len();
        }
        removed
    }
    /// Replaces a range as one step that can be undone.
    pub fn replace(&mut self, range: Range<usize>, with: &str) {
        let with = self.clean(with);
        self.edit(range, with);
    }
    fn edit(&mut self, range: Range<usize>, with: Vec<u16>) {
        if range.is_empty() && with.is_empty() {
            return;
        }
        let before = (self.anchor, self.caret);
        let removed = self.change_text(range.clone(), &with);
        let now = Instant::now();
        // Letters typed one after another are undone together, word by word.
        let joins = |c: &Change| range.is_empty() && with.len() == 1 && c.removed.is_empty() && c.at + c.inserted.len() == range.start && now - c.when < Duration::from_secs(2) && !(class(with[0]) == 1 && c.inserted.last().is_some_and(|u| class(*u) != 1));
        match self.done.last_mut().filter(|c| joins(c)) {
            Some(c) => {
                c.inserted.extend(&with);
                c.when = now;
            }
            None => self.done.push(Change { at: range.start, removed, inserted: with.clone(), before, when: now }),
        }
        if self.done.len() > 500 {
            self.done.remove(0);
        }
        self.undone.clear();
        self.caret = range.start + with.len();
        self.anchor = self.caret;
        self.after_change();
    }
    fn after_change(&mut self) {
        (self.goal, self.mark, self.reveal_caret, self.blink) = (None, None, true, Instant::now());
    }
    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }
    pub fn undo(&mut self) -> bool {
        let Some(c) = self.done.pop() else { return false };
        self.change_text(c.at..c.at + c.inserted.len(), &c.removed);
        (self.anchor, self.caret) = c.before;
        self.undone.push(c);
        self.after_change();
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(c) = self.undone.pop() else { return false };
        self.change_text(c.at..c.at + c.removed.len(), &c.inserted);
        self.caret = c.at + c.inserted.len();
        self.anchor = self.caret;
        self.done.push(c);
        self.after_change();
        true
    }
    pub fn copy(&self) -> bool {
        !self.selection().is_empty() && clipboard::write(&self.selected_text())
    }
    pub fn cut(&mut self) -> bool {
        self.copy() && {
            self.edit(self.selection(), Vec::new());
            true
        }
    }
    pub fn paste(&mut self) -> bool {
        let Some(text) = clipboard::read().filter(|t| !t.is_empty()) else { return false };
        self.replace(self.selection(), &text);
        true
    }

    fn step(&self, from: usize, forward: bool, by_word: bool) -> usize {
        let n = self.text.len();
        let mut at = from;
        if by_word {
            if forward {
                let kind = self.text.get(at).map(|u| class(*u));
                while at < n && Some(class(self.text[at])) == kind && kind != Some(0) { at += 1 }
                while at < n && class(self.text[at]) == 0 { at += 1 }
            } else {
                while at > 0 && class(self.text[at - 1]) == 0 { at -= 1 }
                let kind = at.checked_sub(1).map(|i| class(self.text[i]));
                while at > 0 && Some(class(self.text[at - 1])) == kind { at -= 1 }
            }
            return at;
        }
        if forward { at = (at + 1).min(n) } else { at = at.saturating_sub(1) }
        while at > 0 && at < n && is_low_half(self.text[at]) {
            if forward { at += 1 } else { at -= 1 }
        }
        at
    }
    fn move_to(&mut self, at: usize, extend: bool) {
        self.caret = at;
        if !extend {
            self.anchor = at;
        }
        (self.reveal_caret, self.blink) = (true, Instant::now());
    }

    fn layout(&mut self, ui: &Ui, index: usize) -> Rc<Layout> {
        let (font, width, single) = (self.font, self.width, self.single);
        let l = &mut self.lines[index];
        if let Some(layout) = &l.layout {
            return layout.clone();
        }
        let made = Rc::new(ui.fonts.layout(&self.text[l.start..l.start + l.length], font, if single { 1e5 } else { width }, if single { Flow::Line } else { Flow::Wrap }));
        (l.height, l.exact, l.layout) = (made.size().1, true, Some(made.clone()));
        made
    }
    /// Gives every line a height: measured for normal texts, estimated for huge ones until they are seen.
    fn measure(&mut self, ui: &Ui) {
        let measure_all = self.text.len() < 60_000;
        let size = self.font.size();
        for i in 0..self.lines.len() {
            if self.lines[i].exact {
                continue;
            }
            if measure_all {
                self.layout(ui, i);
                self.lines[i].layout = None;
            } else {
                let rows = (self.lines[i].length as f32 * size * 0.5 / self.width.max(1.0)).ceil().max(1.0);
                self.lines[i].height = rows * size * 1.33;
            }
        }
    }
    fn top_of(&self, index: usize) -> f32 {
        self.lines[..index].iter().map(|l| l.height).sum()
    }
    fn at_point(&mut self, ui: &Ui, x: f32, y: f32) -> usize {
        let mut top = 0.0;
        let last = self.lines.len() - 1;
        for i in 0..=last {
            let bottom = top + self.lines[i].height;
            if y < bottom || i == last {
                let layout = self.layout(ui, i);
                let at = self.lines[i].start + layout.at(x, (y - top).clamp(0.0, (bottom - top - 0.5).max(0.0))) as usize;
                return if at < self.text.len() && is_low_half(self.text[at]) { at + 1 } else { at };
            }
            top = bottom;
        }
        0
    }
    /// Left edge, top and height of a position inside the whole text.
    fn place_of(&mut self, ui: &Ui, at: usize) -> R {
        let i = self.line_of(at);
        let layout = self.layout(ui, i);
        let (x, y, h) = layout.caret((at - self.lines[i].start) as u32);
        R::new(x, self.top_of(i) + y, 1.0, h)
    }

    fn keys(&mut self, ui: &mut Ui, page: f32, events: &mut Events) {
        let (ctrl, shift, alt) = (ui.input.ctrl, ui.input.shift, ui.input.alt);
        for code in std::mem::take(&mut ui.input.keys) {
            let selection = self.selection();
            let command = ctrl && !alt;
            let goal = self.goal.take();
            match code {
                key::LEFT | key::RIGHT if !alt => {
                    let forward = code == key::RIGHT;
                    let to = if !selection.is_empty() && !shift && !ctrl { if forward { selection.end } else { selection.start } } else { self.step(self.caret, forward, ctrl) };
                    self.move_to(to, shift);
                }
                key::UP | key::DOWN | key::PAGE_UP | key::PAGE_DOWN if !self.single && !alt => {
                    let here = self.place_of(ui, self.caret);
                    let x = goal.unwrap_or(here.x);
                    let distance = match code { key::UP => -here.h * 0.5, key::DOWN => here.h * 1.5, key::PAGE_UP => -page, _ => page };
                    let y = here.y + distance;
                    let to = if y < 0.0 { 0 } else { self.at_point(ui, x, y) };
                    self.move_to(to, shift);
                    self.goal = Some(x);
                }
                key::HOME | key::END if ctrl => self.move_to(if code == key::HOME { 0 } else { self.text.len() }, shift),
                key::HOME | key::END => {
                    let here = self.place_of(ui, self.caret);
                    let to = self.at_point(ui, if code == key::HOME { 0.0 } else { 1e5 }, here.y + here.h / 2.0);
                    self.move_to(to, shift);
                }
                key::BACK | key::DELETE => {
                    let range = if !selection.is_empty() { selection } else {
                        let other = self.step(self.caret, code == key::DELETE, ctrl);
                        self.caret.min(other)..self.caret.max(other)
                    };
                    if !range.is_empty() {
                        self.edit(range, Vec::new());
                        events.changed = true;
                    }
                }
                key::ENTER if !self.single && !ctrl && !alt => {
                    self.edit(selection, vec![NEW_LINE]);
                    events.changed = true;
                }
                0x41 if command => self.select_all(),
                0x43 if command => { self.copy(); }
                0x58 if command => events.changed |= self.cut(),
                0x56 if command => {
                    let pasted = self.paste();
                    events.changed |= pasted;
                    events.pasted |= pasted;
                }
                0x5A if command => events.changed |= if shift { self.redo() } else { self.undo() },
                0x59 if command => events.changed |= self.redo(),
                other => ui.input.keys.push(other),
            }
        }
        let typed: String = std::mem::take(&mut ui.input.typed).chars().filter(|c| !c.is_control()).collect();
        // AltGr arrives as Ctrl+Alt and does type; Ctrl or Alt alone are commands.
        if !typed.is_empty() && ctrl == alt {
            self.edit(self.selection(), typed.encode_utf16().collect());
            events.changed = true;
        }
    }

    /// Draws the editor and handles its input.
    pub fn show(&mut self, ui: &mut Ui, id: Id, name: &str, area: &R, follow: Option<Id>) -> Events {
        let mut events = Events::default();
        let theme = ui.theme;
        let width = if self.single { 1e5 } else { (area.w - 12.0).max(40.0) };
        if (self.width - width).abs() > 0.1 {
            self.width = width;
            self.forget_layouts();
        }
        self.measure(ui);
        let scroll_id = follow.unwrap_or(id);
        let before = ui.scrolled(scroll_id);
        if ui.over(area) && ui.input.wheel != 0.0 {
            self.look_around = Some(Instant::now());
        }
        let t = ui.touch(id, area, true, Cursor::Text);
        if t.over && ui.input.right_pressed {
            ui.memory.focus = Some(id);
            events.menu = ui.input.mouse;
        }
        // Where the text is drawn: a single line scrolls sideways and sits in the middle.
        let origin = |e: &Editor, ui: &Ui, scroll: f32| {
            if e.single { (area.x - scroll, area.y + (area.h - e.lines[0].height) / 2.0) } else { (area.x, area.y - ui.scrolled(scroll_id)) }
        };
        let (ox, oy) = origin(self, ui, before);
        if let Some((mx, my)) = ui.input.mouse {
            if t.over && ui.input.pressed || self.selecting && ui.input.down {
                let at = self.at_point(ui, mx - ox, my - oy);
                if ui.input.pressed && ui.input.clicks == 2 {
                    let word = self.word_around(at);
                    if follow.is_some() {
                        events.chosen = Some(at);
                    }
                    (self.anchor, self.caret) = (word.start, word.end);
                } else if ui.input.pressed {
                    self.move_to(at, ui.input.shift);
                    self.selecting = true;
                } else if self.caret != at {
                    self.move_to(at, true);
                    self.reveal_caret = my < area.y || my > area.bottom() || self.single;
                    if self.reveal_caret { ui.keep_moving() }
                }
                self.goal = None;
            }
            if events.menu.is_some() && self.selection().is_empty() {
                let at = self.at_point(ui, mx - ox, my - oy);
                let word = self.word_around(at);
                self.caret = if word.is_empty() { at } else { word.end };
                self.anchor = if word.is_empty() { at } else { word.start };
            }
        }
        if !ui.input.down {
            self.selecting = false;
        }
        if let Some((_, super::Value::Text(text))) = ui.input.set.take_if(|s| s.0 == id) {
            self.replace(0..self.len(), &text);
            events.changed = true;
            self.measure(ui);
        }
        let focused = ui.has_focus(id);
        if focused {
            let (caret, version) = (self.caret, self.done.len());
            self.keys(ui, area.h * 0.9, &mut events);
            if events.changed {
                self.measure(ui);
            } else if caret != self.caret || version != self.done.len() {
                self.look_around = Some(Instant::now());
            }
        }

        let height: f32 = self.lines.iter().map(|l| l.height).sum::<f32>() + if self.single { 0.0 } else { 8.0 };
        if self.single {
            if self.reveal_caret {
                let place = self.place_of(ui, self.caret);
                let mut s = before;
                if place.x - s > area.w - 2.0 { s = place.x - area.w + 2.0 }
                if place.x < s { s = place.x }
                ui.scroll_to(scroll_id, s, true);
            }
        } else {
            let mut wanted = None;
            if std::mem::take(&mut self.reveal_caret) {
                wanted = Some(self.place_of(ui, self.caret));
            } else if std::mem::take(&mut self.reveal_mark) && self.look_around.is_none_or(|t| t.elapsed() > Duration::from_secs(4)) {
                if let Some(mark) = self.mark.clone() {
                    wanted = Some(self.place_of(ui, mark.start as usize));
                }
            }
            if let Some(place) = wanted {
                let (now, room) = (ui.scrolled(scroll_id), area.h);
                // Keep a little of the following text in view while reading along.
                let ahead = (place.h * 1.5).min(room / 3.0);
                if place.y < now + 2.0 {
                    ui.scroll_to(scroll_id, place.y - ahead, !ui.animate);
                } else if place.y + place.h + ahead > now + room {
                    ui.scroll_to(scroll_id, place.y + place.h + ahead - room, !ui.animate);
                }
            }
            ui.scroll_bar(scroll_id, area, height);
        }
        self.reveal_caret = false;

        let old = ui.canvas.clip(area);
        let (ox, oy) = origin(self, ui, ui.scrolled(scroll_id));
        let selection = self.selection();
        let fonts = ui.fonts.clone();
        let mut top = oy;
        for i in 0..self.lines.len() {
            let place = R::new(area.x, top, area.w, self.lines[i].height);
            top += self.lines[i].height;
            // Lines far away give their memory back; visible ones are measured before they are drawn.
            if place.bottom() < area.y - area.h || place.y > area.bottom() + area.h {
                self.lines[i].layout = None;
                continue;
            }
            if place.bottom() < area.y || place.y > area.bottom() {
                continue;
            }
            let layout = self.layout(ui, i);
            let (start, length) = (self.lines[i].start, self.lines[i].length);
            let inside = |r: Range<usize>| (r.start.max(start) - start) as u32..(r.end.min(start + length).max(start) - start) as u32;
            let part = inside(selection.start.min(start + length)..selection.end);
            if !selection.is_empty() && selection.start < start + length + 1 && selection.end > start {
                for a in layout.areas(&part) {
                    ui.canvas.fill(&R::new(ox + a.x, place.y + a.y, a.w, a.h), theme.accent.fade(if focused { 0.35 } else { 0.2 }));
                }
                if selection.end > start + length {
                    let (x, y, h) = layout.caret(length as u32); // the selected line break
                    ui.canvas.fill(&R::new(ox + x, place.y + y, 5.0, h), theme.accent.fade(0.35));
                }
            }
            let mark = self.mark.clone().filter(|m| (m.start as usize) < start + length && m.end as usize > start).map(|m| inside(m.start as usize..m.end as usize));
            let words = mark.map_or(Vec::new(), |m| layout.areas(&m));
            if let Some(first) = words.first() {
                ui.canvas.fill(&R::new(area.x - 8.0, place.y + first.y, area.w + 16.0, first.h), theme.accent.fade(if theme.dark { 0.20 } else { 0.12 }));
            }
            ui.canvas.draw(&fonts, &layout, ox, place.y, theme.text, false);
            for a in words {
                let word = R::new(ox + a.x - 1.5, place.y + a.y, a.w + 3.0, a.h);
                ui.canvas.round(&word, 4.0, theme.mark);
                let limit = ui.canvas.clip(&word);
                ui.canvas.draw(&fonts, &layout, ox, place.y, theme.on_mark, true);
                ui.canvas.unclip(limit);
            }
        }
        if focused && !ui.memory.asleep {
            let place = self.place_of(ui, self.caret).shift(ox, oy);
            ui.caret = Some(place);
            let period = u128::from(blink_time());
            let phase = self.blink.elapsed().as_millis();
            if (phase / period).is_multiple_of(2) || ui.memory.keyboard && period > 100_000 {
                ui.canvas.fill(&R::new(place.x - 0.5, place.y + 1.0, 1.4, place.h - 2.0), theme.text);
            }
            let next = (period - phase % period) as u32;
            ui.wake = Some(ui.wake.map_or(next, |w| w.min(next)));
        }
        ui.canvas.unclip(old);
        let role = if self.single { Role::TextField } else { Role::TextArea };
        ui.describe(Node { id, role, name: name.into(), value: Some(self.text()), area: *area, enabled: true, focusable: true, on: None, number: None });
        events
    }
}
/// Milliseconds the caret is shown and hidden; endless when the owner switched blinking off.
fn blink_time() -> u32 {
    let time = unsafe { windows::Win32::UI::WindowsAndMessaging::GetCaretBlinkTime() };
    if time == 0 || time == u32::MAX { 1 << 30 } else { time.max(100) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn editor(text: &str) -> Editor {
        let mut e = Editor::new(Font::ui(16));
        e.set_text(text);
        e
    }
    fn check(e: &Editor) {
        let mut at = 0;
        for l in &e.lines {
            assert_eq!(l.start, at, "{:?}", e.text());
            assert!(!e.text[l.start..l.start + l.length].contains(&NEW_LINE));
            at += l.length + 1;
        }
        assert_eq!(at, e.text.len() + 1);
    }
    #[test]
    fn edits_keep_lines_and_can_be_undone() {
        let mut e = editor("one\r\ntwo\rthree 🌱");
        assert_eq!((e.text().as_str(), e.line_count()), ("one\ntwo\nthree 🌱", 3));
        let original = e.text();
        for (range, with) in [(2..5, "X\nY\n"), (0..0, "start "), (3..9, ""), (5..5, "a\nb"), (0..4, "\n\n")] {
            e.replace(range, with);
            check(&e);
        }
        let end = e.text();
        while e.undo() { check(&e) }
        assert_eq!(e.text(), original);
        while e.redo() { check(&e) }
        assert_eq!(e.text(), end);
    }
    #[test]
    fn typing_is_undone_word_by_word() {
        let mut e = editor("");
        for c in "hello big world".encode_utf16() {
            let at = e.caret;
            e.edit(at..at, vec![c]);
        }
        e.undo();
        assert_eq!(e.text(), "hello big ");
        e.undo();
        assert_eq!(e.text(), "hello ");
    }
    #[test]
    fn steps_respect_words_and_whole_characters() {
        let e = editor("Don't stop, 🌱 now");
        assert_eq!((e.step(0, true, true), e.step(6, true, true), e.step(12, true, false), e.step(14, false, false)), (6, 10, 14, 12));
        assert_eq!((e.step(18, false, true), e.step(6, false, true)), (15, 0));
        assert_eq!((e.word_around(2), e.word_around(5), e.word_around(11)), (0..5, 0..5, 11..11));
        assert_eq!(e.step(e.len(), true, false), e.len());
    }
    #[test]
    fn a_single_line_never_breaks() {
        let mut e = Editor::single(Font::ui(14));
        e.set_text("a\nb");
        e.replace(1..1, "x\r\ny");
        assert_eq!((e.text().as_str(), e.line_count()), ("ax y b", 1));
    }
}
