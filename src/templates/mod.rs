//! World templates: a small registry of selectable worlds, their shared
//! procedural assets, and the systems that switch between them.
//!
//! Available templates:
//! - **Baseplate** ([`baseplate`]): the classic 512 x 20 x 512 stud gray base;
//! - **Flat Terrain** ([`flat_terrain`]): a 512 x 4 x 512 grassy field with
//!   deterministic cube trees and rocks;
//! - **Obby** ([`obby`]): a floating obstacle course with checkpoints, flags,
//!   respawning and a finish pad.
//!
//! The pause menu lists [`TemplateRegistry`] definitions and sends
//! [`LoadTemplate`] messages. Loading a template despawns every
//! [`TemplateEntity`], spawns the new world, resets the respawn point/progress,
//! teleports the player and snaps the orbit camera.

pub mod baseplate;
pub mod flat_terrain;
pub mod obby;

pub use baseplate::Baseplate;
pub use flat_terrain::*;
pub use obby::*;

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    math::Affine2,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use crate::{
    AppState, GameSet,
    camera::SnapCamera,
    constants::*,
    player::{Player, RespawnPlayer, RespawnPoint},
    ui::ChatLog,
};

/// Marker for every top-level entity owned by the currently loaded template.
/// Despawning these roots recursively removes their visual children (flags,
/// canopies, ...).
#[derive(Component, Debug)]
pub struct TemplateEntity;

/// Identifies one of the built-in worlds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TemplateId {
    #[default]
    Baseplate,
    FlatTerrain,
    Obby,
}

impl TemplateId {
    pub const ALL: [TemplateId; 3] = [
        TemplateId::Baseplate,
        TemplateId::FlatTerrain,
        TemplateId::Obby,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            TemplateId::Baseplate => "Baseplate",
            TemplateId::FlatTerrain => "Flat Terrain",
            TemplateId::Obby => "Obby",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            TemplateId::Baseplate => "Classic 512 x 512 gray baseplate.",
            TemplateId::FlatTerrain => "Grassy field with cube trees and rocks.",
            TemplateId::Obby => "Jump across floating pads and reach the finish.",
        }
    }
}

/// Menu-facing metadata for a template. The registry is the single source of
/// truth for template order, labels, descriptions and spawn positions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemplateDefinition {
    pub id: TemplateId,
    pub name: &'static str,
    pub description: &'static str,
    /// Player body center at spawn (feet slightly above the spawn surface).
    pub spawn: Vec3,
}

/// Ordered list of loadable templates. Populated with every built-in world.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct TemplateRegistry {
    definitions: Vec<TemplateDefinition>,
}

impl Default for TemplateRegistry {
    fn default() -> Self {
        let spawn = stand_on_surface(Vec3::ZERO);
        Self {
            definitions: TemplateId::ALL
                .iter()
                .map(|&id| TemplateDefinition {
                    id,
                    name: id.name(),
                    description: id.description(),
                    spawn,
                })
                .collect(),
        }
    }
}

impl TemplateRegistry {
    pub fn definitions(&self) -> &[TemplateDefinition] {
        &self.definitions
    }

    pub fn get(&self, id: TemplateId) -> &TemplateDefinition {
        self.definitions
            .iter()
            .find(|definition| definition.id == id)
            .unwrap_or(&self.definitions[0])
    }

    pub fn name(&self, id: TemplateId) -> &'static str {
        self.get(id).name
    }
}

/// The template currently loaded in the world.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CurrentTemplate(pub TemplateId);

/// Request to replace the current world with another template.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadTemplate(pub TemplateId);

/// World height (meters) below which the player is considered to have fallen
/// out of the world and is respawned at [`crate::player::RespawnPoint`].
pub const KILL_PLANE_Y: f32 = -8.0;

/// Position of the player's body center when standing on `surface_center`
/// with the feet one tenth of a stud above it.
pub fn stand_on_surface(surface_center: Vec3) -> Vec3 {
    surface_center + Vec3::Y * (player_half_height() + studs(0.12))
}

/// Studs per grid square on the procedural floor texture.
pub const GRID_TILE_STUDS: f32 = 8.0;

/// Painted grass textures (FreeStylized royalty-free PBR set, downscaled
/// to 512 px) used by the Flat Terrain floor instead of the tinted grid.
pub const GRASS_COLOR_PATH: &str = "textures/grass_color.png";
/// OpenGL-convention normal map matching [`GRASS_COLOR_PATH`].
pub const GRASS_NORMAL_PATH: &str = "textures/grass_normal.png";

/// Checker prototype texture (8x8 dark-gray checks with tile seams,
/// downscaled to 512 px) used for the Baseplate floor.
pub const BASEPLATE_TEXTURE_PATH: &str = "textures/baseplate.png";

/// Downloaded stylized prop scenes (FreeStylized royalty-free FBX packs
/// converted to glTF with 512 px textures) scattered over Flat Terrain.
pub const BARREL_MODEL_PATH: &str = "models/barrel/barrel.gltf";
/// Stone bench prop scene; see [`BARREL_MODEL_PATH`].
pub const BENCH_MODEL_PATH: &str = "models/bench/bench.gltf";
const TREE_TRUNK_COLOR: Color = Color::srgb(0.42, 0.28, 0.16);
const TREE_LEAVES_DARK_COLOR: Color = Color::srgb(0.16, 0.45, 0.20);
const TREE_LEAVES_LIGHT_COLOR: Color = Color::srgb(0.24, 0.58, 0.25);
const ROCK_COLOR: Color = Color::srgb(0.46, 0.47, 0.50);
const FLAG_POLE_COLOR: Color = Color::srgb(0.78, 0.80, 0.84);

/// Build the shared, tileable grid texture used by template floors.
///
/// The texture is a light neutral gray so materials can tint it with
/// `base_color`. Darker lines mark each tile boundary.
pub fn build_grid_texture(images: &mut Assets<Image>) -> Handle<Image> {
    const SIZE: u32 = 64;
    let mut data = vec![255_u8; (SIZE * SIZE * 4) as usize];

    for y in 0..SIZE {
        for x in 0..SIZE {
            let value = if x < 2 || y < 2 {
                196
            } else if x == 2 || y == 2 {
                232
            } else {
                255
            };
            let offset = ((y * SIZE + x) * 4) as usize;
            data[offset] = value;
            data[offset + 1] = value;
            data[offset + 2] = value;
            data[offset + 3] = 255;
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
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    images.add(image)
}

/// Create a tiling grid material tinted with `color`.
pub fn grid_material(
    materials: &mut Assets<StandardMaterial>,
    grid_texture: Handle<Image>,
    size_studs: Vec3,
    color: Color,
) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: color,
        base_color_texture: Some(grid_texture),
        uv_transform: Affine2::from_scale(Vec2::new(
            size_studs.x / GRID_TILE_STUDS,
            size_studs.z / GRID_TILE_STUDS,
        )),
        perceptual_roughness: 0.95,
        metallic: 0.0,
        reflectance: 0.0,
        ..default()
    })
}

/// Create the Flat Terrain floor material from the painted grass PBR
/// maps, tiled at the same rate as the procedural grid floors.
pub fn grass_material(
    materials: &mut Assets<StandardMaterial>,
    grass_color: Handle<Image>,
    grass_normal: Handle<Image>,
    size_studs: Vec3,
) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(grass_color),
        normal_map_texture: Some(grass_normal),
        uv_transform: Affine2::from_scale(Vec2::new(
            size_studs.x / GRID_TILE_STUDS,
            size_studs.z / GRID_TILE_STUDS,
        )),
        perceptual_roughness: 0.95,
        metallic: 0.0,
        reflectance: 0.0,
        ..default()
    })
}

fn plastic_material(color: Color, roughness: f32) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        perceptual_roughness: roughness,
        metallic: 0.0,
        reflectance: 0.0,
        ..default()
    }
}

/// Shared procedural meshes, materials and grid texture used by all templates.
///
/// Built once from the asset resources (`FromWorld`) so switching templates
/// reuses the same assets and allocates no new GPU resources. Checkpoint flag
/// materials are part of the asset set because reaching a checkpoint recolors
/// them in place; loading the obby resets them to the unreached color.
#[derive(Resource, Debug)]
pub struct TemplateAssets {
    baseplate_mesh: Handle<Mesh>,
    baseplate_material: Handle<StandardMaterial>,
    flat_terrain_mesh: Handle<Mesh>,
    flat_terrain_material: Handle<StandardMaterial>,
    tree_trunk_mesh: Handle<Mesh>,
    tree_canopy_lower_mesh: Handle<Mesh>,
    tree_canopy_upper_mesh: Handle<Mesh>,
    tree_canopy_top_mesh: Handle<Mesh>,
    tree_trunk_material: Handle<StandardMaterial>,
    tree_leaves_dark_material: Handle<StandardMaterial>,
    tree_leaves_light_material: Handle<StandardMaterial>,
    rock_mesh: Handle<Mesh>,
    rock_material: Handle<StandardMaterial>,
    flag_pole_mesh: Handle<Mesh>,
    flag_banner_mesh: Handle<Mesh>,
    flag_pole_material: Handle<StandardMaterial>,
    checkpoint_flag_materials: Vec<Handle<StandardMaterial>>,
    obby_pad_meshes: Vec<Handle<Mesh>>,
    obby_pad_materials: Vec<Handle<StandardMaterial>>,
    barrel_scene: Handle<bevy::world_serialization::WorldAsset>,
    bench_scene: Handle<bevy::world_serialization::WorldAsset>,
}

impl FromWorld for TemplateAssets {
    fn from_world(world: &mut World) -> Self {
        let (grass_color, grass_normal, baseplate_texture, barrel_scene, bench_scene) = {
            let asset_server = world.resource::<AssetServer>();
            (
                asset_server.load(GRASS_COLOR_PATH),
                asset_server.load(GRASS_NORMAL_PATH),
                asset_server.load(BASEPLATE_TEXTURE_PATH),
                asset_server
                    .load(bevy::gltf::GltfAssetLabel::Scene(0).from_asset(BARREL_MODEL_PATH)),
                asset_server
                    .load(bevy::gltf::GltfAssetLabel::Scene(0).from_asset(BENCH_MODEL_PATH)),
            )
        };

        let base_size = baseplate_size();
        let flat_size = studs3(
            FLAT_TERRAIN_WIDTH_STUDS,
            FLAT_TERRAIN_HEIGHT_STUDS,
            FLAT_TERRAIN_DEPTH_STUDS,
        );
        let (
            baseplate_mesh,
            flat_terrain_mesh,
            tree_trunk_mesh,
            tree_canopy_lower_mesh,
            tree_canopy_upper_mesh,
            tree_canopy_top_mesh,
            rock_mesh,
            flag_pole_mesh,
            flag_banner_mesh,
        ) = {
            let mut meshes = world.resource_mut::<Assets<Mesh>>();
            (
                meshes.add(Cuboid::new(base_size.x, base_size.y, base_size.z)),
                meshes.add(Cuboid::new(flat_size.x, flat_size.y, flat_size.z)),
                meshes.add(tapered_trunk_mesh(
                    TREE_TRUNK_SIZE.x * 0.5,
                    TREE_TRUNK_SIZE.x * 0.27,
                    TREE_TRUNK_SIZE.y,
                )),
                meshes.add(displaced_blob_mesh(TREE_CANOPY_LOWER_SIZE * 0.5, 11, 0.16)),
                meshes.add(displaced_blob_mesh(TREE_CANOPY_UPPER_SIZE * 0.5, 23, 0.16)),
                meshes.add(displaced_blob_mesh(TREE_CANOPY_TOP_SIZE * 0.5, 37, 0.18)),
                meshes.add(displaced_blob_mesh(ROCK_BASE_SIZE * 0.5, 7, 0.22)),
                meshes.add(Cylinder::new(FLAG_POLE_RADIUS, FLAG_POLE_HEIGHT)),
                meshes.add(Cuboid::new(
                    FLAG_BANNER_SIZE.x,
                    FLAG_BANNER_SIZE.y,
                    FLAG_BANNER_SIZE.z,
                )),
            )
        };

        let obby_pad_meshes = {
            let mut meshes = world.resource_mut::<Assets<Mesh>>();
            OBBY_PADS
                .iter()
                .map(|pad| {
                    let size = studs3(pad.width_studs, pad.thickness_studs, pad.depth_studs);
                    meshes.add(Cuboid::new(size.x, size.y, size.z))
                })
                .collect()
        };

        let (
            baseplate_material,
            flat_terrain_material,
            tree_trunk_material,
            tree_leaves_dark_material,
            tree_leaves_light_material,
            rock_material,
            flag_pole_material,
            checkpoint_flag_materials,
            obby_pad_materials,
        ) = {
            let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
            // Prototype checker texture as-is (white base): the painted
            // grays set the floor tone, repeated at the usual 8-stud tile.
            let baseplate_material = grid_material(
                &mut materials,
                baseplate_texture,
                Vec3::new(
                    BASEPLATE_WIDTH_STUDS,
                    BASEPLATE_HEIGHT_STUDS,
                    BASEPLATE_DEPTH_STUDS,
                ),
                Color::WHITE,
            );
            let flat_terrain_material = grass_material(
                &mut materials,
                grass_color,
                grass_normal,
                Vec3::new(
                    FLAT_TERRAIN_WIDTH_STUDS,
                    FLAT_TERRAIN_HEIGHT_STUDS,
                    FLAT_TERRAIN_DEPTH_STUDS,
                ),
            );
            let tree_trunk_material = materials.add(plastic_material(TREE_TRUNK_COLOR, 0.9));
            let tree_leaves_dark_material =
                materials.add(plastic_material(TREE_LEAVES_DARK_COLOR, 0.85));
            let tree_leaves_light_material =
                materials.add(plastic_material(TREE_LEAVES_LIGHT_COLOR, 0.85));
            let rock_material = materials.add(plastic_material(ROCK_COLOR, 0.95));
            let flag_pole_material = materials.add(plastic_material(FLAG_POLE_COLOR, 0.5));
            let checkpoint_flag_materials = OBBY_CHECKPOINTS
                .iter()
                .map(|_| materials.add(plastic_material(CHECKPOINT_UNREACHED_COLOR, 0.55)))
                .collect();
            let obby_pad_materials = OBBY_PADS
                .iter()
                .map(|pad| materials.add(plastic_material(pad.color, 0.62)))
                .collect();
            (
                baseplate_material,
                flat_terrain_material,
                tree_trunk_material,
                tree_leaves_dark_material,
                tree_leaves_light_material,
                rock_material,
                flag_pole_material,
                checkpoint_flag_materials,
                obby_pad_materials,
            )
        };

        Self {
            baseplate_mesh,
            baseplate_material,
            flat_terrain_mesh,
            flat_terrain_material,
            tree_trunk_mesh,
            tree_canopy_lower_mesh,
            tree_canopy_upper_mesh,
            tree_canopy_top_mesh,
            tree_trunk_material,
            tree_leaves_dark_material,
            tree_leaves_light_material,
            rock_mesh,
            rock_material,
            flag_pole_mesh,
            flag_banner_mesh,
            flag_pole_material,
            checkpoint_flag_materials,
            obby_pad_meshes,
            obby_pad_materials,
            barrel_scene,
            bench_scene,
        }
    }
}

pub struct TemplatePlugin;

impl Plugin for TemplatePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TemplateRegistry>()
            .init_resource::<CurrentTemplate>()
            .init_resource::<ObbyProgress>()
            .init_resource::<TemplateAssets>()
            .add_message::<LoadTemplate>()
            .add_systems(OnEnter(AppState::Loading), load_initial_template)
            .add_systems(Update, handle_load_template.in_set(GameSet::Input))
            .add_systems(
                Update,
                (check_kill_plane, obby::check_checkpoints)
                    .in_set(GameSet::Movement)
                    .after(crate::player::respawn_player)
                    .run_if(in_state(AppState::Playing)),
            );
    }
}

fn initial_progress(id: TemplateId) -> ObbyProgress {
    if id == TemplateId::Obby {
        ObbyProgress::new(OBBY_CHECKPOINTS.len())
    } else {
        ObbyProgress::default()
    }
}

fn spawn_template_world(
    commands: &mut Commands,
    assets: &TemplateAssets,
    materials: &mut Assets<StandardMaterial>,
    id: TemplateId,
) {
    match id {
        TemplateId::Baseplate => baseplate::spawn_baseplate(commands, assets),
        TemplateId::FlatTerrain => flat_terrain::spawn_flat_terrain(commands, assets),
        TemplateId::Obby => obby::spawn_obby(commands, assets, materials),
    }
}

/// Spawn the template selected by [`CurrentTemplate`] when loading begins.
fn load_initial_template(
    mut commands: Commands,
    current: Res<CurrentTemplate>,
    registry: Res<TemplateRegistry>,
    assets: Res<TemplateAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut respawn_point: ResMut<RespawnPoint>,
    mut progress: ResMut<ObbyProgress>,
) {
    let id = current.0;
    crate::log_milestone(&format!("WORLD spawn {id:?}"));
    spawn_template_world(&mut commands, &assets, &mut materials, id);
    respawn_point.0 = registry.get(id).spawn;
    *progress = initial_progress(id);
    crate::log_milestone(&format!("WORLD spawned {id:?}"));
}

/// Replace the active world when a [`LoadTemplate`] message arrives.
#[allow(clippy::too_many_arguments)]
fn handle_load_template(
    mut requests: MessageReader<LoadTemplate>,
    mut commands: Commands,
    registry: Res<TemplateRegistry>,
    assets: Res<TemplateAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut current: ResMut<CurrentTemplate>,
    mut respawn_point: ResMut<RespawnPoint>,
    mut progress: ResMut<ObbyProgress>,
    mut chat: ResMut<ChatLog>,
    mut respawn_requests: MessageWriter<RespawnPlayer>,
    mut snap_requests: MessageWriter<SnapCamera>,
    existing: Query<Entity, With<TemplateEntity>>,
) {
    let Some(id) = requests.read().last().map(|request| request.0) else {
        return;
    };

    for entity in &existing {
        commands.entity(entity).despawn();
    }
    spawn_template_world(&mut commands, &assets, &mut materials, id);

    let definition = registry.get(id);
    current.0 = id;
    respawn_point.0 = definition.spawn;
    *progress = initial_progress(id);
    respawn_requests.write(RespawnPlayer);
    snap_requests.write(SnapCamera);
    chat.push("System", format!("Loaded world: {}", definition.name));
}

/// Respawn the player when they fall below [`KILL_PLANE_Y`].
fn check_kill_plane(
    players: Query<&Transform, With<Player>>,
    mut respawn_requests: MessageWriter<RespawnPlayer>,
    mut chat: ResMut<ChatLog>,
) {
    if let Ok(transform) = players.single()
        && transform.translation.y < KILL_PLANE_Y
    {
        respawn_requests.write(RespawnPlayer);
        chat.push(
            "System",
            "You fell out of the world! Respawning at your checkpoint...",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::player_spawn_position;

    #[test]
    fn bundled_baseplate_texture_exists() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let file = root.join("assets").join(BASEPLATE_TEXTURE_PATH);
        assert!(
            file.is_file(),
            "missing bundled texture: {}",
            file.display()
        );
        let header = std::fs::read(&file).expect("texture readable");
        assert_eq!(
            &header[..8],
            b"\x89PNG\r\n\x1a\n",
            "baseplate texture is not a PNG"
        );
    }

    #[test]
    fn bundled_prop_models_exist() {
        // The downloaded glTF props must ship with their geometry buffers
        // and textures, or the decor spawns invisible.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for path in [
            BARREL_MODEL_PATH,
            BENCH_MODEL_PATH,
            "models/barrel/barrel.bin",
            "models/bench/bench.bin",
            "models/barrel/base_color.png",
            "models/bench/base_color.png",
        ] {
            let file = root.join("assets").join(path);
            assert!(
                file.is_file(),
                "missing bundled model asset: {}",
                file.display()
            );
        }
    }

    #[test]
    fn bundled_grass_textures_exist() {
        // Guards against committing the loader without the assets (the
        // Flat Terrain floor would render with a missing texture).
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for path in [GRASS_COLOR_PATH, GRASS_NORMAL_PATH] {
            let file = root.join("assets").join(path);
            assert!(
                file.is_file(),
                "missing bundled texture: {}",
                file.display()
            );
            let header = std::fs::read(&file).expect("texture readable");
            assert_eq!(&header[..8], b"\x89PNG\r\n\x1a\n", "{path} is not a PNG");
        }
    }

    #[test]
    fn registry_lists_every_template_once_in_order() {
        let registry = TemplateRegistry::default();
        let definitions = registry.definitions();
        assert_eq!(definitions.len(), TemplateId::ALL.len());
        for (definition, id) in definitions.iter().zip(TemplateId::ALL) {
            assert_eq!(definition.id, id);
            assert_eq!(definition.name, id.name());
            assert_eq!(definition.description, id.description());
            assert!(!definition.name.is_empty());
            assert!(!definition.description.is_empty());
            assert_eq!(registry.get(id), definition);
            assert_eq!(registry.name(id), definition.name);
        }
        for (i, a) in definitions.iter().enumerate() {
            for b in &definitions[i + 1..] {
                assert_ne!(a.name, b.name);
            }
        }
    }

    #[test]
    fn every_template_spawns_at_the_shared_spawn_point() {
        let registry = TemplateRegistry::default();
        let expected = player_spawn_position();
        for definition in registry.definitions() {
            assert_eq!(definition.spawn, expected);
            let feet = definition.spawn.y - player_half_height();
            assert!(feet > 0.0 && feet < studs(0.2));
        }
        assert_eq!(stand_on_surface(Vec3::ZERO), expected);
    }

    #[test]
    fn kill_plane_is_at_minus_eight_meters() {
        assert_eq!(KILL_PLANE_Y, -8.0);
    }

    #[test]
    fn initial_progress_only_activates_for_obby() {
        let obby = initial_progress(TemplateId::Obby);
        assert_eq!(obby.total(), OBBY_CHECKPOINTS.len());
        assert_eq!(obby.reached(), 0);
        assert_eq!(obby.next_index(), Some(0));
        assert!(!obby.is_finished());

        for id in [TemplateId::Baseplate, TemplateId::FlatTerrain] {
            let progress = initial_progress(id);
            assert_eq!(progress.total(), 0);
            assert_eq!(progress.next_index(), None);
            assert!(!progress.is_finished());
        }
    }
}
