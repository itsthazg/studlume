//! Third-person orbit camera.
//!
//! The camera orbits a smoothed focus point above the player. Yaw and pitch
//! are driven by [`PlayerInput::look_delta`] (right-side touch drag on mobile,
//! right-mouse drag on desktop); distance is driven by
//! [`PlayerInput::zoom_delta`] (pinch on mobile, mouse wheel on desktop).

use bevy::{
    light::{ShadowFilteringMethod, Skybox},
    prelude::*,
    time::Virtual,
};

use crate::{GameSet, constants::studs, input::PlayerInput, player::Player};

/// Message asking the orbit camera to snap behind the player and reset to the
/// default yaw, pitch and distance (used when switching templates).
///
/// Processed after the player respawn/teleport system so the snap sees the
/// player's new position.
#[derive(Message, Debug, Clone, Copy, Default)]
pub struct SnapCamera;

/// Field of view used by the third-person camera, in degrees.
pub const CAMERA_FOV_DEGREES: f32 = 70.0;

/// Zoom limits and default, in studs.
pub const MIN_DISTANCE_STUDS: f32 = 5.0;
pub const MAX_DISTANCE_STUDS: f32 = 48.0;
pub const DEFAULT_DISTANCE_STUDS: f32 = 12.0;

/// Pitch limits and default, in degrees. Pitch is the elevation of the camera
/// above the focus point: positive looks down at the player, negative looks up.
pub const MIN_PITCH_DEGREES: f32 = -8.0;
pub const MAX_PITCH_DEGREES: f32 = 75.0;
pub const DEFAULT_PITCH_DEGREES: f32 = 16.0;

/// Radians of rotation per logical pixel of drag.
pub const LOOK_SENSITIVITY: f32 = 0.0032;

/// Player-facing camera settings, adjustable from the pause menu.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct CameraSettings {
    /// Multiplier applied to [`LOOK_SENSITIVITY`].
    pub sensitivity_multiplier: f32,
    /// Flip the vertical look direction.
    pub invert_y: bool,
}

impl Default for CameraSettings {
    fn default() -> Self {
        Self {
            sensitivity_multiplier: 1.0,
            invert_y: false,
        }
    }
}

impl CameraSettings {
    /// Sensitivity presets cycled by the pause-menu setting button.
    pub const SENSITIVITY_PRESETS: [f32; 4] = [0.5, 1.0, 1.5, 2.0];

    /// Advance to the next sensitivity preset, wrapping around.
    pub fn cycle_sensitivity(&mut self) {
        let presets = Self::SENSITIVITY_PRESETS;
        let index = presets
            .iter()
            .position(|preset| (*preset - self.sensitivity_multiplier).abs() < f32::EPSILON)
            .unwrap_or(1);
        self.sensitivity_multiplier = presets[(index + 1) % presets.len()];
    }

    /// Effective radians per logical pixel for look drags.
    pub fn look_sensitivity(&self) -> f32 {
        LOOK_SENSITIVITY * self.sensitivity_multiplier
    }

    /// Vertical look delta after applying the invert-Y setting.
    pub fn pitch_delta(&self, delta_y: f32) -> f32 {
        if self.invert_y { -delta_y } else { delta_y }
    }
}
/// Exponential zoom rate per "scroll pixel" (wheel notch = 60 pixels).
pub const ZOOM_SENSITIVITY: f32 = 0.0022;

/// Height of the look-at focus above the player's physics origin, in studs.
/// The origin is at the center of the 5-stud-tall body.
pub const FOCUS_HEIGHT_STUDS: f32 = 1.5;

/// Smoothing rates (1/s) for focus follow and zoom.
pub const FOCUS_SMOOTHING: f32 = 18.0;
pub const DISTANCE_SMOOTHING: f32 = 14.0;

/// If the player moves further than this in one frame (respawn, teleport,
/// template change), the camera snaps instead of smoothly chasing.
pub const SNAP_DISTANCE: f32 = 12.0;

/// The camera never drops below this world height, keeping it above the
/// floor when looking up at a low pitch.
pub const MIN_CAMERA_HEIGHT: f32 = 0.3;

/// Marker for the active gameplay camera.
#[derive(Component, Debug)]
pub struct MainCamera;

/// Orbit state of the third-person camera.
#[derive(Component, Debug, Clone, Copy)]
pub struct OrbitCamera {
    /// Horizontal angle in radians. `0` looks toward `-Z`; decreasing yaw
    /// turns the view to the right.
    pub yaw: f32,
    /// Elevation of the camera above the focus point, in radians.
    pub pitch: f32,
    /// Current (smoothed) camera distance in meters.
    pub distance: f32,
    /// Desired camera distance in meters.
    pub target_distance: f32,
    /// Smoothed look-at point in world space.
    pub focus: Vec3,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            yaw: 0.0,
            pitch: DEFAULT_PITCH_DEGREES.to_radians(),
            distance: studs(DEFAULT_DISTANCE_STUDS),
            target_distance: studs(DEFAULT_DISTANCE_STUDS),
            focus: Vec3::ZERO,
        }
    }
}

impl OrbitCamera {
    /// Forward look direction on the horizontal plane for the current yaw.
    pub fn forward_flat(&self) -> Vec3 {
        Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos())
    }

    /// Right direction on the horizontal plane for the current yaw.
    pub fn right_flat(&self) -> Vec3 {
        Vec3::new(self.yaw.cos(), 0.0, -self.yaw.sin())
    }
}

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CameraSettings>()
            .add_message::<SnapCamera>()
            .add_systems(Startup, spawn_camera)
            .add_systems(Update, update_orbit_camera.in_set(GameSet::Camera))
            .add_systems(
                Update,
                snap_camera
                    .in_set(GameSet::Movement)
                    .after(crate::player::respawn_player),
            );
    }
}

/// Offset from the focus point to the camera position.
pub fn orbit_offset(yaw: f32, pitch: f32, distance: f32) -> Vec3 {
    let (sin_yaw, cos_yaw) = yaw.sin_cos();
    let (sin_pitch, cos_pitch) = pitch.sin_cos();
    Vec3::new(sin_yaw * cos_pitch, sin_pitch, cos_yaw * cos_pitch) * distance
}

/// Camera rotation for a given yaw and pitch (looks from the orbit offset
/// back toward the focus point).
pub fn orbit_rotation(yaw: f32, pitch: f32) -> Quat {
    Quat::from_euler(EulerRot::YXZ, yaw, -pitch, 0.0)
}

fn initial_focus() -> Vec3 {
    Vec3::new(
        0.0,
        crate::constants::player_half_height() + studs(FOCUS_HEIGHT_STUDS),
        0.0,
    )
}

fn spawn_camera(mut commands: Commands) {
    let focus = initial_focus();
    let orbit = OrbitCamera {
        focus,
        ..OrbitCamera::default()
    };
    let mut position = focus + orbit_offset(orbit.yaw, orbit.pitch, orbit.distance);
    position.y = position.y.max(MIN_CAMERA_HEIGHT);

    commands
        .spawn((
            Name::new("Main Camera"),
            MainCamera,
            orbit,
            Camera3d::default(),
            // Lighting quality presets manage MSAA, skybox, fog and bloom
            // values every frame.
            Msaa::Off,
            Skybox::default(),
            DistanceFog::default(),
            // Volumetric light shafts are inserted/removed by the lighting
            // plugin: only on presets where the pass runs, and only while the
            // sun actually lights the fog (not at night, and not on Android
            // Low).
            Projection::Perspective(PerspectiveProjection {
                fov: CAMERA_FOV_DEGREES.to_radians(),
                ..default()
            }),
            Transform::from_translation(position).looking_at(focus, Vec3::Y),
        ))
        // HDR targets are required for bloom on desktop. Android starts on
        // the LDR swapchain and `android_gles` inserts `Hdr` at runtime when
        // the GLES driver can render to half-float targets (so tone mapping
        // and color grading still run); several mobile drivers mishandle
        // half-float render passes.
        .insert_if(bevy::camera::Hdr, || !cfg!(target_os = "android"))
        // The default Gaussian shadow filter taps the shadow map 9 times
        // per lit fragment (18 in cascade overlap zones). On Android GLES
        // start with the single hardware-PCF tap instead; at phone pixel
        // densities the harder shadow edges are acceptable and the main
        // pass gets dramatically cheaper. The lighting plugin removes this
        // component on the High preset (Gaussian there); desktop always
        // uses the engine default (Gaussian).
        .insert_if(ShadowFilteringMethod::Hardware2x2, || {
            cfg!(target_os = "android")
        });
}

type PlayerTransformQuery<'w, 's> =
    Query<'w, 's, &'static Transform, (With<Player>, Without<MainCamera>)>;
type CameraOrbitQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut OrbitCamera, &'static mut Transform),
    (With<MainCamera>, Without<Player>),
>;

/// Snap the camera to the default orbit around the player when requested.
fn snap_camera(
    mut requests: MessageReader<SnapCamera>,
    players: PlayerTransformQuery,
    mut cameras: CameraOrbitQuery,
) {
    if requests.read().last().is_none() {
        return;
    }
    let Ok((mut orbit, mut transform)) = cameras.single_mut() else {
        return;
    };
    let Ok(player_transform) = players.single() else {
        return;
    };

    orbit.yaw = 0.0;
    orbit.pitch = DEFAULT_PITCH_DEGREES.to_radians();
    orbit.target_distance = studs(DEFAULT_DISTANCE_STUDS);
    orbit.distance = orbit.target_distance;
    orbit.focus = player_transform.translation + Vec3::Y * studs(FOCUS_HEIGHT_STUDS);

    let mut position = orbit.focus + orbit_offset(orbit.yaw, orbit.pitch, orbit.distance);
    position.y = position.y.max(MIN_CAMERA_HEIGHT);
    *transform = Transform::from_translation(position).looking_at(orbit.focus, Vec3::Y);
}

fn update_orbit_camera(
    time: Res<Time<Virtual>>,
    input: Res<PlayerInput>,
    settings: Res<CameraSettings>,
    players: PlayerTransformQuery,
    mut cameras: CameraOrbitQuery,
) {
    let Ok((mut orbit, mut transform)) = cameras.single_mut() else {
        return;
    };
    let dt = time.delta_secs();

    // Look rotation: drag right turns the view right (yaw decreases),
    // dragging down tilts the camera down toward the player.
    if input.look_delta != Vec2::ZERO {
        let sensitivity = settings.look_sensitivity();
        orbit.yaw =
            (orbit.yaw - input.look_delta.x * sensitivity).rem_euclid(std::f32::consts::TAU);
        orbit.pitch = (orbit.pitch + settings.pitch_delta(input.look_delta.y) * sensitivity).clamp(
            MIN_PITCH_DEGREES.to_radians(),
            MAX_PITCH_DEGREES.to_radians(),
        );
    }

    // Zoom: positive input zooms in (distance shrinks exponentially).
    if input.zoom_delta != 0.0 {
        let min = studs(MIN_DISTANCE_STUDS);
        let max = studs(MAX_DISTANCE_STUDS);
        orbit.target_distance =
            (orbit.target_distance * (-input.zoom_delta * ZOOM_SENSITIVITY).exp()).clamp(min, max);
    }

    // Follow the player.
    if let Ok(player_transform) = players.single() {
        let desired_focus = player_transform.translation + Vec3::Y * studs(FOCUS_HEIGHT_STUDS);
        let teleported = orbit.focus.distance(desired_focus) > SNAP_DISTANCE;
        if teleported {
            orbit.focus = desired_focus;
            orbit.distance = orbit.target_distance;
        } else if dt > 0.0 {
            let focus_blend = 1.0 - (-FOCUS_SMOOTHING * dt).exp();
            orbit.focus = orbit.focus.lerp(desired_focus, focus_blend);
            let zoom_blend = 1.0 - (-DISTANCE_SMOOTHING * dt).exp();
            orbit.distance += (orbit.target_distance - orbit.distance) * zoom_blend;
        }
    }

    let offset = orbit_offset(orbit.yaw, orbit.pitch, orbit.distance);
    let mut position = orbit.focus + offset;
    position.y = position.y.max(MIN_CAMERA_HEIGHT);
    let desired = Transform::from_translation(position).looking_at(orbit.focus, Vec3::Y);
    // Only write on change: an unconditional write marks the camera
    // transform (and its propagation/cascade rebuild inputs) dirty every
    // frame, even while the player and camera are perfectly still.
    if *transform != desired {
        *transform = desired;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orbit_offset_has_requested_length_and_direction() {
        let offset = orbit_offset(0.0, 0.0, 5.0);
        assert!((offset - Vec3::new(0.0, 0.0, 5.0)).length() < 1e-5);
        assert!((offset.length() - 5.0).abs() < 1e-5);

        // Positive pitch raises the camera above the focus.
        let raised = orbit_offset(0.0, 0.5, 5.0);
        assert!(raised.y > 0.0);
        assert!(raised.z > 0.0);
    }

    #[test]
    fn camera_settings_cycle_and_invert_y() {
        let mut settings = CameraSettings::default();
        assert_eq!(settings.sensitivity_multiplier, 1.0);
        assert!((settings.look_sensitivity() - LOOK_SENSITIVITY).abs() < f32::EPSILON);
        settings.cycle_sensitivity();
        assert_eq!(settings.sensitivity_multiplier, 1.5);
        settings.cycle_sensitivity();
        assert_eq!(settings.sensitivity_multiplier, 2.0);
        settings.cycle_sensitivity();
        assert_eq!(settings.sensitivity_multiplier, 0.5);
        assert_eq!(settings.pitch_delta(3.0), 3.0);
        settings.invert_y = true;
        assert_eq!(settings.pitch_delta(3.0), -3.0);
    }

    #[test]
    fn orbit_rotation_looks_back_at_focus() {
        for (yaw, pitch) in [(0.0, 0.0), (0.7, 0.4), (-2.1, -0.1), (3.0, 1.2)] {
            let forward = orbit_rotation(yaw, pitch) * Vec3::NEG_Z;
            let expected = -orbit_offset(yaw, pitch, 1.0).normalize();
            assert!(
                forward.distance(expected) < 1e-4,
                "yaw={yaw} pitch={pitch}: forward={forward:?} expected={expected:?}"
            );
        }
    }

    #[test]
    fn yaw_zero_looks_down_negative_z() {
        let forward = orbit_rotation(0.0, 0.0) * Vec3::NEG_Z;
        assert!(forward.distance(Vec3::NEG_Z) < 1e-5);
        let orbit = OrbitCamera::default();
        assert!(orbit.forward_flat().distance(Vec3::NEG_Z) < 1e-5);
        assert!(orbit.right_flat().distance(Vec3::X) < 1e-5);
    }

    #[test]
    fn turning_right_decreases_yaw() {
        let mut yaw = 0.0_f32;
        // A rightward drag of 100 pixels.
        yaw -= 100.0 * LOOK_SENSITIVITY;
        let forward = orbit_rotation(yaw, 0.0) * Vec3::NEG_Z;
        // Turning right from -Z should face +X.
        assert!(forward.x > 0.0);
        assert!(forward.z < 0.0);
        // And the right vector stays perpendicular and points mostly +Z.
        let orbit = OrbitCamera {
            yaw,
            ..OrbitCamera::default()
        };
        assert!(orbit.forward_flat().dot(orbit.right_flat()).abs() < 1e-5);
    }
}
