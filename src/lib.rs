//! StudLume: a 3D template experience built on
//! the 3D engine and physics library, targeting Android (and desktop for development).
//!
//! Module layout:
//! - [`constants`]: studs-to-meters conversion and template defaults
//! - [`player`]: R6 avatar, physics body and movement
//! - [`camera`]: third-person orbit camera
//! - [`input`]: touch and keyboard/mouse input
//! - [`lighting`]: sun, sky, fog, bloom and day/night cycle
//! - [`ui`]: Game HUD, pause menu and touch overlay
//! - [`templates`]: template registry and world builders
//! - [`loading`]: boot splash, loading screen and main menu flow

pub mod camera;
pub mod constants;
pub mod input;
pub mod lighting;
pub mod loading;
pub mod player;
pub mod templates;
pub mod ui;

use avian3d::prelude::*;
use bevy::{prelude::*, window::WindowResolution, winit::WinitSettings};
use bevy_render::{
    RenderPlugin,
    settings::{Backends, WgpuSettings},
};

use crate::constants::GRAVITY;

/// Top-level application state. The app boots through the splash and
/// loading screens straight into gameplay; gameplay pauses in
/// [`AppState::Paused`]. (`MainMenu` is retained off the startup path.)
#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppState {
    #[default]
    Boot,
    Loading,
    MainMenu,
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

/// Application entry point. The engine entry macro generates the Android entry glue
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

    let mut default_plugins = DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "StudLume".into(),
            resolution: WindowResolution::new(1280, 720),
            ..default()
        }),
        ..default()
    });
    if cfg!(target_os = "android") {
        // The Vulkan path crashes during renderer creation on some mobile
        // GPUs; the GL backend is the stable route on Android.
        default_plugins = default_plugins.set(RenderPlugin {
            render_creation: WgpuSettings {
                backends: Some(Backends::GL),
                ..default()
            }
            .into(),
            ..default()
        });
    }

    App::new()
        .add_plugins(default_plugins)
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
            loading::LoadingPlugin,
        ))
        .run();
}
