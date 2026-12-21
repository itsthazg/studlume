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
const JOYSTICK_BASE_BORDER: Color = Color::srgba(1.0, 1.0, 1.0, 0.32);
const JOYSTICK_KNOB_COLOR: Color = Color::srgba(1.0, 1.0, 1.0, 0.38);
const JUMP_BUTTON_COLOR: Color = Color::srgba(1.0, 1.0, 1.0, 0.14);
const JUMP_BUTTON_HELD_COLOR: Color = Color::srgba(1.0, 0.85, 0.3, 0.38);
const JUMP_BUTTON_BORDER: Color = Color::srgba(1.0, 1.0, 1.0, 0.42);
const JUMP_LABEL_COLOR: Color = Color::srgba(1.0, 1.0, 1.0, 0.92);

fn circle_node() -> Node {
    Node {
        position_type: PositionType::Absolute,
        border_radius: BorderRadius::MAX,
        border: UiRect::all(px(3)),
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
                        font_size: FontSize::Px(13.0),
                        ..default()
                    },
                    TextColor(JUMP_LABEL_COLOR),
                )],
            ),
        ],
    ));
}

/// Set an absolutely positioned node's rect, writing only changed fields.
fn set_rect(node: &mut Node, top_left: Vec2, size: f32) {
    let left = px(top_left.x);
    if node.left != left {
        node.left = left;
    }
    let top = px(top_left.y);
    if node.top != top {
        node.top = top;
    }
    let width = px(size);
    if node.width != width {
        node.width = width;
    }
    let height = px(size);
    if node.height != height {
        node.height = height;
    }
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
        let display = if visible {
            Display::Flex
        } else {
            Display::None
        };
        if root.display != display {
            root.display = display;
        }
    }
    if !visible {
        return;
    }

    // Every field write below is compare-before-write: this system runs
    // every frame while playing, and unconditional writes mark the overlay
    // nodes changed (forcing layout/extraction work) even when the touch
    // layout has not moved at all.
    let layout = controls.layout;

    let base_center = controls.joystick_base_center();
    let radius = layout.joystick_radius;
    if let Ok(mut base) = nodes.p1().single_mut() {
        set_rect(&mut base, base_center - Vec2::splat(radius), radius * 2.0);
    }

    let knob_center = controls.joystick_knob_center();
    let knob_radius = radius * 0.42;
    if let Ok(mut knob) = nodes.p2().single_mut() {
        set_rect(
            &mut knob,
            knob_center - Vec2::splat(knob_radius),
            knob_radius * 2.0,
        );
    }

    let jump_radius = layout.jump_radius;
    if let Ok((mut jump, mut background, mut transform)) = nodes.p3().single_mut() {
        set_rect(
            &mut jump,
            layout.jump_center - Vec2::splat(jump_radius),
            jump_radius * 2.0,
        );
        let held = controls.jump_held();
        let color = if held {
            JUMP_BUTTON_HELD_COLOR
        } else {
            JUMP_BUTTON_COLOR
        };
        if background.0 != color {
            background.0 = color;
        }
        let scale = if held { Vec2::splat(0.94) } else { Vec2::ONE };
        if transform.scale != scale {
            transform.scale = scale;
        }
    }
}
