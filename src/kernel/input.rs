//! Touch gesture recognizer (CST9217) with continuous 60 Hz 2D drag/velocity tracking
//! (for Apple Watch honeycomb panning) + tap/swipe/hardware button events.

use waveshare_175c_hal::types::{ButtonState, TouchState};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputEvent {
    #[default]
    None,
    Tap {
        x: i16,
        y: i16,
    },
    SwipeLeft,
    SwipeRight,
    SwipeUp,
    SwipeDown,
    BootPressed,
    PwrPressed,
}

/// Live frame-by-frame touch state including continuous drag delta and flick release velocity.
#[derive(Clone, Copy, Debug, Default)]
pub struct TouchFrame {
    pub event: InputEvent,
    pub is_down: bool,
    pub x: i16,
    pub y: i16,
    /// Per-frame continuous finger drag delta (pixels) while held.
    pub drag_dx: f32,
    pub drag_dy: f32,
    /// True on the exact frame the finger lifts after a drag.
    pub just_released_drag: bool,
    /// Smoothed flick velocity (px/frame) when finger lifts.
    pub flick_vx: f32,
    pub flick_vy: f32,
}

pub struct InputManager {
    touch_down: bool,
    active_touch_id: u8,
    suppress_until_lift: bool,
    was_dragged: bool,
    start_x: i16,
    start_y: i16,
    last_x: i16,
    last_y: i16,
    smooth_vx: f32,
    smooth_vy: f32,
}

impl InputManager {
    pub const fn new() -> Self {
        Self {
            touch_down: false,
            active_touch_id: 0,
            suppress_until_lift: false,
            was_dragged: false,
            start_x: 0,
            start_y: 0,
            last_x: 0,
            last_y: 0,
            smooth_vx: 0.0,
            smooth_vy: 0.0,
        }
    }

    /// Cancel any in-progress touch gesture (e.g. upon screen navigation) and suppress
    /// further touch events until all fingers are lifted so stale taps cannot replay.
    pub fn cancel_active_gesture(&mut self) {
        if self.touch_down {
            self.suppress_until_lift = true;
        }
        self.touch_down = false;
        self.was_dragged = false;
        self.smooth_vx = 0.0;
        self.smooth_vy = 0.0;
    }

    pub fn poll(&mut self, touch: TouchState, buttons: ButtonState) -> TouchFrame {
        let mut frame = TouchFrame::default();
        let primary = touch.primary();

        // Hardware button transitions cancel any in-flight touch gesture first so a finger
        // lifting on the next frame cannot emit a stale Tap on the newly opened screen!
        if buttons.boot_just_pressed {
            if primary.is_some() {
                self.suppress_until_lift = true;
            }
            self.touch_down = false;
            self.was_dragged = false;
            self.smooth_vx = 0.0;
            self.smooth_vy = 0.0;
            frame.event = InputEvent::BootPressed;
            return frame;
        }
        if buttons.pwr_just_pressed {
            if primary.is_some() {
                self.suppress_until_lift = true;
            }
            self.touch_down = false;
            self.was_dragged = false;
            self.smooth_vx = 0.0;
            self.smooth_vy = 0.0;
            frame.event = InputEvent::PwrPressed;
            return frame;
        }

        if let Some(pt) = primary {
            if self.suppress_until_lift {
                return frame;
            }
            let tx = pt.x as i16;
            let ty = pt.y as i16;
            frame.is_down = true;
            frame.x = tx;
            frame.y = ty;

            if !self.touch_down {
                self.touch_down = true;
                self.active_touch_id = pt.id;
                self.was_dragged = false;
                self.start_x = tx;
                self.start_y = ty;
                self.last_x = tx;
                self.last_y = ty;
                self.smooth_vx = 0.0;
                self.smooth_vy = 0.0;
            } else if pt.id != self.active_touch_id {
                // Primary pointer changed to a different finger: re-anchor cleanly without jump!
                self.active_touch_id = pt.id;
                self.last_x = tx;
                self.last_y = ty;
                self.smooth_vx = 0.0;
                self.smooth_vy = 0.0;
            } else {
                let dx = (tx - self.last_x) as f32;
                let dy = (ty - self.last_y) as f32;
                frame.drag_dx = dx;
                frame.drag_dy = dy;
                self.smooth_vx = self.smooth_vx * 0.55 + dx * 0.45;
                self.smooth_vy = self.smooth_vy * 0.55 + dy * 0.45;

                if (tx - self.start_x).abs() > 14 || (ty - self.start_y).abs() > 14 {
                    self.was_dragged = true;
                }
                self.last_x = tx;
                self.last_y = ty;
            }
            frame
        } else {
            self.suppress_until_lift = false;
            if self.touch_down {
                self.touch_down = false;
                let dx = self.last_x - self.start_x;
                let dy = self.last_y - self.start_y;
                let adx = dx.abs();
                let ady = dy.abs();

                if self.was_dragged {
                    frame.just_released_drag = true;
                    frame.flick_vx = self.smooth_vx.clamp(-36.0, 36.0);
                    frame.flick_vy = self.smooth_vy.clamp(-36.0, 36.0);
                }

                if adx > 48 && adx > ady {
                    frame.event = if dx < 0 {
                        InputEvent::SwipeLeft
                    } else {
                        InputEvent::SwipeRight
                    };
                } else if ady > 48 && ady >= adx {
                    frame.event = if dy < 0 {
                        InputEvent::SwipeUp
                    } else {
                        InputEvent::SwipeDown
                    };
                } else if !self.was_dragged && adx < 24 && ady < 24 {
                    frame.event = InputEvent::Tap {
                        x: self.start_x,
                        y: self.start_y,
                    };
                }
            }
            frame
        }
    }
}

impl Default for InputManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use waveshare_175c_hal::types::TouchPoint;

    #[test]
    fn boot_press_cancels_active_touch_and_prevents_stale_tap() {
        let mut mgr = InputManager::new();
        let down = TouchState {
            count: 1,
            points: [
                TouchPoint {
                    active: true,
                    id: 1,
                    x: 200,
                    y: 200,
                },
                TouchPoint::default(),
            ],
        };
        let _ = mgr.poll(down, ButtonState::default());

        // Press BOOT while finger is still down
        let boot = ButtonState {
            boot_pressed: true,
            boot_just_pressed: true,
            ..Default::default()
        };
        let f_boot = mgr.poll(down, boot);
        assert_eq!(f_boot.event, InputEvent::BootPressed);

        // Next frame: finger lifts on new screen -> MUST NOT emit stale Tap!
        let f_lift = mgr.poll(TouchState::default(), ButtonState::default());
        assert_eq!(f_lift.event, InputEvent::None);
    }
}
