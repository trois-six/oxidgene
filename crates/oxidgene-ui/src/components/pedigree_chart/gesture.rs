//! What the fingers (or the mouse) on a pedigree canvas do to its pan and
//! zoom: one contact pans, two pan and zoom about their midpoint.
//!
//! The arithmetic lives here, free of the renderer, so that it is tested on
//! its own; [`super::controls::PanZoomViewport`] feeds it the pointer events
//! and applies what it answers.

use super::{ViewportTransform, offset_holding, zoom_step};

/// A press that moves less than this many pixels is still a click, and a
/// long press that has not moved that far is still a press: the same slop as
/// the click guard of `DRAG_IS_NOT_A_CLICK_JS`.
const SLOP: f64 = 5.0;

/// Two contacts closer than this many pixels give no ratio worth a zoom.
const MIN_SPAN: f64 = 1.0;

/// One pointer pressed on the canvas, in client coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Contact {
    pub id: i32,
    pub x: f64,
    pub y: f64,
}

/// A gesture under way: the pointers down, and the view they started
/// moving from. Whenever a pointer joins or leaves, the gesture starts over
/// from the current view and the current positions, so that the view never
/// jumps: the pointers that stay carry on from where they are.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Gesture {
    contacts: Vec<Contact>,
    /// The positions of the first two contacts when the view was last taken.
    basis: Vec<(f64, f64)>,
    view: ViewportTransform,
    /// Where the first pointer went down.
    origin: (f64, f64),
    /// Whether a second pointer ever joined: a pinch is never a press.
    pinched: bool,
}

impl Gesture {
    /// A first pointer goes down on a canvas showing `view`.
    pub fn begin(contact: Contact, view: ViewportTransform) -> Self {
        Self {
            contacts: vec![contact],
            basis: vec![(contact.x, contact.y)],
            view,
            origin: (contact.x, contact.y),
            pinched: false,
        }
    }

    /// Another pointer goes down while `view` is shown. The canvas follows
    /// the first two.
    pub fn join(&mut self, contact: Contact, view: ViewportTransform) {
        self.contacts.retain(|known| known.id != contact.id);
        self.contacts.push(contact);
        self.pinched = true;
        self.rebase(view);
    }

    /// A pointer lifts, is cancelled or leaves; the others go on from where
    /// they are. Unknown pointers change nothing.
    pub fn leave(&mut self, id: i32, view: ViewportTransform) {
        let before = self.contacts.len();
        self.contacts.retain(|known| known.id != id);
        if self.contacts.len() != before {
            self.rebase(view);
        }
    }

    /// Whether no pointer is down any more: the gesture is over.
    pub fn is_over(&self) -> bool {
        self.contacts.is_empty()
    }

    /// A pointer moves. Returns whether it is one of the gesture's.
    pub fn moved(&mut self, id: i32, x: f64, y: f64) -> bool {
        match self.contacts.iter_mut().find(|known| known.id == id) {
            Some(contact) => {
                contact.x = x;
                contact.y = y;
                true
            }
            None => false,
        }
    }

    /// Whether the gesture is no press any more: it pinched, or its first
    /// pointer travelled past the click slop.
    pub fn is_travelling(&self) -> bool {
        self.pinched
            || self.contacts.first().is_some_and(|first| {
                (first.x - self.origin.0).hypot(first.y - self.origin.1) > SLOP
            })
    }

    /// The view the pointers' positions ask for. `page` is the canvas's
    /// top-left corner in client coordinates, which turns a position into a
    /// point of the canvas; `max_zoom` bounds the scale.
    pub fn view(&self, page: (f64, f64), max_zoom: f64) -> ViewportTransform {
        let now: Vec<(f64, f64)> = self.contacts.iter().take(2).map(|c| (c.x, c.y)).collect();
        view_after(self.view, &self.basis, &now, page, max_zoom)
    }

    /// Takes the view `view` and the positions of the contacts as the new
    /// starting point.
    fn rebase(&mut self, view: ViewportTransform) {
        self.basis = self.contacts.iter().take(2).map(|c| (c.x, c.y)).collect();
        self.view = view;
    }
}

/// The view after the pointers went from `basis` to `now`, starting from
/// `view`: one pointer drags the canvas along; two scale it by the ratio of
/// their distances, holding still the point of the canvas that was under
/// their midpoint and carrying it along with the midpoint.
fn view_after(
    view: ViewportTransform,
    basis: &[(f64, f64)],
    now: &[(f64, f64)],
    page: (f64, f64),
    max_zoom: f64,
) -> ViewportTransform {
    let (from, to) = match (basis, now) {
        ([from], [to]) => (*from, *to),
        ([a, b], [c, d]) => {
            let (from_span, to_span) = (span(*a, *b), span(*c, *d));
            let ratio = if from_span < MIN_SPAN {
                1.0
            } else {
                to_span / from_span
            };
            let scale = zoom_step(view.scale, ratio, max_zoom).unwrap_or(view.scale);
            let (from, to) = (middle(*a, *b), middle(*c, *d));
            // The anchor is the midpoint as a point of the canvas.
            let anchor = (from.0 - page.0, from.1 - page.1);
            return ViewportTransform {
                x: offset_holding(anchor.0, view.x, view.scale, scale) + to.0 - from.0,
                y: offset_holding(anchor.1, view.y, view.scale, scale) + to.1 - from.1,
                scale,
            };
        }
        _ => return view,
    };
    ViewportTransform {
        x: view.x + to.0 - from.0,
        y: view.y + to.1 - from.1,
        ..view
    }
}

fn span(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn middle(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: (f64, f64) = (10.0, 20.0);
    const START: ViewportTransform = ViewportTransform {
        x: 100.0,
        y: 50.0,
        scale: 1.0,
    };

    fn at(id: i32, x: f64, y: f64) -> Contact {
        Contact { id, x, y }
    }

    /// The point of the canvas under a client position.
    fn under(view: ViewportTransform, client: (f64, f64)) -> (f64, f64) {
        (
            (client.0 - PAGE.0 - view.x) / view.scale,
            (client.1 - PAGE.1 - view.y) / view.scale,
        )
    }

    #[test]
    fn one_pointer_drags_the_canvas_one_to_one() {
        let mut gesture = Gesture::begin(at(7, 200.0, 200.0), START);
        assert!(gesture.moved(7, 230.0, 190.0));
        let view = gesture.view(PAGE, 4.0);
        assert_eq!((view.x, view.y, view.scale), (130.0, 40.0, 1.0));
    }

    #[test]
    fn two_pointers_scale_by_the_ratio_of_their_distances_about_their_midpoint() {
        let mut gesture = Gesture::begin(at(1, 100.0, 200.0), START);
        gesture.join(at(2, 200.0, 200.0), START);
        let held = under(START, (150.0, 200.0));
        gesture.moved(1, 50.0, 200.0);
        gesture.moved(2, 250.0, 200.0);
        let view = gesture.view(PAGE, 4.0);
        assert_eq!(view.scale, 2.0);
        let now = under(view, (150.0, 200.0));
        assert!((now.0 - held.0).abs() < 1e-9 && (now.1 - held.1).abs() < 1e-9);
    }

    #[test]
    fn the_midpoint_carries_the_canvas_along_while_it_scales() {
        let mut gesture = Gesture::begin(at(1, 100.0, 200.0), START);
        gesture.join(at(2, 200.0, 200.0), START);
        let held = under(START, (150.0, 200.0));
        // Both move 40 px right and spread by half.
        gesture.moved(1, 115.0, 240.0);
        gesture.moved(2, 265.0, 240.0);
        let view = gesture.view(PAGE, 4.0);
        assert_eq!(view.scale, 1.5);
        let now = under(view, (190.0, 240.0));
        assert!((now.0 - held.0).abs() < 1e-9 && (now.1 - held.1).abs() < 1e-9);
    }

    #[test]
    fn the_scale_stays_within_its_bounds() {
        let mut gesture = Gesture::begin(at(1, 100.0, 200.0), START);
        gesture.join(at(2, 110.0, 200.0), START);
        gesture.moved(2, 1100.0, 200.0);
        assert_eq!(gesture.view(PAGE, 4.0).scale, 4.0);
        gesture.moved(2, 100.5, 200.0);
        assert_eq!(
            gesture.view(PAGE, 4.0).scale,
            super::super::viewport::ZOOM_MIN
        );
    }

    #[test]
    fn pointers_on_the_same_spot_ask_for_no_zoom() {
        let mut gesture = Gesture::begin(at(1, 100.0, 200.0), START);
        gesture.join(at(2, 100.0, 200.0), START);
        gesture.moved(2, 300.0, 200.0);
        assert_eq!(gesture.view(PAGE, 4.0).scale, 1.0);
    }

    #[test]
    fn a_pointer_leaving_a_pinch_hands_the_pan_to_the_other_without_a_jump() {
        let mut gesture = Gesture::begin(at(1, 100.0, 200.0), START);
        gesture.join(at(2, 200.0, 200.0), START);
        gesture.moved(2, 300.0, 200.0);
        let pinched = gesture.view(PAGE, 4.0);
        assert!(pinched.scale > 1.0);
        // The second pointer lifts: nothing moves, and the first drags on.
        gesture.leave(2, pinched);
        assert!(!gesture.is_over());
        assert_eq!(gesture.view(PAGE, 4.0), pinched);
        gesture.moved(1, 130.0, 210.0);
        let dragged = gesture.view(PAGE, 4.0);
        assert_eq!(dragged.scale, pinched.scale);
        assert_eq!((dragged.x - pinched.x, dragged.y - pinched.y), (30.0, 10.0));
    }

    #[test]
    fn a_pointer_joining_a_drag_starts_from_the_dragged_view() {
        let mut gesture = Gesture::begin(at(1, 100.0, 200.0), START);
        gesture.moved(1, 120.0, 200.0);
        let dragged = gesture.view(PAGE, 4.0);
        gesture.join(at(2, 300.0, 200.0), dragged);
        assert_eq!(gesture.view(PAGE, 4.0), dragged);
    }

    #[test]
    fn the_gesture_is_over_with_its_last_pointer_and_ignores_strangers() {
        let mut gesture = Gesture::begin(at(1, 0.0, 0.0), START);
        assert!(!gesture.moved(9, 5.0, 5.0));
        gesture.leave(9, START);
        assert!(!gesture.is_over());
        gesture.leave(1, START);
        assert!(gesture.is_over());
    }

    #[test]
    fn a_press_travels_only_past_the_slop_or_with_a_second_pointer() {
        let mut gesture = Gesture::begin(at(1, 100.0, 100.0), START);
        gesture.moved(1, 103.0, 104.0);
        assert!(!gesture.is_travelling());
        gesture.moved(1, 100.0, 106.0);
        assert!(gesture.is_travelling());

        let mut pinch = Gesture::begin(at(1, 100.0, 100.0), START);
        pinch.join(at(2, 120.0, 100.0), START);
        assert!(pinch.is_travelling());
    }
}
