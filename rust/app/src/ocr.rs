//! Text recognition: the engine built into Windows, plus picture preparation for text it cannot read directly.
use gtr_core::{ocr_text::{join_rows, layout, merge, quality, Line, Quality, Word}, pixels::{Frame, Gray}};
use windows::{core::*, Globalization::Language, Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap}, Media::Ocr::OcrEngine, Storage::Streams::DataWriter};

pub struct Engine(OcrEngine);

#[derive(Clone, Debug, Default)]
pub struct Reading {
    pub text: String,
    pub lines: Vec<Line>,
    /// Which preparation gave the best text, for diagnostics.
    pub variant: &'static str,
    pub passes: usize,
    pub quality: Quality,
}

impl Engine {
    pub fn new() -> Result<Engine> {
        OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(h!("en-US"))?).or_else(|_| OcrEngine::TryCreateFromUserProfileLanguages()).map(Engine)
    }
    pub fn lines(&self, gray: &Gray) -> Result<Vec<Line>> {
        // Handing the pixels over directly takes a fifth of the time of going through an encoded picture.
        let writer = DataWriter::new()?;
        writer.WriteBytes(&gray.data)?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&writer.DetachBuffer()?, BitmapPixelFormat::Gray8, gray.width as i32, gray.height as i32)?;
        let result = self.0.RecognizeAsync(&bitmap)?.join()?;
        let mut lines = Vec::new();
        for line in result.Lines()? {
            let mut words = Vec::new();
            for word in line.Words()? {
                let r = word.BoundingRect()?;
                words.push(Word { text: word.Text()?.to_string_lossy(), rect: [r.X, r.Y, r.X + r.Width, r.Y + r.Height] });
            }
            lines.push(Line { words });
        }
        Ok(lines)
    }
    fn pass(&self, gray: &Gray, variant: &'static str, scale: f32) -> Result<Reading> {
        let mut lines = join_rows(self.lines(gray)?);
        lines.iter_mut().flat_map(|l| &mut l.words).for_each(|w| w.rect = w.rect.map(|v| v / scale));
        let text = layout(&lines);
        Ok(Reading { quality: quality(&text), text, lines, variant, passes: 1 })
    }
    /// Reads a picture. One pass is enough for clear text; `enhanced` adds passes only while the result is doubtful.
    /// `stop` is asked between passes, so newer work never waits for optional ones.
    pub fn recognize(&self, frame: &Frame, enhanced: bool, stop: impl Fn() -> bool) -> Result<Reading> {
        let luma = frame.luma();
        let plain = self.pass(&luma, "plain", 1.0)?;
        // Scenery behind the text, not the text itself, decides whether words may have been missed entirely.
        let scenery = luma.percentile(0.9) - luma.percentile(0.1);
        let sure = |r: &Reading| r.quality.ratio() >= 0.95 && r.quality.good >= 3.0;
        if !enhanced && !plain.text.is_empty() || sure(&plain) && scenery < 40 {
            return Ok(plain);
        }
        let dark = frame.darkest();
        let color = std::cell::LazyCell::new(|| frame.stroke_color(4, 40));
        #[allow(clippy::type_complexity)]
        let steps: [(&'static str, f32, &dyn Fn() -> Option<Gray>); 5] = [
            ("strokes", 1.0, &|| Some(dark.thin_bright(4).stretched())),
            ("color", 1.0, &|| color.map(|c| frame.near_color(c, 120))),
            ("white", 1.0, &|| Some(dark.clone().stretch(200, 250))),
            ("tight color", 1.0, &|| color.map(|c| frame.near_color(c, 60))),
            ("larger", 1.5, &|| (luma.width.max(luma.height) < 1600).then(|| luma.enlarged(1.5))),
        ];
        let mut found = vec![plain];
        for (variant, scale, prepare) in steps {
            // Two more passes that produce believable text settle it.
            let best = found.iter().max_by(|a, b| a.quality.score().total_cmp(&b.quality.score()));
            if stop() || found.len() >= 3 && best.is_some_and(sure) {
                break;
            }
            if let Some(picture) = prepare() {
                found.push(self.pass(&picture, variant, scale)?);
            }
        }
        let passes = found.len();
        // The first pass sees the picture as it is, so another one has to be clearly better.
        found.sort_by(|a, b| b.quality.score().total_cmp(&a.quality.score()));
        let plain = found.iter().position(|r| r.variant == "plain").expect("the first pass");
        if found[plain].quality.score() * 1.03 + 0.5 >= found[0].quality.score() {
            found.swap(0, plain);
        }
        let mut best = found.remove(0);
        for other in &found {
            merge(&mut best.lines, &other.lines);
        }
        best.text = layout(&best.lines);
        best.quality = quality(&best.text);
        best.passes = passes;
        Ok(best)
    }
}
