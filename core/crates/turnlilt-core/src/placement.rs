//! Chooses the display and position of the live panel. Pure: displays arrive as data.
//! Coordinates are global points with the origin at the top left and y growing downward.

use std::collections::BTreeMap;

/// Space above the panel when it is placed automatically.
const TOP_MARGIN: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    fn is_usable(&self) -> bool {
        [self.x, self.y, self.width, self.height]
            .iter()
            .all(|value| value.is_finite())
            && self.width > 0.0
            && self.height > 0.0
    }

    fn overlap(&self, other: &Self) -> f64 {
        let side = |a: f64, a_size: f64, b: f64, b_size: f64| {
            ((a + a_size).min(b + b_size) - a.max(b)).max(0.0)
        };
        side(self.x, self.width, other.x, other.width)
            * side(self.y, self.height, other.y, other.height)
    }

    /// Between the centers.
    fn distance(&self, other: &Self) -> f64 {
        let dx = (self.x + self.width / 2.0) - (other.x + other.width / 2.0);
        let dy = (self.y + self.height / 2.0) - (other.y + other.height / 2.0);
        dx.hypot(dy)
    }
}

/// One connected display, as the native host sees it now.
#[derive(Debug, Clone, PartialEq)]
pub struct Display {
    /// Stable across reconnection. Identical models may report the same ID.
    pub id: String,
    /// The area without the menu bar and Dock.
    pub visible: Rect,
    /// The index in the same list of the display whose picture this one repeats.
    pub mirrors: Option<u32>,
    pub has_camera: bool,
    /// The display the user is working on.
    pub is_current: bool,
}

/// Panel bounds as fractions of a display's visible area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RelativeBounds {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// Where the user put the panel. Empty until the first drag.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PanelPlacement {
    pub preferred_display: Option<String>,
    pub displays: BTreeMap<String, RelativeBounds>,
}

/// A connected display after mirrors and identical IDs are resolved.
struct Place<'a> {
    id: String,
    display: &'a Display,
    /// Where its picture comes from: itself, or the display it mirrors.
    area: Rect,
}

/// Gives identical displays distinct IDs by position, so each keeps its own bounds.
fn places(displays: &[Display]) -> Vec<Place<'_>> {
    let mut order: Vec<&Display> = displays
        .iter()
        .filter(|display| display.visible.is_usable())
        .collect();
    order.sort_by(|a, b| {
        (a.mirrors.is_some().cmp(&b.mirrors.is_some()))
            .then(a.visible.x.total_cmp(&b.visible.x))
            .then(a.visible.y.total_cmp(&b.visible.y))
    });
    let mut seen = BTreeMap::<&str, u32>::new();
    order
        .into_iter()
        .map(|display| {
            let count = seen.entry(&display.id).or_default();
            *count += 1;
            let source = display
                .mirrors
                .and_then(|index| displays.get(index as usize))
                .map(|source| source.visible)
                .filter(Rect::is_usable);
            Place {
                id: match count {
                    1 => display.id.clone(),
                    n => format!("{}#{n}", display.id),
                },
                display,
                area: source.unwrap_or(display.visible),
            }
        })
        .collect()
}

#[derive(Debug, Default)]
pub(crate) struct Placement {
    pub(crate) saved: PanelPlacement,
    /// The automatic choice. Kept so the panel does not follow the user between displays.
    automatic: Option<String>,
    /// The stand-in while the home display is away. Never saved.
    fallback: Option<String>,
}

impl Placement {
    pub(crate) fn new(saved: PanelPlacement) -> Self {
        Self {
            saved,
            ..Self::default()
        }
    }

    /// Where a panel of this size belongs now. `None` when no display is usable.
    pub(crate) fn frame(&mut self, displays: &[Display], width: f64, height: f64) -> Option<Rect> {
        let places = places(displays);
        let find = |id: Option<&String>| places.iter().find(|place| Some(&place.id) == id);
        let home = self
            .saved
            .preferred_display
            .as_ref()
            .or(self.automatic.as_ref());
        let place = if let Some(place) = find(home) {
            self.fallback = None;
            place
        } else {
            let no_home = home.is_none();
            let place = find(self.fallback.as_ref()).or_else(|| first_choice(&places))?;
            if no_home {
                self.automatic = Some(place.id.clone());
            } else {
                self.fallback = Some(place.id.clone());
            }
            place
        };
        let saved = self.saved.displays.get(&place.id);
        Some(position(&place.area, saved, width, height))
    }

    /// Records an explicit move by the user, which makes that display the preferred one.
    pub(crate) fn moved(&mut self, displays: &[Display], frame: Rect) -> bool {
        if !frame.is_usable() {
            return false;
        }
        let places = places(displays);
        let Some(place) = places
            .iter()
            .filter(|place| place.display.mirrors.is_none())
            .max_by(|a, b| {
                (frame.overlap(&a.area).total_cmp(&frame.overlap(&b.area)))
                    .then_with(|| frame.distance(&b.area).total_cmp(&frame.distance(&a.area)))
            })
        else {
            return false;
        };
        let area = place.area;
        let frame = keep_inside(&area, frame);
        self.saved.displays.insert(
            place.id.clone(),
            RelativeBounds {
                left: (frame.x - area.x) / area.width,
                top: (frame.y - area.y) / area.height,
                width: frame.width / area.width,
                height: frame.height / area.height,
            },
        );
        self.saved.preferred_display = Some(place.id.clone());
        self.fallback = None;
        true
    }
}

fn first_choice<'a, 'b>(places: &'b [Place<'a>]) -> Option<&'b Place<'a>> {
    places
        .iter()
        .find(|place| place.display.has_camera)
        .or_else(|| places.iter().find(|place| place.display.is_current))
        .or_else(|| places.first())
}

fn position(area: &Rect, saved: Option<&RelativeBounds>, width: f64, height: f64) -> Rect {
    let (left, top) = match saved {
        // The share of the free space to its left. It keeps a panel at an edge or in the middle
        // there when the display or the panel changes width.
        Some(bounds) => {
            let free = 1.0 - bounds.width;
            let share = if free > 0.0 { bounds.left / free } else { 0.0 };
            (share * (area.width - width), bounds.top * area.height)
        }
        None => ((area.width - width) / 2.0, TOP_MARGIN),
    };
    let frame = Rect {
        x: (area.x + left).round(),
        y: (area.y + top).round(),
        width,
        height,
    };
    keep_inside(area, frame)
}

/// Moves a frame fully into the area. One that is too large keeps its top left corner visible.
fn keep_inside(area: &Rect, frame: Rect) -> Rect {
    Rect {
        x: frame.x.min(area.x + area.width - frame.width).max(area.x),
        y: frame.y.min(area.y + area.height - frame.height).max(area.y),
        ..frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: f64 = 440.0;
    const H: f64 = 200.0;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn display(id: &str, visible: Rect) -> Display {
        Display {
            id: id.into(),
            visible,
            mirrors: None,
            has_camera: false,
            is_current: false,
        }
    }

    fn laptop() -> Display {
        Display {
            has_camera: true,
            ..display("laptop", rect(0.0, 40.0, 1512.0, 900.0))
        }
    }

    /// To the right of the laptop.
    fn desk() -> Display {
        Display {
            is_current: true,
            ..display("desk", rect(1512.0, 30.0, 1920.0, 1050.0))
        }
    }

    fn drag(placement: &mut Placement, displays: &[Display], x: f64, y: f64) -> Rect {
        assert!(placement.moved(displays, rect(x, y, W, H)));
        placement.frame(displays, W, H).unwrap()
    }

    #[test]
    fn first_placement_prefers_the_camera_then_the_current_display() {
        let first = |displays: &[Display]| Placement::default().frame(displays, W, H);
        let top_center = |area: Rect| {
            let x = area.x + (area.width - W) / 2.0;
            Some(rect(x, area.y + TOP_MARGIN, W, H))
        };
        let other = display("other", rect(-1920.0, 0.0, 1920.0, 1080.0));
        assert_eq!(first(&[desk(), laptop()]), top_center(laptop().visible));
        assert_eq!(first(&[other.clone(), desk()]), top_center(desk().visible));
        let unknown = std::slice::from_ref(&other);
        assert_eq!(first(unknown), top_center(other.visible));
        assert_eq!(first(&[]), None);
    }

    #[test]
    fn automatic_placement_does_not_follow_the_user() {
        let mut other = display("other", rect(-1920.0, 0.0, 1920.0, 1080.0));
        let mut desk = desk();
        let mut placement = Placement::default();
        let first = placement.frame(&[other.clone(), desk.clone()], W, H);
        (other.is_current, desk.is_current) = (true, false);
        assert_eq!(placement.frame(&[other, desk], W, H), first);
    }

    #[test]
    fn a_drag_wins_and_survives_a_restart() {
        let both = [laptop(), desk()];
        let mut placement = Placement::default();
        placement.frame(&both, W, H);
        let dropped = drag(&mut placement, &both, 2000.0, 500.0);
        assert_eq!(dropped, rect(2000.0, 500.0, W, H));
        let mut restarted = Placement::new(placement.saved.clone());
        assert_eq!(restarted.frame(&both, W, H), Some(dropped));
    }

    #[test]
    fn unplug_falls_back_and_reconnect_restores() {
        let both = [laptop(), desk()];
        let mut placement = Placement::default();
        let dropped = drag(&mut placement, &both, 2000.0, 500.0);
        let saved = placement.saved.clone();
        let away = placement.frame(&[laptop()], W, H).unwrap();
        let visible = laptop().visible.overlap(&away);
        assert_eq!(visible, W * H, "fully on the laptop");
        assert_eq!(placement.saved, saved, "a fallback is never a preference");
        assert_eq!(placement.frame(&both, W, H), Some(dropped));
    }

    #[test]
    fn a_preferred_display_that_never_returns_leaves_one_visible_place() {
        let mut placement = Placement::default();
        drag(&mut placement, &[laptop(), desk()], 2000.0, 500.0);
        let mut restarted = Placement::new(placement.saved);
        let frame = restarted.frame(&[laptop()], W, H).unwrap();
        assert_eq!(laptop().visible.overlap(&frame), W * H);
        assert_eq!(restarted.saved.preferred_display.as_deref(), Some("desk"));
    }

    #[test]
    fn an_automatic_placement_also_returns() {
        let both = [laptop(), desk()];
        let mut placement = Placement::default();
        let first = placement.frame(&both, W, H);
        assert_ne!(placement.frame(&[desk()], W, H), first);
        assert_eq!(placement.frame(&both, W, H), first);
    }

    #[test]
    fn moving_the_fallback_makes_it_the_choice() {
        let both = [laptop(), desk()];
        let mut placement = Placement::default();
        let on_desk = drag(&mut placement, &both, 2000.0, 500.0);
        placement.frame(&[laptop()], W, H);
        let moved = drag(&mut placement, &[laptop()], 100.0, 300.0);
        assert_eq!(placement.frame(&both, W, H), Some(moved));
        // The desk display still remembers its own bounds, for when the laptop goes away.
        assert_eq!(placement.frame(&[desk()], W, H), Some(on_desk));
    }

    #[test]
    fn the_fallback_stays_put_while_the_user_moves_between_displays() {
        let mut left = display("left", rect(-1920.0, 0.0, 1920.0, 1080.0));
        let mut top = display("top", rect(0.0, -1080.0, 1920.0, 1080.0));
        let mut placement = Placement::default();
        let all = [desk(), left.clone(), top.clone()];
        drag(&mut placement, &all, 2000.0, 500.0);
        left.is_current = true;
        let first = placement.frame(&[left.clone(), top.clone()], W, H);
        (left.is_current, top.is_current) = (false, true);
        assert_eq!(placement.frame(&[left, top], W, H), first);
    }

    #[test]
    fn a_new_resolution_keeps_edges_and_the_whole_panel() {
        let small = display("desk", rect(1512.0, 30.0, 1280.0, 690.0));
        let wide = display("desk", rect(1512.0, 30.0, 3840.0, 2130.0));
        let mut placement = Placement::default();
        let corner = drag(&mut placement, &[desk()], 3432.0 - W, 1080.0 - H);
        let in_corner = rect(1512.0 + 1280.0 - W, 720.0 - H, W, H);
        assert_eq!(placement.frame(&[small], W, H), Some(in_corner));
        assert_eq!(placement.frame(&[desk()], W, H), Some(corner));
        let mut placement = Placement::default();
        drag(
            &mut placement,
            &[desk()],
            1512.0 + (1920.0 - W) / 2.0,
            100.0,
        );
        let centered = placement.frame(&[wide], W, H).unwrap();
        assert_eq!(centered.x, 1512.0 + (3840.0 - W) / 2.0);
    }

    #[test]
    fn a_taller_reply_grows_down_and_moves_up_only_at_the_bottom() {
        let mut placement = Placement::default();
        let short = drag(&mut placement, &[desk()], 2000.0, 700.0);
        let mut top = |height| placement.frame(&[desk()], W, height).unwrap().y;
        assert_eq!(top(300.0), short.y);
        assert_eq!(top(500.0), 1080.0 - 500.0);
        assert_eq!(top(H), short.y);
    }

    #[test]
    fn a_mirrored_display_shows_the_panel_where_its_picture_comes_from() {
        let both = [laptop(), desk()];
        let mut placement = Placement::default();
        let dropped = drag(&mut placement, &both, 1512.0, 30.0);
        let saved = placement.saved.clone();
        let mirrored = Display {
            mirrors: Some(0),
            ..display("desk", laptop().visible)
        };
        // The same corner of the shared picture.
        let shared = placement.frame(&[laptop(), mirrored.clone()], W, H);
        assert_eq!(shared, Some(rect(0.0, 40.0, W, H)));
        assert_eq!(placement.saved, saved);
        assert_eq!(placement.frame(&both, W, H), Some(dropped));
        // A drag on the shared picture belongs to the display that is its source.
        drag(&mut placement, &[laptop(), mirrored], 10.0, 50.0);
        assert_eq!(placement.saved.preferred_display.as_deref(), Some("laptop"));
    }

    #[test]
    fn identical_displays_keep_their_own_bounds() {
        let left = display("twin", rect(0.0, 0.0, 1920.0, 1080.0));
        let right = display("twin", rect(1920.0, 0.0, 1920.0, 1080.0));
        let both = [left.clone(), right.clone()];
        let mut placement = Placement::default();
        let on_left = drag(&mut placement, &both, 100.0, 100.0);
        let on_right = drag(&mut placement, &both, 2500.0, 700.0);
        // The order in which the system lists them does not matter.
        let swapped = placement.frame(&[right, left.clone()], W, H);
        assert_eq!(swapped, Some(on_right));
        assert_eq!(placement.frame(&[left], W, H), Some(on_left));
        assert_eq!(placement.frame(&both, W, H), Some(on_right));
    }

    #[test]
    fn a_drop_between_displays_or_off_screen_ends_up_fully_visible() {
        let both = [laptop(), desk()];
        let mut placement = Placement::default();
        let between = drag(&mut placement, &both, 1512.0 - 100.0, 200.0);
        assert_eq!(between, rect(1512.0, 200.0, W, H), "mostly on the desk");
        let outside = drag(&mut placement, &both, -9000.0, 5000.0);
        assert_eq!(outside, rect(0.0, 940.0 - H, W, H));
        assert!(!placement.moved(&both, rect(f64::NAN, 0.0, W, H)));
        assert!(!placement.moved(&[], rect(0.0, 0.0, W, H)));
    }

    #[test]
    fn a_display_without_a_usable_area_is_skipped() {
        let broken = display("broken", rect(0.0, 0.0, 0.0, 0.0));
        assert_eq!(Placement::default().frame(&[broken], W, H), None);
    }
}
