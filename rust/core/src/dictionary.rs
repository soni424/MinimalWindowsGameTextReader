//! English word and word-pair frequencies, searched in place inside the executable (no loading, no heap copy).
//!
//! `lookup` and `segment` return the same answers as the SymSpell library the C# app used; `tests/parity.rs` checks that
//! against recorded results.

static WORDS: &[u8] = include_bytes!("../data/words.bin");
static PAIRS: &[u8] = include_bytes!("../data/pairs.bin");
/// Corpus size used by SymSpell to turn a count into a probability.
const CORPUS: f64 = 1_024_908_267_229.0;

fn u32_at(data: &[u8], index: usize) -> u32 {
    u32::from_le_bytes(data[index * 4..index * 4 + 4].try_into().unwrap())
}
fn f32_at(data: &[u8], index: usize) -> f32 {
    f32::from_bits(u32_at(data, index))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub word: &'static str,
    pub distance: usize,
    pub count: f32,
}

pub fn len() -> usize {
    u32_at(WORDS, 0) as usize
}
fn word_at(index: usize) -> &'static str {
    let n = len();
    let (offsets, text) = (1 + n, 4 * (1 + n + n + 1));
    let (a, b) = (u32_at(WORDS, offsets + index) as usize, u32_at(WORDS, offsets + index + 1) as usize);
    // The packer writes whole UTF-8 words, so a failure here means a damaged build.
    std::str::from_utf8(&WORDS[text + a..text + b]).unwrap_or("")
}
fn find(word: &str) -> Option<usize> {
    let (mut low, mut high) = (0, len());
    while low < high {
        let middle = (low + high) / 2;
        match word_at(middle).as_bytes().cmp(word.as_bytes()) {
            std::cmp::Ordering::Less => low = middle + 1,
            std::cmp::Ordering::Greater => high = middle,
            std::cmp::Ordering::Equal => return Some(middle),
        }
    }
    None
}
/// How often a lower-case word occurs; 0 when it is not a dictionary word.
pub fn frequency(word: &str) -> f32 {
    find(word).map_or(0.0, |i| f32_at(WORDS, 1 + i))
}
pub fn contains(word: &str) -> bool {
    find(word).is_some()
}
/// How often `right` follows `left`; 0 when the pair is not listed.
pub fn pair_frequency(left: &str, right: &str) -> f32 {
    if left.is_empty() || right.is_empty() {
        return 0.0;
    }
    let (Some(a), Some(b)) = (find(left), find(right)) else { return 0.0 };
    let n = len();
    let total = (PAIRS.len() / 4 - (n + 1)) / 2;
    let (mut low, mut high) = (u32_at(PAIRS, a) as usize, u32_at(PAIRS, a + 1) as usize);
    while low < high {
        let middle = (low + high) / 2;
        let found = u32_at(PAIRS, n + 1 + middle) as usize;
        if found == b {
            return f32_at(PAIRS, n + 1 + total + middle);
        }
        if found < b { low = middle + 1 } else { high = middle }
    }
    0.0
}

/// Optimal string alignment distance (edits plus swapped neighbours), or `None` above `limit`.
pub fn distance(a: &[u8], b: &[u8], limit: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > limit {
        return None;
    }
    if a.len() > 63 || b.len() > 63 {
        return None;
    }
    let (mut before, mut previous, mut current) = ([0usize; 64], [0usize; 64], [0usize; 64]);
    for (j, cell) in previous.iter_mut().enumerate().take(b.len() + 1) {
        *cell = j;
    }
    for i in 1..=a.len() {
        current[0] = i;
        let mut best = i;
        for j in 1..=b.len() {
            let same = a[i - 1] == b[j - 1];
            let mut value = (previous[j] + 1).min(current[j - 1] + 1).min(previous[j - 1] + usize::from(!same));
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                value = value.min(before[j - 2] + 1);
            }
            current[j] = value;
            best = best.min(value);
        }
        if best > limit {
            return None;
        }
        (before, previous, current) = (previous, current, before);
    }
    Some(previous[b.len()]).filter(|d| *d <= limit)
}
fn letters(word: &[u8]) -> u32 {
    word.iter().fold(0, |mask, c| mask | 1 << (c & 31))
}

/// Every dictionary word at the smallest edit distance not above `limit`, most frequent first.
pub fn lookup(word: &str, limit: usize) -> Vec<Suggestion> {
    if let Some(i) = find(word) {
        return vec![Suggestion { word: word_at(i), distance: 0, count: f32_at(WORDS, 1 + i) }];
    }
    let (bytes, mask) = (word.as_bytes(), letters(word.as_bytes()));
    let (mut best, mut found) = (limit, Vec::new());
    for i in 0..len() {
        let candidate = word_at(i);
        // One edit changes at most two letters of the set, so most words are skipped without comparing them.
        if candidate.len().abs_diff(bytes.len()) > best || (letters(candidate.as_bytes()) ^ mask).count_ones() as usize > 2 * best {
            continue;
        }
        if let Some(d) = distance(bytes, candidate.as_bytes(), best) {
            if d < best {
                best = d;
                found.clear();
            }
            found.push(Suggestion { word: candidate, distance: d, count: f32_at(WORDS, 1 + i) });
        }
    }
    found.retain(|s| s.distance == best);
    found.sort_by(|a, b| b.count.total_cmp(&a.count));
    found
}

/// Splits run-together text into words. Returns the corrected text and the number of edits, spaces included.
/// A step-by-step port of SymSpell's `WordSegmentation`: `parts` is a ring holding the best split ending at each letter.
pub fn segment(input: &str) -> (String, usize) {
    #[derive(Clone, Default)]
    struct Part {
        text: String,
        edits: usize,
        probability: f64,
    }
    const LONGEST: usize = 28;
    if !input.is_ascii() || input.is_empty() {
        return (input.to_owned(), 0);
    }
    let window = LONGEST.min(input.len());
    let mut parts = vec![Part::default(); window];
    for j in 0..input.len() {
        let previous = (j + window - 1) % window;
        for i in 1..=(input.len() - j).min(window) {
            let piece = &input[j..j + i];
            let (text, edits, probability) = match lookup(piece, 2).first() {
                Some(s) => (s.word, s.distance, (f64::from(s.count) / CORPUS).log10()),
                // Unknown text: every letter counts as an edit and the estimate falls with its length.
                None => (piece, piece.len(), (10.0 / (CORPUS * 10f64.powi(piece.len() as i32))).log10()),
            };
            let target = (previous + i) % window;
            if j == 0 {
                parts[target] = Part { text: text.to_owned(), edits, probability };
                continue;
            }
            let (from, old) = (&parts[previous], &parts[target]);
            let (joined, total) = (from.edits + edits, from.probability + probability);
            let likelier = (joined == old.edits || joined + 1 == old.edits) && old.probability < total;
            if i == LONGEST || likelier || joined + 1 < old.edits {
                parts[target] = Part { text: format!("{} {text}", from.text), edits: joined + 1, probability: total };
            }
        }
    }
    let last = parts.swap_remove((input.len() - 1) % window);
    (last.text, last.edits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_words_and_pairs() {
        assert_eq!(len(), 82_834);
        assert!(frequency("the") > 2e10 && frequency("zzzz") == 0.0 && contains("can't"));
        assert!(pair_frequency("of", "the") > 1e9 && pair_frequency("zebra", "quantum") == 0.0 && pair_frequency("", "the") == 0.0);
    }
    #[test]
    fn distances_count_edits_and_swaps() {
        for (a, b, d) in [("have", "hove", 1), ("form", "from", 1), ("kitten", "sitting", 3), ("", "ab", 2)] {
            assert_eq!(distance(a.as_bytes(), b.as_bytes(), 3), Some(d), "{a} {b}");
        }
        assert_eq!(distance(b"abcdef", b"uvwxyz", 2), None);
    }
    #[test]
    fn nearest_words_come_most_frequent_first() {
        let found = lookup("becouse", 2);
        assert_eq!((found[0].word, found[0].distance), ("because", 1));
        assert!(found.windows(2).all(|w| w[0].count >= w[1].count));
        assert!(lookup("qqqqqqqqq", 2).is_empty());
    }
    #[test]
    fn missing_spaces_are_found() {
        assert_eq!(segment("ofthe"), ("of the".into(), 1));
        assert_eq!(segment("longroad"), ("long road".into(), 1));
    }
}
