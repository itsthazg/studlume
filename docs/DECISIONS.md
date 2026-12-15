# Decisions

Important engineering decisions for `blocky-template`.

## Engine and dependencies

- **Bevy 0.20.1 + Avian 3D 0.8.0** (latest on crates.io as of 2026-12-15).
  Bevy 0.20 requires edition 2024 / Rust 1.97.1; the Termux toolchain is
  rustc/cargo 1.100.1.
- Bevy is built with `default-features = false` and only `3d`, `ui`,
  `default_font`, `android-game-activity`. This keeps the Android binary
  smaller by leaving out 2D, audio, etc. `3d` and `ui` already pull in
  render, light, post-processing, picking and `ui_widgets`.
- Avian is built with `3d`, `parry-f32`, `parallel` (no default features).
- No game files (textures, models, fonts) are bundled. Every visual is a
  procedural mesh, solid material, or runtime-generated image; UI uses
  Bevy's built-in default font.

## Units

- Roblox design units are **studs**; the simulation runs in **meters**
  (1 stud = 0.28 m) so Bevy's lighting, physics and shadows use sane scales.
- `constants.rs` is the only place studs are converted.
  - `WalkSpeed = 16 studs/s` -> `4.48 m/s`
  - gravity `196.2 studs/s^2` -> `54.936 m/s^2`
  - `JumpHeight = 7.2 studs` -> `2.016 m`, launch speed `sqrt(2 g h)`
    (~14.88 m/s, ~53.15 studs/s).
- Baseplate is 512 x 20 x 512 studs (143.36 x 5.6 x 143.36 m) with its top
  surface at `y = 0`.

## Character

- Blocky R6 proportions: 4 studs wide, 5 studs tall, 1 stud deep, built
  from six boxed parts (head, torso, 2 arms, 2 legs) plus simple face
  details.
- The physics root is an Avian dynamic body with a cuboid collider sized to
  the full R6 box, locked rotations, zero friction and zero restitution.
  Movement uses velocity control (no forces), which gives crisp Roblox-like
  stops and starts.
- Ground detection is a downward `ShapeCaster` + `ShapeHits` probe with a
  small upward-velocity guard to avoid re-jumping while leaving the ground.
- The visual model is a child entity whose yaw smoothly turns toward
  horizontal velocity; the physics rotation itself stays locked.
- Limbs swing procedurally while walking on the ground.
- Health is stored on the player (`Health`) for the HUD and respawn logic.

## Android

- `crate-type = ["lib", "cdylib"]`; `src/lib.rs` exposes `#[bevy_main] pub fn
  main()`, and the desktop binary calls into it.
- Startup uses Bevy's `WinitSettings::mobile()` and turns MSAA off on
  Android by default; the lighting quality preset can override render
  settings.
- Rendering uses `rustls`/wgpu defaults from Bevy; no OpenSSL dependency.
