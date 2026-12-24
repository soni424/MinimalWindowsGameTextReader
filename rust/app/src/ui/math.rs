//! Arranges and draws formulas.
use super::{canvas::{Canvas, Color, R}, text::{Family, Flow, Font, Fonts, Layout}};
use gtr_core::tex::{Class, GridKind, Math};
use std::rc::Rc;

/// A finished formula. `up` and `down` are the distances from the baseline to its top and bottom.
#[derive(Clone, Default)]
pub struct Formula {
    pub width: f32,
    pub up: f32,
    pub down: f32,
    parts: Vec<Part>,
}
#[derive(Clone)]
enum Part {
    /// Letters: the layout, its left edge and the height of its baseline.
    Letters(Rc<Layout>, f32, f32),
    Bar(R),
    Stroke((f32, f32), (f32, f32), f32),
}
impl Formula {
    pub fn height(&self) -> f32 {
        self.up + self.down
    }
    /// Draws with the left end of the baseline at a point.
    pub fn draw(&self, canvas: &mut Canvas, fonts: &Fonts, x: f32, y: f32, color: Color) {
        for part in &self.parts {
            match part {
                Part::Letters(l, dx, dy) => { canvas.draw(fonts, l, x + dx, y + dy - l.baseline(), color, true); }
                Part::Bar(r) => canvas.fill(&r.shift(x, y), color),
                Part::Stroke(a, b, w) => canvas.line((x + a.0, y + a.1), (x + b.0, y + b.1), *w, color),
            }
        }
    }
    fn put(&mut self, other: Formula, x: f32, y: f32) {
        self.up = self.up.max(other.up - y);
        self.down = self.down.max(other.down + y);
        self.width = self.width.max(x + other.width);
        self.parts.extend(other.parts.into_iter().map(|p| match p {
            Part::Letters(l, dx, dy) => Part::Letters(l, dx + x, dy + y),
            Part::Bar(r) => Part::Bar(r.shift(x, y)),
            Part::Stroke(a, b, w) => Part::Stroke((a.0 + x, a.1 + y), (b.0 + x, b.1 + y), w),
        }));
    }
}

pub fn arrange(fonts: &Fonts, math: &Math, size: f32, display: bool) -> Formula {
    Setter { fonts }.set(math, size, display)
}
struct Setter<'a> {
    fonts: &'a Fonts,
}
/// Height of the middle line that fractions and brackets are centred on, in letter sizes.
const AXIS: f32 = 0.26;

/// Single letters of formulas are set in mathematical italics.
fn italic(text: &str) -> String {
    let mut chars = text.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else { return text.into() };
    let shifted = match c {
        'h' => '\u{210E}' as u32,
        'a'..='z' => 0x1D44E + (c as u32 - 'a' as u32),
        'A'..='Z' => 0x1D434 + (c as u32 - 'A' as u32),
        'α'..='ω' => 0x1D6FC + (c as u32 - 'α' as u32),
        _ => c as u32,
    };
    char::from_u32(shifted).unwrap_or(c).to_string()
}
impl Setter<'_> {
    fn letters(&self, text: &str, size: f32) -> Formula {
        self.letters_in(text, Font::sized(size).with(Family::Math), size)
    }
    fn letters_in(&self, text: &str, font: Font, size: f32) -> Formula {
        let layout = self.fonts.label(text, font, 1e5, Flow::Line);
        let tall = text.chars().any(|c| c.is_uppercase() || c.is_ascii_digit() || "bdfhklt()[]{}|∑∏∫∂".contains(c));
        let deep = text.chars().any(|c| "gjpqy()[]{}|,;∫∑∏μρβφψ".contains(c));
        Formula { width: layout.size().0, up: size * if tall { 0.72 } else { 0.5 }, down: size * if deep { 0.22 } else { 0.02 }, parts: vec![Part::Letters(layout, 0.0, 0.0)] }
    }
    fn set(&self, math: &Math, size: f32, display: bool) -> Formula {
        let line = (size * 0.055).max(0.8);
        match math {
            Math::Row(parts) => {
                let (mut row, mut x) = (Formula { up: size * 0.5, ..Default::default() }, 0.0);
                for (i, part) in parts.iter().enumerate() {
                    let room = match part {
                        // A sign at the beginning belongs to the number after it.
                        Math::Sign(_, Class::Binary) if i > 0 && !matches!(parts[i - 1], Math::Sign(_, Class::Relation | Class::Binary)) => 0.2,
                        Math::Sign(_, Class::Relation) => 0.26,
                        _ => 0.0,
                    } * size;
                    let after = match part {
                        Math::Sign(_, Class::Comma) => 0.17 * size,
                        Math::Text(_) if matches!(parts.get(i + 1), Some(Math::Sign(_, Class::Plain) | Math::Script { .. } | Math::Text(_))) => 0.15 * size,
                        Math::Big(..) => 0.12 * size,
                        Math::Script { base, .. } if matches!(**base, Math::Big(..) | Math::Text(_)) => 0.15 * size,
                        _ => room,
                    };
                    let set = self.set(part, size, display);
                    let width = set.width;
                    row.put(set, x + room, 0.0);
                    x += room + width + after;
                }
                row.width = x.max(0.0);
                row
            }
            Math::Sign(s, _) => self.letters(&italic(s), size),
            Math::Text(t) => self.letters_in(t, Font::sized(size).with(Family::Math), size),
            Math::Space(w) => Formula { width: w * size, ..Default::default() },
            Math::Big(s, _) => {
                if s.chars().all(|c| c.is_ascii_alphabetic()) {
                    return self.letters(s, size);
                }
                let factor = if display { 1.5 } else { 1.15 };
                let mut sign = self.letters(s, size * factor);
                let shift = size * factor * 0.33 - size * AXIS;
                let mut out = Formula::default();
                sign.up = size * factor * 0.75;
                sign.down = size * factor * 0.22;
                out.put(sign, 0.0, shift);
                out
            }
            Math::Fraction(top, bottom) => {
                let inner = if display { size } else { (size * 0.75).max(9.0) };
                let (t, b) = (self.set(top, inner, false), self.set(bottom, inner, false));
                let (width, gap) = (t.width.max(b.width) + size * 0.24, size * 0.16);
                let axis = -size * AXIS;
                let mut out = Formula::default();
                let (tx, ty) = ((width - t.width) / 2.0, axis - gap - t.down);
                let (bx, by) = ((width - b.width) / 2.0, axis + gap + b.up);
                out.put(t, tx, ty);
                out.put(b, bx, by);
                out.parts.push(Part::Bar(R::new(size * 0.04, axis - line / 2.0, width - size * 0.08, line)));
                out.width = width;
                out
            }
            Math::Root(index, inner) => {
                let inner = self.set(inner, size, display);
                let (up, down) = (inner.up.max(size * 0.6) + size * 0.14, inner.down);
                let hook = size * 0.5;
                let mut out = Formula::default();
                let (width, start) = (inner.width, index.as_ref().map_or(0.0, |_| size * 0.18));
                out.put(inner, start + hook + size * 0.06, 0.0);
                if let Some(i) = index {
                    out.put(self.set(i, size * 0.55, false), 0.0, -up * 0.55);
                }
                let (left, foot) = (start, down.max(size * 0.02));
                out.parts.push(Part::Stroke((left, -up * 0.38), (left + hook * 0.28, -up * 0.45), line));
                out.parts.push(Part::Stroke((left + hook * 0.28, -up * 0.45), (left + hook * 0.55, foot), line * 1.7));
                out.parts.push(Part::Stroke((left + hook * 0.55, foot), (left + hook, -up), line));
                out.parts.push(Part::Stroke((left + hook, -up), (left + hook + width + size * 0.12, -up), line));
                out.up = out.up.max(up + line);
                out.width = left + hook + width + size * 0.16;
                out
            }
            Math::Script { base, above, below } => {
                let small = (size * 0.7).max(8.0);
                let limits = display && matches!(&**base, Math::Big(_, true));
                let b = self.set(base, size, display);
                let (above, below) = (above.as_ref().map(|a| self.set(a, small, false)), below.as_ref().map(|a| self.set(a, small, false)));
                let mut out = Formula::default();
                if limits {
                    let width = b.width.max(above.as_ref().map_or(0.0, |a| a.width)).max(below.as_ref().map_or(0.0, |a| a.width));
                    let (bw, bu, bd) = (b.width, b.up, b.down);
                    out.put(b, (width - bw) / 2.0, 0.0);
                    if let Some(a) = above {
                        let (x, y) = ((width - a.width) / 2.0, -bu - size * 0.1 - a.down);
                        out.put(a, x, y);
                    }
                    if let Some(a) = below {
                        let (x, y) = ((width - a.width) / 2.0, bd + size * 0.12 + a.up);
                        out.put(a, x, y);
                    }
                    out.width = width;
                    return out;
                }
                let (x, up, down) = (b.width + size * 0.04, b.up, b.down);
                out.put(b, 0.0, 0.0);
                let mut width = x;
                if let Some(a) = above {
                    width = width.max(x + a.width);
                    let y = -(up - small * 0.28).max(size * 0.36);
                    out.put(a, x, y);
                }
                if let Some(a) = below {
                    width = width.max(x + a.width);
                    let y = (down + small * 0.12).max(size * 0.17);
                    out.put(a, x, y);
                }
                out.width = width + size * 0.04;
                out
            }
            Math::Fence(open, inner, close) => {
                let inner = self.set(inner, size, display);
                let axis = -size * AXIS;
                let half = (inner.up + axis).max(inner.down - axis).max(size * 0.5) + size * 0.06;
                let mut out = Formula::default();
                let left = self.bracket(open, size, half, line, false);
                let (lw, iw) = (left.width, inner.width);
                out.put(left, 0.0, axis);
                out.put(inner, lw + size * 0.06, 0.0);
                let right = self.bracket(close, size, half, line, true);
                let rw = right.width;
                out.put(right, lw + iw + size * 0.12, axis);
                out.width = lw + iw + rw + size * 0.12;
                out
            }
            Math::Grid(kind, rows) => {
                let cells: Vec<Vec<Formula>> = rows.iter().map(|r| r.iter().map(|c| self.set(c, size, display && *kind == GridKind::Aligned)).collect()).collect();
                let columns = cells.iter().map(Vec::len).max().unwrap_or(0);
                let widths: Vec<f32> = (0..columns).map(|c| cells.iter().filter_map(|r| r.get(c)).map(|f| f.width).fold(0.0, f32::max)).collect();
                let gap = if *kind == GridKind::Aligned { size * 0.12 } else { size * 0.9 };
                let heights: Vec<(f32, f32)> = cells.iter().map(|r| (r.iter().map(|f| f.up).fold(size * 0.7, f32::max), r.iter().map(|f| f.down).fold(size * 0.25, f32::max))).collect();
                let leading = size * 0.35;
                let total: f32 = heights.iter().map(|h| h.0 + h.1).sum::<f32>() + leading * (cells.len().max(1) - 1) as f32;
                let mut out = Formula::default();
                let mut y = -size * AXIS - total / 2.0;
                for (row, (up, down)) in cells.into_iter().zip(heights) {
                    let mut x = 0.0;
                    for (c, cell) in row.into_iter().enumerate() {
                        let spare = widths[c] - cell.width;
                        let shift = match kind { GridKind::Matrix => spare / 2.0, GridKind::Cases => 0.0, GridKind::Aligned if c % 2 == 0 => spare, _ => 0.0 };
                        out.put(cell, x + shift, y + up);
                        x += widths[c] + gap;
                    }
                    y += up + down + leading;
                }
                out.width = widths.iter().sum::<f32>() + gap * (columns.max(1) - 1) as f32;
                out
            }
            Math::Accent(sign, inner) => {
                let inner = self.set(inner, size, display);
                let (w, top) = (inner.width.max(size * 0.3), -inner.up - size * 0.1);
                let mut out = inner;
                let stroke = |a, b| Part::Stroke(a, b, line);
                match sign {
                    '¯' => out.parts.push(stroke((0.0, top), (w, top))),
                    '_' => { let y = out.down + size * 0.1; out.parts.push(stroke((0.0, y), (w, y))); out.down = y + line }
                    '→' => {
                        let tip = size * 0.11;
                        out.parts.extend([stroke((0.0, top - tip * 0.5), (w, top - tip * 0.5)), stroke((w - tip, top - tip * 1.3), (w, top - tip * 0.5)), stroke((w - tip, top + tip * 0.3), (w, top - tip * 0.5))]);
                    }
                    '^' => out.parts.extend([stroke((w * 0.2, top), (w * 0.5, top - size * 0.13)), stroke((w * 0.5, top - size * 0.13), (w * 0.8, top))]),
                    '~' => out.parts.extend([stroke((w * 0.15, top), (w * 0.38, top - size * 0.08)), stroke((w * 0.38, top - size * 0.08), (w * 0.62, top)), stroke((w * 0.62, top), (w * 0.85, top - size * 0.08))]),
                    dots => {
                        let r = size * 0.05;
                        for x in if *dots == '¨' { vec![w * 0.35, w * 0.65] } else { vec![w * 0.5] } {
                            out.parts.push(Part::Stroke((x, top - r), (x, top - r), r * 2.0));
                        }
                    }
                }
                out.up += size * 0.26;
                out.width = w;
                out
            }
        }
    }
    /// A bracket around `half` above and below the middle line.
    fn bracket(&self, sign: &str, size: f32, half: f32, line: f32, closing: bool) -> Formula {
        if sign.is_empty() {
            return Formula::default();
        }
        if half < size * 0.62 && !matches!(sign, "|" | "‖") {
            let mut out = Formula::default();
            out.put(self.letters(sign, size), 0.0, size * AXIS);
            return out;
        }
        let w = size * if matches!(sign, "|" | "‖") { 0.3 } else { 0.38 };
        let mut parts = Vec::new();
        // Shapes are given for the opening side and mirrored for the closing one.
        let mut path = |points: &[(f32, f32)]| {
            let place = |p: (f32, f32)| ((if closing { 1.0 - p.0 } else { p.0 }) * w, p.1 * half);
            for pair in points.windows(2) {
                parts.push(Part::Stroke(place(pair[0]), place(pair[1]), line * 1.15));
            }
        };
        match sign {
            "(" | ")" => path(&(0..=12).map(|i| { let a = (i as f32 / 12.0 - 0.5) * 2.0; (0.2 + 0.62 * a * a, a) }).collect::<Vec<_>>()),
            "[" | "]" => path(&[(0.85, -1.0), (0.3, -1.0), (0.3, 1.0), (0.85, 1.0)]),
            "⌊" | "⌋" => path(&[(0.3, -1.0), (0.3, 1.0), (0.85, 1.0)]),
            "⌈" | "⌉" => path(&[(0.85, -1.0), (0.3, -1.0), (0.3, 1.0)]),
            "{" | "}" => path(&[(0.9, -1.0), (0.62, -0.95), (0.5, -0.82), (0.5, -0.2), (0.4, -0.06), (0.12, 0.0), (0.4, 0.06), (0.5, 0.2), (0.5, 0.82), (0.62, 0.95), (0.9, 1.0)]),
            "⟨" | "⟩" | "<" | ">" => path(&[(0.8, -1.0), (0.25, 0.0), (0.8, 1.0)]),
            "‖" => { path(&[(0.3, -1.0), (0.3, 1.0)]); path(&[(0.7, -1.0), (0.7, 1.0)]) }
            _ => path(&[(0.5, -1.0), (0.5, 1.0)]),
        }
        Formula { width: w, up: half, down: half, parts }
    }
}
