//! Pause menu shown while [`AppState::Paused`].
//!
//! Buttons: Resume, Reset Character (respawns and resumes), Leave (exits the
//! app), plus lighting settings that cycle the quality preset, jump to the
//! next time-of-day preset and toggle the automatic day/night cycle. The
//! menu root carries `DespawnOnExit(AppState::Paused)` so it disappears when
//! play resumes.

use bevy::{
    picking::{hover::Hovered, Pickable},
    prelude::*,
    ui_widgets::{ActivateOnPress, Button},
};

use crate::{
    AppState,
    lighting::Lighting,
};

use super::{
    ButtonColors, PauseAction, COLOR_TEXT, COLOR_TEXT_DIM, text_node,
};

/// Dynamic value labels inside the pause-menu setting buttons.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseValueLabel {
    Quality,
    Time,
    DayCycle,
}

const COLOR_MENU_PANEL: Color = Color::srgba(0.09, 0.10, 0.14, 0.97);
const COLOR_MENU_BORDER: Color = Color::srgba(1.0, 1.0, 1.0, 0.12);
const COLOR_SECTION_TITLE: Color = Color::srgba(0.86, 0.89, 0.96, 0.55);
const COLOR_HINT: Color = Color::srgba(0.86, 0.89, 0.96, 0.5);

const PRIMARY_BUTTON: ButtonColors = ButtonColors::simple(
    Color::srgb(0.17, 0.47, 0.92),
    Color::srgb(0.25, 0.56, 1.0),
    Color::srgb(0.13, 0.37, 0.76),
    Color::srgba(1.0, 1.0, 1.0, 0.16),
    Color::srgba(1.0, 1.0, 1.0, 0.34),
    Color::srgba(1.0, 1.0, 1.0, 0.22),
);

const SECONDARY_BUTTON: ButtonColors = ButtonColors::simple(
    Color::srgba(1.0, 1.0, 1.0, 0.08),
    Color::srgba(1.0, 1.0, 1.0, 0.17),
    Color::srgba(1.0, 1.0, 1.0, 0.25),
    Color::srgba(1.0, 1.0, 1.0, 0.10),
    Color::srgba(1.0, 1.0, 1.0, 0.26),
    Color::srgba(1.0, 1.0, 1.0, 0.34),
);

const DANGER_BUTTON: ButtonColors = ButtonColors::simple(
    Color::srgb(0.58, 0.17, 0.19),
    Color::srgb(0.74, 0.23, 0.25),
    Color::srgb(0.46, 0.12, 0.14),
    Color::srgba(1.0, 1.0, 1.0, 0.12),
    Color::srgba(1.0, 1.0, 1.0, 0.30),
    Color::srgba(1.0, 1.0, 1.0, 0.18),
);

/// Spawn the pause menu when the game enters [`AppState::Paused`].
pub fn spawn_pause_menu(mut commands: Commands, lighting: Res<Lighting>) {
    let quality_label = lighting.quality.label().to_owned();
    let time_label = lighting.clock_label();
    let cycle_label = if lighting.cycle_enabled() {
        "On".to_owned()
    } else {
        "Off".to_owned()
    };

    commands.spawn((
        Name::new("Pause Menu"),
        DespawnOnExit(AppState::Paused),
        GlobalZIndex(100),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(Color::srgba(0.02, 0.03, 0.05, 0.62)),
        children![(
            Name::new("Pause Panel"),
            Node {
                width: percent(88),
                max_width: px(380),
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                padding: UiRect::all(px(16)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(16)),
                ..default()
            },
            BackgroundColor(COLOR_MENU_PANEL),
            BorderColor::all(COLOR_MENU_BORDER),
            children![
                menu_header(),
                action_button("Resume", PauseAction::Resume, PRIMARY_BUTTON),
                action_button(
                    "Reset Character",
                    PauseAction::ResetCharacter,
                    SECONDARY_BUTTON,
                ),
                action_button("Leave", PauseAction::Leave, DANGER_BUTTON),
                section_header("LIGHTING"),
                setting_button(
                    "Quality",
                    PauseValueLabel::Quality,
                    quality_label,
                    PauseAction::CycleQuality,
                ),
                setting_button(
                    "Time of Day",
                    PauseValueLabel::Time,
                    time_label,
                    PauseAction::CycleTime,
                ),
                setting_button(
                    "Day/Night Cycle",
                    PauseValueLabel::DayCycle,
                    cycle_label,
                    PauseAction::ToggleDayCycle,
                ),
                controls_hint(),
            ],
        )],
    ));
}

fn menu_header() -> impl Bundle {
    (
        Pickable::IGNORE,
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(2),
            margin: UiRect::bottom(px(4)),
            ..default()
        },
        children![
            text_node("Blocky Template", 24.0, COLOR_TEXT),
            text_node("Game Paused", 12.0, COLOR_TEXT_DIM),
        ],
    )
}

fn action_button(label: &'static str, action: PauseAction, colors: ButtonColors) -> impl Bundle {
    (
        Button,
        ActivateOnPress,
        Hovered::default(),
        action,
        colors,
        Node {
            width: percent(100),
            height: px(44),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(10)),
            ..default()
        },
        BackgroundColor(colors.normal),
        BorderColor::all(colors.border_normal),
        children![(text_node(label, 16.0, COLOR_TEXT))],
    )
}

fn section_header(title: &'static str) -> impl Bundle {
    (
        Pickable::IGNORE,
        Node {
            width: percent(100),
            margin: UiRect::top(px(6)),
            ..default()
        },
        children![(text_node(title, 10.5, COLOR_SECTION_TITLE))],
    )
}

fn setting_button(
    label: &'static str,
    value_label: PauseValueLabel,
    initial_value: String,
    action: PauseAction,
) -> impl Bundle {
    let colors = SECONDARY_BUTTON;
    (
        Button,
        ActivateOnPress,
        Hovered::default(),
        action,
        colors,
        Node {
            width: percent(100),
            height: px(40),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            padding: UiRect::axes(px(12), px(0)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(9)),
            ..default()
        },
        BackgroundColor(colors.normal),
        BorderColor::all(colors.border_normal),
        children![
            text_node(label, 13.0, COLOR_TEXT),
            (value_label, text_node(initial_value, 13.0, COLOR_TEXT_DIM)),
        ],
    )
}

fn controls_hint() -> impl Bundle {
    let hint = if cfg!(target_os = "android") {
        "Left stick move | Right drag look | Pinch zoom"
    } else {
        "WASD move | Space jump | RMB look | Wheel zoom"
    };
    (
        Pickable::IGNORE,
        Node {
            width: percent(100),
            margin: UiRect::top(px(4)),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(text_node(hint, 10.0, COLOR_HINT))],
    )
}

/// Refresh the dynamic value labels while the pause menu is open.
pub fn update_pause_values(
    lighting: Res<Lighting>,
    mut labels: Query<(&PauseValueLabel, &mut Text)>,
) {
    for (label, mut text) in &mut labels {
        let value = match label {
            PauseValueLabel::Quality => lighting.quality.label().to_owned(),
            PauseValueLabel::Time => lighting.clock_label(),
            PauseValueLabel::DayCycle => {
                if lighting.cycle_enabled() {
                    "On".to_owned()
                } else {
                    "Off".to_owned()
                }
            }
        };
        if text.0 != value {
            text.0 = value;
        }
    }
}
