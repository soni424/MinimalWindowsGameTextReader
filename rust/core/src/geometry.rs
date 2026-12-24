//! Capture areas in physical pixels, stored relative to their monitor so they survive resolution and layout changes.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Rect { left, top, right, bottom }
    }
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
    pub fn is_valid(&self) -> bool {
        self.right > self.left && self.bottom > self.top
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
    pub fn covers(&self, inner: &Rect) -> bool {
        self.left <= inner.left && self.top <= inner.top && self.right >= inner.right && self.bottom >= inner.bottom
    }
    pub fn shared_area(&self, other: &Rect) -> i64 {
        let w = (self.right.min(other.right) - self.left.max(other.left)).max(0);
        let h = (self.bottom.min(other.bottom) - self.top.max(other.top)).max(0);
        i64::from(w) * i64::from(h)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Monitor {
    pub device: String,
    pub bounds: Rect,
    pub work: Rect,
    pub dpi: u32,
    pub primary: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Area {
    pub rect: Rect,
    /// Missing for areas saved by very old versions, which only knew absolute pixels.
    pub anchor: Option<Anchor>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Anchor {
    pub device: String,
    pub bounds: Rect,
    pub dpi: [i32; 2],
    /// Left, top, right, bottom as fractions of the monitor.
    pub relative: [f64; 4],
}

fn overlapping<'a>(rect: &Rect, monitors: &'a [Monitor]) -> Option<&'a Monitor> {
    monitors.iter().rev().max_by_key(|m| m.bounds.shared_area(rect)).filter(|m| m.bounds.shared_area(rect) > 0)
}
impl Area {
    pub fn new(rect: Rect, monitors: &[Monitor]) -> Area {
        let anchor = overlapping(&rect, monitors).map(|m| {
            let (w, h) = (f64::from(m.bounds.width()), f64::from(m.bounds.height()));
            let part = |value: i32, origin: i32, size: f64| (f64::from(value - origin) / size * 1e10).round() / 1e10;
            Anchor {
                device: m.device.clone(),
                bounds: m.bounds,
                dpi: [m.dpi as i32; 2],
                relative: [part(rect.left, m.bounds.left, w), part(rect.top, m.bounds.top, h), part(rect.right, m.bounds.left, w), part(rect.bottom, m.bounds.top, h)],
            }
        });
        Area { rect, anchor }
    }
    /// Where the area is now, or why it cannot be used.
    pub fn resolve(&self, monitors: &[Monitor]) -> Result<Rect, String> {
        let Some(anchor) = &self.anchor else {
            let r = self.rect;
            let corners = [(r.left, r.top), (r.right - 1, r.top), (r.left, r.bottom - 1), (r.right - 1, r.bottom - 1)];
            return if corners.iter().all(|&(x, y)| monitors.iter().any(|m| m.bounds.contains(x, y))) {
                Ok(r)
            } else {
                Err("The saved box is outside your screens. Set the box again.".into())
            };
        };
        let Some(m) = monitors.iter().find(|m| m.device.eq_ignore_ascii_case(&anchor.device)) else {
            return Err(format!("The screen this box was drawn on ({}) is not connected.", friendly_device(&anchor.device)));
        };
        let place = |part: f64, origin: i32, size: i32| origin + (part * f64::from(size)).round_ties_even() as i32;
        let [l, t, r, b] = anchor.relative;
        let rect = Rect::new(place(l, m.bounds.left, m.bounds.width()), place(t, m.bounds.top, m.bounds.height()), place(r, m.bounds.left, m.bounds.width()), place(b, m.bounds.top, m.bounds.height()));
        if rect.is_valid() && m.bounds.shared_area(&rect) > 0 { Ok(rect) } else { Err("The saved box is no longer on its screen. Set the box again.".into()) }
    }
}
/// `\\.\DISPLAY2` as "Display 2".
pub fn friendly_device(device: &str) -> String {
    device.to_ascii_uppercase().rsplit_once("DISPLAY").map_or_else(|| device.to_owned(), |(_, n)| format!("Display {n}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn monitor(device: &str, l: i32, t: i32, r: i32, b: i32, dpi: u32) -> Monitor {
        Monitor { device: device.into(), bounds: Rect::new(l, t, r, b), work: Rect::new(l, t, r, b), dpi, primary: false }
    }
    #[test]
    fn areas_follow_their_monitor_by_name_and_proportion() {
        let old = monitor("DISPLAY2", 1920, 0, 3840, 1080, 96);
        let area = Area::new(Rect::new(2020, 100, 3020, 300), std::slice::from_ref(&old));
        assert_eq!(area.resolve(&[monitor("display2", 0, -1440, 2560, 0, 144)]), Ok(Rect::new(133, -1307, 1467, -1040)));
        assert_eq!(area.resolve(&[old]), Ok(Rect::new(2020, 100, 3020, 300)));
        assert!(area.resolve(&[monitor("other", 1920, 0, 3840, 1080, 96)]).unwrap_err().contains("not connected"));
    }
    #[test]
    fn the_monitor_holding_most_of_the_box_owns_it() {
        let both = [monitor("DISPLAY1", 0, 0, 1000, 1000, 96), monitor("DISPLAY2", 1000, 0, 2000, 1000, 192)];
        assert_eq!(Area::new(Rect::new(900, 0, 1500, 50), &both).anchor.unwrap().device, "DISPLAY2");
        assert!(Area::new(Rect::new(5000, 0, 5100, 50), &both).anchor.is_none());
    }
    #[test]
    fn absolute_areas_work_only_while_fully_on_screen() {
        let area = Area { rect: Rect::new(10, 10, 110, 60), anchor: None };
        assert_eq!(area.resolve(&[monitor("A", 0, 0, 200, 200, 96)]), Ok(area.rect));
        assert!(area.resolve(&[monitor("A", 0, 0, 100, 200, 96)]).is_err());
    }
    #[test]
    fn device_names_are_readable() {
        assert_eq!(friendly_device(r"\\.\DISPLAY12"), "Display 12");
        assert_eq!(friendly_device("odd"), "odd");
    }
}
