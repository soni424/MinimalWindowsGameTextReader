//! Picture preparation for OCR and change detection, on plain memory.

/// A captured picture: 4 bytes per pixel (blue, green, red, unused), rows from the top without padding.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}
/// One byte of brightness per pixel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gray {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl Frame {
    fn map(&self, value: impl Fn(u32, u32, u32) -> u8) -> Gray {
        Gray { width: self.width, height: self.height, data: self.data.chunks_exact(4).map(|p| value(p[2].into(), p[1].into(), p[0].into())).collect() }
    }
    pub fn luma(&self) -> Gray {
        self.map(|r, g, b| ((r * 77 + g * 150 + b * 29) >> 8) as u8)
    }
    /// The darkest channel. White text stays white while colourful scenery becomes dark.
    pub fn darkest(&self) -> Gray {
        self.map(|r, g, b| r.min(g).min(b) as u8)
    }
    /// The brightest channel. Coloured text on a dark box becomes bright.
    pub fn brightest(&self) -> Gray {
        self.map(|r, g, b| r.max(g).max(b) as u8)
    }
    /// The most common colour among thin bright strokes. That is the fill of the lettering, because scenery is wide and
    /// outlines are dark. For dark text it is the paper between the letters, which separates them just as well.
    pub fn stroke_color(&self, radius: usize, edge: u8) -> Option<[u8; 3]> {
        let strokes = self.luma().thin_bright(radius);
        let on = |i: &usize| strokes.data[*i] >= edge;
        let mut counts = vec![0u32; 1 << 15];
        for i in (0..strokes.data.len()).filter(on) {
            let p = &self.data[i * 4..i * 4 + 3];
            counts[(p[2] as usize >> 3) << 10 | (p[1] as usize >> 3) << 5 | p[0] as usize >> 3] += 1;
        }
        let peak = counts.iter().enumerate().max_by_key(|c| c.1).filter(|c| *c.1 > 0)?.0;
        let center = [(peak >> 10) as i32 * 8 + 4, (peak >> 5 & 31) as i32 * 8 + 4, (peak & 31) as i32 * 8 + 4];
        let (mut sum, mut n) = ([0u32; 3], 0u32);
        for i in (0..strokes.data.len()).filter(on) {
            let p = [self.data[i * 4 + 2], self.data[i * 4 + 1], self.data[i * 4]];
            if p.iter().zip(center).all(|(a, b)| (i32::from(*a) - b).abs() <= 20) {
                p.iter().zip(&mut sum).for_each(|(a, s)| *s += u32::from(*a));
                n += 1;
            }
        }
        (n >= 30).then(|| sum.map(|s| (s / n) as u8))
    }
    /// Bright where the picture has this colour, fading to black at `reach` away from it.
    pub fn near_color(&self, color: [u8; 3], reach: u8) -> Gray {
        let table: [u8; 256] = std::array::from_fn(|d| 255 - (d * 255 / usize::from(reach)).min(255) as u8);
        self.map(|r, g, b| table[[(r, color[0]), (g, color[1]), (b, color[2])].iter().map(|(a, c)| a.abs_diff(u32::from(*c))).max().unwrap_or(255) as usize])
    }
}

impl Gray {
    /// The brightness below which `part` (0..1) of the pixels lie.
    pub fn percentile(&self, part: f64) -> u8 {
        let mut counts = [0usize; 256];
        for &v in &self.data {
            counts[v as usize] += 1;
        }
        let wanted = (self.data.len() as f64 * part) as usize;
        let mut seen = 0;
        for (value, count) in counts.iter().enumerate() {
            seen += count;
            if seen > wanted {
                return value as u8;
            }
        }
        255
    }
    pub fn contrast(&self) -> u8 {
        self.percentile(0.98) - self.percentile(0.02)
    }
    fn lookup(mut self, table: &[u8; 256]) -> Gray {
        self.data.iter_mut().for_each(|v| *v = table[*v as usize]);
        self
    }
    /// Spreads `low..high` over the full range.
    pub fn stretch(self, low: u8, high: u8) -> Gray {
        let span = f64::from(high.saturating_sub(low).max(1));
        self.lookup(&std::array::from_fn(|v| ((v as f64 - f64::from(low)) / span * 255.0).round().clamp(0.0, 255.0) as u8))
    }
    pub fn stretched(self) -> Gray {
        let (low, high) = (self.percentile(0.01), self.percentile(0.99));
        self.stretch(low, high)
    }
    pub fn inverted(self) -> Gray {
        self.lookup(&std::array::from_fn(|v| 255 - v as u8))
    }
    /// Enlarges with cubic (Catmull-Rom) interpolation, which keeps letter edges crisp.
    pub fn enlarged(&self, factor: f64) -> Gray {
        let (width, height) = ((self.width as f64 * factor).round() as usize, (self.height as f64 * factor).round() as usize);
        if width == 0 || height == 0 || self.data.is_empty() {
            return self.clone();
        }
        let across = weights(self.width, width);
        let mut middle = vec![0f32; width * self.height];
        for (row, out) in self.data.chunks_exact(self.width).zip(middle.chunks_exact_mut(width)) {
            for (o, (at, w)) in out.iter_mut().zip(&across) {
                *o = at.iter().zip(w).map(|(&i, w)| f32::from(row[i]) * w).sum();
            }
        }
        let mut data = vec![0u8; width * height];
        for (out, (at, w)) in data.chunks_exact_mut(width).zip(&weights(self.height, height)) {
            let rows = at.map(|i| &middle[i * width..(i + 1) * width]);
            for (x, o) in out.iter_mut().enumerate() {
                *o = (rows[0][x] * w[0] + rows[1][x] * w[1] + rows[2][x] * w[2] + rows[3][x] * w[3]).round().clamp(0.0, 255.0) as u8;
            }
        }
        Gray { width, height, data }
    }
    /// Smallest (or largest) value in a square of `2 * radius + 1` pixels, in time that does not depend on the radius.
    fn extreme(&self, radius: usize, darkest: bool) -> Gray {
        let pass = |input: &[u8], length: usize| -> Vec<u8> {
            let size = 2 * radius + 1;
            let better = |a: u8, b: u8| if darkest { a.min(b) } else { a.max(b) };
            let worst = if darkest { 255 } else { 0 };
            let mut out = vec![0; input.len()];
            let (mut forward, mut backward) = (vec![worst; length + 2 * radius], vec![worst; length + 2 * radius]);
            for (line, out) in input.chunks_exact(length).zip(out.chunks_exact_mut(length)) {
                let at = |i: usize| if (radius..radius + length).contains(&i) { line[i - radius] } else { worst };
                let n = length + 2 * radius;
                for i in 0..n {
                    forward[i] = if i % size == 0 { at(i) } else { better(forward[i - 1], at(i)) };
                }
                for i in (0..n).rev() {
                    backward[i] = if i == n - 1 || (i + 1) % size == 0 { at(i) } else { better(backward[i + 1], at(i)) };
                }
                for (i, o) in out.iter_mut().enumerate() {
                    *o = better(backward[i], forward[i + 2 * radius]);
                }
            }
            out
        };
        if self.data.is_empty() {
            return self.clone();
        }
        let rows = pass(&self.data, self.width);
        let turned = pass(&transpose(&rows, self.width, self.height), self.height);
        Gray { width: self.width, height: self.height, data: transpose(&turned, self.height, self.width) }
    }
    /// Keeps only bright shapes thinner than the radius, such as letters, and drops everything smooth behind them.
    pub fn thin_bright(&self, radius: usize) -> Gray {
        let smooth = self.extreme(radius, true).extreme(radius, false);
        Gray { data: self.data.iter().zip(&smooth.data).map(|(a, b)| a.saturating_sub(*b)).collect(), ..*self }
    }
}
fn transpose(data: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut out = vec![0; data.len()];
    for (y, row) in data.chunks_exact(width).enumerate() {
        for (x, v) in row.iter().enumerate() {
            out[x * height + y] = *v;
        }
    }
    out
}
/// For every output position the four nearest inputs and their weights.
fn weights(from: usize, to: usize) -> Vec<([usize; 4], [f32; 4])> {
    let step = from as f64 / to as f64;
    (0..to)
        .map(|i| {
            let at = (i as f64 + 0.5) * step - 0.5;
            let (base, t) = (at.floor(), (at - at.floor()) as f32);
            let index = |k: i64| (base as i64 + k).clamp(0, from as i64 - 1) as usize;
            let (t2, t3) = (t * t, t * t * t);
            ([index(-1), index(0), index(1), index(2)], [-0.5 * t3 + t2 - 0.5 * t, 1.5 * t3 - 2.5 * t2 + 1.0, -1.5 * t3 + 2.0 * t2 + 0.5 * t, 0.5 * t3 - 0.5 * t2])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn gray(width: usize, data: &[u8]) -> Gray {
        Gray { width, height: data.len() / width, data: data.to_vec() }
    }
    #[test]
    fn channels_and_levels() {
        let f = Frame { width: 2, height: 1, data: vec![10, 200, 30, 0, 255, 255, 255, 0] };
        assert_eq!((f.darkest().data, f.brightest().data, f.luma().data[1]), (vec![10, 255], vec![200, 255], 255));
        assert_eq!(gray(4, &[50, 100, 150, 100]).stretch(50, 150).data, [0, 128, 255, 128]);
        assert_eq!(gray(2, &[0, 255]).inverted().data, [255, 0]);
    }
    #[test]
    fn enlarging_keeps_flat_areas_and_edges() {
        let g = gray(4, &[10, 10, 200, 200, 10, 10, 200, 200]).enlarged(2.0);
        assert_eq!((g.width, g.height, g.data[0], g.data[7]), (8, 4, 10, 200));
        assert!(gray(1, &[7]).enlarged(3.0).data.iter().all(|&v| v == 7));
    }
    #[test]
    fn thin_shapes_survive_and_wide_ones_vanish() {
        let mut data = vec![40u8; 30 * 9];
        for y in 0..9 {
            data[y * 30 + 5] = 240; // one-pixel stroke
            data[y * 30 + 15..y * 30 + 30].fill(200); // wide bright area
        }
        let thin = gray(30, &data).thin_bright(3);
        assert_eq!((thin.data[4 * 30 + 5], thin.data[4 * 30 + 8], thin.data[4 * 30 + 22]), (200, 0, 0));
    }
}
