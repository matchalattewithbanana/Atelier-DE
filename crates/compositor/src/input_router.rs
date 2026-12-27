//! Common input routing for nested and native backends.
use crate::state::Atelier;
use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Device, Event, InputBackend,
        InputEvent, KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent,
        PointerMotionEvent,
    },
    input::{
        keyboard::FilterResult,
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    utils::SERIAL_COUNTER,
};
use std::collections::HashSet;

fn forward_key(
    state: &mut Atelier,
    code: smithay::input::keyboard::Keycode,
    key_state: KeyState,
    time: u32,
    desktop: bool,
    blocked: bool,
    intercepted: &mut HashSet<smithay::input::keyboard::Keycode>,
) {
    let serial = SERIAL_COUNTER.next_serial();
    let pressed = key_state == KeyState::Pressed;
    if let Some(keyboard) = state.seat.get_keyboard() {
        if !desktop {
            // No shortcuts in the lock domain. When quarantined the
            // seat has no focus; update its physical/XKB state anyway.
            intercepted.clear();
            if blocked {
                keyboard.set_focus(state, None, serial);
            }
            keyboard.input(state, code, key_state, serial, time, |_, _, _| {
                FilterResult::<()>::Forward
            });
            return;
        }
        let grabbed = keyboard.is_grabbed();
        let action = keyboard.input(state, code, key_state, serial, time, |_, modifiers, key| {
            if !pressed && intercepted.remove(&code) {
                return FilterResult::Intercept(None);
            }
            if pressed && intercepted.contains(&code) {
                return FilterResult::Intercept(None);
            }
            if !pressed || grabbed || !modifiers.alt || modifiers.ctrl || modifiers.logo {
                return FilterResult::Forward;
            }
            let Some(sym) = key.raw_syms().first().map(|sym| sym.raw()) else {
                return FilterResult::Forward;
            };
            use smithay::input::keyboard::keysyms::*;
            let target = match sym {
                KEY_1 => 0,
                KEY_2 => 1,
                KEY_3 => 2,
                KEY_4 => 3,
                _ => return FilterResult::Forward,
            };
            intercepted.insert(code);
            FilterResult::Intercept(Some((target, modifiers.shift)))
        });
        if let Some(Some((target, move_focused))) = action {
            state.select_workspace(target, move_focused, serial);
            if let Some(pointer) = state.seat.get_pointer() {
                let focus = state.input_pointer_focus();
                let location = state.pointer_position;
                pointer.motion(
                    state,
                    focus,
                    &MotionEvent {
                        location,
                        serial,
                        time: time,
                    },
                );
                pointer.frame(state);
            }
        }
    }
}

fn forward_button(
    state: &mut Atelier,
    button: u32,
    button_state: ButtonState,
    time: u32,
    desktop: bool,
    blocked: bool,
) {
    let serial = SERIAL_COUNTER.next_serial();
    let pressed = button_state == ButtonState::Pressed;
    if let Some(pointer) = state.seat.get_pointer() {
        if desktop && pressed && !pointer.is_grabbed() {
            state.focus_pointer(serial);
        }
        if blocked {
            let location = state.pointer_position;
            let motion = MotionEvent {
                location,
                serial,
                time: time,
            };
            pointer.motion(state, None, &motion);
            if pointer.is_grabbed() {
                pointer.unset_grab(state, serial, time);
            }
            pointer.motion(state, None, &motion);
        }
        pointer.button(
            state,
            &ButtonEvent {
                button,
                state: button_state,
                serial,
                time: time,
            },
        );
        if blocked && pointer.is_grabbed() {
            pointer.unset_grab(state, serial, time);
        }
        pointer.frame(state);
    }
}

pub fn handle_input<B: InputBackend>(
    state: &mut Atelier,
    input: InputEvent<B>,
    intercepted: &mut HashSet<smithay::input::keyboard::Keycode>,
) {
    state.sync_input_boundary(0);
    let desktop = state.desktop_input_ready();
    let blocked = state.input_gate.waiting() || (!desktop && state.desktop_visible());
    let serial = SERIAL_COUNTER.next_serial();
    match input {
        InputEvent::DeviceRemoved { device } => {
            // Clear the removed device's controls using the pre-removal
            // focus domain. No new focus until all releases reach the seat.
            let (keys, buttons) = state.input_gate.remove_device(&device.id());
            for key in keys {
                forward_key(
                    state,
                    key,
                    KeyState::Released,
                    0,
                    desktop,
                    blocked,
                    intercepted,
                );
            }
            for button in buttons {
                forward_button(state, button, ButtonState::Released, 0, desktop, blocked);
            }
            state.sync_input_boundary(0);
        }
        InputEvent::Keyboard { event } => {
            let code = event.key_code();
            let value = event.state();
            let time = event.time_msec();
            if state
                .input_gate
                .key(&event.device().id(), code, value == KeyState::Pressed)
            {
                forward_key(state, code, value, time, desktop, blocked, intercepted);
            }
            state.sync_input_boundary(time);
        }
        InputEvent::PointerMotion { event } => {
            let desired = (
                state.pointer_position.x + event.delta_x(),
                state.pointer_position.y + event.delta_y(),
            )
                .into();
            let position = crate::output_geometry::project_pointer(
                desired,
                state
                    .space
                    .outputs()
                    .filter_map(|output| state.space.output_geometry(output)),
            );
            if let Some(location) = position {
                state.pointer_position = location;
                let focus = state.input_pointer_focus();
                if let Some(pointer) = state.seat.get_pointer() {
                    pointer.motion(
                        state,
                        focus,
                        &MotionEvent {
                            location,
                            serial,
                            time: event.time_msec(),
                        },
                    );
                    pointer.frame(state);
                }
            }
        }
        InputEvent::PointerMotionAbsolute { event } => {
            // Absolute devices remain explicitly bound to the primary output.
            if let Some(region) = state.space.output_geometry(&state.output) {
                let local = event.position_transformed(region.size);
                if let Some(location) = crate::output_geometry::absolute_pointer(local, region) {
                    state.pointer_position = location;
                    let focus = state.input_pointer_focus();
                    if let Some(pointer) = state.seat.get_pointer() {
                        pointer.motion(
                            state,
                            focus,
                            &MotionEvent {
                                location,
                                serial,
                                time: event.time_msec(),
                            },
                        );
                        pointer.frame(state);
                    }
                }
            }
        }
        InputEvent::PointerButton { event } => {
            let code = event.button_code();
            let value = event.state();
            let time = event.time_msec();
            if state
                .input_gate
                .button(&event.device().id(), code, value == ButtonState::Pressed)
            {
                forward_button(state, code, value, time, desktop, blocked);
            }
            state.sync_input_boundary(time);
        }
        InputEvent::PointerAxis { event } => {
            if blocked {
                return;
            }
            if let Some(pointer) = state.seat.get_pointer() {
                let source = event.source();
                let mut frame = AxisFrame::new(event.time_msec()).source(source);
                for axis in [Axis::Horizontal, Axis::Vertical] {
                    let steps = event.amount_v120(axis);
                    if let Some(steps) = steps {
                        frame = frame.v120(axis, steps.round() as i32);
                    }
                    let value = event
                        .amount(axis)
                        .or_else(|| steps.map(|steps| steps * 15.0 / 120.0))
                        .unwrap_or(0.0);
                    frame = frame.relative_direction(axis, event.relative_direction(axis));
                    if value != 0.0 {
                        frame = frame.value(axis, value);
                    } else if source == AxisSource::Finger {
                        frame = frame.stop(axis);
                    }
                }
                pointer.axis(state, frame);
                pointer.frame(state);
            }
        }
        _ => {}
    }
}
