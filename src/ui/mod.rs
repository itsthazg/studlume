//! Game user interface and shared visual language:
//! - HUD while [`AppState::Playing`]: top bar with menu button, current world
//!   title, clock and smoothed FPS readout, chat box, health bar and a 4-slot
//!   hotbar ([`hud`]);
//! - pause menu while [`AppState::Paused`] with Tiếp tục / Hồi sinh nhân
//!   vật / Thoát ứng dụng, a world picker backed by the template registry and
//!   lighting controls, with virtual time paused behind it ([`pause`]);
//! - a non-interactive touch control overlay ([`touch`]).
//!
//! Visual language: warm paper, dark ink and the brand orange/yellow from the
//! Home header. Surfaces are flat fills with crisp ink borders; controls change
//! colour and border on hover/press/selection, never with glow shadows or
//! scaling. They deliberately never use `UiTransform.scale`: scaling a
//! text-bearing node corrupts glyph rendering in Bevy 0.20.1.
//!
//! Buttons are headless [`Button`] widgets from the engine's UI crate. An
//! [`Activate`] observer updates resources and state, while visuals use
//! picking's [`Hovered`] component and the widget's `Pressed` component,
//! styled centrally by [`style_buttons`]. All user-facing copy is Vietnamese
//! (technical values such as FPS and graphics API names stay as-is).

pub mod hud;
pub mod pause;
pub mod touch;

use std::collections::VecDeque;

use bevy::{
    picking::{Pickable, hover::Hovered},
    platform::collections::HashSet,
    prelude::*,
    time::Virtual,
    ui::Pressed,
    ui_widgets::{Activate, Button},
};

use crate::{
    AppState, GameSet,
    camera::CameraSettings,
    lighting::{DEFAULT_DAY_CYCLE_SPEED, Lighting, next_time_preset},
    player::RespawnPlayer,
    templates::{LoadTemplate, TemplateId},
};

/// Height of the HUD top bar area in logical pixels.
pub const TOP_BAR_HEIGHT: f32 = 56.0;

// --- Shared palette ---------------------------------------------------------
// Warm ink and paper sampled from the Home page / game-card references. All
// light surfaces use ink or muted ink for text; bright orange is a fill, never
// small text on paper (use `ORANGE_DEEP` there instead).

/// Primary text and outlines on paper.
pub(crate) const INK: Color = Color::srgb_u8(31, 26, 22);
/// Paper surface for cards, panels and primary light backgrounds.
pub(crate) const PAPER: Color = Color::srgb_u8(255, 253, 249);
/// Soft cream secondary surface.
pub(crate) const BEIGE: Color = Color::srgb_u8(243, 232, 214);
/// Hairline divider on paper.
pub(crate) const DIVIDER: Color = Color::srgb_u8(231, 218, 200);
/// Brand header and primary fill (never used for small text on paper).
pub(crate) const ORANGE: Color = Color::srgb_u8(255, 144, 3);
pub(crate) const ORANGE_HOVER: Color = Color::srgb_u8(255, 166, 48);
pub(crate) const ORANGE_PRESSED: Color = Color::srgb_u8(224, 120, 0);
/// Deep orange for small accent text on paper (contrast > 5:1).
pub(crate) const ORANGE_DEEP: Color = Color::srgb_u8(160, 60, 0);
/// Selection / primary action fill on paper.
pub(crate) const YELLOW: Color = Color::srgb_u8(255, 224, 78);
pub(crate) const YELLOW_HOVER: Color = Color::srgb_u8(255, 235, 128);
pub(crate) const YELLOW_PRESSED: Color = Color::srgb_u8(245, 206, 56);
/// Secondary text on light paper/beige surfaces.
pub(crate) const MUTED: Color = Color::srgb_u8(111, 95, 82);
/// Light text on the warm ink HUD surfaces.
pub(crate) const ON_DARK: Color = Color::srgb_u8(255, 247, 236);
/// Softer secondary text on dark artwork/scrims.
pub(crate) const ON_DARK_SOFT: Color = Color::srgb_u8(242, 232, 220);
/// Offline status green (dark enough for paper/header contrast).
pub(crate) const OFFLINE_GREEN: Color = Color::srgb_u8(30, 107, 74);
/// Destructive text on light paper.
pub(crate) const DANGER_TEXT: Color = Color::srgb_u8(158, 43, 28);
/// Warm ink surface for gameplay HUD panels (translucent over the world).
pub(crate) const HUD_SURFACE: Color = Color::srgba(0.12, 0.098, 0.085, 0.90);
/// Slightly softer warm ink surface for nested HUD groups.
pub(crate) const HUD_SURFACE_SOFT: Color = Color::srgba(0.16, 0.13, 0.11, 0.82);
/// Subtle warm border around ink HUD panels.
pub(crate) const HUD_BORDER: Color = Color::srgba(1.0, 0.92, 0.80, 0.24);
/// Secondary HUD text on ink surfaces.
pub(crate) const HUD_TEXT_DIM: Color = Color::srgb_u8(214, 198, 178);

/// Build a two-stop linear gradient background (used for the hero text scrim).
pub(crate) fn linear_gradient(angle: f32, start: Color, end: Color) -> BackgroundGradient {
    BackgroundGradient::from(LinearGradient::new(
        angle,
        vec![
            ColorStop::new(start, percent(0.0)),
            ColorStop::new(end, percent(100.0)),
        ],
    ))
}

/// Display label for the graphics API preference in Vietnamese.
pub(crate) fn graphics_api_display(setting: &crate::GraphicsApiSetting) -> String {
    let name = match setting.preference {
        None => "Tự động",
        Some(crate::GraphicsApi::Vulkan) => "Vulkan",
        Some(crate::GraphicsApi::OpenGlEs) => "OpenGL ES",
    };
    format!("{name} (khởi động lại)")
}

/// Bundle of text components for labels that never intercept pointer picking.
pub(crate) fn text_node(
    content: impl Into<String>,
    size: f32,
    color: Color,
) -> (Text, TextFont, TextColor, Pickable) {
    (
        Text::new(content),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
        Pickable::IGNORE,
    )
}

/// Maximum number of lines kept in the chat history.
pub const CHAT_HISTORY: usize = 5;
/// Number of chat lines the HUD shows at once (the most recent ones).
pub const CHAT_VISIBLE_LINES: usize = 3;
const _: () = assert!(CHAT_VISIBLE_LINES <= CHAT_HISTORY);

/// One chat message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatLine {
    pub author: String,
    pub text: String,
}

impl ChatLine {
    pub fn new(author: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            author: author.into(),
            text: text.into(),
        }
    }
}

/// Rolling, display-only chat history. Gameplay systems push messages into it
/// (welcome tips, checkpoint reached, character reset, ...) and the HUD
/// mirrors the most recent [`CHAT_HISTORY`] lines.
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct ChatLog {
    lines: VecDeque<ChatLine>,
    capacity: usize,
}

impl Default for ChatLog {
    fn default() -> Self {
        let mut log = Self::new(CHAT_HISTORY);
        log.push("Hệ thống", "Chào mừng đến với StudLume!");
        if cfg!(target_os = "android") {
            log.push(
                "Mẹo",
                "Cần trái để di chuyển, kéo bên phải để nhìn, nút Nhảy để nhảy.",
            );
        } else {
            log.push(
                "Mẹo",
                "WASD để di chuyển, Space để nhảy, giữ chuột phải để nhìn.",
            );
        }
        log.push(
            "Mẹo",
            "Mở menu ở góc trên bên trái hoặc nhấn Esc để đổi thế giới và cài đặt.",
        );
        log
    }
}

impl ChatLog {
    /// Create an empty log that keeps at most `capacity` lines.
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            lines: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    /// Append a line, dropping the oldest one when the history is full.
    pub fn push(&mut self, author: impl Into<String>, text: impl Into<String>) {
        while self.lines.len() >= self.capacity {
            self.lines.pop_front();
        }
        self.lines.push_back(ChatLine::new(author, text));
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Up to `count` most recent lines, oldest first.
    pub fn recent(&self, count: usize) -> Vec<&ChatLine> {
        let take = count.min(self.lines.len());
        self.lines.iter().skip(self.lines.len() - take).collect()
    }
}

/// Color of the author name in the chat box (all readable on ink panels).
pub fn chat_author_color(author: &str) -> Color {
    match author {
        "Bạn" => Color::srgb_u8(255, 224, 78),
        "Mẹo" => Color::srgb_u8(156, 203, 255),
        "Cột mốc" | "Obby" => Color::srgb_u8(143, 224, 178),
        "Hệ thống" => Color::srgb_u8(255, 217, 138),
        _ => ON_DARK,
    }
}

/// Number of hotbar slots.
pub const HOTBAR_SLOT_COUNT: usize = 4;

/// One hotbar entry. Its icon is drawn procedurally from `color`; no game
/// assets are bundled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HotbarItem {
    pub name: &'static str,
    pub color: Color,
}

/// Default hotbar tools.
pub const HOTBAR_ITEMS: [HotbarItem; HOTBAR_SLOT_COUNT] = [
    HotbarItem {
        name: "Kiếm",
        color: Color::srgb_u8(199, 214, 237),
    },
    HotbarItem {
        name: "Khối",
        color: Color::srgb_u8(224, 92, 71),
    },
    HotbarItem {
        name: "Bóng",
        color: Color::srgb_u8(247, 196, 56),
    },
    HotbarItem {
        name: "Cờ",
        color: Color::srgb_u8(77, 204, 115),
    },
];

/// Which hotbar slot is selected (0-based).
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HotbarSelection(pub usize);

impl HotbarSelection {
    /// Select a slot, ignoring out-of-range indices.
    pub fn select(&mut self, index: usize) {
        if index < HOTBAR_SLOT_COUNT {
            self.0 = index;
        }
    }

    /// Item in the currently selected slot.
    pub fn selected_item(&self) -> &'static HotbarItem {
        &HOTBAR_ITEMS[self.0.min(HOTBAR_SLOT_COUNT - 1)]
    }
}

/// Per-button colors used by [`style_buttons`].
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct ButtonColors {
    pub normal: Color,
    pub hovered: Color,
    pub pressed: Color,
    pub selected: Option<Color>,
    pub border_normal: Color,
    pub border_hovered: Color,
    pub border_pressed: Color,
    pub border_selected: Option<Color>,
}

impl ButtonColors {
    /// Colors for a plain (non-selectable) button.
    #[allow(clippy::too_many_arguments)]
    pub const fn simple(
        normal: Color,
        hovered: Color,
        pressed: Color,
        border_normal: Color,
        border_hovered: Color,
        border_pressed: Color,
    ) -> Self {
        Self {
            normal,
            hovered,
            pressed,
            selected: None,
            border_normal,
            border_hovered,
            border_pressed,
            border_selected: None,
        }
    }

    /// Colors for a button with an extra "selected" look.
    #[allow(clippy::too_many_arguments)]
    pub const fn selectable(
        normal: Color,
        hovered: Color,
        pressed: Color,
        selected: Color,
        border_normal: Color,
        border_hovered: Color,
        border_pressed: Color,
        border_selected: Color,
    ) -> Self {
        Self {
            normal,
            hovered,
            pressed,
            selected: Some(selected),
            border_normal,
            border_hovered,
            border_pressed,
            border_selected: Some(border_selected),
        }
    }
}

/// Marker inserted on the currently selected button (hotbar slots, tabs, ...).
#[derive(Component, Debug)]
pub struct ButtonSelected;

/// Actions triggered by HUD and pause-menu buttons.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseAction {
    /// Top bar menu button: pause the game and open the menu.
    OpenMenu,
    /// Close the pause menu and resume play.
    Resume,
    /// Respawn at the current respawn point and resume play.
    ResetCharacter,
    /// Load a template from the registry and resume play.
    LoadTemplate(TemplateId),
    /// Cycle the lighting quality preset.
    CycleQuality,
    /// Jump to the next time-of-day preset.
    CycleTime,
    /// Toggle the automatic day/night cycle on or off.
    ToggleDayCycle,
    /// Cycle the display tone mapping curve.
    CycleToneMapping,
    /// Cycle the graphics API preference (Auto/OpenGL ES/Vulkan); applies
    /// on the next app launch because the backend is fixed at startup.
    CycleGraphicsApi,
    /// Cycle the camera look sensitivity preset.
    CycleSensitivity,
    /// Toggle inverted vertical camera look.
    ToggleInvertY,
    /// Exit the application.
    Leave,
}

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ChatLog>()
            .init_resource::<HotbarSelection>()
            .init_resource::<pause::PauseTab>()
            .add_observer(on_pause_action)
            .add_observer(on_hotbar_slot_activate)
            .add_observer(pause::on_pause_tab_activate)
            .add_systems(OnExit(AppState::Paused), resume_game_time)
            .add_systems(OnEnter(AppState::Playing), hud::spawn_hud)
            .add_systems(
                OnEnter(AppState::Paused),
                (
                    pause::reset_pause_tab,
                    pause_game_time,
                    pause::spawn_pause_menu,
                )
                    .chain(),
            )
            .add_systems(Startup, touch::spawn_touch_overlay)
            .add_systems(
                Update,
                (
                    toggle_pause_key.in_set(GameSet::Input),
                    (
                        hud::hotbar_keys.run_if(in_state(AppState::Playing)),
                        hud::sync_hotbar_selection,
                        hud::update_top_bar_clock,
                        hud::update_top_bar_title,
                    )
                        .in_set(GameSet::Ui),
                    (
                        pause::update_pause_values,
                        pause::sync_pause_tabs,
                        pause::animate_pause_panel,
                        pause::animate_tab_pages,
                    )
                        .in_set(GameSet::Ui)
                        .run_if(in_state(AppState::Paused)),
                ),
            )
            .add_systems(
                Update,
                (
                    hud::update_health_bar,
                    hud::update_fps,
                    hud::update_chat_display,
                    hud::update_touch_zones,
                    touch::update_touch_overlay,
                    style_buttons,
                )
                    .in_set(GameSet::Ui),
            );
    }
}

/// Esc toggles between gameplay and the pause menu.
fn toggle_pause_key(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    benchmark: Res<crate::benchmark::BenchmarkRun>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    // Never open the pause menu mid-benchmark: virtual time and the HUD
    // would change and skew the remaining scenarios.
    if benchmark.is_active() {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        next_state.set(match state.get() {
            AppState::Playing => AppState::Paused,
            AppState::Paused => AppState::Playing,
            other => *other,
        });
    }
}

/// Freeze virtual time while the pause menu is open. Physics, animation,
/// camera smoothing and the day/night cycle all follow `Time<Virtual>`.
fn pause_game_time(mut virtual_time: ResMut<Time<Virtual>>) {
    virtual_time.pause();
}

/// Resume virtual time when leaving the pause menu.
fn resume_game_time(mut virtual_time: ResMut<Time<Virtual>>) {
    virtual_time.unpause();
}

/// Handle clicks on the menu button and every pause-menu button.
#[allow(clippy::too_many_arguments)]
fn on_pause_action(
    activate: On<Activate>,
    actions: Query<&PauseAction>,
    state: Res<State<AppState>>,
    benchmark: Res<crate::benchmark::BenchmarkRun>,
    mut next_state: ResMut<NextState<AppState>>,
    mut respawn_requests: MessageWriter<RespawnPlayer>,
    mut load_template_requests: MessageWriter<LoadTemplate>,
    mut lighting: ResMut<Lighting>,
    mut camera_settings: ResMut<CameraSettings>,
    mut graphics_api: ResMut<crate::GraphicsApiSetting>,
    mut chat: ResMut<ChatLog>,
    mut exit: MessageWriter<AppExit>,
) {
    // Benchmark runs ignore every menu action so the HUD menu button (or a
    // stray tap) cannot pause, reload the world or exit mid-run.
    if benchmark.is_active() {
        return;
    }
    let Ok(action) = actions.get(activate.entity) else {
        return;
    };
    match *action {
        PauseAction::OpenMenu => {
            if *state.get() == AppState::Playing {
                next_state.set(AppState::Paused);
            }
        }
        PauseAction::Resume => {
            next_state.set(AppState::Playing);
        }
        PauseAction::ResetCharacter => {
            respawn_requests.write(RespawnPlayer);
            chat.push("Hệ thống", "Đã hồi sinh nhân vật.");
            next_state.set(AppState::Playing);
        }
        PauseAction::LoadTemplate(id) => {
            load_template_requests.write(LoadTemplate(id));
            next_state.set(AppState::Playing);
        }
        PauseAction::CycleQuality => {
            lighting.quality = lighting.quality.cycle();
        }
        PauseAction::CycleTime => {
            lighting.clock_time = next_time_preset(lighting.clock_time);
        }
        PauseAction::ToggleDayCycle => {
            lighting.day_cycle_hours_per_second = if lighting.cycle_enabled() {
                0.0
            } else {
                DEFAULT_DAY_CYCLE_SPEED
            };
        }
        PauseAction::CycleToneMapping => {
            lighting.tone_mapping = lighting.tone_mapping.cycle();
        }
        PauseAction::CycleGraphicsApi => {
            graphics_api.preference = crate::cycle_graphics_preference(graphics_api.preference);
            crate::save_graphics_api(graphics_api.preference);
            chat.push(
                "Hệ thống",
                format!("API đồ họa: {}.", graphics_api_display(&graphics_api)),
            );
        }
        PauseAction::CycleSensitivity => {
            camera_settings.cycle_sensitivity();
        }
        PauseAction::ToggleInvertY => {
            camera_settings.invert_y = !camera_settings.invert_y;
        }
        PauseAction::Leave => {
            exit.write(AppExit::Success);
        }
    }
}

/// Handle clicks / taps on hotbar slots.
fn on_hotbar_slot_activate(
    activate: On<Activate>,
    slots: Query<&hud::HotbarSlot>,
    benchmark: Res<crate::benchmark::BenchmarkRun>,
    mut selection: ResMut<HotbarSelection>,
) {
    if benchmark.is_active() {
        return;
    }
    if let Ok(slot) = slots.get(activate.entity) {
        selection.select(slot.0);
    }
}

/// Apply [`ButtonColors`] whenever a button's hover, pressed or selected state
/// changes. Feedback is colour and border only: no scaling (text-bearing
/// nodes corrupt glyphs on Bevy 0.20.1) and no glow outline. `Hovered` always
/// exists on our buttons, so `Ref::is_changed` catches hover transitions and
/// the insertion of `Pressed` / `ButtonSelected`; removals are reported
/// through `RemovedComponents` because change detection does not report them
/// (same pattern as the engine's `ui_texture_slice` example).
#[allow(clippy::type_complexity)]
fn style_buttons(
    mut buttons: Query<
        (
            Entity,
            &ButtonColors,
            Ref<Hovered>,
            Option<Ref<Pressed>>,
            Option<Ref<ButtonSelected>>,
            &mut BackgroundColor,
            &mut BorderColor,
        ),
        With<Button>,
    >,
    mut removed_pressed: RemovedComponents<Pressed>,
    mut removed_selected: RemovedComponents<ButtonSelected>,
) {
    let just_unpressed: HashSet<Entity> = removed_pressed.read().collect();
    let just_unselected: HashSet<Entity> = removed_selected.read().collect();

    for (entity, colors, hovered, pressed, selected, mut background, mut border) in &mut buttons {
        let changed = hovered.is_changed()
            || pressed.as_ref().is_some_and(Ref::is_changed)
            || selected.as_ref().is_some_and(Ref::is_changed)
            || just_unpressed.contains(&entity)
            || just_unselected.contains(&entity);
        if !changed {
            continue;
        }

        let is_pressed = pressed.is_some();
        let is_selected = selected.is_some() && !just_unselected.contains(&entity);
        let is_hovered = hovered.get();

        let (new_background, new_border) = if is_pressed {
            (colors.pressed, colors.border_pressed)
        } else if is_selected {
            (
                colors.selected.unwrap_or(colors.normal),
                colors.border_selected.unwrap_or(colors.border_normal),
            )
        } else if is_hovered {
            (colors.hovered, colors.border_hovered)
        } else {
            (colors.normal, colors.border_normal)
        };

        if background.0 != new_background {
            background.0 = new_background;
        }
        if border.top != new_border {
            *border = BorderColor::all(new_border);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_log_keeps_only_recent_lines() {
        let mut log = ChatLog::new(3);
        log.push("A", "one");
        log.push("B", "two");
        log.push("C", "three");
        assert_eq!(log.len(), 3);
        log.push("D", "four");
        assert_eq!(log.len(), 3);
        assert_eq!(log.capacity(), 3);

        let recent: Vec<(&str, &str)> = log
            .recent(10)
            .into_iter()
            .map(|line| (line.author.as_str(), line.text.as_str()))
            .collect();
        assert_eq!(recent, vec![("B", "two"), ("C", "three"), ("D", "four")]);
    }

    #[test]
    fn chat_recent_returns_fewer_when_log_is_short() {
        let mut log = ChatLog::new(5);
        assert!(log.is_empty());
        assert!(log.recent(5).is_empty());
        log.push("Hệ thống", "hello");
        assert_eq!(log.recent(5).len(), 1);
        assert_eq!(log.recent(5)[0].text, "hello");
    }

    #[test]
    fn default_chat_log_has_vietnamese_welcome_messages() {
        let log = ChatLog::default();
        assert_eq!(log.capacity(), CHAT_HISTORY);
        assert!(!log.is_empty());
        assert!(
            log.recent(CHAT_HISTORY)
                .iter()
                .any(|l| l.author == "Hệ thống" && l.text.contains("StudLume"))
        );
        assert!(log.recent(CHAT_HISTORY).iter().any(|l| l.author == "Mẹo"));
    }

    #[test]
    fn hotbar_selection_stays_in_range() {
        let mut selection = HotbarSelection::default();
        assert_eq!(selection.0, 0);
        assert_eq!(selection.selected_item().name, "Kiếm");
        selection.select(2);
        assert_eq!(selection.selected_item().name, "Bóng");
        selection.select(99);
        assert_eq!(selection.0, 2);
        selection.select(3);
        assert_eq!(selection.selected_item().name, "Cờ");
    }

    #[test]
    fn hotbar_items_are_distinct_vietnamese_labels() {
        assert_eq!(HOTBAR_ITEMS.len(), HOTBAR_SLOT_COUNT);
        for (i, item) in HOTBAR_ITEMS.iter().enumerate() {
            assert!(!item.name.is_empty());
            assert!(!item.name.is_ascii());
            for other in &HOTBAR_ITEMS[i + 1..] {
                assert_ne!(item.name, other.name);
            }
        }
    }

    #[test]
    fn graphics_api_display_is_vietnamese_and_notes_restart() {
        let auto = crate::GraphicsApiSetting { preference: None };
        let vulkan = crate::GraphicsApiSetting {
            preference: Some(crate::GraphicsApi::Vulkan),
        };
        let gles = crate::GraphicsApiSetting {
            preference: Some(crate::GraphicsApi::OpenGlEs),
        };
        assert_eq!(graphics_api_display(&auto), "Tự động (khởi động lại)");
        assert_eq!(graphics_api_display(&vulkan), "Vulkan (khởi động lại)");
        assert_eq!(graphics_api_display(&gles), "OpenGL ES (khởi động lại)");
    }

    #[test]
    fn style_buttons_changes_colours_without_scaling_text_nodes() {
        use bevy::ecs::system::RunSystemOnce;

        let normal = Color::srgb(0.10, 0.10, 0.10);
        let hovered = Color::srgb(0.20, 0.20, 0.20);
        let pressed_color = Color::srgb(0.30, 0.30, 0.30);
        let mut world = World::new();
        let button = world
            .spawn((
                Button,
                Hovered(false),
                ButtonColors::simple(
                    normal,
                    hovered,
                    pressed_color,
                    Color::BLACK,
                    Color::WHITE,
                    Color::srgb(0.50, 0.50, 0.50),
                ),
                BackgroundColor(normal),
                BorderColor::all(Color::BLACK),
                UiTransform::default(),
            ))
            .id();

        world
            .run_system_once(style_buttons)
            .expect("style_buttons should run at idle");
        assert_eq!(
            world.get::<UiTransform>(button).expect("transform").scale,
            Vec2::ONE
        );
        assert_eq!(
            world.get::<BackgroundColor>(button).expect("background").0,
            normal
        );

        // Hover and press still restyle the button (border included), but the
        // node (and with it the text child) must never be scaled.
        world
            .entity_mut(button)
            .insert(Hovered(true))
            .insert(Pressed);
        world
            .run_system_once(style_buttons)
            .expect("style_buttons should run while pressed");
        assert_eq!(
            world.get::<BackgroundColor>(button).expect("background").0,
            pressed_color
        );
        assert_eq!(
            world.get::<BorderColor>(button).expect("border").top,
            Color::srgb(0.50, 0.50, 0.50)
        );
        assert_eq!(
            world.get::<UiTransform>(button).expect("transform").scale,
            Vec2::ONE
        );
    }

    #[test]
    fn linear_gradient_has_two_stops() {
        use bevy::ui::Gradient;

        let gradient = linear_gradient(
            LinearGradient::TO_BOTTOM,
            Color::srgba(0.0, 0.0, 0.0, 0.0),
            Color::srgba(0.06, 0.04, 0.02, 0.9),
        );
        assert_eq!(gradient.0.len(), 1);
        let Gradient::Linear(linear) = &gradient.0[0] else {
            panic!("expected a linear gradient");
        };
        assert_eq!(linear.stops.len(), 2);
        assert_eq!(linear.stops[0].point, percent(0.0));
        assert_eq!(linear.stops[1].point, percent(100.0));
        assert_ne!(linear.stops[0].color, linear.stops[1].color);
    }
}
