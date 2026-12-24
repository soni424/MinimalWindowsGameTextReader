//! Mixes the voices that are speaking into one continuous sound.
//!
//! One output stream stays open and voices come and go inside it. Every start, stop, pause and jump is faded, so no
//! sudden step can reach the headphones.
use crate::stretch::{Resampler, Stretcher};
use std::{collections::VecDeque, sync::{Arc, Mutex, MutexGuard}};

/// Samples per second of the mixed sound.
pub const RATE: u32 = 48_000;
/// Fade length in samples (8 ms).
const FADE: f32 = 384.0;
/// Speech to have in hand before starting, in seconds, while more is still being made.
const HEAD_START: f64 = 0.06;
/// Ask for the next part when less than this many seconds are left.
const LOW: f64 = 3.0;

/// Loudness for a volume setting of 0 to 100: a quarter decibel per step. Measured from the installed voices, whose own
/// volume setting earlier versions used, so an existing setting sounds as loud as before.
pub fn gain(volume: f64) -> f32 {
    let v = volume.clamp(0.0, 100.0);
    (10f64.powf((v - 100.0) / 80.0) * (v / 10.0).min(1.0)) as f32
}

/// Speech for a range of words. It may be played while a voice is still adding to it.
pub struct Track {
    pub rate: u32,
    sound: Mutex<Sound>,
}
#[derive(Default)]
struct Sound {
    samples: Vec<i16>,
    /// Sample where each word starts, in order.
    words: Vec<(usize, usize)>,
    complete: bool,
}
impl Track {
    pub fn new(rate: u32) -> Arc<Track> {
        Arc::new(Track { rate, sound: Mutex::default() })
    }
    fn sound(&self) -> MutexGuard<'_, Sound> {
        // A panic elsewhere cannot leave the plain data half-written.
        self.sound.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn push(&self, samples: impl Iterator<Item = i16>) {
        self.sound().samples.extend(samples);
    }
    /// Notes that a word starts at a sample. Voices may report words before or after the sound itself.
    pub fn word(&self, sample: usize, word: usize) {
        let words = &mut self.sound().words;
        let at = words.partition_point(|w| w.0 <= sample);
        if at == 0 || words[at - 1].1 != word {
            words.insert(at, (sample, word));
        }
    }
    pub fn finish(&self) {
        self.sound().complete = true;
    }
    pub fn is_complete(&self) -> bool {
        self.sound().complete
    }
    pub fn seconds(&self) -> f64 {
        self.sound().samples.len() as f64 / f64::from(self.rate)
    }
    pub fn bytes(&self) -> usize {
        self.sound().samples.len() * 2
    }
    pub fn word_count(&self) -> usize {
        self.sound().words.len()
    }
    pub fn word_times(&self) -> Vec<(f64, usize)> {
        self.sound().words.iter().map(|w| (w.0 as f64 / f64::from(self.rate), w.1)).collect()
    }
    /// Where a word starts, if its sound already exists.
    pub fn start_of(&self, word: usize) -> Option<usize> {
        let sound = self.sound();
        sound.words.iter().find(|w| w.1 == word && w.0 < sound.samples.len()).map(|w| w.0)
    }
    #[cfg(test)]
    fn peak(&self) -> i16 {
        self.sound().samples.iter().copied().max().unwrap_or(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The first sound of a voice is on its way to the speakers.
    Started { id: u64 },
    /// A new word is being spoken. `jump` is the number of the last jump, so reports from before it can be ignored.
    Word { id: u64, jump: u32, word: usize },
    /// Little speech is left; the next part is needed soon.
    Low { id: u64 },
    Finished { id: u64 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Playing,
    Paused,
    Stopping,
}
struct Voice {
    id: u64,
    tracks: VecDeque<Arc<Track>>,
    /// No more tracks will follow.
    last: bool,
    state: State,
    stretcher: Stretcher,
    resampler: Resampler,
    rate: u32,
    speed: f64,
    volume: f32,
    level: f32,
    jump: u32,
    word: Option<usize>,
    started: bool,
    asked: bool,
}
impl Voice {
    fn open(&mut self, position: usize) {
        if let Some(track) = self.tracks.front() {
            if track.rate != self.rate {
                self.rate = track.rate;
                self.resampler = Resampler::new(track.rate, RATE);
                self.stretcher = Stretcher::new(track.rate);
            }
            self.stretcher.seek(position);
        }
    }
    fn remaining(&self) -> f64 {
        let ahead: f64 = self.tracks.iter().map(|t| t.seconds()).sum();
        ahead - self.stretcher.position() / f64::from(self.rate.max(1))
    }
}

#[derive(Default)]
pub struct Mixer {
    voices: Vec<Voice>,
}
impl Mixer {
    fn voice(&mut self, id: u64) -> Option<&mut Voice> {
        self.voices.iter_mut().find(|v| v.id == id && v.state != State::Stopping)
    }
    /// Nothing will be heard until something changes. A voice still waiting for its first sound does not count as silent.
    pub fn is_silent(&self) -> bool {
        self.voices.iter().all(|v| v.state == State::Paused && v.level == 0.0)
    }
    pub fn start(&mut self, id: u64, speed: f64, volume: f32, paused: bool) {
        self.voices.push(Voice { id, tracks: VecDeque::new(), last: false, state: if paused { State::Paused } else { State::Playing }, stretcher: Stretcher::new(RATE), resampler: Resampler::new(RATE, RATE), rate: 0, speed, volume, level: 0.0, jump: 0, word: None, started: false, asked: false });
    }
    pub fn add(&mut self, id: u64, track: Arc<Track>, last: bool) {
        if let Some(v) = self.voice(id) {
            let first = v.tracks.is_empty();
            v.tracks.push_back(track);
            (v.last, v.asked) = (last, false);
            if first {
                v.open(0);
            }
        }
    }
    /// More text was added to a voice that was going to end.
    pub fn keep_open(&mut self, id: u64) -> bool {
        self.voice(id).map(|v| (v.last, v.asked) = (false, false)).is_some()
    }
    /// Continues somewhere else: from a sample of the first of these tracks. `number` is reported with every later word.
    pub fn jump(&mut self, id: u64, number: u32, tracks: Vec<(Arc<Track>, bool)>, position: usize, paused: bool) {
        let Some(v) = self.voice(id) else { return };
        v.last = tracks.last().is_some_and(|t| t.1);
        v.tracks = tracks.into_iter().map(|t| t.0).collect();
        (v.asked, v.word, v.level, v.jump) = (false, None, 0.0, number);
        v.state = if paused { State::Paused } else { State::Playing };
        v.open(position);
    }
    pub fn pause(&mut self, id: u64, paused: bool) {
        if let Some(v) = self.voice(id) {
            v.state = if paused { State::Paused } else { State::Playing };
        }
    }
    pub fn set_speed(&mut self, id: u64, speed: f64) {
        if let Some(v) = self.voice(id) {
            v.speed = speed;
        }
    }
    pub fn set_volume(&mut self, id: u64, volume: f32) {
        if let Some(v) = self.voice(id) {
            v.volume = volume;
        }
    }
    /// Fades a voice out and removes it. It reports nothing any more.
    pub fn stop(&mut self, id: u64) {
        if let Some(v) = self.voice(id) {
            v.state = State::Stopping;
        }
    }

    /// Fills `out` with the next mono samples.
    pub fn render(&mut self, out: &mut [f32], events: &mut Vec<Event>) {
        out.fill(0.0);
        for v in &mut self.voices {
            Self::render_voice(v, out, events);
        }
        self.voices.retain(|v| match v.state {
            State::Stopping => v.level > 0.0,
            _ => !(v.last && v.tracks.is_empty()),
        });
        // Overlapping voices may add up; a smooth limit keeps them from ever clipping.
        for s in out.iter_mut().filter(|s| s.abs() > 0.8) {
            *s = s.signum() * (0.8 + 0.2 * ((s.abs() - 0.8) / 0.2).tanh());
        }
    }
    fn render_voice(v: &mut Voice, out: &mut [f32], events: &mut Vec<Event>) {
        if v.state != State::Playing && v.level == 0.0 {
            return;
        }
        let mut done = 0;
        while done < out.len() {
            let Some(track) = v.tracks.front().cloned() else { break };
            let sound = track.sound();
            if !v.started && !sound.complete && (sound.samples.len() as f64) < HEAD_START * f64::from(track.rate) {
                break;
            }
            let (stretcher, speed) = (&mut v.stretcher, v.speed);
            while done < out.len() {
                let Some(sample) = v.resampler.next(|| stretcher.next(&sound.samples, sound.complete, speed)) else { break };
                let goal = if v.state == State::Playing { v.volume } else { 0.0 };
                v.level = if v.level < goal { (v.level + 1.0 / FADE).min(goal) } else { (v.level - 1.0 / FADE).max(goal) };
                out[done] += sample * v.level;
                done += 1;
                if goal == 0.0 && v.level == 0.0 && v.state != State::Playing {
                    return;
                }
            }
            if !v.started && done > 0 {
                v.started = true;
                events.push(Event::Started { id: v.id });
            }
            let position = v.stretcher.position() as usize;
            let word = sound.words.iter().take_while(|w| w.0 <= position).last().map(|w| w.1);
            if word.is_some() && word != v.word && v.state == State::Playing {
                v.word = word;
                events.extend(word.map(|word| Event::Word { id: v.id, jump: v.jump, word }));
            }
            if done == out.len() || !sound.complete {
                break;
            }
            // This track is over; go on with the next one inside the same buffer.
            drop(sound);
            v.tracks.pop_front();
            v.open(0);
        }
        if v.state == State::Stopping {
            if v.tracks.is_empty() || done < out.len() {
                v.level = 0.0;
            }
            return;
        }
        if v.tracks.is_empty() && v.last {
            events.push(Event::Finished { id: v.id });
        } else if !v.last && !v.asked && v.tracks.iter().all(|t| t.is_complete()) && v.remaining() < LOW * v.speed.max(1.0) {
            v.asked = true;
            events.push(Event::Low { id: v.id });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    fn track(rate: u32, seconds: f32, words: &[(f32, usize)]) -> Arc<Track> {
        let t = Track::new(rate);
        t.push((0..(rate as f32 * seconds) as usize).map(|i| ((2.0 * PI * 200.0 * i as f32 / rate as f32).cos() * 20_000.0) as i16));
        words.iter().for_each(|w| t.word((w.0 * rate as f32) as usize, w.1));
        t.finish();
        t
    }
    /// Renders ten-millisecond blocks and checks that no sample jumps, which is what a click or burst would be.
    fn run(m: &mut Mixer, blocks: usize) -> (Vec<f32>, Vec<Event>) {
        let (mut sound, mut events, mut block) = (Vec::new(), Vec::new(), [0f32; 480]);
        for _ in 0..blocks {
            m.render(&mut block, &mut events);
            sound.extend_from_slice(&block);
        }
        assert!(sound.windows(2).all(|w| (w[1] - w[0]).abs() < 0.05), "a click");
        assert!(sound.iter().all(|s| s.abs() <= 1.0));
        (sound, events)
    }
    fn loudest(sound: &[f32]) -> f32 {
        sound.iter().fold(0.0, |m, v| m.max(v.abs()))
    }
    #[test]
    fn words_and_ends_are_reported_in_order_across_tracks() {
        let mut m = Mixer::default();
        m.start(1, 1.0, 0.5, false);
        m.add(1, track(24_000, 0.5, &[(0.0, 0), (0.25, 1)]), false);
        m.add(1, track(16_000, 0.5, &[(0.1, 2)]), true);
        let (sound, events) = run(&mut m, 110);
        let word = |word| Event::Word { id: 1, jump: 0, word };
        assert_eq!(events, [Event::Started { id: 1 }, word(0), word(1), word(2), Event::Finished { id: 1 }]);
        assert!((loudest(&sound) - 0.305).abs() < 0.01 && loudest(&sound[49_000..]) == 0.0 && m.voices.is_empty());
    }
    #[test]
    fn pausing_changing_and_stopping_never_click() {
        let mut m = Mixer::default();
        m.start(7, 1.3, 1.0, false);
        m.add(7, track(22_050, 5.0, &[(0.0, 0)]), true);
        run(&mut m, 20);
        m.pause(7, true);
        run(&mut m, 3);
        assert!(m.is_silent());
        let (sound, events) = run(&mut m, 20);
        assert!(loudest(&sound) == 0.0 && events.is_empty());
        m.pause(7, false);
        m.set_volume(7, 0.3);
        m.set_speed(7, 0.7);
        assert!((loudest(&run(&mut m, 20).0[3000..]) - 0.183).abs() < 0.02);
        m.stop(7);
        let (sound, events) = run(&mut m, 5);
        assert!(loudest(&sound[960..]) == 0.0 && events.is_empty() && m.voices.is_empty(), "a stopped voice stays stopped");
    }
    #[test]
    fn a_jump_continues_from_the_chosen_word_and_old_reports_can_be_told_apart() {
        let mut m = Mixer::default();
        let t = track(24_000, 2.0, &[(0.0, 0), (0.5, 1), (1.0, 2), (1.5, 3)]);
        m.start(1, 1.0, 1.0, false);
        m.add(1, t.clone(), true);
        run(&mut m, 10);
        m.jump(1, 4, vec![(t.clone(), true)], t.start_of(2).unwrap(), false);
        let (_, events) = run(&mut m, 60);
        assert_eq!(events, [Event::Word { id: 1, jump: 4, word: 2 }, Event::Word { id: 1, jump: 4, word: 3 }]);
        assert!(t.start_of(9).is_none() && t.peak() > 0);
    }
    #[test]
    fn more_speech_is_requested_in_time_and_gaps_are_silent() {
        let mut m = Mixer::default();
        m.start(1, 1.0, 1.0, false);
        let t = Track::new(24_000);
        m.add(1, t.clone(), false);
        assert!(!m.is_silent(), "the first sound may arrive any moment");
        assert!(run(&mut m, 5).1.is_empty(), "waits for sound");
        t.push(std::iter::repeat_n(0, 24_000 / 2));
        assert_eq!(run(&mut m, 5).1, [Event::Started { id: 1 }]);
        t.finish();
        assert_eq!(run(&mut m, 5).1, [Event::Low { id: 1 }]);
        assert!(run(&mut m, 100).1.is_empty(), "asks only once and does not end");
        m.add(1, track(24_000, 0.1, &[(0.0, 5)]), true);
        assert_eq!(run(&mut m, 30).1, [Event::Word { id: 1, jump: 0, word: 5 }, Event::Finished { id: 1 }]);
    }
    #[test]
    fn volume_settings_keep_their_measured_loudness() {
        for (volume, level) in [(100.0, 1.0), (73.0, 0.460), (40.0, 0.178), (0.0, 0.0), (250.0, 1.0)] {
            assert!((gain(volume) - level).abs() < 0.002, "{volume}: {}", gain(volume));
        }
        assert!((0..100).all(|v| gain(f64::from(v)) < gain(f64::from(v + 1))));
    }
    #[test]
    fn many_loud_voices_stay_within_limits() {
        let mut m = Mixer::default();
        for id in 0..4 {
            m.start(id, 1.0, 1.0, false);
            m.add(id, track(24_000, 0.5, &[]), true);
        }
        let mut block = [0f32; 4800];
        m.render(&mut block, &mut Vec::new());
        assert!(loudest(&block) <= 1.0 && loudest(&block) > 0.9);
    }
}
