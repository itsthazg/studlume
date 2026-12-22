//! In-game HUD: top bar (menu button, title, clock chip), chat box, player
//! list, health bar and 4-slot hotbar.
//!
//! Everything is spawned when entering [`AppState::Playing`] and despawned
//! when leaving it (`DespawnOnExit`), so the pause menu owns the screen while
//! paused.
//!
//! Styling follows the shared deep-navy glass + warm amber language from
//! [`super`]: gradient glass clusters with soft shadows, warm off-white text,
//! amber brand accents and outlined, springy hotbar slots.

use bevy::{
    picking::{Pickable, hover::Hovered},
    prelude::*,
    ui_widgets::{ActivateOnPress, Button},
    window::PrimaryWindow,
};

use crate::{
    AppState,
    input::touch::TouchBlockedZones,
    lighting::Lighting,
    player::{Health, Player},
    templates::{CurrentTemplate, TemplateRegistry},
};

use super::{
    ButtonColors, ButtonSelected, CHAT_VISIBLE_LINES, COLOR_ACCENT, COLOR_ACCENT_BRIGHT,
    COLOR_ACCENT_DEEP, COLOR_BORDER_SUBTLE, COLOR_TEXT, COLOR_TEXT_DIM, COLOR_TEXT_MUTED, ChatLog,
    HOTBAR_ITEMS, HotbarSelection, PauseAction, TOP_BAR_HEIGHT, amber_gradient, chat_author_color,
    glass_gradient, linear_gradient, surface_shadow, text_node, text_shadow,
};

/// Hotbar slot size in logical pixels.
pub const HOTBAR_SLOT_SIZE: f32 = 56.0;
/// Gap between hotbar slots in logical pixels.
pub const HOTBAR_GAP: f32 = 6.0;
/// Margin between the hotbar dock and the bottom edge of the window.
pub const HOTBAR_BOTTOM_MARGIN: f32 = 14.0;
/// Inner padding of the hotbar dock around the slots and health row.
pub const HOTBAR_DOCK_PADDING: f32 = 10.0;
/// Height of the health row above the slots (bar plus row gap).
pub const HOTBAR_DOCK_HEALTH_HEIGHT: f32 = 20.0;
/// Total hotbar width (4 slots, 3 gaps).
pub const HOTBAR_WIDTH: f32 = 4.0 * HOTBAR_SLOT_SIZE + 3.0 * HOTBAR_GAP;

/// Dark navy used for glyphs/text drawn on bright amber controls.
const COLOR_ON_AMBER: Color = Color::srgb(0.075, 0.10, 0.16);
/// Success jade for the FPS indicator and high-health bar.
const COLOR_JADE: Color = Color::srgb(0.32, 0.85, 0.60);
/// Warm red for danger/low-health accents.
const COLOR_CRIMSON: Color = Color::srgb(1.0, 0.38, 0.34);

/// Root marker of the in-game HUD.
#[derive(Component, Debug)]
pub struct HudRoot;

#[derive(Component, Debug)]
pub struct TopBarTitle;

#[derive(Component, Debug)]
pub struct TopBarClock;

/// Chat display slot (0 = top/oldest visible line).
#[derive(Component, Debug)]
pub struct ChatLineIndex(pub usize);

/// Marker for the message span child of a chat line.
#[derive(Component, Debug)]
pub struct ChatLineMessage;

/// Small FPS readout in the top-right corner.
#[derive(Component, Debug)]
pub struct DisplayingFps;

#[derive(Component, Debug)]
pub struct HealthBarFill;

#[derive(Component, Debug)]
pub struct HealthValueText;

/// Hotbar slot button (0-based index).
#[derive(Component, Debug)]
pub struct HotbarSlot(pub usize);

/// Spawn the full HUD when gameplay starts.
pub fn spawn_hud(
    mut commands: Commands,
    registry: Res<TemplateRegistry>,
    current: Res<CurrentTemplate>,
) {
    let title = registry.name(current.0).to_owned();
    commands.spawn(hud_bundle(title));
}

fn hud_bundle(title: String) -> impl Bundle {
    (
        Name::new("HUD"),
        HudRoot,
        DespawnOnExit(AppState::Playing),
        GlobalZIndex(20),
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        children![top_bar(title), chat_box(), bottom_center(),],
    )
}

fn hamburger_bar() -> impl Bundle {
    (
        Pickable::IGNORE,
        Node {
            width: px(14),
            height: px(2),
            border_radius: BorderRadius::all(px(1)),
            ..default()
        },
        BackgroundColor(COLOR_ON_AMBER),
    )
}

fn menu_button() -> impl Bundle {
    let colors = ButtonColors::simple(
        COLOR_ACCENT,
        COLOR_ACCENT_BRIGHT,
        COLOR_ACCENT_DEEP,
        Color::srgb(0.90, 0.52, 0.16),
        Color::srgb(1.0, 0.88, 0.64),
        Color::srgb(0.64, 0.31, 0.06),
    );
    (
        Name::new("Menu Button"),
        Button,
        ActivateOnPress,
        Hovered::default(),
        PauseAction::OpenMenu,
        colors,
        Node {
            width: px(36),
            height: px(36),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            row_gap: px(3),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(11)),
            ..default()
        },
        BackgroundColor(colors.normal),
        BorderColor::all(colors.border_normal),
        Outline::new(px(2), px(0), Color::NONE),
        surface_shadow(0.35, 2.0, 6.0),
        children![hamburger_bar(), hamburger_bar(), hamburger_bar()],
    )
}

fn top_bar(title: String) -> impl Bundle {
    (
        Name::new("Top Bar"),
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            width: percent(100),
            height: px(TOP_BAR_HEIGHT),
            padding: UiRect::axes(px(12), px(0)),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            column_gap: px(8),
            ..default()
        },
        children![top_bar_left(title), top_bar_right()],
    )
}

fn top_bar_left(title: String) -> impl Bundle {
    (
        Name::new("Top Bar Left"),
        Pickable::IGNORE,
        Node {
            height: px(38),
            padding: UiRect::axes(px(5), px(0)),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(10),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(15)),
            ..default()
        },
        glass_gradient(),
        BorderColor::all(COLOR_BORDER_SUBTLE),
        surface_shadow(0.35, 3.0, 10.0),
        children![
            menu_button(),
            (
                Pickable::IGNORE,
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(0),
                    ..default()
                },
                children![
                    (
                        TopBarTitle,
                        text_node(title, 15.0, COLOR_TEXT),
                        text_shadow(),
                    ),
                    text_node("NOW PLAYING", 8.0, COLOR_ACCENT_BRIGHT),
                ],
            ),
        ],
    )
}

fn top_bar_right() -> impl Bundle {
    (
        Name::new("Top Bar Right"),
        Pickable::IGNORE,
        Node {
            height: px(34),
            padding: UiRect::horizontal(px(10)),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(8),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(15)),
            ..default()
        },
        glass_gradient(),
        BorderColor::all(COLOR_BORDER_SUBTLE),
        surface_shadow(0.30, 2.0, 8.0),
        children![
            player_chip(),
            chip_divider(),
            clock_chip(),
            chip_divider(),
            fps_chip(),
        ],
    )
}

fn chip_divider() -> impl Bundle {
    (
        Pickable::IGNORE,
        Node {
            width: px(1),
            height: px(16),
            ..default()
        },
        BackgroundColor(Color::srgba(1.0, 0.92, 0.80, 0.14)),
    )
}

fn clock_chip() -> impl Bundle {
    (
        Name::new("Clock Chip"),
        Pickable::IGNORE,
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(5),
            ..default()
        },
        children![
            (
                Pickable::IGNORE,
                Node {
                    width: px(11),
                    height: px(11),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                amber_gradient(),
            ),
            (TopBarClock, text_node("14:00", 12.0, COLOR_TEXT)),
        ],
    )
}

fn fps_chip() -> impl Bundle {
    (
        Name::new("FPS Chip"),
        Pickable::IGNORE,
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(5),
            ..default()
        },
        children![
            (
                Pickable::IGNORE,
                Node {
                    width: px(7),
                    height: px(7),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BackgroundColor(COLOR_JADE),
            ),
            (DisplayingFps, text_node("-- FPS", 10.5, COLOR_TEXT_DIM)),
        ],
    )
}

fn player_chip() -> impl Bundle {
    (
        Name::new("Player Chip"),
        Pickable::IGNORE,
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(5),
            ..default()
        },
        children![
            (
                Pickable::IGNORE,
                Node {
                    width: px(12),
                    height: px(12),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                amber_gradient(),
            ),
            text_node("1", 12.0, COLOR_TEXT),
        ],
    )
}

fn chat_line_slot(index: usize) -> impl Bundle {
    (
        ChatLineIndex(index),
        text_node("", 11.0, COLOR_TEXT),
        text_shadow(),
        children![(
            ChatLineMessage,
            ChatLineIndex(index),
            TextSpan::new(""),
            TextFont {
                font_size: FontSize::Px(12.0),
                ..default()
            },
            TextColor(COLOR_TEXT),
            Pickable::IGNORE,
        )],
    )
}

fn chat_box() -> impl Bundle {
    (
        Name::new("Chat Box"),
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            top: px(TOP_BAR_HEIGHT + 6.0),
            width: px(238),
            max_width: percent(46),
            padding: UiRect::axes(px(12), px(8)),
            flex_direction: FlexDirection::Column,
            row_gap: px(2),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(15)),
            overflow: Overflow::clip(),
            ..default()
        },
        linear_gradient(
            LinearGradient::TO_BOTTOM,
            Color::srgba(0.075, 0.105, 0.17, 0.78),
            Color::srgba(0.03, 0.045, 0.08, 0.66),
        ),
        BorderColor::all(COLOR_BORDER_SUBTLE),
        surface_shadow(0.28, 3.0, 10.0),
        children![
            (
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    top: px(8),
                    bottom: px(8),
                    width: px(3),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BackgroundGradient::from(LinearGradient::to_bottom(vec![
                    ColorStop::new(COLOR_ACCENT_BRIGHT, percent(0.0)),
                    ColorStop::new(COLOR_ACCENT, percent(100.0)),
                ])),
            ),
            chat_line_slot(0),
            chat_line_slot(1),
            chat_line_slot(2),
        ],
    )
}

fn bottom_center() -> impl Bundle {
    (
        Name::new("Bottom Center HUD"),
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            bottom: px(0),
            width: percent(100),
            padding: UiRect::bottom(px(HOTBAR_BOTTOM_MARGIN)),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![bottom_dock()],
    )
}

fn bottom_dock() -> impl Bundle {
    (
        Name::new("Bottom Dock"),
        Pickable::IGNORE,
        Node {
            width: px(HOTBAR_WIDTH + HOTBAR_DOCK_PADDING * 2.0),
            padding: UiRect::all(px(HOTBAR_DOCK_PADDING)),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(6),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(20)),
            ..default()
        },
        glass_gradient(),
        BorderColor::all(COLOR_BORDER_SUBTLE),
        surface_shadow(0.45, 6.0, 18.0),
        children![health_row(), hotbar()],
    )
}

/// Color of the health bar fill for a health fraction in `0..=1`.
pub fn health_color(fraction: f32) -> Color {
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction >= 0.5 {
        COLOR_JADE
    } else if fraction >= 0.25 {
        Color::srgb(1.0, 0.72, 0.28)
    } else {
        COLOR_CRIMSON
    }
}

fn health_row() -> impl Bundle {
    (
        Name::new("Health Bar"),
        Pickable::IGNORE,
        Node {
            width: percent(100),
            height: px(HOTBAR_DOCK_HEALTH_HEIGHT - 6.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(8),
            ..default()
        },
        children![
            (
                Pickable::IGNORE,
                Node {
                    width: px(7),
                    height: px(7),
                    border_radius: BorderRadius::all(px(2)),
                    ..default()
                },
                UiTransform::from_rotation(Rot2::degrees(45.0)),
                BackgroundColor(COLOR_ACCENT),
            ),
            (
                Pickable::IGNORE,
                Node {
                    flex_grow: 1.0,
                    height: px(11),
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::MAX,
                    overflow: Overflow::clip(),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.015, 0.025, 0.05, 0.82)),
                BorderColor::all(Color::srgba(1.0, 0.92, 0.80, 0.10)),
                children![(
                    HealthBarFill,
                    Pickable::IGNORE,
                    Node {
                        width: percent(100),
                        height: percent(100),
                        border_radius: BorderRadius::MAX,
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    BackgroundColor(health_color(1.0)),
                    children![(
                        Pickable::IGNORE,
                        Node {
                            width: percent(100),
                            height: px(2),
                            border_radius: BorderRadius::MAX,
                            ..default()
                        },
                        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.24)),
                    )],
                )],
            ),
            (
                HealthValueText,
                text_node("100 / 100", 10.0, COLOR_TEXT_DIM)
            ),
        ],
    )
}

fn hotbar() -> impl Bundle {
    (
        Name::new("Hotbar"),
        Pickable::IGNORE,
        Node {
            flex_direction: FlexDirection::Row,
            column_gap: px(HOTBAR_GAP),
            ..default()
        },
        children![
            hotbar_slot(0),
            hotbar_slot(1),
            hotbar_slot(2),
            hotbar_slot(3),
        ],
    )
}

fn hotbar_slot(index: usize) -> impl Bundle {
    let item = &HOTBAR_ITEMS[index];
    let colors = ButtonColors::selectable(
        Color::srgba(0.16, 0.21, 0.32, 0.72),
        Color::srgba(0.24, 0.29, 0.42, 0.88),
        Color::srgba(0.33, 0.25, 0.18, 0.94),
        Color::srgba(0.50, 0.31, 0.12, 0.92),
        Color::srgba(1.0, 0.92, 0.80, 0.12),
        Color::srgba(1.0, 0.92, 0.80, 0.38),
        COLOR_ACCENT_BRIGHT,
        COLOR_ACCENT,
    );

    (
        Name::new(format!("Hotbar Slot {}", index + 1)),
        Button,
        ActivateOnPress,
        Hovered::default(),
        HotbarSlot(index),
        colors,
        Node {
            width: px(HOTBAR_SLOT_SIZE),
            height: px(HOTBAR_SLOT_SIZE),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            row_gap: px(3),
            border: UiRect::all(px(2)),
            border_radius: BorderRadius::all(px(15)),
            ..default()
        },
        BackgroundColor(colors.normal),
        BorderColor::all(colors.border_normal),
        Outline::new(px(2), px(0), Color::NONE),
        children![
            (
                Pickable::IGNORE,
                Node {
                    width: px(24),
                    height: px(24),
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(8)),
                    ..default()
                },
                BackgroundColor(item.color),
                BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.30)),
            ),
            text_node(item.name, 9.5, COLOR_TEXT_DIM),
            (
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(4),
                    top: px(3),
                    padding: UiRect::axes(px(4), px(1)),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.02, 0.03, 0.06, 0.72)),
                children![text_node(format!("{}", index + 1), 8.5, COLOR_TEXT_MUTED)],
            ),
        ],
    )
}

/// Number keys 1-4 select hotbar slots.
pub fn hotbar_keys(keys: Res<ButtonInput<KeyCode>>, mut selection: ResMut<HotbarSelection>) {
    let chosen = if keys.just_pressed(KeyCode::Digit1) || keys.just_pressed(KeyCode::Numpad1) {
        Some(0)
    } else if keys.just_pressed(KeyCode::Digit2) || keys.just_pressed(KeyCode::Numpad2) {
        Some(1)
    } else if keys.just_pressed(KeyCode::Digit3) || keys.just_pressed(KeyCode::Numpad3) {
        Some(2)
    } else if keys.just_pressed(KeyCode::Digit4) || keys.just_pressed(KeyCode::Numpad4) {
        Some(3)
    } else {
        None
    };
    if let Some(index) = chosen
        && selection.0 != index
    {
        selection.select(index);
    }
}

/// Keep the `ButtonSelected` marker on the slot matching [`HotbarSelection`].
pub fn sync_hotbar_selection(
    selection: Res<HotbarSelection>,
    mut commands: Commands,
    slots: Query<(Entity, &HotbarSlot, Has<ButtonSelected>)>,
) {
    for (entity, slot, is_selected) in &slots {
        let should_select = slot.0 == selection.0;
        if should_select && !is_selected {
            commands.entity(entity).insert(ButtonSelected);
        } else if !should_select && is_selected {
            commands.entity(entity).remove::<ButtonSelected>();
        }
    }
}

/// FPS label updates per second.
pub const FPS_UPDATE_HZ: f32 = 4.0;
/// Exponential smoothing applied to each FPS sample (0..1).
pub const FPS_SMOOTHING: f32 = 0.15;

/// Blend one frame-rate sample into the running average. A non-positive
/// average (first sample) starts from the sample itself.
pub fn smooth_fps(average: f32, sample: f32) -> f32 {
    if average <= 0.0 {
        sample
    } else {
        average + (sample - average) * FPS_SMOOTHING
    }
}

/// Format a frame rate for the HUD chip.
pub fn fps_label(fps: f32) -> String {
    format!("{:.0} FPS", fps.max(0.0))
}

/// Update the FPS chip from real frame time, smoothed and rate-limited so
/// the text entity is only touched a few times per second.
pub fn update_fps(
    time: Res<Time<Real>>,
    mut smoothed: Local<f32>,
    mut elapsed: Local<f32>,
    mut label: Local<String>,
    mut texts: Query<&mut Text, With<DisplayingFps>>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    *smoothed = smooth_fps(*smoothed, 1.0 / dt);
    *elapsed += dt;
    if *elapsed < 1.0 / FPS_UPDATE_HZ && !label.is_empty() {
        return;
    }
    *elapsed = 0.0;
    let next = fps_label(*smoothed);
    if *label != next {
        *label = next;
        for mut text in &mut texts {
            text.0 = label.clone();
        }
    }
}

/// Mirror the lighting clock into the top bar chip. The formatted label
/// only changes once per game minute, so the string is rebuilt (and the
/// text node touched) only when the rounded minute actually rolls over.
pub fn update_top_bar_clock(
    lighting: Res<Lighting>,
    mut clocks: Query<&mut Text, With<TopBarClock>>,
    mut last_minute: Local<Option<u64>>,
) {
    let minute_key = (lighting.clock_time.rem_euclid(24.0) * 60.0).round() as u64 % 1440;
    if *last_minute == Some(minute_key) {
        return;
    }
    *last_minute = Some(minute_key);
    let label = lighting.clock_label();
    for mut clock in &mut clocks {
        if clock.0 != label {
            clock.0 = label.clone();
        }
    }
}

/// Mirror the player's [`Health`] into the health bar and its numeric label.
/// The numeric label is formatted only when the displayed integer changes,
/// not once per frame.
pub fn update_health_bar(
    players: Query<&Health, With<Player>>,
    mut fills: Query<(&mut Node, &mut BackgroundColor), With<HealthBarFill>>,
    mut values: Query<&mut Text, With<HealthValueText>>,
    mut last_shown_max: Local<Option<(i64, i64)>>,
) {
    let Ok(health) = players.single() else {
        return;
    };
    let fraction = health.fraction();

    if let Ok((mut node, mut background)) = fills.single_mut() {
        let width = percent(fraction * 100.0);
        if node.width != width {
            node.width = width;
        }
        let color = health_color(fraction);
        if background.0 != color {
            background.0 = color;
        }
    }

    let shown_current = health.current.clamp(0.0, health.max).ceil() as i64;
    let shown_max = health.max.ceil() as i64;
    if *last_shown_max != Some((shown_current, shown_max)) {
        *last_shown_max = Some((shown_current, shown_max));
        if let Ok(mut value) = values.single_mut() {
            value.0 = format!("{shown_current} / {shown_max}");
        }
    }
}

type ChatAuthorQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static ChatLineIndex,
        &'static mut Text,
        &'static mut TextColor,
    ),
    (With<ChatLineIndex>, Without<ChatLineMessage>),
>;

/// Mirror the most recent [`ChatLog`] lines into the chat box slots.
pub fn update_chat_display(
    log: Res<ChatLog>,
    mut authors: ChatAuthorQuery,
    mut messages: Query<(&ChatLineIndex, &mut TextSpan), With<ChatLineMessage>>,
) {
    let visible = log.recent(CHAT_VISIBLE_LINES);
    let first_slot = CHAT_VISIBLE_LINES.saturating_sub(visible.len());

    for (slot, mut author_text, mut author_color) in &mut authors {
        let line = slot
            .0
            .checked_sub(first_slot)
            .and_then(|index| visible.get(index));
        match line {
            Some(line) => {
                // Compare without allocating the formatted label every frame.
                let label_matches = author_text.0.len() == line.author.len() + 2
                    && author_text.0.starts_with(line.author.as_str())
                    && author_text.0.ends_with(": ");
                if !label_matches {
                    author_text.0 = format!("{}: ", line.author);
                }
                let color = chat_author_color(&line.author);
                if author_color.0 != color {
                    author_color.0 = color;
                }
            }
            None => {
                if !author_text.0.is_empty() {
                    author_text.0.clear();
                }
            }
        }
    }

    for (slot, mut message) in &mut messages {
        let text = slot
            .0
            .checked_sub(first_slot)
            .and_then(|index| visible.get(index))
            .map(|line| line.text.as_str())
            .unwrap_or("");
        if message.0 != text {
            message.0 = text.to_owned();
        }
    }
}

/// Screen-space rectangle (logical pixels) covered by the hotbar, expanded by
/// a small finger-friendly margin.
pub fn hotbar_screen_rect(window_size: Vec2) -> Rect {
    let dock_width = HOTBAR_WIDTH + HOTBAR_DOCK_PADDING * 2.0;
    let dock_height = HOTBAR_DOCK_PADDING * 2.0 + HOTBAR_DOCK_HEALTH_HEIGHT + HOTBAR_SLOT_SIZE;
    let left = (window_size.x - dock_width) * 0.5;
    let top = window_size.y - HOTBAR_BOTTOM_MARGIN - dock_height;
    let margin = 6.0;
    Rect::new(
        (left - margin).max(0.0),
        (top - margin).max(0.0),
        (left + dock_width + margin).min(window_size.x),
        (window_size.y - HOTBAR_BOTTOM_MARGIN + margin).min(window_size.y),
    )
}

/// Keep the touch-blocking zones in sync with the window size so taps on the
/// hotbar never steer or rotate the camera.
pub fn update_touch_zones(
    windows: Query<&Window, With<PrimaryWindow>>,
    mut zones: ResMut<TouchBlockedZones>,
) {
    let rects = match windows.single() {
        Ok(window) => vec![hotbar_screen_rect(Vec2::new(
            window.width(),
            window.height(),
        ))],
        Err(_) => Vec::new(),
    };
    if zones.rects != rects {
        zones.set(rects);
    }
}

/// Update the HUD title text (used when switching templates).
pub fn set_top_bar_title(title: &mut Text, name: &str) {
    if title.0 != name {
        title.0 = name.to_owned();
    }
}

/// Mirror the current template name into the top bar title.
pub fn update_top_bar_title(
    registry: Res<TemplateRegistry>,
    current: Res<CurrentTemplate>,
    mut titles: Query<&mut Text, With<TopBarTitle>>,
) {
    let name = registry.name(current.0);
    for mut title in &mut titles {
        set_top_bar_title(&mut title, name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::HOTBAR_SLOT_COUNT;

    #[test]
    fn hotbar_geometry_matches_slot_count() {
        assert_eq!(HOTBAR_SLOT_COUNT, 4);
        assert_eq!(HOTBAR_WIDTH, 242.0);
        assert_eq!(HOTBAR_SLOT_SIZE, 56.0);
    }

    #[test]
    fn hotbar_rect_is_centered_at_bottom() {
        let size = Vec2::new(393.0, 873.0);
        let rect = hotbar_screen_rect(size);
        let center_x = (rect.min.x + rect.max.x) * 0.5;
        assert!((center_x - size.x * 0.5).abs() < 1e-3);
        assert!(rect.contains(Vec2::new(196.5, 873.0 - 14.0 - 28.0)));
        // Well above the hotbar is not blocked.
        assert!(!rect.contains(Vec2::new(196.5, 400.0)));
        // Clamped to the window on a tiny window.
        let tiny = hotbar_screen_rect(Vec2::new(100.0, 60.0));
        assert!(tiny.min.x >= 0.0 && tiny.min.y >= 0.0);
        assert!(tiny.max.x <= 100.0 && tiny.max.y <= 60.0);
    }

    #[test]
    fn hud_bundles_have_no_duplicate_components() {
        let mut world = World::new();
        world.spawn(hud_bundle("Baseplate".into()));
        for slot in 0..HOTBAR_SLOT_COUNT {
            world.spawn(hotbar_slot(slot));
        }
    }

    #[test]
    fn fps_smoothing_and_label() {
        // First sample seeds the average.
        assert_eq!(smooth_fps(0.0, 60.0), 60.0);
        // Later samples move it partway toward the new value.
        let smoothed = smooth_fps(60.0, 30.0);
        assert!(smoothed < 60.0 && smoothed > 30.0);
        assert!((smoothed - (60.0 - 30.0 * FPS_SMOOTHING)).abs() < 1e-5);

        assert_eq!(fps_label(59.6), "60 FPS");
        assert_eq!(fps_label(0.0), "0 FPS");
        assert_eq!(fps_label(-5.0), "0 FPS");
    }

    #[test]
    fn health_colors_change_with_fraction() {
        assert_eq!(health_color(1.0), health_color(0.6));
        assert_ne!(health_color(1.0), health_color(0.4));
        assert_ne!(health_color(0.4), health_color(0.1));
        assert_eq!(health_color(0.0), health_color(-1.0));
        assert_eq!(health_color(2.0), health_color(1.0));
    }
}
