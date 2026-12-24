//! Game user interface:
//! - HUD while [`AppState::Playing`]: top bar with menu button, current world
//!   title and clock chip, chat box, player list, health bar and a 4-slot
//!   hotbar ([`hud`]);
//! - pause menu while [`AppState::Paused`] with Resume / Reset Character /
//!   Leave, a world picker backed by the template registry and lighting
//!   controls, with virtual time paused behind it ([`pause`]);
//! - a non-interactive touch control overlay ([`touch`]).
//!
//! Visual language: deep-navy glass panels with warm amber accents. Surfaces
//! use linear gradients, soft shadows, warm-tinted borders and generous radii;
//! interactive controls add an outline glow on hover and selection. They
//! deliberately never use `UiTransform.scale`: scaling a text-bearing node
//! corrupts glyph rendering in Bevy 0.20.1, so press/hover feedback is
//! colour-only.
//!
//! Buttons are headless [`Button`] widgets from the engine's UI crate. An
//! [`Activate`] observer updates resources and state, while visuals use
//! picking's [`Hovered`] component and the widget's `Pressed` component,
//! styled centrally by [`style_buttons`].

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

/// Height of the HUD top bar in logical pixels.
pub const TOP_BAR_HEIGHT: f32 = 46.0;

/// Top stop of the standard glass surface gradient.
pub(crate) const COLOR_GLASS_TOP: Color = Color::srgba(0.11, 0.145, 0.225, 0.90);
/// Bottom stop of the standard glass surface gradient.
pub(crate) const COLOR_GLASS_BOTTOM: Color = Color::srgba(0.04, 0.058, 0.10, 0.94);
/// Warm off-white used for primary text.
pub(crate) const COLOR_TEXT: Color = Color::srgb(0.97, 0.95, 0.91);
/// Secondary / dimmed text color.
pub(crate) const COLOR_TEXT_DIM: Color = Color::srgba(0.82, 0.855, 0.915, 0.78);
/// Low-emphasis hints and captions.
pub(crate) const COLOR_TEXT_MUTED: Color = Color::srgba(0.72, 0.77, 0.86, 0.62);
/// Subtle warm-tinted border around translucent panels.
pub(crate) const COLOR_BORDER_SUBTLE: Color = Color::srgba(1.0, 0.92, 0.80, 0.14);
/// Brand accent (warm amber): primary actions, badges and active markers.
pub(crate) const COLOR_ACCENT: Color = Color::srgb(1.0, 0.63, 0.24);
/// Lighter amber for hovered borders and emphasised labels.
pub(crate) const COLOR_ACCENT_BRIGHT: Color = Color::srgb(1.0, 0.78, 0.44);
/// Deeper amber for pressed states and gradient ends.
pub(crate) const COLOR_ACCENT_DEEP: Color = Color::srgb(0.80, 0.41, 0.10);
/// Soft amber outline glow around a hovered or selected control.
pub(crate) const COLOR_FOCUS_GLOW: Color = Color::srgba(1.0, 0.68, 0.30, 0.34);

/// Build a two-stop linear gradient background.
pub(crate) fn linear_gradient(angle: f32, start: Color, end: Color) -> BackgroundGradient {
    BackgroundGradient::from(LinearGradient::new(
        angle,
        vec![
            ColorStop::new(start, percent(0.0)),
            ColorStop::new(end, percent(100.0)),
        ],
    ))
}

/// Standard deep-navy glass surface (top-lit slate fading to deep navy).
pub(crate) fn glass_gradient() -> BackgroundGradient {
    linear_gradient(
        LinearGradient::TO_BOTTOM,
        COLOR_GLASS_TOP,
        COLOR_GLASS_BOTTOM,
    )
}

/// Warm amber accent gradient for brand marks and decorative highlights.
pub(crate) fn amber_gradient() -> BackgroundGradient {
    linear_gradient(
        LinearGradient::TO_BOTTOM_RIGHT,
        Color::srgb(1.0, 0.78, 0.42),
        Color::srgb(0.90, 0.45, 0.11),
    )
}

/// Soft dark drop shadow used under floating glass surfaces.
pub(crate) fn surface_shadow(alpha: f32, y: f32, blur: f32) -> BoxShadow {
    BoxShadow::new(
        Color::srgba(0.0, 0.0, 0.0, alpha),
        px(0),
        px(y),
        px(0),
        px(blur),
    )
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

/// Soft drop shadow that keeps HUD text readable over bright skies.
pub(crate) fn text_shadow() -> TextShadow {
    TextShadow {
        offset: Vec2::new(0.0, 1.0),
        color: Color::srgba(0.0, 0.0, 0.0, 0.55),
    }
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
        log.push("System", "Welcome to StudLume!");
        if cfg!(target_os = "android") {
            log.push("Tips", "Left stick: move | Right drag: look | JUMP: jump");
        } else {
            log.push("Tips", "WASD: move | Space: jump | Hold RMB: look");
        }
        log.push(
            "Tips",
            "Open the menu (top-left or Esc) for worlds and settings.",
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

/// Color of the author name in the chat box.
pub fn chat_author_color(author: &str) -> Color {
    match author {
        "You" => Color::srgb(1.0, 0.76, 0.38),
        "Tips" => Color::srgb(0.56, 0.80, 1.0),
        "Checkpoint" | "Obby" => Color::srgb(0.42, 0.88, 0.62),
        "System" => Color::srgb(0.98, 0.88, 0.62),
        _ => Color::srgb(0.78, 0.83, 0.93),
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
        name: "Sword",
        color: Color::srgb(0.78, 0.84, 0.93),
    },
    HotbarItem {
        name: "Block",
        color: Color::srgb(0.88, 0.36, 0.28),
    },
    HotbarItem {
        name: "Ball",
        color: Color::srgb(0.97, 0.77, 0.22),
    },
    HotbarItem {
        name: "Flag",
        color: Color::srgb(0.3, 0.8, 0.45),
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

    /// Colors for a button with an extra "selected" look (hotbar slots).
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

/// Marker inserted on the currently selected hotbar slot button.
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
            chat.push("System", "Character reset.");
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
                "System",
                format!("Graphics API: {} (restart to apply)", graphics_api.label()),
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
/// changes. `Hovered` always exists on our buttons, so `Ref::is_changed`
/// catches hover transitions and the insertion of `Pressed` / `ButtonSelected`;
/// removals are reported through `RemovedComponents` because change detection
/// does not report them (same pattern as the engine's `ui_texture_slice` example).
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
            Option<&mut Outline>,
        ),
        With<Button>,
    >,
    mut removed_pressed: RemovedComponents<Pressed>,
    mut removed_selected: RemovedComponents<ButtonSelected>,
) {
    let just_unpressed: HashSet<Entity> = removed_pressed.read().collect();
    let just_unselected: HashSet<Entity> = removed_selected.read().collect();

    for (entity, colors, hovered, pressed, selected, mut background, mut border, outline) in
        &mut buttons
    {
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

        // No `UiTransform.scale` here: these buttons carry text and icon
        // children, and scaling the parent corrupts their glyph rendering
        // on Bevy 0.20.1. Colour, border and the outline below are the
        // whole press/hover/selected feedback.

        // Hovered and selected controls get a soft amber outline glow. Buttons
        // without an `Outline` (older screens) keep their plain state colors.
        if let Some(mut outline) = outline {
            let glow = if !is_pressed && (is_selected || is_hovered) {
                COLOR_FOCUS_GLOW
            } else {
                Color::NONE
            };
            if outline.color != glow {
                outline.color = glow;
            }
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
        log.push("System", "hello");
        assert_eq!(log.recent(5).len(), 1);
        assert_eq!(log.recent(5)[0].text, "hello");
    }

    #[test]
    fn default_chat_log_has_welcome_messages() {
        let log = ChatLog::default();
        assert_eq!(log.capacity(), CHAT_HISTORY);
        assert!(!log.is_empty());
        assert!(
            log.recent(CHAT_HISTORY)
                .iter()
                .any(|l| l.author == "System")
        );
    }

    #[test]
    fn hotbar_selection_stays_in_range() {
        let mut selection = HotbarSelection::default();
        assert_eq!(selection.0, 0);
        assert_eq!(selection.selected_item().name, "Sword");
        selection.select(2);
        assert_eq!(selection.selected_item().name, "Ball");
        selection.select(99);
        assert_eq!(selection.0, 2);
        selection.select(3);
        assert_eq!(selection.selected_item().name, "Flag");
    }

    #[test]
    fn hotbar_items_are_ascii_and_distinct() {
        assert_eq!(HOTBAR_ITEMS.len(), HOTBAR_SLOT_COUNT);
        for (i, item) in HOTBAR_ITEMS.iter().enumerate() {
            assert!(item.name.is_ascii());
            assert!(!item.name.is_empty());
            for other in &HOTBAR_ITEMS[i + 1..] {
                assert_ne!(item.name, other.name);
            }
        }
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
                Outline::new(px(2), px(1), Color::NONE),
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

        // Hover and press still restyle the button, but the node (and with
        // it the text child) must never be scaled.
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
            world.get::<UiTransform>(button).expect("transform").scale,
            Vec2::ONE
        );
    }

    #[test]
    fn gradient_surfaces_span_top_to_bottom() {
        use bevy::ui::Gradient;

        for gradient in [glass_gradient(), amber_gradient()] {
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
}
