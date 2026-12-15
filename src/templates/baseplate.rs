//! Classic Baseplate template: a single 512 x 20 x 512 stud gray floor with
//! its top surface at `y = 0`.

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::constants::*;

use super::{TemplateAssets, TemplateEntity};

/// Marker for the classic Baseplate floor.
#[derive(Component, Debug)]
pub struct Baseplate;

pub(super) fn spawn_baseplate(commands: &mut Commands, assets: &TemplateAssets) {
    let size = baseplate_size();
    commands.spawn((
        Name::new("Baseplate"),
        Baseplate,
        TemplateEntity,
        Mesh3d(assets.baseplate_mesh.clone()),
        MeshMaterial3d(assets.baseplate_material.clone()),
        // The top surface sits exactly at y = 0.
        Transform::from_xyz(0.0, -size.y * 0.5, 0.0),
        RigidBody::Static,
        Collider::cuboid(size.x, size.y, size.z),
    ));
}
