//! Phase 1 camera: a simple smoothed follow camera with a 70 degree FOV.
//! Phase 2 turns this module into the Roblox-style orbit camera.

use bevy::prelude::*;

use crate::player::Player;

/// Field of view used by the third-person camera, in degrees.
pub const CAMERA_FOV_DEGREES: f32 = 70.0;

/// Marker for the active gameplay camera.
#[derive(Component, Debug)]
pub struct MainCamera;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_camera)
            .add_systems(Update, follow_player);
    }
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Name::new("Main Camera"),
        MainCamera,
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: CAMERA_FOV_DEGREES.to_radians(),
            ..default()
        }),
        Transform::from_xyz(0.0, 3.2, 7.5).looking_at(player_focus(Vec3::ZERO), Vec3::Y),
    ));
}

fn player_focus(player_position: Vec3) -> Vec3 {
    player_position + Vec3::new(0.0, 0.55, 0.0)
}

fn follow_player(
    time: Res<Time>,
    player: Query<&Transform, (With<Player>, Without<MainCamera>)>,
    mut camera: Query<&mut Transform, With<MainCamera>>,
) {
    let Ok(player_transform) = player.single() else {
        return;
    };
    let Ok(mut camera_transform) = camera.single_mut() else {
        return;
    };

    let focus = player_focus(player_transform.translation);
    let desired = focus + Vec3::new(0.0, 1.7, 7.5);
    let blend = 1.0 - (-8.0 * time.delta_secs()).exp();
    camera_transform.translation = camera_transform.translation.lerp(desired, blend);
    camera_transform.look_at(focus, Vec3::Y);
}
