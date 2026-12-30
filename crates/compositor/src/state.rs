use smithay::{
    backend::renderer::utils::{on_commit_buffer_handler, RendererSurfaceStateUserData},
    delegate_compositor, delegate_layer_shell, delegate_output, delegate_seat, delegate_shm,
    delegate_xdg_shell,
    desktop::{
        layer_map_for_output, LayerSurface as DesktopLayer, PopupKind, PopupManager, Space, Window,
        WindowSurfaceType,
    },
    input::{pointer::CursorImageStatus, Seat, SeatHandler, SeatState},
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::wayland_server::{
        backend::{ClientData, ClientId, DisconnectReason},
        protocol::{
            wl_buffer::WlBuffer, wl_output::WlOutput, wl_seat::WlSeat, wl_surface::WlSurface,
        },
        Client, DisplayHandle,
    },
    utils::{Logical, Point, Serial, Transform, SERIAL_COUNTER},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            get_parent, is_sync_subsurface, with_states, CompositorClientState, CompositorHandler,
            CompositorState,
        },
        output::{OutputHandler, OutputManagerState},
        selection::{
            data_device::{
                ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
            },
            SelectionHandler,
        },
        shell::wlr_layer::{Layer, LayerSurface, WlrLayerShellHandler, WlrLayerShellState},
        shell::xdg::{
            PopupSurface, PositionerState, SurfaceCachedState, ToplevelSurface, XdgShellHandler,
            XdgShellState, XdgToplevelSurfaceData,
        },
        shm::{ShmHandler, ShmState},
    },
};
use std::os::fd::OwnedFd;
#[path = "floating_grab.rs"]
mod floating_grab;
#[cfg(feature = "native-session")]
#[path = "lock_protocol.rs"]
mod lock_protocol;
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State as XdgState;

/// Fullscreen takes precedence over maximized; restore geometry belongs to
/// the normal placement and survives workspace changes and mode transitions.
#[derive(Clone)]
struct Placement {
    surface: ToplevelSurface,
    normal: Option<Point<i32, Logical>>,
    fullscreen: bool,
    maximized: bool,
}
pub struct Atelier {
    display: DisplayHandle,
    compositor: CompositorState,
    shell: XdgShellState,
    layer_shell: WlrLayerShellState,
    focused_layer: Option<WlSurface>,
    shm: ShmState,
    seats: SeatState<Self>,
    data_device: DataDeviceState,
    // Serial of the last accepted clipboard selection request.
    selection_serial: Option<Serial>,
    clipboard_source: Option<WlDataSource>,
    _outputs: OutputManagerState,
    #[cfg(feature = "native-session")]
    cursor_shapes: Option<smithay::wayland::cursor_shape::CursorShapeManagerState>,
    pub seat: Seat<Self>,
    pub space: Space<Window>,
    pub output: Output,
    pub popups: PopupManager,
    pub pointer_position: Point<f64, Logical>,
    cursor_status: CursorImageStatus,
    cascade: usize,
    pending: Vec<ToplevelSurface>,
    layout: atelier_config::Layout,
    windows: Vec<Window>,
    grid_hints: Vec<(Window, crate::layout::SizeLimits)>,
    resize_anchors: Vec<floating_grab::ResizeAnchor>,
    task_ids: Vec<(Window, u64)>,
    placements: Vec<Placement>,
    spacing: atelier_config::WindowSpacing,
    border: atelier_config::WindowBorder,
    shadow: atelier_config::WindowShadow,
    corner_radius: u32,
    window_rules: atelier_config::WindowRules,
    backdrop_blur: u32,
    panel_backdrop_blur: u32,
    dock_backdrop_blur: u32,
    widget_backdrop_blur: u32,
    shell_radius: u32,
    transparency: atelier_config::Transparency,
    motion: atelier_config::Motion,
    opening_fades: crate::motion::OpeningFades<Window>,
    appearance_monitor: Option<atelier_config::AppearanceMonitor>,
    next_task_id: u64,
    workspace_affinity: crate::workspace_affinity::Affinity<Output>,
    parked: [Vec<(Window, Point<i32, Logical>)>; crate::workspace_affinity::WORKSPACE_COUNT],
    remembered_focus: [Option<u64>; crate::workspace_affinity::WORKSPACE_COUNT],
    focused: Option<Window>,
    scene_dirty: bool,
    session_lock:
        crate::session_lock::Lifecycle<smithay::reexports::wayland_server::backend::ObjectId>,
    pub(crate) input_gate: crate::session_lock::InputGate<smithay::input::keyboard::Keycode>,
    restore_input: bool,
    #[cfg(feature = "native-session")]
    lock_protocol: lock_protocol::Protocol,
}

impl Atelier {
    pub fn new(display: &DisplayHandle, layout: atelier_config::Layout) -> anyhow::Result<Self> {
        Self::new_for_output(display, layout, "ATELIER-NESTED-1", "Nested display")
    }

    pub fn new_for_output(
        display: &DisplayHandle,
        layout: atelier_config::Layout,
        name: &str,
        model: &str,
    ) -> anyhow::Result<Self> {
        let mut seats = SeatState::new();
        let mut seat = seats.new_wl_seat(display, "atelier-seat");
        seat.add_keyboard(Default::default(), 200, 25)?;
        seat.add_pointer();
        let output = Output::new(
            name.into(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "Atelier".into(),
                model: model.into(),
            },
        );
        output.create_global::<Self>(display);
        let mut space = Space::default();
        space.map_output(&output, (0, 0));
        let mut workspace_affinity = crate::workspace_affinity::Affinity::new();
        workspace_affinity.reconcile(std::slice::from_ref(&output));
        let appearance = atelier_config::appearance_path()
            .and_then(|p| atelier_config::Appearance::load(&p))
            .unwrap_or_else(|error| {
                tracing::warn!(?error, "using default native appearance");
                Default::default()
            });
        Ok(Self {
            display: display.clone(),
            compositor: CompositorState::new::<Self>(display),
            shell: XdgShellState::new::<Self>(display),
            layer_shell: WlrLayerShellState::new::<Self>(display),
            focused_layer: None,
            shm: ShmState::new::<Self>(display, vec![]),
            seats,
            data_device: DataDeviceState::new::<Self>(display),
            selection_serial: None,
            clipboard_source: None,
            _outputs: OutputManagerState::new_with_xdg_output::<Self>(display),
            #[cfg(feature = "native-session")]
            cursor_shapes: None,
            seat,
            space,
            output,
            popups: PopupManager::default(),
            pointer_position: (0.0, 0.0).into(),
            cursor_status: CursorImageStatus::default_named(),
            cascade: 0,
            pending: Vec::new(),
            layout,
            windows: Vec::new(),
            grid_hints: Vec::new(),
            resize_anchors: Vec::new(),
            task_ids: Vec::new(),
            next_task_id: 1,
            placements: Vec::new(),
            spacing: appearance.window_spacing,
            border: appearance.window_border,
            shadow: appearance.window_shadow,
            corner_radius: appearance.window_corner_radius,
            window_rules: appearance.window_rules,
            backdrop_blur: appearance.backdrop_blur,
            panel_backdrop_blur: appearance.panel_backdrop_blur,
            dock_backdrop_blur: appearance.dock_backdrop_blur,
            widget_backdrop_blur: appearance.widget_backdrop_blur,
            shell_radius: appearance.button_radius,
            transparency: appearance.transparency,
            motion: appearance.motion,
            opening_fades: Default::default(),
            appearance_monitor: atelier_config::appearance_path()
                .ok()
                .map(atelier_config::AppearanceMonitor::new),
            workspace_affinity,
            parked: std::array::from_fn(|_| Vec::new()),
            remembered_focus: [None; crate::workspace_affinity::WORKSPACE_COUNT],
            focused: None,
            scene_dirty: true,
            session_lock: Default::default(),
            input_gate: Default::default(),
            restore_input: false,
            #[cfg(feature = "native-session")]
            lock_protocol: Default::default(),
        })
    }

    #[cfg(feature = "native-session")]
    pub(crate) fn cursor_status(&self) -> &CursorImageStatus {
        &self.cursor_status
    }

    #[cfg(feature = "native-session")]
    pub(crate) fn enable_cursor_shapes(&mut self) {
        if self.cursor_shapes.is_none() {
            self.cursor_shapes = Some(
                smithay::wayland::cursor_shape::CursorShapeManagerState::new::<Self>(&self.display),
            );
        }
    }

    #[cfg(feature = "native-session")]
    pub(crate) fn send_cursor_frames(&self, output: &Output, time: std::time::Duration) {
        if !self.desktop_visible()
            || self.space.output_under(self.pointer_position).next() != Some(output)
        {
            return;
        }
        use smithay::reexports::wayland_server::Resource;
        if let CursorImageStatus::Surface(surface) = &self.cursor_status {
            if surface.is_alive() {
                smithay::desktop::utils::send_frames_surface_tree(
                    surface,
                    output,
                    time,
                    None,
                    |_, _| Some(output.clone()),
                );
            }
        }
    }

    /// Ordinary desktop surfaces must never be used as a lock fallback.
    pub(crate) fn desktop_visible(&self) -> bool {
        self.session_lock.desktop_visible()
    }
    pub(crate) fn desktop_input_ready(&self) -> bool {
        self.desktop_visible() && !self.input_gate.waiting() && !self.restore_input
    }
    #[cfg(feature = "native-session")]
    pub(crate) fn protected_frame(&self) -> Option<crate::session_lock::ProtectedFrame> {
        self.session_lock.protected_frame()
    }
    #[cfg(feature = "native-session")]
    pub(crate) fn protected_frame_presented(&mut self, frame: crate::session_lock::ProtectedFrame) {
        self.confirm_lock_frame(frame);
    }

    // Ordinary desktop focus is restored only after every held control has
    // been released without a focus target. This also blocks workspace IPC.
    pub(crate) fn sync_input_boundary(&mut self, time: u32) {
        #[cfg(feature = "native-session")]
        self.sync_lock_input(time);
        #[cfg(not(feature = "native-session"))]
        let _ = time;
    }
    pub(crate) fn input_pointer_focus(&self) -> Option<(WlSurface, Point<f64, Logical>)> {
        if self.input_gate.waiting() || self.restore_input {
            return None;
        }
        #[cfg(feature = "native-session")]
        if !self.desktop_visible() {
            if !self.recovery_input_ready() {
                return None;
            }
            let root = self.lock_surface()?;
            return smithay::desktop::utils::under_from_surface_tree(
                root,
                self.pointer_position,
                (0, 0),
                WindowSurfaceType::TOPLEVEL | WindowSurfaceType::SUBSURFACE,
            )
            .map(|(surface, origin)| (surface, origin.to_f64()));
        }
        self.surface_under_pointer()
    }

    pub fn take_scene_dirty(&mut self) -> bool {
        let changed = self.opening_fades.tick(std::time::Instant::now());
        std::mem::take(&mut self.scene_dirty) || changed
    }

    pub fn resize(&mut self, width: i32, height: i32) {
        self.resize_with_refresh(width, height, 60_000);
    }

    pub fn resize_with_refresh(&mut self, width: i32, height: i32, refresh: i32) {
        let mode = Mode {
            size: (width, height).into(),
            refresh,
        };
        if self.output.current_mode() != Some(mode) {
            self.scene_dirty = true;
            let previous = self.output.current_mode();
            self.output.change_current_state(
                Some(mode),
                Some(Transform::Normal),
                Some(Scale::Integer(1)),
                Some((0, 0).into()),
            );
            self.output.set_preferred(mode);
            if let Some(previous) = previous {
                self.output.delete_mode(previous);
            }
            layer_map_for_output(&self.output).arrange();
            self.reflow();
            // Reproject immediately when geometry shrinks, not only on the
            // next physical input event.
            if let Some(location) = crate::output_geometry::project_pointer(
                self.pointer_position,
                self.space
                    .outputs()
                    .filter_map(|output| self.space.output_geometry(output)),
            ) {
                if location != self.pointer_position {
                    self.pointer_position = location;
                    if let Some(pointer) = self.seat.get_pointer() {
                        let focus = self.input_pointer_focus();
                        pointer.motion(
                            self,
                            focus,
                            &smithay::input::pointer::MotionEvent {
                                location,
                                serial: SERIAL_COUNTER.next_serial(),
                                time: 0,
                            },
                        );
                        pointer.frame(self);
                    }
                }
            }
        }
    }

    pub(crate) fn shell_backdrop(
        &self,
        namespace: &str,
    ) -> Option<(crate::scene::BlurTarget, u32, u32)> {
        use crate::scene::BlurTarget;
        match namespace {
            "atelier-panel" if self.transparency.panel < 100 && self.panel_backdrop_blur > 0 => {
                Some((BlurTarget::Panel, self.panel_backdrop_blur, 0))
            }
            "atelier-dock" if self.transparency.dock < 100 && self.dock_backdrop_blur > 0 => {
                Some((BlurTarget::Dock, self.dock_backdrop_blur, self.shell_radius))
            }
            "atelier-widget-cards-v1"
                if self.transparency.widgets < 100 && self.widget_backdrop_blur > 0 =>
            {
                Some((BlurTarget::Widgets, self.widget_backdrop_blur, 0))
            }
            _ => None,
        }
    }
    /// Exact app IDs are appearance hints only, never trusted identity.
    fn window_rule(&self, window: &Window) -> atelier_config::WindowRule {
        if self.window_rules.is_empty() {
            return Default::default();
        }
        let Some(toplevel) = window.toplevel() else {
            return Default::default();
        };
        with_states(toplevel.wl_surface(), |states| {
            let Some(data) = states.data_map.get::<XdgToplevelSurfaceData>() else {
                return Default::default();
            };
            let Ok(data) = data.lock() else {
                return Default::default();
            };
            data.app_id
                .as_deref()
                .and_then(|id| self.window_rules.get(id))
                .copied()
                .unwrap_or_default()
        })
    }
    pub(crate) fn window_backdrop_blur(&self, window: &Window) -> u32 {
        if self.focused.as_ref() == Some(window)
            && self.placement(window).is_none()
            && self.window_alpha(window) < 1.0
        {
            self.window_rule(window)
                .backdrop_blur
                .unwrap_or(self.backdrop_blur)
        } else {
            0
        }
    }
    /// Leave backdrop replacements at their settled opacity. A focused
    /// window with actual blur does not run a partial fade in this milestone.
    pub(crate) fn window_opening_factor(&self, window: &Window) -> f32 {
        if self.placement(window).is_some() || self.window_backdrop_blur(window) > 0 {
            1.0
        } else {
            self.opening_fades.factor(window)
        }
    }
    pub(crate) fn window_corner_radius(&self, window: &Window) -> u32 {
        if self.placement(window).is_some() {
            0
        } else {
            self.window_rule(window)
                .corner_radius
                .unwrap_or(self.corner_radius)
        }
    }
    pub(crate) fn window_alpha(&self, window: &Window) -> f32 {
        if self.placement(window).is_some() {
            1.0
        } else {
            self.window_rule(window)
                .alpha(self.transparency, self.focused.as_ref() == Some(window))
        }
    }
    pub(crate) fn window_shadow(&self, window: &Window) -> Option<atelier_config::WindowShadow> {
        (self.shadow.radius > 0
            && self.shadow.opacity > 0
            && self.placement(window).is_none()
            && !self.window_rule(window).disable_shadow)
            .then_some(self.shadow)
    }
    pub(crate) fn window_border(
        &self,
        window: &Window,
    ) -> Option<(&atelier_config::WindowBorder, bool)> {
        (self.border.width > 0 && self.placement(window).is_none())
            .then_some((&self.border, self.focused.as_ref() == Some(window)))
    }
    fn placement(&self, window: &Window) -> Option<&Placement> {
        window
            .toplevel()
            .and_then(|surface| self.placements.iter().find(|p| &p.surface == surface))
    }
    fn is_fullscreen(&self, window: &Window) -> bool {
        self.placement(window).is_some_and(|p| p.fullscreen)
    }
    fn size_limits(window: &Window) -> crate::layout::SizeLimits {
        let Some(surface) = window.toplevel() else {
            return Default::default();
        };
        with_states(surface.wl_surface(), |states| {
            let mut cache = states.cached_state.get::<SurfaceCachedState>();
            let current = cache.current();
            crate::layout::SizeLimits {
                min: (current.min_size.w, current.min_size.h),
                max: (current.max_size.w, current.max_size.h),
            }
        })
    }
    fn output_areas(
        &self,
    ) -> Option<(
        smithay::utils::Rectangle<i32, Logical>,
        smithay::utils::Rectangle<i32, Logical>,
    )> {
        let full = self.space.output_geometry(&self.output)?;
        let local = layer_map_for_output(&self.output).non_exclusive_zone();
        Some((full, crate::output_geometry::global_work_area(full, local)))
    }
    fn reflow(&mut self) {
        let Some((bounds, zone)) = self.output_areas() else {
            return;
        };
        let top = self.space.elements().next_back().cloned();
        self.grid_hints.clear();
        if self.layout == atelier_config::Layout::Grid {
            let normal: Vec<_> = self
                .windows
                .iter()
                .filter(|w| self.placement(w).is_none())
                .cloned()
                .collect();
            self.grid_hints = normal
                .iter()
                .map(|w| (w.clone(), Self::size_limits(w)))
                .collect();
            // Compute all cells before changing any window, so an impossible
            // minimum cannot leave a partially applied tiled arrangement.
            let fitted =
                crate::layout::spaced_grid(zone.size.w, zone.size.h, normal.len(), self.spacing)
                    .and_then(|tiles| {
                        tiles
                            .into_iter()
                            .zip(&self.grid_hints)
                            .map(|(tile, (_, limits))| {
                                limits.fit_tile(crate::scene::inset_tile(tile, self.border.width))
                            })
                            .collect::<Option<Vec<_>>>()
                    });
            for (index, window) in normal.iter().enumerate() {
                let (position, size) = if let Some(tiles) = &fitted {
                    let tile = tiles[index];
                    (
                        (
                            zone.loc.x.saturating_add(tile.x),
                            zone.loc.y.saturating_add(tile.y),
                        ),
                        Some((tile.width, tile.height).into()),
                    )
                } else {
                    // An impossible grid becomes a client-sized cascade.
                    // Do not request a potentially enormous client minimum.
                    let offset = 24 + (index % 8) as i32 * 24;
                    (
                        (
                            zone.loc
                                .x
                                .saturating_add(offset.min(zone.size.w.saturating_sub(1).max(0))),
                            zone.loc
                                .y
                                .saturating_add(offset.min(zone.size.h.saturating_sub(1).max(0))),
                        ),
                        None,
                    )
                };
                self.space.map_element(window.clone(), position, false);
                if let Some(surface) = window.toplevel() {
                    surface.with_pending_state(|state| state.size = size);
                    surface.send_pending_configure();
                }
            }
        }
        let special: Vec<_> = self
            .windows
            .iter()
            .filter_map(|w| self.placement(w).map(|p| (w.clone(), p.fullscreen)))
            .collect();
        for (window, full) in special {
            let (position, size) = if full {
                (bounds.loc, bounds.size)
            } else {
                (zone.loc, (zone.size.w.max(1), zone.size.h.max(1)).into())
            };
            self.space.map_element(window.clone(), position, false);
            if let Some(surface) = window.toplevel() {
                surface.with_pending_state(|state| state.size = Some(size));
                surface.send_pending_configure();
            }
        }
        if let Some(top) = top {
            self.space.raise_element(&top, false);
        }
    }

    fn set_placement(&mut self, surface: ToplevelSurface, fullscreen: bool, enabled: bool) {
        let window = self.window_for_surface(surface.wl_surface());
        if let Some(window) = &window {
            self.cancel_floating_grab(window);
        }
        let Some((bounds, zone)) = self.output_areas() else {
            return;
        };
        let index = self.placements.iter().position(|p| p.surface == surface);
        let mut placement = match index {
            Some(index) => self.placements.remove(index),
            None => Placement {
                surface: surface.clone(),
                normal: window.as_ref().and_then(|w| {
                    self.space.element_location(w).or_else(|| {
                        self.parked
                            .iter()
                            .flatten()
                            .find(|(candidate, _)| candidate == w)
                            .map(|(_, p)| *p)
                    })
                }),
                fullscreen: false,
                maximized: false,
            },
        };
        if fullscreen {
            placement.fullscreen = enabled;
        } else {
            placement.maximized = enabled;
        }
        let active = placement.fullscreen || placement.maximized;
        surface.with_pending_state(|state| {
            if placement.fullscreen {
                state.states.set(XdgState::Fullscreen);
            } else {
                state.states.unset(XdgState::Fullscreen);
            }
            if placement.maximized && !placement.fullscreen {
                state.states.set(XdgState::Maximized);
            } else {
                state.states.unset(XdgState::Maximized);
            }
            state.size = if placement.fullscreen {
                Some(bounds.size)
            } else if placement.maximized {
                Some((zone.size.w.max(1), zone.size.h.max(1)).into())
            } else {
                None
            };
        });
        if active {
            if let Some(window) = &window {
                self.opening_fades.cancel(window);
            }
            self.placements.push(placement);
        } else if let (Some(window), Some(location)) = (&window, placement.normal) {
            if self.windows.contains(window) {
                self.space.map_element(window.clone(), location, false);
            } else {
                for (candidate, position) in self.parked.iter_mut().flatten() {
                    if candidate == window {
                        *position = location;
                    }
                }
            }
        }
        // Reflow may supply the final grid size before sending configure.
        self.scene_dirty = true;
        self.reflow();
        if surface.is_initial_configure_sent() {
            surface.send_pending_configure();
        }
    }

    pub fn focus(&mut self, window: Option<Window>, serial: Serial) {
        if !self.desktop_input_ready() {
            return;
        }
        self.scene_dirty = true;
        self.focused_layer = None;
        self.focused = window.clone();
        if let Some(window) = &window {
            // Once a window settles for backdrop composition, losing focus
            // must not resume a partially completed opening fade.
            if self.window_backdrop_blur(window) > 0 {
                self.opening_fades.cancel(window);
            }
            self.space.raise_element(window, true);
        }
        for candidate in self.space.elements() {
            if let Some(toplevel) = candidate.toplevel() {
                if window.is_none() {
                    candidate.set_activated(false);
                }
                toplevel.send_pending_configure();
            }
        }
        let target = window
            .as_ref()
            .and_then(Window::toplevel)
            .map(|s| s.wl_surface().clone());
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, target, serial);
        }
    }

    /// Apply only geometry settings owned by the compositor. Defer reflow
    /// during grabs so a save cannot invalidate active input interactions.
    pub fn refresh_appearance(&mut self) -> bool {
        if self.seat.get_pointer().is_some_and(|p| p.is_grabbed())
            || self.seat.get_keyboard().is_some_and(|k| k.is_grabbed())
        {
            return false;
        }
        let Some(monitor) = self.appearance_monitor.as_mut() else {
            return false;
        };
        match monitor.poll() {
            Ok(Some(appearance))
                if appearance.window_spacing != self.spacing
                    || appearance.window_border != self.border
                    || appearance.window_shadow != self.shadow
                    || appearance.window_corner_radius != self.corner_radius
                    || appearance.window_rules != self.window_rules
                    || appearance.backdrop_blur != self.backdrop_blur
                    || appearance.panel_backdrop_blur != self.panel_backdrop_blur
                    || appearance.dock_backdrop_blur != self.dock_backdrop_blur
                    || appearance.widget_backdrop_blur != self.widget_backdrop_blur
                    || appearance.button_radius != self.shell_radius
                    || appearance.transparency != self.transparency
                    || appearance.motion != self.motion =>
            {
                let geometry = appearance.window_spacing != self.spacing
                    || appearance.window_border.width != self.border.width;
                let input_changed = geometry
                    || appearance.window_corner_radius != self.corner_radius
                    || appearance.window_rules != self.window_rules;
                if appearance.motion != self.motion
                    || appearance.transparency != self.transparency
                    || appearance.backdrop_blur != self.backdrop_blur
                    || appearance.window_rules != self.window_rules
                {
                    self.opening_fades.clear();
                }
                self.motion = appearance.motion;
                self.spacing = appearance.window_spacing;
                self.border = appearance.window_border;
                self.shadow = appearance.window_shadow;
                self.corner_radius = appearance.window_corner_radius;
                self.window_rules = appearance.window_rules;
                self.backdrop_blur = appearance.backdrop_blur;
                self.panel_backdrop_blur = appearance.panel_backdrop_blur;
                self.dock_backdrop_blur = appearance.dock_backdrop_blur;
                self.widget_backdrop_blur = appearance.widget_backdrop_blur;
                self.shell_radius = appearance.button_radius;
                self.transparency = appearance.transparency;
                if geometry {
                    self.reflow();
                }
                self.scene_dirty = true;
                input_changed
            }
            Err(error) => {
                tracing::warn!(?error, "retaining last valid native appearance");
                false
            }
            _ => false,
        }
    }

    pub fn active_workspace(&self) -> usize {
        // The live backend still owns one output for the lifetime of the seat.
        self.workspace_affinity
            .visible(&self.output)
            .expect("primary output has a workspace")
    }

    pub fn select_workspace(&mut self, target: usize, move_focused: bool, serial: Serial) {
        if !self.desktop_input_ready() {
            return;
        }
        let active = self.active_workspace();
        if target >= self.parked.len() || target == active {
            return;
        }
        // Live multi-output mapping is not implemented; never switch to a
        // workspace owned by another output through the single-output path.
        if self.workspace_affinity.owner(target) != Some(&self.output) {
            return;
        }
        if self.seat.get_pointer().is_some_and(|p| p.is_grabbed())
            || self.seat.get_keyboard().is_some_and(|k| k.is_grabbed())
        {
            return;
        }
        if move_focused {
            let Some(window) = self.focused.clone() else {
                return;
            };
            let position = self
                .space
                .element_location(&window)
                .unwrap_or((24, 24).into());
            // Parking is not destruction: retain stable task identity and
            // saved special placement instead of removing and recreating them.
            self.cancel_floating_grab(&window);
            self.opening_fades.cancel(&window);
            self.space.unmap_elem(&window);
            self.windows.retain(|candidate| candidate != &window);
            window.set_activated(false);
            if let Some(surface) = window.toplevel() {
                surface.send_pending_configure();
            }
            self.parked[target].push((window.clone(), position));
            if let Some(id) = self
                .task_ids
                .iter()
                .find(|(w, _)| w == &window)
                .map(|(_, id)| *id)
            {
                self.remembered_focus[active] = None;
                if self.remembered_focus[target].is_none() {
                    self.remembered_focus[target] = Some(id);
                }
            }
            self.reflow();
            let next = self.space.elements().next_back().cloned();
            self.focus(next, serial);
            return;
        }
        self.opening_fades.clear();
        self.remembered_focus[active] = self.focused.as_ref().and_then(|w| {
            self.task_ids
                .iter()
                .find(|(candidate, _)| candidate == w)
                .map(|(_, id)| *id)
        });
        self.focus(None, serial);
        // Preserve stacking and floating coordinates while removing every hidden window from rendering and hit testing.
        let outgoing: Vec<_> = self
            .space
            .elements()
            .filter_map(|w| self.space.element_location(w).map(|p| (w.clone(), p)))
            .collect();
        for (window, _) in &outgoing {
            self.space.unmap_elem(window);
        }
        self.parked[active] = outgoing;
        self.workspace_affinity.activate(target);
        let incoming = std::mem::take(&mut self.parked[target]);
        self.windows.clear();
        for (window, position) in incoming {
            self.space.map_element(window.clone(), position, false);
            self.windows.push(window);
        }
        self.reflow();
        let next = self.remembered_focus[target]
            .and_then(|id| {
                self.task_ids
                    .iter()
                    .find(|(w, key)| *key == id && self.windows.contains(w))
                    .map(|(w, _)| w.clone())
            })
            .or_else(|| self.space.elements().next_back().cloned());
        self.focus(next, serial);
        tracing::info!(workspace = target + 1, "workspace activated");
    }

    pub fn task_inventory(&self, session: [u8; 16]) -> atelier_config::tasks::TaskSnapshot {
        use atelier_config::tasks::{TaskSnapshot, TaskWindow, MAX_WINDOWS};
        if !self.desktop_visible() {
            return TaskSnapshot {
                version: 2,
                session,
                truncated: false,
                windows: vec![],
                fullscreen_active: Some(false),
            };
        }
        let mut windows = Vec::new();
        let mut truncated = false;
        let all = self
            .windows
            .iter()
            .map(|w| (self.active_workspace(), w))
            .chain(
                self.parked
                    .iter()
                    .enumerate()
                    .flat_map(|(index, items)| items.iter().map(move |(w, _)| (index, w))),
            );
        for (workspace, window) in all {
            let Some((_, id)) = self.task_ids.iter().find(|(w, _)| w == window) else {
                continue;
            };
            if windows.len() >= MAX_WINDOWS {
                truncated = true;
                break;
            }
            let Some(surface) = window.toplevel() else {
                continue;
            };
            let (app_id, title) = with_states(surface.wl_surface(), |states| {
                states
                    .data_map
                    .get::<XdgToplevelSurfaceData>()
                    .and_then(|data| {
                        let data = data.lock().ok()?;
                        Some((
                            data.app_id.clone().unwrap_or_default(),
                            data.title.clone().unwrap_or_default(),
                        ))
                    })
                    .unwrap_or_default()
            });
            let clean = |text: String, limit: usize| {
                text.chars()
                    .filter(|c| !c.is_control())
                    .take(limit)
                    .collect::<String>()
            };
            windows.push(TaskWindow {
                id: *id,
                app_id: clean(app_id, 128),
                title: clean(title, 256),
                workspace: (workspace + 1) as u8,
                focused: self.focused.as_ref() == Some(window),
            });
        }
        windows.sort_by_key(|w| w.id);
        let fullscreen_active = self.focused.as_ref().is_some_and(|w| self.is_fullscreen(w));
        TaskSnapshot {
            version: 2,
            session,
            truncated,
            windows,
            fullscreen_active: Some(fullscreen_active),
        }
    }

    pub fn activate_task(&mut self, id: u64, serial: Serial) -> bool {
        if !self.desktop_input_ready() {
            return false;
        }
        if self.seat.get_pointer().is_some_and(|p| p.is_grabbed())
            || self.seat.get_keyboard().is_some_and(|k| k.is_grabbed())
        {
            return false;
        }
        // Do not steal keyboard focus from an interactive layer surface.
        if self.focused_layer.is_some() {
            return false;
        }
        let Some(window) = self
            .task_ids
            .iter()
            .find(|(_, key)| *key == id)
            .map(|(w, _)| w.clone())
        else {
            return false;
        };
        if !self.windows.contains(&window) {
            let Some(target) = self
                .parked
                .iter()
                .position(|items| items.iter().any(|(w, _)| w == &window))
            else {
                return false;
            };
            self.select_workspace(target, false, serial);
        }
        if !self.windows.contains(&window) {
            return false;
        }
        self.focus(Some(window), serial);
        true
    }

    fn window_for_surface(&self, surface: &WlSurface) -> Option<Window> {
        self.windows
            .iter()
            .chain(self.parked.iter().flatten().map(|(window, _)| window))
            .find(|w| w.toplevel().is_some_and(|s| s.wl_surface() == surface))
            .cloned()
    }

    fn layer_hit(
        &self,
        layers: &[Layer],
    ) -> Option<(DesktopLayer, WlSurface, Point<f64, Logical>)> {
        let p = self.pointer_position;
        let output_origin = self.space.output_geometry(&self.output)?.loc;
        let map = layer_map_for_output(&self.output);
        for &level in layers {
            for layer in map.layers_on(level).rev() {
                let Some(geometry) = map.layer_geometry(layer) else {
                    continue;
                };
                let origin = output_origin + geometry.loc - layer.bbox().loc;
                let local = (p.x - f64::from(origin.x), p.y - f64::from(origin.y));
                if let Some((surface, offset)) = layer.surface_under(local, WindowSurfaceType::ALL)
                {
                    return Some((
                        layer.clone(),
                        surface,
                        (
                            f64::from(origin.x + offset.x),
                            f64::from(origin.y + offset.y),
                        )
                            .into(),
                    ));
                }
            }
        }
        None
    }

    /// Walk the same front-to-back window order used for rendering. Popups
    /// retain their normal input regions, while clipped corners let the
    /// next eligible window receive input.
    fn window_hit(&self) -> Option<(Window, WlSurface, Point<f64, Logical>)> {
        let p = self.pointer_position;
        for window in self.space.elements().rev() {
            let Some(geometry) = self.space.element_geometry(window) else {
                continue;
            };
            let origin = geometry.loc - window.geometry().loc;
            let local = p - origin.to_f64();
            let radius = self.window_corner_radius(window);
            let hit = if radius == 0 {
                window.surface_under(local, WindowSurfaceType::ALL)
            } else {
                window
                    .surface_under(
                        local,
                        WindowSurfaceType::POPUP | WindowSurfaceType::SUBSURFACE,
                    )
                    .or_else(|| {
                        crate::scene::rounded_contains(geometry, radius, p)
                            .then(|| {
                                window.surface_under(
                                    local,
                                    WindowSurfaceType::TOPLEVEL | WindowSurfaceType::SUBSURFACE,
                                )
                            })
                            .flatten()
                    })
            };
            if let Some((surface, offset)) = hit {
                return Some((window.clone(), surface, (origin + offset).to_f64()));
            }
        }
        None
    }
    pub fn surface_under_pointer(&self) -> Option<(WlSurface, Point<f64, Logical>)> {
        if !self.desktop_input_ready() {
            return None;
        }
        if let Some((_, surface, origin)) = self.layer_hit(&[Layer::Overlay, Layer::Top]) {
            return Some((surface, origin));
        }
        if let Some((_, surface, origin)) = self.window_hit() {
            return Some((surface, origin));
        }
        self.layer_hit(&[Layer::Bottom, Layer::Background])
            .map(|(_, surface, origin)| (surface, origin))
    }

    pub fn focus_pointer(&mut self, serial: Serial) {
        if !self.desktop_input_ready() {
            return;
        }
        let layer = self
            .layer_hit(&[Layer::Overlay, Layer::Top])
            .map(|(layer, _, _)| layer);
        let window = self.window_hit().map(|(window, _, _)| window);
        let layer = layer.or_else(|| {
            if window.is_none() {
                self.layer_hit(&[Layer::Bottom, Layer::Background])
                    .map(|(layer, _, _)| layer)
            } else {
                None
            }
        });
        if let Some(layer) = layer {
            // Non-interactive layer clicks never focus the application behind them.
            if layer.can_receive_keyboard_focus() {
                self.focus(None, serial);
                let surface = layer.wl_surface().clone();
                self.focused_layer = Some(surface.clone());
                if let Some(keyboard) = self.seat.get_keyboard() {
                    keyboard.set_focus(self, Some(surface), serial);
                }
            }
        } else {
            self.focus(window, serial);
        }
    }

    /// Notify only trees owned by this completed output. Spanning windows
    /// use a stable largest-overlap callback owner, including popup bounds.
    pub fn send_frames(&self, output: &Output, time: std::time::Duration) {
        if self.space.output_geometry(output).is_none() {
            return;
        }
        if !self.desktop_visible() {
            #[cfg(feature = "native-session")]
            if output == &self.output {
                if let Some(surface) = self.lock_surface() {
                    smithay::desktop::utils::send_frames_surface_tree(
                        surface,
                        output,
                        time,
                        None,
                        |_, _| Some(output.clone()),
                    );
                }
            }
            return;
        }
        for window in self.space.elements() {
            let Some(geometry) = self.space.element_geometry(window) else {
                continue;
            };
            let mut bbox = window.bbox_with_popups();
            bbox.loc += geometry.loc - window.geometry().loc;
            let owner = crate::output_geometry::primary_for_rect(
                bbox,
                self.space.outputs().filter_map(|candidate| {
                    self.space
                        .output_geometry(candidate)
                        .map(|region| (candidate, region))
                }),
            );
            if owner == Some(output) {
                window.send_frame(output, time, None, |_, _| Some(output.clone()));
            }
        }
        let map = layer_map_for_output(output);
        for layer in map.layers() {
            layer.send_frame(output, time, None, |_, _| Some(output.clone()));
        }
    }

    fn map_toplevel(&mut self, surface: ToplevelSurface) {
        let offset = 24 + (self.cascade % 8) as i32 * 24;
        self.cascade = self.cascade.wrapping_add(1);
        if let Some(p) = self.placements.iter_mut().find(|p| p.surface == surface) {
            if p.normal.is_none() {
                p.normal = Some((offset, offset).into());
            }
        }
        let window = Window::new_wayland_window(surface);
        window.on_commit();
        self.space
            .map_element(window.clone(), (offset, offset), true);
        self.windows.push(window.clone());
        if let Some(next) = self.next_task_id.checked_add(1) {
            self.task_ids.push((window.clone(), self.next_task_id));
            self.next_task_id = next;
        }
        self.reflow();
        self.focus(Some(window.clone()), SERIAL_COUNTER.next_serial());
        if self.placement(&window).is_none() && self.window_backdrop_blur(&window) == 0 {
            let duration = self.motion.opening_duration();
            self.opening_fades
                .start(window, std::time::Instant::now(), duration);
        }
    }

    fn unmap(&mut self, window: &Window) {
        self.cancel_floating_grab(window);
        self.scene_dirty = true;
        self.opening_fades.cancel(window);
        if let Some(id) = self
            .task_ids
            .iter()
            .find(|(candidate, _)| candidate == window)
            .map(|(_, id)| *id)
        {
            for remembered in &mut self.remembered_focus {
                if *remembered == Some(id) {
                    *remembered = None;
                }
            }
        }
        self.task_ids.retain(|(candidate, _)| candidate != window);
        if let Some(surface) = window.toplevel() {
            self.placements.retain(|p| &p.surface != surface);
        }
        for hidden in &mut self.parked {
            hidden.retain(|(candidate, _)| candidate != window);
        }
        let had_focus = self.focused.as_ref() == Some(window);
        self.space.unmap_elem(window);
        self.windows.retain(|candidate| candidate != window);
        self.reflow();
        if had_focus {
            let next = self.space.elements().next_back().cloned();
            self.focus(next, SERIAL_COUNTER.next_serial());
        }
    }
}

#[derive(Default)]
pub struct ClientState {
    compositor: CompositorClientState,
}
impl ClientData for ClientState {
    fn initialized(&self, _: ClientId) {}
    fn disconnected(&self, _: ClientId, _: DisconnectReason) {}
}

impl CompositorHandler for Atelier {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor
    }
    fn destroyed(&mut self, surface: &WlSurface) {
        #[cfg(feature = "native-session")]
        self.lock_root_destroyed(surface);
        #[cfg(not(feature = "native-session"))]
        let _ = surface;
    }
    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client
            .get_data::<ClientState>()
            .expect("Atelier client data")
            .compositor
    }
    fn commit(&mut self, surface: &WlSurface) {
        self.scene_dirty = true;
        on_commit_buffer_handler::<Self>(surface);
        #[cfg(feature = "native-session")]
        self.lock_root_committed(surface);
        self.popups.commit(surface);
        if !is_sync_subsurface(surface) {
            let mut root = surface.clone();
            while let Some(parent) = get_parent(&root) {
                root = parent;
            }
            let layer = {
                layer_map_for_output(&self.output)
                    .layer_for_surface(&root, WindowSurfaceType::TOPLEVEL)
                    .cloned()
            };
            if let Some(layer) = layer {
                let changed = layer_map_for_output(&self.output).arrange();
                layer.layer_surface().send_pending_configure();
                if changed {
                    self.reflow();
                }
                return;
            }
            let mapped = with_states(&root, |states| {
                states
                    .data_map
                    .get::<RendererSurfaceStateUserData>()
                    .is_some_and(|state| state.lock().unwrap().buffer().is_some())
            });
            let existing = self.window_for_surface(&root);
            if let Some(window) = existing {
                if mapped {
                    window.on_commit();
                    if surface == &root {
                        self.apply_resize_anchor(&window);
                    }
                    // Hints are double-buffered; only committed changes in an
                    // active normal grid window require another layout pass.
                    if self.grid_hints.iter().any(|(candidate, old)| {
                        candidate == &window && *old != Self::size_limits(&window)
                    }) {
                        self.reflow();
                    }
                } else if let Some(toplevel) = window.toplevel().cloned() {
                    self.unmap(&window);
                    self.pending.push(toplevel);
                }
            } else if let Some(index) = self.pending.iter().position(|s| s.wl_surface() == &root) {
                if !self.pending[index].is_initial_configure_sent() {
                    self.pending[index].send_configure();
                } else if mapped {
                    let surface = self.pending.swap_remove(index);
                    self.map_toplevel(surface);
                }
            }
        }
    }
}
impl BufferHandler for Atelier {
    fn buffer_destroyed(&mut self, _: &WlBuffer) {}
}
impl ShmHandler for Atelier {
    fn shm_state(&self) -> &ShmState {
        &self.shm
    }
}
impl OutputHandler for Atelier {}
impl SeatHandler for Atelier {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;
    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seats
    }
    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        use smithay::{
            reexports::wayland_server::Resource,
            wayland::selection::data_device::set_data_device_focus,
        };
        let client = if self.desktop_input_ready() {
            focused.and_then(|surface| surface.client())
        } else {
            None
        };
        set_data_device_focus(&self.display, seat, client);
    }
    fn cursor_image(&mut self, _: &Seat<Self>, status: CursorImageStatus) {
        // Smithay validates client focus, serial and surface role before this callback.
        // Even an unchanged surface may have a new hotspot.
        if !self.desktop_input_ready() {
            return;
        }
        self.cursor_status = status;
        self.scene_dirty = true;
    }
}
impl SelectionHandler for Atelier {
    type SelectionUserData = ();
}
impl DataDeviceHandler for Atelier {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device
    }
}
impl ClientDndGrabHandler for Atelier {}
impl ServerDndGrabHandler for Atelier {
    fn send(&mut self, _: String, _: OwnedFd, _: Seat<Self>) {}
}

impl XdgShellHandler for Atelier {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.shell
    }
    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        self.pending.push(surface);
    }
    fn app_id_changed(&mut self, _: ToplevelSurface) {
        self.scene_dirty = true;
    }
    fn new_popup(&mut self, surface: PopupSurface, positioner: PositionerState) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
        });
        if self
            .popups
            .track_popup(PopupKind::Xdg(surface.clone()))
            .is_ok()
        {
            if let Err(error) = surface.send_configure() {
                tracing::debug!(?error, "popup configure rejected");
            }
        }
    }
    fn grab(&mut self, surface: PopupSurface, _: WlSeat, _: Serial) {
        // Explicit popup grabs need serial/seat/focus validation. Refuse rather than grant an unchecked grab.
        surface.send_popup_done();
    }
    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
        });
        surface.send_repositioned(token);
    }
    fn move_request(&mut self, surface: ToplevelSurface, seat: WlSeat, serial: Serial) {
        self.begin_floating_grab(surface, seat, serial, None);
    }
    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        seat: WlSeat,
        serial: Serial,
        edges: smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::ResizeEdge,
    ) {
        self.begin_floating_grab(surface, seat, serial, Some(edges));
    }
    fn fullscreen_request(&mut self, surface: ToplevelSurface, _: Option<WlOutput>) {
        self.set_placement(surface, true, true);
    }
    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        self.set_placement(surface, true, false);
    }
    fn maximize_request(&mut self, surface: ToplevelSurface) {
        self.set_placement(surface, false, true);
    }
    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        self.set_placement(surface, false, false);
    }
    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.placements.retain(|p| p.surface != surface);
        self.pending.retain(|candidate| candidate != &surface);
        let removed = self.window_for_surface(surface.wl_surface());
        if let Some(window) = removed {
            self.unmap(&window);
        }
    }
}

impl WlrLayerShellHandler for Atelier {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.layer_shell
    }

    fn new_layer_surface(
        &mut self,
        surface: LayerSurface,
        _: Option<WlOutput>,
        _: Layer,
        namespace: String,
    ) {
        // There is exactly one output in this milestone. LayerMap handles anchors,
        // margins and exclusive zones; initial configure is sent on first commit.
        let layer = DesktopLayer::new(surface.clone(), namespace);
        let result = layer_map_for_output(&self.output).map_layer(&layer);
        if let Err(error) = result {
            tracing::warn!(?error, "could not map layer surface");
            surface.send_close();
        } else {
            self.scene_dirty = true;
            self.reflow();
        }
    }

    fn new_popup(&mut self, _: LayerSurface, popup: PopupSurface) {
        // The xdg-shell handler tracks popups; layer-shell assigns their parent.
        // Tracking again is unnecessary and may reject a duplicate registration.
        let _ = popup;
    }

    fn layer_destroyed(&mut self, surface: LayerSurface) {
        let mapped = {
            layer_map_for_output(&self.output)
                .layer_for_surface(surface.wl_surface(), WindowSurfaceType::TOPLEVEL)
                .cloned()
        };
        if let Some(layer) = mapped {
            layer_map_for_output(&self.output).unmap_layer(&layer);
        }
        self.scene_dirty = true;
        self.reflow();
        if self.focused_layer.as_ref() == Some(surface.wl_surface()) {
            let next = self.space.elements().next_back().cloned();
            self.focus(next, SERIAL_COUNTER.next_serial());
        }
    }
}

delegate_layer_shell!(Atelier);
delegate_compositor!(Atelier);
delegate_xdg_shell!(Atelier);
delegate_shm!(Atelier);
delegate_seat!(Atelier);
#[cfg(feature = "native-session")]
impl smithay::wayland::tablet_manager::TabletSeatHandler for Atelier {}
#[cfg(feature = "native-session")]
smithay::delegate_cursor_shape!(Atelier);
// Keep the ordinary data-device delegates, but guard state-changing
// clipboard and drag requests at dispatch rather than after Smithay applies them.
use smithay::reexports::wayland_server::{
    protocol::{
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::WlDataDeviceManager,
        wl_data_source::{self, WlDataSource},
    },
    DataInit, Dispatch,
};
use smithay::wayland::selection::data_device::{DataDeviceUserData, DataSourceUserData};
smithay::reexports::wayland_server::delegate_global_dispatch!(Atelier: [WlDataDeviceManager: ()] => DataDeviceState);
smithay::reexports::wayland_server::delegate_dispatch!(Atelier: [WlDataDeviceManager: ()] => DataDeviceState);
impl Dispatch<WlDataSource, DataSourceUserData> for Atelier {
    fn request(
        state: &mut Self,
        client: &Client,
        resource: &WlDataSource,
        request: wl_data_source::Request,
        data: &DataSourceUserData,
        dh: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        <DataDeviceState as Dispatch<WlDataSource, DataSourceUserData, Self>>::request(
            state, client, resource, request, data, dh, init,
        );
    }
    fn destroyed(
        state: &mut Self,
        client: ClientId,
        resource: &WlDataSource,
        data: &DataSourceUserData,
    ) {
        <DataDeviceState as Dispatch<WlDataSource, DataSourceUserData, Self>>::destroyed(
            state, client, resource, data,
        );
        // Only the current source may clear selection. Destroying an earlier
        // cancelled source must not erase a replacement from another client.
        if state.clipboard_source.as_ref() == Some(resource) {
            state.clipboard_source = None;
            smithay::wayland::selection::data_device::clear_data_device_selection(
                &state.display,
                &state.seat,
            );
        }
    }
}
impl Dispatch<WlDataDevice, DataDeviceUserData> for Atelier {
    fn request(
        state: &mut Self,
        client: &Client,
        resource: &WlDataDevice,
        request: wl_data_device::Request,
        data: &DataDeviceUserData,
        dh: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if !state.desktop_input_ready()
            && matches!(
                &request,
                wl_data_device::Request::StartDrag { .. }
                    | wl_data_device::Request::SetSelection { .. }
            )
        {
            return;
        }
        // Smithay 0.7 checks the implicit grab serial, but does not match the
        // request's origin to the grab's starting surface in this path.
        // Atelier has only a pointer seat today; touch drag must get its own
        // equivalent validation when touch input is introduced.
        // DnD clears ordinary pointer focus; require it here so the original
        // serial cannot replace a drag already in progress.
        if let wl_data_device::Request::StartDrag { origin, serial, .. } = &request {
            let valid = state.seat.get_pointer().is_some_and(|pointer| {
                pointer.has_grab(Serial::from(*serial))
                    && pointer.current_focus().as_ref() == Some(origin)
                    && pointer
                        .grab_start_data()
                        .and_then(|data| data.focus)
                        .is_some_and(|(surface, _)| surface == *origin)
            });
            if !valid {
                return;
            }
        }
        if let wl_data_device::Request::SetSelection { source, serial } = &request {
            use smithay::reexports::wayland_server::Resource;
            // Mirror Smithay's focused-client admission on our single seat.
            if !state
                .seat
                .get_keyboard()
                .is_some_and(|keyboard| keyboard.client_of_object_has_focus(&resource.id()))
            {
                return;
            }
            // Ignore requests older than the accepted selection, and serials
            // that were never issued and would block later requests.
            // Serial comparison handles wraparound.
            let serial = Serial::from(*serial);
            if !SERIAL_COUNTER.next_serial().is_no_older_than(&serial)
                || state
                    .selection_serial
                    .is_some_and(|last| !serial.is_no_older_than(&last))
            {
                return;
            }
            state.selection_serial = Some(serial);
            state.clipboard_source = source.clone();
        }
        <DataDeviceState as Dispatch<WlDataDevice, DataDeviceUserData, Self>>::request(
            state, client, resource, request, data, dh, init,
        );
    }
    fn destroyed(
        state: &mut Self,
        client: ClientId,
        resource: &WlDataDevice,
        data: &DataDeviceUserData,
    ) {
        <DataDeviceState as Dispatch<WlDataDevice, DataDeviceUserData, Self>>::destroyed(
            state, client, resource, data,
        );
    }
}
delegate_output!(Atelier);
