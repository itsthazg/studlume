//! App fonts: the Baloo 2 family replaces the engine's embedded default
//! font (FiraMono) for all UI text.
//!
//! Every `TextFont` in the app uses the engine default font source (the
//! font asset at [`AssetId::default()`]). [`assign_app_font`] rewrites
//! those to an explicit handle of Baloo2-Medium once the face is loaded
//! and registered, so all existing text renders in Baloo 2 without
//! per-call-site changes. Medium is the default UI face: at small HUD
//! sizes its strokes stay legible where Regular thins out. The other
//! weights are loaded and kept alive in [`AppFonts`] so headings can
//! adopt them later without new plumbing.
//!
//! Replacing the asset inside the default slot instead (the first v32
//! approach) loses all text: the engine registers font faces into its
//! collection keyed by asset id and only processes *new* ids, so a cloned
//! face inserted under the already-registered default id is never
//! registered, keeps an empty `alias`, and layout cannot resolve its
//! family — glyphs silently vanish. Explicit handles avoid the slot
//! entirely and the embedded font remains as a visible fallback for any
//! text node spawned before assignment.
//!
//! Font files live in `assets/fonts/` (packaged into the APK like the boot
//! artwork) and are loaded through the asset server, mirroring
//! `BootLogoHandle`. They are the Baloo 2 faces from the project font
//! folder: OFL-licensed, with Vietnamese subset coverage.

use bevy::{
    asset::LoadState,
    prelude::*,
    text::{Font, FontSource},
};

/// Asset path of the default (Regular) Baloo 2 face.
pub const FONT_REGULAR_PATH: &str = "fonts/Baloo2-Regular.ttf";
/// Asset path of the Medium Baloo 2 face.
pub const FONT_MEDIUM_PATH: &str = "fonts/Baloo2-Medium.ttf";
/// Asset path of the SemiBold Baloo 2 face.
pub const FONT_SEMIBOLD_PATH: &str = "fonts/Baloo2-SemiBold.ttf";
/// Asset path of the Bold Baloo 2 face.
pub const FONT_BOLD_PATH: &str = "fonts/Baloo2-Bold.ttf";
/// Asset path of the ExtraBold Baloo 2 face.
pub const FONT_EXTRABOLD_PATH: &str = "fonts/Baloo2-ExtraBold.ttf";

/// Every bundled Baloo 2 face, in weight order.
pub const FONT_PATHS: [&str; 5] = [
    FONT_REGULAR_PATH,
    FONT_MEDIUM_PATH,
    FONT_SEMIBOLD_PATH,
    FONT_BOLD_PATH,
    FONT_EXTRABOLD_PATH,
];

/// Handles of the bundled Baloo 2 faces, loaded once at plugin build.
#[derive(Resource, Debug)]
pub struct AppFonts {
    pub regular: Handle<Font>,
    pub medium: Handle<Font>,
    pub semibold: Handle<Font>,
    pub bold: Handle<Font>,
    pub extrabold: Handle<Font>,
}

impl FromWorld for AppFonts {
    fn from_world(world: &mut World) -> Self {
        let asset_server = world.resource::<AssetServer>();
        Self {
            regular: asset_server.load(FONT_REGULAR_PATH),
            medium: asset_server.load(FONT_MEDIUM_PATH),
            semibold: asset_server.load(FONT_SEMIBOLD_PATH),
            bold: asset_server.load(FONT_BOLD_PATH),
            extrabold: asset_server.load(FONT_EXTRABOLD_PATH),
        }
    }
}

pub struct FontsPlugin;

impl Plugin for FontsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AppFonts>()
            .add_systems(Update, assign_app_font);
    }
}

/// Whether a font source is the engine default (handle at
/// [`AssetId::default()`]), i.e. a `TextFont` that did not pick a face.
fn is_default_font_source(source: &FontSource) -> bool {
    matches!(source, FontSource::Handle(handle) if handle.id() == AssetId::default())
}

/// Point every default-sourced [`TextFont`] at Baloo2-Medium.
///
/// Runs every frame but is a no-op for already-assigned text: spawned nodes
/// (HUD respawns, pause menu) start on the default source and are picked
/// up here within a frame, rendering in the embedded font until then.
/// Assignment waits until the Medium face is loaded *and* registered
/// (its collection alias is set by the text plugin), because layout
/// resolves handles through that alias — assigning earlier would resolve
/// to an empty family name and render nothing. A failed load likewise
/// never assigns, leaving the embedded font visible as fallback.
#[allow(clippy::too_many_arguments)]
fn assign_app_font(
    app_fonts: Res<AppFonts>,
    asset_server: Res<AssetServer>,
    fonts: Res<Assets<Font>>,
    mut text_fonts: Query<&mut TextFont>,
    mut logged_failure: Local<bool>,
) {
    let medium_ready = fonts
        .get(&app_fonts.medium)
        .is_some_and(|font| !font.alias.is_empty());
    if !medium_ready {
        if !*logged_failure
            && matches!(
                asset_server.get_load_state(app_fonts.medium.id()),
                Some(LoadState::Failed(_))
            )
        {
            crate::log_milestone("RENDER baloo2 load failed; keeping engine default font");
            *logged_failure = true;
        }
        return;
    }
    for mut text_font in &mut text_fonts {
        if is_default_font_source(&text_font.font) {
            text_font.font = FontSource::Handle(app_fonts.medium.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_paths_are_distinct_ttf_assets() {
        assert_eq!(FONT_PATHS.len(), 5);
        let mut seen = std::collections::HashSet::new();
        for path in FONT_PATHS {
            assert!(path.starts_with("fonts/"), "unexpected font path: {path}");
            assert!(path.ends_with(".ttf"), "font must be a TTF face: {path}");
            assert!(seen.insert(path), "duplicate font path: {path}");
        }
        // The default slot is fed by the Regular face specifically.
        assert_eq!(FONT_PATHS[0], FONT_REGULAR_PATH);
    }

    #[test]
    fn bundled_font_files_exist() {
        // Guards against accidentally committing the loader without the
        // assets (the loader would silently fall back to FiraMono).
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for path in FONT_PATHS {
            let file = root.join("assets").join(path);
            assert!(file.is_file(), "missing bundled font: {}", file.display());
            let header = std::fs::read(&file).expect("font file readable");
            assert_eq!(&header[..4], b"\x00\x01\x00\x00", "{path} is not a TTF");
        }
    }

    #[test]
    fn default_font_source_detection() {
        // The engine default is a handle at AssetId::default().
        assert!(is_default_font_source(&FontSource::Handle(
            Handle::default()
        )));
        assert!(is_default_font_source(&FontSource::default()));
        // An explicitly added face is not the default.
        let mut world = World::new();
        world.init_resource::<Assets<Font>>();
        let other = world
            .resource_mut::<Assets<Font>>()
            .add(Font::from_bytes(Vec::new()));
        assert!(!is_default_font_source(&FontSource::Handle(other)));
        assert!(!is_default_font_source(&FontSource::family("Baloo 2")));
    }

    #[test]
    fn assign_app_font_system_initializes() {
        use bevy::ecs::system::RunSystemOnce;

        let mut app = App::new();
        app.add_plugins(bevy::asset::AssetPlugin::default());
        app.init_resource::<Assets<Font>>()
            .insert_resource(AppFonts {
                regular: Handle::default(),
                medium: Handle::default(),
                semibold: Handle::default(),
                bold: Handle::default(),
                extrabold: Handle::default(),
            });
        app.world_mut()
            .run_system_once(assign_app_font)
            .expect("assign_app_font system should initialize");
    }

    #[test]
    fn assign_app_font_rewrites_default_text_font() {
        use bevy::ecs::system::RunSystemOnce;

        // A registered Baloo2-Medium (alias set, as the text plugin leaves
        // it) plus one default-sourced TextFont: after the system runs the
        // text font must point at the Medium face, never at the default
        // slot.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let bytes = std::fs::read(root.join("assets").join(FONT_MEDIUM_PATH))
            .expect("Baloo2-Medium readable");

        let mut app = App::new();
        app.add_plugins(bevy::asset::AssetPlugin::default());
        app.init_resource::<Assets<Font>>();
        let medium = {
            let mut fonts = app.world_mut().resource_mut::<Assets<Font>>();
            let handle = fonts.add(Font::from_bytes(bytes));
            let alias = format!("asset_id:{:?}", handle.id());
            fonts
                .get_mut(handle.id())
                .expect("medium face present")
                .alias = alias;
            handle
        };
        app.world_mut().insert_resource(AppFonts {
            regular: Handle::default(),
            medium: medium.clone(),
            semibold: Handle::default(),
            bold: Handle::default(),
            extrabold: Handle::default(),
        });
        let entity = app.world_mut().spawn(TextFont::default()).id();

        app.world_mut()
            .run_system_once(assign_app_font)
            .expect("assign_app_font system should run");

        let text_font = app
            .world()
            .get::<TextFont>(entity)
            .expect("text font present");
        assert_eq!(
            text_font.font,
            FontSource::Handle(medium),
            "default-sourced text must be reassigned to Baloo2-Medium"
        );
    }
}
