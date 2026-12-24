//! Turns Markdown into plain blocks for the preview. HTML is only read for a few harmless tags and never executed;
//! scripts are removed before anything else happens.
use crate::speech_text::{mask_unsafe_blocks, words_in, Document};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rich {
    pub blocks: Vec<Block>,
    /// Addresses of remote pictures, which are only loaded after consent.
    pub images: Vec<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Paragraph(Text),
    Heading(u8, Text),
    Item { marker: Marker, blocks: Vec<Block> },
    Quote(Vec<Block>),
    Code(String),
    /// The first row is the header.
    Table { align: Vec<Align>, rows: Vec<Vec<Text>> },
    Rule,
    Math(String),
    /// A section that can be opened and closed.
    Details { summary: Text, open: bool, blocks: Vec<Block> },
    /// A remote picture: its number in `Rich::images` and its description.
    Image(usize, String),
    Footnote { number: usize, blocks: Vec<Block> },
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Marker {
    Bullet,
    /// A number and the spoken word it belongs to.
    Number(u64, Option<usize>),
    Task(bool),
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub raised: bool,
    pub lowered: bool,
}
/// Text with styles. All ranges are UTF-16 units of `text`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Text {
    pub text: String,
    pub styles: Vec<(Range<u32>, Style)>,
    pub links: Vec<(Range<u32>, String)>,
    /// Which spoken word each part of the text is.
    pub words: Vec<(Range<u32>, usize)>,
    /// Formulas inside the text; each takes the place of one character.
    pub formulas: Vec<(u32, String)>,
}
impl Text {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.formulas.is_empty()
    }
}
/// Stands in the text where a formula is drawn.
const PLACE: char = '\u{FFFC}';

/// Links may only open these kinds of addresses.
pub fn is_safe_link(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    ["https://", "http://", "mailto:"].iter().any(|p| lower.starts_with(p)) && !lower.contains(char::is_control)
}
fn is_safe_image(url: &str) -> bool {
    let rest = url.trim().to_ascii_lowercase();
    rest.strip_prefix("https://").is_some_and(|r| !r.split('/').next().unwrap_or("").contains('@') && !r.contains(char::is_whitespace))
}

pub fn parse(source: &str, spoken: &Document) -> Rich {
    let masked = mask_unsafe_blocks(source, true);
    let options = Options::ENABLE_TABLES | Options::ENABLE_FOOTNOTES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_MATH;
    let mut b = Builder { source: &masked, spoken, positions: Positions::new(source), rich: Rich::default(), open: vec![Open::new(Kind::Root)], text: Text::default(), length: 0, style: Style::default(), bold: 0, link: None, notes: Vec::new(), picture: None, code: None, code_text: String::new() };
    for (event, range) in Parser::new_ext(&masked, options).into_offset_iter() {
        b.event(event, range);
    }
    b.finish()
}

/// Converts byte positions to UTF-16 positions with a sparse table.
struct Positions<'a> {
    text: &'a str,
    marks: Vec<u32>,
}
const STEP: usize = 256;
impl<'a> Positions<'a> {
    fn new(text: &'a str) -> Self {
        let mut marks = vec![0];
        let mut units = 0;
        for (i, c) in text.char_indices() {
            while i >= marks.len() * STEP {
                marks.push(units);
            }
            units += c.len_utf16() as u32;
        }
        Positions { text, marks }
    }
    fn at(&self, byte: usize) -> u32 {
        let mark = (byte / STEP).min(self.marks.len() - 1);
        let mut start = mark * STEP;
        while !self.text.is_char_boundary(start) {
            start += 1;
        }
        // The mark was taken at the first character at or after its position.
        self.marks[mark] + self.text.get(start..byte).map_or(0, |t| t.encode_utf16().count() as u32)
    }
}

enum Kind {
    Root,
    List(Option<u64>),
    Item(Marker),
    Quote,
    Details { summary: Text, open: bool },
    Table(Vec<Align>, Vec<Vec<Text>>),
    Footnote(usize),
}
struct Open {
    kind: Kind,
    blocks: Vec<Block>,
}
impl Open {
    fn new(kind: Kind) -> Open {
        Open { kind, blocks: Vec::new() }
    }
}
struct Builder<'a> {
    source: &'a str,
    spoken: &'a Document,
    positions: Positions<'a>,
    rich: Rich,
    open: Vec<Open>,
    text: Text,
    /// Length of `text` in UTF-16 units.
    length: u32,
    style: Style,
    bold: u32,
    link: Option<(u32, String)>,
    notes: Vec<String>,
    /// A picture whose description is being collected.
    picture: Option<(String, u32)>,
    code: Option<()>,
    code_text: String,
}
impl Builder<'_> {
    fn top(&mut self) -> &mut Open {
        self.open.last_mut().expect("the root stays open")
    }
    fn add(&mut self, block: Block) {
        self.top().blocks.push(block);
    }
    fn take_text(&mut self) -> Text {
        self.length = 0;
        let mut t = std::mem::take(&mut self.text);
        t.styles.retain(|s| !s.0.is_empty());
        t
    }
    /// Ends the running paragraph, if there is one.
    fn end_paragraph(&mut self) {
        let t = self.take_text();
        if !t.is_empty() {
            self.add(Block::Paragraph(t));
        }
    }
    fn close(&mut self) {
        self.end_paragraph();
        if self.open.len() < 2 {
            return;
        }
        let done = self.open.pop().expect("checked");
        match done.kind {
            Kind::Root | Kind::List(_) => self.top().blocks.extend(done.blocks),
            Kind::Item(marker) => self.add(Block::Item { marker, blocks: done.blocks }),
            Kind::Quote => self.add(Block::Quote(done.blocks)),
            Kind::Details { summary, open } => self.add(Block::Details { summary, open, blocks: done.blocks }),
            Kind::Table(align, rows) => self.add(Block::Table { align, rows }),
            Kind::Footnote(number) => self.add(Block::Footnote { number, blocks: done.blocks }),
        }
    }
    /// Appends text. `at` is its place in the source, when it stands there letter for letter.
    fn push(&mut self, text: &str, at: Option<usize>) {
        let from = self.length;
        if let Some(at) = at.filter(|a| self.source.get(*a..*a + text.len()) == Some(text)) {
            let mut units = Positions::new(text);
            units.text = text;
            for word in words_in(text) {
                let place = self.positions.at(at + word.start);
                let index = self.spoken.words.partition_point(|w| w.source.end <= place);
                if self.spoken.words.get(index).is_some_and(|w| w.source.start < place + word.len() as u32) {
                    self.text.words.push((from + units.at(word.start)..from + units.at(word.end), index));
                }
            }
        }
        self.text.text.push_str(text);
        self.length += text.encode_utf16().count() as u32;
        let style = Style { bold: self.bold > 0 || self.style.bold, ..self.style };
        if style != Style::default() {
            self.text.styles.push((from..self.length, style));
        }
    }
    fn formula(&mut self, tex: &str) {
        self.text.formulas.push((self.length, tex.trim().into()));
        self.text.text.push(PLACE);
        self.length += 1;
    }
    fn note(&mut self, label: &str) -> usize {
        self.notes.iter().position(|n| n == label).unwrap_or_else(|| {
            self.notes.push(label.into());
            self.notes.len() - 1
        }) + 1
    }

    fn event(&mut self, event: Event, range: Range<usize>) {
        match event {
            Event::Start(tag) => self.start(tag, range),
            Event::End(tag) => self.end(tag),
            Event::Text(t) if self.code.is_some() => self.code_text.push_str(&t),
            Event::Text(t) => self.push(&t, Some(range.start)),
            Event::Code(t) => {
                let before = std::mem::replace(&mut self.style.code, true);
                self.push(&t, None);
                self.style.code = before;
            }
            Event::InlineMath(t) => self.formula(&t),
            Event::DisplayMath(t) => {
                self.end_paragraph();
                self.add(Block::Math(t.trim().into()));
            }
            Event::SoftBreak => self.push(" ", None),
            Event::HardBreak => self.push("\n", None),
            Event::Rule => self.add(Block::Rule),
            Event::TaskListMarker(done) => {
                if let Some(Open { kind: Kind::Item(marker), .. }) = self.open.iter_mut().rev().find(|o| matches!(o.kind, Kind::Item(_))) {
                    *marker = Marker::Task(done);
                }
            }
            Event::FootnoteReference(label) => {
                let number = self.note(&label);
                let before = std::mem::replace(&mut self.style.raised, true);
                self.push(&number.to_string(), None);
                self.style.raised = before;
            }
            Event::Html(html) | Event::InlineHtml(html) => self.html(&html, range.start),
        }
    }
    fn start(&mut self, tag: Tag, range: Range<usize>) {
        match tag {
            Tag::Paragraph | Tag::HtmlBlock | Tag::TableHead | Tag::TableRow => {
                if let (Tag::TableHead | Tag::TableRow, Kind::Table(_, rows)) = (tag, &mut self.top().kind) {
                    rows.push(Vec::new());
                }
            }
            Tag::Heading { .. } => self.end_paragraph(),
            Tag::BlockQuote(_) => { self.end_paragraph(); self.open.push(Open::new(Kind::Quote)) }
            Tag::CodeBlock(kind) => {
                self.end_paragraph();
                let _: CodeBlockKind = kind;
                self.code = Some(());
            }
            Tag::List(first) => { self.end_paragraph(); self.open.push(Open::new(Kind::List(first))) }
            Tag::Item => {
                self.end_paragraph();
                let place = self.source[range.start..].bytes().take_while(|b| b.is_ascii_whitespace()).count();
                let word = self.positions.at(range.start + place);
                let index = self.spoken.words.binary_search_by_key(&word, |w| w.source.start).ok();
                let marker = match &mut self.top().kind {
                    Kind::List(Some(n)) => { *n += 1; Marker::Number(*n - 1, index) }
                    _ => Marker::Bullet,
                };
                self.open.push(Open::new(Kind::Item(marker)));
            }
            Tag::FootnoteDefinition(label) => {
                self.end_paragraph();
                let number = self.note(&label);
                self.open.push(Open::new(Kind::Footnote(number)));
            }
            Tag::Table(align) => {
                self.end_paragraph();
                use pulldown_cmark::Alignment::*;
                let align = align.iter().map(|a| match a { Center => Align::Center, Right => Align::Right, _ => Align::Left }).collect();
                self.open.push(Open::new(Kind::Table(align, Vec::new())));
            }
            Tag::Emphasis => self.style.italic = true,
            Tag::Strong => self.bold += 1,
            Tag::Strikethrough => self.style.strike = true,
            Tag::Superscript => self.style.raised = true,
            Tag::Subscript => self.style.lowered = true,
            Tag::Link { dest_url, .. } => self.link = Some((self.length, dest_url.to_string())),
            Tag::Image { dest_url, .. } => self.picture = Some((dest_url.to_string(), self.length)),
            _ => {}
        }
    }
    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::HtmlBlock => self.end_paragraph(),
            TagEnd::Heading(level) => {
                let text = self.take_text();
                self.add(Block::Heading(match level { HeadingLevel::H1 => 1, HeadingLevel::H2 => 2, HeadingLevel::H3 => 3, _ => 4 }, text));
            }
            TagEnd::CodeBlock => {
                self.code = None;
                let text = std::mem::take(&mut self.code_text);
                self.add(Block::Code(text.trim_end().into()));
            }
            TagEnd::BlockQuote(_) | TagEnd::List(_) | TagEnd::Item | TagEnd::FootnoteDefinition | TagEnd::Table => self.close(),
            TagEnd::TableCell => {
                let text = self.take_text();
                if let Kind::Table(_, rows) = &mut self.top().kind {
                    if let Some(row) = rows.last_mut() {
                        row.push(text);
                    }
                }
            }
            TagEnd::Emphasis => self.style.italic = false,
            TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
            TagEnd::Strikethrough => self.style.strike = false,
            TagEnd::Superscript => self.style.raised = false,
            TagEnd::Subscript => self.style.lowered = false,
            TagEnd::Link => {
                if let Some((from, url)) = self.link.take().filter(|l| is_safe_link(&l.1)) {
                    self.text.links.push((from..self.length, url));
                }
            }
            TagEnd::Image => {
                let Some((url, from)) = self.picture.take() else { return };
                // The description was collected as text; cut it out again.
                let start: usize = self.text.text.char_indices().scan(0, |n, (i, c)| { let at = *n; *n += c.len_utf16() as u32; Some((at, i)) }).find(|p| p.0 >= from).map_or(self.text.text.len(), |p| p.1);
                let description = self.text.text.split_off(start).trim().to_string();
                self.length = from;
                self.text.words.retain(|w| w.0.end <= from);
                self.text.styles.retain(|s| s.0.end <= from);
                if is_safe_image(&url) {
                    self.end_paragraph();
                    self.rich.images.push(url);
                    self.add(Block::Image(self.rich.images.len() - 1, description));
                } else {
                    self.push(&format!("[Picture not available: {description}]"), None);
                }
            }
            _ => {}
        }
    }
    /// Reads HTML word by word: a few tags change the look, all others are dropped, text is kept.
    fn html(&mut self, html: &str, at: usize) {
        let mut rest = html;
        while !rest.is_empty() {
            let place = at + html.len() - rest.len();
            if let Some(end) = rest.strip_prefix("<!--").map(|r| r.find("-->").map_or(rest.len(), |i| i + 7)) {
                rest = &rest[end..];
                continue;
            }
            let is_tag = rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/') && rest.starts_with('<');
            if let Some(end) = rest.find('>').filter(|_| is_tag) {
                let inside = &rest[1..end];
                let closing = inside.starts_with('/');
                let name: String = inside.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
                rest = &rest[end + 1..];
                self.html_tag(&name, closing, inside);
                continue;
            }
            let end = rest[1..].find('<').map_or(rest.len(), |i| i + 1);
            let text = &rest[..end];
            rest = &rest[end..];
            let shown = text.trim_matches('\n');
            if !shown.trim().is_empty() {
                let lead = text.len() - text.trim_start_matches('\n').len();
                self.push(shown, Some(place + lead));
            }
        }
    }
    fn html_tag(&mut self, name: &str, closing: bool, whole: &str) {
        match name {
            "br" => self.push("\n", None),
            "b" | "strong" => self.bold = if closing { self.bold.saturating_sub(1) } else { self.bold + 1 },
            "i" | "em" => self.style.italic = !closing,
            "s" | "del" => self.style.strike = !closing,
            "code" | "kbd" | "samp" => self.style.code = !closing,
            "sup" => self.style.raised = !closing,
            "sub" => self.style.lowered = !closing,
            "p" | "div" | "blockquote" | "li" | "h1" | "h2" | "h3" | "h4" => self.end_paragraph(),
            "hr" => { self.end_paragraph(); self.add(Block::Rule) }
            "details" if closing => {
                self.end_paragraph();
                while self.open.len() > 1 && !matches!(self.top().kind, Kind::Details { .. }) && self.open.iter().any(|o| matches!(o.kind, Kind::Details { .. })) {
                    self.close();
                }
                if matches!(self.top().kind, Kind::Details { .. }) {
                    self.close();
                }
            }
            "details" => {
                self.end_paragraph();
                let open = whole.split_whitespace().any(|w| w.eq_ignore_ascii_case("open"));
                self.open.push(Open::new(Kind::Details { summary: Text::default(), open }));
            }
            "summary" if closing => {
                let text = self.take_text();
                if let Kind::Details { summary, .. } = &mut self.top().kind {
                    *summary = text;
                }
            }
            "summary" => self.end_paragraph(),
            _ => {}
        }
    }
    fn finish(mut self) -> Rich {
        while self.open.len() > 1 {
            self.close();
        }
        self.end_paragraph();
        let mut blocks = std::mem::take(&mut self.top().blocks);
        // Footnotes belong at the end, in the order they are mentioned.
        let mut notes: Vec<Block> = blocks.extract_if(.., |b| matches!(b, Block::Footnote { .. })).collect();
        notes.sort_by_key(|b| if let Block::Footnote { number, .. } = b { *number } else { 0 });
        if !notes.is_empty() {
            blocks.push(Block::Rule);
            blocks.extend(notes);
        }
        Rich { blocks, images: self.rich.images }
    }
}

/// Every piece of text in reading order.
pub fn texts(blocks: &[Block]) -> Vec<&Text> {
    let mut found = Vec::new();
    for b in blocks {
        match b {
            Block::Paragraph(t) | Block::Heading(_, t) => found.push(t),
            Block::Item { blocks, .. } | Block::Quote(blocks) | Block::Footnote { blocks, .. } => found.extend(texts(blocks)),
            Block::Details { summary, blocks, .. } => {
                found.push(summary);
                found.extend(texts(blocks));
            }
            Block::Table { rows, .. } => found.extend(rows.iter().flatten()),
            Block::Code(_) | Block::Rule | Block::Math(_) | Block::Image(..) => {}
        }
    }
    found
}
