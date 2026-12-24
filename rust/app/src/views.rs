//! What the windows show. Each function draws a part and acts on what the owner does with it.
#![forbid(unsafe_code)]
use crate::{
    app::*,
    eyes::Watching,
    ui::{canvas::{Color, R}, id, key, text::{Flow, Font, Fonts}, widgets::*, Cursor, Item, Node, Role, Ui},
};
use gtr_core::{corrector::{Rule, Source, Strength}, geometry::friendly_device, settings::{AutoSpeed, Extraction, SpeechMode, Theme, ACTIONS}, speech_text::looks_like_markdown};

pub const TITLE_BAR: f32 = 46.0;
pub const CAPTION_BUTTON: f32 = 46.0;
const STATUS_BAR: f32 = 30.0;
const GAP: f32 = 12.0;
/// Below this width the side panel becomes a strip above the text.
const NARROW: f32 = 820.0;

/// What the owner did with the window itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caption {
    Minimize,
    Maximize,
    Close,
}
pub struct Frame {
    pub maximized: bool,
    pub active: bool,
    /// The maximise button is reported by Windows separately, because it offers window layouts.
    pub over_maximize: bool,
}

pub fn main_window(app: &mut App, ui: &mut Ui, frame: &Frame) -> Option<Caption> {
    let mut area = ui.size();
    let mut bar = area.take_top(TITLE_BAR, 0.0);
    let corner = bar.take_right(3.0 * CAPTION_BUTTON, 6.0);
    title_bar(app, ui, bar, frame);
    let status = area.take_bottom(STATUS_BAR, 0.0);
    let inner = area.pad(14.0, 0.0);
    match app.page {
        Page::Reader => reader(app, ui, inner),
        Page::Corrections => corrections(app, ui, inner),
        Page::Voice => voice_page(app, ui, inner),
        Page::Settings => settings_page(app, ui, inner),
    }
    status_bar(app, ui, status.pad(18.0, 0.0));
    dialogs(app, ui);
    toast(app, ui);
    shortcuts(app, ui);
    ui.always(|ui| caption_buttons(ui, corner, frame))
}

fn caption_buttons(ui: &mut Ui, mut bar: R, frame: &Frame) -> Option<Caption> {
    let theme = ui.theme;
    let mut result = None;
    // They reach into the corner, so the mouse cannot miss them.
    for (symbol, name, what) in [(icon::CLOSE_WINDOW, "Close", Caption::Close), (if frame.maximized { icon::RESTORE } else { icon::MAXIMIZE }, "Maximize", Caption::Maximize), (icon::MINIMIZE, "Minimize", Caption::Minimize)] {
        let place = bar.take_right(CAPTION_BUTTON, 0.0);
        let own = id(("caption", name));
        let keep = ui.memory.focus;
        let t = ui.touch(own, &place, true, Cursor::Arrow);
        if ui.memory.focus == Some(own) {
            ui.memory.focus = keep;
        }
        let over = t.over || what == Caption::Maximize && frame.over_maximize;
        let red = what == Caption::Close && over;
        if over {
            ui.canvas.fill(&place, if red { Color::new(0xC42B1C) } else { theme.text.fade(0.08) });
        }
        ui.icon(symbol, 10, &place, if red { Color::new(0xFFFFFF) } else if frame.active { theme.text } else { theme.muted });
        ui.describe(Node { id: own, role: Role::Button, name: name.into(), value: None, area: place, enabled: true, focusable: false, on: None, number: None });
        if t.clicked {
            result = Some(what);
        }
    }
    result
}
fn title_bar(app: &mut App, ui: &mut Ui, mut bar: R, frame: &Frame) {
    let theme = ui.theme;
    let wide = ui.size().w;
    let mut tool = |ui: &mut Ui, symbol, name: &str| {
        let place = bar.take_right(34.0, 4.0).center(34.0, 32.0);
        Button::symbol(symbol, name).show(ui, name, &place)
    };
    if tool(ui, if theme.dark { icon::SUN } else { icon::MOON }, if theme.dark { "Switch to light appearance" } else { "Switch to dark appearance" }) {
        app.settings.theme = if theme.dark { Theme::Light } else { Theme::Dark };
        app.effects.push(Effect::ApplyTheme);
        app.changed();
    }
    if tool(ui, icon::COMPACT, "Small player on top of the game") {
        app.effects.push(Effect::SetCompact(true));
    }
    bar.take_left(14.0, 0.0);
    let logo = bar.take_left(20.0, 9.0).center(20.0, 20.0);
    draw_logo(ui, &logo);
    if wide >= 960.0 {
        let w = ui.fonts.width("Game Text Reader", STRONG);
        let name = bar.take_left(w, 18.0);
        ui.label("Game Text Reader", STRONG, &name, 0.0, if frame.active { theme.text } else { theme.muted });
    }
    let names = [("Reader", icon::TEXT), ("Corrections", icon::SPELL), ("Voice & shortcuts", icon::SOUND), ("Settings", icon::SETTINGS)];
    let labels = wide >= 760.0;
    for (page, (name, symbol)) in Page::ALL.into_iter().zip(names) {
        let own = id(("page", name));
        let w = if labels { ui.fonts.width(name, STRONG) + 48.0 } else { 42.0 };
        let place = bar.take_left(w, 2.0).center(w, 32.0);
        let t = ui.touch(own, &place, true, Cursor::Hand);
        let chosen = app.page == page;
        if chosen || t.over {
            ui.canvas.round(&place, RADIUS, theme.text.fade(if chosen { 0.10 } else { 0.05 }));
        }
        let ink = if chosen || t.over { theme.text } else { theme.muted };
        let mut inner = place.pad(if labels { 12.0 } else { 0.0 }, 0.0);
        let symbol_place = if labels { inner.take_left(16.0, 8.0) } else { inner };
        ui.icon(symbol, 15, &symbol_place, ink);
        if labels {
            let fonts = ui.fonts.clone();
            ui.canvas.text(&fonts, name, if chosen { STRONG } else { BODY }, &inner, 0.0, ink);
        } else {
            ui.tip(own, &place, name);
        }
        if ui.shows_focus(t.focused) {
            ui.focus_ring(&place, RADIUS);
        }
        ui.describe(Node { id: own, role: Role::Tab, name: name.into(), value: None, area: place, enabled: true, focusable: true, on: Some(chosen), number: None });
        if t.clicked {
            app.page = page;
            app.recording = None;
            ui.again = true;
        }
    }
}
/// The mark of the app: a speech bubble with two lines of text.
pub fn draw_logo(ui: &mut Ui, r: &R) {
    let (w, h) = (r.w, r.h);
    ui.canvas.round(r, w * 0.24, Color::new(0x2563EB));
    let bubble = R::new(r.x + w * 0.2, r.y + h * 0.24, w * 0.6, h * 0.44);
    let white = Color::new(0xFFFFFF);
    ui.canvas.round(&bubble, w * 0.13, white);
    ui.canvas.line((r.x + w * 0.35, r.y + h * 0.62), (r.x + w * 0.33, r.y + h * 0.78), w * 0.09, white);
    for (i, part) in [0.36, 0.26].iter().enumerate() {
        let y = r.y + h * (0.39 + 0.13 * i as f32);
        ui.canvas.line((r.x + w * 0.32, y), (r.x + w * (0.32 + part), y), w * 0.055, Color::new(0x0F172A));
    }
}

fn mood_color(ui: &Ui, activity: Activity) -> Color {
    let t = ui.theme;
    match activity {
        Activity::Reading => t.good,
        Activity::Capturing | Activity::Preparing | Activity::Watching => t.accent.mix(t.text, 0.15),
        Activity::Paused | Activity::AwaitingGame => t.warn,
        Activity::Idle => t.muted,
    }
}
fn activity_name(activity: Activity) -> &'static str {
    match activity {
        Activity::Idle => "Idle",
        Activity::Capturing => "Recognising text",
        Activity::Preparing => "Preparing the voice",
        Activity::Reading => "Reading",
        Activity::Paused => "Paused",
        Activity::Watching => "Waiting for new dialogue",
        Activity::AwaitingGame => "Waiting for the game",
    }
}
fn status_bar(app: &App, ui: &mut Ui, mut area: R) {
    let (theme, activity) = (ui.theme, app.activity());
    let color = mood_color(ui, activity);
    let dot = area.take_left(8.0, 8.0);
    ui.canvas.circle(dot.x + 4.0, dot.y + dot.h / 2.0, 4.0, color);
    let name = activity_name(activity);
    let place = area.take_left(ui.fonts.width(name, SMALL.bold()), 14.0);
    ui.label(name, SMALL.bold(), &place, 0.0, theme.text);
    let hints: Vec<String> = [0usize, 1].iter().filter(|i| !app.settings.hotkeys[**i].is_empty()).map(|&i| format!("{} {}", app.settings.hotkeys[i], ["box", "snippet"][i])).collect();
    let broken = app.hotkey_problems.iter().any(|p| !p.is_empty());
    let hint = if broken { "A shortcut needs attention".to_string() } else { hints.join("   ") };
    if area.w > 420.0 {
        let right = area.take_right(ui.fonts.width(&hint, SMALL), 16.0);
        ui.label(&hint, SMALL, &right, 1.0, if broken { theme.warn } else { theme.muted });
    }
    let (text, mood) = &app.message;
    if text != name && !text.is_empty() {
        let color = match mood { Mood::Problem => theme.bad, Mood::Good => theme.good, Mood::Calm => theme.muted };
        if *mood == Mood::Problem {
            let mark = area.take_left(14.0, 6.0);
            ui.icon(icon::WARNING, 13, &mark, color);
        }
        ui.label(text, SMALL, &area, 0.0, color);
        ui.describe(Node { id: id("status"), role: Role::Status, name: text.clone(), value: None, area, enabled: true, focusable: false, on: None, number: None });
    }
}

// ---- Reader ----

fn reader(app: &mut App, ui: &mut Ui, mut area: R) {
    if area.w + 28.0 >= NARROW {
        let side = area.take_left(284.0, GAP);
        ui.scroll_area("side", &side, |ui, place| side_panel(app, ui, place) - place.y);
    } else {
        let strip = area.take_top(54.0, 10.0);
        side_strip(app, ui, strip);
    }
    text_card(app, ui, area);
}

fn box_line(app: &App) -> (String, bool) {
    match (&app.settings.profile().area, app.area()) {
        (Some(a), Ok(r)) => (format!("{} × {} px{}", r.width(), r.height(), a.anchor.as_ref().map_or(String::new(), |m| format!("  ·  {}", friendly_device(&m.device)))), true),
        (None, _) => ("No box set yet".into(), false),
        (_, Err(problem)) => (problem, false),
    }
}
fn profile_menu(app: &mut App, ui: &mut Ui, place: &R) {
    let own = id("profile menu");
    if Button::symbol(icon::MORE, "Profile actions").show(ui, "profile more", place) {
        let game = app.game.clone().unwrap_or_default();
        let linked = app.settings.profile().game.clone();
        ui.open_menu(own, *place, vec![
            Item::new("New profile…").icon(icon::ADD),
            Item::new("Rename…").icon(icon::EDIT),
            Item::new("Delete").icon(icon::DELETE).when(app.settings.profiles.len() > 1),
            match &linked {
                Some(g) => Item::new(format!("Unlink from {g}")).icon(icon::GAME).divided(),
                None if game.is_empty() => Item::new("Link to a game (open it first)").icon(icon::GAME).when(false).divided(),
                None => Item::new(format!("Link to {game}")).icon(icon::GAME).divided(),
            },
        ], false);
    }
    match ui.picked(own) {
        Some(0) => { app.dialog = Some(Dialog::Name { rename: false, text: String::new(), problem: String::new() }); ui.focus(id("name")) }
        Some(1) => { app.dialog = Some(Dialog::Name { rename: true, text: app.settings.profile().name.clone(), problem: String::new() }); ui.focus(id("name")) }
        Some(2) => app.delete_profile(),
        Some(3) => {
            let game = app.game.clone().filter(|_| app.settings.profile().game.is_none());
            app.link_game(game);
        }
        _ => {}
    }
}
fn profile_dropdown(app: &mut App, ui: &mut Ui, place: &R) {
    let shown = app.settings.profile().name.clone();
    let selected = app.settings.selected.clone();
    let items = || app.settings.profiles.iter().map(|p| Item { chosen: p.id == selected, hint: p.game.clone().unwrap_or_default(), ..Item::new(p.name.clone()) }).collect();
    if let Some(i) = ui.dropdown("profile", "Profile", &shown, place, items) {
        let id = app.settings.profiles[i].id.clone();
        app.select_profile(&id);
    }
}
fn auto_state(app: &App) -> (String, Option<Watching>) {
    let Some(a) = &app.auto else { return ("Reads new dialogue by itself".into(), None) };
    // The name shows at once when the wrong window was taken for the game.
    let name = if a.program.is_empty() { "the game" } else { &a.program };
    let text = match a.state {
        Watching::Active => format!("Watching {name}"),
        Watching::Paused => format!("Paused until {name} is in front"),
        Watching::Searching => app.settings.profile().game.as_ref().map_or("Switch to your game to begin".into(), |g| format!("Waiting for {g}")),
    };
    (text, Some(a.state))
}
const AUTO_NOTES: [&str; 3] = [
    "Waits for the complete line. Best intonation.",
    "Starts with the first sentence while the rest still appears.",
    "Reacts at once. Uses the most processor time.",
];

/// Returns the lower edge of what it drew.
fn side_panel(app: &mut App, ui: &mut Ui, place: R) -> f32 {
    let theme = ui.theme;
    let mut y = place.y;
    let mut card = |ui: &mut Ui, height: f32| {
        let r = R::new(place.x, y, place.w, height);
        ui.card(&r);
        y += height + 10.0;
        r.inset(14.0)
    };
    let linked = app.settings.profile().game.is_some();

    let mut a = card(ui, if linked { 124.0 } else { 104.0 });
    let mut row = a.take_top(CONTROL, 8.0);
    let more = row.take_right(CONTROL, 6.0);
    profile_dropdown(app, ui, &row);
    profile_menu(app, ui, &more);
    if linked {
        let mut line = a.take_top(16.0, 4.0);
        let mark = line.take_left(16.0, 8.0);
        ui.icon(icon::GAME, 13, &mark, theme.muted);
        let game = app.settings.profile().game.clone().unwrap_or_default();
        ui.label(&game, SMALL, &line, 0.0, theme.muted);
    }
    let (text, fine) = box_line(app);
    let button = Button::new("", if fine { "Change" } else { "Set box" }).look(if fine { Look::Quiet } else { Look::Main }).tip("Draw the box around the dialogue on your screen");
    let mut line = a;
    let place_button = line.take_right(button.width(ui), 4.0);
    if button.show(ui, "area", &place_button.center(place_button.w, 28.0)) {
        app.edit_area();
    }
    if fine {
        let mark = line.take_left(16.0, 8.0);
        ui.icon(icon::BOX, 14, &mark, theme.muted);
        ui.label(&text, SMALL, &line, 0.0, theme.muted);
    } else {
        let h = ui.note_height(&text, SMALL, line.w).min(line.h);
        let mut spot = R::new(line.x, line.y + (line.h - h) / 2.0, line.w, h);
        ui.note(&text, SMALL, &mut spot, 0.0, theme.warn);
    }

    let mut a = card(ui, 158.0);
    let keys = app.settings.hotkeys.clone();
    if Button::new(icon::PLAY, "Read the box").look(Look::Main).hint(&keys[0]).when(fine).show(ui, "read box", &a.take_top(40.0, 8.0)) {
        app.read_box();
    }
    if Button::new(icon::SNIP, "Select a snippet").hint(&keys[1]).tip("Draw around any text to hear it once").show(ui, "snippet", &a.take_top(36.0, 12.0)) {
        app.effects.push(Effect::SelectSnippet);
    }
    let current = usize::from(app.settings.current_extraction() == Extraction::Enhanced);
    if let Some(i) = ui.choices("extraction", "Text recognition", &["Standard", "Enhanced"], current, &a) {
        app.set_extraction(Extraction::ALL[i]);
    }
    if ui.over(&a) && ui.input.mouse.is_some() {
        if let Some(hot) = ui.memory.hovered() {
            ui.tip(hot, &a, "Standard reads once. Enhanced looks again when text is hard to see, for example over bright scenery.");
        }
    }

    let speed = AutoSpeed::ALL.iter().position(|s| *s == app.settings.current_auto_speed()).unwrap_or(0);
    let note = ui.note_height(AUTO_NOTES[speed], SMALL, place.w - 28.0);
    let mut a = card(ui, 118.0 + note + if keys[3].is_empty() { 0.0 } else { 4.0 });
    let on = app.auto.is_some();
    if ui.switch("auto", "Auto-Read", on, &a.take_top(24.0, 2.0)) {
        app.toggle_auto();
    }
    let (state, watching) = auto_state(app);
    let mut line = a.take_top(18.0, 12.0);
    if let Some(w) = watching {
        let dot = line.take_left(8.0, 7.0);
        ui.canvas.circle(dot.x + 4.0, dot.y + 9.0, 4.0, if w == Watching::Active { theme.good } else { theme.warn });
    }
    ui.label(&state, SMALL, &line, 0.0, if on { theme.text } else { theme.muted });
    if let Some(i) = ui.choices("auto speed", "Auto-Read speed", &["Normal", "Fast", "Instant"], speed, &a.take_top(CONTROL, 8.0)) {
        app.set_auto_speed(AutoSpeed::ALL[i]);
    }
    ui.note(AUTO_NOTES[speed], SMALL, &mut a, 0.0, theme.muted);
    y
}
/// The most used controls in one row, for small windows.
fn side_strip(app: &mut App, ui: &mut Ui, strip: R) {
    ui.card(&strip);
    let mut row = strip.pad(10.0, 10.0);
    let fine = app.area().is_ok();
    let auto = app.auto.is_some();
    let labels = row.w > 560.0;
    let mut add = |ui: &mut Ui, button: Button, key: &str| {
        let w = button.width(ui);
        button.show(ui, key, &row.take_right(w, 6.0))
    };
    if add(ui, Button::new(icon::EYE, if labels { "Auto-Read" } else { "" }).look(if auto { Look::Main } else { Look::Normal }).tip(&auto_state(app).0), "strip auto") { app.toggle_auto() }
    if add(ui, Button::new(icon::SNIP, if labels { "Snippet" } else { "" }).tip("Select a snippet"), "strip snippet") { app.effects.push(Effect::SelectSnippet) }
    if add(ui, Button::new(icon::PLAY, "Read box").look(Look::Main).when(fine), "strip box") { app.read_box() }
    if add(ui, Button::new(icon::BOX, "").tip("Set the box"), "strip area") { app.edit_area() }
    let more = row.take_right(CONTROL, 6.0);
    profile_dropdown(app, ui, &row);
    profile_menu(app, ui, &more);
}

fn text_card(app: &mut App, ui: &mut Ui, area: R) {
    let theme = ui.theme;
    ui.card(&area);
    let mut a = area.inset(14.0);
    let mut head = a.take_top(CONTROL, 10.0);
    if let Some(i) = ui.choices("tab", "View", &["Edit", "Preview"], usize::from(app.tab == Tab::Preview), &head.take_left(168.0, 14.0)) {
        app.show_tab(if i == 1 { Tab::Preview } else { Tab::Edit });
    }
    let has_text = !app.text_is_empty();
    if Button::symbol(icon::DELETE, "Clear the text").when(has_text).show(ui, "clear", &head.take_right(CONTROL, 2.0)) {
        app.clear();
        ui.focus(id("editor"));
    }
    if Button::symbol(icon::COPY, "Copy the text").when(has_text).show(ui, "copy", &head.take_right(CONTROL, 2.0)) {
        app.copy_text();
    }
    if let Some(c) = &app.capture {
        let (open, made) = (c.correction.suggestions.len(), c.correction.changes.len());
        let label = if open > 0 { format!("{open} to review") } else if made > 0 { format!("{made} corrected") } else { String::new() };
        if !label.is_empty() {
            let b = Button::new(icon::SPELL, &label).look(Look::Quiet).tip("See what was corrected in this capture");
            let w = b.width(ui);
            if b.show(ui, "to corrections", &head.take_right(w, 2.0)) {
                app.page = Page::Corrections;
            }
        }
    }
    if app.tab == Tab::Preview && app.has_unloaded_pictures() {
        let b = Button::new(icon::PICTURE, "Load pictures").look(Look::Quiet);
        let w = b.width(ui);
        if b.show(ui, "pictures", &head.take_right(w, 2.0)) {
            app.dialog = Some(Dialog::Pictures);
        }
    }
    if has_text {
        let (letters, lines) = (app.editor.len(), app.editor.line_count());
        let count = |n: usize, one: &str| format!("{} {one}{}", grouped(n), if n == 1 { "" } else { "s" });
        ui.label(&format!("{}  ·  {}", count(letters, "character"), count(lines, "line")), SMALL, &head, 0.0, theme.muted);
    }

    let foot = a.take_bottom(40.0, 12.0);
    let text = R::new(a.x + 4.0, a.y, a.w - 4.0, a.h);
    let size = app.settings.text_size;
    if app.tab == Tab::Edit {
        if !has_text {
            empty_hint(app, ui, &text);
        }
        let own = id("editor");
        let mut editor = std::mem::replace(&mut app.editor, crate::ui::edit::Editor::new(Font::ui(16)));
        let events = editor.show(ui, own, "Text", &text, Some(own));
        app.editor = editor;
        if events.changed {
            app.text_edited();
            ui.again = true;
        }
        if events.pasted && looks_like_markdown(&app.editor.text()) {
            app.text_pasted();
        }
        if let Some(at) = events.chosen {
            app.read_at(at as u32);
        }
        text_menu(app, ui, events.menu);
    } else {
        let events = app.preview.show(ui, id("preview"), &text, size as f32);
        if let Some(word) = events.word {
            app.read_from(word);
        }
        if let Some(link) = events.link {
            app.effects.push(Effect::OpenAddress(link));
        }
        let own = id("preview menu");
        if let Some(((x, y), word)) = events.menu {
            app.menu_word = word;
            ui.open_menu(own, R::new(x, y - 4.0, 1.0, 1.0), vec![
                Item::new("Copy").icon(icon::COPY).hint("Ctrl+C").when(app.preview.has_selection()),
                Item::new("Select all").icon(icon::SELECT_ALL).hint("Ctrl+A"),
                Item::new("Read from here").icon(icon::PLAY).when(word.is_some()).divided(),
            ], false);
        }
        match ui.picked(own) {
            Some(0) => { app.preview.copy(); }
            Some(1) => app.preview.select_all(),
            Some(2) => app.read_from(app.menu_word.unwrap_or(0)),
            _ => {}
        }
    }
    if ui.over(&text) && ui.input.ctrl && ui.input.wheel != 0.0 {
        let step = if ui.input.wheel < 0.0 { 1.0 } else { -1.0 };
        app.set_text_size(size + step);
        ui.input.wheel = 0.0;
        ui.again = true;
    }
    transport(app, ui, foot);
}
fn empty_hint(app: &App, ui: &mut Ui, area: &R) {
    if ui.has_focus(id("editor")) && ui.memory.keyboard || area.h < 150.0 {
        return;
    }
    let theme = ui.theme;
    let mut spot = area.center(area.w.min(420.0), 132.0);
    let mark = spot.take_top(44.0, 12.0);
    ui.icon(icon::TEXT, 34, &mark, theme.muted.fade(0.55));
    let shortcut = &app.settings.hotkeys[0];
    let first = if app.area().is_err() { "Set a box around your game’s dialogue to begin".to_string() } else if shortcut.is_empty() { "Read the box to hear your game’s dialogue".into() } else { format!("Press {shortcut} in your game to hear the box") };
    ui.label(&first, Font::ui(15).bold(), &spot.take_top(22.0, 6.0), 0.5, theme.text.fade(0.85));
    ui.label("You can also type or paste text here, or drop a .txt or .md file.", Font::ui(13), &spot.take_top(20.0, 0.0), 0.5, theme.muted);
}
fn text_menu(app: &mut App, ui: &mut Ui, at: Option<(f32, f32)>) {
    let own = id("text menu");
    if let Some((x, y)) = at {
        let chosen = !app.editor.selection().is_empty();
        ui.open_menu(own, R::new(x, y - 4.0, 1.0, 1.0), vec![
            Item::new("Copy").icon(icon::COPY).hint("Ctrl+C").when(chosen),
            Item::new("Cut").icon(icon::CUT).hint("Ctrl+X").when(chosen),
            Item::new("Paste").icon(icon::PASTE).hint("Ctrl+V"),
            Item::new("Select all").icon(icon::SELECT_ALL).hint("Ctrl+A"),
            Item::new("Read from here").icon(icon::PLAY).divided(),
            Item::new("Replace this word…").icon(icon::REPLACE).when(chosen),
            Item::new("Always replace this…").icon(icon::SPELL).when(chosen),
            Item::new("Never change this word").icon(icon::LOCK).when(chosen),
        ], false);
    }
    match ui.picked(own) {
        Some(0) => { app.editor.copy(); }
        Some(1) => if app.editor.cut() { app.text_edited() },
        Some(2) => if app.editor.paste() { app.text_edited(); app.text_pasted() },
        Some(3) => app.editor.select_all(),
        Some(4) => app.read_at(app.editor.selection().start as u32),
        Some(n @ (5 | 6)) => { app.rule_from_selection(n == 5); ui.focus(id("rule to")) }
        Some(7) => {
            app.new_term = app.editor.selected_text().trim().into();
            app.add_term();
        }
        _ => {}
    }
}
fn transport(app: &mut App, ui: &mut Ui, mut row: R) {
    let theme = ui.theme;
    let has_text = !app.text_is_empty();
    let sentence = app.sentence();
    let playing = app.reading.as_ref().is_some_and(|r| !r.paused);
    let mut left = |w: f32, gap: f32| row.take_left(w, gap).center(w, 38.0);
    if Button::symbol(icon::PREVIOUS, "Previous sentence (Alt+Left)").when(sentence.is_some()).show(ui, "previous", &left(38.0, 4.0)) { app.step_sentence(false) }
    if Button::new(if playing { icon::PAUSE } else { icon::PLAY }, if playing { "Pause" } else { "Play" }).look(Look::Main).tip("Ctrl+Enter").when(has_text).show(ui, "play", &left(102.0, 4.0)) { app.play_pause() }
    if Button::symbol(icon::NEXT, "Next sentence (Alt+Right)").when(sentence.is_some_and(|(n, count)| n + 1 < count)).show(ui, "next", &left(38.0, 10.0)) { app.step_sentence(true) }
    if Button::symbol(icon::AGAIN, "Read again from the beginning (F5)").when(has_text).show(ui, "again", &left(38.0, 4.0)) { app.read_again() }
    if Button::symbol(icon::STOP, "Stop reading and Auto-Read (Esc)").when(app.reading.is_some() || app.auto.is_some()).show(ui, "stop", &left(38.0, 14.0)) { app.stop() }

    if row.w > 170.0 {
        let rate = app.settings.reader_rate;
        let reset = row.take_right(30.0, 4.0).center(30.0, 30.0);
        if Button::symbol(icon::UNDO, "Normal speed").when((rate - 1.0).abs() > 0.01).show(ui, "reset speed", &reset) { app.set_reader_rate(1.0) }
        let value = row.take_right(38.0, 6.0);
        ui.label(&format!("{rate:.1}×"), STRONG, &value, 0.5, theme.text);
        let slider = row.take_right(if row.w > 260.0 { 130.0 } else { 90.0 }, 8.0);
        if let Some(v) = ui.slider("rate", "Reading speed", rate, (0.5, 2.0), 0.1, &slider) { app.set_reader_rate(v) }
        if row.w > 60.0 {
            let w = ui.fonts.width("Speed", SMALL);
            let name = row.take_right(w, 14.0);
            ui.label("Speed", SMALL, &name, 1.0, theme.muted);
        }
    }
    if let (Some((n, count)), true) = (sentence, row.w > 90.0) {
        ui.label(&format!("Sentence {} of {count}", n + 1), SMALL, &row, 0.0, theme.muted);
    }
}
/// Keys that work anywhere on the Reader page.
fn shortcuts(app: &mut App, ui: &mut Ui) {
    if !ui.live() || app.recording.is_some() {
        return;
    }
    let (ctrl, alt) = (ui.input.ctrl, ui.input.alt);
    if ctrl && !alt {
        for (code, page) in [(0x31, Page::Reader), (0x32, Page::Corrections), (0x33, Page::Voice), (0x34, Page::Settings)] {
            if ui.key(code) {
                app.page = page;
                ui.again = true;
            }
        }
    }
    if app.page != Page::Reader {
        return;
    }
    let has_text = !app.text_is_empty();
    if ctrl && !alt {
        if ui.key(key::ENTER) && has_text { app.play_pause() }
        for (codes, by) in [([0xBB, 0x6B], 1.0), ([0xBD, 0x6D], -1.0)] {
            if codes.iter().any(|c| ui.key(*c)) { app.set_text_size(app.settings.text_size + by) }
        }
        if ui.key(0x30) || ui.key(0x60) { app.set_text_size(16.0) }
    }
    if alt && !ctrl {
        if ui.key(key::LEFT) { app.step_sentence(false) }
        if ui.key(key::RIGHT) { app.step_sentence(true) }
    }
    if ui.key(key::F5) && has_text { app.read_again() }
    if (app.reading.is_some() || app.auto.is_some()) && ui.key(key::ESCAPE) { app.stop() }
}

// ---- Corrections ----

fn corrections(app: &mut App, ui: &mut Ui, mut area: R) {
    if area.w >= 780.0 {
        let left = area.take_left(320.0, GAP);
        ui.scroll_area("corrections left", &left, |ui, mut place| {
            let top = place.y;
            automatic_card(app, ui, &mut place);
            let rest = (left.h - (place.y - top)).max(260.0);
            terms_card(app, ui, &mut place, rest);
            place.y - top - 10.0
        });
        let lower = if app.capture.is_some() { (area.h * 0.44).max(200.0) } else { 74.0 };
        let below = area.take_bottom(lower, 10.0);
        rules_card(app, ui, area);
        capture_card(app, ui, below);
    } else {
        ui.scroll_area("corrections", &area.clone(), |ui, mut place| {
            let top = place.y;
            place.w -= 12.0;
            automatic_card(app, ui, &mut place);
            rules_card(app, ui, place.take_top(320.0, 10.0));
            capture_card(app, ui, place.take_top(if app.capture.is_some() { 260.0 } else { 74.0 }, 10.0));
            terms_card(app, ui, &mut place, 280.0);
            place.y - top
        });
    }
}
fn automatic_card(app: &mut App, ui: &mut Ui, place: &mut R) {
    const NOTES: [&str; 3] = ["Only fixes mistakes that the words around them prove.", "Also fixes likely misread letters, split words and spacing.", "Like Balanced, and tries words that differ by two letters. Names may need protection."];
    let theme = ui.theme;
    let level = match app.settings.strength { Strength::Conservative => 0, Strength::Balanced => 1, Strength::Strong => 2 };
    let on = app.settings.correct;
    let note = ui.note_height(NOTES[level], SMALL, place.w - 28.0);
    let card = place.take_top(if on { 106.0 + note } else { 74.0 }, 10.0);
    ui.card(&card);
    let mut a = card.inset(14.0);
    if ui.switch("correct", "Correct reading mistakes", on, &a.take_top(24.0, 12.0)) {
        app.settings.correct = !on;
        app.treat();
        app.changed();
    }
    if !on {
        return ui.note("Your own rules below still apply.", SMALL, &mut a, 0.0, theme.muted);
    }
    if let Some(i) = ui.choices("strength", "Strength", &["Careful", "Balanced", "Strong"], level, &a.take_top(CONTROL, 8.0)) {
        app.settings.strength = [Strength::Conservative, Strength::Balanced, Strength::Strong][i];
        app.treat();
        app.changed();
    }
    ui.note(NOTES[level], SMALL, &mut a, 0.0, theme.muted);
}
fn terms_card(app: &mut App, ui: &mut Ui, place: &mut R, height: f32) {
    let theme = ui.theme;
    let card = place.take_top(height, 10.0);
    ui.card(&card);
    let mut a = card.inset(14.0);
    ui.heading("Protected words", &a.take_top(22.0, 2.0));
    ui.note("Names and terms that are never changed.", SMALL, &mut a, 10.0, theme.muted);
    let mut row = a.take_top(CONTROL, 8.0);
    let add = row.take_right(CONTROL, 6.0);
    let mut term = std::mem::take(&mut app.new_term);
    ui.field("term", "New protected word", "Add a name or term", &mut term, &row);
    app.new_term = term;
    let enter = ui.has_focus(id("term")) && ui.key(key::ENTER);
    if Button::new(icon::ADD, "").look(Look::Main).tip("Add").when(!app.new_term.trim().is_empty()).show(ui, "add term", &add) || enter {
        app.add_term();
    }
    let own: Vec<(usize, bool, String)> = app.settings.profile().protected.iter().enumerate().map(|(i, t)| (i, true, t.clone())).chain(app.settings.protected.iter().enumerate().map(|(i, t)| (i, false, t.clone()))).collect();
    if own.is_empty() {
        return ui.note("None yet. In the Reader, right-click a word to protect it.", SMALL, &mut a, 0.0, theme.muted);
    }
    let list = R::new(a.x - 6.0, a.y, a.w + 12.0, a.h);
    let mut remove = None;
    ui.scroll_area("terms", &list, |ui, mut p| {
        let top = p.y;
        p.w -= 12.0;
        for (i, of_profile, term) in &own {
            let line = p.take_top(30.0, 0.0);
            if !ui.canvas.shows(&line) { continue }
            let over = ui.over(&line);
            if over { ui.canvas.round(&line, 6.0, theme.text.fade(0.05)) }
            let mut inner = line.pad(6.0, 0.0);
            let x = inner.take_right(26.0, 4.0).center(26.0, 26.0);
            if Button::symbol(icon::CLOSE, &format!("Stop protecting {term}")).show(ui, ("term", i, of_profile), &x) { remove = Some((*i, *of_profile)) }
            if *of_profile {
                let tag = inner.take_right(ui.fonts.width("this profile", SMALL), 8.0);
                ui.label("this profile", SMALL, &tag, 1.0, theme.muted);
            }
            ui.label(term, BODY, &inner, 0.0, theme.text);
        }
        p.y - top
    });
    if let Some((i, of_profile)) = remove {
        app.delete_term(i, of_profile);
    }
}
fn rules_card(app: &mut App, ui: &mut Ui, card: R) {
    let theme = ui.theme;
    ui.card(&card);
    let mut a = card.inset(14.0);
    let mut head = a.take_top(CONTROL, 8.0);
    let add = Button::new(icon::ADD, "New rule").look(Look::Main);
    let w = add.width(ui);
    if add.show(ui, "add rule", &head.take_right(w, 8.0)) {
        app.dialog = Some(Dialog::Rule(RuleDraft::default()));
        ui.focus(id("rule from"));
    }
    let title = head.take_left(ui.fonts.width("Replacement rules", TITLE), 16.0);
    ui.heading("Replacement rules", &title);
    let rules: Vec<(usize, bool, Rule)> = app.settings.profile().rules.iter().enumerate().map(|(i, r)| (i, true, r.clone())).chain(app.settings.rules.iter().enumerate().map(|(i, r)| (i, false, r.clone()))).collect();
    if rules.len() > 3 || !app.search.is_empty() {
        let mut place = head.take_right(head.w.min(220.0), 0.0);
        let mut search = std::mem::take(&mut app.search);
        let mark = R::new(place.right() - 26.0, place.y, 16.0, place.h);
        place.w = place.w.max(80.0);
        ui.field("search", "Search rules", "Search", &mut search, &place);
        ui.icon(icon::SEARCH, 13, &mark, theme.muted);
        app.search = search;
    }
    if rules.is_empty() {
        let mut spot = a.center(a.w.min(380.0), 76.0);
        ui.label("No rules yet", STRONG, &spot.take_top(22.0, 4.0), 0.5, theme.text);
        let h = ui.note_height("Rules replace a word every time it is recognised, for example a name your game’s font makes hard to read.", SMALL, spot.w);
        let mut note = spot.take_top(h, 0.0);
        ui.note("Rules replace a word every time it is recognised, for example a name your game’s font makes hard to read.", SMALL, &mut note, 0.0, theme.muted);
        return;
    }
    let wanted = app.search.to_lowercase();
    let shown: Vec<&(usize, bool, Rule)> = rules.iter().filter(|r| wanted.is_empty() || r.2.original.to_lowercase().contains(&wanted) || r.2.replacement.to_lowercase().contains(&wanted)).collect();
    if shown.is_empty() {
        return ui.note(&format!("No rule contains “{}”.", app.search), BODY, &mut a, 0.0, theme.muted);
    }
    let (mut edit, mut delete, mut flip) = (None, None, None);
    let list = R::new(a.x - 8.0, a.y, a.w + 16.0, a.h);
    ui.scroll_area("rules", &list, |ui, mut p| {
        let top = p.y;
        p.w -= 12.0;
        for (i, own, rule) in shown {
            let note = app.rule_note(rule);
            let line = p.take_top(if note.is_some() { 54.0 } else { 40.0 }, 0.0);
            ui.canvas.fill(&R::new(line.x + 8.0, line.bottom() - 1.0, line.w - 16.0, 1.0), theme.line);
            if !ui.canvas.shows(&line) { continue }
            let mut inner = line.pad(8.0, 0.0);
            let row_id = id(("rule row", i, own));
            let x = inner.take_right(30.0, 2.0).center(30.0, 30.0);
            let e = inner.take_right(30.0, 8.0).center(30.0, 30.0);
            if Button::symbol(icon::DELETE, &format!("Delete the rule for {}", rule.original)).show(ui, ("delete rule", i, own), &x) { delete = Some((*i, *own)) }
            if Button::symbol(icon::EDIT, &format!("Edit the rule for {}", rule.original)).show(ui, ("edit rule", i, own), &e) { edit = Some((*i, *own)) }
            let toggle = inner.take_right(40.0, 12.0);
            if ui.toggle(("rule on", i, own), &format!("Use the rule for {}", rule.original), rule.enabled, &toggle) { flip = Some((*i, *own)) }
            if *own && inner.w > 260.0 {
                let tag = inner.take_right(ui.fonts.width("this profile", SMALL), 12.0);
                ui.label("this profile", SMALL, &tag, 1.0, theme.muted);
            }
            let mut words = if note.is_some() { inner.take_top(34.0, 0.0) } else { inner };
            let ink = if rule.enabled { theme.text } else { theme.muted };
            let from = words.take_left((words.w * 0.42).min(ui.fonts.width(&rule.original, STRONG) + 2.0).max(60.0), 10.0);
            ui.label(&rule.original, STRONG, &from, 0.0, ink);
            let arrow = words.take_left(14.0, 10.0);
            ui.icon("\u{E72A}", 12, &arrow, theme.muted);
            ui.label(if rule.replacement.is_empty() { "(removed)" } else { &rule.replacement }, BODY, &words, 0.0, ink);
            if let Some(note) = note {
                ui.label(&note, SMALL, &R::new(inner.x, inner.y - 4.0, inner.w, 16.0), 0.0, theme.warn);
            }
            if ui.over(&line) && ui.input.clicks == 2 && ui.input.pressed && ui.memory.hovered().is_none_or(|h| h == row_id) { edit = Some((*i, *own)) }
        }
        p.y - top
    });
    if let Some((i, own)) = flip {
        let rule = &mut app.rules_mut(own)[i];
        rule.enabled = !rule.enabled;
        app.treat();
        app.changed();
    }
    if let Some((i, own)) = delete {
        app.delete_rule(i, own);
    }
    if let Some((i, own)) = edit {
        let rule = app.rules_mut(own)[i].clone();
        app.dialog = Some(Dialog::Rule(RuleDraft { rule, own, existing: Some((i, own)), place: None }));
        ui.focus(id("rule to"));
    }
}
fn capture_card(app: &mut App, ui: &mut Ui, card: R) {
    let theme = ui.theme;
    ui.card(&card);
    let mut a = card.inset(14.0);
    ui.heading("Last capture", &a.take_top(22.0, 6.0));
    let Some(capture) = app.capture.clone() else {
        return ui.note("Read something from your game to compare what was recognised with what is shown.", SMALL, &mut a, 0.0, theme.muted);
    };
    let c = &capture.correction;
    enum Act { Undo(usize), Accept(usize), Dismiss(usize) }
    let mut act = None;
    let side = a.take_right((a.w * 0.5).max(240.0).min(a.w), 18.0);
    ui.scroll_area("changes", &side, |ui, mut p| {
        let top = p.y;
        p.w -= 12.0;
        if !c.suggestions.is_empty() {
            ui.label("Please check", SMALL.bold(), &p.take_top(18.0, 4.0), 0.0, theme.warn);
            for (i, s) in c.suggestions.iter().enumerate() {
                let mut line = p.take_top(44.0, 4.0);
                let no = line.take_right(30.0, 2.0).center(30.0, 30.0);
                let yes = line.take_right(30.0, 8.0).center(30.0, 30.0);
                if Button::symbol(icon::CHECK, &format!("Change to {}", s.replacement)).show(ui, ("accept", i), &yes) { act = Some(Act::Accept(i)) }
                if Button::symbol(icon::CLOSE, "Leave it as it is").show(ui, ("dismiss", i), &no) { act = Some(Act::Dismiss(i)) }
                ui.label(&format!("{} → {}", one_line(&s.original), s.replacement), STRONG, &line.take_top(22.0, 0.0), 0.0, theme.text);
                ui.label(&s.reason, SMALL, &line, 0.0, theme.muted);
            }
        }
        if !c.changes.is_empty() {
            ui.label("Changed", SMALL.bold(), &p.take_top(18.0, 4.0), 0.0, theme.muted);
            for (i, change) in c.changes.iter().enumerate() {
                let mut line = p.take_top(44.0, 4.0);
                let back = line.take_right(30.0, 8.0).center(30.0, 30.0);
                if Button::symbol(icon::UNDO, "Take this change back").show(ui, ("undo change", i), &back) { act = Some(Act::Undo(i)) }
                let what = if change.original.is_empty() { "added a space".to_string() } else { format!("{} → {}", one_line(&change.original), if change.replacement.is_empty() { "(removed)" } else { &change.replacement }) };
                ui.label(&what, STRONG, &line.take_top(22.0, 0.0), 0.0, theme.text);
                let why = match change.source { Source::Review => "you accepted this", _ => &change.reason };
                ui.label(why, SMALL, &line, 0.0, theme.muted);
            }
        }
        if c.changes.is_empty() && c.suggestions.is_empty() {
            ui.note("Nothing had to be corrected.", SMALL, &mut p, 0.0, theme.muted);
        }
        p.y - top
    });
    ui.scroll_area("compare", &a.clone(), |ui, mut p| {
        let top = p.y;
        p.w -= 12.0;
        let places = c.places();
        let old = places.iter().map(|(r, _)| (r.0..r.1, theme.bad)).collect::<Vec<_>>();
        let new = places.iter().filter_map(|(_, t)| t.map(|t| (t.0..t.1, theme.good))).chain(c.suggestions.iter().map(|s| (s.start..s.end, theme.warn))).collect::<Vec<_>>();
        for (name, text, marks) in [("Recognised", &c.raw, old), ("Shown and read", &c.text, new)] {
            ui.label(name, SMALL.bold(), &p.take_top(18.0, 2.0), 0.0, theme.muted);
            ui.marked_note(text, Font::ui(13), &mut p, 10.0, theme.text, &marks);
        }
        ui.note(&format!("Read in {:.0} ms, {} pass{}", capture.capture_ms + capture.ocr_ms, capture.passes, if capture.passes == 1 { "" } else { "es" }), SMALL, &mut p, 0.0, theme.muted);
        p.y - top
    });
    match act {
        Some(Act::Undo(i)) => app.review(|c| c.undo(i)),
        Some(Act::Accept(i)) => app.review(|c| c.review(i, true)),
        Some(Act::Dismiss(i)) => app.review(|c| c.review(i, false)),
        None => {}
    }
}
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---- Voice and shortcuts ----

/// Two columns, or one below the other in small windows. Each part returns its height.
fn columns(app: &mut App, ui: &mut Ui, area: R, key: &str, left: impl FnOnce(&mut App, &mut Ui, R) -> f32, right: impl FnOnce(&mut App, &mut Ui, R) -> f32) {
    ui.scroll_area(key, &area, |ui, place| {
        if area.w >= 780.0 {
            let w = (area.w - GAP) / 2.0;
            let l = left(app, ui, R::new(place.x, place.y, w, 0.0));
            l.max(right(app, ui, R::new(place.x + w + GAP, place.y, w, 0.0)))
        } else {
            let w = area.w - 12.0;
            let l = left(app, ui, R::new(place.x, place.y, w, 0.0));
            l + 10.0 + right(app, ui, R::new(place.x, place.y + l + 10.0, w, 0.0))
        }
    });
}
/// Draws a card whose height is only known after its content was laid out once.
fn grow(ui: &mut Ui, key: &str, at: R, draw: impl FnOnce(&mut Ui, &mut R)) -> f32 {
    let own = id(("grow", key));
    let known = ui.memory.scrolls.get(&own).map_or(0.0, |s| s.now);
    let card = R::new(at.x, at.y, at.w, known);
    if known > 0.0 {
        ui.card(&card);
    }
    let mut inner = R::new(at.x + 16.0, at.y + 14.0, at.w - 32.0, 1e5);
    let top = inner.y;
    draw(ui, &mut inner);
    let height = inner.y - top + 26.0;
    if (height - known).abs() > 0.5 {
        ui.scroll_to(own, height, true);
        ui.again = true;
    }
    height
}
#[allow(clippy::too_many_arguments)]
fn slider_row(ui: &mut Ui, a: &mut R, key: &str, name: &str, shown: &str, value: f64, range: (f64, f64), step: f64) -> Option<f64> {
    let theme = ui.theme;
    let mut head = a.take_top(20.0, 2.0);
    let number = head.take_right(60.0, 8.0);
    ui.label(name, BODY, &head, 0.0, theme.text);
    ui.label(shown, STRONG, &number, 1.0, theme.text);
    let place = a.take_top(26.0, 10.0);
    ui.slider(key, name, value, range, step, &R::new(place.x - 6.0, place.y, place.w + 12.0, place.h))
}
fn voice_page(app: &mut App, ui: &mut Ui, area: R) {
    columns(app, ui, area, "voice page", voice_cards, shortcut_card);
}
fn voice_cards(app: &mut App, ui: &mut Ui, at: R) -> f32 {
    let theme = ui.theme;
    let first = grow(ui, "voice", at, |ui, a| {
        ui.heading("Voice", &a.take_top(24.0, 10.0));
        let mut row = a.take_top(CONTROL, 6.0);
        let listen = Button::new(icon::SOUND, "Listen").tip("Plays a short sample, never louder than 60");
        let w = listen.width(ui);
        if listen.when(!app.voices.is_empty()).show(ui, "listen", &row.take_right(w, 8.0)) {
            app.sample("This is how your games will sound with this voice.");
        }
        let current = app.settings.voice.clone();
        let shown = app.voice_name();
        // Natural voices first, then the others, each with its origin.
        let mut order: Vec<usize> = (0..app.voices.len()).collect();
        order.sort_by_key(|&i| !app.voices[i].is_natural());
        let items = || order.iter().enumerate().map(|(n, &i)| {
            let v = &app.voices[i];
            let kind = if v.id.starts_with("winrt:") { "Windows" } else { "SAPI" };
            Item { chosen: v.id == current, hint: format!("{}  {kind}", v.language), divided: n > 0 && v.is_natural() != app.voices[order[n - 1]].is_natural(), ..Item::new(short_voice_name(&v.name)) }
        }).collect();
        if let Some(n) = ui.dropdown("voice", "Voice", &shown, &row, items) {
            let voice = app.voices[order[n]].id.clone();
            app.set_voice(voice);
        }
        ui.note(&if app.voices_loaded { format!("{} voices installed", app.voices.len()) } else { "Looking for voices…".into() }, SMALL, a, 14.0, theme.muted);
        let rate = f64::from(app.settings.rate);
        if let Some(v) = slider_row(ui, a, "base rate", "Voice speed", &format!("{:+}", app.settings.rate).replace("+0", "0"), rate, (-10.0, 10.0), 1.0) {
            app.settings.rate = v as i32;
            app.changed();
        }
        if let Some(v) = slider_row(ui, a, "volume", "Volume", &format!("{:.0}", app.settings.volume), app.settings.volume, (0.0, 100.0), 1.0) {
            app.set_volume(v);
        }
        if ui.switch("speed for captures", "Use the reading speed for game text too", app.settings.speed_for_captures, &a.take_top(26.0, 4.0)) {
            app.settings.speed_for_captures ^= true;
            app.changed();
        }
        ui.note("When off, only text you play in the Reader uses that speed; captures are read at 1.0×.", SMALL, a, 0.0, theme.muted);
    });
    let next = R::new(at.x, at.y + first + 10.0, at.w, 0.0);
    first + 10.0 + grow(ui, "new dialogue", next, |ui, a| {
        const NOTES: [&str; 3] = ["The new line starts at once and the old one stops.", "The new line waits for the current one. Only the newest line waits.", "Lines may be spoken at the same time."];
        ui.heading("When you capture while a line is read", &a.take_top(24.0, 10.0));
        let mode = SpeechMode::ALL.iter().position(|m| *m == app.settings.speech_mode).unwrap_or(0);
        if let Some(i) = ui.choices("mode", "New captures", &["Replace", "Queue", "Overlap"], mode, &a.take_top(CONTROL, 8.0)) {
            app.settings.speech_mode = SpeechMode::ALL[i];
            app.changed();
        }
        ui.note(NOTES[mode], SMALL, a, if mode == 2 { 12.0 } else { 0.0 }, theme.muted);
        if mode == 2 {
            let mut row = a.take_top(CONTROL, 0.0);
            let pick = row.take_right(132.0, 12.0);
            ui.label("Most voices at once", BODY, &row, 0.0, theme.text);
            if let Some(i) = ui.choices("overlap", "Most voices at once", &["2", "3", "4"], app.settings.max_overlap - 2, &pick) {
                app.settings.max_overlap = i + 2;
                app.changed();
            }
        }
    })
}
fn shortcut_card(app: &mut App, ui: &mut Ui, at: R) -> f32 {
    let theme = ui.theme;
    grow(ui, "shortcuts", at, |ui, a| {
        ui.heading("Shortcuts", &a.take_top(24.0, 2.0));
        ui.note("They work inside games. Click one and press the new keys.", SMALL, a, 12.0, theme.muted);
        for (i, (_, name, _)) in ACTIONS.iter().enumerate() {
            let recording = app.recording == Some(i);
            let mut row = a.take_top(CONTROL, 4.0);
            let set = !app.settings.hotkeys[i].is_empty();
            let clear = row.take_right(28.0, 4.0).center(28.0, 28.0);
            if set && !recording && Button::symbol(icon::CLOSE, &format!("Remove the shortcut for {name}")).show(ui, ("clear key", i), &clear) {
                app.set_hotkey(i, String::new());
            }
            let place = row.take_right(150.0_f32.min(row.w * 0.55), 12.0);
            let problem = app.hotkey_problems[i].clone();
            let shown = if recording { "Press the keys…".to_string() } else if set { app.settings.hotkeys[i].clone() } else { "None".into() };
            let own = id(("key", i));
            let t = ui.touch(own, &place, true, Cursor::Hand);
            ui.canvas.round(&place, RADIUS, if recording { theme.accent.fade(0.2) } else if t.over { theme.raised.mix(theme.text, 0.05) } else { theme.raised });
            if recording || !problem.is_empty() {
                ui.canvas.outline(&place, RADIUS, 1.5, if problem.is_empty() { theme.accent } else { theme.warn });
            }
            let fonts = ui.fonts.clone();
            ui.canvas.text(&fonts, &shown, if set || recording { STRONG } else { BODY }, &place, 0.5, if set || recording { theme.text } else { theme.muted });
            if ui.shows_focus(t.focused) && !recording { ui.focus_ring(&place, RADIUS) }
            ui.describe(Node { id: own, role: Role::Button, name: format!("Shortcut for {name}"), value: Some(shown), area: place, enabled: true, focusable: true, on: Some(recording), number: None });
            if t.clicked {
                app.recording = if recording { None } else { Some(i) };
                app.hotkey_problems.iter_mut().for_each(String::clear);
                app.effects.push(Effect::ApplyHotkeys);
                ui.again = true;
            }
            ui.label(name, BODY, &row, 0.0, theme.text);
            if !problem.is_empty() {
                ui.note(&problem, SMALL, a, 6.0, theme.warn);
            }
        }
        a.take_top(4.0, 0.0);
        ui.note("In this window: Ctrl+Enter plays or pauses, Alt+Left and Alt+Right move by sentence, F5 reads again, Esc stops.", SMALL, a, 0.0, theme.muted);
    })
}

// ---- Settings ----

fn settings_page(app: &mut App, ui: &mut Ui, area: R) {
    columns(app, ui, area, "settings page", |app, ui, at| {
        let theme = ui.theme;
        let first = grow(ui, "look", at, |ui, a| {
            ui.heading("Appearance", &a.take_top(24.0, 10.0));
            let now = Theme::ALL.iter().position(|t| *t == app.settings.theme).unwrap_or(0);
            if let Some(i) = ui.choices("theme", "Appearance", &["Like Windows", "Dark", "Light"], now, &a.take_top(CONTROL, 14.0)) {
                app.settings.theme = Theme::ALL[i];
                app.effects.push(Effect::ApplyTheme);
                app.changed();
            }
            if let Some(v) = slider_row(ui, a, "text size", "Text size", &format!("{:.0}", app.settings.text_size), app.settings.text_size, (10.0, 36.0), 1.0) {
                app.set_text_size(v);
            }
        });
        let next = R::new(at.x, at.y + first + 10.0, at.w, 0.0);
        first + 10.0 + grow(ui, "windows", next, |ui, a| {
            ui.heading("Windows", &a.take_top(24.0, 8.0));
            let on = app.settings.start_with_windows;
            if ui.switch("startup", "Start when I sign in", on, &a.take_top(26.0, 2.0)) {
                app.effects.push(Effect::SetStartup(!on));
            }
            match &app.other_startup {
                Some(other) => ui.note(&format!("Windows starts another copy now: {other}. Turning this on replaces it."), SMALL, a, 12.0, theme.warn),
                None => ui.note("Starts quietly beside the clock, with the shortcuts ready.", SMALL, a, 12.0, theme.muted),
            }
            if ui.switch("tray", "Keep running when I close the window", app.settings.close_to_tray, &a.take_top(26.0, 2.0)) {
                app.settings.close_to_tray ^= true;
                app.changed();
            }
            ui.note("The icon beside the clock opens it again and has Quit in its menu.", SMALL, a, 12.0, theme.muted);
            if ui.switch("notices", "Show short messages over the game", app.settings.notices, &a.take_top(26.0, 2.0)) {
                app.settings.notices ^= true;
                app.changed();
            }
            ui.note("For example when Auto-Read is switched on, or when no text was found.", SMALL, a, 12.0, theme.muted);
            if ui.switch("by game", "Pick the profile that belongs to the game", app.settings.switch_by_game, &a.take_top(26.0, 2.0)) {
                app.settings.switch_by_game ^= true;
                app.changed();
            }
            ui.note("Link a profile to a game in the profile menu of the Reader.", SMALL, a, 0.0, theme.muted);
        })
    }, |app, ui, at| {
        let theme = ui.theme;
        let first = grow(ui, "data", at, |ui, a| {
            ui.heading("Your settings", &a.take_top(24.0, 4.0));
            let folder = app.store.path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
            ui.note(&folder.to_string_lossy(), SMALL, a, 10.0, theme.muted);
            let mut row = a.take_top(CONTROL, 14.0);
            for (b, effect) in [(Button::new(icon::FOLDER, "Open folder"), Effect::OpenFolder(folder.clone())), (Button::new(icon::AGAIN, "Import…").tip("From an older app folder or a backup"), Effect::ChooseImport)] {
                let w = b.width(ui);
                let name = b.label.to_string();
                if b.show(ui, name, &row.take_left(w, 8.0)) { app.effects.push(effect) }
            }
            if ui.switch("debug", "Keep a log for troubleshooting", app.settings.debug_log, &a.take_top(26.0, 2.0)) {
                app.settings.debug_log ^= true;
                app.changed();
            }
            ui.note("Records what the app does, never the text it reads.", SMALL, a, 0.0, theme.muted);
        });
        let next = R::new(at.x, at.y + first + 10.0, at.w, 0.0);
        first + 10.0 + grow(ui, "about", next, |ui, a| {
            let mut row = a.take_top(40.0, 10.0);
            let mark = row.take_left(40.0, 12.0);
            draw_logo(ui, &mark);
            ui.label("Game Text Reader", TITLE, &row.take_top(21.0, 0.0), 0.0, theme.text);
            ui.label(&format!("Version {}  ·  {}", env!("CARGO_PKG_VERSION"), crate::BUILD), SMALL, &row, 0.0, theme.muted);
            ui.note("Everything happens on this computer: capturing, recognising and speaking. Nothing is sent anywhere.", SMALL, a, 0.0, theme.muted);
        })
    });
}

// ---- Dialogs ----

fn dialogs(app: &mut App, ui: &mut Ui) {
    let Some(mut dialog) = app.dialog.take() else { return };
    enum Done { No, Cancel, Accept }
    let mut done = Done::No;
    let buttons = |ui: &mut Ui, a: &mut R, accept: &str, enabled: bool, extra_enter: bool| {
        let mut row = a.take_bottom(CONTROL, 12.0);
        let main = Button::new("", accept).look(Look::Main).when(enabled);
        let w = main.width(ui).max(90.0);
        let yes = main.show(ui, "dialog accept", &row.take_right(w, 8.0));
        let other = Button::new("", "Cancel");
        let w = other.width(ui).max(84.0);
        let no = other.show(ui, "dialog cancel", &row.take_right(w, 0.0));
        if yes || enabled && extra_enter && ui.key(key::ENTER) { Done::Accept } else if no || ui.key(key::ESCAPE) { Done::Cancel } else { Done::No }
    };
    match &mut dialog {
        Dialog::Name { rename, text, problem } => {
            ui.dialog(if *rename { "Rename profile" } else { "New profile" }, 400.0, 196.0, |ui, mut a| {
                if ui.field("name", "Profile name", "Name of the game", text, &a.take_top(CONTROL, 6.0)) {
                    problem.clear();
                }
                let warn = ui.theme.warn;
                ui.label(problem, SMALL, &a.take_top(18.0, 0.0), 0.0, warn);
                done = buttons(ui, &mut a, if *rename { "Rename" } else { "Create" }, !text.trim().is_empty(), true);
            });
        }
        Dialog::Pictures => {
            ui.dialog("Load pictures from the internet?", 430.0, 200.0, |ui, mut a| {
                let text = ui.theme.text;
                ui.note("This text refers to pictures on other websites. Loading them tells those websites your internet address.", BODY, &mut a, 0.0, text);
                done = buttons(ui, &mut a, "Load", true, true);
            });
        }
        Dialog::Rule(draft) => {
            let problem = app.rule_problem(draft);
            let several = app.settings.profiles.len() > 1;
            ui.dialog(if draft.existing.is_some() { "Edit rule" } else { "New rule" }, 480.0, if several { 392.0 } else { 350.0 }, |ui, mut a| {
                let theme = ui.theme;
                for (key, name, hint, text) in [("rule from", "When this is recognised", "Text as it was misread", &mut draft.rule.original), ("rule to", "Show and read this", "Leave empty to remove it", &mut draft.rule.replacement)] {
                    ui.label(name, SMALL, &a.take_top(16.0, 4.0), 0.0, theme.muted);
                    let mut row = a.take_top(CONTROL, 12.0);
                    let listen = row.take_right(CONTROL, 6.0);
                    ui.field(key, name, hint, text, &row);
                    if Button::symbol(icon::SOUND, "Listen").when(!text.trim().is_empty()).show(ui, (key, "listen"), &listen) {
                        app.sample(text);
                    }
                }
                let mut half = a.take_top(28.0, 6.0);
                let left = half.take_left((half.w - 24.0) / 2.0, 24.0);
                if ui.switch("whole", "Whole words only", draft.rule.whole_word, &left) { draft.rule.whole_word ^= true }
                if ui.switch("exact", "Match capitals", draft.rule.case_sensitive, &half) { draft.rule.case_sensitive ^= true }
                if several {
                    let name = format!("Only for “{}”", app.settings.profile().name);
                    if ui.switch("own", &name, draft.own, &a.take_top(28.0, 6.0)) { draft.own ^= true }
                }
                ui.label(problem.unwrap_or(""), SMALL, &a.take_top(18.0, 0.0), 0.0, theme.warn);
                done = buttons(ui, &mut a, "Save rule", problem.is_none(), true);
            });
        }
    }
    let kind = std::mem::discriminant(&dialog);
    app.dialog = Some(dialog);
    match done {
        Done::No => return,
        Done::Cancel => app.dialog = None,
        Done::Accept => match app.dialog.as_ref().filter(|d| std::mem::discriminant(*d) == kind) {
            Some(Dialog::Name { .. }) => app.finish_name(),
            Some(Dialog::Rule(_)) => app.finish_rule(),
            Some(Dialog::Pictures) => {
                app.dialog = None;
                app.effects.push(Effect::LoadPictures);
            }
            None => {}
        },
    }
    if app.dialog.is_none() {
        for name in ["name", "rule from", "rule to"] {
            ui.memory.fields.remove(&id(name));
        }
    }
    ui.again = true;
}
fn toast(app: &mut App, ui: &mut Ui) {
    let Some(toast) = &app.toast else { return };
    let (theme, window) = (ui.theme, ui.size());
    let text = toast.text.clone();
    let w = (ui.fonts.width(&text, BODY) + 118.0).min(window.w - 32.0);
    let r = R::new((window.w - w) / 2.0, window.h - STATUS_BAR - 58.0, w, 44.0);
    ui.canvas.shadow(&r, 9.0, 0.4);
    ui.canvas.round(&r, 9.0, if theme.dark { Color::new(0x323A49) } else { Color::new(0x2A3342) });
    let mut inner = r.pad(16.0, 6.0);
    let undo = inner.take_right(66.0, 10.0);
    let own = id("undo");
    let t = ui.touch(own, &undo, true, Cursor::Hand);
    if t.over { ui.canvas.round(&undo, 6.0, Color::new(0xFFFFFF).fade(0.1)) }
    let fonts = ui.fonts.clone();
    ui.canvas.text(&fonts, "Undo", STRONG, &undo, 0.5, Color::new(0x9CC2FF));
    ui.canvas.text(&fonts, &text, BODY, &inner, 0.0, Color::new(0xF4F6FA));
    if ui.shows_focus(t.focused) { ui.focus_ring(&undo, 6.0) }
    ui.describe(Node { id: id("toast"), role: Role::Status, name: text, value: None, area: inner, enabled: true, focusable: false, on: None, number: None });
    ui.describe(Node { id: own, role: Role::Button, name: "Undo".into(), value: None, area: undo, enabled: true, focusable: true, on: None, number: None });
    if t.clicked {
        app.undo();
        ui.again = true;
    }
}

// ---- A short message over the game ----

const NOTICE_FONT: Font = Font::ui(14).bold();
pub fn notice_size(fonts: &Fonts, text: &str) -> (f32, f32) {
    let (w, h) = fonts.label(text, NOTICE_FONT, 420.0, Flow::Wrap).size();
    (w.ceil() + 56.0, h.ceil() + 22.0)
}
pub fn notice(ui: &mut Ui, text: &str, mood: Mood) {
    let (theme, all) = (ui.theme, ui.size());
    ui.canvas.fill(&all, theme.card);
    let mut a = all.pad(14.0, 11.0);
    let (symbol, color) = if mood == Mood::Problem { (icon::WARNING, theme.warn) } else { (icon::CHECK, theme.good) };
    let mark = a.take_left(16.0, 11.0);
    ui.icon(symbol, 15, &mark, color);
    a.w += 14.0;
    ui.note(text, NOTICE_FONT, &mut a, 0.0, theme.text);
}

// ---- The small player ----

pub const COMPACT_SIZE: (f32, f32) = (430.0, 128.0);
/// A small window that stays above the game and never takes the keyboard from it. Returns true to go back.
pub fn compact_window(app: &mut App, ui: &mut Ui) -> bool {
    let (theme, all) = (ui.theme, ui.size());
    ui.canvas.fill(&all, theme.card);
    ui.canvas.outline(&all, 0.0, 1.0, theme.line);
    let mut a = all.pad(12.0, 8.0);
    let mut head = a.take_top(26.0, 4.0);
    let back = Button::symbol(icon::EXPAND, "Back to the full window").show(ui, "expand", &head.take_right(28.0, 4.0));
    let activity = app.activity();
    let dot = head.take_left(8.0, 8.0);
    let color = mood_color(ui, activity);
    ui.canvas.circle(dot.x + 4.0, dot.y + 13.0, 4.0, color);
    let problem = app.message.1 == Mood::Problem && activity == Activity::Idle;
    let name = if problem { app.message.0.clone() } else { activity_name(activity).to_string() };
    ui.label(&name, SMALL.bold(), &head, 0.0, if problem { theme.bad } else { theme.text });
    let mut foot = a.take_bottom(34.0, 4.0);

    // The sentence being read, or the last text.
    let text = a;
    let fonts = ui.fonts.clone();
    let (sentence, word) = current_sentence(app);
    if sentence.is_empty() {
        let hint = if app.settings.hotkeys[0].is_empty() { "Read the box to begin".to_string() } else { format!("{} reads the box", app.settings.hotkeys[0]) };
        ui.canvas.text(&fonts, &hint, BODY, &text, 0.0, theme.muted);
    } else {
        let layout = fonts.label(&sentence, Font::ui(15), text.w, Flow::Wrap);
        let areas = word.map_or(Vec::new(), |w| layout.areas(&w));
        // Two lines fit; follow the spoken word through longer sentences.
        let shift = areas.first().map_or(0.0, |f| (f.bottom() - text.h).max(0.0));
        let old = ui.canvas.clip(&text);
        ui.canvas.draw(&fonts, &layout, text.x, text.y - shift, theme.text, false);
        for r in areas {
            let r = R::new(text.x + r.x - 1.5, text.y + r.y - shift, r.w + 3.0, r.h);
            ui.canvas.round(&r, 4.0, theme.mark);
            let limit = ui.canvas.clip(&r);
            ui.canvas.draw(&fonts, &layout, text.x, text.y - shift, theme.on_mark, true);
            ui.canvas.unclip(limit);
        }
        ui.canvas.unclip(old);
    }

    let has_text = !app.text_is_empty();
    let playing = app.reading.as_ref().is_some_and(|r| !r.paused);
    let mut left = |w: f32| foot.take_left(w, 2.0).center(w, 32.0);
    if Button::symbol(icon::PREVIOUS, "Previous sentence").when(app.sentence().is_some()).show(ui, "c previous", &left(32.0)) { app.step_sentence(false) }
    if Button::symbol(if playing { icon::PAUSE } else { icon::PLAY }, if playing { "Pause" } else { "Play" }).when(has_text).show(ui, "c play", &left(36.0)) { app.play_pause() }
    if Button::symbol(icon::NEXT, "Next sentence").when(app.sentence().is_some()).show(ui, "c next", &left(32.0)) { app.step_sentence(true) }
    if Button::symbol(icon::AGAIN, "Read again").when(has_text).show(ui, "c again", &left(32.0)) { app.read_again() }
    if Button::symbol(icon::STOP, "Stop").when(app.reading.is_some() || app.auto.is_some()).show(ui, "c stop", &left(32.0)) { app.stop() }
    let auto = app.auto.is_some();
    let b = Button::new(icon::EYE, "Auto-Read").look(if auto { Look::Main } else { Look::Normal });
    let w = b.width(ui);
    if b.show(ui, "c auto", &foot.take_right(w, 6.0).center(w, 30.0)) { app.toggle_auto() }
    let b = Button::new(icon::PLAY, "Box").when(app.area().is_ok());
    let w = b.width(ui);
    if foot.w > w && b.show(ui, "c box", &foot.take_right(w, 6.0).center(w, 30.0)) { app.read_box() }
    back
}
/// The sentence that is being read and the place of the spoken word in it.
fn current_sentence(app: &App) -> (String, Option<std::ops::Range<u32>>) {
    let Some((r, span)) = app.reading.as_ref().and_then(|r| {
        let word = r.word.unwrap_or(0);
        let w = r.document.words.get(word)?;
        Some((r, r.document.sentences[r.document.sentence_at(w.source.start)]))
    }) else {
        // Nothing is read: show how the text begins, without formatting when that is known.
        let text = app.known_document().map_or_else(|| app.editor.text(), |d| d.spoken.clone());
        return (text.split('\n').find(|l| !l.trim().is_empty()).unwrap_or("").trim().chars().take(200).collect(), None);
    };
    // Spoken text reads better here than the source, which may contain formatting.
    let units: Vec<u16> = r.document.spoken.encode_utf16().skip(span.spoken.start as usize).take((span.spoken.end - span.spoken.start + 1) as usize).collect();
    let word = r.word.and_then(|w| r.document.words.get(w)).filter(|w| w.spoken.start >= span.spoken.start).map(|w| w.spoken.start - span.spoken.start..w.spoken.end - span.spoken.start);
    (String::from_utf16_lossy(&units), word)
}
