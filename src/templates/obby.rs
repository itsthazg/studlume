//! Obby template: a floating obstacle course running along `-Z`.
//!
//! The layout is plain data in [`OBBY_PADS`] (in studs) and
//! [`OBBY_CHECKPOINTS`]. Every gap between consecutive pads is at most 3.5
//! studs and every rise is at most 2 studs, comfortably inside the R6 jump arc
//! (7.2 studs high, ~8.7 studs of horizontal travel at walk speed).
//!
//! Three checkpoint pads carry flags: two mid-course checkpoints that move the
//! player's [`RespawnPoint`] and turn their flag green, and the finish pad
//! that completes the course. Falling below the shared kill plane respawns the
//! player at the last checkpoint reached.

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::{
    constants::*,
    player::{Player, RespawnPoint},
    ui::ChatLog,
};

use super::{TemplateAssets, TemplateEntity, stand_on_surface};

/// Flag banner color while its checkpoint has not been reached yet.
pub const CHECKPOINT_UNREACHED_COLOR: Color = Color::srgb(0.96, 0.64, 0.16);
/// Flag banner color after its checkpoint has been reached.
pub const CHECKPOINT_REACHED_COLOR: Color = Color::srgb(0.28, 0.86, 0.46);

/// How far above a checkpoint surface (meters) the player's feet may be and
/// still trigger it. Must cover a full jump (2.016 m) so leaping across a
/// checkpoint pad never skips it.
pub const CHECKPOINT_TRIGGER_ABOVE: f32 = 2.25;
/// How far below a checkpoint surface (meters) the player's feet may be and
/// still trigger it; prevents triggering while jumping underneath a pad.
pub const CHECKPOINT_TRIGGER_BELOW: f32 = 0.25;

/// Flag pole and banner dimensions.
pub const FLAG_POLE_RADIUS: f32 = studs(0.12);
pub const FLAG_POLE_HEIGHT: f32 = studs(4.0);
pub const FLAG_BANNER_SIZE: Vec3 = studs3(1.6, 1.0, 0.08);
/// Banner center relative to the pole center.
pub const FLAG_BANNER_OFFSET: Vec3 = studs3(0.92, 1.25, 0.0);
/// Distance from the back edge of a checkpoint pad to its flag pole.
pub const FLAG_EDGE_INSET_STUDS: f32 = 1.2;

/// One floating obby pad. Positions are in studs; `top_studs` is the height of
/// the walkable top surface above `y = 0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObbyPad {
    pub name: &'static str,
    pub x_studs: f32,
    pub z_studs: f32,
    pub top_studs: f32,
    pub width_studs: f32,
    pub depth_studs: f32,
    pub thickness_studs: f32,
    pub color: Color,
}

pub const OBBY_PAD_COUNT: usize = 10;

/// Start pad, six stepping pads, two checkpoint pads and the finish pad.
pub const OBBY_PADS: [ObbyPad; OBBY_PAD_COUNT] = [
    ObbyPad {
        name: "Start",
        x_studs: 0.0,
        z_studs: 0.0,
        top_studs: 0.0,
        width_studs: 16.0,
        depth_studs: 16.0,
        thickness_studs: 2.0,
        color: Color::srgb(0.24, 0.62, 0.38),
    },
    ObbyPad {
        name: "Step 1",
        x_studs: 0.0,
        z_studs: -13.5,
        top_studs: 1.0,
        width_studs: 8.0,
        depth_studs: 6.0,
        thickness_studs: 1.5,
        color: Color::srgb(0.86, 0.34, 0.32),
    },
    ObbyPad {
        name: "Checkpoint 1",
        x_studs: 0.0,
        z_studs: -24.0,
        top_studs: 3.0,
        width_studs: 10.0,
        depth_studs: 10.0,
        thickness_studs: 2.0,
        color: Color::srgb(0.24, 0.54, 0.86),
    },
    ObbyPad {
        name: "Step 2",
        x_studs: 4.0,
        z_studs: -33.5,
        top_studs: 4.0,
        width_studs: 6.0,
        depth_studs: 6.0,
        thickness_studs: 1.5,
        color: Color::srgb(0.95, 0.74, 0.22),
    },
    ObbyPad {
        name: "Step 3",
        x_studs: 0.0,
        z_studs: -42.5,
        top_studs: 5.5,
        width_studs: 6.0,
        depth_studs: 6.0,
        thickness_studs: 1.5,
        color: Color::srgb(0.58, 0.38, 0.85),
    },
    ObbyPad {
        name: "Step 4",
        x_studs: -4.0,
        z_studs: -51.5,
        top_studs: 6.5,
        width_studs: 6.0,
        depth_studs: 6.0,
        thickness_studs: 1.5,
        color: Color::srgb(0.93, 0.52, 0.22),
    },
    ObbyPad {
        name: "Checkpoint 2",
        x_studs: -1.0,
        z_studs: -60.0,
        top_studs: 8.5,
        width_studs: 8.0,
        depth_studs: 8.0,
        thickness_studs: 2.0,
        color: Color::srgb(0.20, 0.68, 0.68),
    },
    ObbyPad {
        name: "Step 5",
        x_studs: 3.0,
        z_studs: -70.0,
        top_studs: 9.5,
        width_studs: 5.0,
        depth_studs: 5.0,
        thickness_studs: 1.5,
        color: Color::srgb(0.90, 0.42, 0.65),
    },
    ObbyPad {
        name: "Step 6",
        x_studs: 1.0,
        z_studs: -78.5,
        top_studs: 11.0,
        width_studs: 5.0,
        depth_studs: 5.0,
        thickness_studs: 1.5,
        color: Color::srgb(0.55, 0.78, 0.30),
    },
    ObbyPad {
        name: "Finish",
        x_studs: 0.0,
        z_studs: -89.0,
        top_studs: 12.5,
        width_studs: 12.0,
        depth_studs: 12.0,
        thickness_studs: 2.0,
        color: Color::srgb(0.98, 0.78, 0.25),
    },
];

/// Data describing one checkpoint volume (in studs). A checkpoint triggers
/// when the player is horizontally over its pad and their feet are close to
/// the pad's top surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObbyCheckpointDef {
    pub index: usize,
    pub pad_index: usize,
    pub x_studs: f32,
    pub z_studs: f32,
    pub top_studs: f32,
    pub half_width_studs: f32,
    pub half_depth_studs: f32,
    pub is_finish: bool,
}

/// Mid-course checkpoints (indices 0 and 1) followed by the finish (index 2).
pub const OBBY_CHECKPOINTS: [ObbyCheckpointDef; 3] = [
    ObbyCheckpointDef {
        index: 0,
        pad_index: 2,
        x_studs: 0.0,
        z_studs: -24.0,
        top_studs: 3.0,
        half_width_studs: 5.0,
        half_depth_studs: 5.0,
        is_finish: false,
    },
    ObbyCheckpointDef {
        index: 1,
        pad_index: 6,
        x_studs: -1.0,
        z_studs: -60.0,
        top_studs: 8.5,
        half_width_studs: 4.0,
        half_depth_studs: 4.0,
        is_finish: false,
    },
    ObbyCheckpointDef {
        index: 2,
        pad_index: 9,
        x_studs: 0.0,
        z_studs: -89.0,
        top_studs: 12.5,
        half_width_studs: 6.0,
        half_depth_studs: 6.0,
        is_finish: true,
    },
];

/// Number of checkpoint flags shown as "Checkpoint n / N" (excludes finish).
pub const OBBY_RESPAWN_CHECKPOINT_COUNT: usize = OBBY_CHECKPOINTS.len() - 1;

pub fn checkpoint_for_pad(pad_index: usize) -> Option<&'static ObbyCheckpointDef> {
    OBBY_CHECKPOINTS
        .iter()
        .find(|checkpoint| checkpoint.pad_index == pad_index)
}

/// Runtime checkpoint volume attached to a checkpoint pad entity.
#[derive(Component, Debug, Clone)]
pub struct ObbyCheckpoint {
    pub index: usize,
    /// World-space center of the pad's top surface (meters).
    pub center: Vec3,
    /// Half width (x) and half depth (z) of the trigger area (meters).
    pub half_extents: Vec2,
    /// Where the player respawns after reaching this checkpoint.
    pub respawn_position: Vec3,
    /// Material of this checkpoint's flag banner.
    pub flag_material: Handle<StandardMaterial>,
}

/// Marker for a checkpoint flag pole.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckpointFlag {
    pub index: usize,
}

/// Progress through the obby. Checkpoints must be reached in order; the last
/// entry in [`OBBY_CHECKPOINTS`] (the finish) completes the run.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ObbyProgress {
    reached: usize,
    total: usize,
}

impl ObbyProgress {
    pub fn new(total: usize) -> Self {
        Self { reached: 0, total }
    }

    /// Number of checkpoints (including the finish) reached so far.
    pub fn reached(&self) -> usize {
        self.reached
    }

    /// Total number of checkpoints (including the finish).
    pub fn total(&self) -> usize {
        self.total
    }

    /// Index of the next checkpoint that can be triggered.
    pub fn next_index(&self) -> Option<usize> {
        (self.reached < self.total).then_some(self.reached)
    }

    pub fn is_finished(&self) -> bool {
        self.total > 0 && self.reached >= self.total
    }

    /// Try to trigger checkpoint `index`. Only the next checkpoint in order
    /// counts; returns whether progress advanced.
    pub fn try_reach(&mut self, index: usize) -> bool {
        if self.next_index() == Some(index) {
            self.reached += 1;
            true
        } else {
            false
        }
    }
}

/// Whether the player's feet (world position `foot`) are inside a checkpoint
/// trigger volume.
pub fn on_checkpoint(foot: Vec3, checkpoint: &ObbyCheckpoint) -> bool {
    let dx = (foot.x - checkpoint.center.x).abs();
    let dz = (foot.z - checkpoint.center.z).abs();
    let dy = foot.y - checkpoint.center.y;
    dx <= checkpoint.half_extents.x
        && dz <= checkpoint.half_extents.y
        && (-CHECKPOINT_TRIGGER_BELOW..=CHECKPOINT_TRIGGER_ABOVE).contains(&dy)
}

fn flag_pole_local_position(pad: &ObbyPad) -> Vec3 {
    Vec3::new(
        0.0,
        studs(pad.thickness_studs * 0.5) + FLAG_POLE_HEIGHT * 0.5,
        -studs(pad.depth_studs * 0.5 - FLAG_EDGE_INSET_STUDS),
    )
}

pub(super) fn spawn_obby(
    commands: &mut Commands,
    assets: &TemplateAssets,
    materials: &mut Assets<StandardMaterial>,
) {
    // Reloading the obby resets every flag to its unreached color.
    for handle in &assets.checkpoint_flag_materials {
        if let Some(mut material) = materials.get_mut(handle) {
            material.base_color = CHECKPOINT_UNREACHED_COLOR;
        }
    }

    for (pad_index, pad) in OBBY_PADS.iter().enumerate() {
        let size = studs3(pad.width_studs, pad.thickness_studs, pad.depth_studs);
        let center = studs3(
            pad.x_studs,
            pad.top_studs - pad.thickness_studs * 0.5,
            pad.z_studs,
        );

        let mut pad_entity = commands.spawn((
            Name::new(format!("Obby Pad {} - {}", pad_index + 1, pad.name)),
            TemplateEntity,
            Mesh3d(assets.obby_pad_meshes[pad_index].clone()),
            MeshMaterial3d(assets.obby_pad_materials[pad_index].clone()),
            Transform::from_translation(center),
            RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
        ));

        if let Some(def) = checkpoint_for_pad(pad_index) {
            let surface_center = studs3(def.x_studs, def.top_studs, def.z_studs);
            let checkpoint = ObbyCheckpoint {
                index: def.index,
                center: surface_center,
                half_extents: Vec2::new(studs(def.half_width_studs), studs(def.half_depth_studs)),
                respawn_position: stand_on_surface(surface_center),
                flag_material: assets.checkpoint_flag_materials[def.index].clone(),
            };

            pad_entity.insert((
                checkpoint,
                children![(
                    Name::new(format!("Checkpoint Flag {}", def.index + 1)),
                    CheckpointFlag { index: def.index },
                    Mesh3d(assets.flag_pole_mesh.clone()),
                    MeshMaterial3d(assets.flag_pole_material.clone()),
                    Transform::from_translation(flag_pole_local_position(pad)),
                    children![(
                        Name::new("Flag Banner"),
                        Mesh3d(assets.flag_banner_mesh.clone()),
                        MeshMaterial3d(assets.checkpoint_flag_materials[def.index].clone()),
                        Transform::from_translation(FLAG_BANNER_OFFSET),
                    )],
                )],
            ));
        }
    }
}

/// Advance the obby when the player reaches the next checkpoint or finish.
pub(super) fn check_checkpoints(
    mut progress: ResMut<ObbyProgress>,
    mut respawn: ResMut<RespawnPoint>,
    mut chat: ResMut<ChatLog>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    players: Query<&Transform, With<Player>>,
    checkpoints: Query<&ObbyCheckpoint>,
) {
    let Some(next_index) = progress.next_index() else {
        return;
    };
    let Ok(player) = players.single() else {
        return;
    };
    let foot = player.translation - Vec3::Y * player_half_height();

    let Some(checkpoint) = checkpoints
        .iter()
        .find(|checkpoint| checkpoint.index == next_index && on_checkpoint(foot, checkpoint))
    else {
        return;
    };

    if !progress.try_reach(checkpoint.index) {
        return;
    }

    respawn.0 = checkpoint.respawn_position;
    if let Some(mut material) = materials.get_mut(&checkpoint.flag_material) {
        material.base_color = CHECKPOINT_REACHED_COLOR;
    }

    if progress.is_finished() {
        chat.push(
            "Obby",
            "You finished the Obby! Open the menu to pick another world or replay.",
        );
    } else {
        chat.push(
            "Checkpoint",
            format!(
                "Checkpoint {}/{} reached!",
                progress.reached(),
                OBBY_RESPAWN_CHECKPOINT_COUNT
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checkpoint_def(index: usize) -> &'static ObbyCheckpointDef {
        OBBY_CHECKPOINTS
            .iter()
            .find(|def| def.index == index)
            .expect("checkpoint index exists")
    }

    fn checkpoint(index: usize) -> ObbyCheckpoint {
        let def = checkpoint_def(index);
        let surface_center = studs3(def.x_studs, def.top_studs, def.z_studs);
        ObbyCheckpoint {
            index: def.index,
            center: surface_center,
            half_extents: Vec2::new(studs(def.half_width_studs), studs(def.half_depth_studs)),
            respawn_position: stand_on_surface(surface_center),
            flag_material: Handle::default(),
        }
    }

    #[test]
    fn layout_covers_start_to_finish() {
        assert_eq!(OBBY_PADS.len(), OBBY_PAD_COUNT);
        assert_eq!(OBBY_PADS[0].top_studs, 0.0);
        let finish = OBBY_PADS[OBBY_PAD_COUNT - 1];
        assert_eq!(finish.top_studs, 12.5);
        assert_eq!(finish.x_studs, 0.0);
        assert_eq!(finish.z_studs, -89.0);
        assert_eq!(finish.width_studs, 12.0);
        assert_eq!(finish.depth_studs, 12.0);
        // Every pad has a positive thickness and its underside stays above
        // the kill plane (early pads extend below y = 0 by design).
        for pad in &OBBY_PADS {
            assert!(pad.width_studs > 0.0 && pad.depth_studs > 0.0);
            assert!(pad.thickness_studs > 0.5);
            assert!(
                studs(pad.top_studs - pad.thickness_studs) > super::super::KILL_PLANE_Y,
                "pad {} reaches the kill plane",
                pad.name
            );
        }
    }

    #[test]
    fn consecutive_pads_are_jumpable() {
        for pair in OBBY_PADS.windows(2) {
            let (prev, next) = (pair[0], pair[1]);
            // The course advances along -Z: next pad is nearer -89.
            assert!(next.z_studs < prev.z_studs);
            let gap =
                (prev.z_studs - prev.depth_studs * 0.5) - (next.z_studs + next.depth_studs * 0.5);
            assert!(
                (0.0..=3.5).contains(&gap),
                "gap between {} and {} is {gap} studs",
                prev.name,
                next.name
            );
            let rise = next.top_studs - prev.top_studs;
            assert!(
                (0.0..=2.0).contains(&rise),
                "rise between {} and {} is {rise} studs",
                prev.name,
                next.name
            );
            // Footprints overlap in X so a straight jump is always possible.
            let prev_left = prev.x_studs - prev.width_studs * 0.5;
            let prev_right = prev.x_studs + prev.width_studs * 0.5;
            let next_left = next.x_studs - next.width_studs * 0.5;
            let next_right = next.x_studs + next.width_studs * 0.5;
            assert!(
                prev_left.max(next_left) < prev_right.min(next_right),
                "{} and {} do not overlap in X",
                prev.name,
                next.name
            );
        }
    }

    #[test]
    fn checkpoints_match_their_pads() {
        assert_eq!(OBBY_RESPAWN_CHECKPOINT_COUNT, 2);
        for (i, def) in OBBY_CHECKPOINTS.iter().enumerate() {
            assert_eq!(def.index, i);
            assert_eq!(def.is_finish, i == OBBY_CHECKPOINTS.len() - 1);
            let pad = OBBY_PADS[def.pad_index];
            assert_eq!(def.x_studs, pad.x_studs);
            assert_eq!(def.z_studs, pad.z_studs);
            assert_eq!(def.top_studs, pad.top_studs);
            assert_eq!(def.half_width_studs, pad.width_studs * 0.5);
            assert_eq!(def.half_depth_studs, pad.depth_studs * 0.5);
            assert_eq!(checkpoint_for_pad(def.pad_index), Some(def));
        }

        let cp1 = checkpoint_def(0);
        assert_eq!((cp1.x_studs, cp1.top_studs, cp1.z_studs), (0.0, 3.0, -24.0));
        let cp2 = checkpoint_def(1);
        assert_eq!(
            (cp2.x_studs, cp2.top_studs, cp2.z_studs),
            (-1.0, 8.5, -60.0)
        );
        let finish = checkpoint_def(2);
        assert!(finish.is_finish);
        assert_eq!(
            (finish.x_studs, finish.top_studs, finish.z_studs),
            (0.0, 12.5, -89.0)
        );
        assert_eq!(checkpoint_for_pad(0), None);
        assert_eq!(checkpoint_for_pad(1), None);
    }

    #[test]
    fn checkpoint_respawn_is_above_its_surface() {
        for def in &OBBY_CHECKPOINTS {
            let cp = checkpoint(def.index);
            let foot = cp.respawn_position - Vec3::Y * player_half_height();
            assert!((foot.y - (studs(def.top_studs) + studs(0.12))).abs() < 1e-4);
            assert!((foot.x - studs(def.x_studs)).abs() < 1e-4);
            assert!((foot.z - studs(def.z_studs)).abs() < 1e-4);
        }
    }

    #[test]
    fn checkpoint_trigger_is_a_volume_not_a_point() {
        let cp = checkpoint(0);
        // Standing at the center of Checkpoint 1 triggers it.
        assert!(on_checkpoint(cp.center, &cp));
        // Standing near an edge still triggers it.
        assert!(on_checkpoint(
            cp.center + Vec3::new(studs(4.5), 0.0, studs(-4.5)),
            &cp
        ));
        // Jumping above the pad still triggers it.
        assert!(on_checkpoint(
            cp.center + Vec3::new(0.0, CHECKPOINT_TRIGGER_ABOVE - 0.01, 0.0),
            &cp
        ));
        // Outside the pad footprint does not.
        assert!(!on_checkpoint(
            cp.center + Vec3::new(studs(6.0), 0.0, 0.0),
            &cp
        ));
        assert!(!on_checkpoint(
            cp.center + Vec3::new(0.0, 0.0, studs(6.0)),
            &cp
        ));
        // Hanging underneath the floating pad does not.
        assert!(!on_checkpoint(
            cp.center - Vec3::new(0.0, CHECKPOINT_TRIGGER_BELOW + 0.1, 0.0),
            &cp
        ));
        // Far above the pad does not.
        assert!(!on_checkpoint(
            cp.center + Vec3::new(0.0, CHECKPOINT_TRIGGER_ABOVE + 0.1, 0.0),
            &cp
        ));
    }

    #[test]
    fn progress_requires_checkpoints_in_order() {
        let mut progress = ObbyProgress::new(OBBY_CHECKPOINTS.len());
        assert_eq!(progress.next_index(), Some(0));
        assert!(!progress.is_finished());

        // Skipping ahead does nothing.
        assert!(!progress.try_reach(1));
        assert!(!progress.try_reach(2));
        assert_eq!(progress.reached(), 0);

        assert!(progress.try_reach(0));
        assert_eq!(progress.reached(), 1);
        assert_eq!(progress.next_index(), Some(1));
        // Re-triggering the same checkpoint does not advance.
        assert!(!progress.try_reach(0));

        assert!(progress.try_reach(1));
        assert_eq!(progress.next_index(), Some(2));
        assert!(!progress.is_finished());

        assert!(progress.try_reach(2));
        assert!(progress.is_finished());
        assert_eq!(progress.next_index(), None);
        assert!(!progress.try_reach(2));

        // An unused progress (non-obby template) is never finished.
        let idle = ObbyProgress::default();
        assert_eq!(idle.next_index(), None);
        assert!(!idle.is_finished());
        assert!(!idle.clone().try_reach(0));
    }

    #[test]
    fn flag_pole_sits_on_the_pad_top() {
        for def in &OBBY_CHECKPOINTS {
            let pad = OBBY_PADS[def.pad_index];
            let local = flag_pole_local_position(&pad);
            // Pad center is half a thickness below the top surface.
            let pole_bottom_local = local.y - FLAG_POLE_HEIGHT * 0.5;
            assert!((pole_bottom_local - studs(pad.thickness_studs * 0.5)).abs() < 1e-4);
            // Flag stands on the back half of the pad, inside its footprint.
            let z_studs = local.z / STUD_SIZE;
            assert!(z_studs < 0.0);
            assert!(z_studs.abs() < pad.depth_studs * 0.5);
        }
    }
}
