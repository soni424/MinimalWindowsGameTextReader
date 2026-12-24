//! The one sound stream of the app. It runs only while something is being spoken.
use gtr_core::mixer::{Event, Mixer, RATE};
use std::{sync::{mpsc, Arc, Mutex, MutexGuard}, thread, time::{Duration, Instant}};
use windows::{core::*, Win32::{Foundation::*, Media::{Audio::*, Multimedia::WAVE_FORMAT_IEEE_FLOAT}, System::{Com::*, Threading::*}}};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    /// The default speakers or headphones.
    Speakers,
    /// Plays in real time to nowhere. Used by tests and measurements, so they are never heard.
    Nowhere,
}

/// Keep the stream ready this long after the last sound, because opening it takes a moment.
const KEEP_OPEN: Duration = Duration::from_secs(20);
/// Length of the sound buffer in 100-nanosecond units (40 ms).
const BUFFER: i64 = 400_000;

pub struct Audio {
    mixer: Arc<Mutex<Mixer>>,
    wake: mpsc::Sender<()>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Audio {
    /// `report` is called from the sound thread and must return quickly.
    pub fn new(output: Output, report: impl Fn(std::result::Result<Event, String>) + Send + 'static) -> Audio {
        let mixer: Arc<Mutex<Mixer>> = Arc::default();
        let (wake, woken) = mpsc::channel();
        let shared = mixer.clone();
        let thread = thread::Builder::new().name("sound".into()).spawn(move || run(output, &shared, &woken, &report)).ok();
        Audio { mixer, wake, thread }
    }
    /// Changes what is playing and wakes the sound thread.
    pub fn with<T>(&self, change: impl FnOnce(&mut Mixer) -> T) -> T {
        let result = change(&mut lock(&self.mixer));
        let _ = self.wake.send(());
        result
    }
}
impl Drop for Audio {
    fn drop(&mut self) {
        let (closed, _) = mpsc::channel();
        self.wake = closed; // hanging up ends the thread
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
fn lock(mixer: &Mutex<Mixer>) -> MutexGuard<'_, Mixer> {
    mixer.lock().unwrap_or_else(|e| e.into_inner())
}

fn run(output: Output, mixer: &Mutex<Mixer>, wake: &mpsc::Receiver<()>, report: &dyn Fn(std::result::Result<Event, String>)) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let mut task = 0;
        let _ = AvSetMmThreadCharacteristicsW(w!("Audio"), &mut task);
    }
    let mut stream: Option<Stream> = None;
    let mut block = Vec::new();
    let mut events = Vec::new();
    let mut failures = 0;
    loop {
        // Nothing to play: sleep until a change arrives, and let go of the device after a while.
        while lock(mixer).is_silent() {
            if let Some(s) = &stream {
                s.stop();
            }
            let woken = if stream.is_some() { wake.recv_timeout(KEEP_OPEN).map_err(|e| e == mpsc::RecvTimeoutError::Disconnected) } else { wake.recv().map_err(|_| true) };
            match woken {
                Ok(()) => {}
                Err(true) => return,
                Err(false) => stream = None,
            }
        }
        if matches!(wake.try_recv(), Err(mpsc::TryRecvError::Disconnected)) {
            return;
        }
        let step = match output {
            Output::Nowhere => {
                thread::sleep(Duration::from_millis(10));
                block.resize(RATE as usize / 100, 0.0);
                lock(mixer).render(&mut block, &mut events);
                Ok(())
            }
            Output::Speakers => {
                // Follow the default device, for example when headphones are plugged in.
                if stream.as_mut().is_some_and(Stream::is_outdated) {
                    stream = None;
                }
                let opened = match &mut stream {
                    Some(s) => Ok(s),
                    None => Stream::open().map(|s| stream.insert(s)),
                };
                opened.and_then(|s| s.play(|out| lock(mixer).render(out, &mut events), &mut block))
            }
        };
        for event in events.drain(..) {
            report(Ok(event));
        }
        match step {
            Ok(()) => failures = 0,
            Err(e) => {
                // Devices disappear when headphones are unplugged; the next attempt opens the new default one.
                stream = None;
                failures += 1;
                if failures == 8 {
                    report(Err(format!("Windows could not play sound: {}", e.message())));
                }
                thread::sleep(Duration::from_millis(if failures < 8 { 60 } else { 1000 }));
            }
        }
    }
}

struct Stream {
    client: IAudioClient,
    render: IAudioRenderClient,
    devices: IMMDeviceEnumerator,
    device: String,
    ready: HANDLE,
    frames: u32,
    running: std::cell::Cell<bool>,
    checked: Instant,
}
impl Stream {
    fn open() -> Result<Stream> {
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let endpoint = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let client: IAudioClient = endpoint.Activate(CLSCTX_ALL, None)?;
            // Windows converts from this format to whatever the device uses.
            let format = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16, nChannels: 2, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 8, nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0 };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, BUFFER, 0, &format, None)?;
            let ready = CreateEventW(None, false, false, None)?;
            let stream = Stream { render: client.GetService()?, device: id_of(&endpoint), frames: client.GetBufferSize()?, client, devices, ready, running: false.into(), checked: Instant::now() };
            stream.client.SetEventHandle(ready)?;
            Ok(stream)
        }
    }
    /// Waits for room in the buffer and fills it.
    fn play(&self, mut render: impl FnMut(&mut [f32]), block: &mut Vec<f32>) -> Result<()> {
        unsafe {
            if self.running.get() && WaitForSingleObject(self.ready, 500) != WAIT_OBJECT_0 {
                return Err(Error::new(AUDCLNT_E_DEVICE_INVALIDATED, "the sound device stopped responding"));
            }
            let room = self.frames - self.client.GetCurrentPadding()?;
            if room > 0 {
                block.resize(room as usize, 0.0);
                render(block);
                let target = std::slice::from_raw_parts_mut(self.render.GetBuffer(room)? as *mut [f32; 2], room as usize);
                target.iter_mut().zip(block.iter()).for_each(|(t, s)| *t = [*s; 2]);
                self.render.ReleaseBuffer(room, 0)?;
            }
            if !self.running.replace(true) {
                self.client.Start()?;
            }
        }
        Ok(())
    }
    /// Lets the last buffer play out, then stops the device from waking this thread.
    fn stop(&self) {
        if self.running.replace(false) {
            unsafe {
                thread::sleep(Duration::from_millis((BUFFER / 10_000) as u64));
                let _ = self.client.Stop();
                let _ = self.client.Reset();
            }
        }
    }
    fn is_outdated(&mut self) -> bool {
        if self.checked.elapsed() < Duration::from_secs(1) {
            return false;
        }
        self.checked = Instant::now();
        unsafe { self.devices.GetDefaultAudioEndpoint(eRender, eConsole) }.is_ok_and(|d| id_of(&d) != self.device)
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
            let _ = CloseHandle(self.ready);
        }
    }
}
fn id_of(device: &IMMDevice) -> String {
    unsafe {
        device.GetId().map_or(String::new(), |id| {
            let text = id.to_string().unwrap_or_default();
            CoTaskMemFree(Some(id.0 as *const _));
            text
        })
    }
}
