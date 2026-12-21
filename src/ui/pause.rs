//! Pause menu shown while [`AppState::Paused`].
//!
//! Buttons: Resume, Reset Character (respawns and resumes), Leave (exits the
//! app), a world picker built from [`TemplateRegistry`] (the current template
//! is highlighted and selecting any entry loads it and resumes play), and
//! lighting settings that cycle the quality preset, jump to the next
//! time-of-day preset and toggle the automatic day/night cycle.
//!
//! On wide windows (landscape phones, tablets, desktop) the menu uses two
//! columns so it fits short landscape screens; on narrow (portrait) windows it
//! stacks into one column. The menu root carries
//! `DespawnOnExit(AppState::Paused)` so it disappears when play resumes.

use bevy::{
    picking::{Pickable, hover::Hovered},
    prelude::*,
    time::Real,
    ui_widgets::{Activate, ActivateOnPress, Button},
    window::PrimaryWindow,
};

use crate::loading::{ease_out_back, ease_out_cubic};

use crate::{
    AppState,
    camera::CameraSettings,
    lighting::Lighting,
    templates::{CurrentTemplate, TemplateDefinition, TemplateId, TemplateRegistry},
};

use super::{ButtonColors, ButtonSelected, COLOR_TEXT, COLOR_TEXT_DIM, PauseAction, text_node};

/// Minimum logical window width for the two-column pause layout.
pub const PAUSE_TWO_COLUMN_MIN_WIDTH: f32 = 640.0;

/// Whether the pause menu should lay out in two columns for a window of
/// `window_width` logical pixels.
pub fn pause_menu_two_columns(window_width: f32) -> bool {
    window_width >= PAUSE_TWO_COLUMN_MIN_WIDTH
}

/// Page shown by the pause-menu tab bar.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PauseTab {
    #[default]
    Actions,
    Worlds,
    Settings,
}

/// Marker for a pause-menu tab button.
#[derive(Component, Debug)]
pub(super) struct PauseTabButton(PauseTab);

/// Marker for the pause panel, animated in with a scale pop on open.
#[derive(Component, Debug)]
pub(super) struct PausePanel;

/// Marker for a pause-menu page controlled by the tab bar.
#[derive(Component, Debug)]
pub(super) struct PauseTabContent(PauseTab);

/// Dynamic value labels inside the pause-menu setting buttons.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseValueLabel {
    Quality,
    Time,
    DayCycle,
    ToneMapping,
    GraphicsApi,
    Sensitivity,
    InvertY,
}

const COLOR_MENU_PANEL: Color = Color::srgba(0.08, 0.10, 0.15, 0.97);
const COLOR_MENU_BORDER: Color = Color::srgba(1.0, 1.0, 1.0, 0.16);
const COLOR_SECTION_TITLE: Color = Color::srgba(0.86, 0.89, 0.96, 0.55);
const COLOR_HINT: Color = Color::srgba(0.86, 0.89, 0.96, 0.5);
/// Brand accent (warm orange against the slate panel): primary actions,
/// selected tab, and setting values.
const COLOR_ACCENT: Color = Color::srgb(0.98, 0.50, 0.14);

const PRIMARY_BUTTON: ButtonColors = ButtonColors::simple(
    Color::srgb(0.92, 0.42, 0.08),
    Color::srgb(1.0, 0.52, 0.14),
    Color::srgb(0.78, 0.34, 0.06),
    Color::srgba(1.0, 1.0, 1.0, 0.20),
    Color::srgba(1.0, 1.0, 1.0, 0.38),
    Color::srgba(1.0, 1.0, 1.0, 0.26),
);

const SECONDARY_BUTTON: ButtonColors = ButtonColors::simple(
    Color::srgba(1.0, 1.0, 1.0, 0.08),
    Color::srgba(1.0, 1.0, 1.0, 0.17),
    Color::srgba(1.0, 1.0, 1.0, 0.25),
    Color::srgba(1.0, 1.0, 1.0, 0.10),
    Color::srgba(1.0, 1.0, 1.0, 0.26),
    Color::srgba(1.0, 1.0, 1.0, 0.34),
);

const TAB_BUTTON: ButtonColors = ButtonColors::selectable(
    Color::srgba(1.0, 1.0, 1.0, 0.06),
    Color::srgba(1.0, 1.0, 1.0, 0.14),
    Color::srgba(1.0, 1.0, 1.0, 0.2),
    Color::srgb(0.92, 0.42, 0.08),
    Color::srgba(1.0, 1.0, 1.0, 0.08),
    Color::srgba(1.0, 1.0, 1.0, 0.22),
    Color::srgba(1.0, 1.0, 1.0, 0.3),
    Color::srgb(1.0, 0.72, 0.45),
);

const DANGER_BUTTON: ButtonColors = ButtonColors::simple(
    Color::srgb(0.58, 0.17, 0.19),
    Color::srgb(0.74, 0.23, 0.25),
    Color::srgb(0.46, 0.12, 0.14),
    Color::srgba(1.0, 1.0, 1.0, 0.12),
    Color::srgba(1.0, 1.0, 1.0, 0.30),
    Color::srgba(1.0, 1.0, 1.0, 0.18),
);

/// World buttons: secondary look, with a blue "selected" state for the
/// template that is currently loaded.
const WORLD_BUTTON: ButtonColors = ButtonColors::selectable(
    Color::srgba(1.0, 1.0, 1.0, 0.08),
    Color::srgba(1.0, 1.0, 1.0, 0.17),
    Color::srgba(1.0, 1.0, 1.0, 0.25),
    Color::srgba(0.16, 0.42, 0.82, 0.92),
    Color::srgba(1.0, 1.0, 1.0, 0.10),
    Color::srgba(1.0, 1.0, 1.0, 0.26),
    Color::srgba(1.0, 1.0, 1.0, 0.34),
    Color::srgb(0.48, 0.72, 1.0),
);

struct PauseValues {
    quality: &'static str,
    time: String,
    day_cycle: &'static str,
    tone_mapping: &'static str,
    graphics_api: String,
    sensitivity: String,
    invert_y: &'static str,
}

impl PauseValues {
    fn read(
        lighting: &Lighting,
        camera: &CameraSettings,
        graphics_api: &crate::GraphicsApiSetting,
    ) -> Self {
        Self {
            quality: lighting.quality.label(),
            time: lighting.clock_label(),
            day_cycle: if lighting.cycle_enabled() {
                "On"
            } else {
                "Off"
            },
            tone_mapping: lighting.tone_mapping.label(),
            graphics_api: format!("{} (restart)", graphics_api.label()),
            sensitivity: format!("{:.1}x", camera.sensitivity_multiplier),
            invert_y: if camera.invert_y { "On" } else { "Off" },
        }
    }
}

/// Spawn the pause menu when the game enters [`AppState::Paused`].
#[allow(clippy::too_many_arguments)]
pub fn spawn_pause_menu(
    mut commands: Commands,
    lighting: Res<Lighting>,
    camera_settings: Res<CameraSettings>,
    registry: Res<TemplateRegistry>,
    current: Res<CurrentTemplate>,
    active_tab: Res<PauseTab>,
    windows: Query<&Window, With<PrimaryWindow>>,
    graphics_api: Res<crate::GraphicsApiSetting>,
) {
    let window_width = windows
        .single()
        .map(|window| window.width())
        .unwrap_or(1280.0);
    let window_height = windows
        .single()
        .map(|window| window.height())
        .unwrap_or(720.0);
    // Short landscape screens get slightly shorter setting rows so the
    // whole Settings page fits the panel instead of clipping its tail.
    let compact = window_height < 400.0;
    let two_columns = pause_menu_two_columns(window_width);
    let values = PauseValues::read(&lighting, &camera_settings, &graphics_api);
    let current_id = current.0;
    let active = *active_tab;

    commands
        .spawn((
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
        ))
        .with_children(|root| {
            root.spawn((
                Name::new("Pause Panel"),
                PausePanel,
                Pickable::IGNORE,
                BoxShadow::new(
                    Color::srgba(0.0, 0.0, 0.0, 0.6),
                    px(0),
                    px(14),
                    px(0),
                    px(36),
                ),
                Node {
                    width: percent(if two_columns { 92.0 } else { 88.0 }),
                    max_width: px(if two_columns { 680.0 } else { 400.0 }),
                    max_height: percent(96.0),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Stretch,
                    row_gap: px(6),
                    padding: UiRect::all(px(14)),
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(24)),
                    overflow: Overflow::clip(),
                    ..default()
                },
                BackgroundColor(COLOR_MENU_PANEL),
                BorderColor::all(COLOR_MENU_BORDER),
            ))
            .with_children(|panel| {
                panel.spawn(menu_header());
                panel
                    .spawn((
                        Name::new("Pause Tabs"),
                        Pickable::IGNORE,
                        Node {
                            width: percent(100),
                            height: px(42),
                            flex_direction: FlexDirection::Row,
                            column_gap: px(6),
                            ..default()
                        },
                    ))
                    .with_children(|bar| {
                        spawn_tab_button(bar, PauseTab::Actions, "Play", active);
                        spawn_tab_button(bar, PauseTab::Worlds, "Worlds", active);
                        spawn_tab_button(bar, PauseTab::Settings, "Settings", active);
                    });
                panel
                    .spawn((
                        Name::new("Pause Content"),
                        Pickable::IGNORE,
                        Node {
                            width: percent(100),
                            flex_grow: 1.0,
                            ..default()
                        },
                    ))
                    .with_children(|content| {
                        content
                            .spawn(tab_page(PauseTab::Actions, active, FlexDirection::Column))
                            .with_children(|page| {
                                spawn_actions(page);
                                page.spawn(controls_hint());
                            });
                        content
                            .spawn(tab_page(PauseTab::Worlds, active, FlexDirection::Column))
                            .with_children(|page| {
                                spawn_world_picker(page, &registry, current_id);
                            });
                        content
                            .spawn(tab_page(
                                PauseTab::Settings,
                                active,
                                if two_columns {
                                    FlexDirection::Row
                                } else {
                                    FlexDirection::Column
                                },
                            ))
                            .with_children(|page| {
                                if two_columns {
                                    page.spawn((Pickable::IGNORE, column_node())).with_children(
                                        |left| {
                                            spawn_lighting_section(left, &values, compact);
                                        },
                                    );
                                    page.spawn((Pickable::IGNORE, column_node())).with_children(
                                        |right| {
                                            spawn_controls_section(right, &values, compact);
                                        },
                                    );
                                } else {
                                    spawn_lighting_section(page, &values, compact);
                                    spawn_controls_section(page, &values, compact);
                                }
                            });
                    });
                panel.spawn(pause_footer());
            });
        });
}

fn spawn_tab_button(
    bar: &mut ChildSpawnerCommands,
    tab: PauseTab,
    label: &'static str,
    active: PauseTab,
) {
    let colors = TAB_BUTTON;
    let mut button = bar.spawn((
        Name::new(format!("Pause Tab - {label}")),
        Button,
        ActivateOnPress,
        Hovered::default(),
        PauseTabButton(tab),
        colors,
        Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            height: px(42),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(12)),
            ..default()
        },
        BackgroundColor(colors.normal),
        BorderColor::all(colors.border_normal),
        children![(text_node(label, 13.0, COLOR_TEXT))],
    ));
    if tab == active {
        button.insert(ButtonSelected);
    }
}

fn tab_page(tab: PauseTab, active: PauseTab, direction: FlexDirection) -> impl Bundle {
    (
        PauseTabContent(tab),
        Pickable::IGNORE,
        Node {
            width: percent(100),
            height: percent(100),
            display: if tab == active {
                Display::Flex
            } else {
                Display::None
            },
            flex_direction: direction,
            column_gap: px(14),
            row_gap: px(8),
            ..default()
        },
    )
}

/// Switch the visible page and the selected tab marker.
pub(super) fn sync_pause_tabs(
    tab: Res<PauseTab>,
    mut commands: Commands,
    mut contents: Query<(&PauseTabContent, &mut Node)>,
    buttons: Query<(Entity, &PauseTabButton, Has<ButtonSelected>)>,
) {
    if !tab.is_changed() {
        return;
    }
    for (content, mut node) in &mut contents {
        node.display = if content.0 == *tab {
            Display::Flex
        } else {
            Display::None
        };
    }
    for (entity, button, selected) in &buttons {
        let should_select = button.0 == *tab;
        if should_select && !selected {
            commands.entity(entity).insert(ButtonSelected);
        } else if !should_select && selected {
            commands.entity(entity).remove::<ButtonSelected>();
        }
    }
}

/// Handle taps on the tab bar.
pub(super) fn on_pause_tab_activate(
    activate: On<Activate>,
    buttons: Query<&PauseTabButton>,
    mut tab: ResMut<PauseTab>,
) {
    if let Ok(button) = buttons.get(activate.entity)
        && *tab != button.0
    {
        *tab = button.0;
    }
}

/// Panel entrance scale over the first 280 ms after the menu spawns:
/// starts slightly small, overshoots a touch (ease-out-back "pop"),
/// settles at exactly 1.0.
pub fn pause_panel_scale(elapsed: f32) -> f32 {
    let p = (elapsed / 0.28).clamp(0.0, 1.0);
    0.92 + 0.08 * ease_out_back(p)
}

/// Horizontal slide offset for a tab page right after switching to it:
/// starts 16 px to the right and eases to 0 over 220 ms.
pub fn tab_slide_offset(elapsed_after_switch: f32) -> f32 {
    16.0 * (1.0 - ease_out_cubic((elapsed_after_switch / 0.22).clamp(0.0, 1.0)))
}

/// Pop the panel in whenever it is (re)spawned.
pub(super) fn animate_pause_panel(
    time: Res<Time<Real>>,
    mut panels: Query<&mut UiTransform, With<PausePanel>>,
    added: Query<(), Added<PausePanel>>,
    mut elapsed: Local<f32>,
) {
    if added.iter().next().is_some() {
        *elapsed = 0.0;
    }
    *elapsed += time.delta_secs();
    let scale = Vec2::splat(pause_panel_scale(*elapsed));
    for mut transform in &mut panels {
        if transform.scale != scale {
            transform.scale = scale;
        }
    }
}

/// Slide the newly selected tab page in from the right.
pub(super) fn animate_tab_pages(
    time: Res<Time<Real>>,
    tab: Res<PauseTab>,
    mut pages: Query<(&PauseTabContent, &mut UiTransform)>,
    mut elapsed: Local<f32>,
) {
    if tab.is_changed() {
        *elapsed = 0.0;
    }
    *elapsed += time.delta_secs();
    let offset = tab_slide_offset(*elapsed);
    for (content, mut transform) in &mut pages {
        let target = if content.0 == *tab {
            Val2::px(offset, 0.0)
        } else {
            Val2::ZERO
        };
        if transform.translation != target {
            transform.translation = target;
        }
    }
}

/// Open the pause menu on the first page every time.
pub(super) fn reset_pause_tab(mut tab: ResMut<PauseTab>) {
    if *tab != PauseTab::default() {
        *tab = PauseTab::default();
    }
}

fn column_node() -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        flex_grow: 1.0,
        flex_basis: px(0),
        min_width: px(0),
        row_gap: px(6),
        ..default()
    }
}

fn pause_footer() -> impl Bundle {
    (
        Pickable::IGNORE,
        Node {
            width: percent(100),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(text_node("Esc or Resume to continue", 10.0, COLOR_HINT))],
    )
}

fn menu_header() -> impl Bundle {
    (
        Pickable::IGNORE,
        Node {
            width: percent(100),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::FlexStart,
            justify_content: JustifyContent::SpaceBetween,
            margin: UiRect::bottom(px(4)),
            ..default()
        },
        children![
            (
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(2),
                    ..default()
                },
                children![(
                    Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: px(8),
                        ..default()
                    },
                    children![
                        (
                            Node {
                                width: px(10),
                                height: px(10),
                                border_radius: BorderRadius::MAX,
                                ..default()
                            },
                            BackgroundColor(COLOR_ACCENT),
                        ),
                        text_node("StudLume", 22.0, COLOR_TEXT),
                        text_node("Paused", 12.0, COLOR_TEXT_DIM),
                    ],
                ),],
            ),
            text_node(concat!("v", env!("CARGO_PKG_VERSION")), 10.0, COLOR_HINT),
        ],
    )
}

fn spawn_actions(parent: &mut ChildSpawnerCommands) {
    parent.spawn(action_button("Resume", PauseAction::Resume, PRIMARY_BUTTON));
    parent.spawn(action_button(
        "Reset Character",
        PauseAction::ResetCharacter,
        SECONDARY_BUTTON,
    ));
    parent.spawn(action_button("Leave", PauseAction::Leave, DANGER_BUTTON));
}

fn spawn_world_picker(
    parent: &mut ChildSpawnerCommands,
    registry: &TemplateRegistry,
    current: TemplateId,
) {
    parent
        .spawn((
            Pickable::IGNORE,
            Node {
                width: percent(100),
                flex_direction: FlexDirection::Row,
                column_gap: px(6),
                ..default()
            },
        ))
        .with_children(|row| {
            for definition in registry.definitions() {
                spawn_world_button(row, definition, definition.id == current);
            }
        });
}

fn spawn_world_button(
    row: &mut ChildSpawnerCommands,
    definition: &TemplateDefinition,
    selected: bool,
) {
    let colors = WORLD_BUTTON;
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
        Name::new(format!("World Button - {}", definition.name)),
        Button,
        ActivateOnPress,
        Hovered::default(),
        PauseAction::LoadTemplate(definition.id),
        colors,
        Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            min_width: px(0),
            height: px(44),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            padding: UiRect::horizontal(px(4)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(12)),
            ..default()
        },
        BackgroundColor(background),
        BorderColor::all(border),
        children![text_node(definition.name, 12.5, COLOR_TEXT)],
    ));
    if selected {
        button.insert(ButtonSelected);
    }
}

fn spawn_lighting_section(parent: &mut ChildSpawnerCommands, values: &PauseValues, compact: bool) {
    let row_height = if compact { 38.0 } else { 44.0 };
    parent.spawn(section_header("GRAPHICS"));
    parent.spawn(setting_button(
        "Quality",
        PauseValueLabel::Quality,
        values.quality.to_owned(),
        PauseAction::CycleQuality,
        row_height,
    ));
    parent.spawn(setting_button(
        "Tone Mapping",
        PauseValueLabel::ToneMapping,
        values.tone_mapping.to_owned(),
        PauseAction::CycleToneMapping,
        row_height,
    ));
    parent.spawn(setting_button(
        "Graphics API",
        PauseValueLabel::GraphicsApi,
        values.graphics_api.clone(),
        PauseAction::CycleGraphicsApi,
        row_height,
    ));
}

fn spawn_controls_section(parent: &mut ChildSpawnerCommands, values: &PauseValues, compact: bool) {
    let row_height = if compact { 38.0 } else { 44.0 };
    parent.spawn(section_header("WORLD & CONTROLS"));
    parent.spawn(setting_button(
        "Time of Day",
        PauseValueLabel::Time,
        values.time.clone(),
        PauseAction::CycleTime,
        row_height,
    ));
    parent.spawn(setting_button(
        "Day/Night Cycle",
        PauseValueLabel::DayCycle,
        values.day_cycle.to_owned(),
        PauseAction::ToggleDayCycle,
        row_height,
    ));
    parent.spawn(setting_button(
        "Camera Sensitivity",
        PauseValueLabel::Sensitivity,
        values.sensitivity.clone(),
        PauseAction::CycleSensitivity,
        row_height,
    ));
    parent.spawn(setting_button(
        "Invert Y",
        PauseValueLabel::InvertY,
        values.invert_y.to_owned(),
        PauseAction::ToggleInvertY,
        row_height,
    ));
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
            height: px(48),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(14)),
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
    row_height: f32,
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
            height: px(row_height),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            padding: UiRect::axes(px(14), px(0)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(12)),
            ..default()
        },
        BackgroundColor(colors.normal),
        BorderColor::all(colors.border_normal),
        children![
            text_node(label, 14.0, COLOR_TEXT),
            (value_label, text_node(initial_value, 14.0, COLOR_ACCENT)),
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
    camera_settings: Res<CameraSettings>,
    graphics_api: Res<crate::GraphicsApiSetting>,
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
            PauseValueLabel::ToneMapping => lighting.tone_mapping.label().to_owned(),
            PauseValueLabel::GraphicsApi => {
                format!("{} (restart)", graphics_api.label())
            }
            PauseValueLabel::Sensitivity => {
                format!("{:.1}x", camera_settings.sensitivity_multiplier)
            }
            PauseValueLabel::InvertY => {
                if camera_settings.invert_y {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_motion_curves_pop_and_settle() {
        // Panel pop: starts small, overshoots past 1.0, settles at 1.0.
        assert!((pause_panel_scale(0.0) - 0.92).abs() < 1e-6);
        assert!(pause_panel_scale(0.2) > 1.0, "panel pop must overshoot");
        assert_eq!(pause_panel_scale(0.28), 1.0);
        assert_eq!(pause_panel_scale(2.0), 1.0);

        // Tab slide: starts offset, eases to zero and stays there.
        assert_eq!(tab_slide_offset(0.0), 16.0);
        let mid = tab_slide_offset(0.11);
        assert!(mid > 0.0 && mid < 16.0);
        assert_eq!(tab_slide_offset(0.22), 0.0);
        assert_eq!(tab_slide_offset(5.0), 0.0);
    }

    #[test]
    fn pause_layout_switches_at_wide_widths() {
        assert!(!pause_menu_two_columns(393.0));
        assert!(!pause_menu_two_columns(PAUSE_TWO_COLUMN_MIN_WIDTH - 0.5));
        assert!(pause_menu_two_columns(PAUSE_TWO_COLUMN_MIN_WIDTH));
        assert!(pause_menu_two_columns(1280.0));
    }

    #[test]
    fn pause_menu_has_no_duplicate_components() {
        use bevy::ecs::system::RunSystemOnce;

        // Both layout branches (stacked portrait and two-column landscape).
        for width in [393, 1280] {
            let mut world = World::new();
            world.insert_resource(Lighting::default());
            world.insert_resource(CameraSettings::default());
            world.insert_resource(TemplateRegistry::default());
            world.insert_resource(CurrentTemplate(TemplateId::Baseplate));
            world.insert_resource(PauseTab::default());
            world.insert_resource(crate::GraphicsApiSetting { preference: None });
            world.spawn((
                Window {
                    resolution: bevy::window::WindowResolution::new(width, 800),
                    ..default()
                },
                PrimaryWindow,
            ));
            world
                .run_system_once(spawn_pause_menu)
                .expect("pause menu should spawn");

            // Every tab can be selected; exactly one page and one tab button
            // stay active at a time.
            for tab in [PauseTab::Actions, PauseTab::Worlds, PauseTab::Settings] {
                *world.resource_mut::<PauseTab>() = tab;
                world
                    .run_system_once(sync_pause_tabs)
                    .expect("tab sync should run");
                let mut pages = world.query::<(&PauseTabContent, &Node)>();
                assert_eq!(
                    pages
                        .iter(&world)
                        .filter(|(_, node)| node.display == Display::Flex)
                        .count(),
                    1
                );
                let mut buttons = world.query::<(&PauseTabButton, Has<ButtonSelected>)>();
                assert_eq!(
                    buttons
                        .iter(&world)
                        .filter(|(_, selected)| *selected)
                        .count(),
                    1
                );
            }
        }
    }

    #[test]
    fn pause_values_reflect_lighting() {
        let mut lighting = Lighting::default();
        let camera = CameraSettings::default();
        let graphics_api = crate::GraphicsApiSetting { preference: None };
        let values = PauseValues::read(&lighting, &camera, &graphics_api);
        assert_eq!(values.quality, lighting.quality.label());
        assert_eq!(values.time, lighting.clock_label());
        assert_eq!(values.day_cycle, "On");
        assert_eq!(values.tone_mapping, "ACES");
        assert_eq!(values.graphics_api, "Auto (restart)");
        assert_eq!(values.sensitivity, "1.0x");
        assert_eq!(values.invert_y, "Off");

        lighting.day_cycle_hours_per_second = 0.0;
        let values = PauseValues::read(&lighting, &camera, &graphics_api);
        assert_eq!(values.day_cycle, "Off");
    }
}
