//! Forest template: a 512 x 4 x 512 stud grassy floor with its top
//! surface at `y = 0`, decorated with deterministic stylized trees, rocks
//! and downloaded props.
//!
//! All decoration positions come from a fixed-seed generator
//! ([`flat_terrain_props`]) and leave a clear circle around the spawn point at
//! the origin, so every run of the template looks identical.

use avian3d::prelude::*;
use bevy::{prelude::*, world_serialization::WorldAssetRoot};

use crate::constants::*;

use super::{TemplateAssets, TemplateEntity};

/// Floor dimensions in studs.
pub const FLAT_TERRAIN_WIDTH_STUDS: f32 = 512.0;
pub const FLAT_TERRAIN_HEIGHT_STUDS: f32 = 4.0;
pub const FLAT_TERRAIN_DEPTH_STUDS: f32 = 512.0;

/// Number of deterministic decorations. Denser than a plain field so the
/// Forest world reads as a wood, but still a handful of scene instances
/// per look direction after frustum culling.
pub const TREE_COUNT: usize = 40;
pub const ROCK_COUNT: usize = 14;

/// Props are scattered inside `[-PROP_LIMIT_STUDS, PROP_LIMIT_STUDS]` on both
/// horizontal axes, outside [`SPAWN_CLEAR_RADIUS_STUDS`] around the origin and
/// at least [`PROP_MIN_SPACING_STUDS`] apart from each other.
pub const PROP_LIMIT_STUDS: f32 = 228.0;
pub const SPAWN_CLEAR_RADIUS_STUDS: f32 = 26.0;
pub const PROP_MIN_SPACING_STUDS: f32 = 10.0;

/// Downloaded stylized nature scenes (Quaternius Ultimate Nature Pack,
/// CC0): three tree variants and two rock variants.
pub const TREE_MODEL_PATHS: [&str; 3] = [
    "models/nature/BirchTree_1.gltf",
    "models/nature/BirchTree_2.gltf",
    "models/nature/PineTree_1.gltf",
];
pub const ROCK_MODEL_PATHS: [&str; 2] = ["models/nature/Rock_1.gltf", "models/nature/Rock_2.gltf"];

/// Half-extents of the tree trunk collider (meters at scale 1). Only the
/// trunk blocks movement; the canopy is above the player.
pub const TREE_TRUNK_COLLIDER: Vec3 = Vec3::new(0.16, 1.0, 0.16);
/// Half-extents of the rock collider (meters at scale 1), roughly the
/// average bulk of the two rock models.
pub const ROCK_COLLIDER_HALF: Vec3 = Vec3::new(0.25, 0.3, 0.25);

/// Scale ranges for the downloaded models: the Quaternius trees are ~3.6 m
/// tall at scale 1, so 0.45..0.7 yields 1.6..2.5 m trees (roughly one to
/// two player heights) instead of towering over the world.
pub const TREE_SCALE_RANGE: (f32, f32) = (0.45, 0.70);
pub const ROCK_SCALE_RANGE: (f32, f32) = (0.50, 0.90);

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

/// Build the deterministic list of trees and rocks for Forest.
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

/// Kinds of downloaded stylized props scattered over the Forest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecorKind {
    Barrel,
    Bench,
}

/// One deterministic downloaded-model decoration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DecorProp {
    pub kind: DecorKind,
    pub x_studs: f32,
    pub z_studs: f32,
    pub scale: f32,
    pub rotation: f32,
}

/// Number of barrel/bench decorations on the Forest.
pub const DECOR_BARREL_COUNT: usize = 3;
pub const DECOR_BENCH_COUNT: usize = 2;

const DECOR_SEED: u32 = 0xDEC0_5EED;
/// Native (pre-scale) bounding size of each downloaded model, meters,
/// measured from the source FBX.
const BARREL_NATIVE_SIZE: Vec3 = Vec3::new(0.797, 0.988, 0.798);
const BARREL_NATIVE_SCALE: f32 = 0.85;
const BARREL_MIN_Y: f32 = 0.0;
const BENCH_NATIVE_SIZE: Vec3 = Vec3::new(2.466, 0.889, 0.792);
const BENCH_NATIVE_SCALE: f32 = 1.0;
const BENCH_MIN_Y: f32 = -0.198;

/// Deterministic barrel/bench placements that avoid the spawn circle,
/// the trees/rocks in `main_props`, and each other.
pub fn flat_terrain_decor(main_props: &[FlatProp]) -> Vec<DecorProp> {
    let mut rng = DeterministicRng::new(DECOR_SEED);
    let mut placed: Vec<DecorProp> = Vec::new();
    let kinds: Vec<DecorKind> = [
        vec![DecorKind::Barrel; DECOR_BARREL_COUNT],
        vec![DecorKind::Bench; DECOR_BENCH_COUNT],
    ]
    .concat();

    for (index, kind) in kinds.into_iter().enumerate() {
        let mut position = None;
        for _ in 0..MAX_PLACEMENT_ATTEMPTS {
            let x = rng.range(-PROP_LIMIT_STUDS, PROP_LIMIT_STUDS);
            let z = rng.range(-PROP_LIMIT_STUDS, PROP_LIMIT_STUDS);
            let clear_of_main = main_props
                .iter()
                .all(|p| Vec2::new(p.x_studs - x, p.z_studs - z).length() >= 12.0);
            let clear_of_decor = placed
                .iter()
                .all(|p| Vec2::new(p.x_studs - x, p.z_studs - z).length() >= 16.0);
            if x.hypot(z) >= SPAWN_CLEAR_RADIUS_STUDS && clear_of_main && clear_of_decor {
                position = Some((x, z));
                break;
            }
        }
        let (x_studs, z_studs) = position.unwrap_or_else(|| {
            let angle = index as f32 * 2.399_963;
            let radius =
                (SPAWN_CLEAR_RADIUS_STUDS + 12.0 + index as f32 * 18.0).min(PROP_LIMIT_STUDS);
            (radius * angle.cos(), radius * angle.sin())
        });
        let scale = match kind {
            DecorKind::Barrel => rng.range(0.9, 1.15),
            DecorKind::Bench => rng.range(0.9, 1.1),
        };
        placed.push(DecorProp {
            kind,
            x_studs,
            z_studs,
            scale,
            rotation: rng.range(0.0, std::f32::consts::TAU),
        });
    }
    placed
}

fn spawn_decor_prop(commands: &mut Commands, assets: &TemplateAssets, decor: &DecorProp) {
    let (scene, native_scale, native_size, min_y, name) = match decor.kind {
        DecorKind::Barrel => (
            assets.barrel_scene.clone(),
            BARREL_NATIVE_SCALE,
            BARREL_NATIVE_SIZE,
            BARREL_MIN_Y,
            "Barrel Prop",
        ),
        DecorKind::Bench => (
            assets.bench_scene.clone(),
            BENCH_NATIVE_SCALE,
            BENCH_NATIVE_SIZE,
            BENCH_MIN_Y,
            "Stone Bench Prop",
        ),
    };
    // Collider size in root space (root carries the placement scale).
    let collider_size = native_size * native_scale;
    let root_y = collider_size.y * 0.5 * decor.scale;
    let child_y = -collider_size.y * 0.5 - min_y * native_scale;
    commands
        .spawn((
            Name::new(name),
            TemplateEntity,
            RigidBody::Static,
            Collider::cuboid(
                collider_size.x * 0.5,
                collider_size.y * 0.5,
                collider_size.z * 0.5,
            ),
            Transform::from_xyz(studs(decor.x_studs), root_y, studs(decor.z_studs))
                .with_rotation(Quat::from_rotation_y(decor.rotation))
                .with_scale(Vec3::splat(decor.scale)),
        ))
        .with_children(|parent| {
            parent.spawn((
                WorldAssetRoot(scene),
                Transform::from_xyz(0.0, child_y, 0.0).with_scale(Vec3::splat(native_scale)),
            ));
        });
}

pub(super) fn spawn_flat_terrain(commands: &mut Commands, assets: &TemplateAssets) {
    let floor_size = studs3(
        FLAT_TERRAIN_WIDTH_STUDS,
        FLAT_TERRAIN_HEIGHT_STUDS,
        FLAT_TERRAIN_DEPTH_STUDS,
    );
    commands.spawn((
        Name::new("Forest Floor"),
        TemplateEntity,
        Mesh3d(assets.flat_terrain_mesh.clone()),
        MeshMaterial3d(assets.flat_terrain_material.clone()),
        // The top surface sits exactly at y = 0.
        Transform::from_xyz(0.0, -floor_size.y * 0.5, 0.0),
        RigidBody::Static,
        Collider::cuboid(floor_size.x, floor_size.y, floor_size.z),
    ));

    let props = flat_terrain_props();
    let (mut trees, mut rocks) = (0usize, 0usize);
    for prop in &props {
        match prop.kind {
            FlatPropKind::Tree => {
                spawn_tree(commands, assets, prop, trees);
                trees += 1;
            }
            FlatPropKind::Rock => {
                spawn_rock(commands, assets, prop, rocks);
                rocks += 1;
            }
        }
    }
    for decor in flat_terrain_decor(&props) {
        spawn_decor_prop(commands, assets, &decor);
    }
}

/// Spawn one stylized tree: a downloaded Quaternius scene under a physics
/// root whose cuboid collider only covers the trunk (so the player can walk
/// under the canopy). `variant` selects which tree model to use.
fn spawn_tree(commands: &mut Commands, assets: &TemplateAssets, prop: &FlatProp, variant: usize) {
    let scale = prop.scale;
    let scene = assets.tree_scenes[variant % assets.tree_scenes.len()].clone();
    let half = TREE_TRUNK_COLLIDER;
    commands
        .spawn((
            Name::new("Tree"),
            TemplateEntity,
            // Root sits at the trunk collider's center; the visual scene is
            // offset down so the tree's base stays on the floor at y = 0.
            Transform::from_xyz(studs(prop.x_studs), half.y * scale, studs(prop.z_studs))
                .with_rotation(Quat::from_rotation_y(prop.rotation))
                .with_scale(Vec3::splat(scale)),
            RigidBody::Static,
            Collider::cuboid(half.x, half.y, half.z),
        ))
        .with_children(|parent| {
            parent.spawn((
                WorldAssetRoot(scene),
                Transform::from_xyz(0.0, -half.y, 0.0),
            ));
        });
}

/// Spawn one stylized rock scene with a box collider matching its bulk.
fn spawn_rock(commands: &mut Commands, assets: &TemplateAssets, prop: &FlatProp, variant: usize) {
    let scale = prop.scale;
    let scene = assets.rock_scenes[variant % assets.rock_scenes.len()].clone();
    let half = ROCK_COLLIDER_HALF;
    let rotation = Quat::from_rotation_y(prop.rotation)
        * Quat::from_rotation_z((prop.rotation * 0.5).sin() * 0.15);
    commands
        .spawn((
            Name::new("Rock"),
            TemplateEntity,
            Transform::from_xyz(studs(prop.x_studs), half.y * scale, studs(prop.z_studs))
                .with_rotation(rotation)
                .with_scale(Vec3::splat(scale)),
            RigidBody::Static,
            Collider::cuboid(half.x, half.y, half.z),
        ))
        .with_children(|parent| {
            parent.spawn((
                WorldAssetRoot(scene),
                Transform::from_xyz(0.0, -half.y, 0.0),
            ));
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decor_placements_are_deterministic_and_clear_of_spawn() {
        let main = flat_terrain_props();
        let first = flat_terrain_decor(&main);
        let second = flat_terrain_decor(&main);
        assert_eq!(first, second);
        assert_eq!(
            first.iter().filter(|d| d.kind == DecorKind::Barrel).count(),
            DECOR_BARREL_COUNT
        );
        assert_eq!(
            first.iter().filter(|d| d.kind == DecorKind::Bench).count(),
            DECOR_BENCH_COUNT
        );
        for decor in &first {
            assert!(decor.x_studs.abs() <= PROP_LIMIT_STUDS + 1e-3);
            assert!(decor.z_studs.abs() <= PROP_LIMIT_STUDS + 1e-3);
            assert!(
                decor.x_studs.hypot(decor.z_studs) >= SPAWN_CLEAR_RADIUS_STUDS - 1e-3,
                "decor inside spawn clear circle: {decor:?}"
            );
            assert!((0.9..=1.15).contains(&decor.scale));
        }
    }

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
