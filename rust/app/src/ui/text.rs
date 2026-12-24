//! Text: DirectWrite chooses fonts, shapes and measures; the letters are drawn from a small cache by the canvas.
use super::canvas::{Canvas, Color, R};
use std::{cell::{Cell, RefCell}, collections::HashMap, ffi::c_void, ops::Range, rc::Rc};
use windows::{core::*, Win32::{Foundation::RECT, Graphics::DirectWrite::*, UI::WindowsAndMessaging::*}};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    Ui,
    /// Symbols such as play and pause.
    Icon,
    Mono,
    Math,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Font {
    /// Size in quarter units, so fonts can be compared and hashed.
    quarters: u16,
    pub weight: u16,
    pub family: Family,
    pub italic: bool,
}
impl Font {
    pub const fn ui(size: u16) -> Font {
        Font { quarters: size * 4, weight: 400, family: Family::Ui, italic: false }
    }
    pub fn sized(size: f32) -> Font {
        Font { quarters: (size * 4.0).round() as u16, ..Font::ui(0) }
    }
    pub const fn icon(size: u16) -> Font {
        Font { quarters: size * 4, weight: 400, family: Family::Icon, italic: false }
    }
    pub const fn bold(self) -> Font {
        Font { weight: 600, ..self }
    }
    pub const fn with(self, family: Family) -> Font {
        Font { family, ..self }
    }
    pub const fn slanted(self) -> Font {
        Font { italic: true, ..self }
    }
    pub fn size(&self) -> f32 {
        f32::from(self.quarters) / 4.0
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Flow {
    /// One line that ends in "…" when it does not fit.
    Line,
    Wrap,
}

/// The coverage of one rasterised letter.
pub(super) struct Glyph {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    /// One value per pixel, or three when `colored` (sub-pixels of a flat screen).
    pub cover: Box<[u8]>,
    pub colored: bool,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphKey {
    face: usize,
    size: u32,
    glyph: u16,
    /// Quarter of a pixel the letter is shifted to the right.
    shift: u8,
    colored: bool,
}
type Table = Rc<[[u16; 256]; 3]>;

/// Fonts, measured labels and rasterised letters shared by all windows.
type LabelKey = (String, Font, u32, Flow);
pub struct Fonts {
    factory: IDWriteFactory2,
    params: IDWriteRenderingParams,
    names: [HSTRING; 4],
    formats: RefCell<HashMap<(Font, Flow), IDWriteTextFormat>>,
    /// Layouts of short texts by text, font, width and flow, with the drawing that used them last.
    labels: RefCell<HashMap<LabelKey, (Rc<Layout>, u32)>>,
    glyphs: RefCell<HashMap<GlyphKey, Rc<Glyph>>>,
    faces: RefCell<HashMap<usize, (IDWriteFontFace, bool)>>,
    tables: RefCell<HashMap<(u32, bool), Table>>,
    renderer: IDWriteTextRenderer,
    /// Whether letters may use the red, green and blue stripes of the screen for sharper edges.
    subpixels: Cell<bool>,
    frame: Cell<u32>,
}
impl Fonts {
    pub fn new() -> Result<Rc<Fonts>> {
        unsafe {
            let factory: IDWriteFactory2 = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED)?.cast()?;
            let mut fonts = None;
            factory.GetSystemFontCollection(&mut fonts, false)?;
            let fonts = fonts.ok_or_else(Error::empty)?;
            // The first installed name wins; Windows 10 lacks the newer ones.
            let first = |names: &[PCWSTR]| {
                let found = names.iter().find(|n| {
                    let (mut index, mut exists) = (0, false.into());
                    fonts.FindFamilyName(**n, &mut index, &mut exists).is_ok() && exists.as_bool()
                });
                HSTRING::from_wide((*found.unwrap_or(&names[names.len() - 1])).as_wide())
            };
            let names = [first(&[w!("Segoe UI Variable Text"), w!("Segoe UI")]), first(&[w!("Segoe Fluent Icons"), w!("Segoe MDL2 Assets")]), first(&[w!("Consolas"), w!("Cascadia Mono")]), first(&[w!("Cambria Math"), w!("Cambria"), w!("Segoe UI")])];
            let (mut smooth, mut kind) = (BOOL(0), 0u32);
            let _ = SystemParametersInfoW(SPI_GETFONTSMOOTHING, 0, Some(&mut smooth as *mut _ as *mut c_void), Default::default());
            let _ = SystemParametersInfoW(SPI_GETFONTSMOOTHINGTYPE, 0, Some(&mut kind as *mut _ as *mut c_void), Default::default());
            Ok(Rc::new(Fonts {
                params: factory.CreateRenderingParams()?,
                factory,
                names,
                formats: Default::default(),
                labels: Default::default(),
                glyphs: Default::default(),
                faces: Default::default(),
                tables: Default::default(),
                renderer: Renderer.into(),
                subpixels: Cell::new(smooth.as_bool() && kind == FE_FONTSMOOTHINGCLEARTYPE),
                frame: Cell::new(0),
            }))
        }
    }
    fn name(&self, family: Family) -> &HSTRING {
        &self.names[family as usize]
    }
    fn format(&self, font: Font, flow: Flow) -> IDWriteTextFormat {
        self.formats
            .borrow_mut()
            .entry((font, flow))
            .or_insert_with(|| unsafe {
                let style = if font.italic { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL };
                let format = self.factory.CreateTextFormat(self.name(font.family), None, DWRITE_FONT_WEIGHT(font.weight.into()), style, DWRITE_FONT_STRETCH_NORMAL, font.size(), w!("en-us")).expect("a system font");
                if flow == Flow::Line {
                    let _ = format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                    if let Ok(sign) = self.factory.CreateEllipsisTrimmingSign(&format) {
                        let _ = format.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &sign);
                    }
                }
                format
            })
            .clone()
    }
    pub fn layout(&self, text: &[u16], font: Font, width: f32, flow: Flow) -> Layout {
        let inner = unsafe { self.factory.CreateTextLayout(text, &self.format(font, flow), width.max(1.0), 1e6) }.expect("a text layout");
        Layout { inner, length: text.len() as u32 }
    }
    /// A layout for short interface text, kept while it is in use.
    pub fn label(&self, text: &str, font: Font, width: f32, flow: Flow) -> Rc<Layout> {
        let mut labels = self.labels.borrow_mut();
        let key = (text.to_owned(), font, (width.min(1e5) * 4.0) as u32, flow);
        let entry = labels.entry(key).or_insert_with(|| (Rc::new(self.layout(&text.encode_utf16().collect::<Vec<_>>(), font, width.min(1e5), flow)), 0));
        entry.1 = self.frame.get();
        entry.0.clone()
    }
    pub fn width(&self, text: &str, font: Font) -> f32 {
        self.label(text, font, 1e5, Flow::Line).size().0
    }
    /// Forgets labels that were not drawn for a while. Called once per drawn picture.
    pub fn tick(&self) {
        let now = self.frame.get().wrapping_add(1);
        self.frame.set(now);
        if now.is_multiple_of(64) {
            self.labels.borrow_mut().retain(|_, l| now.wrapping_sub(l.1) < 64);
            if self.glyphs.borrow().len() > 6000 {
                self.forget_glyphs();
            }
        }
    }
    /// Frees everything that can be made again, for example while no window is visible.
    pub fn trim(&self) {
        self.labels.borrow_mut().clear();
        self.forget_glyphs();
    }
    fn forget_glyphs(&self) {
        self.glyphs.borrow_mut().clear();
        self.faces.borrow_mut().clear();
        self.tables.borrow_mut().clear();
    }

    /// Converts coverage to opacity the way Windows does, which makes thin strokes readable on any background.
    fn table(&self, color: Color, colored: bool) -> Table {
        let mut tables = self.tables.borrow_mut();
        if tables.len() > 64 {
            tables.clear();
        }
        let key = color.rgb << 8 | (color.alpha * 255.0) as u32;
        tables
            .entry((key, colored))
            .or_insert_with(|| unsafe {
                // Correction factors for gamma 1.8, the Windows default (from Microsoft's DirectWrite sample code).
                const RATIOS: [f32; 4] = [0.1469 / 4.0, -0.8911 / 4.0, 1.4644 / 4.0, -0.3234 / 4.0];
                let [r, g, b] = color.channels().map(|c| f32::from(c) / 255.0);
                let gray = self.params.cast::<IDWriteRenderingParams1>().map_or(1.0, |p| p.GetGrayscaleEnhancedContrast());
                let contrast = if colored { self.params.GetEnhancedContrast() } else { gray } * (3.0 - 4.0 * (0.30 * r + 0.59 * g + 0.11 * b)).clamp(0.0, 1.0);
                let brightness = 0.25 * r + 0.5 * g + 0.25 * b;
                Rc::new([r, g, b].map(|channel| {
                    let f = if colored { channel } else { brightness };
                    std::array::from_fn(|c| {
                        let a = c as f32 / 255.0;
                        let a = a * (contrast + 1.0) / (a * contrast + 1.0);
                        let a = a + a * (1.0 - a) * ((RATIOS[0] * f + RATIOS[1]) * a + RATIOS[2] * f + RATIOS[3]);
                        (a.clamp(0.0, 1.0) * color.alpha * 256.0).round() as u16
                    })
                }))
            })
            .clone()
    }
    fn glyph(&self, face: &IDWriteFontFace, size: f32, glyph: u16, shift: u8, colored: bool) -> Option<Rc<Glyph>> {
        let address = face.as_raw() as usize;
        let key = GlyphKey { face: address, size: size.to_bits(), glyph, shift, colored };
        if let Some(g) = self.glyphs.borrow().get(&key) {
            return Some(g.clone());
        }
        // Holding the font keeps its address from being reused for another one.
        self.faces.borrow_mut().entry(address).or_insert_with(|| (face.clone(), false));
        let (advance, offset) = (0f32, DWRITE_GLYPH_OFFSET::default());
        let run = DWRITE_GLYPH_RUN { fontFace: std::mem::ManuallyDrop::new(Some(face.clone())), fontEmSize: size, glyphCount: 1, glyphIndices: &glyph, glyphAdvances: &advance, glyphOffsets: &offset, ..Default::default() };
        let (mode, texture) = if colored { (DWRITE_TEXT_ANTIALIAS_MODE_CLEARTYPE, DWRITE_TEXTURE_CLEARTYPE_3x1) } else { (DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE, DWRITE_TEXTURE_ALIASED_1x1) };
        let made = unsafe {
            let made = self.factory.CreateGlyphRunAnalysis(&run, None, DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC, DWRITE_MEASURING_MODE_NATURAL, DWRITE_GRID_FIT_MODE_DEFAULT, mode, f32::from(shift) / 4.0, 0.0).and_then(|analysis| {
                let b: RECT = analysis.GetAlphaTextureBounds(texture)?;
                let (width, height) = ((b.right - b.left).max(0) as u32, (b.bottom - b.top).max(0) as u32);
                let mut cover = vec![0u8; (width * height) as usize * if colored { 3 } else { 1 }];
                if !cover.is_empty() {
                    analysis.CreateAlphaTexture(texture, &b, &mut cover)?;
                }
                Ok(Rc::new(Glyph { left: b.left, top: b.top, width, height, cover: cover.into(), colored }))
            });
            std::mem::drop(std::mem::ManuallyDrop::into_inner(run.fontFace));
            made.ok()?
        };
        self.glyphs.borrow_mut().insert(key, made.clone());
        Some(made)
    }
    fn has_colors(&self, face: &IDWriteFontFace) -> bool {
        let address = face.as_raw() as usize;
        if let Some(f) = self.faces.borrow().get(&address) {
            if f.1 {
                return true;
            }
        }
        let colored = unsafe { face.cast::<IDWriteFontFace2>().is_ok_and(|f| f.IsColorFont().as_bool()) };
        if colored {
            self.faces.borrow_mut().insert(address, (face.clone(), true));
        }
        colored
    }
}

/// Text arranged into lines. Positions are UTF-16 units; distances are display-independent units.
pub struct Layout {
    inner: IDWriteTextLayout,
    length: u32,
}
fn range(r: &Range<u32>) -> DWRITE_TEXT_RANGE {
    DWRITE_TEXT_RANGE { startPosition: r.start, length: r.end.saturating_sub(r.start) }
}
impl Layout {
    /// Width and height of the text itself.
    pub fn size(&self) -> (f32, f32) {
        let mut m = DWRITE_TEXT_METRICS::default();
        let _ = unsafe { self.inner.GetMetrics(&mut m) };
        (m.widthIncludingTrailingWhitespace, m.height)
    }
    pub fn length(&self) -> u32 {
        self.length
    }
    pub fn set_font(&self, fonts: &Fonts, r: &Range<u32>, font: Font) {
        unsafe {
            let _ = self.inner.SetFontWeight(DWRITE_FONT_WEIGHT(font.weight.into()), range(r));
            let _ = self.inner.SetFontStyle(if font.italic { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL }, range(r));
            let _ = self.inner.SetFontSize(font.size(), range(r));
            let _ = self.inner.SetFontFamilyName(fonts.name(font.family), range(r));
        }
    }
    pub fn set_color(&self, r: &Range<u32>, color: Color) {
        let ink: IUnknown = Ink(color.rgb).into();
        let _ = unsafe { self.inner.SetDrawingEffect(&ink, range(r)) };
    }
    /// Aligns every line: 0 left, 0.5 in the middle, 1 right.
    pub fn align(&self, part: f32) {
        let how = if part == 0.0 { DWRITE_TEXT_ALIGNMENT_LEADING } else if part < 1.0 { DWRITE_TEXT_ALIGNMENT_CENTER } else { DWRITE_TEXT_ALIGNMENT_TRAILING };
        let _ = unsafe { self.inner.SetTextAlignment(how) };
    }
    pub fn underline(&self, r: &Range<u32>) {
        let _ = unsafe { self.inner.SetUnderline(true, range(r)) };
    }
    pub fn strike(&self, r: &Range<u32>) {
        let _ = unsafe { self.inner.SetStrikethrough(true, range(r)) };
    }
    /// Reserves room inside the text for something drawn separately, such as a formula.
    pub fn reserve(&self, r: &Range<u32>, number: usize, width: f32, height: f32, baseline: f32) {
        let gap: IDWriteInlineObject = Gap { number, width, height, baseline }.into();
        let _ = unsafe { self.inner.SetInlineObject(&gap, range(r)) };
    }
    /// The text position nearest to a point.
    pub fn at(&self, x: f32, y: f32) -> u32 {
        let (mut trailing, mut inside, mut m) = (false.into(), false.into(), DWRITE_HIT_TEST_METRICS::default());
        let _ = unsafe { self.inner.HitTestPoint(x, y, &mut trailing, &mut inside, &mut m) };
        (m.textPosition + if trailing.as_bool() { m.length } else { 0 }).min(self.length)
    }
    /// Whether a point lies on a letter.
    pub fn covers(&self, x: f32, y: f32) -> bool {
        let (mut trailing, mut inside, mut m) = (false.into(), false.into(), DWRITE_HIT_TEST_METRICS::default());
        unsafe { self.inner.HitTestPoint(x, y, &mut trailing, &mut inside, &mut m).is_ok() && inside.as_bool() }
    }
    /// Left edge, top and height of the caret before a position.
    pub fn caret(&self, position: u32) -> (f32, f32, f32) {
        let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
        let _ = unsafe { self.inner.HitTestTextPosition(position, false, &mut x, &mut y, &mut m) };
        (x, m.top, m.height)
    }
    /// The areas covered by a range, one per line.
    pub fn areas(&self, r: &Range<u32>) -> Vec<R> {
        let mut found = vec![DWRITE_HIT_TEST_METRICS::default(); 8];
        let mut count = 0;
        unsafe {
            if self.inner.HitTestTextRange(r.start, r.end.saturating_sub(r.start), 0.0, 0.0, Some(&mut found), &mut count).is_err() && count as usize > found.len() {
                found.resize(count as usize, Default::default());
                let _ = self.inner.HitTestTextRange(r.start, r.end.saturating_sub(r.start), 0.0, 0.0, Some(&mut found), &mut count);
            }
        }
        found.iter().take(count as usize).map(|m| R::new(m.left, m.top, m.width, m.height)).collect()
    }
    pub fn line_count(&self) -> u32 {
        let mut m = DWRITE_TEXT_METRICS::default();
        let _ = unsafe { self.inner.GetMetrics(&mut m) };
        m.lineCount
    }
    /// Distance from the top to the baseline of the first line.
    pub fn baseline(&self) -> f32 {
        let (mut m, mut count) = ([DWRITE_LINE_METRICS::default(); 1], 0);
        let _ = unsafe { self.inner.GetLineMetrics(Some(&mut m), &mut count) };
        m[0].baseline
    }
}

#[interface("9f1c2a52-6d0e-4c1b-a1f5-5f3f2f4b7a10")]
unsafe trait IInk: IUnknown {
    fn rgb(&self) -> u32;
}
#[implement(IInk)]
struct Ink(u32);
impl IInk_Impl for Ink_Impl {
    unsafe fn rgb(&self) -> u32 {
        self.0
    }
}
#[interface("9f1c2a52-6d0e-4c1b-a1f5-5f3f2f4b7a11")]
unsafe trait IGap: IUnknown {
    fn number(&self) -> usize;
}
#[implement(IDWriteInlineObject, IGap)]
struct Gap {
    number: usize,
    width: f32,
    height: f32,
    baseline: f32,
}
impl IGap_Impl for Gap_Impl {
    unsafe fn number(&self) -> usize {
        self.number
    }
}
impl IDWriteInlineObject_Impl for Gap_Impl {
    fn Draw(&self, _: *const c_void, _: Ref<IDWriteTextRenderer>, _: f32, _: f32, _: BOOL, _: BOOL, _: Ref<IUnknown>) -> Result<()> { Ok(()) }
    fn GetMetrics(&self) -> Result<DWRITE_INLINE_OBJECT_METRICS> { Ok(DWRITE_INLINE_OBJECT_METRICS { width: self.width, height: self.height, baseline: self.baseline, supportsSideways: false.into() }) }
    fn GetOverhangMetrics(&self) -> Result<DWRITE_OVERHANG_METRICS> { Ok(Default::default()) }
    fn GetBreakConditions(&self, before: *mut DWRITE_BREAK_CONDITION, after: *mut DWRITE_BREAK_CONDITION) -> Result<()> {
        unsafe { (*before, *after) = (DWRITE_BREAK_CONDITION_NEUTRAL, DWRITE_BREAK_CONDITION_NEUTRAL) };
        Ok(())
    }
}

/// What the renderer needs while DirectWrite walks through a layout.
struct Job<'a, 'b> {
    canvas: &'a mut Canvas<'b>,
    fonts: &'a Fonts,
    color: Color,
    /// Use only this colour, ignoring colours set on parts of the text.
    single: bool,
    gaps: Vec<(usize, f32, f32)>,
}
#[implement(IDWriteTextRenderer)]
struct Renderer;
impl IDWritePixelSnapping_Impl for Renderer_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const c_void) -> Result<BOOL> { Ok(true.into()) }
    fn GetCurrentTransform(&self, _: *const c_void, m: *mut DWRITE_MATRIX) -> Result<()> {
        unsafe { *m = DWRITE_MATRIX { m11: 1.0, m22: 1.0, ..Default::default() } };
        Ok(())
    }
    fn GetPixelsPerDip(&self, _: *const c_void) -> Result<f32> { Ok(1.0) }
}
/// The job behind the pointer DirectWrite hands back. Only valid during `Canvas::draw`, which owns the job.
#[allow(clippy::mut_from_ref)]
unsafe fn job<'a>(context: *const c_void) -> &'a mut Job<'a, 'a> {
    &mut *(context as *mut Job)
}
fn ink(job: &Job, effect: Ref<IUnknown>) -> Color {
    match effect.as_ref().filter(|_| !job.single).and_then(|e| e.cast::<IInk>().ok()) {
        Some(i) => Color { rgb: unsafe { i.rgb() }, ..job.color },
        None => job.color,
    }
}
impl IDWriteTextRenderer_Impl for Renderer_Impl {
    fn DrawGlyphRun(&self, context: *const c_void, x: f32, y: f32, mode: DWRITE_MEASURING_MODE, run: *const DWRITE_GLYPH_RUN, about: *const DWRITE_GLYPH_RUN_DESCRIPTION, effect: Ref<IUnknown>) -> Result<()> {
        unsafe {
            let job = job(context);
            let color = ink(job, effect);
            let Some(face) = &*(*run).fontFace else { return Ok(()) };
            if job.fonts.has_colors(face) && !job.single {
                if let Ok(layers) = job.fonts.factory.TranslateColorGlyphRun(x, y, run, Some(about), mode, None, 0) {
                    while layers.MoveNext()?.as_bool() {
                        let layer = &*layers.GetCurrentRun()?;
                        let c = layer.runColor;
                        let byte = |v: f32| (v * 255.0).round() as u32;
                        let own = Color { rgb: byte(c.r) << 16 | byte(c.g) << 8 | byte(c.b), alpha: c.a * color.alpha };
                        draw_run(job, layer.baselineOriginX, layer.baselineOriginY, &layer.glyphRun, if layer.paletteIndex == 0xFFFF { color } else { own });
                    }
                    return Ok(());
                }
            }
            draw_run(job, x, y, &*run, color);
        }
        Ok(())
    }
    fn DrawUnderline(&self, context: *const c_void, x: f32, y: f32, line: *const DWRITE_UNDERLINE, effect: Ref<IUnknown>) -> Result<()> {
        unsafe {
            let (job, line) = (job(context), &*line);
            let color = ink(job, effect);
            job.canvas.fill(&R::new(x, y + line.offset, line.width, line.thickness.max(1.0 / job.canvas.scale)), color);
        }
        Ok(())
    }
    fn DrawStrikethrough(&self, context: *const c_void, x: f32, y: f32, line: *const DWRITE_STRIKETHROUGH, effect: Ref<IUnknown>) -> Result<()> {
        unsafe {
            let (job, line) = (job(context), &*line);
            let color = ink(job, effect);
            job.canvas.fill(&R::new(x, y + line.offset, line.width, line.thickness.max(1.0 / job.canvas.scale)), color);
        }
        Ok(())
    }
    fn DrawInlineObject(&self, context: *const c_void, x: f32, y: f32, object: Ref<IDWriteInlineObject>, sideways: BOOL, backwards: BOOL, _: Ref<IUnknown>) -> Result<()> {
        let object = object.ok()?;
        unsafe {
            match object.cast::<IGap>() {
                Ok(gap) => job(context).gaps.push((gap.number(), x, y)),
                Err(_) => {
                    // The sign for shortened text draws itself.
                    let renderer = job(context).fonts.renderer.clone();
                    object.Draw(Some(context), &renderer, x, y, sideways.as_bool(), backwards.as_bool(), None)?;
                }
            }
        }
        Ok(())
    }
}
unsafe fn draw_run(job: &mut Job, x: f32, y: f32, run: &DWRITE_GLYPH_RUN, color: Color) {
    let Some(face) = &*run.fontFace else { return };
    let count = run.glyphCount as usize;
    if count == 0 || run.glyphIndices.is_null() {
        return;
    }
    let scale = job.canvas.scale;
    let glyphs = std::slice::from_raw_parts(run.glyphIndices, count);
    let advances = (!run.glyphAdvances.is_null()).then(|| std::slice::from_raw_parts(run.glyphAdvances, count));
    let offsets = (!run.glyphOffsets.is_null()).then(|| std::slice::from_raw_parts(run.glyphOffsets, count));
    let backwards = run.bidiLevel % 2 == 1;
    let size = run.fontEmSize * scale;
    let colored = job.fonts.subpixels.get() && scale < 1.9;
    let table = job.fonts.table(color, colored);
    let mut pen = x;
    for (i, &index) in glyphs.iter().enumerate() {
        let advance = advances.map_or(0.0, |a| a[i]);
        if backwards {
            pen -= advance;
        }
        let offset = offsets.map_or((0.0, 0.0), |o| (o[i].advanceOffset, o[i].ascenderOffset));
        let left = (pen + if backwards { -offset.0 } else { offset.0 }) * scale;
        let quarter = (left * 4.0).round() as i32;
        if let Some(g) = job.fonts.glyph(face, size, index, quarter.rem_euclid(4) as u8, colored) {
            job.canvas.glyph(&g, quarter.div_euclid(4), ((y - offset.1) * scale).round() as i32, color.channels(), &table);
        }
        if !backwards {
            pen += advance;
        }
    }
}

impl Canvas<'_> {
    /// Draws a layout with its top left corner at a point. Returns the places reserved for other content.
    pub fn draw(&mut self, fonts: &Fonts, layout: &Layout, x: f32, y: f32, color: Color, single: bool) -> Vec<(usize, f32, f32)> {
        let mut job = Job { canvas: self, fonts, color, single, gaps: Vec::new() };
        let _ = unsafe { layout.inner.Draw(Some(&mut job as *mut _ as *const c_void), &fonts.renderer, x, y) };
        job.gaps
    }
    /// Draws a short text in one line, vertically centred. `align` is 0 for left, 0.5 for the middle and 1 for right.
    pub fn text(&mut self, fonts: &Fonts, text: &str, font: Font, area: &R, align: f32, color: Color) -> f32 {
        if text.is_empty() || !self.shows(area) {
            return 0.0;
        }
        let layout = fonts.label(text, font, area.w, Flow::Line);
        let (w, h) = layout.size();
        self.draw(fonts, &layout, area.x + (area.w - w).max(0.0) * align, area.y + (area.h - h) / 2.0, color, false);
        w.min(area.w)
    }
    /// Draws wrapped text and returns its height.
    pub fn paragraph(&mut self, fonts: &Fonts, text: &str, font: Font, area: &R, color: Color) -> f32 {
        let layout = fonts.label(text, font, area.w, Flow::Wrap);
        if self.shows(area) {
            self.draw(fonts, &layout, area.x, area.y, color, false);
        }
        layout.size().1
    }
}
