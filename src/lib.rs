//! Blocky Template: a Roblox Studio style 3D template experience built on
//! Bevy 0.20 and Avian 3D, targeting Android (and desktop for development).
//!
//! Module layout:
//! - [`constants`]: studs-to-meters conversion and Roblox defaults
//! - [`player`]: R6 avatar, physics body and movement
//! - [`camera`]: third-person orbit camera
//! - [`input`]: touch and keyboard/mouse input
//! - [`lighting`]: sun, sky, fog, bloom and day/night cycle
//! - [`ui`]: Roblox-style HUD, pause menu and touch overlay
//! - [`templates`]: template registry and world builders

pub mod camera;
pub mod constants;
pub mod input;
pub mod lighting;
pub mod player;
pub mod templates;
pub mod ui;

use avian3d::prelude::*;
use bevy::{prelude::*, window::WindowResolution, winit::WinitSettings};

use crate::constants::GRAVITY;

/// Top-level application state. Gameplay pauses in [`AppState::Paused`].
#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppState {
    #[default]
    Playing,
    Paused,
}

/// Ordered system sets for the `Update` schedule.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GameSet {
    /// Gather touch, keyboard and mouse input into `PlayerInput`.
    Input,
    /// Orbit camera rotation and follow.
    Camera,
    /// Character controller and procedural animation.
    Movement,
    /// Lighting, sky and atmosphere.
    Lighting,
    /// HUD, touch overlay and menus.
    Ui,
}

/// Application entry point. `#[bevy_main]` generates the Android entry glue
/// while the desktop binary in `src/main.rs` calls this function directly.
#[bevy_main]
pub fn main() {
    // Mobile wants reactive/low-power friendly winit settings; desktop wants
    // a continuous loop while focused.
    let winit_settings = if cfg!(target_os = "android") {
        WinitSettings::mobile()
    } else {
        WinitSettings::game()
    };

    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Blocky Template".into(),
                resolution: WindowResolution::new(1280, 720),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(winit_settings)
        .init_state::<AppState>()
        .insert_resource(ClearColor(Color::srgb(0.42, 0.62, 0.88)))
        .add_plugins(PhysicsPlugins::default())
        .insert_resource(Gravity(Vec3::NEG_Y * GRAVITY))
        .configure_sets(
            Update,
            (
                GameSet::Input,
                GameSet::Camera,
                GameSet::Movement,
                GameSet::Lighting,
                GameSet::Ui,
            )
                .chain(),
        )
        .add_plugins((
            camera::CameraPlugin,
            lighting::LightingPlugin,
            templates::TemplatePlugin,
            player::PlayerPlugin,
            input::InputPlugin,
            ui::UiPlugin,
        ))
        .run();
}
