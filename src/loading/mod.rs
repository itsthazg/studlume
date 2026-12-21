//! Boot splash, loading screen and main menu flow.
//!
//! The startup flow is `Boot -> Loading -> Playing`: opening the app goes
//! straight through the boot splash and loading screen into the 3D world
//! with no button presses. The boot and loading screens are full-screen
//! layers spawned on state entry and despawned on exit, cross-faded through
//! a shared black overlay. Both show only the background artwork: no
//! loading bar, status/tip/error text, skip hint, glow overlay or particles.
//! A main-menu screen also exists (world picker and play button) but is no
//! longer on the startup path. Virtual time stays paused until `Playing`,
//! when the HUD and gameplay start.
//!
//! The loading screen still waits on real work rather than a fake bar: the
//! asynchronous logo texture load through the asset server and a minimum
//! display time. A failed or stuck asset load is abandoned after
//! [`BootConfig::timeout_secs`] so startup always continues. Tune timings
//! through [`BootConfig`].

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

/// Full-resolution boot artwork (1080x2400 portrait, black background).
pub const LOGO_FULL_PATH: &str = "studlume/boot_logo.png";
/// Half-resolution boot artwork for weak devices and small windows.
pub const LOGO_SMALL_PATH: &str = "studlume/boot_logo_small.png";
/// Aspect ratio shared by both logo variants.
pub const LOGO_ASPECT: Vec2 = Vec2::new(1080.0, 2400.0);

/// Tunable timings and styling for the boot/loading/menu flow.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct BootConfig {
    /// How long the boot splash stays up (seconds).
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
    /// Use the full-resolution boot artwork for both screens. Disable to
    /// fall back to the half-resolution variant on weak devices.
    pub use_full_logo: bool,
}

impl Default for BootConfig {
    fn default() -> Self {
        Self {
            boot_secs: 1.5,
            skip_after_secs: 0.7,
            fade_secs: 0.5,
            min_loading_secs: 0.7,
            timeout_secs: 10.0,
            use_full_logo: true,
        }
    }
}

/// Handle of the boot logo texture, loaded while plugins are built so the
/// first `OnEnter(Boot)` (which runs before `Startup`) already has it.
#[derive(Resource, Debug, Clone)]
pub struct BootLogoHandle {
    pub image: Handle<Image>,
    /// Sub-rectangle of the artwork holding the glow, cube and wordmark.
    /// Landscape windows show only this region so the logo stays large
    /// without cropping the wordmark.
    pub landscape_rect: Rect,
}

impl FromWorld for BootLogoHandle {
    fn from_world(world: &mut World) -> Self {
        // Both the boot splash and the loading background use the full
        // icon_boot artwork; the small variant is only a weak-device fallback.
        let (path, landscape_rect) = if world.resource::<BootConfig>().use_full_logo {
            // Measured content bounds of boot_logo.png (1080x2400).
            // `Rect` stores min/max corners.
            (LOGO_FULL_PATH, Rect::new(0.0, 530.0, 1080.0, 1840.0))
        } else {
            // Same region in boot_logo_small.png (540x1200).
            (LOGO_SMALL_PATH, Rect::new(0.0, 200.0, 540.0, 1022.0))
        };
        let asset_server = world.resource::<AssetServer>();
        Self {
            image: asset_server.load::<Image>(path),
            landscape_rect,
        }
    }
}

#[derive(Component, Debug)]
struct BootRoot;

#[derive(Component, Debug)]
struct BootLogoImg;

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
    Out { next: AppState },
    In,
}

/// Full-screen black overlay used for eased transitions between screens.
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

/// Start an eased fade to black, then switch state (see [`update_fade`]).
fn request_transition(fade: &mut FadeState, next: AppState) {
    if fade.mode == FadeMode::Idle {
        crate::log_milestone(&format!("FADE OUT -> {next:?}"));
        fade.progress = 0.0;
        fade.mode = FadeMode::Out { next };
    }
}

/// Live bookkeeping for the boot/loading flow.
#[derive(Resource, Debug, Default)]
pub struct FlowTimers {
    boot_started: f32,
    loading_started: f32,
    logo_done: bool,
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

/// Boot splash animation ("scale + fade": the logo pops in, then zooms
/// away): returns `(scale, alpha)` for the boot artwork at `elapsed`
/// seconds into a splash lasting `boot_secs`.
///
/// - Pop-in (`0..BOOT_POP_SECS`): scale eases from [`BOOT_POP_START_SCALE`]
///   to 1.0 with an overshoot past 1.0, alpha fades in.
/// - Hold: scale 1.0, alpha 1.0.
/// - Zoom-away (last [`BOOT_ZOOM_SECS`]): scale grows to
///   [`BOOT_ZOOM_END_SCALE`] with an ease-in while alpha fades to 0, so
///   the artwork has zoomed off-screen by the time the shared fade
///   overlay hands over to the loading screen.
pub const BOOT_POP_SECS: f32 = 0.45;
/// Duration of the closing zoom-away phase of the boot splash.
pub const BOOT_ZOOM_SECS: f32 = 0.5;
/// Artwork scale at the very first frame of the pop-in.
pub const BOOT_POP_START_SCALE: f32 = 0.7;
/// Artwork scale at the end of the zoom-away (fully faded by then).
pub const BOOT_ZOOM_END_SCALE: f32 = 1.45;

pub fn boot_logo_transform(elapsed: f32, boot_secs: f32) -> (f32, f32) {
    let zoom_start = (boot_secs - BOOT_ZOOM_SECS).max(BOOT_POP_SECS);
    if elapsed >= zoom_start {
        let p = ((elapsed - zoom_start) / BOOT_ZOOM_SECS.max(f32::EPSILON)).clamp(0.0, 1.0);
        let scale = 1.0 + (BOOT_ZOOM_END_SCALE - 1.0) * p * p * p;
        let alpha = 1.0 - p * p;
        (scale, alpha.clamp(0.0, 1.0))
    } else if elapsed <= BOOT_POP_SECS {
        let p = (elapsed / BOOT_POP_SECS).clamp(0.0, 1.0);
        let scale = BOOT_POP_START_SCALE + (1.0 - BOOT_POP_START_SCALE) * ease_out_back(p);
        (scale, ease_out_cubic(p))
    } else {
        (1.0, 1.0)
    }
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

/// Size and optional source rectangle for the boot artwork.
///
/// Portrait windows fill the screen with the whole artwork (cover). In
/// landscape the artwork is cropped to [`BootLogoHandle::landscape_rect`]
/// and fitted inside the window, so the wordmark is never cut off and the
/// logo does not shrink to a narrow strip.
pub fn artwork_layout(window: Vec2, full: Vec2, landscape_rect: Rect) -> (Vec2, Option<Rect>) {
    if window.x > window.y {
        let crop = Vec2::new(landscape_rect.width(), landscape_rect.height());
        (contain_size(window, crop), Some(landscape_rect))
    } else {
        (cover_size(window, full), None)
    }
}

pub struct LoadingPlugin;

impl Plugin for LoadingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BootConfig>()
            .init_resource::<BootLogoHandle>()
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

fn update_fade(
    time: Res<Time<Real>>,
    config: Res<BootConfig>,
    mut fade: ResMut<FadeState>,
    mut next_state: ResMut<NextState<AppState>>,
    mut overlay: Query<&mut BackgroundColor, With<FadeOverlay>>,
) {
    let dt = time.delta_secs();
    let step = dt / config.fade_secs.max(0.01);
    let alpha = match fade.mode {
        FadeMode::Idle => 0.0,
        FadeMode::Out { next } => {
            fade.progress = (fade.progress + step).clamp(0.0, 1.0);
            if fade.progress >= 1.0 {
                crate::log_milestone(&format!("FADE DONE -> {next:?}"));
                next_state.set(next);
                fade.mode = FadeMode::In;
                fade.progress = 0.0;
                1.0
            } else {
                ease_in_out_cubic(fade.progress)
            }
        }
        FadeMode::In => {
            fade.progress = (fade.progress + step).clamp(0.0, 1.0);
            let value = 1.0 - ease_in_out_cubic(fade.progress);
            if fade.progress >= 1.0 {
                fade.mode = FadeMode::Idle;
                0.0
            } else {
                value
            }
        }
    };
    if let Ok(mut color) = overlay.single_mut() {
        color.0 = Color::srgba(0.0, 0.0, 0.0, alpha);
    }
}

fn begin_boot(time: Res<Time<Real>>, mut timers: ResMut<FlowTimers>) {
    crate::log_milestone("STATE Boot");
    timers.boot_started = time.elapsed().as_secs_f32();
}

fn boot_bundle(logo: Handle<Image>) -> impl Bundle {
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
        children![(
            Name::new("Boot Artwork"),
            BootLogoImg,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            // Stretch fills the cover-sized node exactly; Auto mode
            // would re-fit the image inside it and leave black bars.
            ImageNode {
                image: logo,
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
        )],
    )
}

fn spawn_boot_screen(mut commands: Commands, logo: Res<BootLogoHandle>) {
    commands.spawn(boot_bundle(logo.image.clone()));
}

#[allow(clippy::too_many_arguments)]
fn update_boot(
    time: Res<Time<Real>>,
    config: Res<BootConfig>,
    timers: Res<FlowTimers>,
    mut fade: ResMut<FadeState>,
    touches: Res<Touches>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    window: Query<&Window, With<PrimaryWindow>>,
    logo: Res<BootLogoHandle>,
    mut artwork: Query<(&mut Node, &mut ImageNode), With<BootLogoImg>>,
) {
    let now = time.elapsed().as_secs_f32();
    let elapsed = (now - timers.boot_started).max(0.0);

    let skipped = elapsed >= config.skip_after_secs
        && (mouse.just_pressed(MouseButton::Left)
            || touches.iter_just_pressed().next().is_some()
            || keys.just_pressed(KeyCode::Space)
            || keys.just_pressed(KeyCode::Enter));
    if skipped || elapsed >= config.boot_secs {
        request_transition(&mut fade, AppState::Loading);
    }

    let Ok(window) = window.single() else {
        return;
    };
    let window_size = Vec2::new(window.width(), window.height());
    if window_size.x <= 0.0 || window_size.y <= 0.0 {
        return;
    }
    // The boot screen shows only the full artwork, cover-fit so it fills
    // the display in every orientation (landscape crops the black margins).
    // Animation follows the "scale + fade" splash: the logo pops in with
    // an overshoot, holds, then zooms away while fading out over the last
    // half second; the shared fade overlay then hands over to the loading
    // screen. The boot root is black and the artwork background is black,
    // so the smaller-than-cover pop start has no visible edge.
    let (scale, alpha) = boot_logo_transform(elapsed, config.boot_secs);
    let (base, rect) = artwork_layout(window_size, LOGO_ASPECT, logo.landscape_rect);
    let size = base * scale;
    let pos = (window_size - size) / 2.0;
    if let Ok((mut node, mut image)) = artwork.single_mut() {
        node.width = Val::Px(size.x);
        node.height = Val::Px(size.y);
        node.left = Val::Px(pos.x);
        node.top = Val::Px(pos.y);
        image.rect = rect;
        image.color = Color::srgba(1.0, 1.0, 1.0, alpha);
    }
}

fn begin_loading(time: Res<Time<Real>>, mut timers: ResMut<FlowTimers>) {
    crate::log_milestone("STATE Loading");
    timers.loading_started = time.elapsed().as_secs_f32();
    timers.logo_done = false;
}

fn loading_bundle(logo: Handle<Image>) -> impl Bundle {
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
                image: logo,
                color: Color::WHITE,
                // Fill the cover-sized node exactly (see boot screen).
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
        )],
    )
}

fn spawn_loading_screen(mut commands: Commands, logo: Res<BootLogoHandle>) {
    commands.spawn(loading_bundle(logo.image.clone()));
    crate::log_milestone("LOADING screen built");
}

#[allow(clippy::too_many_arguments)]
fn update_loading(
    time: Res<Time<Real>>,
    config: Res<BootConfig>,
    asset_server: Res<AssetServer>,
    logo: Res<BootLogoHandle>,
    mut timers: ResMut<FlowTimers>,
    mut fade: ResMut<FadeState>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut bg: Query<(&mut Node, &mut ImageNode), With<LoadingBg>>,
) {
    let now = time.elapsed().as_secs_f32();
    let elapsed = (now - timers.loading_started).max(0.0);

    if !timers.logo_done {
        match asset_server.load_state(logo.image.id()) {
            LoadState::Loaded | LoadState::Failed(_) => timers.logo_done = true,
            LoadState::NotLoaded | LoadState::Loading => {}
        }
        if !timers.logo_done && elapsed >= config.timeout_secs {
            timers.logo_done = true;
        }
    }

    if let Ok(window) = window.single() {
        let window_size = Vec2::new(window.width(), window.height());
        if window_size.x > 0.0
            && window_size.y > 0.0
            && let Ok((mut node, mut image)) = bg.single_mut()
        {
            let (size, rect) = artwork_layout(window_size, LOGO_ASPECT, logo.landscape_rect);
            let pos = (window_size - size) / 2.0;
            node.width = Val::Px(size.x);
            node.height = Val::Px(size.y);
            node.left = Val::Px(pos.x);
            node.top = Val::Px(pos.y);
            image.rect = rect;
        }
    }

    if timers.logo_done && elapsed >= config.min_loading_secs {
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
    }

    #[test]
    fn boot_logo_pops_then_zooms_away() {
        // Ease-out-back endpoints and overshoot.
        assert_eq!(ease_out_back(0.0), 0.0);
        assert!((ease_out_back(1.0) - 1.0).abs() < 1e-6);
        assert!(ease_out_back(0.7) > 1.05, "pop must overshoot");

        let boot_secs = 1.5;
        // First frame: small and transparent.
        let (scale, alpha) = boot_logo_transform(0.0, boot_secs);
        assert!((scale - BOOT_POP_START_SCALE).abs() < 1e-6);
        assert_eq!(alpha, 0.0);
        // Mid-pop: overshoot past full size while fading in.
        let (scale, alpha) = boot_logo_transform(BOOT_POP_SECS * 0.7, boot_secs);
        assert!(scale > 1.0, "pop overshoot expected, got {scale}");
        assert!(alpha > 0.5 && alpha < 1.0);
        // Hold phase: settled at full size, fully opaque.
        let (scale, alpha) = boot_logo_transform(0.75, boot_secs);
        assert_eq!((scale, alpha), (1.0, 1.0));
        // Zoom-away: grows past full size while fading out, ending faded.
        let (mid_scale, mid_alpha) = boot_logo_transform(boot_secs - 0.25, boot_secs);
        assert!(mid_scale > 1.03 && mid_scale < BOOT_ZOOM_END_SCALE);
        assert!(mid_alpha > 0.0 && mid_alpha < 0.9);
        let (end_scale, end_alpha) = boot_logo_transform(boot_secs, boot_secs);
        assert!((end_scale - BOOT_ZOOM_END_SCALE).abs() < 1e-6);
        assert_eq!(end_alpha, 0.0);
        // Past the end stays clamped.
        let (scale, alpha) = boot_logo_transform(boot_secs + 1.0, boot_secs);
        assert_eq!(alpha, 0.0);
        assert!(scale <= BOOT_ZOOM_END_SCALE + 1e-6);
    }

    #[test]
    fn artwork_layout_fills_portrait_and_keeps_landscape_wordmark() {
        let full = Vec2::new(1080.0, 2400.0);
        let crop = Rect::new(0.0, 530.0, 1080.0, 1840.0);

        // Landscape: fitted to the logo region, never wider than the window.
        let landscape = Vec2::new(2400.0, 1080.0);
        let (size, rect) = artwork_layout(landscape, full, crop);
        assert_eq!(rect, Some(crop));
        assert!((size.x / size.y - crop.width() / crop.height()).abs() < 1e-4);
        assert!(size.x <= landscape.x && size.y <= landscape.y);
        assert!((size.y - landscape.y).abs() < 1e-3);

        // Portrait: full artwork, covering the window.
        let portrait = Vec2::new(600.0, 800.0);
        let (size, rect) = artwork_layout(portrait, full, crop);
        assert_eq!(rect, None);
        assert!((size.x / size.y - full.x / full.y).abs() < 1e-4);
        assert!(size.x >= portrait.x && size.y >= portrait.y);
    }

    #[test]
    fn boot_and_loading_show_only_background_artwork() {
        // The world itself keeps a resource entity, so assert on the spawned
        // screen: exactly one artwork child and no text widgets.
        let mut world = World::new();
        let root = world.spawn(boot_bundle(Handle::default())).id();
        assert_eq!(world.query::<&ImageNode>().iter(&world).count(), 1);
        assert_eq!(world.query::<&Text>().iter(&world).count(), 0);
        assert_eq!(
            world.entity(root).get::<Children>().map(Children::len),
            Some(1)
        );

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
        // Boot plus minimum loading stays around two seconds in total, then
        // the gradual fade hands over to gameplay.
        let total = config.boot_secs + config.min_loading_secs;
        assert!((1.8..=2.6).contains(&total), "total={total}");
        assert!(config.skip_after_secs < config.boot_secs);
        assert!(config.fade_secs >= 0.4);
    }
}
