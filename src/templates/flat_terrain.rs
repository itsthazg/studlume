//! Flat Terrain template: a 512 x 4 x 512 stud grassy floor with its top
//! surface at `y = 0`, decorated with deterministic cube trees and rocks.
//!
//! All decoration positions come from a fixed-seed generator
//! ([`flat_terrain_props`]) and leave a clear circle around the spawn point at
//! the origin, so every run of the template looks identical.

use avian3d::prelude::*;
use bevy::{
    asset::RenderAssetUsages, prelude::*, render::render_resource::PrimitiveTopology,
    world_serialization::WorldAssetRoot,
};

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

/// Deterministic 0..1 hash for mesh jitter (stable across runs/platforms).
fn blob_hash(seed: u32, a: u32, b: u32) -> f32 {
    let mut h = seed ^ a.wrapping_mul(0x8da6_b343) ^ b.wrapping_mul(0xd816_3841);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0x00ff_ffff) as f32 / 16_777_216.0
}

/// Assemble a non-indexed flat-shaded mesh from explicit triangles.
fn flat_shaded_mesh(positions: Vec<[f32; 3]>, normals: Vec<[f32; 3]>, uvs: Vec<[f32; 2]>) -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh
}

fn push_flat_tri(
    positions: &mut Vec<[f32; 3]>,
    normals: &mut Vec<[f32; 3]>,
    uvs: &mut Vec<[f32; 2]>,
    a: Vec3,
    b: Vec3,
    c: Vec3,
    fallback_normal: Vec3,
) {
    let normal = (b - a).cross(c - a);
    let normal = if normal.length_squared() > 1e-12 {
        normal.normalize()
    } else {
        fallback_normal
    };
    for (point, u, v) in [(a, 0.0, 0.0), (b, 1.0, 0.0), (c, 0.0, 1.0)] {
        positions.push(point.to_array());
        normals.push(normal.to_array());
        uvs.push([u, v]);
    }
}

/// A low-poly displaced sphere (stylized rock / foliage blob): a coarse
/// lat/long grid whose vertices are scaled by a deterministic per-vertex
/// jitter, emitted as flat-shaded triangles. Origin at the center, like
/// the cuboid it replaces; `radii` are the half-extents.
pub fn displaced_blob_mesh(radii: Vec3, seed: u32, jitter: f32) -> Mesh {
    const LAT: usize = 7;
    const LON: usize = 10;
    let grid_point = |i: usize, j: usize| -> Vec3 {
        let phi = std::f32::consts::PI * j as f32 / LAT as f32;
        let theta = std::f32::consts::TAU * i as f32 / LON as f32;
        let dir = Vec3::new(phi.sin() * theta.cos(), phi.cos(), phi.sin() * theta.sin());
        let factor = if j == 0 || j == LAT {
            1.0
        } else {
            1.0 - jitter + 2.0 * jitter * blob_hash(seed, i as u32, j as u32)
        };
        dir * radii * factor
    };

    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    for j in 0..LAT {
        for i in 0..LON {
            let a = grid_point(i, j);
            let b = grid_point(i + 1, j);
            let c = grid_point(i, j + 1);
            let d = grid_point(i + 1, j + 1);
            let fallback = (a + b + c + d).normalize_or_zero();
            push_flat_tri(&mut positions, &mut normals, &mut uvs, a, c, b, fallback);
            push_flat_tri(&mut positions, &mut normals, &mut uvs, b, c, d, fallback);
        }
    }
    flat_shaded_mesh(positions, normals, uvs)
}

/// An 8-sided tapered trunk (wider at the bottom), flat-shaded, origin at
/// its center like the cuboid trunk it replaces.
pub fn tapered_trunk_mesh(bottom_radius: f32, top_radius: f32, height: f32) -> Mesh {
    const SIDES: usize = 8;
    let ring_point = |radius: f32, y: f32, side: usize| -> Vec3 {
        let angle = std::f32::consts::TAU * side as f32 / SIDES as f32;
        Vec3::new(angle.cos() * radius, y, angle.sin() * radius)
    };

    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let half = height * 0.5;
    for side in 0..SIDES {
        let next = side + 1;
        let bottom_a = ring_point(bottom_radius, -half, side);
        let bottom_b = ring_point(bottom_radius, -half, next);
        let top_a = ring_point(top_radius, half, side);
        let top_b = ring_point(top_radius, half, next);
        push_flat_tri(
            &mut positions,
            &mut normals,
            &mut uvs,
            bottom_a,
            bottom_b,
            top_b,
            Vec3::Y,
        );
        push_flat_tri(
            &mut positions,
            &mut normals,
            &mut uvs,
            bottom_a,
            top_b,
            top_a,
            Vec3::Y,
        );
        // Caps (top mostly hidden inside the canopy, bottom at the floor).
        push_flat_tri(
            &mut positions,
            &mut normals,
            &mut uvs,
            Vec3::new(0.0, half, 0.0),
            top_a,
            top_b,
            Vec3::Y,
        );
        push_flat_tri(
            &mut positions,
            &mut normals,
            &mut uvs,
            Vec3::new(0.0, -half, 0.0),
            bottom_b,
            bottom_a,
            Vec3::NEG_Y,
        );
    }
    flat_shaded_mesh(positions, normals, uvs)
}

/// Kinds of downloaded stylized props scattered over the Flat Terrain.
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

/// Number of barrel/bench decorations on the Flat Terrain.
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
        Name::new("Flat Terrain Floor"),
        TemplateEntity,
        Mesh3d(assets.flat_terrain_mesh.clone()),
        MeshMaterial3d(assets.flat_terrain_material.clone()),
        // The top surface sits exactly at y = 0.
        Transform::from_xyz(0.0, -floor_size.y * 0.5, 0.0),
        RigidBody::Static,
        Collider::cuboid(floor_size.x, floor_size.y, floor_size.z),
    ));

    let props = flat_terrain_props();
    for prop in &props {
        match prop.kind {
            FlatPropKind::Tree => spawn_tree(commands, assets, prop),
            FlatPropKind::Rock => spawn_rock(commands, assets, prop),
        }
    }
    for decor in flat_terrain_decor(&props) {
        spawn_decor_prop(commands, assets, &decor);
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
    fn displaced_blob_is_deterministic_bounded_and_flat_shaded() {
        use bevy::mesh::VertexAttributeValues;

        let radii = Vec3::new(1.4, 0.8, 1.4);
        let first = displaced_blob_mesh(radii, 42, 0.2);
        let second = displaced_blob_mesh(radii, 42, 0.2);
        let other_seed = displaced_blob_mesh(radii, 43, 0.2);

        let positions_of = |mesh: &Mesh| match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
            other => panic!("expected Float32x3 positions, got {other:?}"),
        };
        let (a, b, c) = (
            positions_of(&first),
            positions_of(&second),
            positions_of(&other_seed),
        );
        assert_eq!(a, b, "same seed must reproduce the same blob");
        assert_ne!(a, c, "different seeds should differ");
        assert!(a.len() % 3 == 0 && !a.is_empty(), "flat-shaded triangles");
        assert!(first.indices().is_none(), "blob mesh is non-indexed");

        for [x, y, z] in &a {
            // Jitter can push vertices out by up to the jitter factor.
            assert!(
                x.abs() <= radii.x * 1.21 && y.abs() <= radii.y * 1.21 && z.abs() <= radii.z * 1.21
            );
        }
        let normals = match first.attribute(Mesh::ATTRIBUTE_NORMAL) {
            Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
            other => panic!("expected Float32x3 normals, got {other:?}"),
        };
        assert_eq!(normals.len(), a.len());
        for n in &normals {
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            // Degenerate pole triangles fall back to a unit axis normal.
            assert!((len - 1.0).abs() < 1e-4, "non-unit normal {n:?}");
        }
    }

    #[test]
    fn tapered_trunk_narrows_toward_the_top() {
        use bevy::mesh::VertexAttributeValues;

        let mesh = tapered_trunk_mesh(0.14, 0.07, 1.12);
        let positions = match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
            other => panic!("expected Float32x3 positions, got {other:?}"),
        };
        let mut bottom_radius = 0.0_f32;
        let mut top_radius = f32::MAX;
        for [x, y, z] in &positions {
            let radial = (x * x + z * z).sqrt();
            if (y + 0.56).abs() < 1e-6 {
                bottom_radius = bottom_radius.max(radial);
            }
            if (y - 0.56).abs() < 1e-6 && radial > 1e-6 {
                top_radius = top_radius.min(radial);
            }
        }
        assert!((bottom_radius - 0.14).abs() < 1e-5);
        assert!((top_radius - 0.07).abs() < 1e-5);
    }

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
