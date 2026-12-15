//! Shared world constants.
//!
//! This project uses *studs* as its design unit. The whole simulation runs in meters
//! (so the engine, physics library and renderer agree on scale), and this module is the one
//! place where studs are converted to meters.
//!
//! 1 stud = 0.28 m.

use bevy::prelude::Vec3;

/// Meters per stud.
pub const STUD_SIZE: f32 = 0.28;

/// Classic baseplate dimensions in studs: 512 x 20 x 512.
pub const BASEPLATE_WIDTH_STUDS: f32 = 512.0;
pub const BASEPLATE_HEIGHT_STUDS: f32 = 20.0;
pub const BASEPLATE_DEPTH_STUDS: f32 = 512.0;

/// Default character movement speed: 16 studs per second.
pub const WALK_SPEED_STUDS_PER_SEC: f32 = 16.0;
/// Default gravity: 196.2 studs per second squared.
pub const GRAVITY_STUDS_PER_SEC2: f32 = 196.2;
/// Default jump height: 7.2 studs.
pub const JUMP_HEIGHT_STUDS: f32 = 7.2;

/// Movement speed in meters per second (4.48 m/s).
pub const WALK_SPEED: f32 = WALK_SPEED_STUDS_PER_SEC * STUD_SIZE;
/// Gravity magnitude in meters per second squared (54.936 m/s^2).
pub const GRAVITY: f32 = GRAVITY_STUDS_PER_SEC2 * STUD_SIZE;
/// Jump height in meters (2.016 m).
pub const JUMP_HEIGHT: f32 = JUMP_HEIGHT_STUDS * STUD_SIZE;

/// Classic R6 body proportions, in studs.
///
/// The full character is 4 studs wide, 5 studs tall and 1 stud deep.
pub const R6_WIDTH_STUDS: f32 = 4.0;
pub const R6_HEIGHT_STUDS: f32 = 5.0;
pub const R6_DEPTH_STUDS: f32 = 1.0;

/// Convert a length in studs to meters.
pub const fn studs(value: f32) -> f32 {
    value * STUD_SIZE
}

/// Convert studs to a 3D vector in meters.
pub const fn studs3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(studs(x), studs(y), studs(z))
}

/// Full baseplate size in meters (143.36 x 5.6 x 143.36 m).
pub const fn baseplate_size() -> Vec3 {
    studs3(
        BASEPLATE_WIDTH_STUDS,
        BASEPLATE_HEIGHT_STUDS,
        BASEPLATE_DEPTH_STUDS,
    )
}

/// Full R6 collision box size in meters (1.12 x 1.4 x 0.28 m).
pub const fn player_size() -> Vec3 {
    studs3(R6_WIDTH_STUDS, R6_HEIGHT_STUDS, R6_DEPTH_STUDS)
}

/// Half of the character height in meters; a grounded player's origin sits at
/// `surface_y + player_half_height()`.
pub const fn player_half_height() -> f32 {
    studs(R6_HEIGHT_STUDS) * 0.5
}

/// Launch speed needed to reach [`JUMP_HEIGHT`] against [`GRAVITY`]:
/// `v = sqrt(2 * g * h)`.
pub fn jump_speed() -> f32 {
    (2.0 * GRAVITY * JUMP_HEIGHT).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stud_conversion_is_exact() {
        assert!((studs(1.0) - 0.28).abs() < f32::EPSILON);
        assert!((WALK_SPEED - 4.48).abs() < 1e-5);
        assert!((WALK_SPEED_STUDS_PER_SEC - 16.0).abs() < f32::EPSILON);
    }

    #[test]
    fn gravity_and_jump_match_template_defaults() {
        assert!((GRAVITY - 54.936).abs() < 1e-4);
        assert!((GRAVITY_STUDS_PER_SEC2 - 196.2).abs() < 1e-5);
        assert!((JUMP_HEIGHT - 2.016).abs() < 1e-5);
        // v^2 / (2g) must recover the requested jump height.
        let derived_height = jump_speed().powi(2) / (2.0 * GRAVITY);
        assert!((derived_height - JUMP_HEIGHT).abs() < 1e-4);
    }

    #[test]
    fn baseplate_and_r6_sizes_match_design() {
        let base = baseplate_size();
        assert!((base.x - 143.36).abs() < 1e-4);
        assert!((base.y - 5.6).abs() < 1e-4);
        assert!((base.z - 143.36).abs() < 1e-4);
        assert!((base.x / STUD_SIZE - 512.0).abs() < 1e-3);
        assert!((base.y / STUD_SIZE - 20.0).abs() < 1e-3);
        assert!((base.z / STUD_SIZE - 512.0).abs() < 1e-3);

        let player = player_size();
        assert!((player.x - 1.12).abs() < 1e-5);
        assert!((player.y - 1.4).abs() < 1e-5);
        assert!((player.z - 0.28).abs() < 1e-5);
    }
}
