//! Measurements used to compare versions of the app. Not shipped.
use gtr::{image, ocr};
use gtr_core::corrector::{correct, warm_up, Options, Strength};
use serde_json::{json, Value};
use std::{path::Path, time::Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED).ok().unwrap() };
    let (data, output) = (Path::new(&args[1]), &args[2]);
    let result = match args[0].as_str() {
        "ocr" => read_all(data),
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
