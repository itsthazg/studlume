//! Flat Terrain template: a 512 x 4 x 512 stud grassy floor with its top
//! surface at `y = 0`, decorated with deterministic blocky trees and rocks.
//!
//! All decoration positions come from a fixed-seed generator
//! ([`flat_terrain_props`]) and leave a clear circle around the spawn point at
//! the origin, so every run of the template looks identical.

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::constants::*;

use super::{TemplateAssets, TemplateEntity};

/// Floor dimensions in studs.
pub const FLAT_TERRAIN_WIDTH_STUDS: f32 = 512.0;
pub const FLAT_TERRAIN_HEIGHT_STUDS: f32 = 4.0;
pub const FLAT_TERRAIN_DEPTH_STUDS: f32 = 512.0;

/// Number of deterministic decorations.
pub const TREE_COUNT: usize = 26;
pub const ROCK_COUNT: usize = 12;

/// Props are scattered inside `[-PROP_LIMIT_STUDS, PROP_LIMIT_STUDS]` on both
/// horizontal axes, outside [`SPAWN_CLEAR_RADIUS_STUDS`] around the origin and
/// at least [`PROP_MIN_SPACING_STUDS`] apart from each other.
pub const PROP_LIMIT_STUDS: f32 = 228.0;
pub const SPAWN_CLEAR_RADIUS_STUDS: f32 = 26.0;
pub const PROP_MIN_SPACING_STUDS: f32 = 10.0;

/// Tree and rock dimensions in meters at scale 1.0, in tree/rock local space.
/// Tree roots are placed so the bottom of the trunk rests on the floor at
/// `y = 0`.
pub const TREE_TRUNK_SIZE: Vec3 = studs3(1.0, 4.0, 1.0);
pub const TREE_CANOPY_LOWER_SIZE: Vec3 = studs3(5.0, 1.6, 5.0);
pub const TREE_CANOPY_UPPER_SIZE: Vec3 = studs3(3.6, 1.5, 3.6);
pub const TREE_CANOPY_TOP_SIZE: Vec3 = studs3(2.2, 1.2, 2.2);
pub const TREE_CANOPY_LOWER_OFFSET: Vec3 = studs3(0.0, 2.4, 0.0);
pub const TREE_CANOPY_UPPER_OFFSET: Vec3 = studs3(0.0, 3.7, 0.0);
pub const TREE_CANOPY_TOP_OFFSET: Vec3 = studs3(0.0, 4.85, 0.0);
pub const ROCK_BASE_SIZE: Vec3 = studs3(2.2, 1.5, 1.8);
/// Fraction of the rock height above the floor for its center; slightly below
/// half buries the rock a little so it looks grounded.
pub const ROCK_CENTER_HEIGHT_FACTOR: f32 = 0.45;

pub const TREE_SCALE_RANGE: (f32, f32) = (0.85, 1.30);
pub const ROCK_SCALE_RANGE: (f32, f32) = (0.65, 1.35);

const PROP_SEED: u32 = 0x0BB1_5EED;
const MAX_PLACEMENT_ATTEMPTS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlatPropKind {
    Tree,
    Rock,
}

/// One deterministic decoration on the flat terrain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlatProp {
    pub kind: FlatPropKind,
    pub x_studs: f32,
    pub z_studs: f32,
    pub scale: f32,
    pub rotation: f32,
}

/// Small deterministic linear congruential generator; no external RNG crate.
struct DeterministicRng {
    state: u32,
}

impl DeterministicRng {
    const fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    fn next_u32(&mut self) -> u32 {
        self.state = self
            .state
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        self.state
    }

    fn unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / 16_777_216.0
    }

    fn range(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.unit()
    }
}

fn placement_is_free(x: f32, z: f32, placed: &[FlatProp]) -> bool {
    if x.hypot(z) < SPAWN_CLEAR_RADIUS_STUDS {
        return false;
    }
    !placed
        .iter()
        .any(|prop| Vec2::new(prop.x_studs - x, prop.z_studs - z).length() < PROP_MIN_SPACING_STUDS)
}

/// Build the deterministic list of trees and rocks for Flat Terrain.
pub fn flat_terrain_props() -> Vec<FlatProp> {
    let mut rng = DeterministicRng::new(PROP_SEED);
    let mut props = Vec::with_capacity(TREE_COUNT + ROCK_COUNT);

    for index in 0..(TREE_COUNT + ROCK_COUNT) {
        let kind = if index < TREE_COUNT {
            FlatPropKind::Tree
        } else {
            FlatPropKind::Rock
        };

        let mut position = None;
        for _ in 0..MAX_PLACEMENT_ATTEMPTS {
            let x = rng.range(-PROP_LIMIT_STUDS, PROP_LIMIT_STUDS);
            let z = rng.range(-PROP_LIMIT_STUDS, PROP_LIMIT_STUDS);
            if placement_is_free(x, z, &props) {
                position = Some((x, z));
                break;
            }
        }

        // Practically unreachable with a 456 x 456 stud field and 38 props, but
        // keeps the function total and deterministic without panicking.
        let (x_studs, z_studs) = position.unwrap_or_else(|| {
            let angle = index as f32 * 2.399_963;
            let ring = (index / 6) as f32 * 18.0;
            let radius = (SPAWN_CLEAR_RADIUS_STUDS + 12.0 + ring).min(PROP_LIMIT_STUDS);
            (radius * angle.cos(), radius * angle.sin())
        });

        let scale_range = match kind {
            FlatPropKind::Tree => TREE_SCALE_RANGE,
            FlatPropKind::Rock => ROCK_SCALE_RANGE,
        };
        let scale = rng.range(scale_range.0, scale_range.1);
        let rotation = rng.range(0.0, std::f32::consts::TAU);

        props.push(FlatProp {
            kind,
            x_studs,
            z_studs,
            scale,
            rotation,
        });
    }

    props
}

pub(super) fn spawn_flat_terrain(commands: &mut Commands, assets: &TemplateAssets) {
    let floor_size = studs3(
        FLAT_TERRAIN_WIDTH_STUDS,
        FLAT_TERRAIN_HEIGHT_STUDS,
        FLAT_TERRAIN_DEPTH_STUDS,
    );
    commands.spawn((
        Name::new("Flat Terrain Floor"),
        TemplateEntity,
        Mesh3d(assets.flat_terrain_mesh.clone()),
        MeshMaterial3d(assets.flat_terrain_material.clone()),
        // The top surface sits exactly at y = 0.
        Transform::from_xyz(0.0, -floor_size.y * 0.5, 0.0),
        RigidBody::Static,
        Collider::cuboid(floor_size.x, floor_size.y, floor_size.z),
    ));

    for prop in flat_terrain_props() {
        match prop.kind {
            FlatPropKind::Tree => spawn_tree(commands, assets, &prop),
            FlatPropKind::Rock => spawn_rock(commands, assets, &prop),
        }
    }
}

fn spawn_tree(commands: &mut Commands, assets: &TemplateAssets, prop: &FlatProp) {
    let scale = prop.scale;
    commands.spawn((
        Name::new("Tree"),
        TemplateEntity,
        Mesh3d(assets.tree_trunk_mesh.clone()),
        MeshMaterial3d(assets.tree_trunk_material.clone()),
        // Root origin is the trunk center; scaling the root scales the trunk,
        // its canopy children and the collider uniformly.
        Transform::from_xyz(
            studs(prop.x_studs),
            TREE_TRUNK_SIZE.y * 0.5 * scale,
            studs(prop.z_studs),
        )
        .with_rotation(Quat::from_rotation_y(prop.rotation))
        .with_scale(Vec3::splat(scale)),
        RigidBody::Static,
        Collider::cuboid(TREE_TRUNK_SIZE.x, TREE_TRUNK_SIZE.y, TREE_TRUNK_SIZE.z),
        children![
            (
                Name::new("Lower Canopy"),
                Mesh3d(assets.tree_canopy_lower_mesh.clone()),
                MeshMaterial3d(assets.tree_leaves_dark_material.clone()),
                Transform::from_translation(TREE_CANOPY_LOWER_OFFSET),
            ),
            (
                Name::new("Upper Canopy"),
                Mesh3d(assets.tree_canopy_upper_mesh.clone()),
                MeshMaterial3d(assets.tree_leaves_light_material.clone()),
                Transform::from_translation(TREE_CANOPY_UPPER_OFFSET),
            ),
            (
                Name::new("Top Canopy"),
                Mesh3d(assets.tree_canopy_top_mesh.clone()),
                MeshMaterial3d(assets.tree_leaves_dark_material.clone()),
                Transform::from_translation(TREE_CANOPY_TOP_OFFSET),
            ),
        ],
    ));
}

fn spawn_rock(commands: &mut Commands, assets: &TemplateAssets, prop: &FlatProp) {
    let scale = prop.scale;
    let rotation = Quat::from_rotation_y(prop.rotation)
        * Quat::from_rotation_z((prop.rotation * 0.5).sin() * 0.15);
    commands.spawn((
        Name::new("Rock"),
        TemplateEntity,
        Mesh3d(assets.rock_mesh.clone()),
        MeshMaterial3d(assets.rock_material.clone()),
        Transform::from_xyz(
            studs(prop.x_studs),
            ROCK_BASE_SIZE.y * ROCK_CENTER_HEIGHT_FACTOR * scale,
            studs(prop.z_studs),
        )
        .with_rotation(rotation)
        .with_scale(Vec3::splat(scale)),
        RigidBody::Static,
        Collider::cuboid(ROCK_BASE_SIZE.x, ROCK_BASE_SIZE.y, ROCK_BASE_SIZE.z),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn props_are_deterministic() {
        assert_eq!(flat_terrain_props(), flat_terrain_props());
    }

    #[test]
    fn props_have_expected_counts_and_scales() {
        let props = flat_terrain_props();
        assert_eq!(props.len(), TREE_COUNT + ROCK_COUNT);
        let trees = props
            .iter()
            .filter(|prop| prop.kind == FlatPropKind::Tree)
            .count();
        let rocks = props
            .iter()
            .filter(|prop| prop.kind == FlatPropKind::Rock)
            .count();
        assert_eq!(trees, TREE_COUNT);
        assert_eq!(rocks, ROCK_COUNT);

        for prop in &props {
            let (min, max) = match prop.kind {
                FlatPropKind::Tree => TREE_SCALE_RANGE,
                FlatPropKind::Rock => ROCK_SCALE_RANGE,
            };
            assert!(
                prop.scale >= min && prop.scale <= max,
                "scale {}",
                prop.scale
            );
            assert!(prop.rotation >= 0.0 && prop.rotation <= std::f32::consts::TAU);
        }
    }

    #[test]
    fn props_stay_inside_the_floor_and_clear_of_spawn() {
        for prop in flat_terrain_props() {
            assert!(prop.x_studs.abs() <= PROP_LIMIT_STUDS);
            assert!(prop.z_studs.abs() <= PROP_LIMIT_STUDS);
            assert!(
                prop.x_studs.hypot(prop.z_studs) >= SPAWN_CLEAR_RADIUS_STUDS - 1e-3,
                "prop too close to spawn: ({}, {})",
                prop.x_studs,
                prop.z_studs
            );
        }
    }

    #[test]
    fn props_do_not_overlap() {
        let props = flat_terrain_props();
        for (i, a) in props.iter().enumerate() {
            for b in &props[i + 1..] {
                let distance = Vec2::new(a.x_studs - b.x_studs, a.z_studs - b.z_studs).length();
                assert!(
                    distance >= PROP_MIN_SPACING_STUDS - 1e-3,
                    "props {i} and {:?} are only {distance} studs apart",
                    b.kind
                );
            }
        }
    }
}
