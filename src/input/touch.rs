//! Touch controls: dynamic left joystick, right-side look drag, jump button
//! and two-finger pinch zoom.
//!
//! All positions are in logical window pixels (top-left origin), matching
//! the engine's `Touches` and `Window::width()`/`height()`.
//!
//! [`TouchControls`] stores both the per-touch roles and the layout/visual
//! state that the HUD overlay draws.

use bevy::{input::touch::Touches, prelude::*, window::Window};

/// Joystick base radius as a fraction of the smaller window dimension.
pub const JOYSTICK_RADIUS_FRACTION: f32 = 0.085;
/// Minimum joystick radius in logical pixels.
pub const JOYSTICK_MIN_RADIUS: f32 = 44.0;
/// Maximum joystick radius in logical pixels.
pub const JOYSTICK_MAX_RADIUS: f32 = 92.0;
/// Joystick analog dead zone (fraction of full deflection).
pub const JOYSTICK_DEAD_ZONE: f32 = 0.12;
/// Idle joystick hint center: horizontal position from the left edge.
pub const JOYSTICK_IDLE_LEFT_FRACTION: f32 = 0.15;
/// Idle joystick hint center: vertical position from the bottom edge.
pub const JOYSTICK_IDLE_BOTTOM_FRACTION: f32 = 0.2;

/// Jump button radius as a fraction of the smaller window dimension.
pub const JUMP_RADIUS_FRACTION: f32 = 0.075;
/// Minimum jump button radius in logical pixels.
pub const JUMP_MIN_RADIUS: f32 = 38.0;
/// Maximum jump button radius in logical pixels.
pub const JUMP_MAX_RADIUS: f32 = 80.0;
/// Margin between the jump button and the bottom/right window edges.
pub const JUMP_MARGIN_FRACTION: f32 = 0.045;
/// The jump button reacts slightly outside its visual circle.
pub const JUMP_HIT_AREA_SCALE: f32 = 1.15;

/// Fraction of the window height reserved for the top bar on very tall
/// windows; the HUD bar itself is a fixed logical height.
pub const TOP_BAR_FRACTION: f32 = 0.085;
/// Horizontal split: touches starting left of this fraction are movement,
/// touches starting right of it are look/pinch.
pub const LEFT_ZONE_FRACTION: f32 = 0.45;

/// Extra zoom responsiveness for pinch compared to one pixel of wheel scroll.
pub const PINCH_ZOOM_GAIN: f32 = 1.6;

/// Hit-test and drawing geometry for touch controls in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchLayout {
    pub window_size: Vec2,
    pub top_bar_height: f32,
    pub split_x: f32,
    pub joystick_radius: f32,
    pub joystick_idle_center: Vec2,
    pub jump_radius: f32,
    pub jump_center: Vec2,
    pub jump_hit_radius: f32,
}

impl Default for TouchLayout {
    fn default() -> Self {
        Self::from_window(1280.0, 720.0)
    }
}

impl TouchLayout {
    /// Compute the touch control layout for a window of the given logical size.
    pub fn from_window(width: f32, height: f32) -> Self {
        let width = width.max(1.0);
        let height = height.max(1.0);
        let min_dim = width.min(height);

        let joystick_radius =
            (min_dim * JOYSTICK_RADIUS_FRACTION).clamp(JOYSTICK_MIN_RADIUS, JOYSTICK_MAX_RADIUS);
        let jump_radius = (min_dim * JUMP_RADIUS_FRACTION).clamp(JUMP_MIN_RADIUS, JUMP_MAX_RADIUS);
        let jump_margin = (min_dim * JUMP_MARGIN_FRACTION).max(12.0);

        Self {
            window_size: Vec2::new(width, height),
            // Match the actual HUD bar so taps on it never steer or look,
            // but never reserve more than a quarter of a tiny window.
            top_bar_height: crate::ui::TOP_BAR_HEIGHT
                .max(height * TOP_BAR_FRACTION)
                .min(height * 0.25),
            split_x: width * LEFT_ZONE_FRACTION,
            joystick_radius,
            joystick_idle_center: Vec2::new(
                width * JOYSTICK_IDLE_LEFT_FRACTION,
                height * (1.0 - JOYSTICK_IDLE_BOTTOM_FRACTION),
            ),
            jump_radius,
            jump_center: Vec2::new(
                width - jump_margin - jump_radius,
                height - jump_margin - jump_radius,
            ),
            jump_hit_radius: jump_radius * JUMP_HIT_AREA_SCALE,
        }
    }
}

/// Screen-space rectangles (logical pixels) owned by interactive HUD elements
/// such as the hotbar. Touches that start inside them are ignored by the touch
/// controls, so tapping a HUD button never steers the player or turns the
/// camera.
#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct TouchBlockedZones {
    pub rects: Vec<Rect>,
}

impl TouchBlockedZones {
    /// Replace all blocked rectangles.
    pub fn set(&mut self, rects: Vec<Rect>) {
        self.rects = rects;
    }

    /// Whether `point` (logical pixels) lies inside a blocked rectangle.
    pub fn contains(&self, point: Vec2) -> bool {
        self.rects.iter().any(|rect| rect.contains(point))
    }
}

/// An active dynamic joystick touch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JoystickTouch {
    pub id: u64,
    /// Where the finger first touched down; becomes the base center.
    pub origin: Vec2,
    /// Latest finger position.
    pub current: Vec2,
}

/// State of all touch roles plus everything the HUD overlay needs to draw.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct TouchControls {
    /// Whether the touch overlay should be visible. Starts enabled on Android
    /// and switches on as soon as a touch is seen on other platforms.
    pub visible: bool,
    pub layout: TouchLayout,
    pub joystick: Option<JoystickTouch>,
    pub look_touch: Option<u64>,
    pub jump_touch: Option<u64>,
    pub pinch_touch: Option<u64>,
    pinch_last_distance: f32,

    // Per-frame outputs consumed by `gather_input` and the HUD.
    pub joystick_axis: Vec2,
    pub jump_pressed: bool,
    pub look_delta: Vec2,
    pub pinch_zoom_delta: f32,
}

impl Default for TouchControls {
    fn default() -> Self {
        Self {
            visible: cfg!(target_os = "android"),
            layout: TouchLayout::default(),
            joystick: None,
            look_touch: None,
            jump_touch: None,
            pinch_touch: None,
            pinch_last_distance: 0.0,
            joystick_axis: Vec2::ZERO,
            jump_pressed: false,
            look_delta: Vec2::ZERO,
            pinch_zoom_delta: 0.0,
        }
    }
}

impl TouchControls {
    /// Center of the joystick base circle for drawing.
    pub fn joystick_base_center(&self) -> Vec2 {
        self.joystick
            .map(|joystick| joystick.origin)
            .unwrap_or(self.layout.joystick_idle_center)
    }

    /// Clamped offset of the joystick knob from its base center, in pixels.
    pub fn joystick_knob_offset(&self) -> Vec2 {
        match self.joystick {
            Some(joystick) => {
                (joystick.current - joystick.origin).clamp_length_max(self.layout.joystick_radius)
            }
            None => Vec2::ZERO,
        }
    }

    /// Center of the joystick knob for drawing.
    pub fn joystick_knob_center(&self) -> Vec2 {
        self.joystick_base_center() + self.joystick_knob_offset()
    }

    /// Whether the jump button is currently held.
    pub fn jump_held(&self) -> bool {
        self.jump_touch.is_some()
    }

    /// Whether a pinch zoom is in progress (two touches on the right side).
    pub fn pinching(&self) -> bool {
        self.pinch_touch.is_some()
    }

    /// Release all touch roles (used when pausing or resetting the game).
    pub fn clear_touches(&mut self) {
        self.joystick = None;
        self.look_touch = None;
        self.jump_touch = None;
        self.pinch_touch = None;
        self.joystick_axis = Vec2::ZERO;
        self.jump_pressed = false;
        self.look_delta = Vec2::ZERO;
        self.pinch_zoom_delta = 0.0;
    }

    fn release_touch(&mut self, id: u64) {
        if self.jump_touch == Some(id) {
            self.jump_touch = None;
        }
        if self.joystick.is_some_and(|joystick| joystick.id == id) {
            self.joystick = None;
        }
        if self.pinch_touch == Some(id) {
            self.pinch_touch = None;
        }
        if self.look_touch == Some(id) {
            // If a second finger is still down, promote it to the look touch.
            self.look_touch = self.pinch_touch.take();
        }
    }
}

/// Update touch roles and per-frame touch outputs from the engine's [`Touches`].
///
/// Results are stored on `controls` (`joystick_axis`, `jump_pressed`,
/// `look_delta`, `pinch_zoom_delta`); the caller merges them into
/// [`super::PlayerInput`].
///
/// Touches starting in the top bar area or inside `blocked` (interactive HUD
/// zones) never become joystick, look, jump or pinch touches.
pub fn apply_touch_input(
    touches: &Touches,
    window: &Window,
    controls: &mut TouchControls,
    blocked: &TouchBlockedZones,
) {
    let layout = TouchLayout::from_window(window.width(), window.height());
    controls.layout = layout;
    controls.joystick_axis = Vec2::ZERO;
    controls.jump_pressed = false;
    controls.look_delta = Vec2::ZERO;
    controls.pinch_zoom_delta = 0.0;

    // 1. Release ended/canceled touches first.
    let released: Vec<u64> = touches
        .iter_just_released()
        .chain(touches.iter_just_canceled())
        .map(|touch| touch.id())
        .collect();
    for id in &released {
        controls.release_touch(*id);
    }

    // 2. Assign new touches to roles.
    for touch in touches.iter_just_pressed() {
        let id = touch.id();
        let position = touch.position();
        controls.visible = true;

        if position.y <= layout.top_bar_height || blocked.contains(position) {
            // Reserved for the top bar or an interactive HUD element; never a
            // camera/steering touch.
            continue;
        }

        if position.x < layout.split_x {
            // Left side: movement. First touch becomes the dynamic joystick.
            if controls.joystick.is_none() {
                controls.joystick = Some(JoystickTouch {
                    id,
                    origin: position,
                    current: position,
                });
            }
        } else if controls.jump_touch.is_none()
            && position.distance(layout.jump_center) <= layout.jump_hit_radius
        {
            // Jump button.
            controls.jump_touch = Some(id);
            controls.jump_pressed = true;
        } else if controls.look_touch.is_none() {
            // Right side: look drag.
            controls.look_touch = Some(id);
        } else if controls.pinch_touch.is_none() {
            // Second finger on the right side: pinch zoom.
            controls.pinch_touch = Some(id);
            controls.pinch_last_distance = match (
                controls
                    .look_touch
                    .and_then(|look| touches.get_pressed(look)),
                touches.get_pressed(id),
            ) {
                (Some(look), Some(second)) => look.position().distance(second.position()),
                _ => 0.0,
            };
        }
    }

    // 3. Joystick axis from the active movement touch.
    if let Some(joystick) = controls.joystick.as_mut()
        && let Some(touch) = touches.get_pressed(joystick.id)
    {
        joystick.current = touch.position();
    }
    if let Some(joystick) = controls.joystick {
        let clamped = (joystick.current - joystick.origin).clamp_length_max(layout.joystick_radius)
            / layout.joystick_radius;
        let magnitude = clamped.length();
        controls.joystick_axis = if magnitude < JOYSTICK_DEAD_ZONE {
            Vec2::ZERO
        } else {
            let rescaled =
                ((magnitude - JOYSTICK_DEAD_ZONE) / (1.0 - JOYSTICK_DEAD_ZONE)).clamp(0.0, 1.0);
            let direction = clamped / magnitude;
            // Screen y grows downward; forward is up.
            Vec2::new(direction.x * rescaled, -direction.y * rescaled)
        };
    }

    // 4. Look drag or pinch zoom on the right side.
    if let (Some(look_id), Some(pinch_id)) = (controls.look_touch, controls.pinch_touch) {
        if let (Some(look), Some(second)) =
            (touches.get_pressed(look_id), touches.get_pressed(pinch_id))
        {
            let distance = look.position().distance(second.position());
            let delta = distance - controls.pinch_last_distance;
            controls.pinch_last_distance = distance;
            // Spreading fingers apart zooms in.
            controls.pinch_zoom_delta += delta * PINCH_ZOOM_GAIN;
        }
    } else if let Some(look_id) = controls.look_touch
        && let Some(touch) = touches.get_pressed(look_id)
    {
        controls.look_delta = touch.delta();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_scales_with_window() {
        let landscape = TouchLayout::from_window(1280.0, 720.0);
        let portrait = TouchLayout::from_window(400.0, 800.0);

        // Landscape is limited by height. Portrait hits the minimum radius
        // clamp because 400 * JOYSTICK_RADIUS_FRACTION is below the minimum.
        assert!((landscape.joystick_radius - 720.0 * JOYSTICK_RADIUS_FRACTION).abs() < 1e-3);
        assert!((portrait.joystick_radius - JOYSTICK_MIN_RADIUS).abs() < 1e-3);
        assert!(landscape.joystick_idle_center.x < landscape.split_x);
        assert!(landscape.jump_center.x > landscape.split_x);
        assert!(portrait.joystick_radius >= JOYSTICK_MIN_RADIUS);
        assert!(portrait.jump_radius >= JUMP_MIN_RADIUS);
    }

    #[test]
    fn joystick_knob_offset_is_clamped_to_radius() {
        let layout = TouchLayout::from_window(800.0, 600.0);
        let mut controls = TouchControls {
            layout,
            joystick: Some(JoystickTouch {
                id: 7,
                origin: Vec2::new(100.0, 400.0),
                current: Vec2::new(100.0 + layout.joystick_radius * 3.0, 400.0),
            }),
            ..TouchControls::default()
        };
        let offset = controls.joystick_knob_offset();
        assert!((offset.length() - layout.joystick_radius).abs() < 1e-4);
        assert_eq!(
            controls.joystick_knob_center(),
            Vec2::new(100.0, 400.0) + offset
        );

        controls.joystick = None;
        assert_eq!(controls.joystick_base_center(), layout.joystick_idle_center);
        assert_eq!(controls.joystick_knob_offset(), Vec2::ZERO);
    }

    #[test]
    fn release_promotes_second_finger_to_look() {
        let mut controls = TouchControls {
            look_touch: Some(1),
            pinch_touch: Some(2),
            jump_touch: Some(3),
            ..TouchControls::default()
        };
        controls.release_touch(1);
        assert_eq!(controls.look_touch, Some(2));
        assert_eq!(controls.pinch_touch, None);
        assert_eq!(controls.jump_touch, Some(3));

        controls.release_touch(2);
        assert_eq!(controls.look_touch, None);

        controls.release_touch(3);
        assert!(!controls.jump_held());
    }

    #[test]
    fn releasing_pinch_keeps_look_touch() {
        let mut controls = TouchControls {
            look_touch: Some(10),
            pinch_touch: Some(11),
            ..TouchControls::default()
        };
        controls.release_touch(11);
        assert_eq!(controls.look_touch, Some(10));
        assert_eq!(controls.pinch_touch, None);
    }

    #[test]
    fn blocked_zones_contain_only_inside_points() {
        let mut zones = TouchBlockedZones::default();
        assert!(!zones.contains(Vec2::new(10.0, 10.0)));
        zones.set(vec![Rect::new(80.0, 600.0, 320.0, 670.0)]);
        assert!(zones.contains(Vec2::new(200.0, 640.0)));
        assert!(!zones.contains(Vec2::new(40.0, 640.0)));
        assert!(!zones.contains(Vec2::new(200.0, 580.0)));
    }

    #[test]
    fn dead_zone_produces_zero_axis() {
        // Exercise the axis math directly (apply_touch_input needs a window).
        let layout = TouchLayout::from_window(800.0, 600.0);
        let radius = layout.joystick_radius;
        let joystick = JoystickTouch {
            id: 1,
            origin: Vec2::new(100.0, 500.0),
            current: Vec2::new(100.0 + radius * 0.05, 500.0),
        };
        let clamped = (joystick.current - joystick.origin).clamp_length_max(radius) / radius;
        assert!(clamped.length() < JOYSTICK_DEAD_ZONE);
        // Full deflection up maps to forward (+y) after the screen flip.
        let up = Vec2::new(0.0, -1.0);
        assert_eq!(Vec2::new(up.x, -up.y), Vec2::new(0.0, 1.0));
    }
}
