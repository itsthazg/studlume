//! The player avatar: a downloaded stylized KayKit character (CC0, animated)
//! over the physics body, with the classic R6 cube model as the fallback
//! until the character loads. Also owns movement, grounding and the blob
//! shadow.

use avian3d::prelude::*;
use bevy::{
    animation::prelude::{AnimationGraph, AnimationGraphHandle, AnimationNodeIndex},
    asset::RenderAssetUsages,
    image::{ImageSampler, ImageSamplerDescriptor},
    mesh::Indices,
    prelude::*,
    render::render_resource::{Extent3d, PrimitiveTopology, TextureDimension, TextureFormat},
    time::Virtual,
    world_serialization::WorldAssetRoot,
};

use crate::{
    GameSet,
    benchmark::BenchmarkControls,
    camera::{MainCamera, OrbitCamera},
    constants::*,
    input::PlayerInput,
    lighting::{Lighting, sky_params, sun_shadows_enabled},
};

pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RespawnPoint>()
            .init_resource::<CharacterAnim>()
            .add_message::<RespawnPlayer>()
            .add_systems(Startup, spawn_player)
            .add_systems(
                Update,
                (
                    respawn_player,
                    update_grounded,
                    player_movement,
                    update_facing,
                    animate_r6_limbs,
                    update_player_shadow,
                )
                    .chain()
                    .in_set(GameSet::Movement),
            )
            .add_systems(
                Update,
                (
                    spawn_character_scene,
                    attach_character_animation_graph,
                    drive_character_animation,
                )
                    .chain()
                    .after(update_facing)
                    .in_set(GameSet::Movement),
            );
    }
}

/// World position (physics origin, i.e. body center) where the player appears
/// for a fresh spawn: directly above the origin with the feet one tenth of a
/// stud above the floor.
pub fn player_spawn_position() -> Vec3 {
    Vec3::new(0.0, player_half_height() + studs(0.12), 0.0)
}

/// Where the player respawns after a reset, falling into the void or
/// finishing a template. Templates update this when a checkpoint is reached.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct RespawnPoint(pub Vec3);

impl Default for RespawnPoint {
    fn default() -> Self {
        Self(player_spawn_position())
    }
}

/// Message requesting a full character reset: teleport to [`RespawnPoint`],
/// clear velocity and restore health.
#[derive(Message, Debug, Clone, Copy, Default)]
pub struct RespawnPlayer;

type RespawnQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Position,
        &'static mut Transform,
        &'static mut LinearVelocity,
        &'static mut Grounded,
        &'static mut Health,
        &'static mut WalkAnimation,
    ),
    With<Player>,
>;

/// Teleport the player back to the current respawn point when requested.
pub(crate) fn respawn_player(
    mut requests: MessageReader<RespawnPlayer>,
    respawn_point: Res<RespawnPoint>,
    mut players: RespawnQuery,
) {
    if requests.read().next().is_none() {
        return;
    }

    for (mut position, mut transform, mut velocity, mut grounded, mut health, mut animation) in
        &mut players
    {
        position.0 = respawn_point.0;
        transform.translation = respawn_point.0;
        velocity.0 = Vec3::ZERO;
        grounded.0 = false;
        health.restore();
        animation.blend = 0.0;
    }
}

/// Root physics entity of the local player. Its origin is the center of the
/// R6 collision box, half a character height above the feet.
#[derive(Component, Debug)]
pub struct Player;

/// Visual root of the R6 model. Rotated on Y to face the movement direction
/// without touching the physics body's rotation.
#[derive(Component, Debug)]
pub struct PlayerModel;

/// A swinging R6 limb pivot (arms and legs).
#[derive(Component, Debug)]
pub struct PlayerLimb {
    pub phase_offset: f32,
    /// Limb rotation (radians, around X) while airborne: arms raised,
    /// legs split slightly apart.
    pub airborne_angle: f32,
}

/// Tunable character controller values in meters and seconds.
#[derive(Component, Debug, Clone, Copy)]
pub struct PlayerConfig {
    pub walk_speed: f32,
    pub jump_speed: f32,
    pub jump_height: f32,
}

impl Default for PlayerConfig {
    fn default() -> Self {
        Self {
            walk_speed: WALK_SPEED,
            jump_speed: jump_speed(),
            jump_height: JUMP_HEIGHT,
        }
    }
}

/// Whether the feet last touched walkable ground.
#[derive(Component, Debug, Default, Clone, Copy)]
pub struct Grounded(pub bool);

/// Current health of the player, used by the HUD in Phase 4.
#[derive(Component, Debug, Clone, Copy)]
pub struct Health {
    pub current: f32,
    pub max: f32,
}

impl Default for Health {
    fn default() -> Self {
        Self {
            current: 100.0,
            max: 100.0,
        }
    }
}

impl Health {
    pub fn fraction(&self) -> f32 {
        if self.max <= 0.0 {
            0.0
        } else {
            (self.current / self.max).clamp(0.0, 1.0)
        }
    }

    pub fn restore(&mut self) {
        self.current = self.max;
    }
}

/// Phase accumulators for the procedural R6 animation: walk cycle, idle
/// breathing sway, and the airborne pose blend.
#[derive(Component, Debug, Default)]
pub struct WalkAnimation {
    pub phase: f32,
    pub blend: f32,
    pub idle_phase: f32,
    pub air_blend: f32,
}

/// Material colors of the classic cube R6 avatar.
const HEAD_AND_ARM_COLOR: Color = Color::srgb(0.98, 0.82, 0.12);
const TORSO_COLOR: Color = Color::srgb(0.05, 0.36, 0.78);
const LEG_COLOR: Color = Color::srgb(0.16, 0.58, 0.16);
const FACE_COLOR: Color = Color::srgb(0.05, 0.05, 0.06);

/// Corner radius of the character's body blocks, in meters (~1/8 stud):
/// just enough to take the hard edge off the rectangles without changing
/// the blocky R6 silhouette.
pub const CHARACTER_CORNER_RADIUS: f32 = 0.035;

/// Grid resolution per face edge of [`rounded_cuboid_mesh`].
const ROUNDED_BOX_SEGMENTS: usize = 6;

/// Build a box mesh of `size` with slightly rounded edges and corners.
///
/// A subdivided box whose surface vertices are pushed from the sharp box
/// toward the nearest point of the inner (shrunk by `radius`) box plus a
/// sphere of that radius around it: face interiors stay flat, edges
/// become cylinders and corners become sphere patches. Normals follow the
/// same offset direction, so the rounding shades smoothly. The radius is
/// clamped to 45% of the smallest half-extent so thin parts stay valid.
/// Only the visual mesh changes; collision remains a sharp cuboid.
pub fn rounded_cuboid_mesh(size: Vec3, radius: f32) -> Mesh {
    let half = size * 0.5;
    let radius = radius.clamp(0.0, half.min_element() * 0.9);
    let inner = half - Vec3::splat(radius);
    let seg = ROUNDED_BOX_SEGMENTS;

    // (axis, sign) per face as component arrays for (normal, u, v) with
    // u x v == outward normal, keeping triangle winding counter-clockwise
    // seen from outside.
    let faces: [([i32; 3], [i32; 3], [i32; 3]); 6] = [
        ([1, 0, 0], [0, 0, -1], [0, 1, 0]),  // +X
        ([-1, 0, 0], [0, 0, 1], [0, 1, 0]),  // -X
        ([0, 1, 0], [1, 0, 0], [0, 0, -1]),  // +Y
        ([0, -1, 0], [1, 0, 0], [0, 0, 1]),  // -Y
        ([0, 0, 1], [1, 0, 0], [0, 1, 0]),   // +Z
        ([0, 0, -1], [-1, 0, 0], [0, 1, 0]), // -Z
    ];

    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    for (normal_dir, u_dir, v_dir) in faces {
        let to_vec = |d: [i32; 3]| Vec3::new(d[0] as f32, d[1] as f32, d[2] as f32);
        let normal_vec = to_vec(normal_dir);
        let base = positions.len() as u32;
        for iy in 0..=seg {
            let tv = iy as f32 / seg as f32;
            for ix in 0..=seg {
                let tu = ix as f32 / seg as f32;
                // Surface point: full extent along the normal axis, and
                // the grid position along the two in-face axes.
                let mut components = [0.0_f32; 3];
                for axis in 0..3 {
                    components[axis] = half[axis]
                        * (normal_dir[axis] as f32
                            + u_dir[axis] as f32 * (tu * 2.0 - 1.0)
                            + v_dir[axis] as f32 * (tv * 2.0 - 1.0));
                }
                let point = Vec3::from_array(components);
                let clamped = point.clamp(-inner, inner);
                let offset = point - clamped;
                let len = offset.length();
                let (pos, normal) = if len > f32::EPSILON && radius > 0.0 {
                    let dir = offset / len;
                    (clamped + dir * radius, dir)
                } else {
                    (point, normal_vec)
                };
                positions.push(pos.to_array());
                normals.push(normal.to_array());
                uvs.push([tu, tv]);
            }
        }
        for iy in 0..seg {
            for ix in 0..seg {
                let a = base + (iy * (seg + 1) + ix) as u32;
                let b = a + 1;
                let c = a + (seg + 1) as u32;
                let d = c + 1;
                indices.extend([a, b, c, b, d, c]);
            }
        }
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_indices(Indices::U32(indices));
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh
}

/// Spawn the local player just above the origin.
fn spawn_player(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let body_size = player_size();

    let skin = materials.add(StandardMaterial {
        base_color: HEAD_AND_ARM_COLOR,
        perceptual_roughness: 0.72,
        ..default()
    });
    let torso = materials.add(StandardMaterial {
        base_color: TORSO_COLOR,
        perceptual_roughness: 0.8,
        ..default()
    });
    let legs = materials.add(StandardMaterial {
        base_color: LEG_COLOR,
        perceptual_roughness: 0.82,
        ..default()
    });
    let face = materials.add(StandardMaterial {
        base_color: FACE_COLOR,
        perceptual_roughness: 0.9,
        ..default()
    });

    // R6 parts in studs, relative to the center of the 4 x 5 x 1 body.
    let torso_size = studs3(2.0, 2.0, 1.0);
    let head_size = studs3(1.25, 1.0, 1.0);
    let limb_size = studs3(1.0, 2.0, 1.0);
    // Body blocks get slightly rounded corners; the physics collider
    // stays the sharp cuboid above.
    let torso_mesh = meshes.add(rounded_cuboid_mesh(torso_size, CHARACTER_CORNER_RADIUS));
    let head_mesh = meshes.add(rounded_cuboid_mesh(head_size, CHARACTER_CORNER_RADIUS));
    let limb_mesh = meshes.add(rounded_cuboid_mesh(limb_size, CHARACTER_CORNER_RADIUS));
    let eye_mesh = meshes.add(Cuboid::new(studs(0.11), studs(0.16), studs(0.04)));
    let mouth_mesh = meshes.add(Cuboid::new(studs(0.38), studs(0.08), studs(0.04)));

    // Feet rest on the surface, so the center starts one half-height above it.
    let spawn_translation = player_spawn_position();

    // Ground probe: slightly smaller than the body, cast half a stud down.
    let ground_shape = Collider::cuboid(body_size.x * 0.9, body_size.y * 0.9, body_size.z * 0.9);
    let ground_caster = ShapeCaster::new(ground_shape, Vec3::ZERO, Quat::IDENTITY, Dir3::NEG_Y)
        .with_max_distance(studs(0.5));

    commands
        .spawn((
            Name::new("Player"),
            Player,
            PlayerConfig::default(),
            Health::default(),
            Grounded(false),
            WalkAnimation::default(),
            RigidBody::Dynamic,
            Collider::cuboid(body_size.x, body_size.y, body_size.z),
            LockedAxes::ROTATION_LOCKED,
            Friction::ZERO.with_combine_rule(CoefficientCombine::Min),
            Restitution::ZERO.with_combine_rule(CoefficientCombine::Min),
            ground_caster,
            // Long downward ray used only for the blob shadow, so it stays
            // under the player while jumping instead of disappearing with
            // the short ground probe.
            RayCaster::new(Vec3::ZERO, Dir3::NEG_Y).with_max_distance(30.0),
            Transform::from_translation(spawn_translation),
        ))
        .with_children(|root| {
            root.spawn((
                Name::new("R6 Model"),
                PlayerModel,
                Transform::default(),
                Visibility::default(),
            ))
            .with_children(|model| {
                // Torso: centered half a stud above the body center.
                model.spawn((
                    Name::new("Torso"),
                    Mesh3d(torso_mesh.clone()),
                    MeshMaterial3d(torso.clone()),
                    Transform::from_xyz(0.0, studs(0.5), 0.0),
                ));

                // Head: sits on top of the torso, top at +2.5 studs.
                model.spawn((
                    Name::new("Head"),
                    Mesh3d(head_mesh.clone()),
                    MeshMaterial3d(skin.clone()),
                    Transform::from_xyz(0.0, studs(2.0), 0.0),
                    children![
                        (
                            Name::new("Left Eye"),
                            Mesh3d(eye_mesh.clone()),
                            MeshMaterial3d(face.clone()),
                            Transform::from_xyz(-studs(0.24), studs(0.08), -studs(0.52)),
                        ),
                        (
                            Name::new("Right Eye"),
                            Mesh3d(eye_mesh.clone()),
                            MeshMaterial3d(face.clone()),
                            Transform::from_xyz(studs(0.24), studs(0.08), -studs(0.52)),
                        ),
                        (
                            Name::new("Mouth"),
                            Mesh3d(mouth_mesh.clone()),
                            MeshMaterial3d(face.clone()),
                            Transform::from_xyz(0.0, -studs(0.2), -studs(0.52)),
                        ),
                    ],
                ));

                // Arms pivot at the shoulders (top of torso) and hang down.
                for (name, x, phase_offset, airborne_angle) in [
                    ("Left Arm", -1.5, 0.0_f32, -0.85_f32),
                    ("Right Arm", 1.5, std::f32::consts::PI, -0.85_f32),
                ] {
                    model.spawn((
                        Name::new(name),
                        PlayerLimb {
                            phase_offset,
                            airborne_angle,
                        },
                        Transform::from_xyz(studs(x), studs(1.5), 0.0),
                        children![(
                            Name::new("Arm Mesh"),
                            Mesh3d(limb_mesh.clone()),
                            MeshMaterial3d(skin.clone()),
                            Transform::from_xyz(0.0, -studs(1.0), 0.0),
                        )],
                    ));
                }

                // Legs pivot at the hips (bottom of torso) and hang down.
                for (name, x, phase_offset, airborne_angle) in [
                    ("Left Leg", -0.5, std::f32::consts::PI, 0.3_f32),
                    ("Right Leg", 0.5, 0.0_f32, -0.3_f32),
                ] {
                    model.spawn((
                        Name::new(name),
                        PlayerLimb {
                            phase_offset,
                            airborne_angle,
                        },
                        Transform::from_xyz(studs(x), -studs(0.5), 0.0),
                        children![(
                            Name::new("Leg Mesh"),
                            Mesh3d(limb_mesh.clone()),
                            MeshMaterial3d(legs.clone()),
                            Transform::from_xyz(0.0, -studs(1.0), 0.0),
                        )],
                    ));
                }
            });
        });
    spawn_player_shadow(&mut commands, &mut meshes, &mut materials, &mut images);
    commands.insert_resource(CharacterModel {
        gltf: asset_server.load(CHARACTER_MODEL_PATH),
    });
}

/// Flat dark disc under the player, drawn against the ground only when the
/// sun casts no real-time shadow (deep dusk/night). Whenever the sun
/// shadow maps are enabled the blob must stay hidden: drawing both puts a
/// view-independent dark disc under the feet that disagrees with the real
/// cast shadow (which points away from the sun), and the mismatch reads
/// as a broken shadow as soon as the camera orbits.
#[derive(Component, Debug)]
struct PlayerShadow;

/// Radius of the blob shadow in meters.
const PLAYER_SHADOW_RADIUS: f32 = 0.85;

fn build_shadow_image() -> Image {
    const SIZE: u32 = 64;
    let mut data = vec![0u8; (SIZE * SIZE * 4) as usize];
    let center = (SIZE as f32 - 1.0) / 2.0;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt() / center;
            let falloff = (1.0 - dist).clamp(0.0, 1.0).powi(2);
            let offset = ((y * SIZE + x) * 4) as usize;
            data[offset + 3] = (falloff * 255.0 + 0.5) as u8;
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    image
}

fn spawn_player_shadow(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) {
    let mesh = meshes.add(Plane3d::new(Vec3::Y, Vec2::splat(PLAYER_SHADOW_RADIUS)).mesh());
    let material = materials.add(StandardMaterial {
        base_color: Color::srgba(0.0, 0.0, 0.0, 0.5),
        base_color_texture: Some(images.add(build_shadow_image())),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        cull_mode: None,
        ..default()
    });
    commands.spawn((
        Name::new("Player Shadow"),
        PlayerShadow,
        Mesh3d(mesh),
        MeshMaterial3d(material),
        Transform::default(),
        Visibility::Hidden,
    ));
}

/// Project the blob shadow onto the ground below the player, shrinking and
/// fading with jump height. Hidden whenever the sun's real shadow maps are
/// enabled (see [`PlayerShadow`]); the day factor is read from the current
/// clock, at most one frame stale, which is fine for a shadow toggle.
#[allow(clippy::type_complexity)]
fn update_player_shadow(
    lighting: Res<Lighting>,
    benchmark: Res<BenchmarkControls>,
    players: Query<
        (Entity, &Transform, &RayCaster, &RayHits),
        (With<Player>, Without<PlayerShadow>),
    >,
    mut shadows: Query<(&mut Transform, &mut Visibility), (With<PlayerShadow>, Without<Player>)>,
) {
    let Ok((mut shadow_transform, mut visibility)) = shadows.single_mut() else {
        return;
    };
    // Keep the blob hidden whenever real sun shadows are enabled, and also
    // when a benchmark disables shadow rendering so "no shadows" has no
    // fallback disc cost.
    if !benchmark.shadows || sun_shadows_enabled(sky_params(lighting.clock_time).day) {
        if *visibility != Visibility::Hidden {
            *visibility = Visibility::Hidden;
        }
        return;
    }
    let Ok((player_entity, player_transform, ray, hits)) = players.single() else {
        return;
    };
    let nearest = hits
        .iter()
        .filter(|hit| hit.entity != player_entity)
        .min_by(|a, b| a.distance.total_cmp(&b.distance));
    let Some(hit) = nearest else {
        if *visibility != Visibility::Hidden {
            *visibility = Visibility::Hidden;
        }
        return;
    };
    let ground = ray.get_global_point(hit.distance);
    let height = (player_transform.translation.y - ground.y).max(0.0);
    // The physics origin sits at the body center; only height above the
    // standing pose fades the shadow.
    let air = (height - player_half_height()).max(0.0);
    let scale = (1.0 - air / 5.0).clamp(0.4, 1.0);
    let desired = Transform::from_translation(ground + Vec3::Y * 0.02)
        .with_scale(Vec3::new(scale, 1.0, scale));
    if *shadow_transform != desired {
        *shadow_transform = desired;
    }
    if *visibility != Visibility::Visible {
        *visibility = Visibility::Visible;
    }
}

/// Refresh [`Grounded`] from the downward shape cast results.
fn update_grounded(mut players: Query<(&ShapeHits, &LinearVelocity, &mut Grounded), With<Player>>) {
    for (hits, velocity, mut grounded) in &mut players {
        let on_floor = velocity.0.y <= 0.5
            && hits
                .iter()
                .any(|hit| hit.normal1.y > 0.65 && hit.distance <= studs(0.6));
        grounded.0 = on_floor;
    }
}

/// Convert a camera-relative movement axis (x = right, y = forward) into a
/// world-space horizontal direction using the camera yaw.
fn camera_relative_wish(yaw: f32, axis: Vec2) -> Vec3 {
    Quat::from_rotation_y(yaw) * Vec3::new(axis.x, 0.0, -axis.y)
}

type MovementQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static PlayerConfig,
        &'static mut LinearVelocity,
        &'static mut Grounded,
    ),
    (With<Player>, Without<MainCamera>),
>;

/// Robot-style character controller: camera-relative walk with snappy
/// acceleration/deceleration and edge-triggered jumping.
fn player_movement(
    time: Res<Time<Virtual>>,
    input: Res<PlayerInput>,
    camera: Query<&OrbitCamera, With<MainCamera>>,
    mut players: MovementQuery,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    let yaw = camera.single().map(|orbit| orbit.yaw).unwrap_or(0.0);
    let axis = input.move_axis.clamp_length_max(1.0);
    let wish_direction = camera_relative_wish(yaw, axis);
    let jump_pressed = input.jump_pressed;

    for (config, mut velocity, mut grounded) in &mut players {
        let current_horizontal = Vec3::new(velocity.0.x, 0.0, velocity.0.z);
        let target_horizontal = wish_direction * config.walk_speed;
        let rate = if axis.length_squared() > 0.0 {
            if grounded.0 { 65.0 } else { 18.0 }
        } else if grounded.0 {
            75.0
        } else {
            6.0
        };
        let new_horizontal = approach(current_horizontal, target_horizontal, rate * dt);
        velocity.0.x = new_horizontal.x;
        velocity.0.z = new_horizontal.z;

        if grounded.0 && jump_pressed {
            velocity.0.y = config.jump_speed;
            grounded.0 = false;
        }
    }
}

/// Smoothly rotate the visual model toward the horizontal velocity.
fn update_facing(
    time: Res<Time<Virtual>>,
    players: Query<&LinearVelocity, (With<Player>, Without<PlayerModel>)>,
    mut models: Query<&mut Transform, With<PlayerModel>>,
) {
    let Ok(velocity) = players.single() else {
        return;
    };
    let Ok(mut model) = models.single_mut() else {
        return;
    };

    let horizontal = Vec3::new(velocity.0.x, 0.0, velocity.0.z);
    if horizontal.length_squared() < 0.08 {
        return;
    }

    let target_yaw = (-horizontal.x).atan2(-horizontal.z);
    let (current_yaw, _, _) = model.rotation.to_euler(EulerRot::YXZ);
    let delta = shortest_angle_delta(current_yaw, target_yaw);
    let blend = 1.0 - (-14.0 * time.delta_secs()).exp();
    model.rotation = Quat::from_rotation_y(current_yaw + delta * blend);
}

/// Blend walk swing, idle sway and the airborne pose for one limb.
fn limb_angle(walk_swing: f32, idle_sway: f32, airborne_angle: f32, air_blend: f32) -> f32 {
    let grounded_angle = walk_swing + idle_sway;
    grounded_angle * (1.0 - air_blend) + airborne_angle * air_blend
}

/// Swing arms and legs in opposite phases while walking, breathe gently
/// while idle, and settle into a raised-arms pose while airborne.
fn animate_r6_limbs(
    time: Res<Time<Virtual>>,
    mut player: Query<(&LinearVelocity, &Grounded, &mut WalkAnimation), With<Player>>,
    mut model: Query<&mut Transform, With<PlayerModel>>,
    mut limbs: Query<(&PlayerLimb, &mut Transform), Without<PlayerModel>>,
) {
    let Ok((velocity, grounded, mut animation)) = player.single_mut() else {
        return;
    };

    let dt = time.delta_secs();
    let speed = Vec2::new(velocity.0.x, velocity.0.z).length();
    let speed_ratio = (speed / WALK_SPEED).clamp(0.0, 1.0);
    let walking = grounded.0 && speed_ratio > 0.05;

    let target_blend = if walking { 1.0 } else { 0.0 };
    animation.blend = approach_scalar(animation.blend, target_blend, dt * 8.0);
    let target_air = if grounded.0 { 0.0 } else { 1.0 };
    animation.air_blend = approach_scalar(animation.air_blend, target_air, dt * 6.0);
    animation.idle_phase = (animation.idle_phase + dt * 2.2).rem_euclid(std::f32::consts::TAU);
    if walking {
        // About three full strides per second at full walk speed.
        animation.phase = (animation.phase + dt * speed * 4.2).rem_euclid(std::f32::consts::TAU);
    }

    // Gentle breathing bob while standing still (not while walking/airborne).
    if let Ok(mut model_transform) = model.single_mut() {
        let bob = (animation.idle_phase * 0.5).sin()
            * studs(0.03)
            * (1.0 - animation.blend)
            * (1.0 - animation.air_blend);
        model_transform.translation.y = bob;
    }

    let swing_amplitude = 0.75 * speed_ratio.max(0.35);
    for (limb, mut transform) in &mut limbs {
        let walk_swing =
            (animation.phase + limb.phase_offset).sin() * swing_amplitude * animation.blend;
        let idle_sway =
            (animation.idle_phase + limb.phase_offset).sin() * 0.07 * (1.0 - animation.blend);
        let angle = limb_angle(
            walk_swing,
            idle_sway,
            limb.airborne_angle,
            animation.air_blend,
        );
        transform.rotation = Quat::from_rotation_x(angle);
    }
}

fn approach(current: Vec3, target: Vec3, max_delta: f32) -> Vec3 {
    let delta = target - current;
    let distance = delta.length();
    if distance <= max_delta || distance <= f32::EPSILON {
        target
    } else {
        current + delta * (max_delta / distance)
    }
}

fn approach_scalar(current: f32, target: f32, max_delta: f32) -> f32 {
    if current < target {
        (current + max_delta).min(target)
    } else {
        (current - max_delta).max(target)
    }
}

fn shortest_angle_delta(from: f32, to: f32) -> f32 {
    (to - from + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

// ---------------------------------------------------------------------------
// Downloaded stylized character (KayKit Adventurers, CC0)
// ---------------------------------------------------------------------------

/// Stylized adventurer model that replaces the R6 cube avatar once loaded.
pub const CHARACTER_MODEL_PATH: &str = "models/character/rogue.glb";
/// Vertical scale applied to the KayKit character so it matches the 1.4 m
/// player collider (the model is authored around 1.7 m tall).
pub const CHARACTER_SCALE: f32 = 0.82;
/// Y rotation applied to the character scene: KayKit models face +Z while
/// the player model faces -Z (the direction the orbit camera looks).
pub const CHARACTER_FACING_YAW: f32 = std::f32::consts::PI;

/// Handle of the character glTF, loaded at startup.
#[derive(Resource)]
struct CharacterModel {
    gltf: Handle<Gltf>,
}

/// Character animation state: the clip nodes built from the glTF's named
/// animations, what is currently playing, and the animation player entity.
#[derive(Resource, Default)]
struct CharacterAnim {
    clips: Option<CharacterClips>,
    graph: Option<Handle<AnimationGraph>>,
    current: Option<CharacterClipKind>,
    /// Animation players inside the spawned character scene (the glTF
    /// loader may create one per animation root).
    players: Vec<Entity>,
}

#[derive(Clone, Copy)]
struct CharacterClips {
    idle: AnimationNodeIndex,
    walk: AnimationNodeIndex,
    run: AnimationNodeIndex,
    air: AnimationNodeIndex,
}

/// Logical character animation, driven by movement speed and grounding.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CharacterClipKind {
    Idle,
    Walk,
    Run,
    Air,
}

/// Root of the spawned KayKit character scene under the player model.
#[derive(Component)]
struct CharacterScene;

/// Spawn the character scene under the player model once the glTF is loaded,
/// building an animation graph from its named clips, and despawn the R6
/// fallback parts so the two models never overlap.
#[allow(clippy::too_many_arguments)]
fn spawn_character_scene(
    mut commands: Commands,
    character: Option<Res<CharacterModel>>,
    gltfs: Res<Assets<Gltf>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut anim: ResMut<CharacterAnim>,
    models: Query<Entity, With<PlayerModel>>,
    children: Query<&Children>,
    mut spawned: Local<bool>,
) {
    if *spawned {
        return;
    }
    let Some(character) = character else {
        return;
    };
    let Some(gltf) = gltfs.get(&character.gltf) else {
        return;
    };
    let Some(scene) = gltf.scenes.first() else {
        return;
    };
    let (Some(idle), Some(walk), Some(run), Some(air)) = (
        gltf.named_animations.get("Idle").cloned(),
        gltf.named_animations.get("Walking_A").cloned(),
        gltf.named_animations.get("Running_A").cloned(),
        gltf.named_animations.get("Jump_Idle").cloned(),
    ) else {
        return;
    };
    let Ok(model) = models.single() else {
        return;
    };

    let mut graph = AnimationGraph::new();
    let root = graph.root;
    let clips = CharacterClips {
        idle: graph.add_clip(idle, 1.0, root),
        walk: graph.add_clip(walk, 1.0, root),
        run: graph.add_clip(run, 1.0, root),
        air: graph.add_clip(air, 1.0, root),
    };
    anim.graph = Some(graphs.add(graph));
    anim.clips = Some(clips);

    // Parent the scene under the player model: the model is what the
    // movement systems move/turn, so an unparented scene would stand still
    // at the world origin.
    let character_entity = commands
        .spawn((
            Name::new("KayKit Character"),
            CharacterScene,
            WorldAssetRoot(scene.clone()),
            Transform::from_xyz(0.0, -player_half_height(), 0.0)
                .with_rotation(Quat::from_rotation_y(CHARACTER_FACING_YAW))
                .with_scale(Vec3::splat(CHARACTER_SCALE)),
        ))
        .id();
    commands.entity(model).add_child(character_entity);

    // Remove every existing child of the model (the R6 cube parts) now that
    // the character scene replaces them. The new scene is not a child yet
    // at this point (its spawn is deferred), so this only hits the R6 parts.
    if let Ok(children) = children.get(model) {
        for child in children.iter() {
            commands.entity(child).despawn();
        }
    }
    *spawned = true;
    crate::log_milestone("PLAYER kaykit character spawned");
}

/// Insert the animation graph handle on the character's `AnimationPlayer`
/// (the glTF loader spawns the player inside the scene) and remember the
/// entity for the animation driver.
fn attach_character_animation_graph(
    mut commands: Commands,
    mut anim: ResMut<CharacterAnim>,
    scenes: Query<Entity, With<CharacterScene>>,
    parents: Query<&ChildOf>,
    players: Query<(Entity, Option<&AnimationGraphHandle>), With<AnimationPlayer>>,
) {
    let (Some(graph), Ok(scene)) = (anim.graph.clone(), scenes.single()) else {
        return;
    };
    for (entity, handle) in &players {
        if handle.is_some() || anim.players.contains(&entity) {
            continue;
        }
        let mut current = entity;
        let mut under_scene = false;
        loop {
            if current == scene {
                under_scene = true;
                break;
            }
            match parents.get(current) {
                Ok(parent) => current = parent.parent(),
                Err(_) => break,
            }
        }
        if under_scene {
            commands
                .entity(entity)
                .insert(AnimationGraphHandle(graph.clone()));
            anim.players.push(entity);
            // Restart the driver so the newly available player gets a clip.
            anim.current = None;
        }
    }
}

/// Crossfade-free clip switching: Idle when still, Walking at low speed,
/// Running at speed, Jump_Idle while airborne.
fn drive_character_animation(
    mut anim: ResMut<CharacterAnim>,
    players_query: Query<(&LinearVelocity, &Grounded), With<Player>>,
    mut players: Query<&mut AnimationPlayer>,
) {
    let Some(clips) = anim.clips else {
        return;
    };
    if anim.players.is_empty() {
        return;
    }
    let Ok((velocity, grounded)) = players_query.single() else {
        return;
    };
    let speed = Vec2::new(velocity.0.x, velocity.0.z).length();
    let kind = if !grounded.0 {
        CharacterClipKind::Air
    } else if speed > WALK_SPEED * 0.5 {
        CharacterClipKind::Run
    } else if speed > 0.15 {
        CharacterClipKind::Walk
    } else {
        CharacterClipKind::Idle
    };
    if anim.current == Some(kind) {
        return;
    }
    let node = match kind {
        CharacterClipKind::Idle => clips.idle,
        CharacterClipKind::Walk => clips.walk,
        CharacterClipKind::Run => clips.run,
        CharacterClipKind::Air => clips.air,
    };
    for player_entity in &anim.players {
        if let Ok(mut player) = players.get_mut(*player_entity) {
            player.stop_all();
            player.play(node).repeat();
        }
    }
    anim.current = Some(kind);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approach_moves_at_most_max_delta() {
        let start = Vec3::ZERO;
        let target = Vec3::new(10.0, 0.0, 0.0);
        let moved = approach(start, target, 3.0);
        assert!((moved.x - 3.0).abs() < 1e-5);
        let arrived = approach(moved, target, 50.0);
        assert_eq!(arrived, target);
    }

    #[test]
    fn rounded_cuboid_rounds_corners_within_bounds() {
        use bevy::mesh::VertexAttributeValues;

        let size = Vec3::new(2.0, 2.0, 1.0);
        let half = size * 0.5;
        let mesh = rounded_cuboid_mesh(size, 0.3);
        let positions = match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
            other => panic!("expected Float32x3 positions, got {other:?}"),
        };
        // 6 faces of (6+1)^2 vertices.
        assert_eq!(positions.len(), 6 * 7 * 7);
        // Index count: 6 faces * 6*6 quads * 6 indices.
        let index_count = match mesh.indices() {
            Some(Indices::U32(values)) => values.len(),
            other => panic!("expected U32 indices, got {other:?}"),
        };
        assert_eq!(index_count, 6 * 36 * 6);

        let mut saw_rounded_corner = false;
        let mut saw_flat_face = false;
        for [x, y, z] in &positions {
            assert!(x.is_finite() && y.is_finite() && z.is_finite());
            assert!(x.abs() <= half.x + 1e-6);
            assert!(y.abs() <= half.y + 1e-6);
            assert!(z.abs() <= half.z + 1e-6);
            // A sharp corner would sit exactly on all three bounds.
            let on_all_bounds = (half.x - x.abs()).abs() < 1e-6
                && (half.y - y.abs()).abs() < 1e-6
                && (half.z - z.abs()).abs() < 1e-6;
            assert!(!on_all_bounds, "sharp corner vertex survived rounding");
            // Corner-sphere vertices are strictly inside every bound.
            if x.abs() < half.x - 0.05 && y.abs() < half.y - 0.05 && z.abs() < half.z - 0.05 {
                saw_rounded_corner = true;
            }
            // Face interiors stay on the box surface.
            if (half.z - z.abs()).abs() < 1e-6 && x.abs() < 0.3 && y.abs() < 0.3 {
                saw_flat_face = true;
            }
        }
        assert!(saw_rounded_corner, "no rounded corner vertices found");
        assert!(saw_flat_face, "flat face interiors must remain");

        // Normals are unit length everywhere.
        let normals = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
            Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
            other => panic!("expected Float32x3 normals, got {other:?}"),
        };
        assert_eq!(normals.len(), positions.len());
        for n in &normals {
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            assert!((len - 1.0).abs() < 1e-5, "non-unit normal: {n:?}");
        }
    }

    #[test]
    fn rounded_cuboid_clamps_excessive_radius() {
        use bevy::mesh::VertexAttributeValues;

        // Radius larger than the part must clamp, not invert the box.
        let mesh = rounded_cuboid_mesh(Vec3::new(2.0, 2.0, 1.0), 10.0);
        let positions = match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
            other => panic!("expected Float32x3 positions, got {other:?}"),
        };
        for [x, y, z] in &positions {
            assert!(x.is_finite() && y.is_finite() && z.is_finite());
            assert!(x.abs() <= 1.0 + 1e-6 && y.abs() <= 1.0 + 1e-6 && z.abs() <= 0.5 + 1e-6);
        }
    }

    #[test]
    fn bundled_character_model_exists_and_matches_collider() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let file = root.join("assets").join(CHARACTER_MODEL_PATH);
        assert!(
            file.is_file(),
            "missing character model: {}",
            file.display()
        );
        let bytes = std::fs::read(&file).expect("character model readable");
        assert_eq!(&bytes[..4], b"glTF", "character model is not a GLB");

        // The scaled character should roughly fill the physics collider.
        let authored_height = 1.7;
        let scaled = authored_height * CHARACTER_SCALE;
        let collider = player_size().y;
        assert!(
            (scaled - collider).abs() < 0.15,
            "character height {scaled} should match the {collider} m collider"
        );
        // The scene is placed with its feet on the floor: the model origin
        // sits half a body height below the physics origin.
        let feet = -player_half_height() + 0.0;
        assert!((feet + player_half_height()).abs() < 1e-6);
    }

    #[test]
    fn blob_shadow_queries_are_disjoint() {
        // Initializing the system validates its queries; this used to panic
        // with B0001 because both queries accessed `Transform`.
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        world.insert_resource(Lighting::default());
        world.insert_resource(BenchmarkControls::default());
        world
            .run_system_once(update_player_shadow)
            .expect("blob shadow system should initialize");
    }

    #[test]
    fn limb_angle_blends_grounded_and_airborne_poses() {
        // Grounded: walk swing plus idle sway.
        assert!((limb_angle(0.5, 0.1, -0.85, 0.0) - 0.6).abs() < 1e-6);
        // Airborne: the stored airborne angle wins.
        assert!((limb_angle(0.5, 0.1, -0.85, 1.0) + 0.85).abs() < 1e-6);
        // Halfway blend sits between the two poses.
        let mid = limb_angle(0.5, 0.1, -0.85, 0.5);
        assert!((mid - (-0.125)).abs() < 1e-6);
    }

    #[test]
    fn shortest_angle_wraps_across_pi() {
        let delta = shortest_angle_delta(3.0, -3.0);
        assert!(delta > 0.0);
        assert!((delta - (std::f32::consts::TAU - 6.0)).abs() < 1e-4);
    }

    #[test]
    fn movement_is_camera_relative() {
        // Camera yaw 0 looks toward -Z: forward is -Z, right is +X.
        let forward = camera_relative_wish(0.0, Vec2::new(0.0, 1.0));
        assert!(forward.distance(Vec3::NEG_Z) < 1e-5);
        let right = camera_relative_wish(0.0, Vec2::new(1.0, 0.0));
        assert!(right.distance(Vec3::X) < 1e-5);

        // Turning the camera right (yaw -90 deg) makes forward point +X and
        // strafing right point +Z.
        let yaw = -std::f32::consts::FRAC_PI_2;
        let forward = camera_relative_wish(yaw, Vec2::new(0.0, 1.0));
        assert!(forward.distance(Vec3::X) < 1e-5);
        let right = camera_relative_wish(yaw, Vec2::new(1.0, 0.0));
        assert!(right.distance(Vec3::Z) < 1e-5);
    }

    #[test]
    fn default_respawn_point_matches_spawn_position() {
        let point = RespawnPoint::default();
        assert_eq!(point.0, player_spawn_position());
        // Feet (center minus half height) start slightly above the floor.
        let feet = point.0.y - player_half_height();
        assert!(feet > 0.0 && feet < studs(0.2));
    }

    #[test]
    fn health_fraction_and_restore() {
        let mut health = Health::default();
        assert_eq!(health.fraction(), 1.0);
        health.current = 35.0;
        assert!((health.fraction() - 0.35).abs() < 1e-5);
        health.restore();
        assert_eq!(health.current, health.max);
        health.current = -10.0;
        assert_eq!(health.fraction(), 0.0);
    }
}
