//! Measurements used to compare versions of the app. Not shipped.
use gtr::{image, ocr};
use gtr_core::{auto_read::{Next, Reader}, corrector::{correct, warm_up, Options, Strength}, settings::AutoSpeed, watch::Watch};
use serde_json::{json, Value};
use std::{path::Path, time::Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED).ok().unwrap() };
    let (data, output) = (Path::new(&args[1]), &args[2]);
    let result = match args[0].as_str() {
        "ocr" => read_all(data),
        "auto" => auto_read(data),
        other => panic!("unknown command {other}"),
    };
    std::fs::write(output, serde_json::to_string_pretty(&result).unwrap()).unwrap();
}
fn ms(clock: Instant) -> f64 {
    (clock.elapsed().as_secs_f64() * 1e5).round() / 100.0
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
    for speed in AutoSpeed::ALL {
        let (mut used, mut length, mut results) = (0.0, 0.0, Vec::new());
        for (name, frames, end) in &scenes {
            let (mut watch, mut reader, mut now, mut spoken, mut looks, mut reads) = (Watch::default(), Reader::new(*speed), 0.0, Vec::<Value>::new(), 0, 0);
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
        runs.push(json!({ "speed": speed.key(), "cpuPercentPerWatcher": (used / length * 1e4).round() / 100.0, "scenarios": results }));
    }
    runs.into()
}
