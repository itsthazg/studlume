//! Visual touch-control overlay: joystick base + knob and the JUMP button.
//!
//! Purely a view of [`TouchControls`]; it never handles pointer picking
//! (`Pickable::IGNORE` everywhere) so it cannot block HUD buttons. The overlay
//! is shown only while playing and only when [`TouchControls::visible`] is set
//! (true by default on Android, and on other platforms after any touch).

use bevy::{picking::Pickable, prelude::*};

use crate::{AppState, input::touch::TouchControls};

/// Root of the full-screen, non-interactive touch controls overlay.
#[derive(Component, Debug)]
pub(super) struct TouchOverlayRoot;

#[derive(Component, Debug)]
pub(super) struct TouchJoystickBase;

#[derive(Component, Debug)]
pub(super) struct TouchJoystickKnob;

#[derive(Component, Debug)]
pub(super) struct TouchJumpButton;

const JOYSTICK_BASE_COLOR: Color = Color::srgba(1.0, 1.0, 1.0, 0.1);
const JOYSTICK_BASE_BORDER: Color = Color::srgba(1.0, 1.0, 1.0, 0.35);
const JOYSTICK_KNOB_COLOR: Color = Color::srgba(1.0, 1.0, 1.0, 0.45);
const JUMP_BUTTON_COLOR: Color = Color::srgba(1.0, 1.0, 1.0, 0.16);
const JUMP_BUTTON_HELD_COLOR: Color = Color::srgba(1.0, 0.85, 0.3, 0.38);
const JUMP_BUTTON_BORDER: Color = Color::srgba(1.0, 1.0, 1.0, 0.45);
const JUMP_LABEL_COLOR: Color = Color::srgba(1.0, 1.0, 1.0, 0.88);

fn circle_node() -> Node {
    Node {
        position_type: PositionType::Absolute,
        border_radius: BorderRadius::MAX,
        border: UiRect::all(px(2)),
        ..default()
    }
}

pub(super) fn spawn_touch_overlay(mut commands: Commands) {
    commands.spawn((
        Name::new("Touch Controls Overlay"),
        TouchOverlayRoot,
        Pickable::IGNORE,
        GlobalZIndex(10),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        children![
            (
                Name::new("Touch Joystick Base"),
                TouchJoystickBase,
                Pickable::IGNORE,
                circle_node(),
                BackgroundColor(JOYSTICK_BASE_COLOR),
                BorderColor::all(JOYSTICK_BASE_BORDER),
            ),
            (
                Name::new("Touch Joystick Knob"),
                TouchJoystickKnob,
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BackgroundColor(JOYSTICK_KNOB_COLOR),
            ),
            (
                Name::new("Touch Jump Button"),
                TouchJumpButton,
                Pickable::IGNORE,
                circle_node(),
                BackgroundColor(JUMP_BUTTON_COLOR),
                BorderColor::all(JUMP_BUTTON_BORDER),
                children![(
                    Text::new("JUMP"),
                    Pickable::IGNORE,
                    TextFont {
                        font_size: FontSize::Px(14.0),
                        ..default()
                    },
                    TextColor(JUMP_LABEL_COLOR),
                )],
            ),
        ],
    ));
}

/// Position the joystick and jump button every frame from the touch state.
#[allow(clippy::type_complexity)]
pub(super) fn update_touch_overlay(
    state: Res<State<AppState>>,
    controls: Res<TouchControls>,
    mut nodes: ParamSet<(
        Query<&mut Node, With<TouchOverlayRoot>>,
        Query<&mut Node, With<TouchJoystickBase>>,
        Query<&mut Node, With<TouchJoystickKnob>>,
        Query<(&mut Node, &mut BackgroundColor, &mut UiTransform), With<TouchJumpButton>>,
    )>,
) {
    let visible = controls.visible && *state.get() == AppState::Playing;
    if let Ok(mut root) = nodes.p0().single_mut() {
        root.display = if visible {
            Display::Flex
        } else {
            Display::None
        };
    }
    if !visible {
        return;
    }

    let layout = controls.layout;

    let base_center = controls.joystick_base_center();
    let radius = layout.joystick_radius;
    if let Ok(mut base) = nodes.p1().single_mut() {
        base.left = px(base_center.x - radius);
        base.top = px(base_center.y - radius);
        base.width = px(radius * 2.0);
        base.height = px(radius * 2.0);
    }

    let knob_center = controls.joystick_knob_center();
    let knob_radius = radius * 0.42;
    if let Ok(mut knob) = nodes.p2().single_mut() {
        knob.left = px(knob_center.x - knob_radius);
        knob.top = px(knob_center.y - knob_radius);
        knob.width = px(knob_radius * 2.0);
        knob.height = px(knob_radius * 2.0);
    }

    let jump_radius = layout.jump_radius;
    if let Ok((mut jump, mut background, mut transform)) = nodes.p3().single_mut() {
        jump.left = px(layout.jump_center.x - jump_radius);
        jump.top = px(layout.jump_center.y - jump_radius);
        jump.width = px(jump_radius * 2.0);
        jump.height = px(jump_radius * 2.0);
        let held = controls.jump_held();
        *background = if held {
            BackgroundColor(JUMP_BUTTON_HELD_COLOR)
        } else {
            BackgroundColor(JUMP_BUTTON_COLOR)
        };
        transform.scale = if held { Vec2::splat(0.94) } else { Vec2::ONE };
    }
}
