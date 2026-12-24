//! Decides when Auto-Read should recognise the box and what it should say.
//!
//! The loop around it takes a picture, asks [`Reader::look`] what to do, and passes recognised text to [`Reader::read`].
//! Nothing here knows about clocks, screens or voices, so every situation can be simulated.
//!
//! ```text
//!  changing --(still for a moment, or changing for too long)--> read
//!  read --(new line, complete)--> say it            read --(same line)--> watch
//!  read --(may still be growing)--> hold --(unchanged)--> say it
//!  watch --(letters changed)--> changing            any --(box empty)--> cleared: the same line may be said again
//! ```
use crate::{dictionary, ocr_text::quality, settings::AutoSpeed, speech_text::words_in, watch::Look};

/// Waiting times in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    /// Between pictures while something is happening.
    pub poll: u64,
    /// Between pictures while the line that was read is still shown.
    pub idle: u64,
    /// How long the picture must be still before it is read.
    pub settle: u64,
    /// How much longer to wait for a line that does not end like a sentence and may still be growing.
    pub unfinished: u64,
    /// When to read a picture that never stands still.
    pub patience: u64,
    /// Least time between two readings of such a picture.
    pub gap: u64,
    /// How long text from such a picture must stay before it is trusted.
    pub confirm: u64,
    /// Say complete sentences while the rest of the line is still appearing.
    pub early: bool,
}
impl Timing {
    pub fn of(speed: AutoSpeed) -> Timing {
        match speed {
            AutoSpeed::Normal => Timing { poll: 70, idle: 100, settle: 260, unfinished: 320, patience: 350, gap: 240, confirm: 160, early: false },
            AutoSpeed::Fast => Timing { poll: 50, idle: 80, settle: 120, unfinished: 240, patience: 200, gap: 160, confirm: 110, early: true },
            AutoSpeed::Instant => Timing { poll: 35, idle: 50, settle: 35, unfinished: 200, patience: 70, gap: 100, confirm: 60, early: true },
        }
    }
}

/// Part of a line to be spoken. Positions are byte offsets into `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Say {
    pub text: String,
    pub start: usize,
    pub end: usize,
    /// False for the rest of a line whose beginning was already said.
    pub new_line: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// Take the next picture after this many milliseconds.
    Wait(u64),
    /// Recognise this picture now and call [`Reader::read`].
    Read,
    Say(Say),
}

#[derive(Clone, Debug)]
struct Token {
    key: String,
    start: usize,
    end: usize,
    /// Whether it looks like a real word or number rather than recognition noise.
    real: bool,
}
fn tokens(text: &str) -> Vec<Token> {
    words_in(text)
        .map(|r| {
            let word = &text[r.clone()];
            let key: String = word.to_lowercase().chars().map(|c| if c == '’' { '\'' } else { c }).collect();
            Token { real: quality(word).ratio() >= 0.55, key, start: r.start, end: r.end }
        })
        .collect()
}
/// Whether two words are the same apart from a misread letter. Numbers must match exactly.
fn alike(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    if [a, b].iter().any(|w| w.bytes().any(|c| c.is_ascii_digit())) {
        let shape = |w: &str| w.replace(['l', 'i', '|'], "1").replace('o', "0");
        return shape(a) == shape(b);
    }
    let shorter = a.len().min(b.len());
    // Two different real words are two different words, however similar they look.
    shorter >= 4 && !(dictionary::contains(a) && dictionary::contains(b)) && dictionary::distance(a.as_bytes(), b.as_bytes(), shorter / 4).is_some()
}

#[derive(Debug, PartialEq, Eq)]
enum Relation {
    Same,
    /// The old text is still there and new words follow, starting with this one.
    Grown(usize),
    Different,
}
/// Compares what is shown now with what was said. `steady` tells whether the picture stood still, so recognition can be trusted.
fn relate(old: &[Token], new: &[Token], steady: bool) -> Relation {
    // Only the start of the new text is compared, or a word said earlier could match its repetition further on.
    let (n, m) = (old.len(), new.len().min(old.len() + 2 + old.len() / 8));
    let mut table = vec![0u16; (n + 1) * (m + 1)];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i * (m + 1) + j] = if alike(&old[i].key, &new[j].key) { table[(i + 1) * (m + 1) + j + 1] + 1 } else { table[(i + 1) * (m + 1) + j].max(table[i * (m + 1) + j + 1]) };
        }
    }
    let (mut i, mut j, mut lost, mut inserted, mut kept, mut after) = (0, 0, 0, 0, 0, 0);
    while i < n && j < m && table[i * (m + 1) + j] > 0 {
        if alike(&old[i].key, &new[j].key) {
            kept += usize::from(old[i].real);
            (i, j) = (i + 1, j + 1);
            after = j;
        } else if table[(i + 1) * (m + 1) + j] >= table[i * (m + 1) + j + 1] {
            lost += usize::from(old[i].real);
            i += 1;
        } else {
            inserted += usize::from(new[j].real);
            j += 1;
        }
    }
    lost += old[i..].iter().filter(|t| t.real).count();
    let added = new[after..].iter().filter(|t| t.real).count();
    let total = kept + lost;
    if total == 0 || kept == 0 {
        return Relation::Different;
    }
    // The last word may have been read while it was still being typed, so losing it is part of growing.
    let growing = added > 0 && inserted == 0 && (lost == 0 || lost * 5 <= total || lost == 1 && old.last().zip(new.get(after)).is_some_and(|(o, n)| n.key.starts_with(&o.key)));
    if growing {
        return Relation::Grown(new[after..].iter().position(|t| t.real).map_or(after, |k| after + k));
    }
    if added > 0 {
        return Relation::Different;
    }
    let same = if steady { inserted == 0 && (lost == 0 || lost == 1 && total >= 6) } else { kept * 10 >= total * 6 && inserted * 5 <= total };
    if same { Relation::Same } else { Relation::Different }
}

/// End of the last complete sentence in a text, or 0.
fn sentence_end(text: &str) -> usize {
    let mut end = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if !matches!(c, '.' | '!' | '?' | '…') {
            continue;
        }
        let mut stop = i + c.len_utf8();
        while let Some((k, n)) = chars.next_if(|(_, n)| matches!(n, '.' | '!' | '?' | '…' | '"' | '\'' | '”' | '’' | ')' | ']')) {
            stop = k + n.len_utf8();
        }
        if chars.peek().is_none_or(|(_, n)| n.is_whitespace()) {
            end = stop;
        }
    }
    end
}

#[derive(Default)]
struct Held {
    say: Option<(Say, Vec<Token>)>,
    /// When this text was first seen.
    since: u64,
    until: u64,
}

pub struct Reader {
    timing: Timing,
    /// The words of the line that was said last, as far as they were said.
    said: Vec<Token>,
    /// The said line left the screen, so the next line is new even if it is identical.
    cleared: bool,
    held: Held,
    changing_since: Option<u64>,
    last_move: u64,
    moves: u32,
    last_read: Option<u64>,
    steady: bool,
    empty_since: Option<u64>,
    /// Readings in a row that brought nothing new although the letters could not be followed; they make further ones rarer.
    fruitless: u32,
}

/// How long the box must be empty before the same line counts as shown again.
const EMPTY_MS: u64 = 160;

impl Reader {
    pub fn new(speed: AutoSpeed) -> Reader {
        Reader { timing: Timing::of(speed), said: Vec::new(), cleared: true, held: Held::default(), changing_since: None, last_move: 0, moves: 0, last_read: None, steady: false, empty_since: None, fruitless: 0 }
    }
    pub fn set_speed(&mut self, speed: AutoSpeed) {
        self.timing = Timing::of(speed);
    }
    pub fn timing(&self) -> Timing {
        self.timing
    }
    /// The game went to the background or another capture took over. What was said stays remembered.
    pub fn pause(&mut self) {
        self.held = Held::default();
        self.changing_since = None;
        self.moves = 0;
        self.empty_since = None;
        self.fruitless = 0;
    }
    /// The owner just heard this text through a manual capture.
    pub fn heard(&mut self, text: &str) {
        self.pause();
        self.said = tokens(text);
        self.cleared = false;
    }

    /// Judges one picture.
    pub fn look(&mut self, now: u64, look: Look) -> Next {
        if look.empty {
            self.nothing_shown(now, false);
            return Next::Wait(self.timing.poll);
        }
        self.empty_since = None;
        // After an empty box the same letters are a new event, so they are read again instead of being skipped.
        if look.same_text && (self.held.say.is_some() || !self.cleared) {
            self.changing_since = None;
            self.moves = 0;
            self.fruitless = 0;
            if self.held.say.is_some() {
                return if now >= self.held.until { self.release() } else { Next::Wait(self.timing.poll.min(self.held.until - now)) };
            }
            return Next::Wait(self.timing.idle);
        }
        let since = *self.changing_since.get_or_insert(now);
        if look.moved || since == now {
            self.last_move = now;
            self.moves += 1;
        }
        self.steady = now - self.last_move >= self.timing.settle;
        let rested = self.last_read.is_none_or(|t| now - t >= self.timing.gap << self.fruitless.min(3));
        if self.steady || now - since >= self.timing.patience && rested {
            return Next::Read;
        }
        Next::Wait(self.timing.poll)
    }

    /// Judges recognised text. Returns what to say, if anything.
    pub fn read(&mut self, now: u64, text: &str) -> Option<Say> {
        self.last_read = Some(now);
        let typed = self.moves >= 3;
        self.changing_since = None;
        let steady = self.steady;
        let shown = tokens(text);
        if shown.iter().filter(|t| t.real).map(|t| t.key.len()).sum::<usize>() < 2 {
            self.nothing_shown(now, steady);
            return None;
        }
        self.empty_since = None;
        let relation = if self.cleared { Relation::Different } else { relate(&self.said, &shown, steady) };
        let first = match relation {
            Relation::Same => {
                self.held = Held::default();
                self.moves = 0;
                self.fruitless += 1;
                return None;
            }
            Relation::Grown(first) => first,
            Relation::Different => 0,
        };
        self.fruitless = 0;
        let new_line = relation == Relation::Different;
        let end = sentence_end(text);
        // A single sign after a full sentence is a prompt arrow or the first letter of the next word, not something to say.
        let finished = text[end..].chars().filter(|c| c.is_alphanumeric()).count() < 2;
        let limit = if finished { end } else { text.len() };
        let words_until = |limit: usize| shown.iter().take_while(|t| t.end <= limit).count();
        if words_until(limit) <= first {
            self.held = Held::default();
            return None;
        }
        let part = |limit: usize| {
            let say = Say { text: text.into(), start: if new_line { 0 } else { shown[first].start }, end: limit, new_line };
            (say, shown[..words_until(limit)].to_vec())
        };
        let again = self.held.say.as_ref().is_some_and(|(_, before)| relate(before, &shown, false) == Relation::Same && shown.len() <= before.len());
        let since = if again { self.held.since } else { now };
        // Two equal readings of a changing picture prove little while a letter may just be too new to be recognised.
        let confirmed = !steady && again && (finished || now - since >= 2 * self.timing.unfinished);
        // In the fastest setting even a line that appeared at once might be the start of a typed one.
        let ready = if steady { finished || !typed && self.timing.settle > 100 } else { confirmed };
        let early = self.timing.early && words_until(end) > first && quality(&text[..end]).ratio() >= 0.9;
        if ready || early {
            self.held = Held { say: Some(part(if ready { limit } else { end })), since, until: now };
            return self.take();
        }
        // Without a closing mark the last word may still be growing: "can" on its way to "can't".
        let wait = if steady || !finished { self.timing.unfinished } else { self.timing.confirm };
        self.held = Held { say: Some(part(limit)), since, until: now + wait };
        None
    }

    fn take(&mut self) -> Option<Say> {
        let (say, heard) = self.held.say.take()?;
        self.said = heard;
        self.cleared = false;
        self.moves = 0;
        Some(say)
    }
    fn release(&mut self) -> Next {
        self.take().map_or(Next::Wait(self.timing.idle), Next::Say)
    }
    fn nothing_shown(&mut self, now: u64, certain: bool) {
        self.held = Held::default();
        self.changing_since = None;
        self.moves = 0;
        let since = *self.empty_since.get_or_insert(now);
        if certain || now - since >= EMPTY_MS {
            self.cleared = true;
            self.fruitless = 0;
        }
    }
}
