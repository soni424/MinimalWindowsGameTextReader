//! Drawing and adjusting a box with the mouse or the arrow keys. Coordinates are physical screen pixels.
use crate::geometry::Rect;

/// Which sides of the box follow the mouse.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Grip {
    pub left: bool,
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
}
impl Grip {
    pub const ALL: Grip = Grip { left: true, top: true, right: true, bottom: true };
    /// Nothing was grabbed, so a new box begins.
    pub fn is_new(self) -> bool {
        self == Grip::default()
    }
}
struct Drag {
    grip: Grip,
    from: (i32, i32),
    original: Rect,
}
pub struct Selection {
    pub area: Option<Rect>,
    /// The screen the box belongs to; it cannot leave it.
    pub screen: Rect,
    /// The box stays open for changes. Otherwise it is finished as soon as the button is released.
    pub adjustable: bool,
    drag: Option<Drag>,
}
/// Smaller boxes are slips of the mouse.
const SMALLEST: i32 = 3;

impl Selection {
    pub fn new(area: Option<Rect>, screen: Rect, adjustable: bool) -> Selection {
        Selection { area, screen, adjustable, drag: None }
    }
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }
    pub fn is_usable(&self) -> bool {
        self.area.is_some_and(|a| a.width() >= SMALLEST && a.height() >= SMALLEST)
    }
    /// What would be grabbed at a place. `reach` is how close to a side counts.
    pub fn grip_at(&self, x: i32, y: i32, reach: i32) -> Grip {
        let Some(a) = self.area.filter(|_| self.adjustable) else { return Grip::default() };
        let near = |v: i32, side: i32| (v - side).abs() <= reach;
        let (across, along) = (x >= a.left - reach && x <= a.right + reach, y >= a.top - reach && y <= a.bottom + reach);
        // In a very small box the nearer side wins.
        let left = along && near(x, a.left) && (x - a.left).abs() <= (x - a.right).abs();
        let right = along && !left && near(x, a.right);
        let top = across && near(y, a.top) && (y - a.top).abs() <= (y - a.bottom).abs();
        let bottom = across && !top && near(y, a.bottom);
        let grip = Grip { left, top, right, bottom };
        if grip.is_new() && x > a.left && x < a.right && y > a.top && y < a.bottom { Grip::ALL } else { grip }
    }
    pub fn press(&mut self, x: i32, y: i32, reach: i32, screen: Rect) {
        let grip = self.grip_at(x, y, reach);
        let original = match self.area {
            Some(a) if !grip.is_new() => a,
            _ => {
                self.screen = screen;
                Rect::new(x, y, x, y)
            }
        };
        self.area = Some(original);
        self.drag = Some(Drag { grip, from: (x, y), original });
    }
    pub fn drag_to(&mut self, x: i32, y: i32) {
        let Some(d) = &self.drag else { return };
        let (s, o) = (self.screen, d.original);
        let (x, y) = (x.clamp(s.left, s.right), y.clamp(s.top, s.bottom));
        self.area = Some(if d.grip.is_new() {
            Rect::new(d.from.0.min(x), d.from.1.min(y), d.from.0.max(x), d.from.1.max(y))
        } else if d.grip == Grip::ALL {
            moved(o, x - d.from.0, y - d.from.1, s)
        } else {
            Rect::new(
                if d.grip.left { x.min(o.right - SMALLEST) } else { o.left },
                if d.grip.top { y.min(o.bottom - SMALLEST) } else { o.top },
                if d.grip.right { x.max(o.left + SMALLEST) } else { o.right },
                if d.grip.bottom { y.max(o.top + SMALLEST) } else { o.bottom },
            )
        });
    }
    /// Ends the drag. Returns true when the box is finished.
    pub fn release(&mut self) -> bool {
        if self.drag.take().is_none() {
            return false;
        }
        if !self.is_usable() {
            self.area = None;
        }
        !self.adjustable && self.area.is_some()
    }
    /// Moves the box with the keyboard.
    pub fn nudge(&mut self, dx: i32, dy: i32) {
        self.area = self.area.map(|a| if self.adjustable { moved(a, dx, dy, self.screen) } else { a });
    }
}
fn moved(a: Rect, dx: i32, dy: i32, screen: Rect) -> Rect {
    let dx = dx.min(screen.right - a.right).max(screen.left - a.left);
    let dy = dy.min(screen.bottom - a.bottom).max(screen.top - a.top);
    Rect::new(a.left + dx, a.top + dy, a.right + dx, a.bottom + dy)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCREEN: Rect = Rect::new(-1920, 0, 0, 1080);
    fn editor() -> Selection {
        Selection::new(Some(Rect::new(-1000, 200, -600, 400)), SCREEN, true)
    }
    fn dragged(s: &mut Selection, from: (i32, i32), to: (i32, i32)) -> Rect {
        s.press(from.0, from.1, 10, SCREEN);
        s.drag_to(to.0, to.1);
        s.release();
        s.area.unwrap()
    }
    #[test]
    fn a_new_box_can_be_drawn_in_any_direction_and_stays_on_its_screen() {
        let mut s = Selection::new(None, Rect::default(), false);
        s.press(-300, 500, 10, SCREEN);
        s.drag_to(700, 100);
        assert_eq!(s.area, Some(Rect::new(-300, 100, 0, 500)));
        assert!(s.release() && !s.release());
    }
    #[test]
    fn a_click_is_not_a_box() {
        let mut s = Selection::new(None, SCREEN, false);
        s.press(-300, 500, 10, SCREEN);
        s.drag_to(-299, 501);
        assert!(!s.release());
        assert_eq!(s.area, None);
    }
    #[test]
    fn sides_corners_and_the_whole_box_can_be_moved() {
        assert_eq!(dragged(&mut editor(), (-1002, 300), (-1100, 0)), Rect::new(-1100, 200, -600, 400));
        assert_eq!(dragged(&mut editor(), (-595, 405), (-500, 500)), Rect::new(-1000, 200, -500, 500));
        assert_eq!(dragged(&mut editor(), (-800, 300), (-790, 290)), Rect::new(-990, 190, -590, 390));
        assert_eq!(dragged(&mut editor(), (-800, 300), (5000, 5000)), Rect::new(-400, 880, 0, 1080), "it stops at the edge");
        assert_eq!(dragged(&mut editor(), (-1000, 300), (900, 0)), Rect::new(-603, 200, -600, 400), "it never turns inside out");
        assert_eq!(dragged(&mut editor(), (-300, 700), (-200, 800)), Rect::new(-300, 700, -200, 800), "outside begins a new box");
    }
    #[test]
    fn a_tiny_box_can_still_be_enlarged_and_nudged() {
        let mut s = Selection::new(Some(Rect::new(-100, 100, -90, 106)), SCREEN, true);
        assert_eq!(s.grip_at(-90, 106, 12), Grip { right: true, bottom: true, ..Default::default() });
        s.nudge(500, -10);
        assert_eq!(s.area, Some(Rect::new(-10, 90, 0, 96)));
    }
}
