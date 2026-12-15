//! Phase 1 environment: a directional sun with shadows and basic ambient light.
//! Phase 3 replaces this with the full day/night `Lighting` system.

use bevy::{light::CascadeShadowConfigBuilder, prelude::*};

pub struct LightingPlugin;

impl Plugin for LightingPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(GlobalAmbientLight {
            color: Color::srgb(0.72, 0.82, 1.0),
            brightness: 320.0,
            ..default()
        })
        .add_systems(Startup, spawn_sun);
    }
}

fn spawn_sun(mut commands: Commands) {
    commands.spawn((
        Name::new("Sun"),
        DirectionalLight {
            color: Color::srgb(1.0, 0.96, 0.88),
            illuminance: 14_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(0.0, 40.0, 0.0).looking_at(Vec3::new(-18.0, 0.0, -12.0), Vec3::Y),
        CascadeShadowConfigBuilder {
            first_cascade_far_bound: 12.0,
            maximum_distance: 90.0,
            ..default()
        }
        .build(),
    ));
}
