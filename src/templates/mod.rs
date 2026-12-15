//! World templates. Phase 1 starts with the classic Baseplate.

use avian3d::prelude::*;
use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    math::Affine2,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use crate::constants::*;

/// Marker for every entity owned by the currently loaded template.
#[derive(Component, Debug)]
pub struct TemplateEntity;

/// Marker for the classic Baseplate.
#[derive(Component, Debug)]
pub struct Baseplate;

pub struct TemplatePlugin;

impl Plugin for TemplatePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_baseplate);
    }
}

/// Studs per grid square on the procedural floor texture.
pub const GRID_TILE_STUDS: f32 = 8.0;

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

fn spawn_baseplate(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let grid_texture = build_grid_texture(&mut images);
    let size = baseplate_size();
    let material = grid_material(
        &mut materials,
        grid_texture,
        Vec3::new(BASEPLATE_WIDTH_STUDS, BASEPLATE_HEIGHT_STUDS, BASEPLATE_DEPTH_STUDS),
        Color::srgb(0.42, 0.44, 0.48),
    );

    commands.spawn((
        Name::new("Baseplate"),
        Baseplate,
        TemplateEntity,
        Mesh3d(meshes.add(Cuboid::new(size.x, size.y, size.z))),
        MeshMaterial3d(material),
        // The top surface sits exactly at y = 0.
        Transform::from_xyz(0.0, -size.y * 0.5, 0.0),
        RigidBody::Static,
        Collider::cuboid(size.x, size.y, size.z),
    ));
}
