//! Lets the owner draw a box on the screen, over a still picture of it, so text cannot disappear meanwhile.
use crate::{capture::Camera, desktop, ui::{canvas::{Canvas, Color, R}, id, key, text::{Font, Fonts}, widgets::*, Input, Memory, Ui, DARK}, window};
use gtr_core::{geometry::{Monitor, Rect}, pixels::Frame, selection::{Grip, Selection}};
use std::{cell::RefCell, rc::Rc};
use windows::{core::*, Win32::{Foundation::*, Graphics::Gdi::*, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};

const CLASS: PCWSTR = w!("GameTextReader.Overlay");
thread_local! { static OPEN: RefCell<Option<Overlay>> = const { RefCell::new(None) }; }

/// The chosen box, and the still picture inside it.
pub type Chosen = Option<(Rect, Frame)>;

struct Overlay {
    window: HWND,
    still: Vec<u32>,
    view: Vec<u32>,
    /// All screens together.
    bounds: Rect,
    screens: Vec<Monitor>,
    selection: Selection,
    fonts: Rc<Fonts>,
    memory: Memory,
    input: Input,
    /// The part of `view` that differs from the dimmed picture.
    touched: Rect,
    /// The window that gets the keyboard back.
    before: HWND,
    done: Option<Box<dyn FnOnce(Chosen)>>,
}

pub fn is_open() -> bool {
    OPEN.with(|o| o.try_borrow().map_or(true, |o| o.is_some()))
}
/// Darker, so the box stands out.
fn dim(p: u32) -> u32 {
    (p >> 1 & 0x7F7F7F) + (p >> 4 & 0x0F0F0F)
}
fn union(a: Rect, b: Rect) -> Rect {
    if !a.is_valid() { b } else if !b.is_valid() { a } else { Rect::new(a.left.min(b.left), a.top.min(b.top), a.right.max(b.right), a.bottom.max(b.bottom)) }
}

/// Shows the overlay. `done` is called once, after it has closed. Our own windows must be hidden from captures already.
pub fn open(area: Option<Rect>, adjustable: bool, fonts: Rc<Fonts>, done: impl FnOnce(Chosen) + 'static) -> std::result::Result<(), String> {
    if is_open() {
        return Ok(());
    }
    let screens = desktop::monitors();
    let bounds = screens.iter().fold(Rect::default(), |all, m| union(all, m.bounds));
    let mut picture = Frame::default();
    Camera::default().capture(&bounds, &mut picture).map_err(|e| format!("The screen could not be read: {}", e.message()))?;
    let still: Vec<u32> = picture.data.chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], 0])).collect();
    drop(picture);
    let mut mouse = POINT::default();
    let _ = unsafe { GetCursorPos(&mut mouse) };
    let home = |m: &&Monitor| match &area { Some(a) => m.bounds.shared_area(a) > 0, None => m.bounds.contains(mouse.x, mouse.y) };
    let screen = screens.iter().find(home).or(screens.first()).map_or(bounds, |m| m.bounds);

    static CLASSES: std::sync::Once = std::sync::Once::new();
    CLASSES.call_once(|| window::register(CLASS, Some(procedure)));
    let before = unsafe { GetForegroundWindow() };
    let title = if adjustable { w!("Set the capture box") } else { w!("Select a snippet") };
    let window = unsafe { CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, CLASS, title, WS_POPUP, bounds.left, bounds.top, bounds.width(), bounds.height(), None, None, Some(window::instance()), None) }.map_err(|e| format!("The box could not be shown: {}", e.message()))?;
    let view = still.iter().map(|p| dim(*p)).collect();
    let mut overlay = Overlay { window, still, view, bounds, screens, selection: Selection::new(area, screen, adjustable), fonts, memory: Memory::default(), input: Input::default(), touched: Rect::default(), before, done: Some(Box::new(done)) };
    overlay.draw();
    OPEN.with(|o| *o.borrow_mut() = Some(overlay));
    unsafe {
        let _ = ShowWindow(window, SW_SHOW);
        let _ = SetForegroundWindow(window);
        let _ = UpdateWindow(window);
    }
    Ok(())
}
/// Closes the overlay, if it is open, without a choice.
pub fn cancel() {
    finish(false);
}
fn finish(accept: bool) {
    let Some(mut overlay) = OPEN.with(|o| o.try_borrow_mut().ok().and_then(|mut o| o.take())) else { return };
    let area = overlay.selection.area.filter(|_| accept && overlay.selection.is_usable());
    let chosen = area.map(|a| (a, overlay.cut(&a)));
    let (done, window, before) = (overlay.done.take(), overlay.window, overlay.before);
    drop(overlay); // two pictures of all screens
    unsafe {
        // Hand the keyboard back first; closing the active window would let Windows choose who gets it.
        if !before.is_invalid() && IsWindow(Some(before)).as_bool() {
            let _ = SetForegroundWindow(before);
        }
        let _ = DestroyWindow(window);
    }
    if let Some(done) = done {
        done(chosen);
    }
}

impl Overlay {
    fn cut(&self, a: &Rect) -> Frame {
        let width = self.bounds.width() as usize;
        let mut frame = Frame { width: a.width() as usize, height: a.height() as usize, data: Vec::with_capacity((a.width() * a.height() * 4) as usize) };
        for y in a.top..a.bottom {
            let start = (y - self.bounds.top) as usize * width + (a.left - self.bounds.left) as usize;
            frame.data.extend(self.still[start..start + frame.width].iter().flat_map(|p| p.to_le_bytes()));
        }
        frame
    }
    fn screen(&self) -> &Monitor {
        self.screens.iter().find(|m| m.bounds == self.selection.screen).unwrap_or(&self.screens[0])
    }
    fn scale(&self) -> f32 {
        self.screen().dpi as f32 / 96.0
    }
    /// Copies rows of the still picture into the view, dimmed or bright.
    fn restore(&mut self, r: Rect, bright: bool) {
        let width = self.bounds.width();
        let (l, right) = ((r.left - self.bounds.left).clamp(0, width) as usize, (r.right - self.bounds.left).clamp(0, width) as usize);
        for y in (r.top - self.bounds.top).max(0)..(r.bottom - self.bounds.top).min(self.bounds.height()) {
            let row = y as usize * width as usize;
            let (from, to) = (&self.still[row + l..row + right], &mut self.view[row + l..row + right]);
            if bright { to.copy_from_slice(from) } else { to.iter_mut().zip(from).for_each(|(t, f)| *t = dim(*f)) }
        }
    }
    /// Returns whether the owner accepted or cancelled in the panel.
    fn draw(&mut self) -> Option<bool> {
        let old = self.touched;
        self.restore(old, false);
        let mut touched = Rect::default();
        let scale = self.scale();
        let (width, height) = (self.bounds.width() as usize, self.bounds.height() as usize);
        // From screen pixels to the units of the canvas.
        let (left, top) = (self.bounds.left, self.bounds.top);
        let unit = |r: Rect| R::new((r.left - left) as f32 / scale, (r.top - top) as f32 / scale, r.width() as f32 / scale, r.height() as f32 / scale);
        let screen = unit(self.selection.screen);
        let area = self.selection.area.filter(|a| a.is_valid());
        if let Some(a) = area {
            self.restore(a, true);
        }
        let answer = {
            let canvas = Canvas::new(&mut self.view, width, height, scale);
            let mut ui = Ui::over_picture(canvas, self.fonts.clone(), DARK, self.input.clone(), &mut self.memory, false);
            let accent = Color::new(0x4C9BFF);
            let mut covered = Vec::new();
            if let Some(a) = area {
                let r = unit(a);
                ui.canvas.outline(&r.pad(-2.0, -2.0), 0.0, 2.0, accent);
                if self.selection.adjustable {
                    for x in [r.x, r.x + r.w / 2.0, r.right()] {
                        for y in [r.y, r.y + r.h / 2.0, r.bottom()] {
                            if (x, y) != (r.x + r.w / 2.0, r.y + r.h / 2.0) {
                                ui.canvas.circle(x, y, 6.0, accent);
                                ui.canvas.circle(x, y, 4.0, Color::new(0xFFFFFF));
                            }
                        }
                    }
                }
                let size = format!("{} × {}", a.width(), a.height());
                let w = ui.fonts.width(&size, SMALL.bold()) + 18.0;
                let below = r.bottom() + 36.0 < screen.bottom();
                let label = R::new((r.x + r.w / 2.0 - w / 2.0).clamp(screen.x + 4.0, screen.right() - w - 4.0), if below { r.bottom() + 11.0 } else { (r.y - 35.0).max(screen.y + 4.0) }, w, 24.0);
                ui.canvas.round(&label, 6.0, Color::new(0x10131A).fade(0.9));
                ui.label(&size, SMALL.bold(), &label, 0.5, Color::new(0xFFFFFF));
                covered.extend([r.pad(-9.0, -9.0), label]);
            }
            let (w, h) = if self.selection.adjustable { (470.0_f32, 118.0) } else { (330.0, 44.0) };
            let w = w.min(screen.w - 24.0);
            let mut panel = R::new(screen.x + (screen.w - w) / 2.0, screen.y + 20.0, w, h);
            // Move out of the way of the box, which often sits at the edge of the screen.
            if area.is_some_and(|a| !unit(a).overlap(&panel.pad(-14.0, -14.0)).is_empty()) {
                panel.y = screen.bottom() - h - 20.0;
            }
            let answer = panel_view(&mut ui, &panel, self.selection.adjustable, self.selection.is_usable());
            covered.push(panel.pad(-22.0, -22.0));
            ui.finish();
            for c in covered {
                let px = |v: f32, origin: i32| (v * scale).round() as i32 + origin;
                touched = union(touched, Rect::new(px(c.x, left) - 2, px(c.y, top) - 2, px(c.right(), left) + 2, px(c.bottom(), top) + 2));
            }
            answer
        };
        self.input.settle();
        self.touched = touched;
        let all = union(old, touched);
        let r = RECT { left: all.left - self.bounds.left, top: all.top - self.bounds.top, right: all.right - self.bounds.left, bottom: all.bottom - self.bounds.top };
        let _ = unsafe { InvalidateRect(Some(self.window), Some(&r), false) };
        answer
    }
    /// Copies the changed part to the window.
    fn show(&self, target: HDC, r: &RECT) {
        let (width, height) = (self.bounds.width(), self.bounds.height());
        let (l, t, right, b) = (r.left.max(0), r.top.max(0), r.right.min(width), r.bottom.min(height));
        if right <= l || b <= t {
            return;
        }
        // Only the rows that are needed are passed on, described as a picture of their own.
        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width, biHeight: -(b - t), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let rows = &self.view[t as usize * width as usize..b as usize * width as usize];
        unsafe { SetDIBitsToDevice(target, l, t, (right - l) as u32, (b - t) as u32, l, 0, 0, (b - t) as u32, rows.as_ptr().cast(), &info, DIB_RGB_COLORS) };
    }
    fn point_at(&self, x: i32, y: i32) {
        let shape = match self.selection.grip_at(x, y, self.reach()) {
            Grip::ALL => IDC_SIZEALL,
            Grip { left: true, top: true, .. } | Grip { right: true, bottom: true, .. } => IDC_SIZENWSE,
            Grip { right: true, top: true, .. } | Grip { left: true, bottom: true, .. } => IDC_SIZENESW,
            Grip { left: true, .. } | Grip { right: true, .. } => IDC_SIZEWE,
            Grip { top: true, .. } | Grip { bottom: true, .. } => IDC_SIZENS,
            _ => IDC_CROSS,
        };
        unsafe { SetCursor(LoadCursorW(None, shape).ok()) };
    }
    fn reach(&self) -> i32 {
        (11.0 * self.scale()) as i32
    }
    /// Handles a message. The answer closes the overlay: true keeps the box.
    fn message(&mut self, message: u32, w: WPARAM, l: LPARAM) -> Option<bool> {
        let (cx, cy) = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
        let (x, y) = (cx + self.bounds.left, cy + self.bounds.top);
        let at = (cx as f32 / self.scale(), cy as f32 / self.scale());
        match message {
            WM_MOUSEMOVE => {
                self.input.mouse = Some(at);
                if self.selection.is_dragging() {
                    self.selection.drag_to(x, y);
                    return self.draw();
                }
                if self.memory.spot_at(at.0, at.1).is_some() {
                    unsafe { SetCursor(LoadCursorW(None, IDC_HAND).ok()) };
                } else {
                    self.point_at(x, y);
                }
                if self.memory.cares_about(at.0, at.1) { self.draw() } else { None }
            }
            WM_LBUTTONDOWN => {
                unsafe { SetCapture(self.window) };
                if self.memory.spot_at(at.0, at.1).is_some() {
                    (self.input.mouse, self.input.down, self.input.pressed) = (Some(at), true, true);
                } else {
                    let screen = self.screens.iter().find(|m| m.bounds.contains(x, y)).map_or(self.bounds, |m| m.bounds);
                    self.selection.press(x, y, self.reach(), screen);
                }
                self.draw()
            }
            WM_LBUTTONUP => {
                let _ = unsafe { ReleaseCapture() };
                if self.input.down {
                    (self.input.mouse, self.input.down, self.input.released) = (Some(at), false, true);
                } else if self.selection.release() {
                    return Some(true);
                }
                self.draw()
            }
            WM_RBUTTONUP => Some(false),
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let step = if window::modifiers() & gtr_core::hotkey::SHIFT != 0 { 10 } else { 1 };
                match w.0 as u16 {
                    key::ESCAPE => return Some(false),
                    key::ENTER if self.memory.focus.is_none() => return self.selection.is_usable().then_some(true),
                    key::LEFT => self.selection.nudge(-step, 0),
                    key::RIGHT => self.selection.nudge(step, 0),
                    key::UP => self.selection.nudge(0, -step),
                    key::DOWN => self.selection.nudge(0, step),
                    other => {
                        self.input.shift = step == 10;
                        self.input.keys.push(other);
                    }
                }
                self.draw()
            }
            _ => None,
        }
    }
}
fn panel_view(ui: &mut Ui, panel: &R, adjustable: bool, usable: bool) -> Option<bool> {
    let theme = ui.theme;
    ui.canvas.shadow(panel, 11.0, 0.5);
    ui.canvas.round(panel, 11.0, theme.card);
    ui.canvas.outline(panel, 11.0, 1.0, theme.line.mix(theme.muted, 0.3));
    if !adjustable {
        ui.label("Drag around the text to hear it.  Esc cancels.", BODY, panel, 0.5, theme.text);
        return None;
    }
    let mut a = panel.pad(18.0, 14.0);
    ui.heading("Set the capture box", &a.take_top(22.0, 4.0));
    let mut note = a.take_top(18.0, 8.0);
    ui.note("Drag to draw a new box, move it or pull its sides. Arrow keys move it, with Shift by 10.", Font::ui(12), &mut note, 0.0, theme.muted);
    let mut row = a.take_bottom(32.0, 0.0);
    let save = Button::new(icon::CHECK, "Save box").look(Look::Main).when(usable).hint("Enter");
    let w = save.width(ui);
    if save.show(ui, id("save box"), &row.take_right(w, 8.0)) {
        return Some(true);
    }
    let cancel = Button::new("", "Cancel").hint("Esc");
    let w = cancel.width(ui);
    cancel.show(ui, id("cancel box"), &row.take_right(w, 0.0)).then_some(false)
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_ERASEBKGND => return LRESULT(1),
        // One window spans screens of different scale, so it draws in pixels and ignores changes of scale.
        WM_DPICHANGED | WM_GETDPISCALEDSIZE => return LRESULT(0),
        WM_PAINT => {
            let mut p = PAINTSTRUCT::default();
            let target = BeginPaint(window, &mut p);
            OPEN.with(|o| if let Ok(Some(o)) = o.try_borrow().as_deref() { o.show(target, &p.rcPaint) });
            let _ = EndPaint(window, &p);
            return LRESULT(0);
        }
        WM_CLOSE | WM_DISPLAYCHANGE => {
            finish(false);
            return LRESULT(0);
        }
        WM_SETCURSOR => return LRESULT(1), // set while the mouse moves
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_KEYDOWN | WM_SYSKEYDOWN => {
            let answer = OPEN.with(|o| o.try_borrow_mut().ok().and_then(|mut o| o.as_mut().and_then(|o| o.message(message, w, l))));
            if let Some(accept) = answer {
                finish(accept);
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(window, message, w, l)
}

/// Draws the overlay for tests and pictures, without a window.
#[doc(hidden)]
pub fn drawn(still: &Frame, area: Option<Rect>, adjustable: bool, dpi: u32) -> Vec<u32> {
    let bounds = Rect::new(0, 0, still.width as i32, still.height as i32);
    let still: Vec<u32> = still.data.chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], 0])).collect();
    let mut overlay = Overlay { window: HWND::default(), view: still.iter().map(|p| dim(*p)).collect(), still, bounds, screens: vec![Monitor { bounds, dpi, ..Default::default() }], selection: Selection::new(area, bounds, adjustable), fonts: Fonts::new().expect("fonts"), memory: Memory::default(), input: Input::default(), touched: Rect::default(), before: HWND::default(), done: None };
    overlay.draw();
    overlay.view
}
