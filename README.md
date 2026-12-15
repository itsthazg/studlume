# Blocky Template

A Roblox Studio–style template experience written from scratch in Rust with
[Bevy 0.20.1](https://bevyengine.org/) (3D + UI) and
[Avian 3D 0.8.0](https://github.com/Jondolf/avian) physics, targeting Android
(and desktop for development).

Everything in the world is procedural: meshes are built from primitives,
materials are solid colors or runtime-generated grid textures and skybox
cubemaps, and the UI uses Bevy's built-in font. No Mojang/asset files are
bundled or downloaded.

## Features

- **R6 blocky character** built from six boxed parts with a procedural walk
  swing, Avian dynamic body with locked rotation, velocity-based controller.
- **Roblox units**: 1 stud = 0.28 m, `WalkSpeed = 16 studs/s` (4.48 m/s),
  gravity `196.2 studs/s²` (54.936 m/s²), `JumpHeight = 7.2 studs` (2.016 m).
- **Third-person orbit camera**: FOV 70°, drag to look, wheel/pinch to zoom,
  5–48 stud range with smooth follow and snap-on-teleport.
- **Lighting**: directional sun with shadows + night moon light, procedural
  dynamic skybox with sun/moon/stars, distance fog, HDR bloom, day/night cycle
  and Low/Medium/High quality presets.
- **Roblox-style UI**: top bar (menu button, world title, clock), chat box,
  player list, health bar, 4-slot hotbar, touch joystick/jump overlay, and a
  pause menu with Resume / Reset Character / Leave, world picker and lighting
  controls.
- **Three templates** loaded at runtime from the pause menu:
  - **Baseplate** — 512 × 20 × 512 stud gray baseplate.
  - **Flat Terrain** — green 512 × 4 × 512 stud field with deterministic
    blocky trees and rocks around a clear spawn area.
  - **Obby** — floating obstacle course with two checkpoints, finish pad,
    flags, chat progress, kill plane and checkpoint respawning.

## Controls

| Action | Touch (Android) | Keyboard / mouse (desktop) |
| --- | --- | --- |
| Move | Left virtual joystick (dynamic, left 45%) | `WASD` / arrow keys |
| Jump | `JUMP` button (bottom-right) | `Space` |
| Look | Drag on the right side | Hold right mouse button + drag |
| Zoom | Two-finger pinch on the right side | Mouse wheel |
| Hotbar | Tap a slot | `1`–`4` (top row or numpad) |
| Pause menu | Top-left menu button | `Esc` |
| Switch world | Pause menu → **WORLDS** | Pause menu → **WORLDS** |

In the Obby, falling below the course respawns you at the last checkpoint
reached. Flags turn from amber to green when their checkpoint is reached.

## Project layout

```
src/
  lib.rs            App state, GameSet ordering, plugin wiring, #[bevy_main]
  main.rs           Desktop binary entry (calls blocky_template::main)
  constants.rs      Stud-to-meter conversion and Roblox defaults
  player/           R6 avatar, Avian body, movement, animation, health, respawn
  camera/           Third-person orbit camera and SnapCamera
  input/            Unified PlayerInput; keyboard/mouse + touch gesture modules
  lighting/         Lighting resource, sun/moon, procedural sky, fog, bloom,
                    quality presets and day/night cycle
  templates/        Template registry, shared procedural assets and loading;
                    baseplate.rs, flat_terrain.rs, obby.rs
  ui/               HUD (top bar, chat, player list, health, hotbar), pause
                    menu, touch overlay and button styling/observers
android/            Gradle project that packages libblocky_template.so
.github/workflows/  CI jobs for checks and the Android APK release build
docs/DECISIONS.md   Engineering decisions for each phase
```

System ordering in `Update` follows `GameSet`:
`Input → Camera → Movement → Lighting → Ui`.

## Building and testing

Requires Rust 1.97.1+ (edition 2024; developed with rustc/cargo 1.100.1).

```sh
cargo check -j2
cargo fmt --check
cargo clippy -j2 --all-targets -- -D warnings
cargo test -j2
cargo run --release
```

On a headless device (no display) use `cargo check` / `cargo test` for
verification.

## Android

The Android app (`dev.itsthazg.blockytemplate`, minSdk 31, targetSdk 33) loads
`libblocky_template.so` from a `GameActivity` subclass in
`android/app/src/main/java/dev/itsthazg/blockytemplate/MainActivity.java`. The
crate builds as `["lib", "cdylib"]` and `src/lib.rs` exposes
`#[bevy_main] pub fn main()`, which generates the `android_main` entry point
that `android-activity` (via Bevy's `android-game-activity` feature) calls.
Startup uses `WinitSettings::mobile()` on Android. Dependencies use
`rustls`/wgpu from Bevy, so OpenSSL is not needed.

The manifest declares no permissions. The game runs fully offline, collects no
personal data, and has no accounts, ads, or purchases; treat that as the
current scope of this build rather than a legal certification.

Releases are built by GitHub Actions (`.github/workflows/android.yml`), which
runs format/clippy/tests, builds the release `cdylib` for `arm64-v8a` with
`cargo-ndk`, packages it with Gradle 8.6 / AGP 8.4.0 and
`androidx.games:games-activity:4.4.0`, and uploads the APK as a workflow
artifact. Pushing a `v*` tag also creates a GitHub Release with the APK
attached. To sign release builds with a real key instead of the debug key, add
the `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`,
`ANDROID_KEY_ALIAS`, and `ANDROID_KEY_PASSWORD` repository secrets.

Building locally needs a JDK 17, the Android SDK (platform 34, build-tools
34.0.0) and NDK 27.2.12479018:

```sh
cargo install cargo-ndk
ANDROID_NDK_HOME="$ANDROID_SDK_ROOT/ndk/27.2.12479018" \
  cargo ndk -t arm64-v8a -P 31 -o android/app/src/main/jniLibs build --release --lib
cd android && ./gradlew assembleRelease
```

The Termux host used for development has no NDK `libc++_static` archive, so
`cargo test` cannot link there; the same code links and tests pass in CI. The
APK is arm64-v8a only and needs Android 12 (API 31) or newer.
