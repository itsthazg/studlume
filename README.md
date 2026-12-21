# StudLume

A sandbox template experience written from scratch in Rust with
a 3D engine and a physics library (exact crates and versions are declared in Cargo.toml), targeting Android
(and desktop for development).

Meshes are built from primitives; materials are solid colors or
runtime-generated grid textures, the sky uses painted cubemaps
(FreeStylized royalty-free skyboxes, with a procedural sky as fallback),
the Flat Terrain floor uses a painted grass texture, and the UI uses the
bundled Baloo 2 font (all five weights). No game files are bundled or
downloaded; the bundled assets are the boot artwork, Baloo 2 fonts,
painted skyboxes and the grass texture.

## Features

- **R6 cube character** built from six boxed parts with a procedural walk
  swing, physics dynamic body with locked rotation, velocity-based controller.
- **Template units**: 1 stud = 0.28 m, `WalkSpeed = 16 studs/s` (4.48 m/s),
  gravity `196.2 studs/s²` (54.936 m/s²), `JumpHeight = 7.2 studs` (2.016 m).
- **Third-person orbit camera**: FOV 70°, drag to look, wheel/pinch to zoom,
  5–48 stud range with smooth follow and snap-on-teleport.
- **Lighting**: warm directional sun with cascaded shadows + cool night
  moon light, procedural dynamic skybox with sun/moon/stars, drifting cumulus and
  cirrus clouds, exponential-squared distance fog, player-following volumetric
  fog with shadowed light shafts, HDR bloom, ACES tone mapping
  with exposure, vignette, FXAA/SSAO by quality preset, a blob shadow under
  the player, drifting ambient particles, day/night cycle and
  Low/Medium/High presets.
- **Game UI**: floating menu/title, player-count and clock pills, a compact
  chat, a bottom dock with health and a 4-slot hotbar, a touch
  joystick/jump overlay, and a tabbed pause menu (Play / Worlds / Settings)
  with Resume / Reset Character / Leave, a world picker and lighting
  controls.
- **Three templates** loaded at runtime from the pause menu:
  - **Baseplate** — 512 × 20 × 512 stud gray baseplate.
  - **Flat Terrain** — green 512 × 4 × 512 stud field with deterministic
    cube trees and rocks around a clear spawn area.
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
  lib.rs            App state, GameSet ordering, plugin wiring, engine entry macro
  main.rs           Desktop binary entry (calls studlume::main)
  constants.rs      Stud-to-meter conversion and template defaults
  player/           R6 avatar, physics body, movement, animation, health, respawn
  camera/           Third-person orbit camera and SnapCamera
  input/            Unified PlayerInput; keyboard/mouse + touch gesture modules
  loading/          Boot splash, loading screen and main menu flow
  lighting/         Lighting resource, sun/moon, procedural sky, fog, bloom,
                    quality presets and day/night cycle
  templates/        Template registry, shared procedural assets and loading;
                    baseplate.rs, flat_terrain.rs, obby.rs
  ui/               HUD (top bar, chat, player list, health, hotbar), pause
                    menu, touch overlay and button styling/observers
android/            Gradle project that packages libstudlume.so
.github/workflows/  CI jobs for checks and the Android APK release build
docs/DECISIONS.md   Engineering decisions for each phase
```

System ordering in `Update` follows `GameSet`:
`Input → Camera → Movement → Lighting → Ui`.

## Boot splash and loading

The app starts `Boot -> Loading -> Playing`: opening it goes straight
through the boot splash and loading screen into the 3D world, with no
button presses. Boot plus loading takes about two seconds in total, then
the screens fade out gradually into gameplay. Both screens show only the
full-screen `assets/studlume/boot_logo.png` artwork (the 540x1200 variant
is only used when `BootConfig.use_full_logo` is disabled): it covers
portrait screens and fits the logo region to landscape ones, with no
loading bar, text, particles or overlay. The boot splash can still be
skipped with a tap after the first fraction of a second. Behind the
artwork the loading screen waits for the async logo load and a short
minimum display time, with a timeout so a failed asset never hangs
startup. Timings live in `BootConfig` (`src/loading/mod.rs`).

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

The Android app (`dev.itsthazg.studlume`, minSdk 28, targetSdk 36,
landscape-only via `sensorLandscape`) loads
`libstudlume.so` from a `GameActivity` subclass in
`android/app/src/main/java/dev/itsthazg/studlume/MainActivity.java`. The
launcher activity (`LauncherActivity.java`) records each launch attempt and
auto-forwards into the native boot splash and loading screens; if the native
side keeps dying, it stops forwarding after two attempts and shows the
recorded Java/native crash logs on screen instead of vanishing. The game
activity needs API 31 or newer at runtime. The
crate builds as `["lib", "cdylib"]` and `src/lib.rs` exposes
the engine entry macro on `pub fn main()`, which generates the `android_main` entry point
that the activity glue (via the engine's `android-game-activity` feature) calls.
Startup uses `WinitSettings::mobile()` on Android.
The engine pulls in `rustls`/wgpu, so no system TLS library is needed.

The manifest declares no permissions. The game runs fully offline, collects no
personal data, and has no accounts, ads, or purchases; treat that as the
current scope of this build rather than a legal certification.

Releases are built by GitHub Actions (`.github/workflows/android.yml`), which
runs format/clippy/tests, builds the release `cdylib` for `arm64-v8a` with
`cargo-ndk`, packages it with Gradle 8.13 / AGP 8.13.2, and uploads the APK as a workflow
artifact. Tag pushes and pushes to `main` publish or update the GitHub
Release with the APK attached as
`StudLume-<versionName>-arm64-v8a.apk`. The installed
version is shown at the top of the entry screen and written to
`rust-crash.log` as `LAUNCHER ...` and `START ... build=<versionCode>`, so a
log can be matched to the exact APK that produced it. To sign release builds
with a real key instead of the debug key, add
the `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`,
`ANDROID_KEY_ALIAS`, and `ANDROID_KEY_PASSWORD` repository secrets.

Building locally needs a JDK 17, the Android SDK (platform 36, build-tools
36.0.0) and NDK 27.2.12479018:

```sh
cargo install cargo-ndk
ANDROID_NDK_HOME="$ANDROID_SDK_ROOT/ndk/27.2.12479018" \
  cargo ndk -t arm64-v8a -P 28 -o android/app/src/main/jniLibs build --release --lib
cd android && ./gradlew assembleRelease
```

The Termux host used for development has no NDK `libc++_static` archive, so
`cargo test` cannot link there; the same code links and tests pass in CI. The
APK is arm64-v8a only; the entry screen opens on Android 9 (API 28) or newer,
and the game activity itself needs API 31 or newer.
