//! Turns recognised lines into text and judges how believable a recognition result is.
use crate::dictionary;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Word {
    pub text: String,
    /// Left, top, right, bottom in the recognised picture.
    pub rect: [f32; 4],
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub words: Vec<Word>,
}
impl Line {
    fn top(&self) -> f32 {
        self.words.iter().map(|w| w.rect[1]).fold(f32::MAX, f32::min)
    }
    fn bottom(&self) -> f32 {
        self.words.iter().map(|w| w.rect[3]).fold(f32::MIN, f32::max)
    }
    pub fn height(&self) -> f32 {
        self.bottom() - self.top()
    }
}
/// How much of the shorter of two ranges lies in the other one.
fn shared(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((a.1.min(b.1) - a.0.max(b.0)) / (a.1 - a.0).min(b.1 - b.0).max(1.0)).max(0.0)
}
/// Joins pieces of one visual row. Recognition returns them separately when a word between them was lost.
/// Pieces far apart stay separate, because they are usually columns.
pub fn join_rows(lines: Vec<Line>) -> Vec<Line> {
    let mut rows: Vec<Line> = Vec::new();
    for line in lines.into_iter().filter(|l| !l.words.is_empty()) {
        let (span, height) = ((line.top(), line.bottom()), line.height());
        let (left, right) = (line.words[0].rect[0], line.words[line.words.len() - 1].rect[2]);
        let near = |row: &Line| {
            let (l, r) = (row.words[0].rect[0], row.words[row.words.len() - 1].rect[2]);
            let gap = if left >= r { left - r } else if l >= right { l - right } else { return false };
            shared((row.top(), row.bottom()), span) > 0.6 && gap < 2.5 * height.max(row.height())
        };
        match rows.iter_mut().find(|r| near(r)) {
            Some(row) => {
                row.words.extend(line.words);
                row.words.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
            }
            None => rows.push(line),
        }
    }
    rows
}
/// Fills gaps and doubtful words of one result with believable words another pass saw in the same place.
pub fn merge(base: &mut Vec<Line>, other: &[Line]) {
    for word in other.iter().flat_map(|l| &l.words) {
        let q = quality(&word.text);
        if q.score() < 1.5 || q.ratio() < 0.9 {
            continue;
        }
        let r = word.rect;
        let on_row = |l: &Line| !l.words.is_empty() && shared((l.top(), l.bottom()), (r[1], r[3])) > 0.6 && r[3] - r[1] < l.height() * 1.6;
        let rows: Vec<usize> = (0..base.len()).filter(|&i| on_row(&base[i])).collect();
        let touching: Vec<(usize, usize)> = rows.iter().flat_map(|&l| (0..base[l].words.len()).map(move |w| (l, w))).filter(|&(l, w)| shared((base[l].words[w].rect[0], base[l].words[w].rect[2]), (r[0], r[2])) > 0.2).collect();
        let (Some(&(line, first)), Some(&(last_line, last))) = (touching.first(), touching.last()) else {
            // Free space on this row: the word was missed. Add it to the nearest piece.
            let distance = |l: &Line| l.words.iter().map(|w| (w.rect[0] - r[2]).max(r[0] - w.rect[2])).fold(f32::MAX, f32::min);
            if let Some(&nearest) = rows.iter().min_by(|a, b| distance(&base[**a]).total_cmp(&distance(&base[**b]))) {
                let words = &mut base[nearest].words;
                let at = words.iter().position(|w| w.rect[0] > r[0]).unwrap_or(words.len());
                words.insert(at, word.clone());
            }
            continue;
        };
        if line != last_line {
            continue;
        }
        let old_words = &base[line].words[first..=last];
        let old = Quality::sum(old_words.iter().map(|w| quality(&w.text)));
        let (left, right) = (old_words[0].rect[0], old_words[old_words.len() - 1].rect[2]);
        let covered = (right.min(r[2]) - left.max(r[0])) / (right.max(r[2]) - left.min(r[0]));
        // The new word must stand where the doubtful ones stood, or complete a piece of itself.
        let slack = (r[3] - r[1]) * 0.25;
        let completes = first == last && r[0] <= left + slack && r[2] >= right - slack && word.text.len() > old_words[0].text.len();
        if q.score() > old.score() + 1.0 && (old.ratio() < 0.7 && covered > 0.6 || completes) {
            base[line].words.splice(first..=last, [word.clone()]);
        }
    }
    *base = join_rows(std::mem::take(base));
}

pub fn median(values: impl Iterator<Item = f32>) -> f32 {
    let mut v: Vec<f32> = values.collect();
    v.sort_by(f32::total_cmp);
    match v.len() {
        0 => 0.0,
        n if n % 2 == 1 => v[n / 2],
        n => (v[n / 2 - 1] + v[n / 2]) / 2.0,
    }
}
/// Joins lines, with an empty line where the picture shows a clear gap, such as below a title.
pub fn layout(lines: &[Line]) -> String {
    let lines: Vec<&Line> = lines.iter().filter(|l| l.words.iter().any(|w| !w.text.trim().is_empty())).collect();
    let height = median(lines.iter().map(|l| l.height()));
    let gaps: Vec<f32> = lines.windows(2).map(|p| p[1].top() - p[0].bottom()).collect();
    let usual: Vec<f32> = gaps.iter().copied().filter(|g| *g >= 0.0).collect();
    let wide = if usual.len() <= 2 { height * 1.75 } else { (height * 1.5).max(median(usual.iter().copied()) + height * 0.5) }.max(12.0);
    let mut text = String::new();
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            text.push_str(if gaps[i - 1] >= wide { "\n\n" } else { "\n" });
        }
        for (k, word) in line.words.iter().flat_map(|w| w.text.split_whitespace()).enumerate() {
            if k > 0 {
                text.push(' ');
            }
            text.push_str(word);
        }
    }
    text
}

/// How much of a text looks like language: letters in believable words, and letters in doubtful ones.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quality {
    pub good: f32,
    pub bad: f32,
}
impl Quality {
    fn sum(parts: impl Iterator<Item = Quality>) -> Quality {
        parts.fold(Quality::default(), |a, b| Quality { good: a.good + b.good, bad: a.bad + b.bad })
    }
    pub fn score(&self) -> f32 {
        self.good - self.bad
    }
    /// 0 for noise, 1 for text made only of known words.
    pub fn ratio(&self) -> f32 {
        if self.good + self.bad == 0.0 { 0.0 } else { self.good / (self.good + self.bad) }
    }
}
pub fn quality(text: &str) -> Quality {
    let mut q = Quality::default();
    for token in text.split_whitespace() {
        let core = token.trim_matches(|c: char| !c.is_alphanumeric());
        if core.is_empty() {
            q.bad += if token.chars().all(|c| matches!(c, '.' | '…' | '-' | '—' | '–' | '&' | '!' | '?' | '"')) { 0.0 } else { token.chars().count() as f32 };
            continue;
        }
        for part in core.split(['-', '—', '–', '/', '…', '.', ',', ':', ';', '!', '?', '"']).filter(|p| !p.is_empty()) {
            let (good, bad) = judge(part);
            q.good += good;
            q.bad += bad;
        }
        // Signs that never belong inside or around words come from picture noise.
        q.bad += token.chars().filter(|c| matches!(c, '|' | '~' | '{' | '}' | '\\' | '^' | '_' | '<' | '>' | '=' | '�')).count() as f32;
    }
    q
}
fn judge(word: &str) -> (f32, f32) {
    let length = word.chars().count() as f32;
    if word.chars().all(|c| c.is_ascii_digit() || matches!(c, '%' | '\'')) {
        return (length * 0.7, 0.0);
    }
    let lower = word.to_lowercase().replace('’', "'");
    let base = lower.strip_suffix("'s").unwrap_or(&lower);
    // Very short dictionary entries include many rare abbreviations, which noise produces easily.
    let common = match base.len() {
        1 => matches!(base, "a" | "i" | "o"),
        2 => dictionary::frequency(base) >= 1e8,
        3 => dictionary::frequency(base) >= 2e6,
        _ => dictionary::contains(base) || dictionary::contains(&lower),
    };
    let mut letters = word.chars();
    let capital = letters.next().is_some_and(char::is_uppercase);
    let rest_lower = letters.all(|c| c.is_lowercase() || matches!(c, '\'' | '’'));
    if common && (rest_lower || word.chars().all(|c| !c.is_lowercase())) {
        (length, 0.0)
    } else if capital && rest_lower && length >= 3.0 && base.contains(['a', 'e', 'i', 'o', 'u', 'y']) {
        (length * 0.75, length * 0.05) // probably a name
    } else if rest_lower && length >= 4.0 && base.contains(['a', 'e', 'i', 'o', 'u', 'y']) {
        (length * 0.4, length * 0.3)
    } else {
        (0.0, length)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Words placed ten units per letter apart, as in a fixed-width font.
    fn line(text: &str, top: f32) -> Line {
        let words = text.split(' ').scan(0.0, |x, w| { let left = *x; *x += 10.0 * (w.chars().count() + 1) as f32; Some(Word { text: w.into(), rect: [left, top, *x - 10.0, top + 20.0] }) });
        Line { words: words.filter(|w| !w.text.is_empty()).collect() }
    }
    #[test]
    fn passes_complete_each_other() {
        let mut base = vec![line("I thought the gate wou1ô      until morn", 0.0), line("and then", 40.0)];
        merge(&mut base, &[line("? tho|ght the g4te would hold until morning", 0.0), line("und them", 40.0)]);
        assert_eq!(layout(&base), "I thought the gate would hold until morning\nand then");
    }
    #[test]
    fn a_title_keeps_its_distance() {
        assert_eq!(layout(&[line("Title", 0.0), line("Body", 70.0), line("wrapped  here ", 95.0)]), "Title\n\nBody\nwrapped here");
        assert_eq!(layout(&[]), "");
    }
    #[test]
    fn a_row_in_two_pieces_is_not_filled_twice() {
        let whole = line("Listen carefully: once the bell rings, you'll have about ninety seconds.", 0.0);
        let mut pieces = vec![Line { words: whole.words[..6].to_vec() }, Line { words: whole.words[8..].to_vec() }];
        assert_eq!(join_rows(pieces.clone()).len(), 2, "still apart while words are missing");
        merge(&mut pieces, std::slice::from_ref(&whole));
        assert_eq!(pieces, [whole]);
    }
    #[test]
    fn language_scores_above_noise() {
        let good = quality("Kaelith... you came back. After all this time, \"you\" actually came back. 42 don't O'Brien's Sun-spire");
        let noise = quality("K4e|i ~h . y c@me b_ck Atte r a11 th1s tlrne q wz");
        assert!(good.ratio() > 0.85 && noise.ratio() < 0.35, "{good:?} {noise:?}");
        assert!(quality("I can't promise").score() > quality("I can't pro").score());
        assert_eq!(quality("... —").ratio(), 0.0);
    }
}
