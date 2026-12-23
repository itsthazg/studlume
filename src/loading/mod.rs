//! Splash, boot/loading screens and main menu flow.
//!
//! The startup flow is `Boot -> Loading -> Playing`: opening the app goes
//! straight through the animated splash and loading screen into the 3D
//! world with no button presses. The splash reproduces the Alight Motion
//! scene `SplashBootLoadingScreens` (`SBLS.xml`, 1080x2400, 2257 ms): a
//! short black fade reveals the full-bleed background and the SL monogram,
//! the `StudLume` wordmark pops in at 375 ms with a scale/fade keyframe
//! sequence, a yellow disc expands over the scene from 1287 ms, then a
//! near-white disc expands over it from 2012 ms, leaving a full-white frame
//! that fades into the loading artwork (`loading_landscape.png` /
//! `loading_portrait.png`). Layer draw order follows the XML element order
//! (first = back): background, SL monogram, wordmark, yellow disc, white
//! disc, black fade overlay. The scene is authored for a portrait canvas;
//! the landscape layout keeps the same timings, sizes and layer order but
//! centres the monogram above the wordmark like the supplied 2400x1080
//! loading artwork.
//!
//! The loading screen still waits on real work rather than a fake bar: the
//! asynchronous loading artwork load through the asset server and a minimum
//! display time. A failed or stuck asset load is abandoned after
//! [`BootConfig::timeout_secs`] so startup always continues. Virtual time
//! stays paused until `Playing`, when the HUD and gameplay start.
//!
//! A main-menu screen also exists (world picker and play button) but is no
//! longer on the startup path. Tune timings through [`BootConfig`].

use bevy::{
    asset::LoadState,
    input::touch::Touches,
    picking::Pickable,
    prelude::*,
    time::{Real, Virtual},
    ui::widget::NodeImageMode,
    ui_widgets::{Activate, ActivateOnPress, Button},
    window::PrimaryWindow,
};

use crate::{
    AppState, GameSet,
    templates::{CurrentTemplate, LoadTemplate, TemplateId, TemplateRegistry},
    ui::{ButtonColors, ButtonSelected, text_node},
};

/// Full-bleed splash background (portrait source, 1080x2400; cover-fit).
pub const SPLASH_BACKGROUND_PATH: &str = "studlume/splash_background.png";
/// SL monogram layer used by the splash animation (773x676 RGBA).
pub const SPLASH_MONOGRAM_PATH: &str = "studlume/splash_sl.png";
/// `StudLume` wordmark layer used by the splash animation (2324x701 RGBA).
pub const SPLASH_WORDMARK_PATH: &str = "studlume/splash_text.png";
/// Pre-composed loading artwork for landscape windows (2400x1080).
pub const LOADING_LANDSCAPE_PATH: &str = "studlume/loading_landscape.png";
/// Pre-composed loading artwork for portrait windows (1080x2400).
pub const LOADING_PORTRAIT_PATH: &str = "studlume/loading_portrait.png";

/// Splash duration from `SBLS.xml` (`totalTime="2257"` ms).
pub const SPLASH_DURATION_MS: f32 = 2257.0;
/// Splash duration in seconds.
pub const SPLASH_DURATION_SECS: f32 = SPLASH_DURATION_MS / 1000.0;
/// Maximum time to wait for the splash textures before starting the
/// timeline anyway (so startup never hangs on a bad asset).
const SPLASH_ASSET_WAIT_SECS: f32 = 1.0;

/// Splash background size in the XML canvas (1080x2400).
const XML_BACKGROUND_SIZE: Vec2 = Vec2::new(1080.0, 2400.0);
/// XML canvas centre for the SL monogram (`location` 590,1085).
const XML_MONOGRAM_CENTER: Vec2 = Vec2::new(590.0, 1085.0);
/// Displayed monogram size: `size` 182.692062 x 159.686401 is half-extent.
const XML_MONOGRAM_SIZE: Vec2 = Vec2::new(365.384_12, 319.372_8);
/// XML canvas position for the wordmark (`location` 580,1480).
const XML_WORDMARK_CENTER: Vec2 = Vec2::new(580.0, 1480.0);
/// Displayed wordmark size: `size` 403.609344 x 121.456497 is half-extent.
const XML_WORDMARK_SIZE: Vec2 = Vec2::new(807.218_7, 242.913);
/// XML canvas position for both discs (`location` 540,1040).
const XML_CIRCLE_CENTER: Vec2 = Vec2::new(540.0, 1040.0);
/// Disc radius at the final keyframe: 2.585666 * 580.121277 = 1500 px.
const XML_CIRCLE_MAX_RADIUS: f32 = 1500.0;

/// Layer end times (ms) from `SBLS.xml`.
const BACKGROUND_END_MS: f32 = 2007.0;
const MONOGRAM_END_MS: f32 = 2083.0;
const WORDMARK_START_MS: f32 = 375.0;
const WORDMARK_END_MS: f32 = 2120.0;
const BLACK_END_MS: f32 = 132.0;

/// XML disc colors: `#ffffe315` and `#fffffdfa` (`#AARRGGBB`).
const SPLASH_YELLOW: Color = Color::srgb_u8(255, 227, 21);
const SPLASH_WHITE: Color = Color::srgb_u8(255, 253, 250);

/// Tunable timings for the boot/loading/menu flow.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct BootConfig {
    /// How long the splash animation runs (seconds). Defaults to the exact
    /// XML scene duration (2.257 s); the XML timeline is scaled to fit if
    /// this is changed.
    pub boot_secs: f32,
    /// A tap/click/keypress skips the splash only after this many seconds.
    pub skip_after_secs: f32,
    /// Cross-fade duration between screens (seconds).
    pub fade_secs: f32,
    /// Minimum time the loading screen stays visible (seconds).
    pub min_loading_secs: f32,
    /// After this long a stuck asset load is abandoned silently so startup
    /// continues (seconds).
    pub timeout_secs: f32,
}

impl Default for BootConfig {
    fn default() -> Self {
        Self {
            boot_secs: SPLASH_DURATION_SECS,
            skip_after_secs: 0.7,
            fade_secs: 0.5,
            min_loading_secs: 0.7,
            timeout_secs: 10.0,
        }
    }
}

/// Handles of the splash layers and loading artwork, loaded while plugins
/// are built so the first `OnEnter(Boot)` (which runs before `Startup`)
/// already has them and the asset server can begin streaming immediately.
#[derive(Resource, Debug, Clone)]
pub struct SplashAssets {
    pub background: Handle<Image>,
    pub monogram: Handle<Image>,
    pub wordmark: Handle<Image>,
    pub loading_landscape: Handle<Image>,
    pub loading_portrait: Handle<Image>,
}

impl FromWorld for SplashAssets {
    fn from_world(world: &mut World) -> Self {
        let asset_server = world.resource::<AssetServer>();
        Self {
            background: asset_server.load(SPLASH_BACKGROUND_PATH),
            monogram: asset_server.load(SPLASH_MONOGRAM_PATH),
            wordmark: asset_server.load(SPLASH_WORDMARK_PATH),
            loading_landscape: asset_server.load(LOADING_LANDSCAPE_PATH),
            loading_portrait: asset_server.load(LOADING_PORTRAIT_PATH),
        }
    }
}

#[derive(Component, Debug)]
struct BootRoot;

/// Identifies the six XML layers inside the splash root. Spawn order is the
/// back-to-front draw order from the XML element order (first = back):
/// background, SL monogram, wordmark, yellow disc, white disc, black fade
/// overlay. The discs wipe over the logo layers; the white disc's 600 px
/// waypoint at 2116 ms just covers the wordmark glyph bounds, and the logo
/// layers trim at 2083/2120 ms once they are already hidden underneath it.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum SplashLayer {
    Background,
    Monogram,
    Wordmark,
    YellowCircle,
    WhiteCircle,
    BlackOverlay,
}

#[derive(Component, Debug)]
struct LoadingRoot;

#[derive(Component, Debug)]
struct LoadingBg;

#[derive(Component, Debug)]
struct MainMenuRoot;

/// Main-menu button actions.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum MenuAction {
    Play,
    SelectWorld(TemplateId),
}

#[derive(Component, Debug)]
struct FadeOverlay;

#[derive(Resource, Debug, Clone, Copy, PartialEq)]
enum FadeMode {
    Idle,
    Out { next: AppState, color: Color },
    In { color: Color },
}

/// Full-screen overlay used for eased transitions between screens.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct FadeState {
    progress: f32,
    mode: FadeMode,
}

impl Default for FadeState {
    fn default() -> Self {
        Self {
            progress: 0.0,
            mode: FadeMode::Idle,
        }
    }
}

// Start an eased fade to black, then switch state (see [`update_fade`]).
fn request_transition(fade: &mut FadeState, next: AppState) {
    if fade.mode == FadeMode::Idle {
        crate::log_milestone(&format!("FADE OUT -> {next:?}"));
        fade.progress = 0.0;
        fade.mode = FadeMode::Out {
            next,
            color: Color::BLACK,
        };
    }
}

/// Live bookkeeping for the boot/loading flow.
#[derive(Resource, Debug, Default)]
pub struct FlowTimers {
    boot_entered: f32,
    boot_started: Option<f32>,
    loading_started: f32,
    loading_assets_done: bool,
}

/// Ease-out cubic: fast start, gentle settle.
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Ease-out with overshoot (classic "back" pop): shoots past 1.0 around
/// `t = 0.7` before settling exactly on it.
pub fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

/// Ease-in-out cubic for fades.
pub fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// One coordinate of a cubic Bézier easing curve with endpoints (0, 0) and
/// (1, 1) and control points `(p1, p2)`.
fn cubic_bezier_component(u: f32, p1: f32, p2: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

/// `cubicBezier 0.42 0.0 0.58 1.0` easing from the XML keyframes (CSS
/// `ease-in-out`). Solves the x component for the curve parameter, then
/// evaluates y.
pub fn ease_in_out_bezier(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 || t >= 1.0 {
        return t;
    }
    let (x1, y1, x2, y2) = (0.42, 0.0, 0.58, 1.0);
    let mut lo = 0.0;
    let mut hi = 1.0;
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if cubic_bezier_component(mid, x1, x2) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    cubic_bezier_component(0.5 * (lo + hi), y1, y2)
}

/// Eased interpolation between two keyframes (`start <= t <= end`).
fn eased_segment(t: f32, start: f32, end: f32, from: f32, to: f32) -> f32 {
    if t <= start {
        return from;
    }
    if t >= end {
        return to;
    }
    let p = (t - start) / (end - start);
    from + (to - from) * ease_in_out_bezier(p)
}

/// Evaluated splash layers at one point on the XML timeline (milliseconds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplashFrame {
    pub background_visible: bool,
    pub monogram_visible: bool,
    pub wordmark_visible: bool,
    /// Wordmark scale relative to its XML base size.
    pub wordmark_scale: Vec2,
    pub wordmark_alpha: f32,
    /// Disc radius in XML pixels (max 1500, which covers the 1080x2400 canvas).
    pub yellow_radius: f32,
    pub white_radius: f32,
    pub black_alpha: f32,
}

/// Evaluate the splash animation from `SBLS.xml` at `ms` milliseconds.
/// Times and keyframe values are taken directly from the scene:
///
/// - background: 0..2007 ms;
/// - SL monogram: 0..2083 ms, static;
/// - wordmark: 375..2120 ms; keyframes at 379/522/646/667 ms (scale and
///   opacity, `ease-in-out`);
/// - yellow disc: radius 0 until 1287 ms, then 600 px at 1391 ms and
///   1500 px at 1494 ms;
/// - white disc: radius 0 until 2012 ms, then 600 px at 2116 ms and
///   1500 px at 2219 ms;
/// - black overlay: opacity 1 at 4 ms, 0.3 at 54 ms, 0 at 129 ms.
pub fn splash_frame(ms: f32) -> SplashFrame {
    let t = ms.clamp(0.0, SPLASH_DURATION_MS);

    let background_visible = t < BACKGROUND_END_MS;
    let monogram_visible = t < MONOGRAM_END_MS;
    let wordmark_visible = (WORDMARK_START_MS..WORDMARK_END_MS).contains(&t);

    // Wordmark scale keyframes: (379: 0,0), (522: 0.505439,0.473421),
    // (646: 1.015834,1.173087), (667: 1.015834,1.008591).
    let wordmark_scale = if t <= 379.0 {
        Vec2::ZERO
    } else if t < 522.0 {
        Vec2::new(
            eased_segment(t, 379.0, 522.0, 0.0, 0.505439),
            eased_segment(t, 379.0, 522.0, 0.0, 0.473421),
        )
    } else if t < 646.0 {
        Vec2::new(
            eased_segment(t, 522.0, 646.0, 0.505439, 1.015834),
            eased_segment(t, 522.0, 646.0, 0.473421, 1.173087),
        )
    } else if t < 667.0 {
        Vec2::new(1.015834, eased_segment(t, 646.0, 667.0, 1.173087, 1.008591))
    } else {
        Vec2::new(1.015834, 1.008591)
    };
    // Wordmark opacity keyframes: (379: 0), (522: 0.4), (667: 1.0).
    let wordmark_alpha = if t <= 379.0 {
        0.0
    } else if t < 522.0 {
        eased_segment(t, 379.0, 522.0, 0.0, 0.4)
    } else if t < 667.0 {
        eased_segment(t, 522.0, 667.0, 0.4, 1.0)
    } else {
        1.0
    };

    // Yellow disc: 0 -> 600 px at 1391 ms -> 1500 px at 1494 ms.
    let yellow_radius = if t <= 1287.0 {
        0.0
    } else if t < 1391.0 {
        eased_segment(t, 1287.0, 1391.0, 0.0, 600.0)
    } else if t < 1494.0 {
        eased_segment(t, 1391.0, 1494.0, 600.0, 1500.0)
    } else {
        XML_CIRCLE_MAX_RADIUS
    };
    // White disc: 0 -> 600 px at 2116 ms -> 1500 px at 2219 ms.
    let white_radius = if t <= 2012.0 {
        0.0
    } else if t < 2116.0 {
        eased_segment(t, 2012.0, 2116.0, 0.0, 600.0)
    } else if t < 2219.0 {
        eased_segment(t, 2116.0, 2219.0, 600.0, 1500.0)
    } else {
        XML_CIRCLE_MAX_RADIUS
    };

    // Black overlay: opacity 1 at 4 ms, 0.3 at 54 ms, 0 at 129 ms.
    let black_alpha = if t >= BLACK_END_MS {
        0.0
    } else if t <= 4.0 {
        1.0
    } else if t < 54.0 {
        eased_segment(t, 4.0, 54.0, 1.0, 0.3)
    } else if t < 129.0 {
        eased_segment(t, 54.0, 129.0, 0.3, 0.0)
    } else {
        0.0
    };

    SplashFrame {
        background_visible,
        monogram_visible,
        wordmark_visible,
        wordmark_scale,
        wordmark_alpha,
        yellow_radius,
        white_radius,
        black_alpha,
    }
}

/// Screen-space layout of the XML scene layers. `circle_scale` converts an
/// XML disc radius into screen pixels, enlarged when needed so the final
/// disc always covers the whole window on any aspect ratio.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplashLayout {
    pub background_size: Vec2,
    pub monogram_center: Vec2,
    pub monogram_size: Vec2,
    pub wordmark_center: Vec2,
    pub wordmark_size: Vec2,
    pub circle_center: Vec2,
    pub circle_scale: f32,
}

/// Fit `image` inside `container` keeping aspect ratio (letterbox).
pub fn contain_size(container: Vec2, image: Vec2) -> Vec2 {
    let scale = (container.x / image.x).min(container.y / image.y);
    image * scale.max(0.0)
}

/// Scale `image` to cover `container` keeping aspect ratio (may overflow).
pub fn cover_size(container: Vec2, image: Vec2) -> Vec2 {
    let scale = (container.x / image.x).max(container.y / image.y);
    image * scale.max(0.0)
}

/// Map the portrait XML composition (1080x2400) onto the current window.
///
/// Landscape windows keep the XML element pixel sizes at 1080 px tall
/// (`min(window.x, window.y) / 1080`), placing the monogram and disc centre
/// at 35% height and the wordmark at 73% height, matching the supplied
/// 2400x1080 loading artwork. Portrait windows keep the XML's fractional
/// positions (`590/1080`, `1085/2400`, etc.), with the wordmark nudged down
/// only if an unusually short portrait window would make it overlap the
/// monogram.
pub fn splash_layout(window: Vec2) -> SplashLayout {
    let unit = window.min_element() / 1080.0;
    let background_size = cover_size(window, XML_BACKGROUND_SIZE);
    let monogram_size = XML_MONOGRAM_SIZE * unit;
    let wordmark_size = XML_WORDMARK_SIZE * unit;
    let cover_radius = |center: Vec2| {
        let dx = center.x.max(window.x - center.x);
        let dy = center.y.max(window.y - center.y);
        (dx * dx + dy * dy).sqrt()
    };

    let (monogram_center, wordmark_center, circle_center) = if window.x >= window.y {
        let center_x = window.x * 0.5;
        let monogram_center = Vec2::new(center_x, window.y * 0.35);
        let wordmark_center = Vec2::new(center_x, window.y * 0.73);
        (monogram_center, wordmark_center, monogram_center)
    } else {
        let monogram_center = Vec2::new(
            window.x * (XML_MONOGRAM_CENTER.x / XML_BACKGROUND_SIZE.x),
            window.y * (XML_MONOGRAM_CENTER.y / XML_BACKGROUND_SIZE.y),
        );
        let mut wordmark_center = Vec2::new(
            window.x * (XML_WORDMARK_CENTER.x / XML_BACKGROUND_SIZE.x),
            window.y * (XML_WORDMARK_CENTER.y / XML_BACKGROUND_SIZE.y),
        );
        // Keep the wordmark clear of the monogram even at the peak vertical
        // pop scale (1.173) on squat portrait windows.
        let gap = (monogram_size.y + wordmark_size.y * 1.173087) * 0.5 + window.y * 0.02;
        let min_y = monogram_center.y + gap;
        let max_y = window.y - wordmark_size.y * 1.173087 * 0.5 - window.y * 0.02;
        if min_y <= max_y {
            wordmark_center.y = wordmark_center.y.clamp(min_y, max_y);
        }
        let circle_center = Vec2::new(
            window.x * (XML_CIRCLE_CENTER.x / XML_BACKGROUND_SIZE.x),
            window.y * (XML_CIRCLE_CENTER.y / XML_BACKGROUND_SIZE.y),
        );
        (monogram_center, wordmark_center, circle_center)
    };

    let cover = cover_radius(circle_center) + 2.0 * unit.max(0.5);
    let circle_scale = (XML_CIRCLE_MAX_RADIUS * unit).max(cover) / XML_CIRCLE_MAX_RADIUS;

    SplashLayout {
        background_size,
        monogram_center,
        monogram_size,
        wordmark_center,
        wordmark_size,
        circle_center,
        circle_scale,
    }
}

pub struct LoadingPlugin;

impl Plugin for LoadingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BootConfig>()
            .init_resource::<SplashAssets>()
            .init_resource::<FlowTimers>()
            .init_resource::<FadeState>()
            .add_observer(on_menu_action)
            .add_systems(Startup, spawn_fade_overlay)
            .add_systems(
                OnEnter(AppState::Boot),
                (pause_virtual_time, begin_boot, spawn_boot_screen).chain(),
            )
            .add_systems(
                OnEnter(AppState::Loading),
                (pause_virtual_time, begin_loading, spawn_loading_screen).chain(),
            )
            .add_systems(OnEnter(AppState::MainMenu), spawn_main_menu)
            .add_systems(
                OnEnter(AppState::Playing),
                (resume_virtual_time, write_alive_marker),
            )
            .add_systems(
                Update,
                (
                    update_fade,
                    update_boot.run_if(in_state(AppState::Boot)),
                    update_loading.run_if(in_state(AppState::Loading)),
                )
                    .in_set(GameSet::Ui),
            );
    }
}

fn pause_virtual_time(mut time: ResMut<Time<Virtual>>) {
    time.pause();
}

fn resume_virtual_time(mut time: ResMut<Time<Virtual>>) {
    time.unpause();
}

/// Mark that gameplay was reached, so the Java entry screen knows the
/// previous launch succeeded and resets its crash-attempt counter. Best
/// effort: silently does nothing when the external dir is unavailable.
fn write_alive_marker() {
    crate::log_milestone("STATE Playing");
    let Ok(storage) = std::env::var("EXTERNAL_STORAGE") else {
        return;
    };
    let path = std::path::PathBuf::from(storage)
        .join("Android/data/dev.itsthazg.studlume/files/rust-alive.log");
    let _ = std::fs::write(path, "alive\n");
}

fn spawn_fade_overlay(mut commands: Commands) {
    commands.spawn((
        Name::new("Fade Overlay"),
        FadeOverlay,
        GlobalZIndex(1000),
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.0)),
    ));
}

fn with_alpha(color: Color, alpha: f32) -> Color {
    let srgb = color.to_srgba();
    Color::srgba(srgb.red, srgb.green, srgb.blue, alpha)
}

fn update_fade(
    time: Res<Time<Real>>,
    config: Res<BootConfig>,
    mut fade: ResMut<FadeState>,
    mut next_state: ResMut<NextState<AppState>>,
    mut overlay: Query<&mut BackgroundColor, With<FadeOverlay>>,
) {
    let dt = time.delta_secs();
    let step = dt / config.fade_secs.max(0.01);
    let color = match fade.mode {
        FadeMode::Idle => Color::srgba(0.0, 0.0, 0.0, 0.0),
        FadeMode::Out { next, color } => {
            fade.progress = (fade.progress + step).clamp(0.0, 1.0);
            if fade.progress >= 1.0 {
                crate::log_milestone(&format!("FADE DONE -> {next:?}"));
                next_state.set(next);
                fade.mode = FadeMode::In { color };
                fade.progress = 0.0;
                with_alpha(color, 1.0)
            } else {
                with_alpha(color, ease_in_out_cubic(fade.progress))
            }
        }
        FadeMode::In { color } => {
            fade.progress = (fade.progress + step).clamp(0.0, 1.0);
            if fade.progress >= 1.0 {
                fade.mode = FadeMode::Idle;
                with_alpha(color, 0.0)
            } else {
                with_alpha(color, 1.0 - ease_in_out_cubic(fade.progress))
            }
        }
    };
    if let Ok(mut background) = overlay.single_mut() {
        background.0 = color;
    }
}

fn begin_boot(time: Res<Time<Real>>, mut timers: ResMut<FlowTimers>) {
    crate::log_milestone("STATE Boot");
    timers.boot_entered = time.elapsed().as_secs_f32();
    timers.boot_started = None;
}

fn splash_asset_ready(asset_server: &AssetServer, handle: &Handle<Image>) -> bool {
    matches!(
        asset_server.load_state(handle.id()),
        LoadState::Loaded | LoadState::Failed(_)
    )
}

fn boot_bundle(assets: &SplashAssets) -> impl Bundle {
    (
        Name::new("Boot Splash"),
        BootRoot,
        DespawnOnExit(AppState::Boot),
        GlobalZIndex(900),
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundColor(Color::BLACK),
        children![
            (
                Name::new("Splash Background"),
                SplashLayer::Background,
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
                ImageNode {
                    image: assets.background.clone(),
                    image_mode: NodeImageMode::Stretch,
                    ..default()
                },
            ),
            (
                Name::new("Splash Monogram"),
                SplashLayer::Monogram,
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
                ImageNode {
                    image: assets.monogram.clone(),
                    image_mode: NodeImageMode::Stretch,
                    ..default()
                },
            ),
            (
                Name::new("Splash Wordmark"),
                SplashLayer::Wordmark,
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
                ImageNode {
                    image: assets.wordmark.clone(),
                    image_mode: NodeImageMode::Stretch,
                    ..default()
                },
            ),
            (
                Name::new("Splash Yellow Circle"),
                SplashLayer::YellowCircle,
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BackgroundColor(SPLASH_YELLOW),
            ),
            (
                Name::new("Splash White Circle"),
                SplashLayer::WhiteCircle,
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BackgroundColor(SPLASH_WHITE),
            ),
            (
                Name::new("Splash Black Overlay"),
                SplashLayer::BlackOverlay,
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    top: px(0),
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 1.0)),
            ),
        ],
    )
}

fn spawn_boot_screen(mut commands: Commands, assets: Res<SplashAssets>) {
    commands.spawn(boot_bundle(&assets));
}

fn place_node(node: &mut Node, center: Vec2, size: Vec2, visible: bool) {
    node.display = if visible {
        Display::Flex
    } else {
        Display::None
    };
    node.position_type = PositionType::Absolute;
    node.left = px(center.x - size.x * 0.5);
    node.top = px(center.y - size.y * 0.5);
    node.width = px(size.x.max(0.0));
    node.height = px(size.y.max(0.0));
}

#[allow(clippy::too_many_arguments)]
fn update_boot(
    time: Res<Time<Real>>,
    config: Res<BootConfig>,
    asset_server: Res<AssetServer>,
    assets: Res<SplashAssets>,
    mut timers: ResMut<FlowTimers>,
    mut fade: ResMut<FadeState>,
    mut next_state: ResMut<NextState<AppState>>,
    touches: Res<Touches>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut layers: Query<(
        &SplashLayer,
        &mut Node,
        Option<&mut ImageNode>,
        Option<&mut BackgroundColor>,
    )>,
) {
    let now = time.elapsed().as_secs_f32();

    // Wait briefly for the splash textures so the timeline never starts on
    // blank layers; fall through after SPLASH_ASSET_WAIT_SECS regardless.
    if timers.boot_started.is_none() {
        let ready = splash_asset_ready(&asset_server, &assets.background)
            && splash_asset_ready(&asset_server, &assets.monogram)
            && splash_asset_ready(&asset_server, &assets.wordmark);
        let waited = (now - timers.boot_entered).max(0.0);
        if ready || waited >= SPLASH_ASSET_WAIT_SECS {
            timers.boot_started = Some(now);
            crate::log_milestone(&format!(
                "SPLASH start waited_ms={:.0} assets_ready={ready}",
                waited * 1000.0
            ));
        }
    }
    let Some(started) = timers.boot_started else {
        return;
    };
    let elapsed = (now - started).max(0.0);

    let skipped = elapsed >= config.skip_after_secs
        && (mouse.just_pressed(MouseButton::Left)
            || touches.iter_just_pressed().next().is_some()
            || keys.just_pressed(KeyCode::Space)
            || keys.just_pressed(KeyCode::Enter));
    if fade.mode == FadeMode::Idle && (skipped || elapsed >= config.boot_secs) {
        crate::log_milestone(if skipped {
            "SPLASH skip -> Loading"
        } else {
            "SPLASH done -> Loading"
        });
        // The XML timeline ends on a full white frame, so hand over to the
        // loading artwork with a white overlay that fades away.
        fade.mode = FadeMode::In {
            color: Color::WHITE,
        };
        fade.progress = 0.0;
        next_state.set(AppState::Loading);
    }

    let Ok(window) = window.single() else {
        return;
    };
    let window_size = Vec2::new(window.width(), window.height());
    if window_size.x <= 0.0 || window_size.y <= 0.0 {
        return;
    }
    let layout = splash_layout(window_size);
    let xml_ms =
        (elapsed / config.boot_secs.max(0.01) * SPLASH_DURATION_MS).clamp(0.0, SPLASH_DURATION_MS);
    let frame = splash_frame(xml_ms);

    for (layer, mut node, image, background) in &mut layers {
        match layer {
            SplashLayer::Background => {
                let size = layout.background_size;
                place_node(&mut node, window_size * 0.5, size, frame.background_visible);
            }
            SplashLayer::YellowCircle | SplashLayer::WhiteCircle => {
                let xml_radius = if *layer == SplashLayer::YellowCircle {
                    frame.yellow_radius
                } else {
                    frame.white_radius
                };
                let radius = xml_radius * layout.circle_scale;
                let visible = xml_radius > 0.01;
                place_node(
                    &mut node,
                    layout.circle_center,
                    Vec2::splat(radius * 2.0),
                    visible,
                );
            }
            SplashLayer::Monogram => {
                place_node(
                    &mut node,
                    layout.monogram_center,
                    layout.monogram_size,
                    frame.monogram_visible,
                );
                if let Some(mut image) = image {
                    image.color = Color::WHITE;
                }
            }
            SplashLayer::Wordmark => {
                let size = layout.wordmark_size * frame.wordmark_scale;
                let visible = frame.wordmark_visible
                    && frame.wordmark_alpha > 0.001
                    && size.x > 0.01
                    && size.y > 0.01;
                place_node(&mut node, layout.wordmark_center, size, visible);
                if let Some(mut image) = image {
                    image.color = with_alpha(Color::WHITE, frame.wordmark_alpha);
                }
            }
            SplashLayer::BlackOverlay => {
                node.display = if frame.black_alpha > 0.001 {
                    Display::Flex
                } else {
                    Display::None
                };
                if let Some(mut background) = background {
                    background.0 = Color::srgba(0.0, 0.0, 0.0, frame.black_alpha);
                }
            }
        }
    }
}

fn begin_loading(time: Res<Time<Real>>, mut timers: ResMut<FlowTimers>) {
    crate::log_milestone("STATE Loading");
    timers.loading_started = time.elapsed().as_secs_f32();
    timers.loading_assets_done = false;
}

fn loading_bundle(artwork: Handle<Image>) -> impl Bundle {
    (
        Name::new("Loading Screen"),
        LoadingRoot,
        DespawnOnExit(AppState::Loading),
        GlobalZIndex(900),
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundColor(Color::BLACK),
        children![(
            Name::new("Loading Background"),
            LoadingBg,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            ImageNode {
                image: artwork,
                color: Color::WHITE,
                // Fill the cover-sized node exactly (see splash layers).
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
        )],
    )
}

fn spawn_loading_screen(mut commands: Commands, assets: Res<SplashAssets>) {
    commands.spawn(loading_bundle(assets.loading_landscape.clone()));
    crate::log_milestone("LOADING screen built");
}

#[allow(clippy::too_many_arguments)]
fn update_loading(
    time: Res<Time<Real>>,
    config: Res<BootConfig>,
    asset_server: Res<AssetServer>,
    assets: Res<SplashAssets>,
    mut timers: ResMut<FlowTimers>,
    mut fade: ResMut<FadeState>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut bg: Query<(&mut Node, &mut ImageNode), With<LoadingBg>>,
) {
    let now = time.elapsed().as_secs_f32();
    let elapsed = (now - timers.loading_started).max(0.0);
    let window_size = window
        .single()
        .ok()
        .map(|window| Vec2::new(window.width(), window.height()))
        .filter(|size| size.x > 0.0 && size.y > 0.0);
    let landscape = window_size.is_none_or(|size| size.x >= size.y);
    let (artwork, source_size) = if landscape {
        (&assets.loading_landscape, Vec2::new(2400.0, 1080.0))
    } else {
        (&assets.loading_portrait, Vec2::new(1080.0, 2400.0))
    };

    if !timers.loading_assets_done {
        match asset_server.load_state(artwork.id()) {
            LoadState::Loaded | LoadState::Failed(_) => timers.loading_assets_done = true,
            LoadState::NotLoaded | LoadState::Loading => {}
        }
        if !timers.loading_assets_done && elapsed >= config.timeout_secs {
            timers.loading_assets_done = true;
        }
    }

    if let Some(window_size) = window_size
        && let Ok((mut node, mut image)) = bg.single_mut()
    {
        if image.image != *artwork {
            image.image = artwork.clone();
        }
        let size = cover_size(window_size, source_size);
        let pos = (window_size - size) * 0.5;
        node.width = px(size.x);
        node.height = px(size.y);
        node.left = px(pos.x);
        node.top = px(pos.y);
    }

    if timers.loading_assets_done && elapsed >= config.min_loading_secs {
        // No menu stop: fade straight into the 3D world.
        request_transition(&mut fade, AppState::Playing);
    }
}

fn spawn_main_menu(
    mut commands: Commands,
    registry: Res<TemplateRegistry>,
    current: Res<CurrentTemplate>,
) {
    let worlds: Vec<(TemplateId, &'static str, bool)> = registry
        .definitions()
        .iter()
        .map(|definition| (definition.id, definition.name, definition.id == current.0))
        .collect();
    commands
        .spawn((
            Name::new("Main Menu"),
            MainMenuRoot,
            DespawnOnExit(AppState::MainMenu),
            GlobalZIndex(900),
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.03, 0.08, 0.72)),
        ))
        .with_children(|root| {
            root.spawn((
                Name::new("Menu Title"),
                Pickable::IGNORE,
                Node { ..default() },
                children![text_node("StudLume", 44.0, Color::WHITE)],
            ));
            root.spawn((
                Name::new("Menu Subtitle"),
                Pickable::IGNORE,
                Node {
                    margin: UiRect::top(px(8)),
                    ..default()
                },
                children![text_node(
                    "Thế giới khối sáng tạo của bạn",
                    16.0,
                    Color::srgba(1.0, 1.0, 1.0, 0.75)
                )],
            ));
            root.spawn(play_button());
            root.spawn((
                Name::new("World Picker Label"),
                Pickable::IGNORE,
                Node {
                    margin: UiRect::top(px(20)),
                    ..default()
                },
                children![text_node(
                    "Chọn thế giới",
                    13.0,
                    Color::srgba(1.0, 1.0, 1.0, 0.7)
                )],
            ));
            root.spawn((
                Name::new("World Picker"),
                Pickable::IGNORE,
                Node {
                    width: px(320),
                    margin: UiRect::top(px(8)),
                    flex_direction: FlexDirection::Row,
                    column_gap: px(6),
                    ..default()
                },
            ))
            .with_children(|row| {
                for (id, name, selected) in &worlds {
                    spawn_world_button(row, *id, name, *selected);
                }
            });
            root.spawn((
                Name::new("Menu Hint"),
                Pickable::IGNORE,
                Node {
                    margin: UiRect::top(px(18)),
                    ..default()
                },
                children![text_node(
                    "Di chuyển: cần trái / WASD • Nhảy: nút JUMP / Space",
                    13.0,
                    Color::srgba(1.0, 1.0, 1.0, 0.55)
                )],
            ));
        });
}

/// World picker buttons: secondary look with a blue selected state (same
/// treatment as the pause-menu world row).
const WORLD_MENU_BUTTON: ButtonColors = ButtonColors::selectable(
    Color::srgba(1.0, 1.0, 1.0, 0.08),
    Color::srgba(1.0, 1.0, 1.0, 0.17),
    Color::srgba(1.0, 1.0, 1.0, 0.25),
    Color::srgba(0.16, 0.42, 0.82, 0.92),
    Color::srgba(1.0, 1.0, 1.0, 0.10),
    Color::srgba(1.0, 1.0, 1.0, 0.26),
    Color::srgba(1.0, 1.0, 1.0, 0.34),
    Color::srgb(0.48, 0.72, 1.0),
);

fn spawn_world_button(
    row: &mut ChildSpawnerCommands,
    id: TemplateId,
    name: &'static str,
    selected: bool,
) {
    let colors = WORLD_MENU_BUTTON;
    let background = if selected {
        colors.selected.unwrap_or(colors.normal)
    } else {
        colors.normal
    };
    let border = if selected {
        colors.border_selected.unwrap_or(colors.border_normal)
    } else {
        colors.border_normal
    };
    let mut button = row.spawn((
        Name::new(format!("Menu World Button - {name}")),
        Button,
        ActivateOnPress,
        bevy::picking::hover::Hovered::default(),
        MenuAction::SelectWorld(id),
        colors,
        Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            min_width: px(0),
            height: px(38),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            padding: UiRect::horizontal(px(4)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(9)),
            ..default()
        },
        BackgroundColor(background),
        BorderColor::all(border),
        children![text_node(name, 12.5, Color::WHITE)],
    ));
    if selected {
        button.insert(ButtonSelected);
    }
}

fn play_button() -> impl Bundle {
    let colors = ButtonColors::simple(
        Color::srgba(0.10, 0.55, 0.85, 0.95),
        Color::srgba(0.16, 0.68, 1.0, 1.0),
        Color::srgba(0.06, 0.42, 0.70, 1.0),
        Color::srgba(1.0, 1.0, 1.0, 0.35),
        Color::srgba(1.0, 1.0, 1.0, 0.55),
        Color::srgba(1.0, 1.0, 1.0, 0.7),
    );
    (
        Name::new("Play Button"),
        Button,
        ActivateOnPress,
        bevy::picking::hover::Hovered::default(),
        MenuAction::Play,
        colors,
        Node {
            width: px(240),
            height: px(54),
            margin: UiRect::top(px(28)),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(14)),
            ..default()
        },
        BackgroundColor(colors.normal),
        BorderColor::all(colors.border_normal),
        children![text_node("Vào game", 20.0, Color::WHITE)],
    )
}

fn on_menu_action(
    activate: On<Activate>,
    actions: Query<&MenuAction>,
    mut fade: ResMut<FadeState>,
    mut load_requests: MessageWriter<LoadTemplate>,
) {
    let Ok(action) = actions.get(activate.entity) else {
        return;
    };
    match *action {
        MenuAction::Play => request_transition(&mut fade, AppState::Playing),
        MenuAction::SelectWorld(id) => {
            load_requests.write(LoadTemplate(id));
            request_transition(&mut fade, AppState::Playing);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_assets() -> SplashAssets {
        SplashAssets {
            background: Handle::default(),
            monogram: Handle::default(),
            wordmark: Handle::default(),
            loading_landscape: Handle::default(),
            loading_portrait: Handle::default(),
        }
    }

    #[test]
    fn easing_endpoints_and_monotonicity() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert!((ease_out_cubic(1.0) - 1.0).abs() < 1e-6);
        assert!((ease_in_out_cubic(0.0)).abs() < 1e-6);
        assert!((ease_in_out_cubic(1.0) - 1.0).abs() < 1e-6);
        assert!((ease_in_out_cubic(0.5) - 0.5).abs() < 1e-6);
        let mut prev = 0.0;
        for i in 1..=10 {
            let v = ease_out_cubic(i as f32 / 10.0);
            assert!(v >= prev && v <= 1.0);
            prev = v;
        }

        // cubic-bezier(0.42, 0, 0.58, 1): endpoints, symmetry, monotonicity.
        assert!((ease_in_out_bezier(0.0)).abs() < 1e-6);
        assert!((ease_in_out_bezier(1.0) - 1.0).abs() < 1e-6);
        assert!((ease_in_out_bezier(0.5) - 0.5).abs() < 1e-5);
        let mut prev = 0.0;
        for i in 0..=20 {
            let t = i as f32 / 20.0;
            let v = ease_in_out_bezier(t);
            assert!(v + 1e-5 >= prev, "not monotonic at {t}: {v} < {prev}");
            assert!((0.0..=1.0).contains(&v));
            let mirrored = 1.0 - ease_in_out_bezier(1.0 - t);
            assert!(
                (v - mirrored).abs() < 1e-3,
                "asymmetric at {t}: {v} vs {mirrored}"
            );
            prev = v;
        }
    }

    #[test]
    fn splash_timeline_matches_xml_keyframes() {
        // Scene opens on black over the background and SL monogram; the
        // wordmark has not started until 375 ms.
        let f = splash_frame(0.0);
        assert!(f.background_visible && f.monogram_visible && !f.wordmark_visible);
        assert_eq!(f.black_alpha, 1.0);
        assert_eq!((f.yellow_radius, f.white_radius), (0.0, 0.0));

        // Black overlay: 1 at 4 ms, 0.3 at 54 ms, 0 at 129 ms.
        let f = splash_frame(20.0);
        assert!(f.black_alpha > 0.3 && f.black_alpha < 1.0);
        assert!((splash_frame(54.0).black_alpha - 0.3).abs() < 1e-5);
        assert_eq!(splash_frame(132.0).black_alpha, 0.0);

        // Wordmark starts at 375 ms; scale/opacity keyframes at 379, 522,
        // 646 and 667 ms.
        assert!(!splash_frame(374.0).wordmark_visible);
        let f = splash_frame(375.0);
        assert!(f.wordmark_visible);
        assert_eq!(f.wordmark_alpha, 0.0);
        assert_eq!(f.wordmark_scale, Vec2::ZERO);
        let f = splash_frame(522.0);
        assert!((f.wordmark_scale.x - 0.505439).abs() < 1e-4);
        assert!((f.wordmark_scale.y - 0.473421).abs() < 1e-4);
        assert!((f.wordmark_alpha - 0.4).abs() < 1e-4);
        let f = splash_frame(646.0);
        assert!((f.wordmark_scale.x - 1.015834).abs() < 1e-4);
        assert!((f.wordmark_scale.y - 1.173087).abs() < 1e-4);
        // Opacity is still easing from 0.4 (522 ms) to 1.0 (667 ms).
        assert!(f.wordmark_alpha > 0.9 && f.wordmark_alpha < 1.0);
        let f = splash_frame(667.0);
        assert!((f.wordmark_scale.x - 1.015834).abs() < 1e-4);
        assert!((f.wordmark_scale.y - 1.008591).abs() < 1e-4);
        assert_eq!(f.wordmark_alpha, 1.0);
        // Hold after the pop-in.
        let f = splash_frame(1000.0);
        assert_eq!(f.wordmark_scale, Vec2::new(1.015834, 1.008591));
        assert_eq!(f.wordmark_alpha, 1.0);

        // Yellow disc: 0 until 1287 ms, 600 px at 1391 ms, 1500 px at 1494 ms.
        assert_eq!(splash_frame(1287.0).yellow_radius, 0.0);
        assert!((splash_frame(1391.0).yellow_radius - 600.0).abs() < 1e-3);
        assert!((splash_frame(1494.0).yellow_radius - 1500.0).abs() < 1e-3);
        assert_eq!(splash_frame(1800.0).yellow_radius, 1500.0);
        let mid = splash_frame(1339.0).yellow_radius;
        assert!(mid > 200.0 && mid < 400.0, "eased midpoint: {mid}");

        // White disc: 0 until 2012 ms, 600 px at 2116 ms, 1500 px at 2219 ms.
        assert_eq!(splash_frame(2012.0).white_radius, 0.0);
        assert!((splash_frame(2116.0).white_radius - 600.0).abs() < 1e-3);
        assert!((splash_frame(2219.0).white_radius - 1500.0).abs() < 1e-3);
        assert_eq!(splash_frame(2257.0).white_radius, 1500.0);

        // Layer trim points from the XML.
        assert!(splash_frame(2006.0).background_visible);
        assert!(!splash_frame(2007.0).background_visible);
        assert!(splash_frame(2082.0).monogram_visible);
        assert!(!splash_frame(2083.0).monogram_visible);
        assert!(splash_frame(2119.0).wordmark_visible);
        assert!(!splash_frame(2120.0).wordmark_visible);
        // Final frame is a full white field (no logo layers, alpha 0 black).
        let end = splash_frame(SPLASH_DURATION_MS);
        assert!(!end.background_visible && !end.monogram_visible && !end.wordmark_visible);
        assert_eq!(end.black_alpha, 0.0);
        assert_eq!(end.white_radius, 1500.0);
    }

    #[test]
    fn splash_layout_matches_xml_in_portrait() {
        let window = Vec2::new(1080.0, 2400.0);
        let layout = splash_layout(window);
        assert!((layout.monogram_center.x - 590.0).abs() < 1e-3);
        assert!((layout.monogram_center.y - 1085.0).abs() < 1e-3);
        assert!((layout.monogram_size.x - 365.384).abs() < 1e-3);
        assert!((layout.monogram_size.y - 319.373).abs() < 1e-3);
        assert!((layout.wordmark_center.x - 580.0).abs() < 1e-3);
        assert!((layout.wordmark_center.y - 1480.0).abs() < 1e-3);
        assert!((layout.wordmark_size.x - 807.219).abs() < 1e-3);
        assert!((layout.wordmark_size.y - 242.913).abs() < 1e-3);
        assert!((layout.circle_center.x - 540.0).abs() < 1e-3);
        assert!((layout.circle_center.y - 1040.0).abs() < 1e-3);
        assert!((layout.circle_scale - 1.0).abs() < 1e-3);
        assert!(layout.background_size.x >= window.x && layout.background_size.y >= window.y);

        // On the final frame the white disc reaches every corner.
        let end = splash_frame(SPLASH_DURATION_MS);
        let radius = end.white_radius * layout.circle_scale;
        let far = (layout.circle_center - Vec2::ZERO)
            .max(window - layout.circle_center)
            .length();
        assert!(radius >= far, "white disc {radius} must cover {far}");
    }

    #[test]
    fn splash_layout_fits_landscape_and_covers_any_aspect() {
        for window in [
            Vec2::new(2400.0, 1080.0),
            Vec2::new(1280.0, 720.0),
            Vec2::new(3440.0, 1080.0),
        ] {
            let layout = splash_layout(window);
            assert!(layout.background_size.x >= window.x);
            assert!(layout.background_size.y >= window.y);
            // Centred composition: monogram above wordmark, both inside.
            assert!((layout.monogram_center.x - window.x * 0.5).abs() < 1e-3);
            assert!((layout.wordmark_center.x - window.x * 0.5).abs() < 1e-3);
            assert!(layout.monogram_center.y < layout.wordmark_center.y);
            assert!(layout.monogram_center.y - layout.monogram_size.y * 0.5 > 0.0);
            assert!(layout.wordmark_center.y + layout.wordmark_size.y * 1.173087 * 0.5 < window.y);
            // Wordmark pop stays clear of the monogram at peak scale.
            assert!(
                layout.monogram_center.y + layout.monogram_size.y * 0.5
                    < layout.wordmark_center.y - layout.wordmark_size.y * 1.173087 * 0.5
            );

            // The final white disc covers the entire window on every aspect.
            let end = splash_frame(SPLASH_DURATION_MS);
            let radius = end.white_radius * layout.circle_scale;
            let far = (layout.circle_center - Vec2::ZERO)
                .max(window - layout.circle_center)
                .length();
            assert!(
                radius >= far,
                "disc radius {radius} must cover corner distance {far} for {window:?}"
            );
        }
    }

    #[test]
    fn boot_splash_has_six_xml_layers_and_no_text() {
        let mut world = World::new();
        let root = world.spawn(boot_bundle(&test_assets())).id();
        assert_eq!(world.query::<&ImageNode>().iter(&world).count(), 3);
        assert_eq!(world.query::<&Text>().iter(&world).count(), 0);
        assert_eq!(world.query::<&SplashLayer>().iter(&world).count(), 6);
        let children = world
            .entity(root)
            .get::<Children>()
            .expect("splash root has children");
        let order: Vec<SplashLayer> = children
            .iter()
            .map(|child| *world.get::<SplashLayer>(child).expect("layer marker"))
            .collect();
        assert_eq!(
            order,
            vec![
                SplashLayer::Background,
                SplashLayer::Monogram,
                SplashLayer::Wordmark,
                SplashLayer::YellowCircle,
                SplashLayer::WhiteCircle,
                SplashLayer::BlackOverlay,
            ],
            "draw order must match the XML element order (first = back)"
        );
    }

    #[test]
    fn loading_screen_shows_one_artwork_and_no_text() {
        let mut world = World::new();
        let root = world.spawn(loading_bundle(Handle::default())).id();
        assert_eq!(world.query::<&ImageNode>().iter(&world).count(), 1);
        assert_eq!(world.query::<&Text>().iter(&world).count(), 0);
        assert_eq!(
            world.entity(root).get::<Children>().map(Children::len),
            Some(1)
        );
    }

    #[test]
    fn default_config_matches_spec_timings() {
        let config = BootConfig::default();
        assert_eq!(config.boot_secs, SPLASH_DURATION_SECS);
        assert!((config.boot_secs - 2.257).abs() < 1e-6);
        // Splash plus minimum loading stays around three seconds in total,
        // then the gradual fade hands over to gameplay.
        let total = config.boot_secs + config.min_loading_secs;
        assert!((2.7..=3.3).contains(&total), "total={total}");
        assert!(config.skip_after_secs < config.boot_secs);
        assert!(config.fade_secs >= 0.4);
    }
}
