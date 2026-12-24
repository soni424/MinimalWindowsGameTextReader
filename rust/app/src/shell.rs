//! Joins the app's state with Windows: windows, messages, shortcuts and the icon beside the clock.
//!
//! Everything lives on one thread. A message borrows the shell, changes it, and leaves a list of effects. Effects run
//! after the borrow has ended, because Windows calls back into the window procedure while carrying them out.
use crate::{
    app::{App, Effect, Mood},
    audio::Output,
    desktop, eyes::Report, log, overlay,
    speech, system::{self, Single}, tray,
    ui::{canvas::Color, text::Fonts, Theme, DARK, LIGHT},
    views::{self, Caption, Frame, CAPTION_BUTTON, COMPACT_SIZE, TITLE_BAR},
    voice::{self, VoiceInfo},
    web,
    window::{self, Reaction, Surface, DRAW_TIMER},
};
use accesskit_windows::QueuedEvents;
use gtr_core::{geometry::{Monitor, Rect}, hotkey::{self, Hotkey}, settings::{self, ACTIONS}};
use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::{atomic::{AtomicIsize, Ordering}, Mutex}, time::{Duration, Instant}};
use windows::{core::*, Win32::{Foundation::*, Graphics::{Dwm::*, Gdi::*}, System::{Com::*, Ole::*}, UI::{Accessibility::*, Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*}}};

const MAIN_CLASS: PCWSTR = w!("GameTextReader.Main");
const FLOAT_CLASS: PCWSTR = w!("GameTextReader.Float");
/// News from other threads waits in `NEWS`.
const NEWS_MESSAGE: u32 = WM_APP + 1;
/// Work the app itself put off, such as saving the settings.
const TICK_TIMER: usize = 2;
/// Looks again whether the window can be seen.
const COVERED_TIMER: usize = 3;
const NOTICE_TIMER: usize = 4;
/// The smallest window in which everything can be reached.
const SMALLEST: (f32, f32) = (560.0, 440.0);

#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Another settings file, for tests.
    pub settings: Option<PathBuf>,
    /// No shortcuts, no icon and no startup entry, for tests.
    pub no_integrations: bool,
    /// Started by Windows at sign-in: stay beside the clock.
    pub startup: bool,
    /// Compute speech but play nothing, for tests.
    pub silent: bool,
}

enum News {
    Speech(speech::Event),
    Eyes(Report),
    Voices(Vec<VoiceInfo>),
    ScreenReader(isize, accesskit::ActionRequest),
    Picture(String, Option<(Vec<u32>, usize, usize)>),
}
static NEWS: Mutex<Vec<News>> = Mutex::new(Vec::new());
static MAIN: AtomicIsize = AtomicIsize::new(0);

/// Passes news to the window thread. Can be called on any thread.
fn deliver(news: News) {
    let first = {
        let mut waiting = NEWS.lock().unwrap_or_else(|e| e.into_inner());
        waiting.push(news);
        waiting.len() == 1
    };
    if first {
        wake();
    }
}
fn wake() {
    let window = main_window();
    if !window.is_invalid() {
        let _ = unsafe { PostMessageW(Some(window), NEWS_MESSAGE, WPARAM(0), LPARAM(0)) };
    }
}
fn main_window() -> HWND {
    HWND(MAIN.load(Ordering::Acquire) as *mut _)
}

struct Notice {
    surface: Surface,
    text: String,
    mood: Mood,
}
struct Shell {
    app: App,
    fonts: Rc<Fonts>,
    theme: Theme,
    animate: bool,
    main: Surface,
    small: Option<Surface>,
    notice: Option<Notice>,
    over_maximize: bool,
    pressed_maximize: bool,
    /// Where the main window is while neither maximised nor minimised.
    normal: Option<Rect>,
    /// A capture from the screen is running; our windows stay out of the picture.
    capturing: Option<(u64, Rect)>,
    /// The message shown last, to notice new ones.
    said: String,
    logging: bool,
    raise: Vec<QueuedEvents>,
}

thread_local! { static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) }; }

fn with<T>(f: impl FnOnce(&mut Shell) -> T) -> Option<T> {
    SHELL.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}
/// Changes the shell and then carries out what follows from it. `change` returns whether windows look different now.
fn handle(change: impl FnOnce(&mut Shell) -> bool) {
    let after = with(|s| {
        if change(s) {
            s.changed();
        }
        s.settle();
        (std::mem::take(&mut s.app.effects), std::mem::take(&mut s.raise))
    });
    let Some((effects, raise)) = after else { return };
    raise.into_iter().for_each(QueuedEvents::raise);
    effects.into_iter().for_each(carry_out);
}

impl Shell {
    fn surface(&mut self, window: HWND) -> Option<&mut Surface> {
        [Some(&mut self.main), self.small.as_mut(), self.notice.as_mut().map(|n| &mut n.surface)].into_iter().flatten().find(|s| s.window == window)
    }
    fn surfaces(&mut self) -> impl Iterator<Item = &mut Surface> {
        [Some(&mut self.main), self.small.as_mut(), self.notice.as_mut().map(|n| &mut n.surface)].into_iter().flatten()
    }
    /// The app changed, so every window that shows it has to be drawn again.
    fn changed(&mut self) {
        let mut covered = false;
        for s in [Some(&mut self.main), self.small.as_mut()].into_iter().flatten() {
            s.stale = true;
            if s.is_visible() {
                // Behind a game nobody sees the picture; a look once a second is enough to notice when that ends.
                if s.is_covered() { covered = true } else { let _ = unsafe { InvalidateRect(Some(s.window), None, false) }; }
            }
        }
        if covered {
            unsafe { SetTimer(Some(self.main.window), COVERED_TIMER, 1000, None) };
        }
    }
    /// What every change may lead to.
    fn settle(&mut self) {
        let window = self.main.window;
        let toast = self.app.toast.is_some();
        let next = self.app.tick();
        if toast && self.app.toast.is_none() {
            self.changed();
        }
        match next {
            Some(wait) => unsafe { SetTimer(Some(window), TICK_TIMER, wait.as_millis() as u32 + 1, None); },
            None => unsafe { let _ = KillTimer(Some(window), TICK_TIMER); },
        }
        self.hide_own_windows();
        if self.app.settings.debug_log != self.logging {
            self.logging = self.app.settings.debug_log;
            log::keep(self.logging.then(|| self.app.store.path.with_file_name("ocr_debug.log")));
            log::note(&format!("Game Text Reader {} ({})", env!("CARGO_PKG_VERSION"), crate::BUILD));
        }
        if self.app.message.0 != self.said {
            self.said = self.app.message.0.clone();
            log::note(&format!("Status: {}", self.said));
            let (text, mood) = self.app.message.clone();
            // In a game nobody sees our window, so problems and switches are shown there for a moment.
            if self.app.settings.notices && mood != Mood::Calm && !self.app.active && self.small.is_none() && !self.app.no_integrations && !overlay::is_open() {
                self.app.effects.push(Effect::Notice(text, mood));
            }
        }
    }
    /// Keeps our windows out of a picture that is being taken of the place where they are.
    /// Returns whether a window just disappeared from captures.
    fn hide_own_windows(&mut self) -> bool {
        if self.capturing.is_none() && self.app.auto.is_none() && !self.main.hidden_from_captures && self.small.as_ref().is_none_or(|s| !s.hidden_from_captures) {
            return false;
        }
        let watched = if self.app.auto.is_some() { self.app.area().ok() } else { None };
        let areas: Vec<Rect> = self.capturing.map(|c| c.1).into_iter().chain(watched).collect();
        let mut hidden = false;
        for s in [Some(&mut self.main), self.small.as_mut()].into_iter().flatten() {
            let in_the_way = !areas.is_empty() && s.is_visible() && areas.iter().any(|a| a.shared_area(&s.bounds()) > 0);
            if in_the_way != s.hidden_from_captures {
                hidden |= s.hide_from_captures(in_the_way) && in_the_way;
            }
        }
        hidden
    }

    fn draw(&mut self, window: HWND) {
        let (app, fonts, theme, animate) = (&mut self.app, &self.fonts, self.theme, self.animate);
        if window == self.main.window {
            let frame = Frame { maximized: unsafe { IsZoomed(window).as_bool() }, active: app.active, over_maximize: self.over_maximize };
            for caption in self.main.draw(fonts, theme, animate, |ui| views::main_window(app, ui, &frame)).into_iter().flatten() {
                // Posted, so the window is not changed while it is being drawn.
                let (message, what) = match caption {
                    Caption::Minimize => (WM_SYSCOMMAND, SC_MINIMIZE as usize),
                    Caption::Maximize => (WM_SYSCOMMAND, if frame.maximized { SC_RESTORE } else { SC_MAXIMIZE } as usize),
                    Caption::Close => (WM_CLOSE, 0),
                };
                let _ = unsafe { PostMessageW(Some(window), message, WPARAM(what), LPARAM(0)) };
            }
            self.raise.extend(self.main.announce());
        } else if let Some(small) = self.small.as_mut().filter(|s| s.window == window) {
            if small.draw(fonts, theme, animate, |ui| views::compact_window(app, ui)).contains(&true) {
                app.effects.push(Effect::SetCompact(false));
            }
            self.raise.extend(small.announce());
        } else if let Some(n) = self.notice.as_mut().filter(|n| n.surface.window == window) {
            let (text, mood) = (&n.text, n.mood);
            n.surface.draw(fonts, theme, animate, |ui| views::notice(ui, text, mood));
        }
    }
    /// Draws after input. The other window shows the same state, so it follows.
    fn react(&mut self, window: HWND, reaction: Reaction) {
        if reaction == Reaction::Draw {
            self.changed();
            self.draw(window);
        }
    }
    fn paint(&mut self, window: HWND, target: HDC) {
        if self.surface(window).is_some_and(|s| s.stale) {
            self.draw(window);
            let _ = unsafe { ValidateRect(Some(window), None) }; // shown right below
        }
        if let Some(s) = self.surface(window) {
            s.show(target);
        }
    }

    fn read_news(&mut self) {
        let news = std::mem::take(&mut *NEWS.lock().unwrap_or_else(|e| e.into_inner()));
        for n in news {
            match n {
                News::Speech(e) => self.app.on_speech(e),
                News::Eyes(r) => {
                    if matches!((&r, &self.capturing), (Report::Read(id, _), Some((ours, _))) if id == ours) {
                        self.capturing = None;
                    }
                    self.app.on_eyes(r)
                }
                News::Voices(v) => self.app.voices_found(v),
                News::Picture(address, picture) => self.app.picture_loaded(&address, picture),
                News::ScreenReader(window, request) => {
                    let window = HWND(window as *mut _);
                    if let Some(s) = self.surface(window) {
                        s.carry_out(request);
                        self.draw(window);
                    }
                }
            }
        }
    }
    fn remember_place(&mut self) {
        let window = self.main.window;
        let maximized = unsafe { IsZoomed(window).as_bool() };
        if self.main.is_visible() {
            if !maximized {
                self.normal = Some(self.main.bounds());
            }
            let old = self.app.settings.window.clone();
            if let Some(r) = self.normal {
                self.app.settings.window = settings::Window { width: r.width(), height: r.height(), position: Some((r.left, r.top)), maximized };
            }
            if self.app.settings.window != old {
                self.app.changed();
            }
        }
        if let Some(b) = self.small.as_ref().map(|s| s.bounds()).filter(|b| self.app.settings.compact_position != Some((b.left, b.top))) {
            self.app.settings.compact_position = Some((b.left, b.top));
            self.app.changed();
        }
    }
    fn update_tip(&self) {
        if self.tray_shown() {
            tray::set_tip(self.main.window, if self.app.auto.is_some() { "Game Text Reader - Auto-Read is on" } else { "Game Text Reader" });
        }
    }
    fn tray_shown(&self) -> bool {
        !self.app.no_integrations && self.app.tray
    }
}

/// The colours to use: the owner's choice, that of Windows, or the high contrast colours of Windows.
fn current_theme(choice: settings::Theme) -> Theme {
    let mut contrast = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    let _ = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, contrast.cbSize, Some(&mut contrast as *mut _ as *mut _), Default::default()) };
    if contrast.dwFlags.contains(HCF_HIGHCONTRASTON) {
        let color = |index| { let c = unsafe { GetSysColor(index) }; Color::new((c & 0xFF) << 16 | c & 0xFF00 | c >> 16 & 0xFF) };
        return Theme::contrast(color(COLOR_WINDOW), color(COLOR_WINDOWTEXT), color(COLOR_HIGHLIGHT), color(COLOR_HIGHLIGHTTEXT), color(COLOR_HOTLIGHT));
    }
    let dark = match choice { settings::Theme::System => desktop::prefers_dark(), settings::Theme::Dark => true, settings::Theme::Light => false };
    if dark { DARK } else { LIGHT }
}
fn allows_animation() -> bool {
    let mut on = BOOL(1);
    let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), Default::default()) };
    on.as_bool()
}

/// Carries out an effect while the shell is free.
fn carry_out(effect: Effect) {
    let window = main_window();
    match effect {
        Effect::ApplyTheme => {
            handle(|s| {
                (s.theme, s.animate) = (current_theme(s.app.settings.theme), allows_animation());
                let theme = s.theme;
                let main = s.main.window;
                s.surfaces().for_each(|w| w.dress(&theme, w.window != main));
                true
            });
        }
        Effect::ApplyHotkeys => handle(apply_hotkeys),
        Effect::ShowMain => show_main(),
        Effect::HideMain => hide_main(),
        Effect::SetCompact(on) => set_compact(on),
        Effect::ReadScreen(id, area) => {
            let hidden = with(|s| {
                s.capturing = Some((id, area));
                s.hide_own_windows()
            });
            if hidden == Some(true) {
                wait_for_screen();
            }
            with(|s| s.app.eyes.read_screen(id, area));
        }
        Effect::EditArea(area) => open_overlay(area, true),
        Effect::SelectSnippet => open_overlay(None, false),
        Effect::Notice(text, mood) => show_notice(text, mood),
        Effect::SetStartup(on) => {
            let result = if with(|s| s.app.no_integrations) == Some(true) { Ok(()) } else { system::set_startup(on) };
            handle(|s| {
                match result {
                    Ok(()) => {
                        (s.app.settings.start_with_windows, s.app.other_startup) = (on, None);
                        s.app.changed();
                    }
                    Err(e) => s.app.say_status(format!("Windows did not allow this change: {e}"), Mood::Problem),
                }
                true
            });
        }
        Effect::OpenAddress(address) => {
            if gtr_core::markdown::is_safe_link(&address) {
                system::open(&address);
            }
        }
        Effect::OpenFolder(folder) => {
            let _ = std::fs::create_dir_all(&folder);
            system::open(&folder.to_string_lossy());
        }
        Effect::ChooseImport => {
            if let Some(file) = system::choose_settings(window) {
                handle(|s| {
                    s.app.import(&file);
                    true
                });
            }
        }
        Effect::LoadPictures => {
            for address in with(|s| s.app.pictures_to_load()).unwrap_or_default() {
                std::thread::spawn(move || {
                    let picture = web::picture(&address);
                    deliver(News::Picture(address, picture))
                });
            }
            handle(|_| true);
        }
        Effect::Quit => {
            with(|s| {
                s.remember_place();
                s.app.stop();
                s.app.effects.clear();
                s.app.save_now();
                if s.tray_shown() {
                    tray::remove(s.main.window);
                }
            });
            overlay::cancel();
            let _ = unsafe { DestroyWindow(window) };
        }
    }
}
/// Waits until the screen shows the current windows, about two pictures long.
fn wait_for_screen() {
    for _ in 0..2 {
        let _ = unsafe { DwmFlush() };
    }
}
fn apply_hotkeys(s: &mut Shell) -> bool {
    let window = Some(s.main.window);
    for i in 0..ACTIONS.len() as i32 {
        let _ = unsafe { UnregisterHotKey(window, i) };
    }
    // While new keys are being recorded they must reach the window.
    if s.app.recording.is_some() || s.app.no_integrations {
        return true;
    }
    for i in 0..ACTIONS.len() {
        let text = s.app.settings.hotkeys[i].clone();
        let result = Hotkey::parse(&text).and_then(|h| match h {
            None => Ok(()),
            Some(h) => {
                let modifiers = [(hotkey::ALT, MOD_ALT), (hotkey::CTRL, MOD_CONTROL), (hotkey::SHIFT, MOD_SHIFT), (hotkey::WIN, MOD_WIN)].iter().filter(|m| h.modifiers & m.0 != 0).fold(MOD_NOREPEAT, |all, m| all | m.1);
                unsafe { RegisterHotKey(window, i as i32, modifiers, h.key) }.map_err(|e| {
                    if e.code() == ERROR_HOTKEY_ALREADY_REGISTERED.to_hresult() { format!("{text} is already used by another program.") } else { format!("Windows refused {text}: {}", e.message()) }
                })
            }
        });
        if let Err(problem) = result {
            log::note(&format!("Shortcut {text}: {problem}"));
            if s.app.keep_old_hotkey(i, &problem) {
                return apply_hotkeys(s);
            }
            s.app.hotkey_problems[i] = problem;
        }
    }
    true
}
fn open_overlay(area: Option<Rect>, adjustable: bool) {
    if overlay::is_open() {
        return;
    }
    // The still picture shows what is behind our windows.
    let hidden = with(|s| s.surfaces().filter(|w| w.is_visible()).map(|w| w.hide_from_captures(true)).fold(false, |any, h| any | h));
    if hidden == Some(true) {
        wait_for_screen();
    }
    let Some(fonts) = with(|s| s.fonts.clone()) else { return };
    let opened = overlay::open(area, adjustable, fonts, move |chosen| {
        handle(|s| {
            match chosen {
                Some((area, _)) if adjustable => s.app.area_chosen(area),
                Some((_, frame)) => s.app.snippet_chosen(frame),
                None => {}
            }
            true
        });
    });
    handle(|s| {
        s.surfaces().for_each(|w| { w.hide_from_captures(false); });
        if let Err(problem) = opened {
            s.app.say_status(problem, Mood::Problem);
        }
        false
    });
}

fn show_main() {
    let Some((window, maximized)) = with(|s| (s.main.window, s.app.settings.window.maximized)) else { return };
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        } else if !IsWindowVisible(window).as_bool() {
            // Cloaked until the first picture is ready, or a black window would flash up.
            cloak(window, true);
            let _ = ShowWindow(window, if maximized { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL });
            let _ = UpdateWindow(window);
            cloak(window, false);
        }
        let _ = SetForegroundWindow(window);
    }
    // The first look at the app also needs its voices.
    handle(|_| true);
}
fn cloak(window: HWND, on: bool) {
    let value = BOOL::from(on);
    let _ = unsafe { DwmSetWindowAttribute(window, DWMWA_CLOAK, &value as *const _ as *const _, 4) };
}
fn hide_main() {
    with(|s| s.remember_place());
    let _ = unsafe { ShowWindow(main_window(), SW_HIDE) };
    with(|s| {
        s.main.forget_picture();
        s.app.editor.forget_layouts();
    });
}
fn set_compact(on: bool) {
    if !on {
        let old = with(|s| {
            s.remember_place();
            s.app.compact = false;
            s.small.take()
        });
        if let Some(Some(small)) = old {
            let _ = unsafe { DestroyWindow(small.window) };
            show_main();
        }
        return;
    }
    if with(|s| s.small.is_some()) != Some(false) {
        return;
    }
    let place = with(|s| s.app.settings.compact_position).flatten();
    let monitors = desktop::monitors();
    let monitor = place.and_then(|(x, y)| monitors.iter().find(|m| m.bounds.contains(x + 8, y + 8))).or(monitors.first()).cloned().unwrap_or_default();
    let scale = monitor.dpi.max(96) as f32 / 96.0;
    let (w, h) = ((COMPACT_SIZE.0 * scale).round() as i32, (COMPACT_SIZE.1 * scale).round() as i32);
    let (x, y) = place.unwrap_or((monitor.work.right - w - 24, monitor.work.top + 24));
    let (x, y) = (x.clamp(monitor.work.left, (monitor.work.right - w).max(monitor.work.left)), y.clamp(monitor.work.top, (monitor.work.bottom - h).max(monitor.work.top)));
    let Some(window) = create_float(w!("Game Text Reader - small player"), WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, x, y, w, h) else { return };
    hide_main();
    handle(|s| {
        let small = surface(window, "Game Text Reader, small player");
        small.dress(&s.theme, true);
        s.small = Some(small);
        s.app.compact = true;
        true
    });
    let _ = unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
}
fn show_notice(text: String, mood: Mood) {
    let monitors = desktop::monitors();
    let front = desktop::Target::foreground().and_then(|t| t.bounds());
    let monitor = front.and_then(|f| monitors.iter().max_by_key(|m| m.bounds.shared_area(&f))).or(monitors.first()).cloned().unwrap_or_default();
    let scale = monitor.dpi.max(96) as f32 / 96.0;
    let Some((w, h)) = with(|s| views::notice_size(&s.fonts, &text)) else { return };
    let (w, h) = ((w * scale).ceil() as i32, (h * scale).ceil() as i32);
    let (x, y) = ((monitor.bounds.left + monitor.bounds.right - w) / 2, monitor.bounds.top + (28.0 * scale) as i32);
    let old = with(|s| s.notice.take()).flatten();
    if let Some(old) = old {
        let _ = unsafe { DestroyWindow(old.surface.window) };
    }
    // Clicks go through to the game.
    let Some(window) = create_float(w!("Game Text Reader - notice"), WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT, x, y, w, h) else { return };
    let _ = unsafe { SetLayeredWindowAttributes(window, COLORREF(0), 240, LWA_ALPHA) };
    with(|s| {
        let mut surface = surface(window, "Game Text Reader, notice");
        surface.dress(&s.theme, true);
        surface.hide_from_captures(true); // it must never be read aloud
        s.notice = Some(Notice { surface, text, mood });
        unsafe { SetTimer(Some(s.main.window), NOTICE_TIMER, if mood == Mood::Problem { 3500 } else { 1600 }, None) };
    });
    let _ = unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
}
fn surface(window: HWND, title: &str) -> Surface {
    let number = window.0 as isize;
    Surface::new(window, title, move |request| deliver(News::ScreenReader(number, request)))
}
fn create_float(title: PCWSTR, look: WINDOW_EX_STYLE, x: i32, y: i32, w: i32, h: i32) -> Option<HWND> {
    unsafe { CreateWindowExW(look, FLOAT_CLASS, title, WS_POPUP, x, y, w, h, None, None, Some(window::instance()), None) }.ok()
}

/// Closing keeps the app beside the clock, unless there is no icon to come back from or the owner wants it to end.
fn close_main() {
    let Some((stays, first)) = with(|s| {
        let stays = s.tray_shown() && s.app.settings.close_to_tray;
        (stays, stays && !std::mem::replace(&mut s.app.settings.knows_tray, true))
    }) else { return };
    if !stays {
        return carry_out(Effect::Quit);
    }
    hide_main();
    if first {
        handle(|s| {
            s.app.changed();
            tray::tell(s.main.window, "Still running", "The shortcuts keep working. Right-click this icon to quit.");
            false
        });
    }
}
fn tray_choice(choice: tray::Choice) {
    use tray::Choice as C;
    match choice {
        C::Show => {
            set_compact(false);
            show_main()
        }
        C::Quit => carry_out(Effect::Quit),
        C::Small => {
            let on = with(|s| s.small.is_none()).unwrap_or(false);
            carry_out(Effect::SetCompact(on))
        }
        C::Box => handle(|s| { s.app.read_box(); true }),
        C::Snippet => carry_out(Effect::SelectSnippet),
        C::Again => handle(|s| { s.app.read_again(); true }),
        C::Auto => handle(|s| { s.app.toggle_auto(); s.update_tip(); true }),
        C::Stop => handle(|s| { s.app.stop(); s.update_tip(); true }),
    }
}

/// Messages both kinds of window treat the same.
fn common(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    match message {
        WM_ERASEBKGND => Some(LRESULT(1)),
        WM_PAINT => {
            let mut p = PAINTSTRUCT::default();
            let target = unsafe { BeginPaint(window, &mut p) };
            handle(|s| {
                s.paint(window, target);
                false
            });
            let _ = unsafe { EndPaint(window, &p) };
            Some(LRESULT(0))
        }
        WM_DPICHANGED => {
            with(|s| if let Some(s) = s.surface(window) { (s.scale, s.stale) = ((w.0 & 0xFFFF) as f32 / 96.0, true) });
            let r = unsafe { *(l.0 as *const RECT) };
            let _ = unsafe { SetWindowPos(window, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE) };
            Some(LRESULT(0))
        }
        WM_GETOBJECT => {
            let answer = with(|s| s.surface(window).and_then(|s| s.answer_screen_reader(w, l))).flatten();
            answer.map(Into::into) // may call back into this window, so the shell must be free here
        }
        WM_TIMER if w.0 == DRAW_TIMER => {
            handle(|s| {
                if s.surface(window).is_some_and(|s| s.is_visible()) { s.draw(window) } else { let _ = unsafe { KillTimer(Some(window), DRAW_TIMER) }; }
                false
            });
            Some(LRESULT(0))
        }
        WM_EXITSIZEMOVE => {
            handle(|s| {
                s.remember_place();
                false
            });
            Some(LRESULT(0))
        }
        WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_MOUSEWHEEL | WM_CAPTURECHANGED | WM_KEYDOWN | WM_SYSKEYDOWN | WM_CHAR | WM_SYSCHAR | WM_SETCURSOR | WM_IME_STARTCOMPOSITION | WM_IME_COMPOSITION => {
            let mut result = Reaction::Pass;
            handle(|s| {
                result = s.surface(window).map_or(Reaction::Pass, |s| s.message(message, w, l));
                s.react(window, result);
                false
            });
            // Windows wants to know that the cursor was set.
            (result != Reaction::Pass).then_some(LRESULT((message == WM_SETCURSOR) as isize))
        }
        _ => None,
    }
}

unsafe extern "system" fn float_procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        // Clicks must not take the keyboard from the game.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => {
            let free = with(|s| s.surface(window).is_some_and(|s| { let (x, y) = s.place(l.0 as i16 as i32, (l.0 >> 16) as i16 as i32, true); s.memory.spot_at(x, y).is_none() }));
            return LRESULT(if free == Some(true) { HTCAPTION } else { HTCLIENT } as isize);
        }
        _ => {}
    }
    common(window, message, w, l).unwrap_or_else(|| DefWindowProcW(window, message, w, l))
}

fn frame_width(window: HWND) -> i32 {
    unsafe {
        let dpi = GetDpiForWindow(window);
        GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
    }
}
/// Where the mouse is: the app draws its own title bar, but Windows moves, sizes and arranges the window.
fn hit_test(window: HWND, l: LPARAM) -> u32 {
    let (sx, sy) = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(window, &mut r) };
    let edge = frame_width(window);
    if unsafe { !IsZoomed(window).as_bool() } && sy < r.top + edge * 2 / 3 {
        return if sx < r.left + 2 * edge { HTTOPLEFT } else if sx >= r.right - 2 * edge { HTTOPRIGHT } else { HTTOP };
    }
    with(|s| {
        let (x, y) = s.main.place(sx, sy, true);
        let mut client = RECT::default();
        let _ = unsafe { GetClientRect(window, &mut client) };
        let from_right = client.right as f32 / s.main.scale - x;
        if y >= TITLE_BAR { HTCLIENT } else if (CAPTION_BUTTON..2.0 * CAPTION_BUTTON).contains(&from_right) { HTMAXBUTTON } else if s.main.memory.spot_at(x, y).is_some() { HTCLIENT } else { HTCAPTION }
    }).unwrap_or(HTCLIENT)
}

unsafe extern "system" fn main_procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let done = LRESULT(0);
    match message {
        WM_NCCALCSIZE if w.0 != 0 => {
            let p = &mut *(l.0 as *mut NCCALCSIZE_PARAMS);
            let top = p.rgrc[0].top;
            let result = DefWindowProcW(window, message, w, l);
            // Only the title bar becomes ours; the thin borders for sizing stay.
            p.rgrc[0].top = top + if IsZoomed(window).as_bool() { frame_width(window) } else { 0 };
            return result;
        }
        WM_NCHITTEST => {
            let place = DefWindowProcW(window, message, w, l);
            return if place.0 as u32 == HTCLIENT { LRESULT(hit_test(window, l) as isize) } else { place };
        }
        WM_GETMINMAXINFO => {
            let info = &mut *(l.0 as *mut MINMAXINFO);
            let scale = GetDpiForWindow(window) as f32 / 96.0;
            info.ptMinTrackSize = POINT { x: (SMALLEST.0 * scale) as i32 + 2 * frame_width(window), y: (SMALLEST.1 * scale) as i32 + frame_width(window) };
            return done;
        }
        // The maximise button belongs to Windows, which offers window layouts over it.
        WM_NCMOUSEMOVE => {
            let over = w.0 as u32 == HTMAXBUTTON;
            if over {
                let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: window, dwHoverTime: 0 });
            }
            handle(|s| std::mem::replace(&mut s.over_maximize, over) != over);
        }
        WM_NCMOUSELEAVE => handle(|s| {
            s.pressed_maximize = false;
            std::mem::replace(&mut s.over_maximize, false)
        }),
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => {
            handle(|s| {
                let open = s.main.memory.popup_open();
                s.main.memory.close_popup();
                s.pressed_maximize = w.0 as u32 == HTMAXBUTTON;
                open
            });
            if w.0 as u32 == HTMAXBUTTON {
                return done;
            }
        }
        WM_NCLBUTTONUP if w.0 as u32 == HTMAXBUTTON => {
            if with(|s| std::mem::take(&mut s.pressed_maximize)) == Some(true) {
                let what = if IsZoomed(window).as_bool() { SC_RESTORE } else { SC_MAXIMIZE };
                let _ = PostMessageW(Some(window), WM_SYSCOMMAND, WPARAM(what as usize), LPARAM(0));
            }
            return done;
        }
        WM_SIZE => {
            if w.0 as u32 == SIZE_MINIMIZED {
                with(|s| s.main.forget_picture());
            } else {
                handle(|s| {
                    s.main.stale = true;
                    let _ = InvalidateRect(Some(window), None, false);
                    false
                });
                let _ = UpdateWindow(window);
            }
            return done;
        }
        WM_ACTIVATE => {
            let active = w.0 as u32 & 0xFFFF != WA_INACTIVE;
            handle(|s| {
                s.app.active = active;
                if active {
                    s.app.wake_voice();
                }
                let events = s.main.focus_changed(active);
                s.raise.extend(events);
                if !active && s.app.recording.take().is_some() {
                    s.app.effects.push(Effect::ApplyHotkeys);
                }
                true
            });
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if with(|s| s.app.recording.is_some()) == Some(true) => {
            let key = VIRTUAL_KEY(w.0 as u16);
            if ![VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].contains(&key) {
                handle(|s| {
                    let modifiers = window::modifiers();
                    if key == VK_ESCAPE && modifiers == 0 {
                        s.app.recording = None;
                        s.app.effects.push(Effect::ApplyHotkeys);
                    } else {
                        s.app.record(modifiers, key.0.into());
                    }
                    true
                });
            }
            return done;
        }
        // The box overlay covers the game, so there is nothing to read meanwhile.
        WM_HOTKEY if overlay::is_open() => return done,
        WM_HOTKEY => {
            log::note(&format!("Shortcut {}", ACTIONS.get(w.0).map_or("?", |a| a.0)));
            handle(|s| {
                s.app.action(w.0);
                s.update_tip();
                true
            });
            return done;
        }
        NEWS_MESSAGE => {
            handle(|s| {
                let on = s.app.auto.is_some();
                s.read_news();
                if on != s.app.auto.is_some() {
                    s.update_tip();
                }
                true
            });
            return done;
        }
        WM_TIMER if w.0 == TICK_TIMER => {
            handle(|_| false);
            return done;
        }
        WM_TIMER if w.0 == COVERED_TIMER => {
            let _ = KillTimer(Some(window), COVERED_TIMER);
            handle(|s| s.main.stale);
            return done;
        }
        WM_TIMER if w.0 == NOTICE_TIMER => {
            let _ = KillTimer(Some(window), NOTICE_TIMER);
            if let Some(Some(old)) = with(|s| s.notice.take()) {
                let _ = DestroyWindow(old.surface.window);
            }
            return done;
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => carry_out(Effect::ApplyTheme),
        WM_DISPLAYCHANGE => handle(|s| {
            s.app.screens_changed();
            true
        }),
        WM_DROPFILES => {
            let file = system::dropped_file(HDROP(w.0 as *mut _));
            handle(|s| {
                match file {
                    Some(f) => s.app.open_file(&f),
                    None => s.app.say_status("Drop one .txt or .md file to read it.", Mood::Problem),
                }
                true
            });
            return done;
        }
        tray::TRAY_MESSAGE => {
            match l.0 as u32 & 0xFFFF {
                WM_LBUTTONUP | tray::KEY_SELECT => tray_choice(tray::Choice::Show),
                WM_CONTEXTMENU => {
                    let state = with(|s| (s.app.settings.hotkeys.clone(), s.app.auto.is_some(), s.small.is_some(), s.app.reading.is_some() || s.app.auto.is_some(), !s.app.text_is_empty()));
                    if let Some((keys, auto, small, can_stop, has_text)) = state {
                        if let Some(choice) = tray::menu(window, &tray::State { keys: &keys, auto, small, can_stop, has_text }) {
                            tray_choice(choice);
                        }
                    }
                }
                _ => {}
            }
            return done;
        }
        WM_CLOSE => {
            close_main();
            return done;
        }
        WM_ENDSESSION if w.0 != 0 => {
            with(|s| {
                s.remember_place();
                s.app.save_now();
            });
            return done;
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return done;
        }
        _ if message == show_message() => {
            tray_choice(tray::Choice::Show);
            return done;
        }
        _ if message == taskbar_message() => {
            // The taskbar was started again and has forgotten the icon.
            with(|s| if !s.app.no_integrations { s.app.tray = tray::add(window, "Game Text Reader") });
            return done;
        }
        _ => {}
    }
    common(window, message, w, l).unwrap_or_else(|| DefWindowProcW(window, message, w, l))
}
fn show_message() -> u32 {
    static NUMBER: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *NUMBER.get_or_init(|| unsafe { RegisterWindowMessageW(w!("GameTextReader.Show")) })
}
fn taskbar_message() -> u32 {
    static NUMBER: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *NUMBER.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}
unsafe extern "system" fn front_changed(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    handle(|s| {
        s.app.front_changed();
        s.main.stale // it may have become visible
    });
}

/// The saved place, moved onto a screen if that screen is gone, and never larger than it.
fn starting_place(wish: &settings::Window, monitors: &[Monitor]) -> Rect {
    let known = wish.position.and_then(|(x, y)| monitors.iter().find(|m| m.bounds.contains(x + 20, y + 20)));
    let monitor = known.or(monitors.first()).cloned().unwrap_or_else(|| Monitor { work: Rect::new(0, 0, 1280, 720), dpi: 96, ..Default::default() });
    let work = monitor.work;
    // Sizes are saved in pixels. Without a saved place they are the default, meant for a scale of 100 %.
    let scale = if wish.position.is_some() { 1.0 } else { monitor.dpi.max(96) as f32 / 96.0 };
    let (w, h) = (((wish.width as f32 * scale) as i32).min(work.width()), ((wish.height as f32 * scale) as i32).min(work.height()));
    let (x, y) = wish.position.filter(|_| known.is_some()).unwrap_or(((work.left + work.right - w) / 2, (work.top + work.bottom - h) / 2));
    let (x, y) = (x.clamp(work.left - 8, work.right - w + 8), y.clamp(work.top, work.bottom - h));
    Rect::new(x, y, x + w, y + h)
}
/// Brings the running app to the front instead of starting another.
fn show_running() {
    unsafe {
        if let Ok(window) = FindWindowW(MAIN_CLASS, None) {
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&mut process));
            let _ = AllowSetForegroundWindow(process);
            let _ = PostMessageW(Some(window), show_message(), WPARAM(0), LPARAM(0));
        }
    }
}
/// An earlier version would fight over the same shortcuts and settings. Returns false when the owner gives up.
fn older_version_is_gone(quiet: bool) -> bool {
    if quiet {
        // At sign-in both may start; the earlier version can be on its way out after an update.
        let start = Instant::now();
        while system::older_version_runs() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    while system::older_version_runs() {
        let answer = unsafe { MessageBoxW(None, w!("An earlier version of Game Text Reader is still running. Both would use the same shortcuts and settings.\n\nQuit it first: right-click its icon beside the clock and choose Quit. Then choose Retry."), w!("Game Text Reader"), MB_RETRYCANCEL | MB_ICONINFORMATION | MB_SETFOREGROUND) };
        if answer != IDRETRY {
            return false;
        }
    }
    true
}

/// Runs the app until it is closed. Returns the exit code.
pub fn run(options: Options) -> i32 {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
    }
    let shared = options.settings.is_none();
    let _single = if shared {
        let Some(single) = Single::claim() else {
            if !options.startup {
                show_running();
            }
            return 0;
        };
        if !options.no_integrations && !older_version_is_gone(options.startup) {
            return 0;
        }
        Some(single)
    } else {
        None
    };
    let folder = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join("GameTextReader");
    let file = options.settings.clone().unwrap_or_else(|| folder.join("config.json"));
    // The earliest versions kept their settings beside the program.
    let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| vec![p.join("config.json"), p.join("_internal").join("config.json")])).unwrap_or_default();
    let output = if options.silent { Output::Nowhere } else { Output::Speakers };
    let mut app = App::new(file, if shared { &beside } else { &[] }, output, options.no_integrations, |e| deliver(News::Speech(e)), |r| deliver(News::Eyes(r)));
    app.quiet_start = options.startup;
    let fonts = match Fonts::new() {
        Ok(f) => f,
        Err(e) => {
            unsafe { MessageBoxW(None, &HSTRING::from(format!("The text system of Windows could not be started: {}", e.message())), w!("Game Text Reader"), MB_ICONERROR) };
            return 1;
        }
    };

    window::register(MAIN_CLASS, Some(main_procedure));
    window::register(FLOAT_CLASS, Some(float_procedure));
    let place = starting_place(&app.settings.window, &desktop::monitors());
    let created = unsafe { CreateWindowExW(WS_EX_APPWINDOW, MAIN_CLASS, w!("Game Text Reader"), WS_OVERLAPPEDWINDOW, place.left, place.top, place.width(), place.height(), None, None, Some(window::instance()), None) };
    let Ok(window) = created else { return 1 };
    MAIN.store(window.0 as isize, Ordering::Release);
    let main = surface(window, "Game Text Reader");
    let theme = current_theme(app.settings.theme);
    SHELL.with(|s| *s.borrow_mut() = Some(Shell { app, fonts, theme, animate: true, main, small: None, notice: None, over_maximize: false, pressed_maximize: false, normal: Some(place), capturing: None, said: "Ready".into(), logging: false, raise: Vec::new() }));
    unsafe {
        // Makes Windows ask again for the size of the title bar, which is ours now.
        let _ = SetWindowPos(window, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        DragAcceptFiles(window, true);
    }
    wake(); // for news that arrived before there was a window
    carry_out(Effect::ApplyTheme);
    if !options.no_integrations {
        with(|s| s.app.tray = tray::add(window, "Game Text Reader"));
        handle(|s| {
            // The switch shows what Windows really does. An entry of a copy that was moved or removed is repaired.
            use system::Startup::*;
            let state = system::startup_state();
            s.app.settings.start_with_windows = state == On || state == Broken && shared && system::set_startup(true).is_ok();
            s.app.other_startup = if let Other(program) = state { Some(program) } else { None };
            false
        });
    }
    carry_out(Effect::ApplyHotkeys);
    std::thread::spawn(|| {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        deliver(News::Voices(voice::list()))
    });
    let hook = unsafe { SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(front_changed), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) };
    let has_icon = with(|s| s.tray_shown()) == Some(true);
    if !options.startup || !has_icon {
        show_main();
    }

    let mut message = MSG::default();
    let code = loop {
        match unsafe { GetMessageW(&mut message, None, 0, 0) }.0 {
            0 => break message.wParam.0 as i32,
            -1 => break 1,
            _ => unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            },
        }
    };
    let _ = unsafe { UnhookWinEvent(hook) };
    MAIN.store(0, Ordering::Release);
    // Everything is saved. A voice engine that hangs must not keep the program alive unseen.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(3));
        let _ = unsafe { windows::Win32::System::Threading::TerminateProcess(windows::Win32::System::Threading::GetCurrentProcess(), 0) };
    });
    // Ends the speech and capture threads.
    drop(SHELL.with(|s| s.borrow_mut().take()));
    unsafe { OleUninitialize() };
    code
}

#[cfg(test)]
mod tests {
    use super::*;
    fn monitors() -> Vec<Monitor> {
        vec![Monitor { device: "1".into(), bounds: Rect::new(0, 0, 1920, 1080), work: Rect::new(0, 0, 1920, 1020), dpi: 120, primary: true }, Monitor { device: "2".into(), bounds: Rect::new(1920, 0, 4480, 1600), work: Rect::new(1920, 0, 4480, 1540), dpi: 144, primary: false }]
    }
    fn wish(width: i32, height: i32, position: Option<(i32, i32)>) -> settings::Window {
        settings::Window { width, height, position, maximized: false }
    }
    #[test]
    fn the_window_returns_to_its_place() {
        assert_eq!(starting_place(&wish(900, 700, Some((2000, 100))), &monitors()), Rect::new(2000, 100, 2900, 800));
    }
    #[test]
    fn a_missing_screen_brings_the_window_to_the_first_one() {
        assert_eq!(starting_place(&wish(900, 700, Some((-3000, 100))), &monitors()), Rect::new(510, 160, 1410, 860));
        assert_eq!(starting_place(&wish(5000, 5000, Some((1900, 900))), &monitors()[..1]), Rect::new(0, 0, 1920, 1020));
    }
    #[test]
    fn the_first_start_is_centred_and_scaled() {
        assert_eq!(starting_place(&wish(1000, 600, None), &monitors()), Rect::new(335, 135, 1585, 885));
    }
}
