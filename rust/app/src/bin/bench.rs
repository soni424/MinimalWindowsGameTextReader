//! Measurements used to compare versions of the app. Not shipped.
use gtr::{capture::Camera, desktop, image, ocr, voice};
use gtr_core::{geometry::Rect, pixels::Frame, auto_read::{Next, Reader}, corrector::{correct, warm_up, Options, Strength}, settings::AutoSpeed, watch::Watch};
use serde_json::{json, Value};
use std::{path::Path, time::Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED).ok().unwrap() };
    let (data, output) = (Path::new(&args[1]), &args[2]);
    let result = match args[0].as_str() {
        "ocr" => read_all(data),
        "auto" => auto_read(data),
        "pipeline" => pipeline(),
        "voices" => voices(),
        "draw" => draw(Path::new(output)),
        "preview" => preview(data, Path::new(output)),
        "views" => views(),
        "unload" => unload(&args[1]),
        "long" => long(),
        "leak" => leak(data, &args[2], args.get(3).map_or(20, |s| s.parse().unwrap())),
        "soak" => soak(data, args.get(3).map_or(600, |s| s.parse().unwrap())),
        other => panic!("unknown command {other}"),
    };
    if !result.is_null() {
        std::fs::write(output, serde_json::to_string_pretty(&result).unwrap()).unwrap();
    }
}
fn ms(clock: Instant) -> f64 {
    (clock.elapsed().as_secs_f64() * 1e5).round() / 100.0
}
fn stats(mut values: Vec<f64>) -> Value {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    json!({ "median": values[n / 2], "p95": values[(n - 1) * 95 / 100], "max": values[n - 1], "n": n })
}
/// Times screen capture and change detection on every screen.
fn pipeline() -> Value {
    unsafe { windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).unwrap() };
    let (mut camera, mut frame, mut rows) = (Camera::default(), Frame::default(), Vec::new());
    for m in desktop::monitors() {
        for (w, h) in [(917, 155), (1366, 248), (1900, 1000)] {
            let area = Rect::new(m.bounds.left + 10, m.bounds.top + 10, m.bounds.left + 10 + w, m.bounds.top + 10 + h);
            let (mut grabs, mut looks, mut watch) = (Vec::new(), Vec::new(), Watch::default());
            let before = processor_ms();
            for _ in 0..60 {
                let clock = Instant::now();
                camera.capture(&area, &mut frame).unwrap();
                grabs.push(ms(clock));
                let clock = Instant::now();
                watch.look(&frame.luma());
                looks.push(ms(clock));
            }
            rows.push(json!({ "screen": m.device, "size": format!("{w}x{h}"), "captureMs": stats(grabs), "lookMs": stats(looks), "cpuMsEach": (processor_ms() - before) / 60.0 }));
        }
    }
    rows.into()
}
/// Reads every picture of the OCR test set in both modes.
fn read_all(data: &Path) -> Value {
    warm_up();
    let engine = ocr::Engine::new().unwrap();
    let manifest: Value = serde_json::from_str(&std::fs::read_to_string(data.join("ocr/manifest.json")).unwrap()).unwrap();
    let mut rows = Vec::new();
    for (mode, enhanced) in [("standard", false), ("enhanced", true)] {
        for (i, item) in manifest.as_array().unwrap().iter().enumerate() {
            let file = item["file"].as_str().unwrap();
            let frame = image::load(&data.join("ocr").join(file)).unwrap();
            if i == 0 {
                engine.recognize(&frame, enhanced, || false).unwrap();
            }
            let clock = Instant::now();
            let reading = engine.recognize(&frame, enhanced, || false).unwrap();
            let read = ms(clock);
            let clock = Instant::now();
            let fixed = correct(&reading.text, &Options { enabled: true, strength: Strength::Conservative, rules: &[], protected: &[] });
            rows.push(json!({ "mode": mode, "file": file, "category": item["category"], "raw": reading.text, "corrected": fixed.text, "ms": read, "correctionMs": ms(clock), "passes": reading.passes, "variant": reading.variant, "quality": reading.quality.ratio() }));
        }
    }
    rows.into()
}

/// Processor time used by the whole process, in milliseconds.
fn processor_ms() -> f64 {
    use windows::Win32::{Foundation::FILETIME, System::Threading::{GetCurrentProcess, GetProcessTimes}};
    let mut t = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut t;
    unsafe { GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user).unwrap() };
    [t[2], t[3]].iter().map(|t| ((u64::from(t.dwHighDateTime) << 32) + u64::from(t.dwLowDateTime)) as f64 / 1e4).sum()
}
/// Plays the picture timelines through the real recogniser. Waiting is skipped, working time counts.
fn auto_read(data: &Path) -> Value {
    warm_up();
    let engine = ocr::Engine::new().unwrap();
    let mut folders: Vec<_> = std::fs::read_dir(data.join("auto")).unwrap().map(|e| e.unwrap().path()).collect();
    folders.sort();
    let scenes: Vec<_> = folders.iter().map(|folder| {
        let timeline: Value = serde_json::from_str(&std::fs::read_to_string(folder.join("timeline.json")).unwrap()).unwrap();
        let frames: Vec<_> = timeline["frames"].as_array().unwrap().iter().map(|f| (f["t"].as_f64().unwrap(), image::load(&folder.join(f["file"].as_str().unwrap())).unwrap())).collect();
        (folder.file_name().unwrap().to_string_lossy().into_owned(), frames, timeline["end"].as_f64().unwrap())
    }).collect();
    engine.recognize(&scenes[0].1[0].1, true, || false).unwrap();
    let mut runs = Vec::new();
    // Whether a look falls just before or after a new letter is chance, so every scene is played from several moments.
    for (speed, phase) in AutoSpeed::ALL.iter().flat_map(|s| [0.0, 7.0, 13.0, 20.0, 27.0, 34.0].map(|p| (s, p))) {
        let (mut used, mut length, mut results) = (0.0, 0.0, Vec::new());
        for (name, frames, end) in &scenes {
            let (mut watch, mut reader, mut now, mut spoken, mut looks, mut reads) = (Watch::default(), Reader::new(*speed), phase, Vec::<Value>::new(), 0, 0);
            let before = processor_ms();
            while now < *end {
                looks += 1;
                let frame = &frames.iter().rev().find(|f| f.0 <= now).unwrap().1;
                let gray = frame.luma();
                let look = watch.look(&gray);
                let say = match reader.look(now as u64, look) {
                    Next::Wait(ms) => { now += ms as f64; None }
                    Next::Say(say) => Some(say),
                    Next::Read => {
                        reads += 1;
                        let clock = Instant::now();
                        let reading = engine.recognize(frame, true, || false).unwrap();
                        let fixed = correct(&reading.text, &Options { enabled: true, strength: Strength::Conservative, rules: &[], protected: &[] });
                        now += ms(clock);
                        watch.remember(&gray, &reading.lines);
                        reader.read(now as u64, &fixed.text)
                    }
                };
                if let Some(say) = say {
                    let part = say.text[say.start..say.end].trim();
                    match spoken.last_mut().filter(|_| !say.new_line) {
                        Some(line) => { line["text"] = json!(format!("{} {part}", line["text"].as_str().unwrap())); line["t"] = json!(now) }
                        None => spoken.push(json!({ "first": now, "t": now, "text": part })),
                    }
                }
            }
            used += processor_ms() - before;
            length += end;
            results.push(json!({ "scenario": name, "speed": speed.key(), "spoken": spoken, "grabs": looks, "reads": reads }));
        }
        runs.push(json!({ "speed": speed.key(), "phase": phase, "cpuPercentPerWatcher": (used / length * 1e4).round() / 100.0, "scenarios": results }));
    }
    runs.into()
}

/// Times every voice into memory. Nothing is played.
fn voices() -> Value {
    use gtr_core::{mixer::Track, speech_text::prepare};
    use std::sync::{atomic::{AtomicBool, Ordering}, Arc};
    let texts = ["You always were a terrible liar, Orin.", "They call it Wyrmblood fever. No one has ever recovered from it. If Valdris falls, the whole valley burns. Is that what you want? I can't promise you'll be safe, but I can promise you won't be alone."];
    let mut rows = Vec::new();
    for info in voice::list() {
        let mut synthesizer = voice::Synthesizer::default();
        let clock = Instant::now();
        synthesizer.prepare(&info.id).unwrap();
        let load = ms(clock);
        let mut run = |text: &str, cancel_at: Option<f64>| {
            let document = Arc::new(prepare(text, false));
            let job = Arc::new(voice::Job { words: 0..document.words.len(), document, voice: info.id.clone(), rate: 0, track: Track::new(voice::natural_rate(&info.id)), cancelled: Arc::new(AtomicBool::new(false)) });
            let watched = job.clone();
            let clock = Instant::now();
            let watcher = std::thread::spawn(move || {
                let mut first = 0.0;
                while !watched.track.is_complete() {
                    if first == 0.0 && watched.track.seconds() > 0.06 { first = ms(clock) }
                    if cancel_at.is_some_and(|t| ms(clock) > t) { watched.cancelled.store(true, Ordering::Relaxed) }
                    std::thread::sleep(std::time::Duration::from_micros(300));
                }
                first
            });
            let result = synthesizer.run(&job);
            let total = ms(clock);
            job.track.finish();
            let first = watcher.join().unwrap();
            let times = job.track.word_times();
            json!({ "ok": result.is_ok(), "firstSoundMs": first, "totalMs": total, "seconds": job.track.seconds(), "words": format!("{}/{}", times.len(), job.words.len()), "lastWordAt": times.last().map(|t| t.0) })
        };
        let warm = run(texts[0], None);
        let (short, long, cancelled) = (run(texts[0], None), run(texts[1], None), run(texts[1], Some(60.0)));
        rows.push(json!({ "voice": info.name, "id": info.id, "language": info.language, "loadMs": load, "firstUse": warm, "short": short, "long": long, "cancelledAfter60ms": cancelled["totalMs"] }));
    }
    rows.into()
}

/// Draws samples of text and shapes, to judge the drawing itself.
fn draw(output: &Path) -> Value {
    use gtr::ui::{canvas::*, text::*};
    let fonts = Fonts::new().unwrap();
    let (scale, w, h) = (1.25f32, 1100usize, 620usize);
    let mut pixels = vec![0u32; w * h];
    let mut c = Canvas::new(&mut pixels, w, h, scale);
    c.fill(&c.size(), Color::new(0x0F1218));
    c.fill(&R::new(440.0, 0.0, 440.0, 500.0), Color::new(0xF3F5F9));
    for (x, card, text, muted, accent) in [(12.0, 0x171B23, 0xEEF1F6, 0x9AA6B8, 0x4F8BFF), (452.0, 0xFFFFFF, 0x1A2230, 0x5A6678, 0x2563EB)] {
        let mut r = R::new(x, 12.0, 416.0, 470.0);
        c.shadow(&r, 10.0, 0.25);
        c.round(&r, 10.0, Color::new(card));
        c.outline(&r, 10.0, 1.0, Color::new(muted).fade(0.3));
        r = r.inset(18.0);
        c.text(&fonts, "Game Text Reader", Font::ui(20).bold(), &r.take_top(28.0, 6.0), 0.0, Color::new(text));
        c.text(&fonts, "Reads game text aloud. 1,234 characters \u{b7} 12 lines", Font::ui(12), &r.take_top(18.0, 10.0), 0.0, Color::new(muted));
        let mut row = r.take_top(38.0, 12.0);
        for (i, (icon, label)) in [("\u{E768}", "Read box"), ("\u{E7A8}", "Snippet"), ("\u{E71A}", "Stop")].iter().enumerate() {
            let b = row.take_left(112.0, 8.0);
            c.round(&b, 8.0, if i == 0 { Color::new(accent) } else { Color::new(muted).fade(0.18) });
            let ink = if i == 0 { Color::new(0xFFFFFF) } else { Color::new(text) };
            c.text(&fonts, icon, Font::icon(15), &R::new(b.x + 14.0, b.y, 18.0, b.h), 0.0, ink);
            c.text(&fonts, label, Font::ui(14).bold(), &R::new(b.x + 38.0, b.y, 80.0, b.h), 0.0, ink);
        }
        let body: Vec<u16> = "It isn\u{2019}t magic. It\u{2019}s just a very old machine that nobody understands anymore. \u{1F331}\u{1F52C} Caf\u{e9}, na\u{ef}ve, \u{6c34}\u{3068}\u{706b}, \u{0645}\u{0631}\u{062d}\u{0628}\u{0627}. The bold words and a link stand out, and code too.".encode_utf16().collect();
        let layout = fonts.layout(&body, Font::ui(16), r.w, Flow::Wrap);
        let place = |t: &str| { let s = String::from_utf16_lossy(&body); let i = s[..s.find(t).unwrap()].encode_utf16().count() as u32; i..i + t.encode_utf16().count() as u32 };
        layout.set_font(&fonts, &place("bold words"), Font::ui(16).bold());
        layout.set_color(&place("link"), Color::new(accent));
        layout.underline(&place("link"));
        layout.set_font(&fonts, &place("code"), Font::ui(15).with(Family::Mono));
        for a in layout.areas(&place("machine")) {
            c.fill(&R::new(r.x - 6.0, r.y + a.y, r.w + 12.0, a.h), Color::new(accent).fade(0.16));
        }
        c.draw(&fonts, &layout, r.x, r.y, Color::new(text), false);
        for a in layout.areas(&place("machine")) {
            let word = R::new(r.x + a.x - 1.0, r.y + a.y, a.w + 2.0, a.h);
            c.round(&word, 3.0, Color::new(0xF9CF41));
            let old = c.clip(&word);
            c.draw(&fonts, &layout, r.x, r.y, Color::new(0x161D26), true);
            c.unclip(old);
        }
        r.take_top(layout.size().1, 14.0);
        for size in [11, 12, 13, 14, 18, 24, 32] {
            c.text(&fonts, "Kaelith... you came back. 0123", Font::ui(size), &r.take_top(f32::from(size) * 1.5, 0.0), 0.0, Color::new(text));
        }
    }
    let clock = Instant::now();
    let long: Vec<u16> = "It isn\u{2019}t magic. It\u{2019}s just a very old machine that nobody understands anymore. ".repeat(50).encode_utf16().collect();
    let layout = fonts.layout(&long, Font::ui(16), 860.0, Flow::Wrap);
    let made = ms(clock);
    let clock = Instant::now();
    for _ in 0..50 { c.draw(&fonts, &layout, 5000.0, 0.0, Color::new(0), false); }
    let walk = ms(clock) / 50.0;
    let mut other = vec![0xFFFFFFu32; w * 900];
    let mut d = Canvas::new(&mut other, w, 900, scale);
    let clock = Instant::now();
    for _ in 0..50 { d.draw(&fonts, &layout, 5.0, 0.0, Color::new(0x101010), false); }
    println!("{} letters: arranged in {made} ms, walked in {walk:.2} ms, drawn in {:.2} ms", long.len(), ms(clock) / 50.0);
    image::save(output, &pixels, w, h).unwrap();
    Value::Null
}

/// Draws a Markdown file as the preview shows it, in both appearances.
/// Repeats one part of the work and prints the memory it leaves behind.
fn leak(data: &Path, part: &str, seconds: u64) -> Value {
    use gtr::{audio::Output, speech::*, ui::{canvas::{Canvas, Color}, edit::Editor, rich::Preview, text::*, *}};
    use gtr_core::{settings::SpeechMode, speech_text::prepare};
    use std::sync::{mpsc, Arc};
    let frames: Vec<Frame> = std::fs::read_dir(data).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "png")).take(40).map(|f| image::load(&f.path()).unwrap()).collect();
    let engine = ocr::Engine::new().unwrap();
    let (events, inbox) = mpsc::channel();
    let speech = Speech::new(Output::Nowhere, move |e| { let _ = events.send(e); });
    let voices: Vec<String> = voice::list().into_iter().map(|v| v.id).collect();
    let fonts = Fonts::new().unwrap();
    let sample = include_str!("../../../core/tests/fixtures/science-sample.md");
    let (mut pixels, mut memory, mut preview, mut editor) = (vec![0u32; 1375 * 875], Memory::default(), Preview::default(), Editor::new(Font::ui(16)));
    let (start, mut round, mut next) = (Instant::now(), 0usize, 2);
    let speak = |voice: &str, round: usize| {
        let document = Arc::new(prepare(&format!("Line number {round} is spoken now. It is short."), false));
        speech.say(Request { words: 0..document.words.len(), document, voice: voice.into(), rate: 0, volume: 50.0, speed: 1.0, purpose: Purpose::Capture, mode: SpeechMode::Replace, max_overlap: 2 })
    };
    while start.elapsed().as_secs() < seconds {
        match part {
            "ocr" => { engine.recognize(&frames[round % frames.len()], true, || false).unwrap(); }
            "voice" => { speak(&voices[round % voices.len()], round); std::thread::sleep(std::time::Duration::from_millis(250)); }
            v if v.starts_with("say") => {
                speak(&voices[v[3..].parse::<usize>().unwrap()], round);
                // Wait for its first sound, so that every line is really made.
                while !matches!(inbox.recv_timeout(std::time::Duration::from_secs(5)), Ok(Event::Started(_)) | Err(_)) {}
            }
            _ => {
                let mut ui = Ui::new(Canvas::new(&mut pixels, 1375, 875, 1.25), fonts.clone(), DARK, Input::default(), &mut memory, false);
                let area = ui.size();
                if part == "preview" {
                    let text = format!("Line {round}\n\n{sample}");
                    preview.set(gtr_core::markdown::parse(&text, &prepare(&text, true)));
                    preview.show(&mut ui, 1, &area, 16.0);
                } else {
                    editor.set_text(&format!("Line {round} \u{1F331} of text\n{sample}"));
                    editor.show(&mut ui, 1, "x", &area, Some(1));
                    ui.label(&format!("label {round}"), Font::ui(12), &area, 0.0, Color::new(0));
                }
                ui.finish();
            }
        }
        while inbox.try_recv().is_ok() {}
        round += 1;
        if start.elapsed().as_secs() >= next {
            next += (seconds / 6).max(1);
            println!("{part:8} {round:>7} rounds {}", usage());
        }
    }
    serde_json::Value::Null
}
/// Works like an owner in a hurry for many minutes: captures, speech, typing, previews and drawing, all without sound.
/// Prints memory, handles and threads now and then, which must not keep growing.
fn soak(data: &Path, seconds: u64) -> Value {
    use gtr::{app::{App, Page, Tab}, audio::Output, eyes::Report, ui::{canvas::Canvas, text::Fonts, *}, views::{main_window, Frame as Frame_}};
    use std::sync::mpsc;
    let folder = std::env::temp_dir().join(format!("gtr-bench-{}", std::process::id()));
    let (heard, speech) = mpsc::channel();
    let (seen, eyes) = mpsc::channel();
    let mut app = App::new(folder.join("config.json"), &[], Output::Nowhere, true, move |e| { let _ = heard.send(e); }, move |r| { let _ = seen.send(r); });
    app.voices_found(voice::list());
    let fonts = Fonts::new().unwrap();
    let frames: Vec<Frame> = std::fs::read_dir(data).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "png")).take(40).map(|f| image::load(&f.path()).unwrap()).collect();
    let sample = include_str!("../../../core/tests/fixtures/science-sample.md");
    let (w, h) = (1375usize, 875usize);
    let (mut pixels, mut memory) = (vec![0u32; w * h], Memory::default());
    let voices: Vec<String> = app.voices.iter().map(|v| v.id.clone()).collect();
    let (start, mut round, mut next_report, mut read) = (Instant::now(), 0usize, 0, 0usize);
    let mut rows = Vec::new();
    while start.elapsed().as_secs() < seconds {
        app.snippet_chosen(frames[round % frames.len()].clone());
        if let Ok(Report::Read(id, result)) = eyes.recv_timeout(std::time::Duration::from_secs(20)) {
            read += usize::from(result.is_ok());
            app.on_eyes(Report::Read(id, result));
        }
        match round % 12 {
            3 => app.set_text(sample, true),
            4 => app.play_pause(),
            5 => app.step_sentence(true),
            6 => { app.editor.replace(0..0, "More. "); app.text_edited() }
            7 => app.read_again(),
            8 => app.show_tab(Tab::Preview),
            9 => app.stop(),
            10 if round % 240 == 10 => app.set_voice(voices[round / 240 % voices.len()].clone()),
            _ => {}
        }
        app.page = Page::ALL[round / 7 % 4];
        for _ in 0..3 {
            std::thread::sleep(std::time::Duration::from_millis(25));
            while let Ok(e) = speech.try_recv() {
                app.on_speech(e);
            }
            app.tick();
            let mut ui = Ui::new(Canvas::new(&mut pixels, w, h, 1.25), fonts.clone(), if round % 100 < 50 { DARK } else { LIGHT }, Input::default(), &mut memory, false);
            main_window(&mut app, &mut ui, &Frame_ { maximized: false, active: true, over_maximize: false });
            ui.finish();
        }
        app.effects.clear();
        round += 1;
        if start.elapsed().as_secs() >= next_report {
            next_report += seconds / 12;
            let row = usage();
            println!("{:>5} s  {round:>6} rounds  {read:>6} read  {row}", start.elapsed().as_secs());
            rows.push(row);
        }
    }
    let _ = std::fs::remove_dir_all(folder);
    json!({ "rounds": round, "read": read, "samples": rows })
}
/// Private memory, handles, drawing objects and threads of this process.
fn usage() -> Value {
    use windows::Win32::System::{ProcessStatus::*, Threading::*};
    unsafe {
        let me = GetCurrentProcess();
        let mut m = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
        let _ = GetProcessMemoryInfo(me, &mut m as *mut _ as *mut _, m.cb);
        let mut handles = 0;
        let _ = GetProcessHandleCount(me, &mut handles);
        json!({ "private_mb": (m.PrivateUsage as f64 / 1048576.0 * 10.0).round() / 10.0, "handles": handles, "gdi": GetGuiResources(me, GR_GDIOBJECTS), "user": GetGuiResources(me, GR_USEROBJECTS) })
    }
}
/// What the window thread has to do for long texts.
fn long() -> Value {
    use gtr::{app::{App, Tab}, audio::Output, ui::{canvas::Canvas, text::Fonts, *}, views::*};
    let folder = std::env::temp_dir().join(format!("gtr-bench-{}", std::process::id()));
    let mut app = App::new(folder.join("config.json"), &[], Output::Nowhere, true, |_| {}, |_| {});
    let fonts = Fonts::new().unwrap();
    let sample = include_str!("../../../core/tests/fixtures/science-sample.md");
    let (w, h) = (1375usize, 875usize);
    let (mut pixels, mut memory) = (vec![0u32; w * h], Memory::default());
    for copies in [1, 15, 150, 740] {
        let text = sample.repeat(copies);
        print!("{:>9} bytes: ", text.len());
        let mut step = |what: &str, app: &mut App, act: &dyn Fn(&mut App), input: Input| {
            let clock = Instant::now();
            act(app);
            let acted = ms(clock);
            let clock = Instant::now();
            let mut ui = Ui::new(Canvas::new(&mut pixels, w, h, 1.25), fonts.clone(), DARK, input, &mut memory, false);
            main_window(app, &mut ui, &Frame { maximized: false, active: true, over_maximize: false });
            ui.finish();
            print!("{what} {acted:.1}+{:.1} ms  ", ms(clock));
        };
        step("open", &mut app, &|a| a.set_text(&text, false), Input::default());
        step("draw", &mut app, &|_| {}, Input::default());
        step("type", &mut app, &|a| { a.editor.replace(500..500, "x"); a.text_edited() }, Input::default());
        step("play", &mut app, &|a| { a.document(); }, Input::default());
        step("preview", &mut app, &|a| a.show_tab(Tab::Preview), Input::default());
        step("draw preview", &mut app, &|_| {}, Input::default());
        println!();
    }
    let _ = std::fs::remove_dir_all(folder);
    serde_json::Value::Null
}
/// Loads a voice, lets it go and loads it again, pausing so the memory can be read from outside.
fn unload(id: &str) -> Value {
    let speech = gtr::speech::Speech::new(gtr::audio::Output::Nowhere, |_| {});
    let pause = |what: &str| { println!("{what}"); std::thread::sleep(std::time::Duration::from_millis(2200)) };
    pause("nothing");
    for _ in 0..3 {
        speech.prepare(id);
        pause("loaded");
        speech.unload();
        pause("unloaded");
    }
    serde_json::Value::Null
}
/// How long one picture of each view takes.
fn views() -> Value {
    use gtr::{app::{App, Page, Tab}, audio::Output, ui::{canvas::Canvas, text::Fonts, *}, views::*};
    let folder = std::env::temp_dir().join(format!("gtr-bench-{}", std::process::id()));
    let mut app = App::new(folder.join("config.json"), &[], Output::Nowhere, true, |_| {}, |_| {});
    let long = include_str!("../../../core/tests/fixtures/science-sample.md");
    let fonts = Fonts::new().unwrap();
    let mut results = serde_json::Map::new();
    for (w, h, scale) in [(1375usize, 875usize, 1.25f32), (2560, 1400, 1.5)] {
        let (mut pixels, mut memory) = (vec![0u32; w * h], Memory::default());
        for (name, page, text, tab) in [("reader", Page::Reader, "Kaelith... you came back.", Tab::Edit), ("reader long text", Page::Reader, long, Tab::Edit), ("reader preview", Page::Reader, long, Tab::Preview), ("corrections", Page::Corrections, "", Tab::Edit), ("voice", Page::Voice, "", Tab::Edit), ("settings", Page::Settings, "", Tab::Edit)] {
            app.set_text(text, tab == Tab::Preview);
            app.page = page;
            let mut times: Vec<f64> = (0..60)
                .map(|_| {
                    let clock = Instant::now();
                    let mut ui = Ui::new(Canvas::new(&mut pixels, w, h, scale), fonts.clone(), DARK, Input::default(), &mut memory, false);
                    main_window(&mut app, &mut ui, &Frame { maximized: false, active: true, over_maximize: false });
                    ui.finish();
                    ms(clock)
                })
                .collect();
            let first = times.remove(0);
            times.sort_by(f64::total_cmp);
            println!("{w}x{h} {name}: first {first:.2} ms, median {:.2} ms, p95 {:.2} ms", times[29], times[56]);
            results.insert(format!("{w}x{h} {name}"), serde_json::json!({ "first_ms": first, "median_ms": times[29], "p95_ms": times[56] }));
        }
    }
    let _ = std::fs::remove_dir_all(folder);
    serde_json::Value::Object(results)
}
fn preview(file: &Path, output: &Path) -> Value {
    use gtr::ui::{canvas::*, rich::Preview, text::Fonts, *};
    let source = std::fs::read_to_string(file).unwrap();
    let spoken = gtr_core::speech_text::prepare(&source, true);
    let (scale, w, h) = (1.25f32, 1000usize, 5200usize);
    let mut pixels = vec![0u32; 2 * w * h];
    let fonts = Fonts::new().unwrap();
    for (n, theme) in [DARK, LIGHT].into_iter().enumerate() {
        let mut half = vec![0u32; w * h];
        let mut memory = Memory::default();
        let mut view = Preview::default();
        view.set(gtr_core::markdown::parse(&source, &spoken));
        view.set_mark(Some(40));
        for _ in 0..2 {
            let clock = Instant::now();
            let mut ui = Ui::new(Canvas::new(&mut half, w, h, scale), fonts.clone(), theme, Input::default(), &mut memory, false);
            let area = ui.size().pad(20.0, 16.0);
            view.show(&mut ui, id("preview"), &area, 16.0);
            ui.finish();
            println!("{} ms", ms(clock));
        }
        for y in 0..h {
            pixels[y * 2 * w + n * w..][..w].copy_from_slice(&half[y * w..(y + 1) * w]);
        }
    }
    image::save(output, &pixels, 2 * w, h).unwrap();
    serde_json::Value::Null
}
