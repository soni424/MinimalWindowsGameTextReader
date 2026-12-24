//! A window that the app draws itself: its picture, its input and what screen readers see of it.
use crate::ui::{canvas::{Canvas, R}, text::Fonts, Cursor, Input, Memory, Node, Role, Theme, Ui, Value};
use accesskit::{Action, ActionData, ActionHandler, ActionRequest, ActivationHandler, Live, NodeId, Toggled, TreeId, TreeInfo, TreeUpdate};
use accesskit_windows::{Adapter, QueuedEvents};
use std::{collections::HashSet, rc::Rc, time::Instant};
use windows::{core::*, Win32::{Foundation::*, Graphics::{Dwm::*, Gdi::*}, System::LibraryLoader::GetModuleHandleW, UI::{Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*}}};

/// Asks for the next step of a movement, or the next blink of the caret.
pub const DRAW_TIMER: usize = 1;

pub struct Surface {
    pub window: HWND,
    pub title: String,
    pub memory: Memory,
    pub nodes: Vec<Node>,
    pub scale: f32,
    /// The picture no longer shows the current state.
    pub stale: bool,
    /// Kept out of screen captures at the moment.
    pub hidden_from_captures: bool,
    pixels: Vec<u32>,
    size: (usize, usize),
    input: Input,
    cursor: Cursor,
    caret: Option<R>,
    /// Only absent while it is being asked something.
    access: Option<Adapter>,
    /// First half of a character that arrives in two messages.
    half: u16,
    last_press: Option<(Instant, (f32, f32), u32)>,
    tracking: bool,
}

/// What a message means for the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reaction {
    /// Not for us; Windows handles it.
    Pass,
    /// Handled, and nothing looks different.
    Done,
    /// Handled; draw with the new input.
    Draw,
}

struct Requests<F>(F);
impl<F: FnMut(ActionRequest)> ActionHandler for Requests<F> {
    fn do_action(&mut self, request: ActionRequest) {
        (self.0)(request)
    }
}
/// The controls as they are now, for a screen reader that has just started to listen.
struct Current(Option<TreeUpdate>);
impl ActivationHandler for Current {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.0.take()
    }
}

pub fn instance() -> HINSTANCE {
    unsafe { GetModuleHandleW(None) }.map(Into::into).unwrap_or_default()
}
/// The icon of the app from the program file, or the general one in builds without it.
pub fn app_icon(size: i32) -> HICON {
    unsafe { LoadImageW(Some(instance()), PCWSTR(1 as _), IMAGE_ICON, size, size, LR_SHARED).map(|h| HICON(h.0)).or_else(|_| LoadIconW(None, IDI_APPLICATION)).unwrap_or_default() }
}
pub fn register(class: PCWSTR, procedure: WNDPROC) {
    let details = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: procedure,
        hInstance: instance(),
        hIcon: app_icon(32),
        hIconSm: app_icon(16),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
        lpszClassName: class,
        ..Default::default()
    };
    unsafe { RegisterClassExW(&details) };
}
fn held(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(key.0.into()) < 0 }
}
/// The current modifier keys as a mask for shortcuts.
pub fn modifiers() -> u32 {
    use gtr_core::hotkey::{ALT, CTRL, SHIFT, WIN};
    [(VK_CONTROL, CTRL), (VK_MENU, ALT), (VK_SHIFT, SHIFT), (VK_LWIN, WIN), (VK_RWIN, WIN)].iter().filter(|(k, _)| held(*k)).fold(0, |all, (_, bit)| all | bit)
}

impl Surface {
    /// `requests` receives what screen readers ask for. It may be called on another thread.
    pub fn new(window: HWND, title: &str, requests: impl FnMut(ActionRequest) + Send + 'static) -> Surface {
        let dpi = unsafe { GetDpiForWindow(window) }.max(96);
        Surface {
            window,
            title: title.into(),
            memory: Memory::default(),
            nodes: Vec::new(),
            scale: dpi as f32 / 96.0,
            stale: true,
            hidden_from_captures: false,
            pixels: Vec::new(),
            size: (0, 0),
            input: Input::default(),
            cursor: Cursor::Arrow,
            caret: None,
            access: Some(Adapter::new(window, false, Requests(requests))),
            half: 0,
            last_press: None,
            tracking: false,
        }
    }
    pub fn is_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.window).as_bool() && !IsIconic(self.window).as_bool() }
    }
    pub fn bounds(&self) -> gtr_core::geometry::Rect {
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(self.window, &mut r) };
        crate::desktop::rect(&r)
    }
    /// Whether another program's window in front covers this one completely, as a game does. Drawing can wait then.
    pub fn is_covered(&self) -> bool {
        crate::desktop::Target::foreground().and_then(|t| t.bounds()).is_some_and(|front| front.covers(&self.bounds()))
    }
    /// Gives the memory of the picture back while the window cannot be seen.
    pub fn forget_picture(&mut self) {
        (self.pixels, self.stale) = (Vec::new(), true);
        self.input = Input::default();
    }

    /// Shows what `view` describes, letting it react to the waiting input first.
    pub fn draw<T>(&mut self, fonts: &Rc<Fonts>, theme: Theme, animate: bool, mut view: impl FnMut(&mut Ui) -> T) -> Vec<T> {
        let mut client = RECT::default();
        let _ = unsafe { GetClientRect(self.window, &mut client) };
        self.size = (client.right.max(1) as usize, client.bottom.max(1) as usize);
        self.pixels.resize(self.size.0 * self.size.1, 0);
        let mut results = Vec::new();
        for _ in 0..8 {
            let canvas = Canvas::new(&mut self.pixels, self.size.0, self.size.1, self.scale);
            let mut ui = Ui::new(canvas, fonts.clone(), theme, self.input.clone(), &mut self.memory, animate);
            results.push(view(&mut ui));
            let done = ui.finish();
            (self.nodes, self.cursor, self.caret) = (done.nodes, done.cursor, done.caret);
            self.input.settle();
            unsafe {
                match done.wake {
                    Some(ms) => { SetTimer(Some(self.window), DRAW_TIMER, ms.max(1), None); }
                    None => { let _ = KillTimer(Some(self.window), DRAW_TIMER); }
                }
            }
            if !done.again {
                break;
            }
        }
        self.stale = false;
        let _ = unsafe { InvalidateRect(Some(self.window), None, false) };
        results
    }
    /// Copies the picture to the window.
    pub fn show(&self, target: HDC) {
        let (w, h) = self.size;
        if self.pixels.len() < w * h || w == 0 {
            return;
        }
        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        unsafe { SetDIBitsToDevice(target, 0, 0, w as u32, h as u32, 0, 0, 0, h as u32, self.pixels.as_ptr().cast(), &info, DIB_RGB_COLORS) };
    }

    /// Turns a place on the screen or in the window into the units of the views.
    pub fn place(&self, x: i32, y: i32, on_screen: bool) -> (f32, f32) {
        let mut p = POINT { x, y };
        if on_screen {
            let _ = unsafe { ScreenToClient(self.window, &mut p) };
        }
        (p.x as f32 / self.scale, p.y as f32 / self.scale)
    }
    /// Mouse and keyboard messages.
    pub fn message(&mut self, message: u32, w: WPARAM, l: LPARAM) -> Reaction {
        let (x, y) = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
        let keys = modifiers();
        use gtr_core::hotkey::{ALT, CTRL, SHIFT};
        (self.input.ctrl, self.input.alt, self.input.shift) = (keys & CTRL != 0, keys & ALT != 0, keys & SHIFT != 0);
        match message {
            WM_MOUSEMOVE => {
                if !self.tracking {
                    let mut wish = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.window, dwHoverTime: 0 };
                    self.tracking = unsafe { TrackMouseEvent(&mut wish) }.is_ok();
                }
                let at = self.place(x, y, false);
                if self.input.mouse.replace(at) == Some(at) || !self.memory.cares_about(at.0, at.1) { Reaction::Done } else { Reaction::Draw }
            }
            WM_MOUSELEAVE => {
                self.tracking = false;
                if self.input.down {
                    return Reaction::Done;
                }
                self.input.mouse = None;
                Reaction::Draw
            }
            WM_LBUTTONDOWN => {
                let at = self.place(x, y, false);
                let (reach, limit) = unsafe { (GetSystemMetrics(SM_CXDOUBLECLK) as f32 / self.scale, GetDoubleClickTime()) };
                let again = self.last_press.filter(|p| p.0.elapsed().as_millis() <= limit.into() && (p.1 .0 - at.0).abs() <= reach && (p.1 .1 - at.1).abs() <= reach).map_or(1, |p| p.2 % 2 + 1);
                self.last_press = Some((Instant::now(), at, again));
                (self.input.mouse, self.input.down, self.input.pressed, self.input.clicks) = (Some(at), true, true, again);
                unsafe { SetCapture(self.window) };
                Reaction::Draw
            }
            WM_LBUTTONUP if self.input.down => {
                (self.input.mouse, self.input.down, self.input.released) = (Some(self.place(x, y, false)), false, true);
                self.input.clicks = self.last_press.map_or(1, |p| p.2);
                let _ = unsafe { ReleaseCapture() };
                Reaction::Draw
            }
            // Another window took the mouse, so the button will not be reported to us.
            WM_CAPTURECHANGED if self.input.down => {
                (self.input.mouse, self.input.down, self.input.released) = (None, false, true);
                Reaction::Draw
            }
            WM_RBUTTONUP => {
                (self.input.mouse, self.input.right_pressed) = (Some(self.place(x, y, false)), true);
                Reaction::Draw
            }
            WM_MOUSEWHEEL => {
                let mut lines = 3u32;
                let _ = unsafe { SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, Some(&mut lines as *mut _ as *mut _), Default::default()) };
                self.input.mouse = Some(self.place(x, y, true));
                self.input.wheel = -f32::from((w.0 >> 16) as i16) / 120.0 * lines.clamp(1, 20) as f32;
                Reaction::Draw
            }
            // Alt+F4 and Alt+Space belong to Windows.
            WM_SYSKEYDOWN if [VK_F4, VK_SPACE].contains(&VIRTUAL_KEY(w.0 as u16)) => Reaction::Pass,
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let key = VIRTUAL_KEY(w.0 as u16);
                if [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].contains(&key) {
                    return if key == VK_MENU { Reaction::Done } else { Reaction::Pass };
                }
                self.input.keys.push(key.0);
                Reaction::Draw
            }
            WM_CHAR => {
                let unit = w.0 as u16;
                let units = match unit {
                    0xD800..=0xDBFF => {
                        self.half = unit;
                        return Reaction::Done;
                    }
                    0xDC00..=0xDFFF => vec![std::mem::take(&mut self.half), unit],
                    // Control characters already arrived as keys.
                    0..=0x1F | 0x7F => return Reaction::Done,
                    _ => vec![unit],
                };
                self.input.typed.push_str(&String::from_utf16_lossy(&units));
                Reaction::Draw
            }
            // Without this Windows beeps for every Alt shortcut.
            WM_SYSCHAR if w.0 != 0x20 => Reaction::Done,
            WM_SETCURSOR if l.0 as u32 & 0xFFFF == HTCLIENT => {
                let shape = match self.cursor { Cursor::Arrow => IDC_ARROW, Cursor::Hand => IDC_HAND, Cursor::Text => IDC_IBEAM };
                unsafe { SetCursor(LoadCursorW(None, shape).ok()) };
                Reaction::Done
            }
            WM_IME_STARTCOMPOSITION | WM_IME_COMPOSITION => {
                self.place_input_method();
                Reaction::Pass
            }
            _ => Reaction::Pass,
        }
    }
    /// Input methods show their window beside the caret.
    fn place_input_method(&self) {
        use windows::Win32::UI::Input::Ime::*;
        let Some(caret) = self.caret else { return };
        let at = POINT { x: (caret.x * self.scale) as i32, y: (caret.y * self.scale) as i32 };
        unsafe {
            let context = ImmGetContext(self.window);
            let _ = ImmSetCompositionWindow(context, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: at, rcArea: RECT::default() });
            let _ = ImmReleaseContext(self.window, context);
        }
    }

    // ---- screen readers ----

    fn tree(&self) -> TreeUpdate {
        let root = NodeId(1);
        let (mut seen, mut nodes) = (HashSet::new(), Vec::with_capacity(self.nodes.len() + 1));
        for n in &self.nodes {
            // Every node needs its own number; the same text twice in one place is one node.
            if n.id != 1 && seen.insert(n.id) {
                nodes.push((NodeId(n.id), self.describe(n)));
            }
        }
        let mut window = accesskit::Node::new(accesskit::Role::Window);
        window.set_label(self.title.clone());
        window.set_children(nodes.iter().map(|n| n.0).collect::<Vec<_>>());
        let focus = self.memory.focus.filter(|f| seen.contains(f)).map_or(root, NodeId);
        nodes.push((root, window));
        TreeUpdate { nodes, tree: Some(TreeInfo::new(root)), tree_id: TreeId::ROOT, focus }
    }
    fn describe(&self, n: &Node) -> accesskit::Node {
        use accesskit::Role as A;
        let role = match n.role {
            Role::Button => A::Button,
            Role::Switch => A::Switch,
            Role::Tab => A::Tab,
            Role::Radio => A::RadioButton,
            Role::Slider => A::Slider,
            Role::ComboBox => A::ComboBox,
            Role::TextField => A::TextInput,
            Role::TextArea => A::MultilineTextInput,
            Role::Document => A::Document,
            Role::Label => A::Label,
            Role::Heading => A::Heading,
            Role::Status => A::Status,
            Role::MenuItem => A::MenuItem,
            Role::Dialog => A::Dialog,
            Role::Group => A::Group,
        };
        let mut node = accesskit::Node::new(role);
        // Labels carry their text as value; that is what screen readers read out.
        if matches!(n.role, Role::Label | Role::Status) { node.set_value(n.name.clone()) } else { node.set_label(n.name.clone()) }
        if let Some(value) = &n.value {
            node.set_value(value.clone());
        }
        let s = f64::from(self.scale);
        node.set_bounds(accesskit::Rect { x0: f64::from(n.area.x) * s, y0: f64::from(n.area.y) * s, x1: f64::from(n.area.right()) * s, y1: f64::from(n.area.bottom()) * s });
        match (n.role, n.on) {
            (Role::Switch | Role::Radio, Some(on)) => node.set_toggled(if on { Toggled::True } else { Toggled::False }),
            (Role::Tab | Role::MenuItem, Some(on)) => node.set_selected(on),
            (Role::ComboBox, Some(on)) => node.set_expanded(on),
            (Role::Button, Some(on)) => node.set_toggled(if on { Toggled::True } else { Toggled::False }),
            _ => {}
        }
        if let Some((value, low, high)) = n.number {
            node.set_numeric_value(value);
            node.set_min_numeric_value(low);
            node.set_max_numeric_value(high);
            for a in [Action::Increment, Action::Decrement, Action::SetValue] {
                node.add_action(a);
            }
        }
        if n.role == Role::Status {
            node.set_label(n.name.clone());
            node.set_live(Live::Polite);
        }
        if !n.enabled {
            node.set_disabled();
        } else if n.focusable {
            node.add_action(Action::Focus);
            match n.role {
                Role::TextField | Role::TextArea => node.add_action(Action::SetValue),
                Role::ComboBox => node.add_action(if n.on == Some(true) { Action::Collapse } else { Action::Expand }),
                Role::Slider | Role::Document => {}
                _ => node.add_action(Action::Click),
            }
        }
        node
    }
    /// Tells listening screen readers what changed. The result must be raised after the window state is free again.
    pub fn announce(&mut self) -> Option<QueuedEvents> {
        let mut access = self.access.take()?;
        let events = access.update_if_active(|| self.tree());
        self.access = Some(access);
        events
    }
    pub fn focus_changed(&mut self, focused: bool) -> Option<QueuedEvents> {
        self.memory.asleep = !focused;
        self.access.as_mut()?.update_window_focus_state(focused)
    }
    pub fn answer_screen_reader(&mut self, w: WPARAM, l: LPARAM) -> Option<impl Into<LRESULT> + use<>> {
        let tree = self.tree();
        self.access.as_mut()?.handle_wm_getobject(w, l, &mut Current(Some(tree)))
    }
    /// Does what a screen reader asked for with the next drawing.
    pub fn carry_out(&mut self, request: ActionRequest) {
        let target = request.target_node.0;
        match (request.action, request.data) {
            (Action::Click | Action::Expand | Action::Collapse, _) => self.input.invoke = Some(target),
            (Action::Focus, _) => self.input.focus = Some(target),
            (Action::Increment, _) => self.input.set = Some((target, Value::Step(1.0))),
            (Action::Decrement, _) => self.input.set = Some((target, Value::Step(-1.0))),
            (Action::SetValue, Some(ActionData::Value(text))) => self.input.set = Some((target, Value::Text(text.into()))),
            (Action::SetValue, Some(ActionData::NumericValue(number))) => self.input.set = Some((target, Value::Number(number))),
            _ => {}
        }
    }

    /// Keeps this window out of screen captures, so the app never reads its own text.
    pub fn hide_from_captures(&mut self, hidden: bool) -> bool {
        if self.hidden_from_captures != hidden {
            let how = if hidden { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
            if unsafe { SetWindowDisplayAffinity(self.window, how) }.is_err() {
                return false;
            }
            self.hidden_from_captures = hidden;
        }
        true
    }
    /// Matches the parts Windows draws, such as the border, to the theme.
    pub fn dress(&self, theme: &Theme, round: bool) {
        let dark = BOOL::from(theme.dark);
        let bgr = |rgb: u32| (rgb & 0xFF) << 16 | rgb & 0xFF00 | rgb >> 16;
        let border = bgr(theme.line.rgb);
        let corner = DWMWCP_ROUND;
        unsafe {
            // Unknown to older versions of Windows, where the result simply looks plainer.
            let _ = DwmSetWindowAttribute(self.window, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, 4);
            let _ = DwmSetWindowAttribute(self.window, DWMWA_BORDER_COLOR, &border as *const _ as *const _, 4);
            if round {
                let _ = DwmSetWindowAttribute(self.window, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as *const _, 4);
            }
        }
    }
}
