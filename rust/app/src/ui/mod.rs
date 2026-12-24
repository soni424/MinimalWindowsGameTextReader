//! A small interface toolkit made for this app.
//!
//! A window is drawn by one function that describes everything it shows. The same call handles the mouse and the
//! keyboard and describes each control to screen readers, so what is drawn, what works and what is announced cannot
//! drift apart. Nothing is drawn while nothing changes.
pub mod canvas;
pub mod edit;
pub mod math;
pub mod rich;
pub mod text;
pub mod widgets;

use canvas::{Canvas, Color, R};
use std::{collections::HashMap, hash::{DefaultHasher, Hash, Hasher}, rc::Rc, time::Instant};
use text::Fonts;

pub type Id = u64;
/// An identifier that stays the same between drawings.
pub fn id(key: impl Hash) -> Id {
    let mut h = DefaultHasher::new();
    key.hash(&mut h);
    h.finish() | 1 << 63
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub back: Color,
    pub card: Color,
    pub raised: Color,
    pub line: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
    pub mark: Color,
    pub on_mark: Color,
}
pub const DARK: Theme = Theme {
    dark: true,
    back: Color::new(0x10131A),
    card: Color::new(0x181C25),
    raised: Color::new(0x252B37),
    line: Color::new(0x2C3341),
    text: Color::new(0xEDF0F6),
    muted: Color::new(0x9CA7B8),
    accent: Color::new(0x3D7BFA),
    on_accent: Color::new(0xFFFFFF),
    good: Color::new(0x4CC38A),
    warn: Color::new(0xF0B24B),
    bad: Color::new(0xF2777A),
    mark: Color::new(0xF9CF41),
    on_mark: Color::new(0x161D26),
};
pub const LIGHT: Theme = Theme {
    dark: false,
    back: Color::new(0xF1F3F8),
    card: Color::new(0xFFFFFF),
    raised: Color::new(0xE9EDF4),
    line: Color::new(0xD9DFE9),
    text: Color::new(0x1A2130),
    muted: Color::new(0x566275),
    accent: Color::new(0x2563EB),
    on_accent: Color::new(0xFFFFFF),
    good: Color::new(0x14804A),
    warn: Color::new(0x945C00),
    bad: Color::new(0xC2303A),
    mark: Color::new(0xFFD84D),
    on_mark: Color::new(0x161D26),
};

impl Theme {
    /// Made of the few colours of a contrast theme of Windows.
    pub fn contrast(back: Color, text: Color, accent: Color, on_accent: Color, link: Color) -> Theme {
        let dark = back.channels().iter().map(|c| u32::from(*c)).sum::<u32>() < 384;
        Theme { dark, back, card: back, raised: back.mix(text, 0.14), line: text, text, muted: text, accent, on_accent, good: text, warn: link, bad: link, mark: accent, on_mark: on_accent }
    }
}

/// Windows virtual-key codes used by controls.
pub mod key {
    pub const BACK: u16 = 0x08;
    pub const TAB: u16 = 0x09;
    pub const ENTER: u16 = 0x0D;
    pub const ESCAPE: u16 = 0x1B;
    pub const SPACE: u16 = 0x20;
    pub const PAGE_UP: u16 = 0x21;
    pub const PAGE_DOWN: u16 = 0x22;
    pub const END: u16 = 0x23;
    pub const HOME: u16 = 0x24;
    pub const LEFT: u16 = 0x25;
    pub const UP: u16 = 0x26;
    pub const RIGHT: u16 = 0x27;
    pub const DOWN: u16 = 0x28;
    pub const DELETE: u16 = 0x2E;
    pub const F5: u16 = 0x74;
    pub const F10: u16 = 0x79;
    pub const APPS: u16 = 0x5D;
}

/// What happened since the last drawing.
#[derive(Clone, Debug, Default)]
pub struct Input {
    pub mouse: Option<(f32, f32)>,
    /// The left button is held.
    pub down: bool,
    pub pressed: bool,
    pub released: bool,
    pub right_pressed: bool,
    /// 1 for a single click, 2 for a double click.
    pub clicks: u32,
    /// Wheel movement in lines, positive downwards.
    pub wheel: f32,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub keys: Vec<u16>,
    pub typed: String,
    /// A screen reader asked for these.
    pub invoke: Option<Id>,
    pub focus: Option<Id>,
    pub set: Option<(Id, Value)>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Number(f64),
    /// One step up or down.
    Step(f64),
}
impl Input {
    /// Prepares for the next event: momentary things end, held things stay.
    pub fn settle(&mut self) {
        *self = Input { mouse: self.mouse, down: self.down, ctrl: self.ctrl, shift: self.shift, alt: self.alt, ..Input::default() };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Button,
    Switch,
    Tab,
    Radio,
    Slider,
    ComboBox,
    TextField,
    TextArea,
    Document,
    Label,
    Heading,
    Status,
    MenuItem,
    Dialog,
    Group,
}
/// One control as screen readers see it.
#[derive(Clone, Debug)]
pub struct Node {
    pub id: Id,
    pub role: Role,
    pub name: String,
    pub value: Option<String>,
    pub area: R,
    pub enabled: bool,
    pub focusable: bool,
    pub on: Option<bool>,
    pub number: Option<(f64, f64, f64)>,
}

/// An entry of a menu or dropdown.
#[derive(Clone, Debug, Default)]
pub struct Item {
    pub label: String,
    pub icon: &'static str,
    pub hint: String,
    pub enabled: bool,
    pub chosen: bool,
    /// A line above this entry.
    pub divided: bool,
}
impl Item {
    pub fn new(label: impl Into<String>) -> Item {
        Item { label: label.into(), enabled: true, ..Default::default() }
    }
    pub fn icon(mut self, icon: &'static str) -> Item {
        self.icon = icon;
        self
    }
    pub fn when(mut self, enabled: bool) -> Item {
        self.enabled = enabled;
        self
    }
    pub fn hint(mut self, hint: impl Into<String>) -> Item {
        self.hint = hint.into();
        self
    }
    pub fn divided(mut self) -> Item {
        self.divided = true;
        self
    }
}
impl Popup {
    /// The identifier of an entry.
    fn entry(&self, n: usize) -> Id {
        self.owner.wrapping_add(1000 + n as u64) | 1 << 63
    }
}
pub(crate) struct Popup {
    owner: Id,
    anchor: R,
    items: Vec<Item>,
    marked: Option<usize>,
    scroll: f32,
    /// At least as wide as the control it belongs to.
    wide: bool,
    /// Opened by the click that is being handled, which must not close it again.
    fresh: bool,
}

#[derive(Default)]
pub(crate) struct Scroll {
    pub now: f32,
    pub goal: f32,
    grab: Option<f32>,
}

/// What a window remembers between drawings.
#[derive(Default)]
pub struct Memory {
    pub focus: Option<Id>,
    /// The focus was moved with the keyboard, so it should be visible.
    pub keyboard: bool,
    hot: Option<Id>,
    active: Option<Id>,
    /// Controls that can be focused, in order, from the last drawing.
    order: Vec<Id>,
    next_order: Vec<Id>,
    pub(crate) popup: Option<Popup>,
    /// A menu choice waiting for the control that asked for it.
    picked: Option<(Id, usize)>,
    pub(crate) scrolls: HashMap<Id, Scroll>,
    moving: HashMap<Id, f32>,
    pub fields: HashMap<Id, edit::Editor>,
    /// Highest layer that was drawn last; lower ones do not react.
    top: u8,
    next_top: u8,
    rested: Option<(Id, Instant)>,
    last: Option<Instant>,
    /// The places that react to the mouse, from the last drawing, and the ones found so far in this one.
    spots: Vec<(Id, R)>,
    next_spots: Vec<(Id, R)>,
    /// Something under the mouse changes with every movement, such as links in a text.
    follow_mouse: bool,
    /// Another window has the keyboard, so no caret blinks here.
    pub asleep: bool,
}
impl Memory {
    /// The topmost control at a place.
    pub fn spot_at(&self, x: f32, y: f32) -> Option<Id> {
        self.spots.iter().rev().find(|s| s.1.contains(x, y)).map(|s| s.0)
    }
    /// Whether moving the mouse there would look different, so that idle movements cost nothing.
    pub fn cares_about(&self, x: f32, y: f32) -> bool {
        self.follow_mouse || self.active.is_some() || self.spot_at(x, y) != self.hot
    }
    pub fn popup_open(&self) -> bool {
        self.popup.is_some()
    }
    pub fn close_popup(&mut self) {
        self.popup = None;
    }
    /// The control under the mouse in the last drawing.
    pub fn hovered(&self) -> Option<Id> {
        self.hot
    }
    pub fn is_dragging(&self) -> bool {
        self.active.is_some()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    #[default]
    Arrow,
    Hand,
    Text,
}

/// Everything a view needs while it describes itself.
pub struct Ui<'a, 'p> {
    pub canvas: Canvas<'p>,
    pub fonts: Rc<Fonts>,
    pub theme: Theme,
    pub input: Input,
    pub memory: &'a mut Memory,
    pub nodes: Vec<Node>,
    pub cursor: Cursor,
    /// Another drawing is needed right away: something was used, and parts drawn before that show the old state.
    pub again: bool,
    /// Something is still moving; draw again after this many milliseconds.
    pub wake: Option<u32>,
    /// Where the text caret is, for input methods that open a window beside it.
    pub caret: Option<R>,
    layer: u8,
    tip: Option<(String, R)>,
    step: f32,
    pub animate: bool,
}

/// How a control was used.
#[derive(Clone, Copy, Debug, Default)]
pub struct Touch {
    pub over: bool,
    pub held: bool,
    pub clicked: bool,
    pub focused: bool,
}

impl<'a, 'p> Ui<'a, 'p> {
    pub fn new(canvas: Canvas<'p>, fonts: Rc<Fonts>, theme: Theme, input: Input, memory: &'a mut Memory, animate: bool) -> Ui<'a, 'p> {
        let mut ui = Ui::over_picture(canvas, fonts, theme, input, memory, animate);
        ui.canvas.fill(&ui.canvas.size(), theme.back);
        ui
    }
    /// Like `new`, but leaves what is on the canvas.
    pub fn over_picture(canvas: Canvas<'p>, fonts: Rc<Fonts>, theme: Theme, input: Input, memory: &'a mut Memory, animate: bool) -> Ui<'a, 'p> {
        let now = Instant::now();
        let step = memory.last.replace(now).map_or(1.0, |t| (now - t).as_secs_f32().min(0.05));
        memory.next_order.clear();
        memory.next_spots.clear();
        memory.next_top = 0;
        memory.follow_mouse = false;
        if input.pressed {
            memory.keyboard = false;
        }
        if let Some(id) = input.focus {
            memory.focus = Some(id);
        }
        // Using a control beside an open menu closes the menu, like a click would.
        if let (Some(id), Some(p)) = (input.invoke, &memory.popup) {
            if (0..p.items.len()).all(|n| p.entry(n) != id) {
                memory.popup = None;
                memory.top = memory.top.saturating_sub(1);
            }
        }
        let mut ui = Ui { canvas, fonts, theme, input, memory, nodes: Vec::new(), cursor: Cursor::Arrow, again: false, wake: None, caret: None, layer: 0, tip: None, step, animate };
        ui.move_focus();
        ui.memory.hot = None;
        ui.fonts.tick();
        ui
    }
    /// Tab and Shift+Tab walk through the controls of the last drawing.
    fn move_focus(&mut self) {
        let Some(at) = self.input.keys.iter().position(|k| *k == key::TAB) else { return };
        if self.input.ctrl || self.memory.order.is_empty() {
            return;
        }
        self.input.keys.remove(at);
        self.memory.popup = None;
        let order = &self.memory.order;
        let here = self.memory.focus.and_then(|f| order.iter().position(|i| *i == f));
        let next = match (here, self.input.shift) {
            (Some(i), false) => (i + 1) % order.len(),
            (Some(i), true) => (i + order.len() - 1) % order.len(),
            (None, false) => 0,
            (None, true) => order.len() - 1,
        };
        self.memory.focus = Some(order[next]);
        self.memory.keyboard = true;
    }
    pub fn size(&self) -> R {
        self.canvas.size()
    }
    /// Whether controls drawn now may react, or a dialog or menu lies above them.
    pub fn live(&self) -> bool {
        self.layer >= self.memory.top
    }
    /// Draws something above everything drawn so far, which then stops reacting.
    pub fn above<T>(&mut self, draw: impl FnOnce(&mut Self) -> T) -> T {
        self.layer += 1;
        self.memory.next_top = self.memory.next_top.max(self.layer);
        self.memory.next_order.clear(); // Tab stays inside
        let result = draw(self);
        self.layer -= 1;
        result
    }
    /// Draws controls that work no matter what lies above them, such as the buttons of the window.
    pub fn always<T>(&mut self, draw: impl FnOnce(&mut Self) -> T) -> T {
        let (layer, order) = (std::mem::replace(&mut self.layer, u8::MAX), self.memory.next_order.len());
        let result = draw(self);
        self.memory.next_order.truncate(order); // Tab passes them by, as in other windows
        self.layer = layer;
        result
    }
    pub fn over(&self, area: &R) -> bool {
        self.live() && self.input.mouse.is_some_and(|(x, y)| area.contains(x, y) && self.canvas.limits().contains(x, y))
    }
    /// Remembers a place that looks different while the mouse is over it.
    pub fn spot(&mut self, id: Id, area: &R) {
        if self.live() {
            self.memory.next_spots.push((id, area.overlap(&self.canvas.limits())));
        }
    }
    pub fn follow_mouse(&mut self) {
        self.memory.follow_mouse = true;
    }
    /// Takes a key press if it is among those waiting.
    pub fn key(&mut self, code: u16) -> bool {
        match self.input.keys.iter().position(|k| *k == code) {
            Some(i) if self.live() => {
                self.input.keys.remove(i);
                self.again = true;
                true
            }
            _ => false,
        }
    }
    pub fn focus(&mut self, id: Id) {
        self.memory.focus = Some(id);
        self.again = true;
    }
    pub fn has_focus(&self, id: Id) -> bool {
        self.memory.focus == Some(id) && self.live()
    }
    /// Keeps drawing for a moment, for movement.
    pub fn keep_moving(&mut self) {
        self.wake = Some(self.wake.map_or(15, |w| w.min(15)));
    }
    /// A value that glides towards its goal instead of jumping.
    pub fn glide(&mut self, id: Id, goal: f32) -> f32 {
        let (step, animate) = (self.step, self.animate);
        let value = self.memory.moving.entry(id).or_insert(goal);
        *value = if !animate || (*value - goal).abs() < 0.02 { goal } else { *value + (goal - *value) * (1.0 - (-step * 22.0).exp()) };
        let value = *value;
        if value != goal {
            self.keep_moving();
        }
        value
    }
    /// The heart of every control: hovering, clicking, focus and keyboard.
    pub fn touch(&mut self, id: Id, area: &R, enabled: bool, cursor: Cursor) -> Touch {
        let live = self.live() && enabled;
        if enabled {
            self.memory.next_order.push(id);
            self.spot(id, area);
        }
        let over = live && self.over(area) && self.memory.active.is_none_or(|a| a == id);
        if over {
            self.memory.hot = Some(id);
            self.cursor = cursor;
        }
        if over && self.input.pressed {
            self.memory.active = Some(id);
            self.memory.focus = Some(id);
        }
        let held = self.memory.active == Some(id) && live;
        let mut clicked = held && self.input.released && over;
        if held && self.input.released {
            self.memory.active = None;
        }
        let focused = live && self.memory.focus == Some(id);
        if focused && cursor != Cursor::Text && (self.key(key::ENTER) || self.key(key::SPACE)) {
            clicked = true;
        }
        if live && self.input.invoke == Some(id) {
            self.input.invoke = None;
            clicked = true;
        }
        self.again |= clicked;
        Touch { over, held: held && self.input.down, clicked, focused }
    }
    /// Describes a control to screen readers.
    pub fn describe(&mut self, node: Node) {
        self.nodes.push(node);
    }
    /// Text that appears when the mouse rests on a control.
    pub fn tip(&mut self, id: Id, area: &R, text: &str) {
        if text.is_empty() || self.memory.hot != Some(id) || self.memory.active.is_some() || self.memory.popup.is_some() {
            return;
        }
        let since = match self.memory.rested {
            Some((i, since)) if i == id => since,
            _ => {
                let now = Instant::now();
                self.memory.rested = Some((id, now));
                now
            }
        };
        let waited = since.elapsed().as_millis() as u32;
        if waited >= 550 {
            self.tip = Some((text.into(), *area));
        } else {
            self.wake = Some(self.wake.map_or(560 - waited, |w| w.min(560 - waited)));
        }
    }
    pub fn focus_ring(&mut self, area: &R, radius: f32) {
        let r = R::new(area.x - 2.0, area.y - 2.0, area.w + 4.0, area.h + 4.0);
        self.canvas.outline(&r, radius + 2.0, 2.0, if self.theme.dark { Color::new(0x9CC2FF) } else { self.theme.accent });
    }
    pub fn shows_focus(&self, focused: bool) -> bool {
        focused && self.memory.keyboard
    }

    /// Opens a menu. The choice arrives through [`Ui::picked`] in the next drawing.
    pub fn open_menu(&mut self, owner: Id, anchor: R, items: Vec<Item>, wide: bool) {
        let marked = items.iter().position(|i| i.chosen);
        self.memory.popup = Some(Popup { owner, anchor, items, marked, scroll: 0.0, wide, fresh: true });
        self.again = true;
    }
    pub fn menu_is_open(&self, owner: Id) -> bool {
        self.memory.popup.as_ref().is_some_and(|p| p.owner == owner)
    }
    pub fn picked(&mut self, owner: Id) -> Option<usize> {
        let choice = self.memory.picked.take_if(|p| p.0 == owner).map(|p| p.1);
        self.again |= choice.is_some();
        choice
    }
    /// Draws what lies above everything: the open menu and the tip. Call last.
    pub fn finish(mut self) -> Finished {
        if self.memory.popup.is_some() {
            self.above(widgets::popup);
        }
        if let Some((text, area)) = self.tip.take() {
            widgets::tip(&mut self, &text, &area);
        }
        if self.memory.hot.is_none() {
            self.memory.rested = None;
        }
        // Clicking on nothing takes the focus away; releasing outside a control ends the press.
        if self.input.pressed && self.memory.active.is_none() && self.memory.popup.is_none() {
            self.memory.focus = None;
        }
        if self.input.released {
            self.memory.active = None;
        }
        if self.memory.top != self.memory.next_top {
            self.memory.top = self.memory.next_top;
            self.again = true;
        }
        self.memory.order = std::mem::take(&mut self.memory.next_order);
        std::mem::swap(&mut self.memory.spots, &mut self.memory.next_spots);
        Finished { nodes: self.nodes, cursor: self.cursor, again: self.again, wake: self.wake, caret: self.caret }
    }
}
/// What a drawing leaves for the window to do.
pub struct Finished {
    pub nodes: Vec<Node>,
    pub cursor: Cursor,
    pub again: bool,
    pub wake: Option<u32>,
    pub caret: Option<R>,
}
