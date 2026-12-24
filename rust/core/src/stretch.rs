//! Plays recorded speech faster or slower without changing its pitch, and at any output rate.
use std::f32::consts::PI;

/// Changes the tempo by overlapping short pieces where the waveform matches best (WSOLA).
pub struct Stretcher {
    /// Half a window, which is also how much output each step makes.
    hop: usize,
    /// How far a piece may move to match the one before it.
    search: usize,
    fade: Vec<f32>,
    /// Where the next piece should start, as an exact position in the source.
    target: f64,
    /// Where the piece that is playing would continue by itself.
    natural: Option<usize>,
    /// Finished output of the current step, and the source position its first sample stands for.
    ready: Vec<f32>,
    taken: usize,
    from: f64,
    step: f64,
}
impl Stretcher {
    pub fn new(rate: u32) -> Stretcher {
        let hop = (rate as usize * 15 / 1000).max(8);
        Stretcher { hop, search: hop * 2 / 3, fade: (0..hop).map(|i| 0.5 - 0.5 * (PI * (i as f32 + 0.5) / hop as f32).cos()).collect(), target: 0.0, natural: None, ready: Vec::new(), taken: 0, from: 0.0, step: 1.0 }
    }
    /// Continues from another place without a click: the first piece fades in.
    pub fn seek(&mut self, position: usize) {
        self.target = position as f64;
        self.natural = None;
        self.ready.clear();
        self.taken = 0;
    }
    /// The source position of the next sample.
    pub fn position(&self) -> f64 {
        if self.taken < self.ready.len() { self.from + self.taken as f64 * self.step } else { self.target }
    }
    /// The next sample, or `None` when `source` holds too little. `complete` tells that no more will be added to it.
    pub fn next(&mut self, source: &[i16], complete: bool, speed: f64) -> Option<f32> {
        if self.taken >= self.ready.len() && !self.advance(source, complete, speed) {
            return None;
        }
        self.taken += 1;
        Some(self.ready[self.taken - 1])
    }
    fn advance(&mut self, source: &[i16], complete: bool, speed: f64) -> bool {
        let start = self.target as usize;
        if start >= source.len() || !complete && start + self.search + 2 * self.hop > source.len() {
            return false;
        }
        // The last few milliseconds fade out, in case a voice does not end in silence.
        let ramp = self.hop / 3;
        let end = if complete { source.len() } else { usize::MAX };
        let at = |i: usize| source.get(i).map_or(0.0, |v| f32::from(*v) / 32768.0 * ((end - i) as f32 / ramp as f32).min(1.0));
        let plain = (speed - 1.0).abs() < 0.005;
        // At normal speed the pieces simply continue each other, so the sound is untouched.
        let begin = match self.natural {
            Some(natural) if plain && natural.abs_diff(start) <= self.search => natural,
            Some(natural) if !plain => self.best_match(source, natural, start),
            _ => start,
        };
        self.ready.clear();
        self.ready.extend((0..self.hop).map(|i| {
            let fresh = at(begin + i);
            match self.natural {
                Some(natural) if natural != begin => at(natural + i) * (1.0 - self.fade[i]) + fresh * self.fade[i],
                Some(_) => fresh,
                None => fresh * self.fade[i],
            }
        }));
        self.natural = Some(begin + self.hop);
        self.from = self.target;
        self.step = speed;
        self.target = if plain { (begin + self.hop) as f64 } else { self.target + self.hop as f64 * speed };
        self.taken = 0;
        true
    }
    /// The start near `wanted` whose waveform is most like the natural continuation.
    fn best_match(&self, source: &[i16], natural: usize, wanted: usize) -> usize {
        let Some(goal) = source.get(natural..natural + self.hop) else { return wanted };
        let score = |start: usize, stride: usize| {
            let piece = source.get(start..start + self.hop)?;
            let (mut product, mut energy) = (0i64, 1i64);
            for (a, b) in piece.iter().step_by(stride).zip(goal.iter().step_by(stride)) {
                product += i64::from(*a) * i64::from(*b);
                energy += i64::from(*a) * i64::from(*a);
            }
            Some(product as f64 / (energy as f64).sqrt())
        };
        let best = |range: &mut dyn Iterator<Item = usize>, stride| range.filter_map(|s| score(s, stride).map(|v| (v, s))).max_by(|a, b| a.0.total_cmp(&b.0)).map_or(wanted, |b| b.1);
        // A coarse pass finds the neighbourhood, a fine one the exact sample.
        let low = wanted.saturating_sub(self.search);
        let near = best(&mut (low..=wanted + self.search).step_by(4), 4);
        best(&mut (near.saturating_sub(4)..=near + 4), 1)
    }
}

const TAPS: usize = 16;
const PHASES: usize = 128;
/// Converts between sample rates with a windowed-sinc filter.
pub struct Resampler {
    kernel: Vec<[f32; TAPS]>,
    history: [f32; TAPS],
    position: f64,
    step: f64,
}
impl Resampler {
    pub fn new(from: u32, to: u32) -> Resampler {
        let cutoff = (f64::from(to) / f64::from(from)).min(1.0) as f32 * 0.94;
        let kernel = (0..=PHASES)
            .map(|p| {
                let shift = p as f32 / PHASES as f32;
                let mut taps: [f32; TAPS] = std::array::from_fn(|i| {
                    let x = i as f32 - (TAPS / 2 - 1) as f32 - shift;
                    let window = 0.5 + 0.5 * (PI * x / (TAPS / 2) as f32).clamp(-PI, PI).cos();
                    let sinc = if x.abs() < 1e-5 { 1.0 } else { (PI * x * cutoff).sin() / (PI * x * cutoff) };
                    sinc * cutoff * window
                });
                let sum: f32 = taps.iter().sum();
                taps.iter_mut().for_each(|t| *t /= sum);
                taps
            })
            .collect();
        Resampler { kernel, history: [0.0; TAPS], position: 0.0, step: f64::from(from) / f64::from(to) }
    }
    /// The next output sample, pulling as many input samples as it needs.
    pub fn next(&mut self, mut pull: impl FnMut() -> Option<f32>) -> Option<f32> {
        while self.position >= 1.0 {
            let sample = pull()?;
            self.history.copy_within(1.., 0);
            self.history[TAPS - 1] = sample;
            self.position -= 1.0;
        }
        let taps = &self.kernel[(self.position * PHASES as f64).round() as usize];
        self.position += self.step;
        Some(self.history.iter().zip(taps).map(|(a, b)| a * b).sum())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tone(rate: u32, hertz: f32, seconds: f32) -> Vec<i16> {
        (0..(rate as f32 * seconds) as usize).map(|i| ((2.0 * PI * hertz * i as f32 / rate as f32).sin() * 12000.0) as i16).collect()
    }
    fn run(source: &[i16], rate: u32, speed: f64) -> Vec<f32> {
        let mut s = Stretcher::new(rate);
        std::iter::from_fn(|| s.next(source, true, speed)).collect()
    }
    fn pitch(sound: &[f32], rate: u32) -> f32 {
        let middle = &sound[sound.len() / 4..sound.len() * 3 / 4];
        middle.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f32 / (middle.len() as f32 / rate as f32)
    }
    #[test]
    fn tempo_changes_and_pitch_stays() {
        let source = tone(24_000, 220.0, 2.0);
        for speed in [0.5, 0.8, 1.0, 1.2, 1.5, 2.0] {
            let sound = run(&source, 24_000, speed);
            let seconds = sound.len() as f64 / 24_000.0;
            assert!((seconds - 2.0 / speed).abs() < 0.05, "{speed}: {seconds} s");
            assert!((pitch(&sound, 24_000) - 220.0).abs() < 6.0, "{speed}: {} Hz", pitch(&sound, 24_000));
            let peak = sound.iter().fold(0f32, |m, v| m.max(v.abs()));
            assert!(peak < 0.45, "{speed}: peak {peak}");
        }
    }
    #[test]
    fn normal_speed_does_not_touch_the_sound() {
        let source = tone(22_050, 300.0, 0.5);
        let sound = run(&source, 22_050, 1.0);
        let hop = Stretcher::new(22_050).hop;
        assert!(sound[hop..source.len() - hop].iter().zip(&source[hop..]).all(|(a, b)| (a - f32::from(*b) / 32768.0).abs() < 1e-6));
    }
    #[test]
    fn positions_follow_the_source_and_waiting_for_more_loses_nothing() {
        let source = tone(16_000, 180.0, 1.0);
        let mut s = Stretcher::new(16_000);
        let (mut have, mut count, mut last) = (0, 0, 0.0);
        loop {
            match s.next(&source[..have], have == source.len(), 1.5) {
                Some(_) => count += 1,
                None if have == source.len() => break,
                None => have = (have + 700).min(source.len()),
            }
            assert!(s.position() >= last, "never goes back");
            last = s.position();
        }
        assert_eq!(count, run(&source, 16_000, 1.5).len());
        s.seek(8000);
        assert_eq!(s.position(), 8000.0);
        assert!(s.next(&source, true, 1.5).unwrap().abs() < 0.01, "starts silently after a jump");
    }
    #[test]
    fn resampling_keeps_pitch_length_and_level() {
        for (from, to) in [(16_000, 48_000), (22_050, 48_000), (24_000, 48_000), (24_000, 44_100), (48_000, 48_000), (24_000, 16_000)] {
            let source = tone(from, 440.0, 1.0);
            let (mut r, mut input) = (Resampler::new(from, to), source.iter().map(|v| f32::from(*v) / 32768.0));
            let sound: Vec<f32> = std::iter::from_fn(|| r.next(|| input.next())).collect();
            assert!((sound.len() as f64 / f64::from(to) - 1.0).abs() < 0.01, "{from} to {to}");
            assert!((pitch(&sound, to) - 440.0).abs() < 5.0, "{from} to {to}: {}", pitch(&sound, to));
            let peak = sound[1000..].iter().fold(0f32, |m, v| m.max(v.abs()));
            assert!((peak - 12000.0 / 32768.0).abs() < 0.01, "{from} to {to}: {peak}");
        }
    }
    #[test]
    fn a_minute_of_speech_is_cheap() {
        let source = tone(24_000, 150.0, 60.0);
        let clock = std::time::Instant::now();
        run(&source, 24_000, 1.3);
        assert!(clock.elapsed().as_millis() < 3000, "{:?}", clock.elapsed());
    }
}
