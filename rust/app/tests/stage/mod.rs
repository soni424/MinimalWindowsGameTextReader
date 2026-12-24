//! Runs the interface without a window: draws it into memory and works it like a person with a mouse and keyboard.
#![allow(dead_code)]
use gtr::{app::App, audio::Output, ui::{canvas::{Canvas, R}, text::Fonts, *}, views::{compact_window, main_window, Caption, Frame, COMPACT_SIZE}, voice::VoiceInfo};
use std::{path::PathBuf, rc::Rc};

pub struct Stage {
    pub app: App,
    pub memory: Memory,
    pub fonts: Rc<Fonts>,
    pub width: usize,
    pub height: usize,
    pub scale: f32,
    pub dark: bool,
    pub theme: Option<Theme>,
    pub compact: bool,
    pub pixels: Vec<u32>,
    pub nodes: Vec<Node>,
    pub caption: Option<Caption>,
    pub mouse: Option<(f32, f32)>,
    folder: PathBuf,
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

pub fn voices() -> Vec<VoiceInfo> {
    [("sapi:zira", "Microsoft Zira Desktop - English (United States)", "en-US"), ("winrt:david", "Microsoft David", "en-US"), ("sapi:ava", "Microsoft Ava (Natural HD) - English (United States)", "en-US"), ("sapi:aria", "Microsoft Aria (Natural) - English (United States)", "en-US")]
        .map(|(id, name, language)| VoiceInfo { id: id.into(), name: name.into(), language: language.into() })
        .into()
}

impl Stage {
    pub fn new(name: &str) -> Stage {
        let folder = std::env::temp_dir().join(format!("gtr-stage-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut app = App::new(folder.join("config.json"), &[], Output::Nowhere, true, |_| {}, |_| {});
        app.voices_found(voices());
        Stage { app, memory: Memory::default(), fonts: Fonts::new().unwrap(), width: 1100, height: 700, scale: 1.0, dark: true, theme: None, compact: false, pixels: Vec::new(), nodes: Vec::new(), caption: None, mouse: None, folder }
    }
    pub fn folder(&self) -> &PathBuf {
        &self.folder
    }
    /// The size is given in display-independent units.
    pub fn size(&mut self, width: f32, height: f32, scale: f32) -> &mut Self {
        (self.width, self.height, self.scale) = ((width * scale) as usize, (height * scale) as usize, scale);
        self
    }
    /// Draws until nothing asks for another drawing.
    pub fn send(&mut self, input: Input) {
        let mut input = Input { mouse: input.mouse.or(self.mouse), ..input };
        for round in 0.. {
            assert!(round < 12, "the interface keeps asking to be drawn again");
            if self.compact {
                (self.width, self.height) = ((COMPACT_SIZE.0 * self.scale) as usize, (COMPACT_SIZE.1 * self.scale) as usize);
            }
            self.pixels.resize(self.width * self.height, 0);
            let canvas = Canvas::new(&mut self.pixels, self.width, self.height, self.scale);
            let theme = self.theme.unwrap_or(if self.dark { DARK } else { LIGHT });
            let mut ui = Ui::new(canvas, self.fonts.clone(), theme, input.clone(), &mut self.memory, false);
            let caption = if self.compact {
                compact_window(&mut self.app, &mut ui);
                None
            } else {
                main_window(&mut self.app, &mut ui, &Frame { maximized: false, active: true, over_maximize: false })
            };
            self.caption = caption.or(self.caption);
            let done = ui.finish();
            self.nodes = done.nodes;
            if !done.again {
                return;
            }
            input.settle();
        }
    }
    pub fn draw(&mut self) {
        self.send(Input::default());
    }
    pub fn find(&self, name: &str) -> Option<&Node> {
        self.nodes.iter().rev().find(|n| (n.focusable || n.role == Role::Button) && n.name == name)
    }
    pub fn node(&self, name: &str) -> Node {
        self.find(name).cloned().unwrap_or_else(|| panic!("no control named {name:?} among {:?}", self.nodes.iter().filter(|n| n.focusable).map(|n| &n.name).collect::<Vec<_>>()))
    }
    pub fn shows(&self, text: &str) -> bool {
        self.nodes.iter().any(|n| n.name.contains(text) || n.value.as_ref().is_some_and(|v| v.contains(text)))
    }
    pub fn click(&mut self, name: &str) {
        self.draw();
        let area = self.node(name).area;
        self.click_at(area.x + area.w / 2.0, area.y + area.h / 2.0);
    }
    pub fn click_at(&mut self, x: f32, y: f32) {
        self.mouse = Some((x, y));
        self.send(Input::default());
        self.send(Input { down: true, pressed: true, clicks: 1, ..Input::default() });
        self.send(Input { released: true, ..Input::default() });
    }
    pub fn key(&mut self, code: u16) {
        self.send(Input { keys: vec![code], ..Input::default() });
    }
    pub fn ctrl(&mut self, code: u16) {
        self.send(Input { keys: vec![code], ctrl: true, ..Input::default() });
    }
    pub fn write(&mut self, text: &str) {
        self.send(Input { typed: text.into(), ..Input::default() });
    }
    pub fn window(&self) -> R {
        R::new(0.0, 0.0, self.width as f32 / self.scale, self.height as f32 / self.scale)
    }
    /// Keeps the drawing as a picture when `GTR_PICTURES` names a folder.
    pub fn picture(&mut self, name: &str) {
        if let Ok(folder) = std::env::var("GTR_PICTURES") {
            self.draw();
            std::fs::create_dir_all(&folder).unwrap();
            gtr::image::save(&PathBuf::from(folder).join(format!("{name}.png")), &self.pixels, self.width, self.height).unwrap();
        }
    }
}
