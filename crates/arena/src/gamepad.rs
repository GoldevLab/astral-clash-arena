//! Gamepad / Controller input polling with deadzones and per-frame edge detection.
//! Uses `navigator.getGamepads()` via `web-sys` on `wasm32` and `gilrs` on native.

use crate::fighter::Input;

#[derive(Clone, Copy, Debug, Default)]
pub struct PadState {
    pub connected: bool,
    pub buttons: [bool; 17],
    pub axis_x: f32,
    pub axis_y: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PadActions {
    pub connected: bool,
    pub newly_connected: bool,
    pub input: Input,
    pub confirm: bool,
    pub cancel: bool,
    pub pause: bool,
    pub nav_left: bool,
    pub nav_right: bool,
}

#[derive(Default)]
pub struct GamepadManager {
    prev: [PadState; 2],
}

impl GamepadManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Polls slots `0..2` and translates analog/button transitions into gameplay + menu edges.
    pub fn poll(&mut self) -> [PadActions; 2] {
        let raw = read_raw_pads();
        let mut out = [PadActions::default(); 2];
        for i in 0..2 {
            out[i] = step_pad(&mut self.prev[i], raw[i]);
        }
        out
    }
}

pub fn step_pad(prev: &mut PadState, cur: PadState) -> PadActions {
    if !cur.connected {
        *prev = PadState::default();
        return PadActions::default();
    }

    let edge = |idx: usize| -> bool { cur.buttons[idx] && !prev.buttons[idx] };
    let held = |idx: usize| -> bool { cur.buttons[idx] };

    let deadzone = |v: f32| -> f32 {
        if v.abs() < 0.22 {
            0.0
        } else {
            ((v.abs() - 0.22) / 0.78).clamp(0.0, 1.0) * v.signum()
        }
    };
    let ax = deadzone(cur.axis_x);
    let ay = deadzone(cur.axis_y);
    let prev_ax = deadzone(prev.axis_x);
    let prev_ay = deadzone(prev.axis_y);

    // D-Pad left/right (14/15) or analog stick X
    let dpad_x = (held(15) as i8 - held(14) as i8) as f32;
    let move_x = if dpad_x != 0.0 { dpad_x } else { ax };

    // Up / Down / Fast-Fall / Drop
    let up = ay < -0.52 || held(12);
    let down = ay > 0.52 || held(13);

    // Standard gamepad layout: 0=A/Cross, 1=B/Circle, 2=X/Square, 3=Y/Triangle
    // Triggers/Bumpers: 4=LB, 5=RB, 6=LT, 7=RT, 8=Select, 9=Start
    let stick_jump_edge = ay < -0.62 && prev_ay >= -0.62;
    // B attacks, X is the special, Y grabs; A / D-Pad up / stick up jump.
    let attack = edge(1);
    let attack_held = held(1);
    let special = edge(2);
    let grab = edge(3);
    let jump = (edge(0) || edge(12) || stick_jump_edge) && !attack;
    let dodge = edge(4) || edge(5) || edge(6) || edge(7);
    let shield = held(4) || held(5) || held(6) || held(7);

    let confirm = edge(0) || edge(9);
    let cancel = edge(1) || edge(8);
    let pause = edge(9);
    let nav_left = edge(14) || (ax < -0.58 && prev_ax >= -0.58);
    let nav_right = edge(15) || (ax > 0.58 && prev_ax <= 0.58);
    // R3 click: slide on the ground / dive with stick down in the air.
    let slide = edge(11);
    let sprint = held(10);
    let jump_held = held(0) || held(12) || ay < -0.62;

    let newly_connected = !prev.connected;
    *prev = cur;

    PadActions {
        connected: true,
        newly_connected,
        input: Input {
            move_x,
            up,
            jump,
            jump_held,
            down,
            attack,
            attack_held,
            dodge,
            shield,
            grab,
            special,
            // L3 (left stick click) sprints, same idea as keyboard Shift.
            sprint,
            slide,
        },
        confirm,
        cancel,
        pause,
        nav_left,
        nav_right,
    }
}

#[cfg(target_arch = "wasm32")]
fn read_raw_pads() -> [PadState; 2] {
    use wasm_bindgen::JsCast;
    let mut out = [PadState::default(); 2];
    let Some(win) = web_sys::window() else {
        return out;
    };
    let Ok(list) = win.navigator().get_gamepads() else {
        return out;
    };
    let mut slot = 0usize;
    for i in 0..list.length() {
        if slot >= 2 {
            break;
        }
        let val = list.get(i);
        if val.is_null() || val.is_undefined() {
            continue;
        }
        let Ok(pad) = val.dyn_into::<web_sys::Gamepad>() else {
            continue;
        };
        if !pad.connected() {
            continue;
        }
        let axes = pad.axes();
        let btns = pad.buttons();
        let mut st = PadState {
            connected: true,
            axis_x: axes.get(0).as_f64().unwrap_or(0.0) as f32,
            axis_y: axes.get(1).as_f64().unwrap_or(0.0) as f32,
            buttons: [false; 17],
        };
        let n = (btns.length() as usize).min(17);
        for (b, slot_pressed) in st.buttons.iter_mut().enumerate().take(n) {
            if let Ok(btn) = btns.get(b as u32).dyn_into::<web_sys::GamepadButton>() {
                *slot_pressed = btn.pressed() || btn.value() > 0.5;
            }
        }
        out[slot] = st;
        slot += 1;
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn read_raw_pads() -> [PadState; 2] {
    use std::sync::Mutex;

    use gilrs::{Axis, Button, Gilrs};

    // One gilrs context for the process. `poll` is called once per frame from
    // the main thread; the mutex only guards against accidental re-entry.
    static GILRS: Mutex<Option<Gilrs>> = Mutex::new(None);

    let mut guard = match GILRS.lock() {
        Ok(g) => g,
        Err(_) => return [PadState::default(); 2],
    };
    if guard.is_none() {
        *guard = Gilrs::new().ok();
    }
    let Some(gilrs) = guard.as_mut() else {
        return [PadState::default(); 2];
    };

    // Drain so button/axis state is current before we sample.
    while gilrs.next_event().is_some() {}

    let mut out = [PadState::default(); 2];
    let mut slot = 0usize;
    for (_id, gamepad) in gilrs.gamepads() {
        if slot >= 2 || !gamepad.is_connected() {
            continue;
        }
        let axis = |ax: Axis| gamepad.axis_data(ax).map(|d| d.value()).unwrap_or(0.0);
        let pressed = |btn: Button| gamepad.is_pressed(btn);
        let mut st = PadState {
            connected: true,
            axis_x: axis(Axis::LeftStickX),
            // gilrs Y is up-positive; arena expects browser-style down-positive.
            axis_y: -axis(Axis::LeftStickY),
            buttons: [false; 17],
        };
        // Map to the same indices as the Web Gamepad API layout used above.
        st.buttons[0] = pressed(Button::South);
        st.buttons[1] = pressed(Button::East);
        st.buttons[2] = pressed(Button::West);
        st.buttons[3] = pressed(Button::North);
        st.buttons[4] = pressed(Button::LeftTrigger);
        st.buttons[5] = pressed(Button::RightTrigger);
        st.buttons[6] = pressed(Button::LeftTrigger2);
        st.buttons[7] = pressed(Button::RightTrigger2);
        st.buttons[8] = pressed(Button::Select);
        st.buttons[9] = pressed(Button::Start);
        st.buttons[10] = pressed(Button::LeftThumb);
        st.buttons[11] = pressed(Button::RightThumb);
        st.buttons[12] = pressed(Button::DPadUp);
        st.buttons[13] = pressed(Button::DPadDown);
        st.buttons[14] = pressed(Button::DPadLeft);
        st.buttons[15] = pressed(Button::DPadRight);
        out[slot] = st;
        slot += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadzone_and_edge_detection_work_cleanly() {
        let mut prev = PadState::default();

        // First connected frame with tiny stick drift -> ignored by deadzone, newly_connected true
        let mut cur = PadState {
            connected: true,
            axis_x: 0.12,
            axis_y: -0.05,
            buttons: [false; 17],
        };
        let a0 = step_pad(&mut prev, cur);
        assert!(a0.newly_connected);
        assert_eq!(a0.input.move_x, 0.0);

        // Press B (btn 1) and push stick right
        cur.buttons[1] = true;
        cur.axis_x = 0.9;
        let a1 = step_pad(&mut prev, cur);
        assert!(!a1.newly_connected);
        assert!(a1.input.attack);
        assert!(a1.input.move_x > 0.8);
        assert!(a1.nav_right);

        // Hold B next frame -> edge trigger must not repeat attack!
        let a2 = step_pad(&mut prev, cur);
        assert!(!a2.input.attack);
        assert!(!a2.nav_right);
        assert!(a2.input.move_x > 0.8);

        // X is the special and Y the grab; neither attacks.
        cur.buttons = [false; 17];
        cur.buttons[2] = true;
        let a3 = step_pad(&mut prev, cur);
        assert!(a3.input.special && !a3.input.attack && !a3.input.grab);
        cur.buttons[2] = false;
        cur.buttons[3] = true;
        let a4 = step_pad(&mut prev, cur);
        assert!(a4.input.grab && !a4.input.jump);
    }
}
