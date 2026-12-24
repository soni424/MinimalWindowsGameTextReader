//! Compares this port with results recorded from the earlier versions of the app.
use gtr_core::corrector::{correct, Options, Strength};
use serde_json::Value;

fn golden() -> Value {
    serde_json::from_str(include_str!("fixtures/python-baseline.json")).unwrap()
}

#[test]
fn corrections_match_the_recorded_results() {
    let golden = golden();
    let cases = golden["corrections"].as_array().unwrap();
    assert_eq!(cases.len(), 51);
    let mut failures = Vec::new();
    for case in cases {
        let strength = match case["strength"].as_str().unwrap() {
            "balanced" => Strength::Balanced,
            "strong" => Strength::Strong,
            _ => Strength::Conservative,
        };
        let raw = case["raw"].as_str().unwrap();
        let result = correct(raw, &Options { enabled: true, strength, rules: &[], protected: &[] });
        let suggestions: Vec<String> = result.suggestions.iter().map(|s| format!("{}:{}", s.original, s.replacement)).collect();
        let expected: Vec<String> = case["suggestions"].as_array().unwrap().iter().map(|s| format!("{}:{}", s["original"].as_str().unwrap(), s["alternatives"][0].as_str().unwrap())).collect();
        if result.text != case["corrected"].as_str().unwrap() || suggestions != expected {
            failures.push(format!("{strength:?}\n raw  {raw:?}\n got  {:?} {suggestions:?}\n want {:?} {expected:?}", result.text, case["corrected"]));
        }
    }
    assert!(failures.is_empty(), "{} of {} differ\n{}", failures.len(), cases.len(), failures.join("\n"));
}

#[test]
fn spoken_text_words_and_pauses_match_the_recorded_results() {
    use gtr_core::speech_text::{prepare, Pause, Piece, Span};
    let golden = golden();
    let cases = golden["speech"].as_array().unwrap();
    assert_eq!(cases.len(), 16);
    let number = |v: &Value, key: &str| v[key].as_u64().unwrap() as u32;
    let mut failures = Vec::new();
    for case in cases {
        let (source, markdown) = (case["source"].as_str().unwrap(), case["markdown"].as_bool().unwrap());
        // The oldest recording missed Unicode bullets in Markdown; the plain-text recording shows the intended result.
        let expected = if markdown && source.contains('•') { cases.iter().find(|c| c["source"] == case["source"] && c["markdown"] == false).unwrap() } else { case };
        let got = prepare(source, markdown);
        let words: Vec<Piece> = expected["words"].as_array().unwrap().iter().map(|w| Piece { spoken: Span::new(number(w, "spoken_start"), number(w, "spoken_end")), source: Span::new(number(w, "source_start"), number(w, "source_end")) }).collect();
        let pauses: Vec<Pause> = expected["pauses"].as_array().unwrap().iter().map(|p| Pause { spoken: number(p, "spoken_offset"), source: number(p, "source_offset"), ms: number(p, "milliseconds") }).collect();
        if got.spoken != expected["spoken"].as_str().unwrap() || got.words != words || got.pauses != pauses {
            failures.push(format!("{source:?} markdown={markdown}\n got  {:?}\n want {:?}\n words equal {} pauses {:?} want {pauses:?}", got.spoken, expected["spoken"], got.words == words, got.pauses));
        }
    }
    assert!(failures.is_empty(), "{} differ\n{}", failures.len(), failures.join("\n\n"));
}
