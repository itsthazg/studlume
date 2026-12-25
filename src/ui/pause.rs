//! Pause menu shown while [`AppState::Paused`].
//!
//! Buttons: Tiếp tục (resume), Hồi sinh nhân vật (respawns and resumes),
//! Thoát ứng dụng (exits the app), a world picker built from
//! [`TemplateRegistry`] (the current template is highlighted and selecting
//! any entry loads it and resumes play), and lighting settings that cycle
//! the quality preset, jump to the next time-of-day preset and toggle the
//! automatic day/night cycle.
//!
//! On wide windows (landscape phones, tablets, desktop) the menu uses two
//! columns so it fits short landscape screens; on narrow (portrait) windows it
//! stacks into one column. The menu root carries
//! `DespawnOnExit(AppState::Paused)` so it disappears when play resumes.
//!
//! Visual design: a warm ink scrim behind a flat paper panel with a crisp
//! ink border (the same paper language as Home). One yellow primary action
//! (Tiếp tục), paper world cards with a yellow selected tint, beige grouped
//! settings cards and a segmented ink-outlined tab strip. Hover/pressed/
//! selected feedback is colour and border only — no glow, no scaling.

use bevy::{
    picking::{Pickable, hover::Hovered},
    prelude::*,
    time::Real,
    ui_widgets::{Activate, ActivateOnPress, Button},
    window::PrimaryWindow,
};

use crate::loading::ease_out_cubic;

use crate::{
    AppState,
    camera::CameraSettings,
    lighting::Lighting,
    templates::{CurrentTemplate, TemplateDefinition, TemplateId, TemplateRegistry},
};

use super::{
    BEIGE, ButtonColors, ButtonSelected, DANGER_TEXT, INK, MUTED, ORANGE, ORANGE_DEEP, PAPER,
    PauseAction, YELLOW, YELLOW_HOVER, YELLOW_PRESSED, graphics_api_display, text_node,
};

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

/// Marker for the pause panel, animated in with a short slide on open.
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

const PRIMARY_BUTTON: ButtonColors =
    ButtonColors::simple(YELLOW, YELLOW_HOVER, YELLOW_PRESSED, INK, INK, INK);

const SECONDARY_BUTTON: ButtonColors = ButtonColors::simple(
    PAPER,
    BEIGE,
    Color::srgb_u8(238, 222, 196),
    INK,
    ORANGE_DEEP,
    INK,
);

const TAB_BUTTON: ButtonColors = ButtonColors::selectable(
    Color::srgba(0.0, 0.0, 0.0, 0.0),
    BEIGE,
    YELLOW_PRESSED,
    YELLOW,
    Color::srgba(0.0, 0.0, 0.0, 0.0),
    INK,
    INK,
    INK,
);

const DANGER_BUTTON: ButtonColors = ButtonColors::simple(
    PAPER,
    Color::srgb_u8(253, 235, 230),
    Color::srgb_u8(250, 216, 208),
    DANGER_TEXT,
    DANGER_TEXT,
    DANGER_TEXT,
);

/// World cards: paper face, beige on hover, pale yellow when selected.
const WORLD_BUTTON: ButtonColors = ButtonColors::selectable(
    PAPER,
    BEIGE,
    YELLOW_PRESSED,
    Color::srgb_u8(255, 243, 196),
    INK,
    INK,
    INK,
    INK,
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
                "Bật"
            } else {
                "Tắt"
            },
            tone_mapping: lighting.tone_mapping.label(),
            graphics_api: graphics_api_display(graphics_api),
            sensitivity: format!("{:.1}x", camera.sensitivity_multiplier),
            invert_y: if camera.invert_y { "Bật" } else { "Tắt" },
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
    // Short landscape screens get slightly shorter setting rows and cards so
    // the whole Settings page fits the panel instead of clipping its tail.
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
            BackgroundColor(Color::srgba(0.10, 0.08, 0.06, 0.58)),
        ))
        .with_children(|root| {
            root.spawn((
                Name::new("Pause Panel"),
                PausePanel,
                Pickable::IGNORE,
                Node {
                    width: percent(if two_columns { 94.0 } else { 90.0 }),
                    max_width: px(if two_columns { 700.0 } else { 410.0 }),
                    max_height: percent(96.0),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Stretch,
                    row_gap: px(8),
                    padding: UiRect::all(px(if compact { 12.0 } else { 16.0 })),
                    border: UiRect::all(px(2)),
                    border_radius: BorderRadius::all(px(20)),
                    overflow: Overflow::clip(),
                    ..default()
                },
                BackgroundColor(PAPER),
                BorderColor::all(INK),
            ))
            .with_children(|panel| {
                panel.spawn(menu_header());
                panel
                    .spawn((
                        Name::new("Pause Tabs"),
                        Pickable::IGNORE,
                        Node {
                            width: percent(100),
                            height: px(48),
                            padding: UiRect::all(px(4)),
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            column_gap: px(4),
                            border: UiRect::all(px(1.5)),
                            border_radius: BorderRadius::all(px(12)),
                            ..default()
                        },
                        BackgroundColor(BEIGE),
                        BorderColor::all(INK),
                    ))
                    .with_children(|bar| {
                        spawn_tab_button(bar, PauseTab::Actions, "Chơi", active);
                        spawn_tab_button(bar, PauseTab::Worlds, "Thế giới", active);
                        spawn_tab_button(bar, PauseTab::Settings, "Cài đặt", active);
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
                                spawn_actions(page, compact);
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
    let selected = tab == active;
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
            height: px(40),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(px(1.5)),
            border_radius: BorderRadius::all(px(10)),
            ..default()
        },
        BackgroundColor(background),
        BorderColor::all(border),
        children![text_node(label, 13.5, INK)],
    ));
    if selected {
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
            column_gap: px(10),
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

/// Panel entrance slide over the first 280 ms after the menu spawns:
/// starts 14 px low and eases to rest. Translation only — scaling this
/// text-bearing panel corrupts glyph rendering on Bevy 0.20.1.
pub fn pause_panel_offset(elapsed: f32) -> f32 {
    14.0 * (1.0 - ease_out_cubic((elapsed / 0.28).clamp(0.0, 1.0)))
}

/// Horizontal slide offset for a tab page right after switching to it:
/// starts 16 px to the right and eases to 0 over 220 ms.
pub fn tab_slide_offset(elapsed_after_switch: f32) -> f32 {
    16.0 * (1.0 - ease_out_cubic((elapsed_after_switch / 0.22).clamp(0.0, 1.0)))
}

/// Slide the panel in whenever it is (re)spawned.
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
    let target = Val2::px(0.0, pause_panel_offset(*elapsed));
    for mut transform in &mut panels {
        if transform.translation != target {
            transform.translation = target;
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
    let hint = if cfg!(target_os = "android") {
        "Chạm Tiếp tục để chơi tiếp"
    } else {
        "Nhấn Esc hoặc Tiếp tục để chơi tiếp"
    };
    (
        Pickable::IGNORE,
        Node {
            width: percent(100),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            column_gap: px(6),
            ..default()
        },
        children![
            (
                Pickable::IGNORE,
                Node {
                    width: px(5),
                    height: px(5),
                    border_radius: BorderRadius::all(px(1)),
                    ..default()
                },
                UiTransform::from_rotation(Rot2::degrees(45.0)),
                BackgroundColor(ORANGE_DEEP),
            ),
            text_node(hint, 11.0, MUTED),
        ],
    )
}

fn brand_mark(size: f32) -> impl Bundle {
    let inner = size * 0.36;
    (
        Pickable::IGNORE,
        Node {
            width: px(size),
            height: px(size),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(size * 0.32)),
            ..default()
        },
        BackgroundColor(ORANGE),
        BorderColor::all(INK),
        children![(
            Pickable::IGNORE,
            Node {
                width: px(inner),
                height: px(inner),
                border_radius: BorderRadius::all(px(3)),
                ..default()
            },
            UiTransform::from_rotation(Rot2::degrees(45.0)),
            BackgroundColor(INK),
        )],
    )
}

fn menu_header() -> impl Bundle {
    (
        Pickable::IGNORE,
        Node {
            width: percent(100),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            column_gap: px(8),
            margin: UiRect::bottom(px(2)),
            ..default()
        },
        children![
            (
                Pickable::IGNORE,
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: px(10),
                    ..default()
                },
                children![
                    brand_mark(30.0),
                    (
                        Pickable::IGNORE,
                        Node {
                            flex_direction: FlexDirection::Column,
                            row_gap: px(1),
                            ..default()
                        },
                        children![
                            (
                                Pickable::IGNORE,
                                Node {
                                    flex_direction: FlexDirection::Row,
                                    align_items: AlignItems::Center,
                                    column_gap: px(8),
                                    ..default()
                                },
                                children![text_node("Tạm dừng", 22.0, INK)],
                            ),
                            text_node(
                                "Thế giới đang tạm dừng. Tiếp tục khi bạn sẵn sàng.",
                                11.5,
                                MUTED,
                            ),
                        ],
                    ),
                ],
            ),
            text_node(concat!("v", env!("CARGO_PKG_VERSION")), 11.0, MUTED),
        ],
    )
}

fn spawn_actions(parent: &mut ChildSpawnerCommands, compact: bool) {
    let row_height = if compact { 44.0 } else { 52.0 };
    parent.spawn(action_button(
        "Tiếp tục",
        PauseAction::Resume,
        PRIMARY_BUTTON,
        row_height,
        INK,
    ));
    parent.spawn(action_button(
        "Hồi sinh nhân vật",
        PauseAction::ResetCharacter,
        SECONDARY_BUTTON,
        row_height,
        INK,
    ));
    parent.spawn(action_button(
        "Thoát ứng dụng",
        PauseAction::Leave,
        DANGER_BUTTON,
        row_height,
        DANGER_TEXT,
    ));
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
                flex_direction: FlexDirection::Column,
                row_gap: px(6),
                ..default()
            },
        ))
        .with_children(|list| {
            for definition in registry.definitions() {
                spawn_world_button(list, definition, definition.id == current);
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
    let marker = if selected { ORANGE_DEEP } else { MUTED };

    let mut button = row.spawn((
        Name::new(format!("World Button - {}", definition.name)),
        Button,
        ActivateOnPress,
        Hovered::default(),
        PauseAction::LoadTemplate(definition.id),
        colors,
        Node {
            width: percent(100),
            min_height: px(52),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexStart,
            justify_content: JustifyContent::Center,
            padding: UiRect::axes(px(12), px(8)),
            row_gap: px(2),
            border: UiRect::all(px(1.5)),
            border_radius: BorderRadius::all(px(12)),
            ..default()
        },
        BackgroundColor(background),
        BorderColor::all(border),
        children![
            (
                Pickable::IGNORE,
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: px(7),
                    ..default()
                },
                children![
                    (
                        Pickable::IGNORE,
                        Node {
                            width: px(8),
                            height: px(8),
                            border_radius: BorderRadius::all(px(2)),
                            ..default()
                        },
                        UiTransform::from_rotation(Rot2::degrees(45.0)),
                        BackgroundColor(marker),
                    ),
                    text_node(definition.name, 14.0, INK),
                ],
            ),
            text_node(definition.description, 11.5, MUTED),
        ],
    ));
    if selected {
        button.insert(ButtonSelected);
    }
}

fn section_card(compact: bool) -> impl Bundle {
    let padding = if compact { 8.0 } else { 10.0 };
    (
        Pickable::IGNORE,
        Node {
            width: percent(100),
            flex_direction: FlexDirection::Column,
            row_gap: px(if compact { 4.0 } else { 6.0 }),
            padding: UiRect::all(px(padding)),
            border: UiRect::all(px(1.5)),
            border_radius: BorderRadius::all(px(14)),
            ..default()
        },
        BackgroundColor(BEIGE),
        BorderColor::all(INK),
    )
}

fn section_header(title: &'static str) -> impl Bundle {
    (
        Pickable::IGNORE,
        Node {
            width: percent(100),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(6),
            margin: UiRect::bottom(px(1)),
            ..default()
        },
        children![
            (
                Pickable::IGNORE,
                Node {
                    width: px(8),
                    height: px(8),
                    border_radius: BorderRadius::all(px(2)),
                    ..default()
                },
                UiTransform::from_rotation(Rot2::degrees(45.0)),
                BackgroundColor(ORANGE_DEEP),
            ),
            text_node(title, 13.0, INK),
        ],
    )
}

fn spawn_lighting_section(parent: &mut ChildSpawnerCommands, values: &PauseValues, compact: bool) {
    let row_height = if compact { 38.0 } else { 44.0 };
    parent.spawn(section_card(compact)).with_children(|card| {
        card.spawn(section_header("Đồ họa"));
        card.spawn(setting_button(
            "Chất lượng",
            PauseValueLabel::Quality,
            values.quality.to_owned(),
            PauseAction::CycleQuality,
            row_height,
        ));
        card.spawn(setting_button(
            "Tone mapping",
            PauseValueLabel::ToneMapping,
            values.tone_mapping.to_owned(),
            PauseAction::CycleToneMapping,
            row_height,
        ));
        card.spawn(setting_button(
            "API đồ họa",
            PauseValueLabel::GraphicsApi,
            values.graphics_api.clone(),
            PauseAction::CycleGraphicsApi,
            row_height,
        ));
    });
}

fn spawn_controls_section(parent: &mut ChildSpawnerCommands, values: &PauseValues, compact: bool) {
    let row_height = if compact { 38.0 } else { 44.0 };
    parent.spawn(section_card(compact)).with_children(|card| {
        card.spawn(section_header("Thế giới & điều khiển"));
        card.spawn(setting_button(
            "Thời gian trong ngày",
            PauseValueLabel::Time,
            values.time.clone(),
            PauseAction::CycleTime,
            row_height,
        ));
        card.spawn(setting_button(
            "Chu kỳ ngày/đêm",
            PauseValueLabel::DayCycle,
            values.day_cycle.to_owned(),
            PauseAction::ToggleDayCycle,
            row_height,
        ));
        card.spawn(setting_button(
            "Độ nhạy camera",
            PauseValueLabel::Sensitivity,
            values.sensitivity.clone(),
            PauseAction::CycleSensitivity,
            row_height,
        ));
        card.spawn(setting_button(
            "Đảo trục Y",
            PauseValueLabel::InvertY,
            values.invert_y.to_owned(),
            PauseAction::ToggleInvertY,
            row_height,
        ));
    });
}

fn action_button(
    label: &'static str,
    action: PauseAction,
    colors: ButtonColors,
    height: f32,
    text_color: Color,
) -> impl Bundle {
    (
        Button,
        ActivateOnPress,
        Hovered::default(),
        action,
        colors,
        Node {
            width: percent(100),
            height: px(height),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(px(1.5)),
            border_radius: BorderRadius::all(px(12)),
            ..default()
        },
        BackgroundColor(colors.normal),
        BorderColor::all(colors.border_normal),
        children![text_node(label, 15.5, text_color)],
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
            padding: UiRect::horizontal(px(12)),
            border: UiRect::all(px(1.5)),
            border_radius: BorderRadius::all(px(10)),
            ..default()
        },
        BackgroundColor(colors.normal),
        BorderColor::all(colors.border_normal),
        children![
            text_node(label, 13.0, INK),
            (value_label, text_node(initial_value, 13.0, ORANGE_DEEP)),
        ],
    )
}

fn controls_hint() -> impl Bundle {
    let hint = if cfg!(target_os = "android") {
        "Cần trái để di chuyển | Kéo bên phải để nhìn | Chụm để thu/phóng"
    } else {
        "WASD để di chuyển | Space để nhảy | Chuột phải để nhìn | Con lăn để thu/phóng"
    };
    (
        Pickable::IGNORE,
        Node {
            width: percent(100),
            margin: UiRect::top(px(2)),
            padding: UiRect::axes(px(10), px(6)),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            column_gap: px(6),
            border: UiRect::all(px(1.5)),
            border_radius: BorderRadius::all(px(12)),
            ..default()
        },
        BackgroundColor(BEIGE),
        BorderColor::all(INK),
        children![text_node(hint, 11.0, MUTED)],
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
                    "Bật".to_owned()
                } else {
                    "Tắt".to_owned()
                }
            }
            PauseValueLabel::ToneMapping => lighting.tone_mapping.label().to_owned(),
            PauseValueLabel::GraphicsApi => graphics_api_display(&graphics_api),
            PauseValueLabel::Sensitivity => {
                format!("{:.1}x", camera_settings.sensitivity_multiplier)
            }
            PauseValueLabel::InvertY => {
                if camera_settings.invert_y {
                    "Bật".to_owned()
                } else {
                    "Tắt".to_owned()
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
        // Panel slide: starts offset, eases to rest and stays there. The
        // entrance is translation-only so text is never scaled.
        assert_eq!(pause_panel_offset(0.0), 14.0);
        let mid = pause_panel_offset(0.14);
        assert!(mid > 0.0 && mid < 14.0, "eased midpoint: {mid}");
        assert_eq!(pause_panel_offset(0.28), 0.0);
        assert_eq!(pause_panel_offset(2.0), 0.0);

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

        // Stacked portrait, two-column desktop and compact short landscape.
        for (width, height) in [(393, 800), (1280, 800), (873, 360)] {
            let mut world = World::new();
            world.insert_resource(Lighting::default());
            world.insert_resource(CameraSettings::default());
            world.insert_resource(TemplateRegistry::default());
            world.insert_resource(CurrentTemplate(TemplateId::Baseplate));
            world.insert_resource(PauseTab::default());
            world.insert_resource(crate::GraphicsApiSetting { preference: None });
            world.spawn((
                Window {
                    resolution: bevy::window::WindowResolution::new(width, height),
                    ..default()
                },
                PrimaryWindow,
            ));
            world
                .run_system_once(spawn_pause_menu)
                .expect("pause menu should spawn");

            // Exactly one world card per registry entry, one per tab and one
            // value label per setting.
            let mut world_cards = world.query::<&PauseAction>();
            assert_eq!(
                world_cards
                    .iter(&world)
                    .filter(|action| matches!(action, PauseAction::LoadTemplate(_)))
                    .count(),
                TemplateId::ALL.len()
            );
            let mut tabs = world.query::<&PauseTabButton>();
            assert_eq!(tabs.iter(&world).count(), 3);
            let mut labels = world.query::<&PauseValueLabel>();
            assert_eq!(labels.iter(&world).count(), 7);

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
        assert_eq!(values.day_cycle, "Bật");
        assert_eq!(values.tone_mapping, "ACES");
        assert_eq!(values.graphics_api, "Tự động (khởi động lại)");
        assert_eq!(values.sensitivity, "1.0x");
        assert_eq!(values.invert_y, "Tắt");

        lighting.day_cycle_hours_per_second = 0.0;
        let values = PauseValues::read(&lighting, &camera, &graphics_api);
        assert_eq!(values.day_cycle, "Tắt");
    }
}
