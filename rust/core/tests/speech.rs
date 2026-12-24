use gtr_core::speech_text::*;

const SCIENCE: &str = include_str!("fixtures/science-sample.md");

fn units(text: &str, span: Span) -> String {
    String::from_utf16_lossy(&text.encode_utf16().skip(span.start as usize).take((span.end - span.start) as usize).collect::<Vec<_>>())
}
fn whole(document: &Document, markup: Markup) -> Synthesis {
    synthesis(document, 0..document.words.len(), markup)
}
fn as_text(s: &Synthesis) -> String {
    String::from_utf16(&s.text).unwrap()
}

#[test]
fn live_meaning_to_exist_is_respelled() {
    for source in ["I want to live.", "Long live the king!", "Where do you live?", "Let's live here.", "We live in a small town.", "Live long and prosper.", "They will go live with her.", "It's where we live from now on.", "YOU WILL LIVE."] {
        let text = as_text(&whole(&prepare(source, false), Markup::Sapi)).to_lowercase();
        assert!(text.contains("liv") && !text.contains("live"), "{source} -> {text}");
    }
}
#[test]
fn live_meaning_real_time_is_left_alone() {
    for source in ["We are live.", "We're now live.", "The live show starts soon.", "Watch this live stream.", "They perform live every week.", "We go live soon.", "Going live in five minutes.", "Live from the arena!", "Live on stage tonight.", "A live-action movie."] {
        assert_eq!(as_text(&whole(&prepare(source, false), Markup::Sapi)), source);
    }
}
#[test]
fn every_spoken_word_can_be_found_again_through_the_markup() {
    let source = "# 🌱 Evidence\n\n1. **Observation & Questioning:** Repeated words repeated words.\n2. **Results:** Keep <XML> safe.\n\nThey live 😀 here.";
    let document = prepare(source, true);
    for markup in [Markup::Sapi, Markup::Ssml("en-US"), Markup::Plain] {
        let s = whole(&document, markup);
        assert_eq!(s.map.len(), s.text.len() + 1);
        assert!(s.map.windows(2).all(|w| w[0] <= w[1]), "positions never go back");
        for word in &document.words {
            let (a, b) = (s.map.iter().position(|&o| o == word.spoken.start), s.map.iter().position(|&o| o >= word.spoken.end));
            assert!(a.is_some() && b.is_some() && a < b, "{:?}", units(&document.spoken, word.spoken));
        }
        assert!(!as_text(&s).contains('🌱') && !as_text(&s).contains('😀'));
    }
    assert_eq!(units(source, document.words[0].source), "Evidence");
    assert!(as_text(&whole(&document, Markup::Ssml("en-US"))).contains("&amp;"));
    assert!(as_text(&whole(&document, Markup::Sapi)).contains("<silence msec=\"350\"/>"));
}
#[test]
fn ranges_of_words_join_into_the_whole_text() {
    let document = prepare(SCIENCE, true);
    let mut spoken = String::new();
    let mut from = 0;
    while from < document.words.len() {
        let to = document.sentence_words(from).end;
        assert!(to > from);
        spoken += &as_text(&synthesis(&document, from..to, Markup::Plain));
        spoken.push(' ');
        from = to;
    }
    let all = as_text(&whole(&document, Markup::Plain));
    assert_eq!(spoken.split_whitespace().collect::<Vec<_>>(), all.split_whitespace().collect::<Vec<_>>());
}
#[test]
fn the_science_sample_reads_as_prose() {
    let document = prepare(SCIENCE, true);
    for text in ["Observation & Questioning", "Sagan, Carl", "Hypothesis vs. Law vs. Theory"] {
        assert!(document.spoken.contains(text), "{text}");
    }
    for text in ["import numpy", "frac", "https://", "#", ">"] {
        assert!(!document.spoken.contains(text), "{text}");
    }
    assert!(document.pauses.iter().any(|p| p.ms == 700));
    let length = SCIENCE.encode_utf16().count() as u32;
    assert!(document.words.iter().all(|w| w.source.start < w.source.end && w.source.end <= length));
}
#[test]
fn scripts_are_neither_read_nor_do_they_move_the_words_after_them() {
    let source = "Before <script>alert('é😀x')</script > after\n<STYLE>p{}</STYLE>\nlast";
    let document = prepare(source, true);
    assert_eq!(document.spoken, "Before after. last.");
    assert_eq!(document.words.iter().map(|w| units(source, w.source)).collect::<Vec<_>>(), ["Before", "after", "last"]);
    assert_eq!(mask_unsafe_blocks(source, false).len(), source.len());
    assert_eq!(mask_unsafe_blocks(source, true).len(), source.len());
}
#[test]
fn abbreviations_and_decimals_do_not_end_a_sentence() {
    let split = |source: &str| {
        let d = prepare(source, false);
        (0..d.sentences.len()).map(|i| as_text(&synthesis(&d, d.sentence_words(d.words.partition_point(|w| w.spoken.start < d.sentences[i].spoken.start)), Markup::Plain))).collect::<Vec<_>>()
    };
    assert_eq!(split("Dr. Voss paid 3.5 gold. Then left! \"Why?\" No one knows."), ["Dr. Voss paid 3.5 gold.", "Then left!", "\"Why?\"", "No one knows."]);
    assert_eq!(split("Use tools (e.g., a lens) at example.com. J. Tam agreed.Next one... with care. Wait... What?"), ["Use tools (e.g., a lens) at example.com.", "J. Tam agreed.", "Next one... with care.", "Wait...", "What?"]);
    assert_eq!(split("I failed, but...you can. And then"), ["I failed, but...you can.", "And then."]);
}
#[test]
fn a_very_long_line_takes_linear_time() {
    let line = "The **quick** fox [jumps](https://example.com) &amp; runs. ".repeat(1400);
    let clock = std::time::Instant::now();
    let document = prepare(&line, true);
    assert!(clock.elapsed().as_millis() < 1000, "{:?}", clock.elapsed());
    assert!(document.spoken.starts_with("The quick fox jumps & runs."));
}
#[test]
fn empty_and_strange_text_is_safe() {
    for source in ["", "   \n\n ", "...", "😀", "***", "&#0;", "<", "[", "![", "\\", "$", "`", "```\nopen", "<script>", "a\0b", "\u{feff}x"] {
        for markdown in [false, true] {
            let document = prepare(source, markdown);
            let _ = (whole(&document, Markup::Sapi), document.sentence_words(0), document.word_at(0), document.sentence_at(5), looks_like_markdown(source));
        }
    }
}
