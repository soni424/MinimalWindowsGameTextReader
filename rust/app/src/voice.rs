//! The voices installed in Windows: the built-in ones and those of the older speech interface (SAPI), which also
//! carries natural voices added by other programs.
use gtr_core::{mixer::Track, speech_text::{synthesis, Document, Markup, Synthesis}};
use std::{ffi::c_void, ops::Range, sync::{atomic::{AtomicBool, Ordering}, Arc}, time::{Duration, Instant}};
use windows::{
    core::*,
    Foundation::IReference,
    Media::{Core::SpeechCue, SpeechSynthesis::{SpeechSynthesizer, VoiceInformation}},
    Storage::Streams::DataReader,
    Win32::{
        Foundation::{E_ABORT, E_NOTIMPL, S_OK, WAIT_OBJECT_0},
        Media::{Audio::WAVEFORMATEX, Speech::*},
        System::{Com::*, Threading::WaitForSingleObject},
    },
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceInfo {
    /// `winrt:` or `sapi:` and the identifier Windows uses, as earlier versions stored it.
    pub id: String,
    pub name: String,
    pub language: String,
}
impl VoiceInfo {
    pub fn is_natural(&self) -> bool {
        self.name.contains("Natural") || self.name.contains("Neural")
    }
}
/// Finds a saved voice. Older settings may hold only the last part of the identifier.
pub fn find<'a>(voices: &'a [VoiceInfo], saved: &str) -> Option<&'a VoiceInfo> {
    let same = |id: &str| {
        let (a, b) = (id.to_lowercase(), saved.to_lowercase());
        a == b || a.strip_prefix("sapi:").zip(b.strip_prefix("sapi:")).is_some_and(|(a, b)| !b.is_empty() && (a.ends_with(&format!("\\{b}")) || b.ends_with(&format!("\\{a}"))))
    };
    voices.iter().find(|v| same(&v.id))
}

pub fn list() -> Vec<VoiceInfo> {
    let mut found = Vec::new();
    let mut windows = || -> Result<()> {
        for v in SpeechSynthesizer::AllVoices()? {
            found.push(VoiceInfo { id: format!("winrt:{}", v.Id()?), name: v.DisplayName()?.to_string_lossy(), language: v.Language()?.to_string_lossy() });
        }
        Ok(())
    };
    let _ = windows();
    let _ = unsafe { sapi_tokens(|token| found.extend(describe(token))) };
    found
}
unsafe fn sapi_tokens(mut each: impl FnMut(&ISpObjectToken)) -> Result<()> {
    let category: ISpObjectTokenCategory = CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL)?;
    category.SetId(SPCAT_VOICES, false)?;
    let tokens = category.EnumTokens(None, None)?;
    let mut count = 0;
    tokens.GetCount(&mut count)?;
    for i in 0..count {
        if let Ok(token) = tokens.Item(i) {
            each(&token);
        }
    }
    Ok(())
}
/// Takes over a string that COM allocated.
unsafe fn owned(text: PWSTR) -> String {
    let copy = text.to_string().unwrap_or_default();
    CoTaskMemFree(Some(text.0 as *const c_void));
    copy
}
unsafe fn describe(token: &ISpObjectToken) -> Option<VoiceInfo> {
    let id = owned(token.GetId().ok()?);
    let name = token.GetStringValue(None).map(|s| owned(s)).ok().filter(|n| !n.is_empty()).unwrap_or_else(|| id.rsplit('\\').next().unwrap_or(&id).to_string());
    // SAPI stores languages as hexadecimal numbers, such as 409 for US English.
    let language = token.OpenKey(w!("Attributes")).and_then(|a| a.GetStringValue(w!("Language"))).map(|s| owned(s)).unwrap_or_default();
    let code = u32::from_str_radix(language.split(';').next().unwrap_or(""), 16).unwrap_or(0);
    Some(VoiceInfo { id: format!("sapi:{id}"), name, language: language_tag(code) })
}
fn language_tag(code: u32) -> String {
    let mut buffer = [0u16; 85];
    let length = unsafe { windows::Win32::Globalization::LCIDToLocaleName(code, Some(&mut buffer), 0) };
    String::from_utf16_lossy(&buffer[..(length.max(1) - 1) as usize])
}

/// A range of words to be turned into sound.
pub struct Job {
    pub document: Arc<Document>,
    pub words: Range<usize>,
    pub voice: String,
    pub rate: i32,
    pub track: Arc<Track>,
    pub cancelled: Arc<AtomicBool>,
}
impl Job {
    fn stopped(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
    /// Converts a range of the text given to the voice into the word it belongs to.
    fn word(&self, input: &Synthesis, start: usize, end: usize) -> Option<usize> {
        if start >= end || end >= input.map.len() {
            return None; // Some voices report impossible positions.
        }
        let (from, to) = (input.map[start], input.map[end]);
        let index = self.document.words.partition_point(|w| w.spoken.end <= from);
        self.document.words.get(index).filter(|w| w.spoken.start < to && self.words.contains(&index)).map(|_| index)
    }
}
/// The sample rate to ask a voice for, so that nothing has to be converted twice.
pub fn natural_rate(voice: &str) -> u32 {
    if voice.contains("TokenEnums") { 24_000 } else { 22_050 }
}

/// Keeps the voice that was used last, because loading a natural voice takes about half a second.
#[derive(Default)]
pub struct Synthesizer {
    sapi: Option<(String, SapiVoice)>,
    windows: Option<(String, SpeechSynthesizer)>,
}
impl Synthesizer {
    pub fn prepare(&mut self, voice: &str) -> std::result::Result<(), String> {
        let missing = |_| "The chosen voice is not available. Pick another one under Voice.".to_string();
        if let Some(id) = voice.strip_prefix("sapi:") {
            if self.sapi.as_ref().is_none_or(|v| v.0 != id) {
                self.sapi = None;
                self.sapi = Some((id.into(), SapiVoice::open(id).map_err(missing)?));
            }
        } else if self.windows.as_ref().is_none_or(|v| v.0 != voice) {
            self.windows = Some((voice.into(), open_windows_voice(voice.strip_prefix("winrt:").unwrap_or("")).map_err(missing)?));
        }
        Ok(())
    }
    /// Frees the loaded voices.
    pub fn unload(&mut self) {
        *self = Synthesizer::default();
    }
    /// Speaks into the job's track. Returns when all sound has been made or the job was cancelled.
    pub fn run(&mut self, job: &Job) -> std::result::Result<(), String> {
        self.prepare(&job.voice)?;
        let sapi = job.voice.starts_with("sapi:");
        let speak = |markup: Markup| {
            let input = synthesis(&job.document, job.words.clone(), markup);
            if sapi { self.sapi.as_ref().expect("prepared").1.speak(job, &input) } else { speak_windows(&self.windows.as_ref().expect("prepared").1, job, &input) }
        };
        let language = self.windows.as_ref().and_then(|v| v.1.Voice().ok()).and_then(|v| v.Language().ok()).map_or("en-US".into(), |l| l.to_string_lossy());
        let result = speak(if sapi { Markup::Sapi } else { Markup::Ssml(&language) });
        // Some voices reject markup. Plain text loses the longer pauses but still reads the line.
        let result = match result {
            Err(_) if !job.stopped() && job.track.seconds() == 0.0 => speak(Markup::Plain),
            other => other,
        };
        if job.stopped() { Ok(()) } else { result.map_err(|e| format!("The voice could not read this text: {}", e.message())) }
    }
}

struct SapiVoice(ISpVoice);
/// Receives sound from SAPI while the voice is still producing it.
#[implement(IStream)]
struct Sink {
    track: Arc<Track>,
    cancelled: Arc<AtomicBool>,
    length: std::sync::atomic::AtomicU64,
}
impl ISequentialStream_Impl for Sink_Impl {
    fn Read(&self, _: *mut c_void, _: u32, read: *mut u32) -> HRESULT {
        unsafe { if !read.is_null() { *read = 0 } };
        S_OK
    }
    fn Write(&self, data: *const c_void, size: u32, written: *mut u32) -> HRESULT {
        if self.cancelled.load(Ordering::Relaxed) {
            return E_ABORT;
        }
        if data.is_null() || size == 0 {
            return S_OK;
        }
        let bytes = unsafe { std::slice::from_raw_parts(data as *const u8, size as usize) };
        self.track.push(bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])));
        self.length.fetch_add(u64::from(size), Ordering::Relaxed);
        unsafe { if !written.is_null() { *written = size } };
        S_OK
    }
}
impl IStream_Impl for Sink_Impl {
    fn Seek(&self, _: i64, _: STREAM_SEEK, position: *mut u64) -> Result<()> {
        unsafe { if !position.is_null() { *position = self.length.load(Ordering::Relaxed) } };
        Ok(())
    }
    fn SetSize(&self, _: u64) -> Result<()> { Ok(()) }
    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn Commit(&self, _: &STGC) -> Result<()> { Ok(()) }
    fn Revert(&self) -> Result<()> { Ok(()) }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> { Ok(()) }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> { Ok(()) }
    fn Stat(&self, info: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        unsafe { *info = STATSTG { r#type: STGTY_STREAM.0 as u32, cbSize: self.length.load(Ordering::Relaxed), ..Default::default() } };
        Ok(())
    }
    fn Clone(&self) -> Result<IStream> { Err(E_NOTIMPL.into()) }
}
impl SapiVoice {
    fn open(id: &str) -> Result<SapiVoice> {
        unsafe {
            let voice: ISpVoice = CoCreateInstance(&SpVoice, None, CLSCTX_ALL)?;
            let mut wanted = None;
            sapi_tokens(|token| {
                if wanted.is_none() && token.GetId().is_ok_and(|t| { let t = owned(t).to_lowercase(); t == id.to_lowercase() || t.ends_with(&format!("\\{}", id.to_lowercase())) }) {
                    wanted = Some(token.clone());
                }
            })?;
            voice.SetVoice(&wanted.ok_or_else(|| Error::from(windows::Win32::Foundation::E_INVALIDARG))?)?;
            // Bits 30 and 33 must accompany every set of events.
            let events = 1 << 30 | 1 << 33 | 1 << SPEI_WORD_BOUNDARY.0 | 1 << SPEI_END_INPUT_STREAM.0;
            voice.SetInterest(events, events)?;
            voice.SetNotifyWin32Event()?;
            Ok(SapiVoice(voice))
        }
    }
    fn speak(&self, job: &Job, input: &Synthesis) -> Result<()> {
        let voice = &self.0;
        let rate = job.track.rate;
        let sink: IStream = Sink { track: job.track.clone(), cancelled: job.cancelled.clone(), length: Default::default() }.into();
        let format = WAVEFORMATEX { wFormatTag: 1, nChannels: 1, nSamplesPerSec: rate, nAvgBytesPerSec: rate * 2, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
        const WAVE_FORMAT: GUID = GUID::from_u128(0xC31ADBAE_527F_4FF5_A230_F62BB61FF70C);
        unsafe {
            let stream: ISpStream = CoCreateInstance(&SpStream, None, CLSCTX_ALL)?;
            stream.SetBaseStream(&sink, &WAVE_FORMAT, &format)?;
            voice.SetOutput(&stream, false)?;
            voice.SetRate(job.rate.clamp(-10, 10))?;
            voice.SetVolume(100)?;
            self.words(job, input, 0); // drop events of an earlier, cancelled text
            let mut text = input.text.clone();
            text.push(0);
            let mut number = 0;
            let kind = if input.marked_up { SPF_IS_XML.0 | SPF_PARSE_SAPI.0 } else { SPF_IS_NOT_XML.0 };
            voice.Speak(PCWSTR(text.as_ptr()), (SPF_ASYNC.0 | kind) as u32, Some(&mut number))?;
            let limit = Instant::now() + Duration::from_secs((input.text.len() as u64 / 20).clamp(30, 300));
            let ready = voice.GetNotifyEventHandle();
            let result = loop {
                if WaitForSingleObject(ready, 20) == WAIT_OBJECT_0 && self.words(job, input, number) {
                    break Ok(());
                }
                if job.stopped() {
                    break Err(Error::from(E_ABORT));
                }
                if Instant::now() > limit {
                    break Err(Error::new(E_ABORT, "the voice stopped responding"));
                }
            };
            if result.is_err() {
                let _ = voice.Speak(None, (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32, None);
            }
            let mut status = SPVOICESTATUS::default();
            let mut bookmark = PWSTR::null();
            voice.GetStatus(&mut status, &mut bookmark)?;
            CoTaskMemFree(Some(bookmark.0 as *const c_void));
            let _ = voice.SetOutput(None, false);
            result.and(status.hrLastResult.ok())
        }
    }
    /// Passes word positions on. Returns true when this text is finished.
    unsafe fn words(&self, job: &Job, input: &Synthesis, number: u32) -> bool {
        let mut finished = false;
        loop {
            let mut events = [SPEVENT::default(); 32];
            let mut count = 0;
            if self.0.GetEvents(events.len() as u32, events.as_mut_ptr(), &mut count).is_err() {
                return finished;
            }
            for e in events.iter().take(count as usize) {
                let (kind, payload) = (e._bitfield & 0xFFFF, e._bitfield >> 16 & 0xFFFF);
                match payload {
                    1 | 2 if e.lParam.0 != 0 => drop(IUnknown::from_raw(e.lParam.0 as *mut c_void)),
                    3 | 4 if e.lParam.0 != 0 => CoTaskMemFree(Some(e.lParam.0 as *const c_void)),
                    _ => {}
                }
                if e.ulStreamNum != number {
                    continue;
                }
                if kind == SPEI_END_INPUT_STREAM.0 {
                    finished = true;
                } else if kind == SPEI_WORD_BOUNDARY.0 && e.lParam.0 >= 0 {
                    let start = e.lParam.0 as usize;
                    if let Some(word) = start.checked_add(e.wParam.0).and_then(|end| job.word(input, start, end)) {
                        job.track.word((e.ullAudioStreamOffset / 2) as usize, word);
                    }
                }
            }
            if count < events.len() as u32 {
                return finished;
            }
        }
    }
}

fn open_windows_voice(id: &str) -> Result<SpeechSynthesizer> {
    let synthesizer = SpeechSynthesizer::new()?;
    if !id.is_empty() {
        let voices: Vec<VoiceInformation> = SpeechSynthesizer::AllVoices()?.into_iter().collect();
        let voice = voices.iter().find(|v| v.Id().is_ok_and(|i| i.to_string_lossy().eq_ignore_ascii_case(id))).ok_or_else(|| Error::from(windows::Win32::Foundation::E_INVALIDARG))?;
        synthesizer.SetVoice(voice)?;
    }
    synthesizer.Options()?.SetIncludeWordBoundaryMetadata(true)?;
    Ok(synthesizer)
}
fn speak_windows(synthesizer: &SpeechSynthesizer, job: &Job, input: &Synthesis) -> Result<()> {
    synthesizer.Options()?.SetSpeakingRate((1.0 + f64::from(job.rate) / 10.0).clamp(0.25, 2.0))?;
    let text = HSTRING::from_wide(&input.text);
    let stream = if input.marked_up { synthesizer.SynthesizeSsmlToStreamAsync(&text)? } else { synthesizer.SynthesizeTextToStreamAsync(&text)? }.join()?;
    if job.stopped() {
        return Err(E_ABORT.into());
    }
    let size = stream.Size()? as usize;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size as u32)?.join()?;
    let mut bytes = vec![0; size];
    reader.ReadBytes(&mut bytes)?;
    let (rate, sound) = wave(&bytes).ok_or_else(|| Error::new(E_ABORT, "the voice returned no sound"))?;
    let scale = f64::from(job.track.rate) / f64::from(rate);
    for track in stream.TimedMetadataTracks()? {
        if track.Id()? != "SpeechWord" {
            continue;
        }
        for cue in track.Cues()? {
            let Ok(cue) = cue.cast::<SpeechCue>() else { continue };
            let place = |r: Result<IReference<i32>>| r.and_then(|r| r.Value()).ok().and_then(|v| usize::try_from(v).ok());
            if let (Some(start), Some(end)) = (place(cue.StartPositionInInput()), place(cue.EndPositionInInput())) {
                if let Some(word) = job.word(input, start, end + 1) {
                    job.track.word((cue.StartTime()?.Duration as f64 / 1e7 * f64::from(rate) * scale) as usize, word);
                }
            }
        }
    }
    let samples = sound.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]));
    if rate == job.track.rate {
        job.track.push(samples);
    } else {
        let (mut convert, mut samples) = (gtr_core::stretch::Resampler::new(rate, job.track.rate), samples.map(|s| f32::from(s) / 32768.0));
        job.track.push(std::iter::from_fn(|| convert.next(|| samples.next())).map(|s| (s * 32767.0) as i16));
    }
    Ok(())
}
/// The sample rate and the raw sound of a 16-bit mono WAV file.
fn wave(bytes: &[u8]) -> Option<(u32, &[u8])> {
    let number = |at: usize, n: usize| bytes.get(at..at + n).map(|b| b.iter().rev().fold(0u32, |v, b| v << 8 | u32::from(*b)));
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut rate) = (12, 0);
    loop {
        let (name, size) = (bytes.get(at..at + 4)?, number(at + 4, 4)? as usize);
        match name {
            b"fmt " if number(at + 8, 2)? == 1 && number(at + 10, 2)? == 1 && number(at + 22, 2)? == 16 => rate = number(at + 12, 4)?,
            b"fmt " => return None,
            b"data" if rate > 0 => return Some((rate, &bytes[at + 8..bytes.len().min(at + 8 + size)])),
            _ => {}
        }
        at += 8 + size + size % 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_voices_are_found_in_every_old_form() {
        let voice = |id: &str| VoiceInfo { id: id.into(), name: String::new(), language: String::new() };
        let voices = [voice(r"winrt:HKEY\Tokens\Zira"), voice(r"sapi:HKEY_LOCAL_MACHINE\SOFTWARE\Voices\Tokens\DAVID"), voice(r"sapi:HKEY\Enum\Ava.HD.1")];
        for (saved, found) in [(r"sapi:hkey_local_machine\software\voices\tokens\david", Some(1)), ("sapi:DAVID", Some(1)), ("sapi:Ava.HD.1", Some(2)), (r"winrt:HKEY\Tokens\Zira", Some(0)), ("sapi:", None), ("", None), ("sapi:VID", None)] {
            assert_eq!(find(&voices, saved), found.map(|i: usize| &voices[i]), "{saved}");
        }
    }
    #[test]
    fn only_plain_wave_files_are_accepted() {
        let mut file = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data\x04\0\0\0\x01\0\x02\0".to_vec();
        assert_eq!(wave(&file), Some((16_000, &[1u8, 0, 2, 0][..])));
        file[22] = 2;
        assert_eq!(wave(&file), None);
        assert!(wave(b"RIFF").is_none() && wave(&[]).is_none());
    }
}
