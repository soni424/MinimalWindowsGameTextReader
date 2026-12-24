//! Turns editable text into what a voice should say, remembering where every spoken word came from.
//!
//! All offsets are UTF-16 units, because that is what the text view, Windows speech and SAPI all count in.
use regex::Regex;
use std::{collections::BTreeMap, ops::Range, sync::LazyLock};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}
impl Span {
    pub fn new(start: u32, end: u32) -> Self {
        Span { start, end }
    }
}
/// A word or sentence: where it is in the spoken text and where it is in the source text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Piece {
    pub spoken: Span,
    pub source: Span,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pause {
    pub spoken: u32,
    pub source: u32,
    pub ms: u32,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub source: String,
    pub spoken: String,
    pub words: Vec<Piece>,
    pub sentences: Vec<Piece>,
    pub pauses: Vec<Pause>,
}
impl Document {
    /// The first word that ends after a source position; `words.len()` when there is none.
    pub fn word_at(&self, source_offset: u32) -> usize {
        self.words.partition_point(|w| w.source.end <= source_offset)
    }
    pub fn sentence_at(&self, source_offset: u32) -> usize {
        self.sentences.partition_point(|s| s.source.start <= source_offset).saturating_sub(1)
    }
    /// The word range that belongs to the sentence containing `word`.
    pub fn sentence_words(&self, word: usize) -> Range<usize> {
        let Some(w) = self.words.get(word) else { return self.words.len()..self.words.len() };
        let s = self.sentences[self.sentences.partition_point(|s| s.spoken.end < w.spoken.end).min(self.sentences.len() - 1)];
        self.words.partition_point(|w| w.spoken.start < s.spoken.start)..self.words.partition_point(|w| w.spoken.end <= s.spoken.end)
    }
}

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).expect("built-in pattern"));
    };
}
pattern!(WORD, r"\w+(?:[\-'’]\w+)*");
pattern!(BULLET, r"^\s*(?:[-+*•◦▪‣⁃∙·●○■□◆◇▶►–—]\s+(?:\[[ xX]\]\s+)?|(?:\d{1,3}|[A-Za-z])[.)]\s+)");
pattern!(ORDERED, r"^\s*(\d{1,3})[.)]\s+");
pattern!(HEADING, r"^\s{0,3}#{1,6}\s+");
pattern!(RULE, r"^\s*(?:-{3,}|\*{3,}|_{3,})\s*$");
pattern!(TABLE_RULE, r"^\s*\|?\s*:?-{3,}:?\s*(?:\|\s*:?-{3,}:?\s*)+\|?$|^\s*\[[^\]^][^\]]*\]:\s+\S+");
pattern!(FOOTNOTE, r"^\s*\[\^[^\]]+\]:\s*");
pattern!(QUOTE, r"^(?:\s{0,3}>\s?)+");
pattern!(LABEL, r"^(?:\*\*|__|\*|_)?[^:\n.!?]{1,80}:(?:\*\*|__|\*|_)?[ \t]+");
pattern!(MARKDOWN, r"(?m)^\s{0,3}(?:#{1,6}\s|>\s|[-+*]\s|\d+[.)]\s|\|.+\|\s*$)|\*\*[^*]+\*\*|\[[^\]]+\]\([^)]+\)|```|\$\$|\[\^[^\]]+\]:");
pattern!(BLOCK_TAG, r"(?i)^</?(?:details|summary|p|br|div|li|td|th|blockquote)\b");
pattern!(ENTITY, r"^&(?:#\d+|#x[0-9a-fA-F]+|[A-Za-z]+);");

/// Words as the reader sees them: letters and digits, with inner apostrophes and hyphens. Byte ranges.
pub fn words_in(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    WORD.find_iter(text).map(|m| m.range())
}
pub fn looks_like_markdown(text: &str) -> bool {
    MARKDOWN.is_match(text)
}

/// Where script-like blocks are. They are neither narrated nor shown.
fn unsafe_blocks(source: &str) -> Vec<Range<usize>> {
    const TAGS: [&str; 5] = ["script", "style", "iframe", "object", "form"];
    let lower = source.to_ascii_lowercase();
    let (mut found, mut at) = (Vec::new(), 0);
    while let Some(open) = lower[at..].find('<').map(|i| at + i) {
        at = open + 1;
        let Some(tag) = TAGS.iter().find(|t| lower[at..].starts_with(**t) && !lower[at + t.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_')) else { continue };
        let Some(body) = lower[at..].find('>').map(|i| at + i + 1) else { continue };
        let mut from = body;
        while let Some(close) = lower[from..].find("</").map(|i| from + i) {
            from = close + 2;
            let Some(rest) = lower[from..].strip_prefix(tag).map(str::trim_start) else { continue };
            if rest.starts_with('>') {
                at = lower.len() - rest.len() + 1;
                found.push(open..at);
                break;
            }
        }
    }
    found
}
/// Blanks script-like blocks, keeping line breaks and byte positions. With `comment` they become an empty HTML comment,
/// because a long run of spaces would mean "code" in Markdown.
pub fn mask_unsafe_blocks(source: &str, comment: bool) -> std::borrow::Cow<'_, str> {
    let blocks = unsafe_blocks(source);
    if blocks.is_empty() {
        return source.into();
    }
    let mut bytes = source.as_bytes().to_vec();
    for block in blocks {
        bytes[block.clone()].iter_mut().filter(|b| !matches!(b, b'\r' | b'\n')).for_each(|b| *b = b' ');
        if comment {
            bytes[block.start..block.start + 4].copy_from_slice(b"<!--");
            bytes[block.end - 3..block.end].copy_from_slice(b"-->");
        }
    }
    // Whole characters were replaced, so this cannot fail; the fallback hides everything rather than nothing.
    String::from_utf8(bytes).unwrap_or_default().into()
}

pub fn cardinal(value: u32) -> String {
    const ONES: [&str; 20] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
    const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let v = value as usize;
    match v {
        0..=19 => ONES[v].into(),
        20..=99 if v.is_multiple_of(10) => TENS[v / 10].into(),
        20..=99 => format!("{}-{}", TENS[v / 10], ONES[v % 10]),
        100..=999 if v.is_multiple_of(100) => format!("{} hundred", ONES[v / 100]),
        100..=999 => format!("{} hundred {}", ONES[v / 100], cardinal(value % 100)),
        _ => value.to_string(),
    }
}
/// Decodes one `&name;` or `&#1;` with the Markdown parser's own table.
pub fn decode_entity(entity: &str) -> String {
    let mut text = String::new();
    for event in pulldown_cmark::Parser::new(entity) {
        if let pulldown_cmark::Event::Text(t) = event {
            text.push_str(&t);
        }
    }
    if text.is_empty() { entity.into() } else { text }
}

/// Each character with the UTF-16 position it came from, or `NONE` for text that was added for the voice.
type Mapped = (char, u32);
const NONE: u32 = u32::MAX;

pub fn prepare(source: &str, markdown: bool) -> Document {
    let masked = if markdown { mask_unsafe_blocks(source, false) } else { source.into() };
    let mut out = Output::default();
    let mut position = Utf16::new(source);
    let (mut fence, mut math, mut at) = (false, false, 0);
    for raw in masked.split_inclusive('\n') {
        let start_byte = at;
        at += raw.len();
        let line = raw.trim_end_matches(['\r', '\n']);
        // Quote marks go first, so a heading or list inside a quote is still recognised.
        let quote = if markdown { QUOTE.find(line).map_or(0, |m| m.end()) } else { 0 };
        let (start_byte, line) = (start_byte + quote, &line[quote..]);
        let stripped = line.trim();
        if markdown && (stripped.starts_with("```") || stripped.starts_with("~~~")) {
            out.flush();
            fence = !fence;
            continue;
        }
        if fence {
            continue;
        }
        if markdown && stripped.starts_with("$$") {
            out.flush();
            math = !(math || stripped.ends_with("$$") && stripped.len() > 2);
            continue;
        }
        if math {
            continue;
        }
        if stripped.is_empty() || RULE.is_match(line) || markdown && TABLE_RULE.is_match(line) {
            out.flush();
            continue;
        }
        let length = |found: Option<regex::Match>| found.map(|m| m.end());
        let heading = markdown.then(|| length(HEADING.find(line))).flatten();
        let bullet = length(BULLET.find(line));
        let footnote = markdown.then(|| length(FOOTNOTE.find(line))).flatten();
        let table = markdown && line.matches('|').count() >= 2;
        let block = heading.is_some() || bullet.is_some() || footnote.is_some() || table;
        if block {
            out.flush();
        }
        let prefix = heading.or(bullet).or(footnote).unwrap_or(0);
        let mapped: Vec<Mapped> = line.char_indices().map(|(i, c)| (c, position.at(start_byte + i))).collect();
        let body = &mapped[line[..prefix].chars().count()..];
        let body_start = body.first().map_or_else(|| position.at(start_byte + line.len()), |m| m.1);
        if !out.segment.is_empty() {
            out.segment.push((' ', body_start));
        }
        if let Some(number) = bullet.and_then(|_| ORDERED.captures(line)).and_then(|c| c.get(1)) {
            let first = mapped[line[..number.start()].chars().count()].1;
            let label = cardinal(number.as_str().parse().unwrap_or(0)) + ":";
            let last = label.len() - 2;
            out.segment.extend(label.chars().enumerate().map(|(i, c)| (c, first + if i >= last { number.len() as u32 - 1 } else { 0 })));
            out.segment.push((' ', body_start));
        }
        if markdown { inline(body, &mut out.segment) } else { out.segment.extend_from_slice(body) }
        if block {
            out.flush();
        }
    }
    out.flush();
    out.finish(source)
}

/// Converts increasing byte positions to UTF-16 positions without a table for the whole text.
struct Utf16<'a> {
    text: &'a str,
    byte: usize,
    units: u32,
}
impl<'a> Utf16<'a> {
    fn new(text: &'a str) -> Self {
        Utf16 { text, byte: 0, units: 0 }
    }
    fn at(&mut self, byte: usize) -> u32 {
        while self.byte < byte {
            let Some(c) = self.text[self.byte..].chars().next() else { break };
            self.byte += c.len_utf8();
            self.units += c.len_utf16() as u32;
        }
        self.units
    }
}

#[derive(Default)]
struct Output {
    text: Vec<Mapped>,
    segment: Vec<Mapped>,
}
impl Output {
    fn flush(&mut self) {
        let segment = std::mem::take(&mut self.segment);
        let pause = |c: char| matches!(c, '.' | ',' | '!' | '?' | '…' | ';' | ':');
        let mut first = true;
        for token in segment.split(|m| m.0.is_whitespace()).filter(|t| !t.is_empty()) {
            let joined = !std::mem::take(&mut first) && token.iter().all(|m| pause(m.0));
            if !self.text.is_empty() && !joined {
                self.text.push((' ', NONE));
            }
            self.text.extend_from_slice(token);
        }
        if first {
            return;
        }
        let tail = self.text.iter().rev().map(|m| m.0).find(|c| !matches!(c, '"' | '\'' | '”' | '’' | ']' | ')' | '}'));
        if !tail.is_some_and(pause) {
            self.text.push(('.', NONE));
        }
    }
    fn finish(self, source: &str) -> Document {
        let spoken: String = self.text.iter().map(|m| m.0).collect();
        let mut words = Vec::new();
        let (mut index, mut byte, mut units) = (0, 0, 0u32);
        for m in WORD.find_iter(&spoken) {
            while byte < m.start() {
                byte += self.text[index].0.len_utf8();
                units += self.text[index].0.len_utf16() as u32;
                index += 1;
            }
            let (from, begin) = (units, index);
            while byte < m.end() {
                byte += self.text[index].0.len_utf8();
                units += self.text[index].0.len_utf16() as u32;
                index += 1;
            }
            let mut origins = self.text[begin..index].iter().filter(|o| o.1 != NONE);
            if let Some(first) = origins.next() {
                let last = origins.next_back().unwrap_or(first);
                words.push(Piece { spoken: Span::new(from, units), source: Span::new(first.1, last.1 + last.0.len_utf16() as u32) });
            }
        }
        let sentences = sentences(&spoken, &words);
        let pauses = pauses(source, &words);
        Document { source: source.into(), spoken, words, sentences, pauses }
    }
}

/// Removes inline Markdown and HTML from one line, keeping the origin of each remaining character.
fn inline(line: &[Mapped], out: &mut Vec<Mapped>) {
    let find = |from: usize, c: char| line.get(from..).and_then(|l| l.iter().position(|m| m.0 == c)).map(|i| from + i);
    let starts = |at: usize, text: &str| text.chars().enumerate().all(|(k, c)| line.get(at + k).is_some_and(|m| m.0 == c));
    let find_text = |from: usize, text: &str| (from..line.len()).find(|&i| starts(i, text));
    let begin = out.len();
    let mut i = 0;
    while i < line.len() {
        let (c, origin) = line[i];
        if starts(i, "<!--") {
            i = find_text(i + 4, "-->").map_or(line.len(), |end| end + 3);
            continue;
        }
        if c == '<' {
            if let Some(end) = find(i + 1, '>') {
                let tag: String = line[i..=end].iter().map(|m| m.0).collect();
                if BLOCK_TAG.is_match(&tag) && out.len() > begin && !out[out.len() - 1].0.is_whitespace() {
                    out.push((' ', origin));
                }
                i = end + 1;
                continue;
            }
        }
        if c == '`' {
            let count = line[i..].iter().take_while(|m| m.0 == '`').count();
            if let Some(end) = find_text(i + count, &"`".repeat(count)) {
                i = end + count;
                continue;
            }
        }
        if c == '$' {
            if let Some(end) = find(i + 1, '$') {
                i = end + 1;
                continue;
            }
        }
        if c == '&' {
            let near: String = line[i..].iter().take(40).map(|m| m.0).collect();
            if let Some(entity) = ENTITY.find(&near) {
                out.extend(decode_entity(entity.as_str()).chars().map(|c| (c, origin)));
                i += entity.as_str().chars().count();
                continue;
            }
        }
        if c == '[' || starts(i, "![") {
            let start = i + if c == '!' { 2 } else { 1 };
            let end = find(start, ']');
            if let Some(end) = end {
                let open = line.get(end + 1).map(|m| m.0).filter(|c| matches!(c, '(' | '['));
                if let Some(close) = open.and_then(|o| find(end + 2, if o == '(' { ')' } else { ']' })) {
                    inline(&line[start..end], out);
                    i = close + 1;
                    continue;
                }
                if starts(i, "[^") {
                    i = end + 1;
                    continue;
                }
            }
        }
        if c == '\\' && i + 1 < line.len() {
            i += 1;
        }
        if !matches!(line[i].0, '*' | '_' | '~' | '|') {
            out.push(line[i]);
        }
        i += 1;
    }
}

fn sentences(spoken: &str, words: &[Piece]) -> Vec<Piece> {
    let mut position = Bytes::new(spoken);
    let ranges: Vec<Range<usize>> = words.iter().map(|w| position.at(w.spoken.start)..position.at(w.spoken.end)).collect();
    let (mut found, mut first) = (Vec::new(), 0);
    for (i, word) in words.iter().enumerate() {
        let last = match ranges.get(i + 1) {
            Some(next) => ends_sentence(&spoken[ranges[i].clone()], &spoken[ranges[i].end..next.start], &spoken[next.clone()]),
            None => true,
        };
        if last {
            found.push(Piece { spoken: Span::new(words[first].spoken.start, word.spoken.end), source: Span::new(words[first].source.start, word.source.end) });
            first = i + 1;
        }
    }
    found
}
/// Whether the marks between two words end a sentence.
fn ends_sentence(word: &str, between: &str, next: &str) -> bool {
    const ABBREVIATIONS: [&str; 10] = ["mr", "mrs", "ms", "dr", "prof", "sr", "jr", "st", "vs", "etc"];
    let Some(start) = between.find(['.', '!', '?', '…']) else { return false };
    let marks = &between[start..];
    let after = marks.trim_start_matches(['.', '!', '?', '…']);
    let marks = &marks[..marks.len() - after.len()];
    let lower_next = next.chars().next().is_some_and(char::is_lowercase);
    let after = after.trim_start_matches(['"', '\'', '”', '’', ']', ')', '}']);
    if !after.is_empty() && !after.starts_with(char::is_whitespace) {
        return false; // "(e.g.," and other marks inside a phrase
    }
    if after.is_empty() {
        // No space at all: "e.g", "3.5" and "example.com" go on, but OCR also loses real spaces, as in "end.Next".
        return marks != "." && !lower_next || word.chars().count() > 1 && word.chars().all(char::is_lowercase) && next.chars().next().is_some_and(char::is_uppercase);
    }
    if marks.chars().all(|c| matches!(c, '.' | '…')) {
        let trailing_off = marks != ".";
        if trailing_off && lower_next {
            return false; // "this is how it ends... with a key"
        }
        let initial = word.chars().count() == 1 && word != "I" && word.chars().all(char::is_uppercase);
        if !trailing_off && (ABBREVIATIONS.contains(&word.to_lowercase().as_str()) || initial) {
            return false;
        }
    }
    true
}
/// Converts increasing UTF-16 positions to byte positions.
struct Bytes<'a> {
    text: &'a str,
    byte: usize,
    units: u32,
}
impl<'a> Bytes<'a> {
    fn new(text: &'a str) -> Self {
        Bytes { text, byte: 0, units: 0 }
    }
    fn at(&mut self, units: u32) -> usize {
        while self.units < units {
            let Some(c) = self.text[self.byte..].chars().next() else { break };
            self.byte += c.len_utf8();
            self.units += c.len_utf16() as u32;
        }
        self.byte
    }
}

fn pauses(source: &str, words: &[Piece]) -> Vec<Pause> {
    let mut found: BTreeMap<u32, Pause> = BTreeMap::new();
    let mut add = |source_offset: u32, ms: u32| {
        let index = words.partition_point(|w| w.source.start < source_offset);
        if let Some(word) = words.get(index).filter(|_| index > 0) {
            let entry = found.entry(word.spoken.start).or_insert(Pause { spoken: word.spoken.start, source: word.source.start, ms });
            entry.ms = entry.ms.max(ms);
        }
    };
    let mut position = Utf16::new(source);
    let (mut pending, mut previous_depth, mut at) = (0, None, 0);
    for raw in source.split_inclusive('\n') {
        let start = at;
        at += raw.len();
        let line = raw.trim_end_matches(['\r', '\n']);
        if line.trim().is_empty() {
            pending = pending.max(350);
            continue;
        }
        if RULE.is_match(line) {
            (pending, previous_depth) = (700, None);
            continue;
        }
        let heading = HEADING.is_match(line);
        let mut label = None;
        if heading {
            pending = pending.max(700);
        } else if let Some(item) = BULLET.find(line) {
            let depth: usize = line.chars().take_while(|c| c.is_whitespace()).map(|c| if c == '\t' { 4 } else { 1 }).sum();
            pending = pending.max(if previous_depth == Some(depth) { 180 } else { 350 });
            previous_depth = Some(depth);
            let rest = &line[item.end()..];
            label = LABEL.find(rest).filter(|l| rest[l.end()..].chars().next().is_some_and(|c| !c.is_whitespace())).map(|l| item.end() + l.end());
        } else {
            previous_depth = None;
        }
        let line_start = position.at(start);
        if let Some(label) = label {
            add(position.at(start + label), 250);
        }
        if pending > 0 {
            add(line_start, pending);
            pending = 0;
        }
        if heading {
            pending = 350;
        }
    }
    found.into_values().collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Markup<'a> {
    /// SAPI's own XML.
    Sapi,
    /// SSML for Windows voices, with the voice's language.
    Ssml(&'a str),
    /// No markup; used when a voice rejects it.
    Plain,
}
/// Text for a voice, and for each of its UTF-16 units the matching position in the spoken text.
#[derive(Clone, Debug, PartialEq)]
pub struct Synthesis {
    pub text: Vec<u16>,
    pub map: Vec<u32>,
    pub marked_up: bool,
}

/// Builds the voice input for a range of words, including the punctuation after the last one.
pub fn synthesis(document: &Document, range: Range<usize>, markup: Markup) -> Synthesis {
    let Some(first) = document.words.get(range.start).filter(|_| !range.is_empty()) else {
        return Synthesis { text: Vec::new(), map: vec![0], marked_up: false };
    };
    // Closing marks stay with the word before them and opening marks go with the word after them.
    let mut position = Bytes::new(&document.spoken);
    let mut edge = |index: usize| {
        let previous = index.checked_sub(1).map_or(0, |i| document.words[i].spoken.end);
        let (a, b) = (position.at(previous), document.words.get(index).map_or(document.spoken.len(), |w| position.at(w.spoken.start)));
        document.spoken[a..b].find(char::is_whitespace).map_or(b, |i| a + i + 1)
    };
    let a = edge(range.start);
    let b = if range.end < document.words.len() { edge(range.end).max(a) } else { document.spoken.len() };
    let from = first.spoken.start - (document.spoken[a..position_of(document, first.spoken.start)].encode_utf16().count() as u32);
    let spoken = document.spoken[a..b].trim_end();
    let to = from + spoken.encode_utf16().count() as u32;
    let pauses: Vec<&Pause> = document.pauses.iter().filter(|p| p.spoken > from && p.spoken < to).collect();
    let marked_up = markup != Markup::Plain && !pauses.is_empty();
    let mut out = Synthesis { text: Vec::new(), map: Vec::new(), marked_up };
    let mut emit = |text: &str, offset: u32| {
        for unit in text.encode_utf16() {
            out.text.push(unit);
            out.map.push(offset);
        }
    };
    if let (true, Markup::Ssml(language)) = (marked_up, markup) {
        emit(&format!("<speak version=\"1.0\" xmlns=\"http://www.w3.org/2001/10/synthesis\" xml:lang=\"{language}\">"), from);
    }
    let live = verb_live(spoken);
    let (mut offset, mut next_pause, mut respelled) = (from, 0, 0);
    for (byte, c) in spoken.char_indices() {
        if marked_up && pauses.get(next_pause).is_some_and(|p| p.spoken <= offset) {
            let ms = pauses[next_pause].ms;
            emit(&if markup == Markup::Sapi { format!("<silence msec=\"{ms}\"/>") } else { format!("<break time=\"{ms}ms\"/>") }, offset);
            next_pause += 1;
        }
        let mut buffer = [0; 4];
        if live.contains(&byte) {
            respelled = 4;
        }
        match (respelled, c) {
            // "live" (to exist) becomes "liv". Not all capitals: "LIV" could be read as a Roman numeral.
            (4, _) => emit(c.encode_utf8(&mut buffer), offset),
            (3, _) => emit("i", offset),
            (2, _) => emit("v", offset),
            (1, _) => {}
            // Decorative symbols outside the basic plane shift the word positions some voices report, so they are not sent.
            (_, c) if c.len_utf16() == 2 && !c.is_alphanumeric() => emit(" ", offset),
            (_, '&') if marked_up => emit("&amp;", offset),
            (_, '<') if marked_up => emit("&lt;", offset),
            (_, '>') if marked_up => emit("&gt;", offset),
            _ => emit(c.encode_utf8(&mut buffer), offset),
        }
        respelled = usize::saturating_sub(respelled, 1);
        offset += c.len_utf16() as u32;
    }
    if let (true, Markup::Ssml(_)) = (marked_up, markup) {
        emit("</speak>", offset);
    }
    out.map.push(offset);
    out
}

fn position_of(document: &Document, spoken: u32) -> usize {
    Bytes::new(&document.spoken).at(spoken)
}

pattern!(LIVE_BEFORE, r"(?i)(?:\b(?:a|an|the|my|your|his|her|our|their|this|xbox|facebook|instagram|youtube|tiktok|twitch|perform|performs|performed|performing|broadcast|broadcasting|streamed|streaming|aired|airing|televised|reporting)\s+|\bcoming\s+to\s+you\s+|\b(?:am|is|are|was|were|be|been|being|isn['’]t|aren['’]t|wasn['’]t|weren['’]t)\s+(?:(?:not|now|still|currently|already)\s+)?)$");
pattern!(LIVE_CONTRACTION, r"(?i)(\w*)['’](?:s|re|m)\s+(?:(?:not|now|still|currently|already)\s+)?$");
pattern!(LIVE_AFTER, r"(?i)^(?:\s+(?:streams?|streaming|broadcasts?|shows?|music|concerts?|events?|audience|tv|television|radio|feeds?|news|coverage|action|performances?|band|album|recordings?|ammo|ammunition|rounds?|wires?|bait|animals?|chats?|updates?|demos?|data|match|matches|games?|sessions?|fire|grenades?|footage|videos?|commentary)\b|\s+on\s+(?:the\s+)?(?:air|stage|tv|television|camera|radio|twitch|youtube)\b|\s+in\s+(?:concert|studio)\b)");
pattern!(LIVE_FROM, r"(?i)^\s+from\b(\s+(?:hand|day|week|paycheck|now|then)\b)?");
pattern!(LIVE_GO, r"(?i)\b(?:go|goes|going|went|gone)\s+$");
pattern!(LIVE_WITH, r"(?i)^\s+(?:with|there|here|alone|together|in\s+(?:the|a|an|my|your|his|her|our|their|this|that|peace))\b");

/// Byte positions of "live" where it means "to exist" rather than "in real time", judged by the words around it.
fn verb_live(text: &str) -> Vec<usize> {
    // shortcut: fixed word lists, not grammar, so "all you can do is live" stays "laiv"; add cues as misreads are reported.
    let joins = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    let lower = text.to_ascii_lowercase();
    let mut found = Vec::new();
    for (i, _) in lower.match_indices("live") {
        let (before, after) = (&text[..i], &text[i + 4..]);
        let mut following = after.chars();
        let next = following.next();
        if before.chars().next_back().is_some_and(joins) || next.is_some_and(joins) || matches!(next, Some('\'' | '’')) && following.next().is_some_and(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let near = &before[before.char_indices().rev().nth(48).map_or(0, |c| c.0)..];
        let contraction = LIVE_CONTRACTION.captures(near).is_some_and(|c| !c[1].eq_ignore_ascii_case("let"));
        let from = LIVE_FROM.captures(after).is_some_and(|c| c.get(1).is_none());
        let going = LIVE_GO.is_match(near) && !LIVE_WITH.is_match(after);
        if !(LIVE_BEFORE.is_match(near) || contraction || going || from || LIVE_AFTER.is_match(after)) {
            found.push(i);
        }
    }
    found
}
