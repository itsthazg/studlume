//! Visual touch-control overlay: joystick base + knob and the JUMP button.
//!
//! Purely a view of [`TouchControls`]; it never handles pointer picking
//! (`Pickable::IGNORE` everywhere) so it cannot block HUD buttons. The overlay
//! is shown only while playing and only when [`TouchControls::visible`] is set
//! (true by default on Android, and on other platforms after any touch).
//!
//! Styling matches the HUD's deep-navy glass + warm amber palette: a
//! translucent navy joystick well with an amber halo, an amber-gradient knob
//! and a warm glass JUMP trigger that lights up while held.

use bevy::{picking::Pickable, prelude::*};

use crate::{AppState, input::touch::TouchControls};

use super::{
    COLOR_ACCENT, COLOR_GLASS_BOTTOM, COLOR_TEXT, amber_gradient, linear_gradient, text_shadow,
};

/// Root of the full-screen, non-interactive touch controls overlay.
#[derive(Component, Debug)]
pub(super) struct TouchOverlayRoot;

#[derive(Component, Debug)]
pub(super) struct TouchJoystickBase;

#[derive(Component, Debug)]
pub(super) struct TouchJoystickKnob;

#[derive(Component, Debug)]
pub(super) struct TouchJumpButton;

const JUMP_BUTTON_IDLE: Color = Color::srgba(0.07, 0.10, 0.16, 0.58);
const JUMP_BUTTON_HELD: Color = Color::srgba(0.90, 0.49, 0.13, 0.82);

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
                BackgroundColor(COLOR_GLASS_BOTTOM),
                linear_gradient(
                    LinearGradient::TO_BOTTOM_RIGHT,
                    Color::srgba(0.16, 0.20, 0.30, 0.56),
                    Color::srgba(0.035, 0.05, 0.09, 0.50),
                ),
                BorderColor::all(Color::srgba(1.0, 0.70, 0.32, 0.46)),
                Outline::new(px(4), px(4), Color::srgba(1.0, 0.70, 0.32, 0.10)),
            ),
            (
                Name::new("Touch Joystick Knob"),
                TouchJoystickKnob,
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    border: UiRect::all(px(2)),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                amber_gradient(),
                BorderColor::all(Color::srgba(1.0, 0.93, 0.80, 0.72)),
                Outline::new(px(2), px(1), Color::srgba(0.0, 0.0, 0.0, 0.24)),
            ),
            (
                Name::new("Touch Jump Button"),
                TouchJumpButton,
                Pickable::IGNORE,
                circle_node(),
                BackgroundColor(JUMP_BUTTON_IDLE),
                BorderColor::all(COLOR_ACCENT),
                Outline::new(px(5), px(5), Color::srgba(1.0, 0.64, 0.26, 0.12)),
                children![(
                    Text::new("JUMP"),
                    Pickable::IGNORE,
                    TextFont {
                        font_size: FontSize::Px(13.0),
                        ..default()
                    },
                    TextColor(COLOR_TEXT),
                    text_shadow(),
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
    benchmark: Res<crate::benchmark::BenchmarkControls>,
    mut nodes: ParamSet<(
        Query<&mut Node, With<TouchOverlayRoot>>,
        Query<&mut Node, With<TouchJoystickBase>>,
        Query<&mut Node, With<TouchJoystickKnob>>,
        Query<(&mut Node, &mut BackgroundColor), With<TouchJumpButton>>,
    )>,
) {
    let visible = controls.visible && *state.get() == AppState::Playing && benchmark.ui;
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
    let knob_radius = radius * 0.40;
    if let Ok(mut knob) = nodes.p2().single_mut() {
        set_rect(
            &mut knob,
            knob_center - Vec2::splat(knob_radius),
            knob_radius * 2.0,
        );
    }

    let jump_radius = layout.jump_radius;
    if let Ok((mut jump, mut background)) = nodes.p3().single_mut() {
        set_rect(
            &mut jump,
            layout.jump_center - Vec2::splat(jump_radius),
            jump_radius * 2.0,
        );
        let held = controls.jump_held();
        let color = if held {
            JUMP_BUTTON_HELD
        } else {
            JUMP_BUTTON_IDLE
        };
        if background.0 != color {
            background.0 = color;
        }
        // The button carries the "JUMP" label, so held feedback is the
        // colour change only — never a `UiTransform.scale`, which corrupts
        // text rendering on Bevy 0.20.1.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn touch_overlay_spawns_single_controls() {
        let mut world = World::new();
        world
            .run_system_once(spawn_touch_overlay)
            .expect("touch overlay should spawn");
        let mut holes = world.query::<(&TouchOverlayRoot, &Node)>();
        let (_, root) = holes.single(&world).expect("one overlay root");
        assert_eq!(root.width, percent(100));

        let mut bases = world.query::<&TouchJoystickBase>();
        assert_eq!(bases.iter(&world).count(), 1);
        let mut knobs = world.query::<&TouchJoystickKnob>();
        assert_eq!(knobs.iter(&world).count(), 1);
        let mut jumps = world.query::<&TouchJumpButton>();
        assert_eq!(jumps.iter(&world).count(), 1);
    }

    #[test]
    fn held_jump_color_is_brighter_than_idle() {
        let idle = JUMP_BUTTON_IDLE.to_linear();
        let held = JUMP_BUTTON_HELD.to_linear();
        assert!(held.alpha > idle.alpha);
        assert!(held.red > idle.red);
    }
}
