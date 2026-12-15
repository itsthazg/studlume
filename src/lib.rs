//! Blocky Template: a Roblox Studio style 3D template experience built on
//! Bevy 0.20 and Avian 3D, targeting Android (and desktop for development).
//!
//! Module layout:
//! - [`constants`]: studs-to-meters conversion and Roblox defaults
//! - [`player`]: R6 avatar, physics body and movement
//! - [`camera`]: third-person camera
//! - [`lighting`]: sun, sky, fog and day/night cycle (Phase 3)
//! - [`input`]: touch and keyboard/mouse input (Phase 2)
//! - [`ui`]: Roblox-style HUD and pause menu (Phase 4)
//! - [`templates`]: template registry and world builders (Phase 1 + Phase 5)

pub mod camera;
pub mod constants;
pub mod lighting;
pub mod player;
pub mod templates;

use avian3d::prelude::*;
use bevy::{prelude::*, window::WindowResolution};

use crate::constants::GRAVITY;

/// Application entry point. `#[bevy_main]` generates the Android entry glue
/// while the desktop binary in `src/main.rs` calls this function directly.
#[bevy_main]
pub fn main() {
    App::new()
        .add_plugins(
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Blocky Template".into(),
                    resolution: WindowResolution::new(1280, 720),
                    ..default()
                }),
                ..default()
            }),
        )
        .insert_resource(ClearColor(Color::srgb(0.42, 0.62, 0.88)))
        .add_plugins(PhysicsPlugins::default())
        .insert_resource(Gravity(Vec3::NEG_Y * GRAVITY))
        .add_plugins((
            camera::CameraPlugin,
            lighting::LightingPlugin,
            templates::TemplatePlugin,
            player::PlayerPlugin,
        ))
        .run();
}
