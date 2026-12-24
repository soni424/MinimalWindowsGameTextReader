use gtr_core::{markdown::*, speech_text::prepare};

const SCIENCE: &str = include_str!("fixtures/science-sample.md");
fn rich(source: &str) -> Rich {
    parse(source, &prepare(source, true))
}
fn cut(text: &str, r: &std::ops::Range<u32>) -> String {
    String::from_utf16_lossy(&text.encode_utf16().skip(r.start as usize).take((r.end - r.start) as usize).collect::<Vec<_>>())
}
/// Every marked word in the preview must be the word the voice says.
fn check_words(source: &str) -> usize {
    let spoken = prepare(source, true);
    let rich = parse(source, &spoken);
    let mut count = 0;
    for t in texts(&rich.blocks) {
        for (range, index) in &t.words {
            let w = spoken.words[*index].spoken;
            assert_eq!(cut(&t.text, range), cut(&spoken.spoken, &(w.start..w.end)), "in {:?}", t.text);
            count += 1;
        }
    }
    count
}
#[test]
fn the_science_sample_shows_everything_and_every_word_can_be_followed() {
    let r = rich(SCIENCE);
    let all = format!("{:?}", r.blocks);
    for part in ["Table {", "Details {", "Math(", "Code(", "Footnote {", "Heading(1", "Quote(", "Task(true)", "Task(false)", "Number(1", "Image(0"] {
        assert!(all.contains(part), "missing {part}");
    }
    assert_eq!(r.images.len(), 1);
    let spoken = prepare(SCIENCE, true).words.len();
    let shown = check_words(SCIENCE);
    assert!(shown * 100 >= spoken * 96, "{shown} of {spoken} spoken words can be highlighted");
}
#[test]
fn styles_links_and_formulas_have_exact_places() {
    let r = rich("Say **bold 🌱** and *it `x`* at [site](https://a.b/c) or [bad](javascript:alert(1)): $E=mc^2$ done");
    let Block::Paragraph(t) = &r.blocks[0] else { panic!() };
    let styled: Vec<(String, Style)> = t.styles.iter().map(|(r, s)| (cut(&t.text, r), *s)).collect();
    assert!(styled.contains(&("bold 🌱".into(), Style { bold: true, ..Default::default() })));
    assert!(styled.contains(&("x".into(), Style { italic: true, code: true, ..Default::default() })));
    assert_eq!(t.links.iter().map(|(r, u)| (cut(&t.text, r), u.as_str())).collect::<Vec<_>>(), [("site".to_string(), "https://a.b/c")]);
    assert_eq!((t.formulas.len(), t.formulas[0].1.as_str(), cut(&t.text, &(t.formulas[0].0..t.formulas[0].0 + 1)).as_str()), (1, "E=mc^2", "\u{FFFC}"));
}
#[test]
fn nothing_is_executed_and_pictures_wait_for_consent() {
    let r = rich("<script>alert('x')</script>Hello <img src='https://evil/a' onerror='x'> there\n\n![Map](https://example.com/a.png) ![x](http://plain/a.png) ![y](https://user@host/a.png)\n\n<iframe src='https://evil'></iframe>");
    let all = format!("{r:?}");
    assert!(!all.contains("alert") && !all.contains("evil") && !all.contains("onerror"), "{all}");
    assert_eq!(r.images, ["https://example.com/a.png"]);
    assert!(all.contains("Hello") && all.contains("not available: x"));
}
#[test]
fn expandable_sections_nest_and_unbalanced_tags_are_harmless() {
    let r = rich("<details open><summary>More **info**</summary>\n\nInside *text*.\n\n- a\n- b\n\n</details>\n\nAfter");
    assert!(matches!(&r.blocks[..], [Block::Details { summary, open: true, blocks }, Block::Paragraph(_)] if summary.text.starts_with("More") && blocks.len() == 3), "{r:?}");
    for broken in ["</details></details>x", "<details>", "<summary>", "> <details>\n> x\n\ny", "<b><i>", "a < b > c <", "<", "<!-- open", "<a href=\"", "| a |\n|---|", "[^1]", "[^1]: note", "1. \n2. ", "$$", "$x", "```", "- - - x"] {
        rich(broken);
        check_words(broken);
    }
}
#[test]
fn numbered_steps_link_their_number_to_the_spoken_one() {
    let source = "1. **Observe:** repeat\n2. **Question:** repeat\n\n<details><summary>More</summary>Extra prose.</details>";
    let spoken = prepare(source, true);
    let r = parse(source, &spoken);
    let numbers: Vec<&str> = r.blocks.iter().filter_map(|b| if let Block::Item { marker: Marker::Number(_, Some(i)), .. } = b { Some(*i) } else { None }).map(|i| &spoken.spoken[spoken.words[i].spoken.start as usize..spoken.words[i].spoken.end as usize]).collect();
    assert_eq!(numbers, ["one", "two"]);
    assert_eq!(check_words(source), 6 + 1);
}
#[test]
fn text_from_everyday_pastes_keeps_its_words() {
    for source in ["To \"debunk\" the theory:\n\n1. **The *first* version:** \"Some – being's\" idea.\n2. **Nick's (2003):** The “post-human” one—really.\n\n---\n\n### 1. The Wall\nComputers &amp; more; **Landauer’s Principle**, 5 \\* 3.", "> #### Note\n> quoted *text* here\n>> deeper", "| A | B |\n|:-:|--:|\n| one two | **x** y |"] {
        assert!(check_words(source) >= 5, "{source}");
    }
}
#[test]
fn a_long_document_is_parsed_quickly() {
    let long = SCIENCE.repeat(40);
    let clock = std::time::Instant::now();
    rich(&long);
    assert!(clock.elapsed().as_millis() < 1500, "{:?}", clock.elapsed());
}
