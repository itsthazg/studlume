//! Boot splash, loading screen and main menu flow.
//!
//! The startup flow is `Boot -> Loading -> Playing`: opening the app goes
//! straight through the boot splash and loading screen into the 3D world
//! with no button presses. The boot and loading screens are full-screen UI
//! layers spawned on state entry and despawned on exit, cross-faded through
//! a shared black overlay. A main-menu screen also exists (world picker and
//! play button) but is no longer on the startup path. Virtual time stays
//! paused until `Playing`, when the HUD and gameplay start.
//!
//! Loading progress is real work, not a timer fake: the counted steps are
//! the asynchronous logo texture load through the asset server, parsing the
//! tips file, the initial template spawn (hooked on entering `Loading` in
//! the templates plugin), and the minimum display time. The shown value
//! eases toward the true fraction so the bar does not jump.
//!
//! Tune timings, colors and effects through [`BootConfig`]; tips live in
//! `assets/studlume/tips.txt` (one per line, `#` lines are ignored).

use std::f32::consts::PI;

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
    lighting::{Lighting, QualityPreset},
    templates::{CurrentTemplate, LoadTemplate, TemplateId, TemplateRegistry},
    ui::{ButtonColors, ButtonSelected, text_node},
};

/// Full-resolution boot artwork (1080x2400 portrait, black background).
pub const LOGO_FULL_PATH: &str = "studlume/boot_logo.png";
/// Half-resolution boot artwork for weak devices and small windows.
pub const LOGO_SMALL_PATH: &str = "studlume/boot_logo_small.png";
/// Aspect ratio shared by both logo variants.
pub const LOGO_ASPECT: Vec2 = Vec2::new(1080.0, 2400.0);

/// Loading tips, compiled in from their own data file so they stay editable
/// without touching code. One tip per line; `#` lines and blanks are skipped.
pub const TIPS_TEXT: &str = include_str!("../../assets/studlume/tips.txt");

/// Parse the tips file content into displayable tip lines.
pub fn parse_tips(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(ToOwned::to_owned)
        .collect()
}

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
    /// After this long a stuck asset load is abandoned (with a notice on
    /// screen) instead of hanging forever (seconds).
    pub timeout_secs: f32,
    /// Seconds each loading tip stays on screen.
    pub tip_rotate_secs: f32,
    /// Number of drifting glow particles on the loading screen.
    pub particle_count: usize,
    /// Manually disable particle/glow effects for weak devices.
    pub low_effects: bool,
    /// Progress bar fill color.
    pub progress_color: Color,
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
            tip_rotate_secs: 4.0,
            particle_count: 18,
            low_effects: false,
            progress_color: Color::srgb(0.25, 0.95, 1.0),
            use_full_logo: true,
        }
    }
}

/// Handle of the boot logo texture, loaded while plugins are built so the
/// first `OnEnter(Boot)` (which runs before `Startup`) already has it.
#[derive(Resource, Debug, Clone)]
pub struct BootLogoHandle(pub Handle<Image>);

impl FromWorld for BootLogoHandle {
    fn from_world(world: &mut World) -> Self {
        // Both the boot splash and the loading background use the full
        // icon_boot artwork; the small variant is only a weak-device fallback.
        let path = if world.resource::<BootConfig>().use_full_logo {
            LOGO_FULL_PATH
        } else {
            LOGO_SMALL_PATH
        };
        let asset_server = world.resource::<AssetServer>();
        Self(asset_server.load::<Image>(path))
    }
}

#[derive(Component, Debug)]
struct BootRoot;

#[derive(Component, Debug)]
struct BootLogoImg;

#[derive(Component, Debug)]
struct BootGlowImg;

#[derive(Component, Debug)]
struct BootSkipHint;

#[derive(Component, Debug)]
struct LoadingRoot;

#[derive(Component, Debug)]
struct LoadingBg;

#[derive(Component, Debug)]
struct LoadingBarTrack;

#[derive(Component, Debug)]
struct LoadingBarFill;

#[derive(Component, Debug)]
struct LoadingStatusText;

#[derive(Component, Debug)]
struct LoadingTipText;

#[derive(Component, Debug)]
struct LoadingPercentText;

#[derive(Component, Debug)]
struct LoadingErrorText;

/// One drifting glow particle on the loading screen.
#[derive(Component, Debug)]
struct Particle {
    velocity: Vec2,
}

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
    displayed_progress: f32,
    logo_done: bool,
    logo_failed: bool,
    tips_done: bool,
    world_done: bool,
    effects_low: bool,
    tips: Vec<String>,
    last_percent: i32,
}

/// Ease-out cubic: fast start, gentle settle.
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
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

/// Frame-rate independent smoothing toward the true loading fraction.
pub fn smooth_progress(current: f32, target: f32, delta_secs: f32) -> f32 {
    let next = current + (target - current) * (1.0 - (-6.0 * delta_secs).exp());
    if (target - next).abs() < 0.001 {
        target
    } else {
        next.clamp(0.0, 1.0)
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
                (
                    pause_virtual_time,
                    begin_loading,
                    mark_world_step,
                    spawn_loading_screen,
                )
                    .chain(),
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
                    update_particles.run_if(in_state(AppState::Loading)),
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

fn spawn_boot_screen(mut commands: Commands, logo: Res<BootLogoHandle>) {
    commands
        .spawn((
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
        ))
        .with_children(|root| {
            root.spawn((
                Name::new("Boot Glow"),
                BootGlowImg,
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
                // Stretch fills the cover-sized node exactly; Auto mode
                // would re-fit the image inside it and leave black bars.
                ImageNode {
                    image: logo.0.clone(),
                    image_mode: NodeImageMode::Stretch,
                    ..default()
                },
            ));
            root.spawn((
                Name::new("Boot Logo"),
                BootLogoImg,
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
                ImageNode {
                    image: logo.0.clone(),
                    image_mode: NodeImageMode::Stretch,
                    ..default()
                },
            ));
            root.spawn((
                Name::new("Boot Skip Hint"),
                BootSkipHint,
                Node {
                    position_type: PositionType::Absolute,
                    bottom: px(28),
                    width: percent(100),
                    ..default()
                },
                children![text_node("Chạm để bỏ qua", 14.0, Color::WHITE)],
            ));
        });
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_boot(
    time: Res<Time<Real>>,
    config: Res<BootConfig>,
    timers: Res<FlowTimers>,
    mut fade: ResMut<FadeState>,
    touches: Res<Touches>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut logo: Query<(&mut Node, &mut ImageNode), (With<BootLogoImg>, Without<BootGlowImg>)>,
    mut glow: Query<(&mut Node, &mut ImageNode), (With<BootGlowImg>, Without<BootLogoImg>)>,
    mut hint: Query<&mut TextColor, With<BootSkipHint>>,
) {
    let now = time.elapsed().as_secs_f32();
    let elapsed = (now - timers.boot_started).max(0.0);
    let t = (elapsed / config.boot_secs.max(0.01)).clamp(0.0, 1.0);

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
    // The boot screen is the full icon_boot artwork, cover-fit so it fills
    // the display without distortion (overflow is cropped by the viewport).
    // The shared fade overlay handles the transition to the loading screen,
    // so the artwork stays fully opaque until that overlay covers it instead
    // of fading to black early.
    let fade_in = ease_out_cubic((elapsed / (config.boot_secs * 0.45).max(0.01)).clamp(0.0, 1.0));
    let alpha = fade_in;
    // Start slightly zoomed in so the artwork covers the whole screen at
    // every moment of the animation, then settle to the exact cover size.
    let scale = 1.06 - 0.06 * fade_in;
    let size = cover_size(window_size, LOGO_ASPECT) * scale;
    let pos = (window_size - size) / 2.0;

    if let Ok((mut node, mut image)) = logo.single_mut() {
        node.width = Val::Px(size.x);
        node.height = Val::Px(size.y);
        node.left = Val::Px(pos.x);
        node.top = Val::Px(pos.y);
        image.color = Color::srgba(1.0, 1.0, 1.0, alpha);
    }
    if let Ok((mut node, mut image)) = glow.single_mut() {
        let glow_size = size * 1.03;
        let glow_pos = (window_size - glow_size) / 2.0;
        node.width = Val::Px(glow_size.x);
        node.height = Val::Px(glow_size.y);
        node.left = Val::Px(glow_pos.x);
        node.top = Val::Px(glow_pos.y);
        let pulse = 0.75 + 0.25 * (now * PI * 2.0 / 2.2).sin();
        image.color = Color::srgba(0.4, 0.9, 1.0, 0.35 * fade_in * pulse);
    }
    if let Ok(mut hint_color) = hint.single_mut() {
        let show = elapsed >= config.skip_after_secs && t < 0.8;
        hint_color.0 = Color::srgba(1.0, 1.0, 1.0, if show { 0.55 } else { 0.0 });
    }
}

fn begin_loading(
    time: Res<Time<Real>>,
    config: Res<BootConfig>,
    lighting: Res<Lighting>,
    mut timers: ResMut<FlowTimers>,
) {
    crate::log_milestone("STATE Loading");
    timers.loading_started = time.elapsed().as_secs_f32();
    timers.displayed_progress = 0.0;
    timers.logo_done = false;
    timers.logo_failed = false;
    timers.last_percent = -1;
    timers.effects_low = config.low_effects || lighting.quality == QualityPreset::Low;
    timers.tips = parse_tips(TIPS_TEXT);
    timers.tips_done = !timers.tips.is_empty();
}

fn mark_world_step(mut timers: ResMut<FlowTimers>) {
    // The templates plugin spawns the initial world on entering this state;
    // by the time loading systems run, that step has happened.
    timers.world_done = true;
}

fn spawn_loading_screen(
    mut commands: Commands,
    logo: Res<BootLogoHandle>,
    config: Res<BootConfig>,
    timers: Res<FlowTimers>,
) {
    commands
        .spawn((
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
        ))
        .with_children(|root| {
            root.spawn((
                Name::new("Loading Background"),
                LoadingBg,
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
                ImageNode {
                    image: logo.0.clone(),
                    color: Color::WHITE,
                    // Fill the cover-sized node exactly (see boot screen).
                    image_mode: NodeImageMode::Stretch,
                    ..default()
                },
            ));
            root.spawn((
                Name::new("Loading Dim"),
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.45)),
            ));
            if !timers.effects_low {
                for i in 0..config.particle_count {
                    let mut seed = 0x9E37_79B9u64 ^ (i as u64).wrapping_mul(0x2545_F491);
                    let mut next = move || {
                        seed ^= seed << 13;
                        seed ^= seed >> 7;
                        seed ^= seed << 17;
                        (seed % 1000) as f32 / 1000.0
                    };
                    let x = next() * 420.0;
                    let y = next() * 900.0;
                    let size = 2.0 + next() * 3.0;
                    let velocity = Vec2::new((next() - 0.5) * 14.0, -(6.0 + next() * 14.0));
                    root.spawn((
                        Name::new("Glow Particle"),
                        Particle { velocity },
                        Pickable::IGNORE,
                        Node {
                            position_type: PositionType::Absolute,
                            left: px(x),
                            top: px(y),
                            width: px(size),
                            height: px(size),
                            border_radius: BorderRadius::all(px(size / 2.0)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.5, 0.95, 1.0, 0.5)),
                    ));
                }
            }
            root.spawn((
                Name::new("Loading Content"),
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    height: percent(100),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::FlexEnd,
                    padding: UiRect::bottom(px(72)),
                    ..default()
                },
                children![
                    (
                        LoadingStatusText,
                        text_node("Đang tải...", 18.0, Color::WHITE)
                    ),
                    (
                        Node {
                            width: px(320),
                            height: px(10),
                            margin: UiRect::top(px(14)),
                            border_radius: BorderRadius::all(px(5)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.15)),
                        LoadingBarTrack,
                        Pickable::IGNORE,
                        children![(
                            LoadingBarFill,
                            Pickable::IGNORE,
                            Node {
                                width: px(0),
                                height: percent(100),
                                border_radius: BorderRadius::all(px(5)),
                                ..default()
                            },
                            BackgroundColor(config.progress_color),
                        )],
                    ),
                    (
                        LoadingPercentText,
                        text_node("0%", 14.0, Color::srgba(1.0, 1.0, 1.0, 0.75))
                    ),
                    (
                        LoadingTipText,
                        text_node("", 14.0, Color::srgba(1.0, 1.0, 1.0, 0.65))
                    ),
                    (
                        LoadingErrorText,
                        Visibility::Hidden,
                        text_node("", 14.0, Color::srgb(1.0, 0.45, 0.4))
                    ),
                ],
            ));
        });
    crate::log_milestone("LOADING screen built");
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_loading(
    time: Res<Time<Real>>,
    config: Res<BootConfig>,
    asset_server: Res<AssetServer>,
    logo: Res<BootLogoHandle>,
    mut timers: ResMut<FlowTimers>,
    mut fade: ResMut<FadeState>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut nodes: ParamSet<(
        Query<&mut Node, With<LoadingBg>>,
        Query<&mut Node, With<LoadingBarTrack>>,
        Query<&mut Node, With<LoadingBarFill>>,
    )>,
    mut texts: ParamSet<(
        Query<&mut Text, With<LoadingStatusText>>,
        Query<&mut Text, With<LoadingTipText>>,
        Query<&mut Text, With<LoadingPercentText>>,
        Query<(&mut Text, &mut Visibility), With<LoadingErrorText>>,
    )>,
) {
    let now = time.elapsed().as_secs_f32();
    let elapsed = (now - timers.loading_started).max(0.0);

    match asset_server.load_state(logo.0.id()) {
        LoadState::Loaded => timers.logo_done = true,
        LoadState::Failed(_) => {
            timers.logo_done = true;
            timers.logo_failed = true;
        }
        LoadState::NotLoaded | LoadState::Loading => {}
    }
    if !timers.logo_done && elapsed >= config.timeout_secs {
        timers.logo_done = true;
        timers.logo_failed = true;
    }

    let min_time_done = elapsed >= config.min_loading_secs;
    let done_steps = timers.logo_done as u8
        + timers.tips_done as u8
        + timers.world_done as u8
        + min_time_done as u8;
    let target = done_steps as f32 / 4.0;
    timers.displayed_progress =
        smooth_progress(timers.displayed_progress, target, time.delta_secs());
    // Every real step (including the minimum display time) is done: finish
    // the bar now and start the fade immediately instead of waiting for the
    // smoothing ease to converge on 1.0.
    let all_done = target >= 1.0;
    if all_done {
        timers.displayed_progress = 1.0;
    }

    let status_text = if target >= 1.0 {
        "Sẵn sàng!"
    } else if !timers.logo_done {
        "Đang tải logo..."
    } else if !timers.tips_done {
        "Đang tải dữ liệu..."
    } else if !timers.world_done {
        "Đang tải bản đồ..."
    } else {
        "Đang hoàn thiện..."
    };
    if let Ok(mut text) = texts.p0().single_mut()
        && text.0 != status_text
    {
        text.0 = status_text.to_owned();
    }

    if !timers.tips.is_empty()
        && let Ok(mut text) = texts.p1().single_mut()
    {
        let index = ((elapsed / config.tip_rotate_secs.max(0.1)) as usize) % timers.tips.len();
        let tip_text = timers.tips[index].as_str();
        if text.0 != tip_text {
            text.0 = tip_text.to_owned();
        }
    }

    let percent_value = (timers.displayed_progress * 100.0).round() as i32;
    if percent_value != timers.last_percent {
        timers.last_percent = percent_value;
        if let Ok(mut text) = texts.p2().single_mut() {
            text.0 = format!("{percent_value}%");
        }
    }

    if let Ok((mut text, mut visibility)) = texts.p3().single_mut() {
        if timers.logo_failed {
            *visibility = Visibility::Visible;
            let message = "Không tải được ảnh logo — vẫn tiếp tục vào game.";
            if text.0 != message {
                text.0 = message.to_owned();
            }
        } else {
            *visibility = Visibility::Hidden;
        }
    }

    let Ok(window) = window.single() else {
        return;
    };
    let window_size = Vec2::new(window.width(), window.height());
    if window_size.x <= 0.0 || window_size.y <= 0.0 {
        return;
    }

    if let Ok(mut node) = nodes.p0().single_mut() {
        let size = cover_size(window_size, LOGO_ASPECT);
        let pos = (window_size - size) / 2.0;
        node.width = Val::Px(size.x);
        node.height = Val::Px(size.y);
        node.left = Val::Px(pos.x);
        node.top = Val::Px(pos.y);
    }

    let track_width = (window_size.x * 0.72).clamp(120.0, 560.0);
    if let Ok(mut node) = nodes.p1().single_mut() {
        node.width = Val::Px(track_width);
    }
    if let Ok(mut node) = nodes.p2().single_mut() {
        node.width = Val::Px(track_width * timers.displayed_progress);
    }

    if all_done {
        // No menu stop: fade straight into the 3D world.
        request_transition(&mut fade, AppState::Playing);
    }
}

fn update_particles(
    time: Res<Time<Real>>,
    timers: Res<FlowTimers>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut particles: Query<(&mut Node, &mut Particle, &mut Visibility)>,
) {
    let dt = time.delta_secs();
    let Ok(window) = window.single() else {
        return;
    };
    let (width, height) = (window.width().max(1.0), window.height().max(1.0));
    for (mut node, particle, mut visibility) in &mut particles {
        if timers.effects_low {
            *visibility = Visibility::Hidden;
            continue;
        }
        *visibility = Visibility::Visible;
        let mut x = match node.left {
            Val::Px(v) => v,
            _ => 0.0,
        } + particle.velocity.x * dt;
        let mut y = match node.top {
            Val::Px(v) => v,
            _ => 0.0,
        } + particle.velocity.y * dt;
        if x > width {
            x = -4.0;
        } else if x < -4.0 {
            x = width;
        }
        if y < -4.0 {
            y = height;
        } else if y > height {
            y = -4.0;
        }
        node.left = Val::Px(x);
        node.top = Val::Px(y);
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
    fn contain_and_cover_keep_aspect() {
        let image = Vec2::new(1080.0, 2400.0);
        let window = Vec2::new(800.0, 600.0);
        let contained = contain_size(window, image);
        assert!((contained.x / contained.y - image.x / image.y).abs() < 1e-4);
        assert!(contained.x <= window.x && contained.y <= window.y);
        let covered = cover_size(window, image);
        assert!((covered.x / covered.y - image.x / image.y).abs() < 1e-4);
        assert!(covered.x >= window.x && covered.y >= window.y);
    }

    #[test]
    fn progress_smoothing_converges_without_overshoot() {
        let mut shown = 0.0;
        for _ in 0..600 {
            shown = smooth_progress(shown, 1.0, 1.0 / 60.0);
            assert!((0.0..=1.0).contains(&shown));
        }
        assert_eq!(shown, 1.0);
        assert_eq!(smooth_progress(0.5, 0.5, 1.0 / 60.0), 0.5);
    }

    #[test]
    fn tips_parse_skips_comments_and_blanks() {
        let tips = parse_tips("# comment\n\n  Một mẹo  \n#another\nMẹo hai\n");
        assert_eq!(tips, vec!["Một mẹo", "Mẹo hai"]);
        assert!(!parse_tips(TIPS_TEXT).is_empty());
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
