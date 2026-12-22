//! Unified player input.
//!
//! Touch controls (left dynamic joystick, right-side drag to look, jump button
//! and two-finger pinch zoom) and desktop keyboard/mouse controls are merged
//! into a single [`PlayerInput`] resource every frame. Gameplay systems only
//! read `PlayerInput`, so they do not care which device produced the input.

pub mod touch;

use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    prelude::*,
    window::PrimaryWindow,
};

use crate::{AppState, GameSet};

/// Player intent for the current frame, produced by [`InputPlugin`].
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq)]
pub struct PlayerInput {
    /// Camera-relative movement axis: `x` is right, `y` is forward.
    /// The length is clamped to 1, so analog sticks give partial speed.
    pub move_axis: Vec2,
    /// True only on the frame a jump was requested (Space or jump button).
    pub jump_pressed: bool,
    /// Look rotation delta in logical pixels for this frame
    /// (touch drag and/or right-mouse drag). Positive `y` is downward.
    pub look_delta: Vec2,
    /// Zoom amount for this frame in "scroll pixels": positive zooms in.
    pub zoom_delta: f32,
}

impl PlayerInput {
    /// Clear all per-frame values.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Whether any movement is requested on this frame.
    pub fn is_moving(&self) -> bool {
        self.move_axis.length_squared() > 1e-4
    }
}

pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlayerInput>()
            .init_resource::<touch::TouchControls>()
            .init_resource::<touch::TouchBlockedZones>()
            .add_systems(
                Update,
                gather_input
                    .in_set(GameSet::Input)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(OnEnter(AppState::Paused), clear_input_on_pause);
    }
}

/// Drop any held movement/look state when the pause menu opens, so gameplay
/// does not resume with stale input.
fn clear_input_on_pause(
    mut input: ResMut<PlayerInput>,
    mut controls: ResMut<touch::TouchControls>,
) {
    input.reset();
    controls.clear_touches();
}

/// Number of "scroll pixels" in one line of mouse wheel scrolling.
pub const WHEEL_LINE_TO_PIXELS: f32 = 60.0;

/// Collect keyboard, mouse and touch input into [`PlayerInput`].
#[allow(clippy::too_many_arguments)]
fn gather_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    mouse_scroll: Res<AccumulatedMouseScroll>,
    touches: Res<Touches>,
    windows: Query<&Window, With<PrimaryWindow>>,
    benchmark: Res<crate::benchmark::BenchmarkRun>,
    mut input: ResMut<PlayerInput>,
    mut controls: ResMut<touch::TouchControls>,
    blocked: Res<touch::TouchBlockedZones>,
) {
    // Benchmark runs keep the camera and player fixed: ignore all input so
    // frame times are comparable between scenarios.
    if benchmark.is_active() {
        input.reset();
        return;
    }
    // --- Keyboard: WASD / arrow keys (camera-relative) and jump. ---
    let mut next = PlayerInput {
        move_axis: keyboard_move_axis(&keys),
        jump_pressed: keys.just_pressed(KeyCode::Space),
        ..default()
    };

    // --- Mouse: hold right button to orbit the camera. ---
    if mouse_buttons.pressed(MouseButton::Right) {
        next.look_delta += mouse_motion.delta;
    }

    // --- Mouse wheel: zoom. ---
    next.zoom_delta += match mouse_scroll.unit {
        MouseScrollUnit::Line => mouse_scroll.delta.y * WHEEL_LINE_TO_PIXELS,
        MouseScrollUnit::Pixel => mouse_scroll.delta.y,
    };

    // --- Touch: joystick, look drag, jump button, pinch zoom. ---
    if let Ok(window) = windows.single() {
        touch::apply_touch_input(&touches, window, &mut controls, &blocked);
    }

    // Joystick contribution (keyboard and joystick can be combined safely).
    if controls.joystick_axis != Vec2::ZERO {
        if next.move_axis == Vec2::ZERO {
            next.move_axis = controls.joystick_axis;
        } else {
            next.move_axis = (next.move_axis + controls.joystick_axis).clamp_length_max(1.0);
        }
    }
    next.jump_pressed |= controls.jump_pressed;
    next.look_delta += controls.look_delta;
    next.zoom_delta += controls.pinch_zoom_delta;

    *input = next;
}

fn keyboard_move_axis(keys: &ButtonInput<KeyCode>) -> Vec2 {
    let mut axis = Vec2::ZERO;
    if keys.any_pressed([KeyCode::KeyW, KeyCode::ArrowUp]) {
        axis.y += 1.0;
    }
    if keys.any_pressed([KeyCode::KeyS, KeyCode::ArrowDown]) {
        axis.y -= 1.0;
    }
    if keys.any_pressed([KeyCode::KeyD, KeyCode::ArrowRight]) {
        axis.x += 1.0;
    }
    if keys.any_pressed([KeyCode::KeyA, KeyCode::ArrowLeft]) {
        axis.x -= 1.0;
    }
    axis.clamp_length_max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys_with(pressed: &[KeyCode]) -> ButtonInput<KeyCode> {
        let mut keys = ButtonInput::default();
        for key in pressed {
            keys.press(*key);
        }
        keys
    }

    #[test]
    fn keyboard_axis_is_normalized() {
        assert_eq!(keyboard_move_axis(&keys_with(&[])), Vec2::ZERO);
        assert_eq!(
            keyboard_move_axis(&keys_with(&[KeyCode::KeyW])),
            Vec2::new(0.0, 1.0)
        );
        let diagonal = keyboard_move_axis(&keys_with(&[KeyCode::KeyW, KeyCode::KeyD]));
        assert!((diagonal.length() - 1.0).abs() < 1e-5);
        assert!(diagonal.x > 0.0 && diagonal.y > 0.0);
        assert_eq!(
            keyboard_move_axis(&keys_with(&[KeyCode::KeyW, KeyCode::KeyS])),
            Vec2::ZERO
        );
    }

    #[test]
    fn input_reset_clears_everything() {
        let mut input = PlayerInput {
            move_axis: Vec2::new(1.0, 0.5),
            jump_pressed: true,
            look_delta: Vec2::new(12.0, -4.0),
            zoom_delta: 60.0,
        };
        assert!(input.is_moving());
        input.reset();
        assert_eq!(input, PlayerInput::default());
    }
}
