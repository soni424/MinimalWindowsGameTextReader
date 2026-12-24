//! Shows formatted text: headings, lists, tables, code, formulas and sections that open and close.
use super::{canvas::{Color, R}, id, key, math::{arrange, Formula}, text::{Family, Flow, Font, Fonts, Layout}, widgets::icon, Cursor, Id, Node, Role, Theme, Ui};
use gtr_core::{markdown::{Align, Block, Marker, Rich, Text}, tex::{self, Math}};
use std::{collections::HashMap, ops::Range, rc::Rc, time::{Duration, Instant}};

/// A remote picture after consent.
#[derive(Clone, Default)]
pub enum Picture {
    /// Not requested.
    #[default]
    Waiting,
    Loading,
    Ready(Rc<(Vec<u32>, usize, usize)>),
    Failed,
}
#[derive(Clone, Debug, Default)]
pub struct Events {
    /// A word was double-clicked.
    pub word: Option<usize>,
    pub link: Option<String>,
    /// Right click: where to open a menu, and the word there.
    pub menu: Option<((f32, f32), Option<usize>)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Ink {
    Text,
    Muted,
    Strong,
}
struct Passage {
    layout: Rc<Layout>,
    at: (f32, f32),
    size: (f32, f32),
    ink: Ink,
    words: Vec<(Range<u32>, usize)>,
    links: Vec<(Range<u32>, String)>,
    code: Vec<Range<u32>>,
    formulas: Vec<Formula>,
    /// The letters, for copying. Formulas are single placeholders in it; `tex` holds their source.
    text: Vec<u16>,
    tex: Vec<(u32, String)>,
}
/// A place in the text: the piece and the letter in it.
type Place = (usize, u32);
enum Piece {
    Passage(Passage),
    /// A tinted panel behind code.
    Panel(R),
    /// The line beside a quote.
    Bar(R),
    Line(R),
    Dot(f32, f32),
    Check(R, bool),
    Formula(Formula, f32, f32),
    Toggle(usize, R, bool),
    Picture(usize, String, R),
}
impl Piece {
    fn span(&self) -> (f32, f32) {
        match self {
            Piece::Passage(p) => (p.at.1, p.at.1 + p.size.1),
            Piece::Panel(r) | Piece::Bar(r) | Piece::Line(r) | Piece::Check(r, _) | Piece::Toggle(_, r, _) | Piece::Picture(_, _, r) => (r.y, r.bottom()),
            Piece::Dot(_, y) => (y - 4.0, y + 4.0),
            Piece::Formula(f, _, y) => (y - f.up, y + f.down),
        }
    }
}

#[derive(Default)]
pub struct Preview {
    rich: Rich,
    pieces: Vec<Piece>,
    /// How many blocks have been laid out and where they end. Long texts are laid out bit by bit.
    done: usize,
    height: f32,
    sections: usize,
    /// Width, text size and appearance the pieces were made for.
    made_for: Option<(f32, f32, bool)>,
    /// Sections the owner opened or closed, by their position in the text.
    toggled: HashMap<usize, bool>,
    pub pictures: Vec<Picture>,
    /// Where each spoken word is: the piece and the range inside it.
    places: HashMap<usize, (usize, Range<u32>)>,
    mark: Option<usize>,
    reveal: bool,
    look_around: Option<Instant>,
    /// Everything as plain text, for screen readers.
    plain: String,
    /// Where selecting began and where it is now.
    selection: Option<(Place, Place)>,
    selecting: bool,
}
impl Preview {
    pub fn set(&mut self, rich: Rich) {
        let plain = gtr_core::markdown::texts(&rich.blocks).iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join("\n");
        *self = Preview { pictures: vec![Picture::Waiting; rich.images.len()], rich, plain, ..Default::default() };
    }
    /// The letter nearest to a point.
    fn place_at(&self, x: f32, y: f32) -> Option<Place> {
        let distance = |low: f32, size: f32, v: f32| (low - v).max(v - low - size).max(0.0);
        let passages = self.pieces.iter().enumerate().filter_map(|(i, p)| if let Piece::Passage(p) = p { Some((i, p)) } else { None });
        let (i, p) = passages.min_by(|(_, a), (_, b)| {
            let far = |p: &Passage| (distance(p.at.1, p.size.1, y), distance(p.at.0, p.size.0, x));
            far(a).0.total_cmp(&far(b).0).then(far(a).1.total_cmp(&far(b).1))
        })?;
        Some((i, p.layout.at(x - p.at.0, y - p.at.1)))
    }
    /// The selected letters of a piece.
    fn selected_in(&self, i: usize, length: u32) -> Range<u32> {
        let Some((a, b)) = self.selection.map(|(a, b)| (a.min(b), a.max(b))) else { return 0..0 };
        let start = if i < a.0 { length } else if i == a.0 { a.1 } else { 0 };
        let end = if i > b.0 { 0 } else if i == b.0 { b.1 } else { length };
        start..end.max(start)
    }
    pub fn has_selection(&self) -> bool {
        self.selection.is_some_and(|(a, b)| a != b)
    }
    pub fn select_all(&mut self) {
        self.selection = Some(((0, 0), (usize::MAX, 0)));
    }
    pub fn selected_text(&self) -> String {
        let mut lines = Vec::new();
        for (i, piece) in self.pieces.iter().enumerate() {
            let Piece::Passage(p) = piece else { continue };
            let part = self.selected_in(i, p.text.len() as u32);
            if part.is_empty() {
                continue;
            }
            let mut line = String::new();
            let mut from = part.start;
            for (at, tex) in p.tex.iter().filter(|t| part.contains(&t.0)) {
                line += &String::from_utf16_lossy(&p.text[from as usize..*at as usize]);
                line += &format!("${tex}$");
                from = at + 1;
            }
            line += &String::from_utf16_lossy(&p.text[from as usize..part.end as usize]);
            lines.push(line);
        }
        lines.join("\n")
    }
    pub fn copy(&self) -> bool {
        self.has_selection() && crate::clipboard::write(&self.selected_text())
    }
    pub fn image_count(&self) -> usize {
        self.rich.images.len()
    }
    pub fn image_address(&self, index: usize) -> Option<&str> {
        self.rich.images.get(index).map(String::as_str)
    }
    pub fn set_picture(&mut self, index: usize, picture: Picture) {
        if let Some(p) = self.pictures.get_mut(index) {
            *p = picture;
            self.made_for = None;
        }
    }
    /// Highlights a spoken word.
    pub fn set_mark(&mut self, word: Option<usize>) {
        if self.mark != word {
            self.reveal = word.is_some();
            self.mark = word;
        }
    }
    /// Frees everything that can be made again.
    pub fn forget_layouts(&mut self) {
        self.pieces = Vec::new();
        self.places = HashMap::new();
        self.selection = None; // it names pieces
        (self.done, self.height, self.sections) = (0, 0.0, 0);
        self.made_for = None;
    }

    /// Lays out more blocks: at least down to `needed`, and further while there is time.
    fn build(&mut self, fonts: &Fonts, width: f32, size: f32, theme: &Theme, needed: f32) {
        let clock = Instant::now();
        let first = self.pieces.len();
        let mut b = Builder { fonts, size, theme, pieces: std::mem::take(&mut self.pieces), toggled: &self.toggled, pictures: &self.pictures, section: self.sections };
        while let Some(block) = self.rich.blocks.get(self.done) {
            if self.height > needed && clock.elapsed() > Duration::from_millis(10) {
                break;
            }
            let gap = b.gap(self.done.checked_sub(1).map(|p| &self.rich.blocks[p]), block);
            self.height = b.block(block, 0.0, width, self.height + gap);
            self.done += 1;
        }
        (self.pieces, self.sections) = (b.pieces, b.section);
        for (i, p) in self.pieces.iter().enumerate().skip(first) {
            if let Piece::Passage(p) = p {
                self.places.extend(p.words.iter().map(|(r, w)| (*w, (i, r.clone()))));
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui, id_: Id, area: &R, size: f32) -> Events {
        let mut events = Events::default();
        let theme = ui.theme;
        let wanted = (area.w - 14.0, size, theme.dark);
        if self.made_for != Some(wanted) {
            self.forget_layouts();
            self.made_for = Some(wanted);
            self.reveal = self.mark.is_some();
        }
        if self.done < self.rich.blocks.len() {
            let fonts = ui.fonts.clone();
            let needed = ui.scrolled(id_) + 2.0 * area.h;
            self.build(&fonts, wanted.0, size, &theme, needed);
            ui.keep_moving();
        }
        let all_made = self.done == self.rich.blocks.len();
        let full = self.height + if all_made { 12.0 } else { area.h };
        if ui.over(area) && ui.input.wheel != 0.0 {
            self.look_around = Some(Instant::now());
        }
        let t = ui.touch(id_, area, true, Cursor::Arrow);
        if t.focused {
            for (code, by) in [(key::DOWN, 48.0), (key::UP, -48.0), (key::PAGE_DOWN, area.h * 0.9), (key::PAGE_UP, -area.h * 0.9), (key::HOME, -1e9), (key::END, 1e9)] {
                if ui.key(code) {
                    let now = ui.scrolled(id_);
                    ui.scroll_to(id_, (now + by).min(full), !ui.animate);
                    self.look_around = Some(Instant::now());
                }
            }
        }
        // A word further down waits until its place is known.
        let known = self.mark.is_some_and(|m| self.places.contains_key(&m));
        if (known || all_made) && std::mem::take(&mut self.reveal) && self.look_around.is_none_or(|t| t.elapsed() > Duration::from_secs(4)) {
            if let Some((piece, range)) = self.mark.and_then(|m| self.places.get(&m)) {
                if let Piece::Passage(p) = &self.pieces[*piece] {
                    if let Some(a) = p.layout.areas(range).first() {
                        let (top, bottom, now) = (p.at.1 + a.y, p.at.1 + a.bottom(), ui.scrolled(id_));
                        let ahead = (a.h * 1.5).min(area.h / 3.0);
                        if top < now + 2.0 {
                            ui.scroll_to(id_, top - ahead, !ui.animate);
                        } else if bottom + ahead > now + area.h {
                            ui.scroll_to(id_, bottom + ahead - area.h, !ui.animate);
                        }
                    }
                }
            }
        }
        if t.focused && ui.input.ctrl && !ui.input.alt {
            if ui.key(0x41) {
                self.select_all();
            }
            if ui.key(0x43) {
                self.copy();
            }
        }
        if let Some((mx, my)) = ui.input.mouse {
            let place = self.place_at(mx - area.x, my - area.y + ui.scrolled(id_));
            if t.over && ui.input.pressed && ui.input.clicks < 2 {
                self.selecting = true;
                self.selection = place.map(|p| (p, p));
            } else if self.selecting && ui.input.down {
                self.selection = self.selection.zip(place).map(|((from, _), to)| (from, to));
                // Beyond the edge the text follows.
                let beyond = (my - area.bottom()).max(0.0) - (area.y - my).max(0.0);
                if beyond != 0.0 {
                    let goal = ui.scrolled(id_) + beyond.clamp(-60.0, 60.0) * 0.5;
                    ui.scroll_to(id_, goal, true);
                    ui.keep_moving();
                }
            }
        }
        if !ui.input.down {
            self.selecting = false;
        }
        let offset = ui.scroll_bar(id_, area, full);
        let (ox, oy) = (area.x, area.y - offset);
        let old = ui.canvas.clip(area);
        let fonts = ui.fonts.clone();
        let mark = self.mark.and_then(|m| self.places.get(&m)).cloned();
        let mut toggled = None;
        for (i, piece) in self.pieces.iter().enumerate() {
            let (top, bottom) = piece.span();
            if bottom + oy < area.y - 40.0 || top + oy > area.bottom() + 40.0 {
                continue;
            }
            match piece {
                Piece::Panel(r) => ui.canvas.round(&r.shift(ox, oy), 7.0, if theme.dark { Color::new(0x11151D) } else { Color::new(0xF1F4F9) }),
                Piece::Bar(r) => ui.canvas.round(&r.shift(ox, oy), 1.5, theme.accent.fade(0.55)),
                Piece::Line(r) => ui.canvas.fill(&r.shift(ox, oy), theme.line),
                Piece::Dot(x, y) => ui.canvas.circle(ox + x, oy + y, size * 0.15, theme.muted),
                Piece::Formula(f, x, y) => f.draw(&mut ui.canvas, &fonts, ox + x, oy + y, theme.text),
                Piece::Check(r, done) => {
                    let r = r.shift(ox, oy);
                    ui.canvas.round(&r, 3.0, if *done { theme.accent } else { theme.raised });
                    if *done { ui.icon(icon::CHECK, 11, &r, theme.on_accent) } else { ui.canvas.outline(&r, 3.0, 1.0, theme.muted) }
                }
                Piece::Toggle(section, r, open) => {
                    let r = r.shift(ox, oy);
                    let own = id(("section", section));
                    let t = ui.touch(own, &r.overlap(area), true, Cursor::Hand);
                    if t.over { ui.canvas.round(&r, 6.0, theme.text.fade(0.05)) }
                    let arrow = R::new(r.x + 4.0, r.y, 16.0, r.h);
                    ui.icon(if *open { icon::DOWN } else { "\u{E76C}" }, 11, &arrow, theme.muted);
                    if ui.shows_focus(t.focused) { ui.focus_ring(&r, 6.0) }
                    ui.describe(Node { id: own, role: Role::Button, name: "Section".into(), value: None, area: r, enabled: true, focusable: true, on: Some(*open), number: None });
                    if t.clicked { toggled = Some((*section, !*open)) }
                }
                Piece::Picture(n, about, r) => {
                    let r = r.shift(ox, oy);
                    match &self.pictures[*n] {
                        Picture::Ready(p) => ui.canvas.picture(&r, &p.0, p.1, p.2),
                        state => {
                            ui.canvas.round(&r, 7.0, theme.raised);
                            let mut inner = r.pad(14.0, 0.0);
                            let symbol = inner.take_left(18.0, 10.0);
                            ui.icon(icon::PICTURE, 16, &symbol, theme.muted);
                            let note = match state { Picture::Loading => "loading…", Picture::Failed => "could not be loaded", _ => "not loaded" };
                            ui.canvas.text(&fonts, &format!("{} ({note})", if about.is_empty() { "Picture" } else { about }), Font::sized(size * 0.88), &inner, 0.0, theme.muted);
                        }
                    }
                }
                Piece::Passage(p) => {
                    let (x, y) = (ox + p.at.0, oy + p.at.1);
                    let words = mark.as_ref().filter(|m| m.0 == i).map_or(Vec::new(), |m| p.layout.areas(&m.1));
                    if let Some(first) = words.first() {
                        ui.canvas.fill(&R::new(area.x - 8.0, y + first.y, area.w + 16.0, first.h), theme.accent.fade(if theme.dark { 0.20 } else { 0.12 }));
                    }
                    for a in p.code.iter().flat_map(|r| p.layout.areas(r)) {
                        ui.canvas.round(&R::new(x + a.x - 2.0, y + a.y + 1.0, a.w + 4.0, a.h - 2.0), 4.0, theme.text.fade(0.09));
                    }
                    let chosen = self.selected_in(i, p.text.len() as u32);
                    if !chosen.is_empty() {
                        for a in p.layout.areas(&chosen) {
                            ui.canvas.fill(&R::new(x + a.x, y + a.y, a.w, a.h), theme.accent.fade(0.35));
                        }
                    }
                    let color = match p.ink { Ink::Text | Ink::Strong => theme.text, Ink::Muted => theme.muted };
                    for (n, gx, gy) in ui.canvas.draw(&fonts, &p.layout, x, y, color, false) {
                        if let Some(f) = p.formulas.get(n) {
                            f.draw(&mut ui.canvas, &fonts, gx, gy + f.up, color);
                        }
                    }
                    for a in words {
                        let word = R::new(x + a.x - 1.5, y + a.y, a.w + 3.0, a.h);
                        ui.canvas.round(&word, 4.0, theme.mark);
                        let limit = ui.canvas.clip(&word);
                        ui.canvas.draw(&fonts, &p.layout, x, y, theme.on_mark, true);
                        ui.canvas.unclip(limit);
                    }
                    let Some((mx, my)) = ui.input.mouse.filter(|(mx, my)| ui.over(area) && R::new(x, y, p.size.0, p.size.1).contains(*mx, *my)) else { continue };
                    if !p.links.is_empty() { ui.follow_mouse() }
                    let (lx, ly) = (mx - x, my - y);
                    if !p.layout.covers(lx, ly) {
                        continue;
                    }
                    let at = p.layout.at(lx, ly);
                    if let Some(link) = p.links.iter().find(|l| l.0.start <= at && at <= l.0.end) {
                        let own = id(("link", i, link.0.start));
                        (ui.cursor, ui.memory.hot) = (Cursor::Hand, Some(own));
                        ui.tip(own, &R::new(mx, my, 1.0, 14.0), &link.1);
                        if t.clicked && ui.input.clicks < 2 && !self.has_selection() {
                            events.link = Some(link.1.clone());
                        }
                    }
                    let word = || p.words.iter().find(|w| w.0.start <= at && at <= w.0.end).map(|w| w.1);
                    if ui.input.pressed && ui.input.clicks == 2 {
                        events.word = word();
                    }
                    if ui.input.right_pressed {
                        events.menu = Some(((mx, my), word()));
                    }
                }
            }
        }
        ui.canvas.unclip(old);
        if let Some((section, open)) = toggled {
            self.toggled.insert(section, open);
            self.made_for = None;
            ui.again = true;
        }
        if ui.shows_focus(t.focused) {
            ui.focus_ring(&area.inset(-4.0), 8.0);
        }
        if let (true, true, None, Some(at)) = (t.over, ui.input.right_pressed, &events.menu, ui.input.mouse) {
            events.menu = Some((at, None));
        }
        ui.describe(Node { id: id_, role: Role::Document, name: "Preview".into(), value: Some(self.plain.clone()), area: *area, enabled: true, focusable: true, on: None, number: None });
        events
    }
}

struct Builder<'a> {
    fonts: &'a Fonts,
    size: f32,
    theme: &'a Theme,
    pieces: Vec<Piece>,
    toggled: &'a HashMap<usize, bool>,
    pictures: &'a [Picture],
    section: usize,
}
impl Builder<'_> {
    /// Places blocks one below the other from `y` on and returns where they end.
    fn blocks(&mut self, blocks: &[Block], x: f32, width: f32, y: f32) -> f32 {
        let mut y = y;
        for (i, block) in blocks.iter().enumerate() {
            let gap = self.gap(i.checked_sub(1).map(|p| &blocks[p]), block);
            y = self.block(block, x, width.max(60.0), y + gap);
        }
        y
    }
    /// The space between two blocks.
    fn gap(&self, before: Option<&Block>, block: &Block) -> f32 {
        let s = self.size;
        match (before, block) {
            (None, _) => 0.0,
            (Some(_), Block::Heading(..)) => s * 1.25,
            (Some(Block::Heading(..)), _) => s * 0.45,
            (Some(Block::Item { .. }), Block::Item { .. }) => s * 0.3,
            _ => s * 0.75,
        }
    }
    fn block(&mut self, block: &Block, x: f32, width: f32, y: f32) -> f32 {
        let s = self.size;
        match block {
            Block::Paragraph(t) => self.text(t, Font::sized(s), Ink::Text, x, y, width, Align::Left),
            Block::Heading(level, t) => {
                let factor = [1.65, 1.4, 1.2, 1.06][(*level as usize - 1).min(3)];
                let end = self.text(t, Font::sized(s * factor).bold(), Ink::Strong, x, y, width, Align::Left);
                if *level <= 2 {
                    self.pieces.push(Piece::Line(R::new(x, end + s * 0.3, width, 1.0)));
                    return end + s * 0.3;
                }
                end
            }
            Block::Item { marker, blocks } => {
                let indent = s * 1.7;
                match marker {
                    Marker::Bullet => self.pieces.push(Piece::Dot(x + indent * 0.55, y + s * 0.68)),
                    Marker::Task(done) => self.pieces.push(Piece::Check(R::new(x + s * 0.2, y + s * 0.18, s * 0.98, s * 0.98), *done)),
                    Marker::Number(n, word) => {
                        let text = format!("{n}.");
                        let words = word.map(|w| (0..text.len() as u32, w)).into_iter().collect();
                        let t = Text { text, words, ..Default::default() };
                        self.text(&t, Font::sized(s), Ink::Muted, x, y, indent - s * 0.35, Align::Right);
                    }
                }
                self.blocks(blocks, x + indent, width - indent, y).max(y + s * 1.33)
            }
            Block::Quote(blocks) => {
                let end = self.blocks(blocks, x + s * 1.1, width - s * 1.1, y + 2.0) + 2.0;
                self.pieces.push(Piece::Bar(R::new(x, y, 3.0, end - y)));
                end
            }
            Block::Code(code) => {
                let units: Vec<u16> = code.encode_utf16().collect();
                let layout = Rc::new(self.fonts.layout(&units, Font::sized(s * 0.86).with(Family::Mono), width - s * 1.8, Flow::Wrap));
                let size = layout.size();
                self.pieces.push(Piece::Panel(R::new(x, y, width, size.1 + s * 1.4)));
                self.pieces.push(Piece::Passage(Passage { layout, at: (x + s * 0.9, y + s * 0.7), size, ink: Ink::Text, words: vec![], links: vec![], code: vec![], formulas: vec![], text: units, tex: vec![] }));
                y + size.1 + s * 1.4
            }
            Block::Rule => {
                self.pieces.push(Piece::Line(R::new(x, y + s * 0.4, width, 1.0)));
                y + s * 0.8
            }
            Block::Math(tex) => {
                let mut formula = arrange(self.fonts, &tex::parse(tex), s * 1.12, true);
                if formula.width > width {
                    formula = arrange(self.fonts, &tex::parse(tex), (s * 1.12 * width / formula.width).max(s * 0.5), true);
                }
                let (left, base) = (x + ((width - formula.width) / 2.0).max(0.0), y + formula.up + s * 0.2);
                let end = base + formula.down + s * 0.2;
                self.pieces.push(Piece::Formula(formula, left, base));
                end
            }
            Block::Details { summary, open, blocks } => {
                let section = self.section;
                self.section += 1;
                let open = *self.toggled.get(&section).unwrap_or(open);
                let start = self.pieces.len();
                let head = self.text(summary, Font::sized(s).bold(), Ink::Strong, x + 26.0, y + s * 0.35, width - 34.0, Align::Left) + s * 0.35;
                self.pieces.insert(start, Piece::Toggle(section, R::new(x, y, width, head - y), open));
                if open {
                    self.blocks(blocks, x + 26.0, width - 26.0, head + s * 0.4) + s * 0.3
                } else {
                    // Closed sections still count, so that numbers stay the same when they open.
                    self.section += sections(blocks);
                    head
                }
            }
            Block::Image(n, about) => {
                let place = match self.pictures.get(*n) {
                    Some(Picture::Ready(p)) => {
                        let w = (p.1 as f32).min(width);
                        R::new(x, y, w, w * p.2 as f32 / p.1.max(1) as f32)
                    }
                    _ => R::new(x, y, width.min(420.0), s * 2.7),
                };
                self.pieces.push(Piece::Picture(*n, about.clone(), place));
                place.bottom()
            }
            Block::Footnote { number, blocks } => {
                let t = Text { text: format!("{number}."), ..Default::default() };
                let small = std::mem::replace(&mut self.size, s * 0.88);
                self.text(&t, Font::sized(self.size), Ink::Muted, x, y, s * 1.3, Align::Right);
                let end = self.blocks(blocks, x + s * 1.7, width - s * 1.7, y);
                self.size = small;
                end
            }
            Block::Table { align, rows } => self.table(align, rows, x, width, y),
        }
    }
    fn table(&mut self, align: &[Align], rows: &[Vec<Text>], x: f32, width: f32, y: f32) -> f32 {
        let s = self.size;
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
        let pad = s * 0.6;
        // Columns get the width they would like, scaled down together when that is too much.
        let wish: Vec<f32> = (0..columns)
            .map(|c| {
                let needs = |t: &Text| self.fonts.width(&t.text, Font::sized(s * 0.94).bold()) + t.formulas.iter().map(|f| arrange(self.fonts, &tex::parse(&f.1), s * 0.94, false).width).sum::<f32>();
                rows.iter().filter_map(|r| r.get(c)).map(needs).fold(s * 2.0, f32::max).min(width * 0.6) + 2.0 * pad
            })
            .collect();
        let total: f32 = wish.iter().sum();
        let factor = if total > width { width / total } else { (width / total).min(1.25) };
        let widths: Vec<f32> = wish.iter().map(|w| w * factor).collect();
        let full: f32 = widths.iter().sum();
        let mut top = y;
        for (n, row) in rows.iter().enumerate() {
            let start = self.pieces.len();
            let font = if n == 0 { Font::sized(s * 0.94).bold() } else { Font::sized(s * 0.94) };
            let (mut left, mut bottom) = (x, top + s * 1.4);
            for (c, w) in widths.iter().enumerate() {
                if let Some(t) = row.get(c) {
                    let end = self.text(t, font, Ink::Text, left + pad, top + s * 0.4, w - 2.0 * pad, align.get(c).copied().unwrap_or_default());
                    bottom = bottom.max(end + s * 0.4);
                }
                left += w;
            }
            if n == 0 {
                self.pieces.insert(start, Piece::Panel(R::new(x, top, full, bottom - top)));
            }
            self.pieces.push(Piece::Line(R::new(x, bottom, full, 1.0)));
            top = bottom + 1.0;
        }
        top
    }
    /// Places one text and returns its bottom edge.
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, t: &Text, font: Font, ink: Ink, x: f32, y: f32, width: f32, align: Align) -> f32 {
        let units: Vec<u16> = t.text.encode_utf16().collect();
        let layout = self.fonts.layout(&units, font, width, Flow::Wrap);
        let size = font.size();
        let (mut code, mut formulas) = (Vec::new(), Vec::new());
        for (range, style) in &t.styles {
            if style.raised || style.lowered {
                let part = String::from_utf16_lossy(&units[range.start as usize..range.end as usize]);
                let part = Some(Box::new(Math::Text(part)));
                let (above, below) = if style.raised { (part, None) } else { (None, part) };
                let f = arrange(self.fonts, &Math::Script { base: Box::new(Math::Row(vec![])), above, below }, size, false);
                layout.reserve(range, formulas.len(), f.width, f.height(), f.up);
                formulas.push(f);
                continue;
            }
            let mut f = font;
            if style.bold { f = f.bold() }
            if style.italic { f = f.slanted() }
            if style.code {
                f = Font::sized(size * 0.9).with(Family::Mono);
                code.push(range.clone());
            }
            layout.set_font(self.fonts, range, f);
            if style.strike { layout.strike(range) }
        }
        for (at, tex) in &t.formulas {
            let f = arrange(self.fonts, &tex::parse(tex), size, false);
            layout.reserve(&(*at..at + 1), formulas.len(), f.width + size * 0.1, f.height(), f.up);
            formulas.push(f);
        }
        for (range, _) in &t.links {
            layout.set_color(range, if self.theme.dark { Color::new(0x86B4FF) } else { self.theme.accent });
            layout.underline(range);
        }
        layout.align(match align { Align::Left => 0.0, Align::Center => 0.5, Align::Right => 1.0 });
        let h = layout.size().1;
        self.pieces.push(Piece::Passage(Passage { layout: Rc::new(layout), at: (x, y), size: (width, h), ink, words: t.words.clone(), links: t.links.clone(), code, formulas, text: units, tex: t.formulas.clone() }));
        y + h
    }
}
fn sections(blocks: &[Block]) -> usize {
    blocks.iter().map(|b| match b {
        Block::Details { blocks, .. } => 1 + sections(blocks),
        Block::Item { blocks, .. } | Block::Quote(blocks) | Block::Footnote { blocks, .. } => sections(blocks),
        _ => 0,
    }).sum()
}
