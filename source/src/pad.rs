//! Gamepads. Every pad that is plugged in drives the same player: the left stick or the d-pad moves, the right
//! stick turns and tilts the camera, the lower and left face buttons and the right trigger are the first action,
//! the right face button and the bumpers the second, Start starts again. The upper face button, a press of the right
//! stick and the left trigger are a game's three skills.

use gilrs::{Axis, Button, EventType, Gilrs};

/// What the pads ask for this frame.
#[derive(Clone, Copy, Default)]
pub struct PadState {
    /// Right and down as seen on screen, each -1..1, with the stick's slack taken out.
    pub mv: [f32; 2],
    /// Camera: turn (right is positive) and tilt (up on the stick looks more from above), each -1..1.
    pub spin: f32,
    pub tilt: f32,
    /// Pressed since the last frame.
    pub primary: bool,
    pub secondary: bool,
    pub restart: bool,
    pub skills: [bool; 3],
    /// For menus: the d-pad or the left stick was pushed that way since the last frame.
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
}

pub struct Pads {
    /// `None` where the system has no way to read pads; then every state is empty.
    gilrs: Option<Gilrs>,
    /// Which way the left stick was pushed last frame: -1 up, 1 down, 0 neither.
    pushed: i32,
    /// The same sideways: -1 left, 1 right.
    aside: i32,
}

/// A stick is never quite at rest: this much of its travel counts as none.
const SLACK: f32 = 0.2;

fn eased(v: f32) -> f32 {
    if v.abs() < SLACK { 0.0 } else { v.signum() * (v.abs() - SLACK) / (1.0 - SLACK) }
}

impl Pads {
    pub fn new() -> Pads {
        Pads { gilrs: Gilrs::new().ok(), pushed: 0, aside: 0 }
    }

    pub fn poll(&mut self) -> PadState {
        let mut s = PadState::default();
        let Some(gilrs) = &mut self.gilrs else { return s };
        while let Some(event) = gilrs.next_event() {
            if let EventType::ButtonPressed(button, _) = event.event {
                match button {
                    Button::South | Button::West | Button::RightTrigger2 => s.primary = true,
                    Button::East | Button::RightTrigger | Button::LeftTrigger => s.secondary = true,
                    Button::Start => s.restart = true,
                    Button::North => s.skills[0] = true,
                    Button::RightThumb => s.skills[1] = true,
                    Button::LeftTrigger2 => s.skills[2] = true,
                    Button::DPadUp => s.up = true,
                    Button::DPadDown => s.down = true,
                    _ => {}
                }
            }
        }
        for (_, pad) in gilrs.gamepads() {
            let held = |b: Button| pad.is_pressed(b) as i32 as f32;
            s.mv[0] += eased(pad.value(Axis::LeftStickX)) + held(Button::DPadRight) - held(Button::DPadLeft);
            s.mv[1] += -eased(pad.value(Axis::LeftStickY)) + held(Button::DPadDown) - held(Button::DPadUp);
            s.spin += eased(pad.value(Axis::RightStickX));
            s.tilt += eased(pad.value(Axis::RightStickY));
        }
        s.mv = [s.mv[0].clamp(-1.0, 1.0), s.mv[1].clamp(-1.0, 1.0)];
        let aside = if s.mv[0] < -0.6 { -1 } else if s.mv[0] > 0.6 { 1 } else if s.mv[0].abs() < 0.3 { 0 } else { self.aside };
        if aside != self.aside {
            s.left = aside == -1;
            s.right = aside == 1;
            self.aside = aside;
        }
        let pushed = if s.mv[1] < -0.6 { -1 } else if s.mv[1] > 0.6 { 1 } else if s.mv[1].abs() < 0.3 { 0 } else { self.pushed };
        if pushed != self.pushed {
            s.up |= pushed == -1;
            s.down |= pushed == 1;
            self.pushed = pushed;
        }
        s.spin = s.spin.clamp(-1.0, 1.0);
        s.tilt = s.tilt.clamp(-1.0, 1.0);
        s
    }
}

impl Default for Pads {
    fn default() -> Self {
        Pads::new()
    }
}
