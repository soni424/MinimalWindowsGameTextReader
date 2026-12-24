//! Draws into plain memory: rectangles with round corners, lines, pictures and letters.
//!
//! No graphics card is involved. That keeps the app small beside a game, and every view can also be drawn without a
//! window, which the picture tests rely on.
use super::text::Glyph;

/// A colour as 0xRRGGBB with separate opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub rgb: u32,
    pub alpha: f32,
}
impl Color {
    pub const fn new(rgb: u32) -> Color {
        Color { rgb, alpha: 1.0 }
    }
    pub const fn fade(self, alpha: f32) -> Color {
        Color { rgb: self.rgb, alpha: self.alpha * alpha }
    }
    pub fn channels(self) -> [u8; 3] {
        [(self.rgb >> 16) as u8, (self.rgb >> 8) as u8, self.rgb as u8]
    }
    /// A mix of two opaque colours.
    pub fn mix(self, other: Color, part: f32) -> Color {
        let (a, b) = (self.channels(), other.channels());
        let c = |i: usize| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * part).round() as u32;
        Color { rgb: c(0) << 16 | c(1) << 8 | c(2), alpha: self.alpha + (other.alpha - self.alpha) * part }
    }
}

/// A rectangle in display-independent units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl R {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> R {
        R { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn inset(&self, by: f32) -> R {
        self.pad(by, by)
    }
    pub fn pad(&self, x: f32, y: f32) -> R {
        R::new(self.x + x, self.y + y, (self.w - 2.0 * x).max(0.0), (self.h - 2.0 * y).max(0.0))
    }
    pub fn shift(&self, x: f32, y: f32) -> R {
        R::new(self.x + x, self.y + y, self.w, self.h)
    }
    pub fn overlap(&self, o: &R) -> R {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        R::new(x, y, (self.right().min(o.right()) - x).max(0.0), (self.bottom().min(o.bottom()) - y).max(0.0))
    }
    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }
    /// A smaller rectangle in the middle.
    pub fn center(&self, w: f32, h: f32) -> R {
        R::new(self.x + (self.w - w) / 2.0, self.y + (self.h - h) / 2.0, w, h)
    }
    /// Cuts a strip off one side, leaving `gap` between it and what remains.
    pub fn take_top(&mut self, h: f32, gap: f32) -> R {
        let strip = R::new(self.x, self.y, self.w, h.min(self.h));
        let cut = (h + gap).min(self.h);
        (self.y, self.h) = (self.y + cut, self.h - cut);
        strip
    }
    pub fn take_bottom(&mut self, h: f32, gap: f32) -> R {
        let h = h.min(self.h);
        let strip = R::new(self.x, self.bottom() - h, self.w, h);
        self.h = (self.h - h - gap).max(0.0);
        strip
    }
    pub fn take_left(&mut self, w: f32, gap: f32) -> R {
        let strip = R::new(self.x, self.y, w.min(self.w), self.h);
        let cut = (w + gap).min(self.w);
        (self.x, self.w) = (self.x + cut, self.w - cut);
        strip
    }
    pub fn take_right(&mut self, w: f32, gap: f32) -> R {
        let w = w.min(self.w);
        let strip = R::new(self.right() - w, self.y, w, self.h);
        self.w = (self.w - w - gap).max(0.0);
        strip
    }
}

/// The picture being drawn: 0x00RRGGBB per pixel, rows from the top.
pub struct Canvas<'a> {
    pub pixels: &'a mut [u32],
    pub width: usize,
    pub height: usize,
    pub scale: f32,
    /// Left, top, right, bottom in pixels; nothing outside changes.
    clip: [i32; 4],
}

fn blend(back: u32, front: [u8; 3], alpha: u32) -> u32 {
    // Two channels at once; 256 steps of opacity are as fine as the screen shows.
    let front = u32::from(front[0]) << 16 | u32::from(front[1]) << 8 | u32::from(front[2]);
    let (a, b) = (alpha, 256 - alpha);
    let rb = ((back & 0xFF00FF) * b + (front & 0xFF00FF) * a) >> 8 & 0xFF00FF;
    let g = ((back & 0x00FF00) * b + (front & 0x00FF00) * a) >> 8 & 0x00FF00;
    rb | g
}

impl<'a> Canvas<'a> {
    pub fn new(pixels: &'a mut [u32], width: usize, height: usize, scale: f32) -> Canvas<'a> {
        assert!(pixels.len() >= width * height);
        Canvas { pixels, width, height, scale, clip: [0, 0, width as i32, height as i32] }
    }
    pub fn size(&self) -> R {
        R::new(0.0, 0.0, self.width as f32 / self.scale, self.height as f32 / self.scale)
    }
    fn px(&self, value: f32) -> i32 {
        (value * self.scale).round() as i32
    }
    fn edges(&self, r: &R) -> [i32; 4] {
        [self.px(r.x), self.px(r.y), self.px(r.right()), self.px(r.bottom())]
    }
    /// Draws only inside `area` (and the current limit) until the returned value is given back to `unclip`.
    pub fn clip(&mut self, area: &R) -> [i32; 4] {
        let e = self.edges(area);
        let old = self.clip;
        self.clip = [e[0].max(old[0]), e[1].max(old[1]), e[2].min(old[2]), e[3].min(old[3])];
        old
    }
    pub fn unclip(&mut self, old: [i32; 4]) {
        self.clip = old;
    }
    /// The part that can currently be drawn on.
    pub fn limits(&self) -> R {
        let [l, t, r, b] = self.clip.map(|v| v as f32 / self.scale);
        R::new(l, t, (r - l).max(0.0), (b - t).max(0.0))
    }
    /// Whether anything drawn in this rectangle could be seen.
    pub fn shows(&self, r: &R) -> bool {
        let e = self.edges(r);
        e[0].max(self.clip[0]) < e[2].min(self.clip[2]) && e[1].max(self.clip[1]) < e[3].min(self.clip[3])
    }
    fn span(&mut self, y: i32, from: i32, to: i32, color: [u8; 3], alpha: u32) {
        let (from, to) = (from.max(self.clip[0]), to.min(self.clip[2]));
        if from >= to || y < self.clip[1] || y >= self.clip[3] || alpha == 0 {
            return;
        }
        let row = &mut self.pixels[y as usize * self.width + from as usize..][..(to - from) as usize];
        if alpha >= 256 {
            row.fill(u32::from(color[0]) << 16 | u32::from(color[1]) << 8 | u32::from(color[2]));
        } else {
            row.iter_mut().for_each(|p| *p = blend(*p, color, alpha));
        }
    }
    fn dot(&mut self, x: i32, y: i32, color: [u8; 3], alpha: u32) {
        if x >= self.clip[0] && x < self.clip[2] && y >= self.clip[1] && y < self.clip[3] && alpha > 0 {
            let p = &mut self.pixels[y as usize * self.width + x as usize];
            *p = blend(*p, color, alpha.min(256));
        }
    }
    pub fn fill(&mut self, r: &R, color: Color) {
        let e = self.edges(r);
        for y in e[1].max(self.clip[1])..e[3].min(self.clip[3]) {
            self.span(y, e[0], e[2], color.channels(), (color.alpha * 256.0) as u32);
        }
    }
    /// A filled rectangle with round corners.
    pub fn round(&mut self, r: &R, radius: f32, color: Color) {
        let [l, t, right, b] = self.edges(r);
        let radius = (radius * self.scale).min((right - l) as f32 / 2.0).min((b - t) as f32 / 2.0);
        let (c, alpha) = (color.channels(), color.alpha * 256.0);
        let corner = radius.ceil() as i32;
        for y in t.max(self.clip[1])..b.min(self.clip[3]) {
            // Distance of this row from the nearest straight part of the side.
            let from_edge = (y - t).min(b - 1 - y);
            if from_edge >= corner {
                self.span(y, l, right, c, alpha as u32);
                continue;
            }
            let dy = radius - from_edge as f32 - 0.5;
            self.span(y, l + corner, right - corner, c, alpha as u32);
            for i in 0..corner {
                let dx = radius - i as f32 - 0.5;
                let cover = if dx <= 0.0 || dy <= 0.0 { 1.0 } else { (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0) };
                self.dot(l + i, y, c, (alpha * cover) as u32);
                self.dot(right - 1 - i, y, c, (alpha * cover) as u32);
            }
        }
    }
    /// The outline of a rectangle with round corners, drawn inside its edge.
    pub fn outline(&mut self, r: &R, radius: f32, width: f32, color: Color) {
        let [l, t, right, b] = self.edges(r);
        let width = (width * self.scale).max(1.0);
        let (cx, cy) = ((l + right) as f32 / 2.0, (t + b) as f32 / 2.0);
        let (hw, hh) = ((right - l) as f32 / 2.0, (b - t) as f32 / 2.0);
        let radius = (radius * self.scale).min(hw).min(hh);
        let (c, alpha) = (color.channels(), color.alpha * 256.0);
        let band = (radius.max(width) + 1.0).ceil() as i32;
        for y in t.max(self.clip[1])..b.min(self.clip[3]) {
            let whole = y < t + band || y >= b - band;
            let mut x = l.max(self.clip[0]);
            while x < right.min(self.clip[2]) {
                if !whole && x >= l + band && x < right - band {
                    x = right - band; // nothing to draw in the middle
                    continue;
                }
                let (qx, qy) = ((x as f32 + 0.5 - cx).abs() - hw + radius, (y as f32 + 0.5 - cy).abs() - hh + radius);
                let distance = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius;
                let cover = (0.5 - distance).clamp(0.0, 1.0) - (0.5 - distance - width).clamp(0.0, 1.0);
                self.dot(x, y, c, (alpha * cover) as u32);
                x += 1;
            }
        }
    }
    pub fn circle(&mut self, x: f32, y: f32, radius: f32, color: Color) {
        self.round(&R::new(x - radius, y - radius, radius * 2.0, radius * 2.0), radius, color);
    }
    /// A soft shadow below a floating panel.
    pub fn shadow(&mut self, r: &R, radius: f32, strength: f32) {
        for i in (1..=10).rev() {
            let grow = i as f32 * 1.6;
            self.round(&R::new(r.x - grow, r.y - grow + 4.0, r.w + 2.0 * grow, r.h + 2.0 * grow), radius + grow, Color::new(0).fade(strength / 10.0));
        }
    }
    /// A straight line of any direction with round ends.
    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), width: f32, color: Color) {
        let s = self.scale;
        let (ax, ay, bx, by, half) = (from.0 * s, from.1 * s, to.0 * s, to.1 * s, (width * s).max(1.0) / 2.0);
        let (dx, dy) = (bx - ax, by - ay);
        let length = (dx * dx + dy * dy).max(1e-6);
        let c = color.channels();
        for y in ((ay.min(by) - half - 1.0) as i32).max(self.clip[1])..((ay.max(by) + half + 2.0) as i32).min(self.clip[3]) {
            for x in ((ax.min(bx) - half - 1.0) as i32).max(self.clip[0])..((ax.max(bx) + half + 2.0) as i32).min(self.clip[2]) {
                let (px, py) = (x as f32 + 0.5 - ax, y as f32 + 0.5 - ay);
                let t = ((px * dx + py * dy) / length).clamp(0.0, 1.0);
                let distance = ((px - dx * t).powi(2) + (py - dy * t).powi(2)).sqrt();
                self.dot(x, y, c, (color.alpha * 256.0 * (half + 0.5 - distance).clamp(0.0, 1.0)) as u32);
            }
        }
    }
    /// Copies a picture (0x00RRGGBB) into a rectangle, resized by averaging or blending as needed.
    pub fn picture(&mut self, r: &R, pixels: &[u32], width: usize, height: usize) {
        let [l, t, right, b] = self.edges(r);
        if width == 0 || height == 0 || right <= l || b <= t || pixels.len() < width * height {
            return;
        }
        let (sx, sy) = (width as f32 / (right - l) as f32, height as f32 / (b - t) as f32);
        for y in t.max(self.clip[1])..b.min(self.clip[3]) {
            let (from_y, to_y) = (((y - t) as f32 * sy) as usize, (((y - t + 1) as f32 * sy).ceil() as usize).min(height));
            for x in l.max(self.clip[0])..right.min(self.clip[2]) {
                let (from_x, to_x) = (((x - l) as f32 * sx) as usize, (((x - l + 1) as f32 * sx).ceil() as usize).min(width));
                let (mut sum, mut n) = ([0u32; 3], 0);
                for row in from_y..to_y.max(from_y + 1).min(height) {
                    for p in &pixels[row * width + from_x..row * width + to_x.max(from_x + 1).min(width)] {
                        sum[0] += p >> 16 & 255;
                        sum[1] += p >> 8 & 255;
                        sum[2] += p & 255;
                        n += 1;
                    }
                }
                let n = n.max(1);
                self.pixels[y as usize * self.width + x as usize] = (sum[0] / n) << 16 | (sum[1] / n) << 8 | (sum[2] / n);
            }
        }
    }
    /// Draws one letter whose coverage was computed by DirectWrite. `table` turns coverage into opacity per colour channel.
    pub(super) fn glyph(&mut self, g: &Glyph, x: i32, y: i32, color: [u8; 3], table: &[[u16; 256]; 3]) {
        let (left, top) = (x + g.left, y + g.top);
        let (x0, x1) = (left.max(self.clip[0]), (left + g.width as i32).min(self.clip[2]));
        if x0 >= x1 {
            return;
        }
        for row in top.max(self.clip[1])..(top + g.height as i32).min(self.clip[3]) {
            let line = &mut self.pixels[row as usize * self.width + x0 as usize..][..(x1 - x0) as usize];
            let source = (row - top) as usize * g.width as usize + (x0 - left) as usize;
            if g.colored {
                for (p, c) in line.iter_mut().zip(g.cover[source * 3..].chunks_exact(3)) {
                    if c[0] | c[1] | c[2] == 0 {
                        continue;
                    }
                    let mix = |shift: u32, i: usize| {
                        let (back, a) = (*p >> shift & 255, u32::from(table[i][c[i] as usize]));
                        ((back * (256 - a) + u32::from(color[i]) * a) >> 8) << shift
                    };
                    *p = mix(16, 0) | mix(8, 1) | mix(0, 2);
                }
            } else {
                for (p, c) in line.iter_mut().zip(&g.cover[source..]) {
                    if *c > 0 {
                        *p = blend(*p, color, table[0][*c as usize].into());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strips_are_cut_with_their_gaps() {
        let mut r = R::new(0.0, 0.0, 100.0, 50.0);
        assert_eq!((r.take_top(10.0, 5.0), r), (R::new(0.0, 0.0, 100.0, 10.0), R::new(0.0, 15.0, 100.0, 35.0)));
        assert_eq!((r.take_right(30.0, 10.0), r), (R::new(70.0, 15.0, 30.0, 35.0), R::new(0.0, 15.0, 60.0, 35.0)));
        assert_eq!((r.take_left(900.0, 1.0).w, r.w), (60.0, 0.0));
    }
    #[test]
    fn drawing_stays_inside_the_limits() {
        let mut pixels = vec![0u32; 40 * 30];
        let mut c = Canvas::new(&mut pixels, 40, 30, 1.0);
        let old = c.clip(&R::new(10.0, 10.0, 10.0, 5.0));
        let all = R::new(-20.0, -20.0, 200.0, 200.0);
        c.fill(&all, Color::new(0xFFFFFF));
        c.round(&all, 8.0, Color::new(0xFFFFFF).fade(0.5));
        c.outline(&all, 8.0, 3.0, Color::new(0xFFFFFF));
        c.line((0.0, 0.0), (40.0, 30.0), 4.0, Color::new(0xFFFFFF));
        c.picture(&all, &[0xFFFFFF], 1, 1);
        c.shadow(&all, 4.0, 1.0);
        c.unclip(old);
        for (i, p) in pixels.iter().enumerate() {
            assert_eq!(*p != 0, (10..20).contains(&(i % 40)) && (10..15).contains(&(i / 40)), "pixel {i}");
        }
    }
    #[test]
    fn corners_are_round_and_symmetric() {
        let mut pixels = vec![0u32; 20 * 20];
        Canvas::new(&mut pixels, 20, 20, 1.0).round(&R::new(0.0, 0.0, 20.0, 20.0), 6.0, Color::new(0xFFFFFF));
        assert_eq!((pixels[0], pixels[10], pixels[10 * 20]), (0, 0xFFFFFF, 0xFFFFFF));
        assert!((0..20).all(|y| (0..20).all(|x| pixels[y * 20 + x] == pixels[y * 20 + 19 - x] && pixels[y * 20 + x] == pixels[(19 - y) * 20 + x])));
    }
}
