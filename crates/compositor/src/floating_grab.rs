//! Floating XDG operations. Admission uses the existing implicit click grab;
//! motion never routes pointer events to unrelated clients.
use super::*;
use smithay::{
    input::pointer::{self, ClickGrab, Focus, GrabStartData, PointerGrab, PointerInnerHandle},
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel::ResizeEdge, wayland_server::Resource,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Edges {
    left: bool,
    right: bool,
    top: bool,
    bottom: bool,
}
impl Edges {
    fn from_request(edge: ResizeEdge) -> Option<Self> {
        use ResizeEdge::*;
        Some(match edge {
            Top => Self {
                left: false,
                right: false,
                top: true,
                bottom: false,
            },
            Bottom => Self {
                left: false,
                right: false,
                top: false,
                bottom: true,
            },
            Left => Self {
                left: true,
                right: false,
                top: false,
                bottom: false,
            },
            Right => Self {
                left: false,
                right: true,
                top: false,
                bottom: false,
            },
            TopLeft => Self {
                left: true,
                right: false,
                top: true,
                bottom: false,
            },
            TopRight => Self {
                left: false,
                right: true,
                top: true,
                bottom: false,
            },
            BottomLeft => Self {
                left: true,
                right: false,
                top: false,
                bottom: true,
            },
            BottomRight => Self {
                left: false,
                right: true,
                top: false,
                bottom: true,
            },
            _ => return Option::None,
        })
    }
    fn size(
        self,
        initial: (i32, i32),
        dx: i32,
        dy: i32,
        limits: crate::layout::SizeLimits,
    ) -> (i32, i32) {
        let w = if self.left {
            initial.0.saturating_sub(dx)
        } else if self.right {
            initial.0.saturating_add(dx)
        } else {
            initial.0
        };
        let h = if self.top {
            initial.1.saturating_sub(dy)
        } else if self.bottom {
            initial.1.saturating_add(dy)
        } else {
            initial.1
        };
        limits.constrain(w, h)
    }
    fn anchored(
        self,
        origin: Point<i32, Logical>,
        initial: (i32, i32),
        actual: (i32, i32),
    ) -> Point<i32, Logical> {
        (
            if self.left {
                origin.x.saturating_add(initial.0.saturating_sub(actual.0))
            } else {
                origin.x
            },
            if self.top {
                origin.y.saturating_add(initial.1.saturating_sub(actual.1))
            } else {
                origin.y
            },
        )
            .into()
    }
}

pub(super) struct ResizeAnchor {
    window: Window,
    edges: Edges,
    origin: Point<i32, Logical>,
    initial: (i32, i32),
    first: Serial,
    final_serial: Option<Serial>,
}

struct FloatingGrab {
    start: GrabStartData<Atelier>,
    window: Window,
    origin: Point<i32, Logical>,
    initial: (i32, i32),
    edges: Option<Edges>,
}

impl Atelier {
    pub(super) fn begin_floating_grab(
        &mut self,
        surface: ToplevelSurface,
        seat: WlSeat,
        serial: Serial,
        edge: Option<ResizeEdge>,
    ) {
        if !self.desktop_input_ready() || self.layout != atelier_config::Layout::Floating {
            return;
        }
        if Seat::<Self>::from_resource(&seat).as_ref() != Some(&self.seat) {
            return;
        }
        let Some(window) = self.window_for_surface(surface.wl_surface()) else {
            return;
        };
        if !self.windows.contains(&window) || self.placement(&window).is_some() {
            return;
        }
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        if !pointer
            .with_grab(|s, g| s == serial && g.is::<ClickGrab<Atelier>>())
            .unwrap_or(false)
        {
            return;
        }
        let Some(start) = pointer.grab_start_data() else {
            return;
        };
        let Some((focused, _)) = &start.focus else {
            return;
        };
        // Walk only subsurface parents, not arbitrary same-client toplevels.
        let mut root = focused.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        if &root != surface.wl_surface() || !root.is_alive() {
            return;
        }
        let Some(geometry) = self.space.element_geometry(&window) else {
            return;
        };
        let Some(origin) = self.space.element_location(&window) else {
            return;
        };
        let initial = (geometry.size.w.max(1), geometry.size.h.max(1));
        let edges = match edge {
            Some(edge) => match Edges::from_request(edge) {
                Some(e) => Some(e),
                None => return,
            },
            None => None,
        };
        // A new operation supersedes any old outstanding anchor for this window.
        self.resize_anchors.retain(|a| a.window != window);
        if let Some(edges) = edges {
            surface.with_pending_state(|s| {
                s.states.set(XdgState::Resizing);
                s.size = Some(initial.into());
            });
            let first = surface.send_configure();
            self.resize_anchors.push(ResizeAnchor {
                window: window.clone(),
                edges,
                origin,
                initial,
                first,
                final_serial: None,
            });
        }
        self.opening_fades.cancel(&window);
        self.scene_dirty = true;
        pointer.set_grab(
            self,
            FloatingGrab {
                start,
                window,
                origin,
                initial,
                edges,
            },
            serial,
            Focus::Clear,
        );
    }

    pub(super) fn cancel_floating_grab(&mut self, window: &Window) {
        self.resize_anchors.retain(|a| &a.window != window);
        if let Some(pointer) = self.seat.get_pointer() {
            let matching = pointer
                .with_grab(|_, grab| {
                    grab.downcast_ref::<FloatingGrab>()
                        .is_some_and(|g| &g.window == window)
                })
                .unwrap_or(false);
            if matching {
                pointer.unset_grab(self, SERIAL_COUNTER.next_serial(), 0);
            }
        }
    }

    pub(super) fn apply_resize_anchor(&mut self, window: &Window) {
        let Some(index) = self.resize_anchors.iter().position(|a| &a.window == window) else {
            return;
        };
        let Some(surface) = window.toplevel() else {
            return;
        };
        let serial = with_states(surface.wl_surface(), |states| {
            states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .and_then(|d| d.lock().ok()?.current_serial)
        });
        let Some(serial) = serial else {
            return;
        };
        let anchor = &self.resize_anchors[index];
        if serial < anchor.first {
            return;
        }
        if self.windows.contains(window)
            && self.placement(window).is_none()
            && self.desktop_input_ready()
        {
            let geometry = window.geometry();
            let position = anchor.edges.anchored(
                anchor.origin,
                anchor.initial,
                (geometry.size.w, geometry.size.h),
            );
            let top = self.space.elements().next_back().cloned();
            self.space.map_element(window.clone(), position, false);
            if let Some(top) = top {
                self.space.raise_element(&top, false);
            }
        }
        if anchor.final_serial.is_some_and(|end| serial >= end) {
            self.resize_anchors.remove(index);
        }
    }
}

impl PointerGrab<Atelier> for FloatingGrab {
    fn motion(
        &mut self,
        data: &mut Atelier,
        handle: &mut PointerInnerHandle<'_, Atelier>,
        _: Option<(WlSurface, Point<f64, Logical>)>,
        event: &pointer::MotionEvent,
    ) {
        handle.motion(data, None, event);
        if !data.desktop_input_ready()
            || !data.windows.contains(&self.window)
            || data.placement(&self.window).is_some()
        {
            handle.unset_grab(self, data, event.serial, event.time, false);
            return;
        }
        let dx = (event.location.x - self.start.location.x).round() as i32;
        let dy = (event.location.y - self.start.location.y).round() as i32;
        if let Some(edges) = self.edges {
            if let Some(surface) = self.window.toplevel() {
                let size = edges.size(self.initial, dx, dy, Atelier::size_limits(&self.window));
                surface.with_pending_state(|s| s.size = Some(size.into()));
                surface.send_pending_configure();
            }
        } else {
            data.space.map_element(
                self.window.clone(),
                (
                    self.origin.x.saturating_add(dx),
                    self.origin.y.saturating_add(dy),
                ),
                false,
            );
        }
        data.scene_dirty = true;
    }
    fn relative_motion(
        &mut self,
        _: &mut Atelier,
        _: &mut PointerInnerHandle<'_, Atelier>,
        _: Option<(WlSurface, Point<f64, Logical>)>,
        _: &pointer::RelativeMotionEvent,
    ) {
    }
    fn button(
        &mut self,
        data: &mut Atelier,
        handle: &mut PointerInnerHandle<'_, Atelier>,
        event: &pointer::ButtonEvent,
    ) {
        if handle.current_pressed().is_empty() {
            handle.unset_grab(self, data, event.serial, event.time, false);
        }
    }
    fn axis(
        &mut self,
        _: &mut Atelier,
        _: &mut PointerInnerHandle<'_, Atelier>,
        _: pointer::AxisFrame,
    ) {
    }
    fn frame(&mut self, data: &mut Atelier, handle: &mut PointerInnerHandle<'_, Atelier>) {
        handle.frame(data);
    }
    fn gesture_swipe_begin(
        &mut self,
        _: &mut Atelier,
        _: &mut PointerInnerHandle<'_, Atelier>,
        _: &pointer::GestureSwipeBeginEvent,
    ) {
    }
    fn gesture_swipe_update(
        &mut self,
        _: &mut Atelier,
        _: &mut PointerInnerHandle<'_, Atelier>,
        _: &pointer::GestureSwipeUpdateEvent,
    ) {
    }
    fn gesture_swipe_end(
        &mut self,
        _: &mut Atelier,
        _: &mut PointerInnerHandle<'_, Atelier>,
        _: &pointer::GestureSwipeEndEvent,
    ) {
    }
    fn gesture_pinch_begin(
        &mut self,
        _: &mut Atelier,
        _: &mut PointerInnerHandle<'_, Atelier>,
        _: &pointer::GesturePinchBeginEvent,
    ) {
    }
    fn gesture_pinch_update(
        &mut self,
        _: &mut Atelier,
        _: &mut PointerInnerHandle<'_, Atelier>,
        _: &pointer::GesturePinchUpdateEvent,
    ) {
    }
    fn gesture_pinch_end(
        &mut self,
        _: &mut Atelier,
        _: &mut PointerInnerHandle<'_, Atelier>,
        _: &pointer::GesturePinchEndEvent,
    ) {
    }
    fn gesture_hold_begin(
        &mut self,
        _: &mut Atelier,
        _: &mut PointerInnerHandle<'_, Atelier>,
        _: &pointer::GestureHoldBeginEvent,
    ) {
    }
    fn gesture_hold_end(
        &mut self,
        _: &mut Atelier,
        _: &mut PointerInnerHandle<'_, Atelier>,
        _: &pointer::GestureHoldEndEvent,
    ) {
    }
    fn start_data(&self) -> &GrabStartData<Atelier> {
        &self.start
    }
    fn unset(&mut self, data: &mut Atelier) {
        if self.edges.is_some() {
            if let Some(surface) = self.window.toplevel().filter(|s| s.alive()) {
                surface.with_pending_state(|s| s.states.unset(XdgState::Resizing));
                let final_serial = surface.send_configure();
                if let Some(anchor) = data
                    .resize_anchors
                    .iter_mut()
                    .find(|a| a.window == self.window)
                {
                    anchor.final_serial = Some(final_serial);
                }
            }
        }
        data.scene_dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resize_uses_independent_constraints_and_actual_committed_size() {
        let edge = Edges::from_request(ResizeEdge::TopLeft).unwrap();
        let limits = crate::layout::SizeLimits {
            min: (80, 60),
            max: (200, 180),
        };
        assert_eq!(edge.size((100, 100), 90, -200, limits), (80, 180));
        assert_eq!(
            edge.anchored((20, 30).into(), (100, 100), (90, 150)),
            (30, -20).into()
        );
        let edge = Edges::from_request(ResizeEdge::BottomRight).unwrap();
        assert_eq!(
            edge.anchored((20, 30).into(), (100, 100), (160, 170)),
            (20, 30).into()
        );
    }
    #[test]
    fn resize_rejects_no_edge_and_saturates_extreme_deltas() {
        assert!(Edges::from_request(ResizeEdge::None).is_none());
        let edge = Edges::from_request(ResizeEdge::Left).unwrap();
        assert_eq!(
            edge.size((100, 100), i32::MIN, 0, Default::default()),
            (i32::MAX, 100)
        );
    }
}
