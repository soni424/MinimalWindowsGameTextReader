//! Cheap checks on each captured picture, so text recognition only runs when the text may have changed.
use crate::{ocr_text::Line, pixels::Gray};

/// Side of the squares the picture is divided into.
const CELL: usize = 8;
/// Smallest brightness step that counts as the edge of a letter.
const STEP: u8 = 24;

/// What one picture looks like compared with the ones before it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// Something changed since the previous picture.
    pub moved: bool,
    /// There is nothing with letter-like edges, so there is no text.
    pub empty: bool,
    /// The text that was read last is still there and nothing was added. Always false before anything was read.
    pub same_text: bool,
}

#[derive(Default)]
pub struct Watch {
    previous: Vec<u8>,
    size: (usize, usize),
    text: Option<Letters>,
}

/// Pixels of the text read last, and of the background right beside its strokes.
struct Letters {
    ink: Vec<u32>,
    paper: Vec<u32>,
    bright: bool,
    level: u8,
    /// Where more text would appear: behind the last word and on the line below.
    ahead: [(usize, usize, usize, usize); 2],
    ahead_ink: usize,
    letter_ink: usize,
    /// Right behind the last letter, where even a full stop or a thin "r" means that the line goes on.
    near: (usize, usize, usize, usize),
    near_ink: usize,
}

impl Watch {
    /// Forgets everything, for example after a pause or when the box changed.
    pub fn reset(&mut self) {
        *self = Watch::default();
    }
    pub fn look(&mut self, picture: &Gray) -> Look {
        let cells = edges(picture);
        let known = self.size == (picture.width, picture.height) && !self.previous.is_empty();
        if !known {
            self.text = None;
        }
        // A few changed squares are a new letter; single flickering ones are noise.
        let changed = if known { cells.iter().zip(&self.previous).filter(|(a, b)| a.abs_diff(**b) >= 6).count() } else { usize::MAX };
        let look = Look { moved: changed >= 2, empty: cells.iter().filter(|c| **c >= 3).count() < 2, same_text: self.text.as_ref().is_some_and(|t| t.still_there(picture)) };
        self.previous = cells;
        self.size = (picture.width, picture.height);
        look
    }
    /// Remembers the letters that were just read from this picture.
    pub fn remember(&mut self, picture: &Gray, lines: &[Line]) {
        self.text = Letters::new(picture, lines);
    }
    pub fn forget_text(&mut self) {
        self.text = None;
    }
}

/// Counts letter-like edges in each square.
fn edges(g: &Gray) -> Vec<u8> {
    let across = g.width.div_ceil(CELL).max(1);
    let mut cells = vec![0u8; across * g.height.div_ceil(CELL)];
    // Every other row is enough to notice a letter and halves the work.
    for y in (0..g.height).step_by(2) {
        let row = &g.data[y * g.width..(y + 1) * g.width];
        let line = &mut cells[y / CELL * across..][..across];
        for (x, pair) in row.windows(3).enumerate() {
            line[x / CELL] += u8::from(pair[0].abs_diff(pair[2]) >= STEP);
        }
    }
    cells
}

impl Letters {
    fn new(g: &Gray, lines: &[Line]) -> Option<Letters> {
        let clamp = |r: &[f32; 4], grow: f32| ((r[0] - grow).max(0.0) as usize, (r[1] - grow).max(0.0) as usize, ((r[2] + grow).ceil().max(0.0) as usize).min(g.width), ((r[3] + grow).ceil().max(0.0) as usize).min(g.height));
        let words: Vec<[f32; 4]> = lines.iter().flat_map(|l| l.words.iter().map(|w| w.rect)).collect();
        let last = lines.iter().rev().find_map(|l| l.words.last())?.rect;
        let pixels = |r: (usize, usize, usize, usize)| (r.1..r.3).flat_map(move |y| (r.0..r.2).map(move |x| y * g.width + x));
        let mut counts = [0usize; 256];
        let mut border = [0usize; 256];
        for word in &words {
            let r = clamp(word, 1.0);
            for i in pixels(r) {
                counts[g.data[i] as usize] += 1;
            }
            for y in [r.1, r.3.saturating_sub(1)] {
                for x in r.0..r.2 {
                    border[g.data[y * g.width + x] as usize] += 1;
                }
            }
        }
        let level = |counts: &[usize; 256], part: f64| {
            let wanted = (counts.iter().sum::<usize>() as f64 * part) as usize;
            let mut seen = 0;
            counts.iter().position(|c| { seen += c; seen > wanted }).unwrap_or(255) as i32
        };
        // The rows just above and below the words show the background; the letters are what differs from it most.
        let (paper, low, high) = (level(&border, 0.5), level(&counts, 0.02), level(&counts, 0.98));
        let bright = high - paper >= paper - low;
        let ink = if bright { high } else { low };
        if (ink - paper).abs() < 16 {
            return None;
        }
        let mut letters = Letters { ink: Vec::new(), paper: Vec::new(), bright, level: ((ink * 6 + paper * 4) / 10) as u8, ahead: [(0, 0, 0, 0); 2], ahead_ink: 0, letter_ink: 0, near: (0, 0, 0, 0), near_ink: 0 };
        let edge = ((ink + paper * 3) / 4) as u8;
        for word in &words {
            for i in pixels(clamp(word, 0.0)) {
                if letters.is_ink(g.data[i]) {
                    letters.ink.push(i as u32);
                } else if if bright { g.data[i] <= edge } else { g.data[i] >= edge } {
                    letters.paper.push(i as u32);
                }
            }
        }
        let characters: usize = lines.iter().flat_map(|l| &l.words).map(|w| w.text.chars().count()).sum();
        letters.letter_ink = letters.ink.len() / characters.max(1);
        for list in [&mut letters.ink, &mut letters.paper] {
            let step = list.len().div_ceil(1500).max(1);
            *list = list.iter().copied().step_by(step).collect();
        }
        let height = last[3] - last[1];
        let left = words.iter().map(|w| w[0]).fold(f32::MAX, f32::min);
        letters.ahead = [clamp(&[last[2] + height * 0.15, last[1], g.width as f32, last[3]], 0.0), clamp(&[left, last[3] + height * 0.25, g.width as f32, last[3] + height * 1.8], 0.0)];
        letters.ahead_ink = letters.ink_ahead(g);
        letters.near = clamp(&[last[2], last[1] - height * 0.5, last[2] + height * 1.1, last[3] + height * 0.3], 0.0);
        letters.near_ink = letters.ink_in(g, letters.near);
        (letters.ink.len() >= 20 && letters.paper.len() >= 20).then_some(letters)
    }
    fn is_ink(&self, value: u8) -> bool {
        if self.bright { value >= self.level } else { value <= self.level }
    }
    fn ink_in(&self, g: &Gray, (l, t, r, b): (usize, usize, usize, usize)) -> usize {
        (t..b).map(|y| g.data[y * g.width + l.min(r)..y * g.width + r].iter().filter(|v| self.is_ink(**v)).count()).sum()
    }
    fn ink_ahead(&self, g: &Gray) -> usize {
        self.ahead.iter().map(|&a| self.ink_in(g, a)).sum()
    }
    fn still_there(&self, g: &Gray) -> bool {
        let part = |list: &[u32], ink: bool| list.iter().filter(|&&i| self.is_ink(g.data[i as usize]) == ink).count() as f32 / list.len() as f32;
        // Letters must stay letters and the gaps between them must stay gaps; a flash or a new line breaks one of the two.
        part(&self.ink, true) >= 0.88 && part(&self.paper, false) >= 0.80 && self.ink_ahead(g) <= self.ahead_ink + self.letter_ink.max(6) && self.ink_in(g, self.near) <= self.near_ink + 2 + self.near_ink / 4
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr_text::Word;

    /// Draws "letters": vertical strokes two pixels wide, five pixels apart.
    fn picture(background: impl Fn(usize, usize) -> u8, letters: usize) -> (Gray, Vec<Line>) {
        let (width, height) = (320, 48);
        let mut data: Vec<u8> = (0..width * height).map(|i| background(i % width, i / width)).collect();
        for n in 0..letters {
            for y in 14..32 {
                data[y * width + 10 + n * 5..][..2].fill(240);
            }
        }
        let word = Word { text: "x".repeat(letters), rect: [10.0, 14.0, 10.0 + letters as f32 * 5.0 - 3.0, 32.0] };
        (Gray { width, height, data }, vec![Line { words: vec![word] }])
    }
    #[test]
    fn still_text_is_recognised_as_unchanged() {
        let mut watch = Watch::default();
        let (g, lines) = picture(|_, _| 20, 12);
        assert_eq!(watch.look(&g), Look { moved: true, empty: false, same_text: false });
        watch.remember(&g, &lines);
        assert_eq!(watch.look(&g), Look { moved: false, empty: false, same_text: true });
    }
    #[test]
    fn scenery_moving_behind_the_text_does_not_matter() {
        let mut watch = Watch::default();
        let scene = |shift: usize| move |x: usize, y: usize| 40 + ((x + shift) / 6 % 10 * 9 + y) as u8;
        let (g, lines) = picture(scene(0), 14);
        watch.look(&g);
        watch.remember(&g, &lines);
        for shift in 1..40 {
            assert!(watch.look(&picture(scene(shift * 7), 14).0).same_text, "shift {shift}");
        }
    }
    #[test]
    fn growing_replaced_and_removed_text_is_noticed() {
        let mut watch = Watch::default();
        let (g, lines) = picture(|_, _| 20, 12);
        watch.look(&g);
        watch.remember(&g, &lines);
        assert!(!watch.look(&picture(|_, _| 20, 14).0).same_text, "two more letters");
        assert!(!watch.look(&picture(|x, _| if x % 7 < 2 { 240 } else { 20 }, 0).0).same_text, "other letters");
        assert!(!watch.look(&picture(|_, _| 250, 0).0).same_text, "white flash");
        let blank = watch.look(&picture(|_, _| 20, 0).0);
        assert!(blank.empty && !blank.same_text);
        assert!(watch.look(&g).same_text, "the same text came back");
    }
    #[test]
    fn a_full_stop_or_thin_letter_behind_the_last_one_is_noticed() {
        let mut watch = Watch::default();
        let (g, lines) = picture(|_, _| 20, 12);
        watch.look(&g);
        watch.remember(&g, &lines);
        let end = 10 + 11 * 5 + 2;
        for (name, x, y, w, h) in [("full stop", end + 3, 30, 2, 2), ("apostrophe", end + 2, 10, 1, 5), ("comma", end + 3, 31, 1, 4), ("thin letter", end + 3, 20, 1, 12)] {
            let mut grown = picture(|_, _| 20, 12).0;
            for row in y..y + h {
                grown.data[row * 320 + x..][..w].fill(240);
            }
            assert!(!watch.look(&grown).same_text, "{name}");
        }
        assert!(watch.look(&g).same_text);
        // A prompt arrow at the end of the box is not a letter.
        let mut arrow = picture(|_, _| 20, 12).0;
        arrow.data[30 * 320 + 300..][..4].fill(240);
        assert!(watch.look(&arrow).same_text);
    }
    #[test]
    fn a_different_size_starts_over() {
        let mut watch = Watch::default();
        let (g, lines) = picture(|_, _| 20, 12);
        watch.look(&g);
        watch.remember(&g, &lines);
        assert!(!watch.look(&Gray { width: 160, height: 96, data: g.data.clone() }).same_text);
        watch.look(&Gray::default());
        watch.remember(&Gray::default(), &lines);
    }
}
