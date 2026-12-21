//! App fonts: the Baloo 2 family replaces the engine's embedded default
//! font (FiraMono) for all UI text.
//!
//! Bevy's default `TextFont` references the font asset at
//! [`AssetId::default()`]. The engine fills that slot with its embedded
//! font during plugin build (the `default_font` feature); loading a custom
//! font into the same slot is the documented override. Once Baloo2-Regular
//! is installed there, every existing text node renders in Baloo 2 without
//! per-call-site changes. The other weights are loaded and kept alive in
//! [`AppFonts`] so headings can adopt them later via
//! `FontSource::Handle` without new asset plumbing.
//!
//! Font files live in `assets/fonts/` (packaged into the APK like the boot
//! artwork) and are loaded through the asset server, mirroring
//! `BootLogoHandle`. They are the Baloo 2 faces from the project font
//! folder: OFL-licensed, with Vietnamese subset coverage.

use bevy::{asset::LoadState, prelude::*, text::Font};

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
            .add_systems(Update, install_default_font);
    }
}

/// Install Baloo2-Regular into the engine's default font slot
/// (`AssetId::default()`) as soon as it has loaded, replacing the embedded
/// FiraMono for every text node that uses the default font source. Runs
/// until the asset loads (or fails, leaving the embedded font in place).
fn install_default_font(
    app_fonts: Res<AppFonts>,
    asset_server: Res<AssetServer>,
    mut fonts: ResMut<Assets<Font>>,
    mut done: Local<bool>,
) {
    if *done {
        return;
    }
    if let Some(regular) = fonts.get(&app_fonts.regular).cloned() {
        replace_default_font(&mut fonts, regular);
        crate::log_milestone("RENDER baloo2 installed as default font");
        *done = true;
        return;
    }
    if matches!(
        asset_server.get_load_state(app_fonts.regular.id()),
        Some(LoadState::Failed(_))
    ) {
        crate::log_milestone("RENDER baloo2 load failed; keeping engine default font");
        *done = true;
    }
}

/// Replace the asset in the engine's default font slot with `regular`.
/// Every `TextFont` using the default font source reads from this slot.
fn replace_default_font(fonts: &mut Assets<Font>, regular: Font) {
    fonts
        .insert(AssetId::default(), regular)
        .expect("default font slot accepts the Baloo 2 Regular face");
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
    fn regular_face_installs_into_default_slot() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let bytes = std::fs::read(root.join("assets").join(FONT_REGULAR_PATH))
            .expect("Baloo2-Regular readable");
        let mut world = World::new();
        world.init_resource::<Assets<Font>>();
        let mut fonts = world.resource_mut::<Assets<Font>>();
        assert!(fonts.get(AssetId::default()).is_none());
        replace_default_font(&mut fonts, Font::from_bytes(bytes));
        assert!(
            fonts.get(AssetId::<Font>::default()).is_some(),
            "default font slot must hold Baloo2-Regular after install"
        );
    }
}
