//! Offline repair of typical OCR mistakes in game text.
//!
//! Three kinds of change stay separate: the owner's replacement rules, automatic corrections with strong evidence, and
//! suggestions that are only shown for review. Unknown words are left alone, because in games they are usually names.
use crate::dictionary;
use regex::{Regex, RegexBuilder};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Strength {
    #[default]
    Conservative,
    Balanced,
    Strong,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub original: String,
    pub replacement: String,
    pub enabled: bool,
    pub case_sensitive: bool,
    pub whole_word: bool,
}
impl Default for Rule {
    fn default() -> Self {
        Rule { original: String::new(), replacement: String::new(), enabled: true, case_sensitive: false, whole_word: true }
    }
}

pub struct Options<'a> {
    pub enabled: bool,
    pub strength: Strength,
    pub rules: &'a [Rule],
    pub protected: &'a [String],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Rule,
    Automatic,
    Review,
}

/// One applied change. `start..end` are byte offsets into the raw text.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub start: usize,
    pub end: usize,
    pub original: String,
    pub replacement: String,
    pub reason: String,
    pub source: Source,
}
/// A possible change that needs a person. `start..end` are byte offsets into the corrected text.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub start: usize,
    pub end: usize,
    pub original: String,
    pub replacement: String,
    pub reason: String,
    pub raw: (usize, usize),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Correction {
    pub raw: String,
    pub text: String,
    pub changes: Vec<Change>,
    pub suggestions: Vec<Suggestion>,
}

/// Start and end, in bytes.
pub type Span = (usize, usize);
impl Correction {
    /// Where each change stands: in the raw text, and in the corrected text if it can still be found there.
    pub fn places(&self) -> Vec<(Span, Option<Span>)> {
        let (mut from, mut to) = (0, 0);
        self.changes
            .iter()
            .map(|c| {
                let place = (|| {
                    // The unchanged text between two changes is the same in both.
                    let gap = self.raw.get(from..c.start)?;
                    let start = to + gap.len();
                    let same = self.text.get(to..start) == Some(gap) && self.text.get(start..)?.starts_with(&c.replacement);
                    same.then_some((start, start + c.replacement.len()))
                })();
                if let Some(p) = place {
                    (from, to) = (c.end, p.1);
                }
                ((c.start, c.end), place)
            })
            .collect()
    }
    /// Accepts or dismisses one suggestion. Returns false when it no longer matches the text.
    pub fn review(&mut self, index: usize, accept: bool) -> bool {
        let Some(s) = self.suggestions.get(index).cloned() else { return false };
        if self.text.get(s.start..s.end) != Some(s.original.as_str()) {
            return false;
        }
        self.suggestions.remove(index);
        if accept {
            self.text.replace_range(s.start..s.end, &s.replacement);
            self.suggestions.retain(|o| o.end <= s.start || o.start >= s.end);
            for other in self.suggestions.iter_mut().filter(|o| o.start >= s.end) {
                other.start = other.start + s.replacement.len() - s.original.len();
                other.end = other.end + s.replacement.len() - s.original.len();
            }
            self.changes.push(Change { start: s.raw.0, end: s.raw.1, original: s.original, replacement: s.replacement, reason: s.reason, source: Source::Review });
        }
        true
    }
    /// Undoes one applied change, if its replacement can still be found where it was put.
    pub fn undo(&mut self, index: usize) -> bool {
        let Some(change) = self.changes.get(index).cloned() else { return false };
        let mut rebuilt = Tracked::new(&self.raw);
        for (i, other) in self.changes.iter().enumerate().filter(|(i, _)| *i != index) {
            let _ = i;
            if let Some((a, b)) = rebuilt.locate(other.start, other.end, &other.original) {
                rebuilt.replace(a, b, &other.replacement);
            }
        }
        self.changes.remove(index);
        let undone = rebuilt.text != self.text || change.original == change.replacement;
        self.text = rebuilt.text;
        self.suggestions.retain(|s| self.text.get(s.start..s.end) == Some(s.original.as_str()));
        undone
    }
}

/// Text that remembers which raw bytes each of its bytes came from.
struct Tracked {
    text: String,
    origins: Vec<(usize, usize)>,
    raw_len: usize,
}
impl Tracked {
    fn new(raw: &str) -> Self {
        Tracked { text: raw.to_owned(), origins: (0..raw.len()).map(|i| (i, i + 1)).collect(), raw_len: raw.len() }
    }
    fn raw_range(&self, start: usize, end: usize) -> (usize, usize) {
        let a = self.origins.get(start).map_or(self.raw_len, |o| o.0);
        (a, if end > start { self.origins.get(end - 1).map_or(a, |o| o.1) } else { a })
    }
    fn replace(&mut self, start: usize, end: usize, with: &str) {
        let range = self.raw_range(start, end);
        self.text.replace_range(start..end, with);
        self.origins.splice(start..end, std::iter::repeat_n(range, with.len()));
    }
    fn locate(&self, raw_start: usize, raw_end: usize, original: &str) -> Option<(usize, usize)> {
        let start = self.origins.iter().position(|o| o.0 >= raw_start && o.0 < raw_end.max(raw_start + 1)).unwrap_or(self.origins.len());
        self.text.get(start..start + original.len()).filter(|t| *t == original).map(|_| (start, start + original.len()))
    }
}

struct Candidate {
    start: usize,
    end: usize,
    replacement: String,
    reason: &'static str,
    confidence: f32,
    automatic: bool,
}

/// `before (t) after`: the text in `t` is replaced when the words around it fit. `after` must follow directly.
struct Context {
    find: Regex,
    after: Option<Regex>,
    replacement: &'static str,
}
fn build(pattern: &str, ignore_case: bool) -> Regex {
    RegexBuilder::new(pattern).case_insensitive(ignore_case).build().expect("built-in pattern")
}
fn context(find: &str, after: &str, replacement: &'static str, ignore_case: bool) -> Context {
    Context { find: build(find, ignore_case), after: (!after.is_empty()).then(|| build(&format!(r"\A(?:{after})"), ignore_case)), replacement }
}
impl Context {
    fn matches<'t>(&'t self, text: &'t str) -> impl Iterator<Item = (usize, usize)> + 't {
        let mut at = 0;
        std::iter::from_fn(move || loop {
            let found = self.find.captures_at(text, at)?;
            let group = found.name("t")?;
            at = if group.end() > at { group.end() } else { at + text[at..].chars().next()?.len_utf8() };
            if self.after.as_ref().is_none_or(|a| a.is_match(&text[group.end()..])) {
                return Some((group.start(), group.end()));
            }
        })
    }
}

static GRAMMAR: LazyLock<Vec<Context>> = LazyLock::new(|| {
    [
        (r"\bI (?:definitely\s+|clearly\s+|just\s+|actually\s+|really\s+)?(?<t>sow)", r"\s+(?:it|that|this|him|her|them)\b", "saw"),
        (r"\bThere (?:was|is) (?<t>o)", r"\s+[A-Za-z]", "a"),
        (r"\bIn (?<t>o)", r"\s+(?:second|moment|minute|hour|day|week|while|flash|heartbeat)\b", "a"),
        (r"\b(?<t>oll)", r"\s+of\b", "all"),
        (r"\b(?<t>[l1])", r"\s+(?:am|was|will|would|can|could|have|had|do|did|saw|think|know|need|want|remember|believe)\b", "I"),
        (r"\b(?<t>5he)", r"\s+(?:is|was|will|would|can|could|has|had|said|went|did|does|looks|seems)\b", "She"),
        (r"\b(?<t>tbe)\b", "", "the"),
        (r"\b(?<t>tbis)\b", "", "this"),
        (r"\b(?<t>witb)\b", "", "with"),
        (r"\b(?:I|you|we|they|I'll|you'll|we'll|they'll|don't|doesn't|didn't|must|will|would|could|should)\s+(?<t>hove)\b", "", "have"),
        (r"\b(?:go|going|be|come|coming|get|head|went)\s+(?<t>bock)\b", "", "back"),
        (r"\b(?<t>moke)", r"\s+(?:it|sure|a|an|the|this|that|me|you)\b", "make"),
        (r"\b(?:he|she|it|land|world|town|place)\s+(?<t>hos)\b", "", "has"),
        (r"\b(?:take|become|not|was|is|in|for|and|there's|there’s|lot)\s+(?<t>o)", r"\s+\w", "a"),
        (r"\b(?:I|you|he|she|we|they)\s+(?<t>foiled)", r",\s*but\b[^!?]{0,100}\bsucceed\b", "failed"),
        (r"\b(?:I'm|I’m|I am|you're|you are|she is|he is)\s+(?:so\s+|very\s+)?(?<t>scored)", r"[,!.?]", "scared"),
        (r"\b(?:you|I|we|they)\s+(?<t>soy)", r"\s+(?:that|this|it|so|something|anything)\b", "say"),
        (r"\bkick\s+(?:your|his|her|their|my)\s+(?<t>oss)\b", "", "ass"),
        (r"\b(?<t>ond)", r"\s+(?:much|more|then|also)\b", "and"),
        (r"\b(?<t>wont)", r"\s+to\s+(?:go|be|see|know|live|leave|stay)\b", "want"),
        (r"\b(?<t>l)", r"\s*(?:\.{3}|…)", "I"),
        (r"\b(?<t>1)", r"\s*(?:\.{3}|…)\s*(?:want|wont|wish|hope)\b", "I"),
        (r"\b(?:that's|that’s|that is|it's|it is|find|found|sent)\s+(?<t>on)", r"\s+(?:order|Angel|enemy|item|answer|opportunity)\b", "an"),
        (r"\b(?<t>comp)", r"\s+out\b", "camp"),
        (r"\b(?:vines|apples|pears|fruit),?\s+(?<t>gropes)\b", "", "grapes"),
        (r"\b(?:painful|harsh|cruel)\s+(?<t>realit)\b", "", "reality"),
        (r"\b(?<t>dont)", r"\s+(?:have|give|know|want|leave|blame|talk)\b", "don't"),
        (r"\b(?<t>doesnt)", r"\s+(?:have|know|want|need)\b", "doesn't"),
    ]
    .iter()
    .map(|(find, after, to)| context(find, after, to, true))
    .collect()
});
static SENT_AN: LazyLock<Context> = LazyLock::new(|| context(r"\bsent (?<t>on)", r"\s+[A-Z][A-Za-z'’-]*(?:\s+for\b|[.!?,;:])", "an", false));
/// Phrases whose repair is only a guess, so they are offered for review.
static REVIEW: LazyLock<Vec<(Context, &'static str)>> = LazyLock::new(|| {
    vec![
        (context(r"\b(?:see|visit)\s+(?<t>t\s+t\s+ace)\b", "", "that place", false), "several letters are missing; verify the proposed phrase"),
        (context(r"\blike\s+(?<t>Ing)", r"\s+the\s+lottery\b", "winning", false), "incomplete word; verify against the game"),
        (context(r"\bpond\s+in\s+(?:a|o)\s+(?<t>cove)\b", "", "cave", true), "both readings are valid words; check the original"),
        (context(r"\bmachine\s+(?<t>ports)\b", "", "parts", true), "both readings are valid words; check the original"),
    ]
});
static ADDRESSED: LazyLock<Regex> = LazyLock::new(|| build(r"\b([A-Z][a-z]{2,})\s*,\s*(?:do you|you|why|please)\b", false));
static THANKED: LazyLock<Regex> = LazyLock::new(|| build(r"\b(?i:Thank you|thanks)[,.…\s]+(?i:(?<name>[A-Z][a-z]{2,}))\b", false));
static SPLIT_WORD: LazyLock<Regex> = LazyLock::new(|| build(r"\b([a-z]{2,})[-]?\n[ \t]*([a-z]{2,})\b", false));
static TOKEN: LazyLock<Regex> = LazyLock::new(|| build(r"[A-Za-z]+(?:['’][A-Za-z]+)*", false));
static BREAK: LazyLock<Regex> = LazyLock::new(|| build(r"[.!?…:;•]|\n\s*\n", false));

/// Words that lost their apostrophe and mean nothing else without it. "Wont", "cant" and "its" are words of their own.
const CONTRACTIONS: [(&str, &str); 38] = [
    ("dont", "don't"), ("doesnt", "doesn't"), ("didnt", "didn't"), ("isnt", "isn't"), ("arent", "aren't"), ("wasnt", "wasn't"),
    ("werent", "weren't"), ("hasnt", "hasn't"), ("havent", "haven't"), ("hadnt", "hadn't"), ("couldnt", "couldn't"),
    ("wouldnt", "wouldn't"), ("shouldnt", "shouldn't"), ("mustnt", "mustn't"), ("neednt", "needn't"), ("aint", "ain't"),
    ("im", "I'm"), ("ive", "I've"), ("youre", "you're"), ("youve", "you've"), ("youll", "you'll"), ("youd", "you'd"),
    ("theyre", "they're"), ("theyve", "they've"), ("theyll", "they'll"), ("theyd", "they'd"), ("weve", "we've"), ("shes", "she's"),
    ("thats", "that's"), ("theres", "there's"), ("whats", "what's"), ("wheres", "where's"), ("heres", "here's"), ("itll", "it'll"),
    ("couldve", "could've"), ("wouldve", "would've"), ("shouldve", "should've"), ("yall", "y'all"),
];
static CONTRACTED: LazyLock<Regex> = LazyLock::new(|| build(&format!(r"\b(?:{})\b", CONTRACTIONS.map(|c| c.0).join("|")), true));

/// Shapes that game fonts make look alike.
const CONFUSIONS: [(&str, &str); 14] = [
    ("o", "a"), ("a", "o"), ("l", "i"), ("i", "l"), ("rn", "m"), ("m", "rn"), ("cl", "d"),
    ("d", "cl"), ("c", "e"), ("e", "c"), ("vv", "w"), ("w", "vv"), ("h", "b"), ("b", "h"),
];

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
fn joins_word(c: char) -> bool {
    is_word(c) || c == '’' || c == '\''
}
/// Every literal occurrence of `needle` that is not part of a longer word (when `whole` is set).
fn occurrences(text: &str, needle: &str, ignore_case: bool, whole: bool) -> Vec<(usize, usize)> {
    let pattern = build(&regex::escape(needle), ignore_case);
    let (mut found, mut at) = (Vec::new(), 0);
    while let Some(m) = pattern.find_at(text, at) {
        let free = !whole || !text[..m.start()].chars().next_back().is_some_and(joins_word) && !text[m.end()..].chars().next().is_some_and(joins_word);
        if free {
            found.push((m.start(), m.end()));
        }
        let step = text[m.start()..].chars().next().map_or(1, char::len_utf8);
        at = if free && !m.is_empty() { m.end() } else { m.start() + step };
        if at > text.len() {
            break;
        }
    }
    found
}
fn overlaps(a: usize, b: usize, c: usize, d: usize) -> bool {
    a < d && b > c
}
fn match_case(original: &str, replacement: &str) -> String {
    if replacement == "I" {
        return replacement.into();
    }
    if original.chars().all(|c| !c.is_alphabetic() || c.is_uppercase()) {
        return replacement.to_uppercase();
    }
    let mut chars = replacement.chars();
    match (original.chars().next().is_some_and(char::is_uppercase), chars.next()) {
        (true, Some(first)) => first.to_uppercase().chain(chars).collect(),
        _ => replacement.into(),
    }
}
/// Every word that differs from `word` by one look-alike shape, one doubled letter, or one letter at an end.
fn look_alikes(word: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut add = |s: String| {
        if !found.contains(&s) {
            found.push(s);
        }
    };
    if word.len() > 48 || !word.is_ascii() {
        return found;
    }
    for (from, to) in CONFUSIONS {
        for (i, _) in word.match_indices(from) {
            add(format!("{}{to}{}", &word[..i], &word[i + from.len()..]));
        }
    }
    let bytes = word.as_bytes();
    for i in (1..bytes.len()).filter(|&i| bytes[i] == bytes[i - 1]) {
        add(format!("{}{}", &word[..i], &word[i + 1..]));
    }
    for c in 'a'..='z' {
        add(format!("{c}{word}"));
        add(format!("{word}{c}"));
    }
    found
}
fn visual_cost(word: &str, candidate: &str) -> f64 {
    for (from, to) in CONFUSIONS {
        if word.match_indices(from).any(|(i, _)| candidate.len() == word.len() + to.len() - from.len() && candidate.starts_with(&word[..i]) && candidate[i..].starts_with(to) && candidate[i + to.len()..] == word[i + from.len()..]) {
            return if matches!((from, to), ("o", "a") | ("a", "o") | ("l", "i") | ("rn", "m")) { 0.35 } else { 0.6 };
        }
    }
    if word.len().abs_diff(candidate.len()) <= 1 { 1.25 } else { 2.0 }
}

/// Loads the patterns ahead of the first capture.
pub fn warm_up() {
    correct("I don't hove to go bock. Yohan waited for o moment.", &Options { enabled: true, strength: Strength::Strong, rules: &[], protected: &[] });
}

pub fn correct(raw: &str, options: &Options) -> Correction {
    let mut text = Tracked::new(raw);
    let mut changes = Vec::new();
    for rule in options.rules.iter().filter(|r| r.enabled && !r.original.is_empty()) {
        for (start, end) in occurrences(&text.text, &rule.original, !rule.case_sensitive, rule.whole_word).into_iter().rev() {
            apply(&mut text, &mut changes, start, end, &rule.replacement, &format!("your rule for “{}”", rule.original), Source::Rule);
        }
    }
    let mut suggestions = Vec::new();
    if options.enabled {
        // First what stands alone, because the rules about neighbouring words rely on it.
        let apostrophes = contractions(&text.text, options);
        apply_all(&mut text, &mut changes, apostrophes);
        let sure = analyze(&text.text, options).into_iter().filter(|c| c.automatic).chain(lost_spaces(&text.text)).chain(spaces_before_stops(&text.text)).chain(digits_in_words(&text.text, options)).collect();
        apply_all(&mut text, &mut changes, sure);
        if options.strength != Strength::Conservative {
            let repairs = dictionary_repairs(&text.text, options);
            apply_all(&mut text, &mut changes, repairs);
            let gaps = spacing(&text.text);
            apply_all(&mut text, &mut changes, gaps);
        }
        for c in analyze(&text.text, options).into_iter().filter(|c| !c.automatic) {
            suggestions.push(Suggestion { start: c.start, end: c.end, original: text.text[c.start..c.end].into(), replacement: c.replacement, reason: c.reason.into(), raw: text.raw_range(c.start, c.end) });
        }
    }
    changes.sort_by_key(|c| c.start);
    Correction { raw: raw.into(), text: text.text, changes, suggestions }
}
fn apply(text: &mut Tracked, changes: &mut Vec<Change>, start: usize, end: usize, with: &str, reason: &str, source: Source) {
    let raw = text.raw_range(start, end);
    changes.push(Change { start: raw.0, end: raw.1, original: text.text[start..end].into(), replacement: with.into(), reason: reason.into(), source });
    text.replace(start, end, with);
}
fn apply_all(text: &mut Tracked, changes: &mut Vec<Change>, mut found: Vec<Candidate>) {
    found.sort_by_key(|c| c.start);
    let mut accepted: Vec<Candidate> = Vec::new();
    for c in found {
        if accepted.iter().all(|p| !overlaps(c.start, c.end, p.start, p.end)) {
            accepted.push(c);
        }
    }
    for c in accepted.iter().rev() {
        apply(text, changes, c.start, c.end, &c.replacement, c.reason, Source::Automatic);
    }
}
fn protected_ranges(text: &str, options: &Options) -> Vec<(usize, usize)> {
    let mut terms: Vec<&str> = Vec::new();
    for term in options.protected.iter().map(String::as_str).chain(options.rules.iter().filter(|r| r.enabled).map(|r| r.replacement.as_str())) {
        if !term.is_empty() && !terms.iter().any(|t| t.eq_ignore_ascii_case(term)) {
            terms.push(term);
        }
    }
    terms.iter().flat_map(|t| occurrences(text, t, true, true)).collect()
}

fn analyze(text: &str, options: &Options) -> Vec<Candidate> {
    let protected = protected_ranges(text, options);
    let blocked = |a: usize, b: usize| protected.iter().any(|&(c, d)| overlaps(a, b, c, d));
    let mut found: Vec<Candidate> = Vec::new();
    let mut add = |start: usize, end: usize, replacement: String, reason, confidence, automatic| {
        if !blocked(start, end) && text[start..end] != replacement {
            found.push(Candidate { start, end, replacement, reason, confidence, automatic });
        }
    };
    for rule in GRAMMAR.iter() {
        for (a, b) in rule.matches(text) {
            add(a, b, match_case(&text[a..b], rule.replacement), "the words around it fit only this reading", 0.98, true);
        }
    }
    for (a, b) in SENT_AN.matches(text) {
        add(a, b, match_case(&text[a..b], "an"), "article after “sent”", 0.98, true);
    }
    let anchors: Vec<(usize, &str)> = ADDRESSED.captures_iter(text).map(|c| (c.get(0).unwrap().start(), c.get(1).unwrap().as_str())).collect();
    for m in THANKED.captures_iter(text) {
        let name = m.name("name").unwrap();
        let similar = look_alikes(&name.as_str().to_lowercase());
        let mut names: Vec<&str> = anchors.iter().filter(|(at, n)| *at < name.start() && similar.contains(&n.to_lowercase())).map(|a| a.1).collect();
        names.dedup();
        if names.len() == 1 && !anchors.iter().any(|a| a.1.eq_ignore_ascii_case(name.as_str())) {
            add(name.start(), name.end(), match_case(name.as_str(), names[0]), "the same name was used earlier in this text", 0.97, true);
        }
    }
    for (rule, reason) in REVIEW.iter() {
        for (a, b) in rule.matches(text) {
            add(a, b, rule.replacement.into(), reason, 0.65, false);
        }
    }
    let last_word = |s: &str| TOKEN_PLAIN.find_iter(s).last().map_or(String::new(), |m| m.as_str().to_lowercase());
    let first_word = |s: &str| TOKEN_PLAIN.find(s).map_or(String::new(), |m| m.as_str().to_lowercase());
    for m in SPLIT_WORD.captures_iter(text) {
        let whole = m.get(0).unwrap();
        let (first, second) = (&m[1], &m[2]);
        let joined = format!("{first}{second}");
        let sure = dictionary::pair_frequency(&last_word(&text[..whole.start()]), &joined) > 10_000.0 && dictionary::pair_frequency(&joined, &first_word(&text[whole.end()..])) > 10_000.0;
        if dictionary::frequency(&joined) >= 10_000.0 && (!dictionary::contains(first) || !dictionary::contains(second)) {
            add(whole.start(), whole.end(), match_case(whole.as_str(), &joined), "one word split over two lines", if sure { 0.97 } else { 0.7 }, sure && options.strength != Strength::Conservative);
        }
    }
    let tokens: Vec<_> = TOKEN.find_iter(text).collect();
    for (i, m) in tokens.iter().enumerate() {
        let (word, a, b) = (m.as_str(), m.start(), m.end());
        let letters = word.chars().count();
        if !(3..=48).contains(&letters) || word.chars().any(char::is_uppercase) || blocked(a, b) || found.iter().any(|c| overlaps(a, b, c.start, c.end)) {
            continue;
        }
        let neighbour = |other: Option<&regex::Match>, gap: &str| other.filter(|_| !BREAK.is_match(gap)).map_or(String::new(), |t| t.as_str().to_lowercase());
        let before = if i > 0 { neighbour(tokens.get(i - 1), &text[tokens[i - 1].end()..a]) } else { String::new() };
        let after = tokens.get(i + 1).map_or(String::new(), |t| neighbour(Some(t), &text[b..t.start()]));
        let evidence = |candidate: &str| {
            let (l, r) = (f64::from(dictionary::pair_frequency(&before, candidate)), f64::from(dictionary::pair_frequency(candidate, &after)));
            ((1.0 + l).ln() + (1.0 + r).ln(), l, r)
        };
        let known = dictionary::contains(word);
        let mut options_for: Vec<String> = look_alikes(word).into_iter().filter(|c| dictionary::frequency(c) >= 10_000.0).collect();
        if options.strength != Strength::Conservative && !known {
            for s in dictionary::lookup(word, if options.strength == Strength::Strong { 2 } else { 1 }).into_iter().take(6) {
                if !options_for.iter().any(|o| o == s.word) {
                    options_for.push(s.word.into());
                }
            }
        }
        let mut ranked: Vec<(f64, String)> = options_for.into_iter().map(|c| (evidence(&c).0 - visual_cost(word, &c), c)).collect();
        ranked.sort_by(|x, y| y.0.total_cmp(&x.0).then_with(|| y.1.cmp(&x.1)));
        let Some((score, best)) = ranked.first().cloned() else { continue };
        let margin = score - evidence(word).0.max(ranked.get(1).map_or(0.0, |r| r.0));
        let (_, left, right) = evidence(&best);
        if margin < 5.0 || left <= 1000.0 || right <= 1000.0 || best == word {
            continue;
        }
        let automatic = !known && options.strength != Strength::Conservative && left > 10_000.0 && right > 10_000.0 && margin >= 8.0;
        found.push(Candidate { start: a, end: b, replacement: match_case(word, &best), reason: "common phrase with a look-alike letter", confidence: if automatic { 0.94 } else { 0.72 }, automatic });
    }
    found.sort_by(|x, y| y.automatic.cmp(&x.automatic).then(y.confidence.total_cmp(&x.confidence)).then(x.start.cmp(&y.start)));
    let mut accepted: Vec<Candidate> = Vec::new();
    for c in found {
        if accepted.iter().all(|p| !overlaps(c.start, c.end, p.start, p.end)) {
            accepted.push(c);
        }
    }
    accepted.sort_by_key(|c| c.start);
    accepted
}
static TOKEN_PLAIN: LazyLock<Regex> = LazyLock::new(|| build("[A-Za-z]+", false));

/// Letters-and-digits runs of 4+ that mix both, or words of 3+ letters that may contain ' ’ and -.
fn repair_tokens(text: &str) -> Vec<(usize, usize)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let offset = |i: usize| chars.get(i).map_or(text.len(), |c| c.0);
    let (mut found, mut i) = (Vec::new(), 0);
    while i < chars.len() {
        if i > 0 && joins_word(chars[i - 1].1) || !chars[i].1.is_ascii_alphanumeric() {
            i += 1;
            continue;
        }
        let run = |ok: fn(char) -> bool| (i..chars.len()).take_while(|&k| ok(chars[k].1)).count();
        let mixed = run(|c| c.is_ascii_alphanumeric());
        let slice = &chars[i..i + mixed];
        let follows = |end: usize| chars.get(end).is_some_and(|c| joins_word(c.1));
        if mixed >= 4 && slice.iter().any(|c| c.1.is_ascii_digit()) && slice.iter().any(|c| c.1.is_ascii_alphabetic()) && !follows(i + mixed) {
            found.push((offset(i), offset(i + mixed)));
            i += mixed;
            continue;
        }
        let mut length = if chars[i].1.is_ascii_alphabetic() { run(|c| c.is_ascii_alphabetic() || matches!(c, '\'' | '’' | '-')) } else { 0 };
        while length >= 3 && follows(i + length) {
            length -= 1;
        }
        if length >= 3 {
            found.push((offset(i), offset(i + length)));
            i += length;
        } else {
            i += 1;
        }
    }
    found
}
/// Letters that game fonts make look like a digit.
fn letters_like(digit: char) -> &'static str {
    match digit {
        '0' => "o",
        '1' => "li",
        '3' => "e",
        '4' => "a",
        '5' => "s",
        '6' => "bg",
        '8' => "b",
        '9' => "g",
        _ => "",
    }
}
fn contractions(text: &str, options: &Options) -> Vec<Candidate> {
    let protected = protected_ranges(text, options);
    CONTRACTED
        .find_iter(text)
        .filter(|m| !text[..m.start()].ends_with(joins_word) && !text[m.end()..].starts_with(joins_word) && !protected.iter().any(|&(c, d)| overlaps(m.start(), m.end(), c, d)))
        .filter_map(|m| {
            let full = CONTRACTIONS.iter().find(|c| c.0.eq_ignore_ascii_case(m.as_str()))?.1;
            // "Im" and "Ive" begin with a capital either way; "IM" may be an abbreviation.
            let replacement = if full.starts_with('I') { full.to_string() } else { match_case(m.as_str(), full) };
            let shouted = m.len() < 4 && m.as_str().chars().all(char::is_uppercase);
            (!shouted).then_some(Candidate { start: m.start(), end: m.end(), replacement, reason: "lost apostrophe", confidence: 0.97, automatic: true })
        })
        .collect()
}
/// "p1ace", "c10ck": digits inside a word that is common once they are read as the letters they look like.
fn digits_in_words(text: &str, options: &Options) -> Vec<Candidate> {
    let protected = protected_ranges(text, options);
    let mut found = Vec::new();
    for (a, b) in repair_tokens(text) {
        // A capital may begin a name that is written this way on purpose, such as "N0va".
        if options.strength == Strength::Conservative && text[a..b].chars().any(char::is_uppercase) {
            continue;
        }
        let word = text[a..b].to_lowercase();
        let digits: Vec<usize> = word.char_indices().filter(|c| c.1.is_ascii_digit()).map(|c| c.0).collect();
        if digits.is_empty() || digits.len() > 2 || word.len() - digits.len() < 3 || protected.iter().any(|&(c, d)| overlaps(a, b, c, d)) {
            continue;
        }
        let mut readings = vec![word.clone()];
        for at in digits {
            let looks = letters_like(word.as_bytes()[at] as char);
            readings = readings.iter().flat_map(|r| looks.chars().map(move |l| format!("{}{l}{}", &r[..at], &r[at + 1..]))).collect();
        }
        let best = readings.into_iter().map(|r| (dictionary::frequency(&r), r)).max_by(|x, y| x.0.total_cmp(&y.0));
        // "Area1" and "Phase2" are a word and a number.
        let alone = dictionary::frequency(word.trim_matches(|c: char| c.is_ascii_digit()));
        if let Some((_, reading)) = best.filter(|b| b.0 >= 10_000.0 && b.0 > alone) {
            found.push(Candidate { start: a, end: b, replacement: match_case(&text[a..b], &reading), reason: "a digit that looks like a letter", confidence: 0.96, automatic: true });
        }
    }
    found
}
fn dictionary_repairs(text: &str, options: &Options) -> Vec<Candidate> {
    let protected = protected_ranges(text, options);
    let limit = if options.strength == Strength::Strong { 2 } else { 1 };
    let mut found = Vec::new();
    for (a, b) in repair_tokens(text) {
        if protected.iter().any(|&(c, d)| overlaps(a, b, c, d)) {
            continue;
        }
        let word = &text[a..b];
        let lower = word.to_lowercase();
        let one_digit = word.chars().filter(char::is_ascii_digit).count() == 1;
        if !one_digit && (word.chars().any(char::is_uppercase) || dictionary::contains(&lower)) {
            continue;
        }
        let nearby: String = text[..a].chars().rev().take(15).collect::<Vec<_>>().into_iter().rev().collect::<String>().to_lowercase();
        let before = TOKEN_PLAIN.find_iter(&nearby).last().map_or("", |m| m.as_str());
        if let Some(s) = dictionary::lookup(&lower, limit).first().filter(|s| s.distance > 0 && s.count >= 10_000.0) {
            // At an end of the word the digit may be a number, as in "Phase2".
            let inside = lower.starts_with(|c: char| c.is_alphabetic()) && lower.ends_with(|c: char| c.is_alphabetic());
            let digit_fix = one_digit && inside && s.distance == 1 && s.word.chars().all(char::is_alphabetic);
            let shape_fix = !one_digit && dictionary::pair_frequency(before, s.word) > 10_000.0 && [("l", "i"), ("rn", "m"), ("cl", "d"), ("vv", "w")].iter().any(|(from, to)| lower.find(from).is_some_and(|i| format!("{}{to}{}", &lower[..i], &lower[i + from.len()..]) == s.word));
            if digit_fix || shape_fix {
                found.push(Candidate { start: a, end: b, replacement: match_case(word, s.word), reason: "dictionary word with one misread letter", confidence: 0.92, automatic: true });
                continue;
            }
        }
        if word.chars().count() >= 7 && word.chars().all(char::is_lowercase) {
            let (split, edits) = dictionary::segment(&lower);
            let parts: Vec<&str> = split.split(' ').collect();
            if parts.len() == 2 && parts.iter().all(|p| p.len() >= 2) && edits == 1 && parts.concat() == lower {
                found.push(Candidate { start: a, end: b, replacement: split, reason: "two dictionary words without a space", confidence: 0.90, automatic: true });
            }
        }
    }
    found
}
/// "Quiet.Something" - recognition often drops the space after a sentence, and voices then read the dot aloud.
fn lost_spaces(text: &str) -> Vec<Candidate> {
    static JOINED: LazyLock<Regex> = LazyLock::new(|| build(r"[a-z]{2}\.(?<t>)[A-Z](?:[a-z]|['’ ])", false));
    JOINED.captures_iter(text).map(|c| c.name("t").expect("part of the pattern").start()).map(|at| Candidate { start: at, end: at, replacement: " ".into(), reason: "missing space after a sentence", confidence: 0.97, automatic: true }).collect()
}
/// "to rest ." - only before full stops and commas; some languages want a space before other marks.
fn spaces_before_stops(text: &str) -> Vec<Candidate> {
    static LOOSE: LazyLock<Regex> = LazyLock::new(|| build(r"[A-Za-z0-9](?<t>[ \t]+)[.,](?:\s|$)", false));
    LOOSE.captures_iter(text).map(|c| c.name("t").expect("part of the pattern")).map(|m| Candidate { start: m.start(), end: m.end(), replacement: String::new(), reason: "no space before punctuation", confidence: 0.98, automatic: true }).collect()
}
fn spacing(text: &str) -> Vec<Candidate> {
    static BEFORE: LazyLock<Regex> = LazyLock::new(|| build(r"([ \t]+)[,.;:!?]", false));
    static EXTRA: LazyLock<Regex> = LazyLock::new(|| build(r"[ \t]{2,}", false));
    let mut found = Vec::new();
    let mut add = |start, end, replacement: &str, reason, confidence| found.push(Candidate { start, end, replacement: replacement.into(), reason, confidence, automatic: true });
    for m in BEFORE.captures_iter(text) {
        let gap = m.get(1).unwrap();
        add(gap.start(), gap.end(), "", "no space before punctuation", 0.99);
    }
    for (i, pair) in text.as_bytes().windows(2).enumerate() {
        if matches!(pair[0], b',' | b';' | b':' | b'!' | b'?') && pair[1].is_ascii_alphabetic() {
            add(i + 1, i + 1, " ", "missing space after punctuation", 0.97);
        }
    }
    for m in EXTRA.find_iter(text) {
        add(m.start(), m.end(), " ", "extra spaces", 0.99);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rule(original: &str, replacement: &str) -> Rule {
        Rule { original: original.into(), replacement: replacement.into(), ..Default::default() }
    }
    fn run(raw: &str, strength: Strength, rules: &[Rule], protected: &[&str]) -> Correction {
        let protected: Vec<String> = protected.iter().map(|s| s.to_string()).collect();
        correct(raw, &Options { enabled: true, strength, rules, protected: &protected })
    }
    #[test]
    fn rules_are_literal_apply_in_order_and_remember_the_raw_text() {
        let rules = [rule("abcdef", "xy"), rule("xy", "$1\\z")];
        let result = correct("abcdef", &Options { enabled: false, strength: Strength::Strong, rules: &rules, protected: &[] });
        assert_eq!(result.text, "$1\\z");
        assert!(result.changes.iter().all(|c| (c.start, c.end, c.source) == (0, 6, Source::Rule)));
    }
    #[test]
    fn whole_words_only_when_asked() {
        let part = Rule { whole_word: false, ..rule("an", "X") };
        assert_eq!(run("An ant's can an’t", Strength::Conservative, &[rule("an", "X")], &[]).text, "X ant's can an’t");
        assert_eq!(run("an ant", Strength::Conservative, &[part], &[]).text, "X Xt");
        let exact = Rule { case_sensitive: true, ..rule("An", "X") };
        assert_eq!(run("An an", Strength::Conservative, &[exact], &[]).text, "X an");
    }
    #[test]
    fn names_and_protected_terms_survive_every_strength() {
        for strength in [Strength::Conservative, Strength::Balanced, Strength::Strong] {
            assert_eq!(run("Xion Yohan tbe X.", strength, &[rule("X", "warrlor")], &["tbe"]).text, "Xion Yohan tbe warrlor.");
            let odd = "Aethermoor's Kaelith found Nyx'thar near Wyrmblood Keep.";
            assert_eq!(run(odd, strength, &[], &[]).text, odd);
        }
    }
    #[test]
    fn review_changes_one_place_and_refuses_an_old_choice() {
        let mut result = run("Machine ports. Machine ports.", Strength::Conservative, &[], &[]);
        assert_eq!(result.suggestions.len(), 2);
        let second = result.suggestions[1].start;
        assert!(result.review(0, true));
        assert_eq!((result.text.as_str(), result.raw.as_str()), ("Machine parts. Machine ports.", "Machine ports. Machine ports."));
        assert_eq!((result.suggestions.len(), result.suggestions[0].start), (1, second));
        assert!(result.review(0, false) && result.suggestions.is_empty() && !result.review(0, true));
        assert_eq!(result.text, "Machine parts. Machine ports.");
    }
    #[test]
    fn a_change_can_be_undone_without_losing_the_others() {
        let mut result = run("I don't hove to go bock. Take o seat.", Strength::Conservative, &[], &[]);
        assert_eq!((result.text.as_str(), result.changes.len()), ("I don't have to go back. Take a seat.", 3));
        assert!(result.undo(1));
        assert_eq!((result.text.as_str(), result.changes.len()), ("I don't have to go bock. Take a seat.", 2));
        assert!(result.undo(0) && result.undo(0) && !result.undo(0));
        assert_eq!(result.text, result.raw);
    }
    #[test]
    fn changes_are_found_in_both_texts() {
        let mut result = run("Yes. I don't hove to go bock. Take o seat.", Strength::Conservative, &[rule("Yes", "Certainly")], &[]);
        assert_eq!(result.text, "Certainly. I don't have to go back. Take a seat.");
        let shown = |c: &Correction| c.places().iter().map(|(r, t)| (c.raw[r.0..r.1].to_string(), t.map(|t| c.text[t.0..t.1].to_string()))).collect::<Vec<_>>();
        let pair = |a: &str, b: &str| (a.to_string(), Some(b.to_string()));
        assert_eq!(shown(&result), [pair("Yes", "Certainly"), pair("hove", "have"), pair("bock", "back"), pair("o", "a")]);
        result.undo(1);
        assert_eq!(shown(&result), [pair("Yes", "Certainly"), pair("bock", "back"), pair("o", "a")]);
        // Two rules that act on the same word leave one place without a counterpart instead of a wrong one.
        let chained = run("abc end", Strength::Conservative, &[rule("abc", "de"), rule("de", "fgh")], &[]);
        assert!(chained.places().iter().all(|p| p.1.is_none_or(|t| ["fgh", "de"].contains(&&chained.text[t.0..t.1]))));
    }
    #[test]
    fn a_lost_space_between_sentences_returns() {
        assert_eq!(run("Quiet.Something moved!It is 3.Five e.g.This", Strength::Conservative, &[], &[]).text, "Quiet. Something moved!It is 3.Five e.g.This");
    }
    #[test]
    fn lost_apostrophes_return_only_where_nothing_else_is_meant() {
        for strength in [Strength::Conservative, Strength::Balanced, Strength::Strong] {
            assert_eq!(run("I dont hove time. Didnt you know? Im sure theyre here, thats all. DOESNT MATTER.", strength, &[], &[]).text, "I don't have time. Didn't you know? I'm sure they're here, that's all. DOESN'T MATTER.");
            let words = "He cant and won't. Its colour. We're well. Send an IM. Dont-care, so she’s in. Let's.";
            assert_eq!(run(words, strength, &[], &[]).text, words.replace("Dont-care", "Don't-care"));
            assert_eq!(run("Ask Dont.", strength, &[], &["Dont"]).text, "Ask Dont.");
        }
    }
    #[test]
    fn digits_become_the_letters_they_look_like() {
        for strength in [Strength::Conservative, Strength::Balanced, Strength::Strong] {
            let result = run("This p1ace fel1 when the c1ock struck. A w0r1d of 5tars and St0ne.", strength, &[], &[]);
            let name = if strength == Strength::Conservative { "St0ne" } else { "Stone" };
            assert_eq!(result.text, format!("This place fell when the clock struck. A world of stars and {name}."));
            let numbers = "Phase2, Area1, the 10th and 20th, 1080p, B52s, MP3s, R2D2, room3, 4ever, v1.2, 100th";
            assert_eq!(run(numbers, strength, &[], &[]).text, numbers);
            assert_eq!(run("Meet p1ace.", strength, &[], &["p1ace"]).text, "Meet p1ace.");
        }
    }
    #[test]
    fn a_loose_full_stop_moves_to_its_word() {
        assert_eq!(run("A place to rest . Then , at last , home .", Strength::Conservative, &[], &[]).text, "A place to rest. Then, at last, home.");
        for kept in ["Wait ... what ?", "It costs .50 or so.", "Quoi ! Vraiment ?"] {
            assert_eq!(run(kept, Strength::Conservative, &[], &[]).text, kept);
        }
    }
    #[test]
    fn odd_input_is_safe() {
        for raw in ["", "\n", "’", "é1é", "l…", "5he", "a-\nb", "ﬁn", "1l1l1l", "😀 o 😀", "word’", "-----", "tbe\u{301}"] {
            run(raw, Strength::Strong, &[rule("o", ""), rule("’", "'")], &["o", ""]);
        }
    }
    #[test]
    fn a_long_passage_is_quick_once_warm() {
        warm_up();
        let text = "I don't hove to go bock. Yohan and Xion waited. ".repeat(40);
        let clock = std::time::Instant::now();
        run(&text, Strength::Balanced, &[], &[]);
        assert!(clock.elapsed().as_millis() < 150, "{:?}", clock.elapsed());
    }
}
