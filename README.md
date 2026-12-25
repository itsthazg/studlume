# StudLume

A sandbox template game written in Rust with Bevy 0.20.1 and Avian3D 0.8.0,
targeting Android (API 31+) with desktop builds for development. Everything is
built from scratch; no other launcher's code or game files are used or
bundled.

Meshes are procedural or bundled free-license models; materials are solid
colors, runtime-generated grids or bundled free-license PBR textures. The
sky uses painted royalty-free cubemaps with a procedural sky fallback. The UI
uses the bundled Baloo 2 font (five weights). No Mojang or game files are
bundled or downloaded at runtime; bundled third-party assets are listed with
their sources and licenses in [`docs/ASSETS.md`](docs/ASSETS.md).

## Features

- **Characters**: the original R6 block avatar (corner-rounded box parts with
  procedural walk/idle/air poses) and a bundled CC0 KayKit animated rogue
  (`Idle`, `Walking_A`, `Running_A`, `Jump_Idle`) driven by an
  `AnimationGraph`.
- **Template units**: 1 stud = 0.28 m, `WalkSpeed = 16 studs/s` (4.48 m/s),
  gravity `196.2 studs/s²` (54.936 m/s²), `JumpHeight = 7.2 studs` (2.016 m).
- **Third-person orbit camera**: FOV 70°, drag to look, wheel/pinch to zoom,
  5–48 stud range with smooth follow and snap-on-teleport. Sensitivity and
  invert-Y are adjustable from the pause menu.
- **Lighting**: warm directional sun with cascaded shadows plus cool night
  moon light, procedural dynamic skybox with sun/moon/stars, drifting cumulus
  and cirrus clouds, exponential-squared distance fog, emissive ambient
  particles, a player blob shadow, ACES tone mapping (Reinhard/Linear/Off
  selectable) with exposure, and a day/night cycle.
  - **Desktop** presets add HDR, bloom, volumetric fog light shafts (8/16/28
    steps), Gaussian shadow filtering, vignette, FXAA and SSAO by preset.
  - **Android** renders an LDR sRGB target without an HDR pass: tone mapping
    and color grading run in the PBR shader, and bloom, SSAO, vignette, FXAA
    and volumetric fog are disabled at every preset. Shadows use the
    single-tap `Hardware2x2` filter at every preset; shadow maps are capped
    at 1024 px with 1/1/2 cascades over 30/40/56 m (Low/Medium/High).
- **Home page**: a Roblox-inspired Home between the splash/loading screens and
  gameplay (`Boot -> Loading -> Home -> Playing`; benchmark launches skip
  Home). It has an orange header with the splash wordmark, a plain offline
  status and avatar, a cream body with a left rail (`Trang chủ`
  / `Khám phá` / `Hồ sơ`), a full-bleed featured world hero with `Chơi ngay`
  and selectable Baseplate/Forest/Obby cards, a Discover page with a real
  focusable search field that live-filters the world cards, and a local
  profile/controls page with no fabricated stats. On Android the Home page is
  portrait (the nav rail stacks into a horizontal tab bar above the content and
  game cards stack vertically, rebuilding on window resize), matching the
  1080x2400 reference; gameplay rotates to landscape. UI copy is Vietnamese;
  all buttons use the engine's `Button`/`ActivateOnPress`/`Hovered` widget
  patterns and the shared `style_buttons` treatment, with colour/border
  press feedback only (text-bearing nodes are never scaled).
- **In-game UI**: one warm paper-&-ink look shared with Home — flat paper
  pause panel with ink borders, translucent ink HUD panels, brand orange and
  selection yellow accents, no gradients, glows or drop shadows. It has a top
  bar with menu button, world title, player count, clock and smoothed 4 Hz FPS
  chip, a recent-lines chat box, a bottom dock with health bar and 4-slot
  hotbar, a non-interactive touch joystick/Nhảy overlay, and a tabbed pause
  menu (**Chơi** / **Thế giới** / **Cài đặt**) with Tiếp tục / Hồi sinh nhân
  vật / Thoát ứng dụng, a world picker and graphics/world/control settings.
  The pause menu
  balances its settings columns on short landscape screens and animates a
  panel slide and tab slide.
- **Three templates** loaded at runtime from the pause menu:
  - **Baseplate** — 512 × 20 × 512 stud gray checker baseplate.
  - **Forest** — 512 × 4 × 512 stud grassy field with deterministic stylized
    trees, rocks and props, with trunk/prop colliders.
  - **Obby** — floating obstacle course with two checkpoints, finish pad,
    flags, chat progress, kill plane and checkpoint respawning.

## Controls

| Action | Touch (Android) | Keyboard / mouse (desktop) |
| --- | --- | --- |
| Move | Left virtual joystick (dynamic, left 45%) | `WASD` / arrow keys |
| Jump | `Nhảy` button (bottom-right) | `Space` |
| Look | Drag on the right side | Hold right mouse button + drag |
| Zoom | Two-finger pinch on the right side | Mouse wheel |
| Hotbar | Tap a slot | `1`–`4` (top row or numpad) |
| Pause menu | Top-left menu button | `Esc` |
| Switch world | Pause menu → **Thế giới** tab | Pause menu → **Thế giới** tab |
| Home tabs / world / search | Tap sidebar tabs and world cards; tap **Chơi ngay** to play | Click sidebar tabs and world cards; type in the Discover search field |

In the Obby, falling below the course respawns you at the last checkpoint
reached. Flags turn from amber to green when their checkpoint is reached.

On Home, choosing a world different from the currently loaded template swaps
the world behind the fade; choosing the current template just fades straight
into gameplay. The Discover search filters worlds by name, category, tagline
and description (case-insensitive) and keeps the focused input alive while
typing.

## Project layout

```
src/
  lib.rs            App state, GameSet ordering, plugin wiring, engine entry macro
  main.rs           Desktop binary entry (calls studlume::main)
  android_gles.rs   Android GLES shader patches, placeholder shadow bindings
  constants.rs      Stud-to-meter conversion and template defaults
  fonts.rs          Baloo 2 font loading and default-font assignment
  benchmark.rs      One-shot frame-time benchmark mode (P0), thermal checks and stats
  player/           Avatar/character model, physics body, movement, animation, health, respawn
  camera/           Third-person orbit camera, settings and SnapCamera
  input/            Unified PlayerInput; keyboard/mouse + touch gesture modules
  loading/          Boot splash and loading screen flow
  home/             Roblox-inspired Home page: hero, world cards, Discover search, profile
  lighting/         Lighting resource, sun/moon, procedural sky, painted skybox,
                    fog, bloom, quality presets and day/night cycle
  templates/        Template registry, shared assets and switching;
                    baseplate.rs, flat_terrain.rs (Forest), obby.rs
  ui/               HUD (top bar, chat, health, hotbar), pause menu, touch
                    overlay and button styling/observers
assets/             Fonts, skyboxes, textures, models, boot/Home artwork (see docs/ASSETS.md)
tools/              Deterministic Home artwork generator (gen_home_assets.py)
android/            Gradle project that packages libstudlume.so
docs/               DECISIONS.md, ASSETS.md, GRAPHICS_OPTIMIZATION.md, MULTIPLAYER_EDITOR.md
.github/workflows/  CI checks and the Android APK release build
```

## Frame-time benchmark (P0)

The graphics optimization campaign is planned phase by phase in
[`docs/GRAPHICS_OPTIMIZATION.md`](docs/GRAPHICS_OPTIMIZATION.md). The P0
benchmark runs automatically on the Baseplate world, locks input and measures
end-to-end real frame time (`Time<Real>`) — not isolated GPU pass time — for
`baseline`, `no_ui`, `no_shadows`, `no_day_night`, `sky_static`,
`sky_refresh`, `all_off` and a final `baseline_recheck` thermal-drift check.
Each scenario gets a 10 s low-load cooldown, 1.5 s warmup and 6 s measurement,
with thermal-zone/battery temperatures logged at scenario boundaries; logs
explicitly mark `metric=frame_delta_e2e gpu_time=not_measured` because wgpu's
Android GLES backend does not expose timestamp queries.

On Android (force-stop first so the run starts cold):

```sh
am force-stop dev.itsthazg.studlume
am start -n dev.itsthazg.studlume/.LauncherActivity --ez studlume_benchmark true
```

The run takes about 2 min 23 s (keeping the screen awake) and writes
`BENCH ...` result lines to
`/storage/emulated/0/Android/data/dev.itsthazg.studlume/files/benchmark-results.log`
(also copied into `rust-crash.log`). On desktop run
`STUDLUME_BENCHMARK=1 cargo run --release`; result lines print to stdout.
Benchmark launches skip the Home page (`Loading -> Playing`) and consume the
trigger when `Playing` begins, so the timed run starts directly on Baseplate.

System ordering in `Update` follows `GameSet`:
`Input → Camera → Movement → Lighting → Ui`.

## Boot splash, loading and Home

The app starts `Boot -> Loading -> Home -> Playing`: opening it goes through
the animated splash and loading screen to the Home page, where you choose a
world and press `Chơi ngay` to fade into the 3D world. Benchmark launches
skip Home and go `Loading -> Playing` directly. The splash reproduces the
Alight Motion scene
`SplashBootLoadingScreens` (`SBLS.xml`, 1080x2400, 2257 ms): a black fade
reveals the particle background and SL monogram, the `StudLume` wordmark
pops in at 375 ms with the XML scale/opacity keyframes and `ease-in-out`
Bézier easing, a yellow disc bursts outward from 1287 ms, then a near-white
disc expands from 2012 ms and covers the scene, ending on a full-white frame
that fades away to reveal the loading screen. The splash uses the separate
layers `assets/studlume/splash_background.png`, `splash_sl.png` and
`splash_text.png` (no fonts are needed; the wordmark is artwork). The scene
is authored for portrait; landscape windows keep the same timings, layer
order and element sizes scaled to window height, with the monogram above
the wordmark like the supplied landscape loading artwork. There is no
loading bar, text, skip hint or particle layer beyond the XML scene's own
discs.

The loading screen shows one pre-composed image, `loading_landscape.png`
(2400x1080) or `loading_portrait.png` (1080x2400) chosen by window aspect,
cover-fitted to the screen. Behind the artwork it waits for the active
image's async load and a minimum display time, with a timeout so a failed
asset never hangs startup, then fades over black to Home (or to Playing for
benchmark runs). The splash can be skipped with a tap, click, Space or Enter
after `skip_after_secs`; it then hands over to loading with the white fade.
Splash, loading and fade timelines accumulate capped real frame steps (at
most 0.1 s per frame) instead of raw wall-clock jumps, so slow first Android
frames performing shader/pipeline setup cannot skip the screens before any
frame presents. Timings and splash layout live in `BootConfig` and
`src/loading/mod.rs`.

Home follows the supplied launcher-style layout: an orange header (`#FF9003`)
with rounded bottom corners carrying the reused `splash_text.png` wordmark,
a plain offline status and circular avatar, above a cream body (`#FFFDF9`)
with a left navigation rail (`Trang chủ` / `Khám phá` / `Hồ sơ`) and flat
ink-outlined paper cards (paper-&-ink redesign; no confetti or drop shadows). `Trang chủ` shows a full-bleed
featured hero (cover-cropped world artwork, dark bottom scrim, category,
tagline, description and `Chơi ngay`) alongside three selectable world
cards. `Khám phá` has a real focusable search field (`TextInput` +
`EditableText`) that live-filters the world cards by name, category,
tagline and description and shows a Vietnamese empty state when nothing
matches; only the result grid is rebuilt while typing, so the focused input
is not disturbed. `Hồ sơ` shows a local creator card, the selected world,
quick control hints and an offline note. Pressing `Chơi ngay` requests
`LoadTemplate` only when the chosen world differs from `CurrentTemplate`,
then fades to `Playing`; virtual time stays paused on Home. In portrait
windows the navigation rail becomes a horizontal tab bar above the page and
the hero, world list and profile columns stack vertically. Home artwork is
original project art under `assets/studlume/home/` generated by
`python3 tools/gen_home_assets.py`. See `docs/DECISIONS.md` (v51) and
`docs/ASSETS.md`.

## Building and testing

Requires Rust 1.97.1+ (edition 2024; developed with rustc/cargo 1.100.1).

```sh
cargo fmt --all -- --check
cargo clippy -j2 --all-targets -- -D warnings
cargo clippy -j2 --all-targets --target aarch64-linux-android -- -D warnings
cargo test -j2
cargo run --release
```

The Android-target clippy pass needs the `aarch64-linux-android` Rust target
and checks `src/android_gles.rs`, which is `cfg(target_os = "android")`. Tests
run in GitHub Actions CI; the Termux development host has no NDK
`libc++_static` archive and cannot link test binaries locally.

## Android

The Android app (`dev.itsthazg.studlume`, `minSdk 31`, `targetSdk 36`,
`compileSdk 36`, arm64-v8a only) loads `libstudlume.so` from a `GameActivity`
subclass in `android/app/src/main/java/dev/itsthazg/studlume/MainActivity.java`.
The splash, loading and Home screens are portrait (`MainActivity` defaults
to `sensorPortrait`); entering gameplay requests `sensorLandscape` through a
JNI hook on the Android main thread and pausing keeps landscape. The
launcher activity (`LauncherActivity.java`, `sensorLandscape`) records each
launch attempt and auto-forwards into the native boot splash and loading
screens; if the native side keeps dying, it stops forwarding after two
attempts and shows the recorded Java/native crash logs on screen instead of
vanishing. The crate
builds as `["lib", "cdylib"]`, and `src/lib.rs` exposes the engine entry macro
on `pub fn main()`, which generates the `android_main` entry point that the
activity glue (via the engine's `android-game-activity` feature) calls.
Startup uses `WinitSettings::mobile()` on Android. The engine pulls in
`rustls`/wgpu, so no system TLS library is needed.

The manifest declares no permissions. The game runs fully offline, collects no
personal data, and has no accounts, ads, or purchases. See
[`SECURITY.md`](SECURITY.md) for vulnerability reporting and scope.

Releases are built by GitHub Actions (`.github/workflows/android.yml`), which
runs format/clippy/tests, builds the release `cdylib` for `arm64-v8a` with
`cargo-ndk` (`-P 31`), packages it with Gradle 8.13 / AGP 8.13.2, and uploads
the APK as a workflow artifact. The installed version is shown at the top of
the entry screen and written to `rust-crash.log` as `LAUNCHER ...` and
`START ... build=<versionCode>`, so a log can be matched to the exact APK that
produced it.

Release builds require the dedicated release keystore supplied through the
`ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`,
and `ANDROID_KEY_PASSWORD` repository secrets. CI validates the keystore
alias, passwords and certificate SHA-256 fingerprint before building,
verifies the built APK signer, and only then lets the release job publish or
update the GitHub Release with `StudLume-<versionName>-arm64-v8a.apk` (tag
pushes publish that tag; pushes to `main` publish/update `v<versionName>`).
There is **no debug-key fallback** for release builds: Gradle fails release
tasks when signing is not configured. If the release secrets are missing, CI
emits a loud warning and uploads only a clearly named debug-signed development
artifact, `StudLume-<versionName>-arm64-v8a-development.apk`, which is never
published to a GitHub Release.

Building locally needs JDK 17, the Android SDK (platform 36, build-tools
36.0.0) and NDK 27.2.12479018:

```sh
cargo install cargo-ndk
ANDROID_NDK_HOME="$ANDROID_SDK_ROOT/ndk/27.2.12479018" \
  cargo ndk -t arm64-v8a -P 31 -o android/app/src/main/jniLibs build --release --lib
cd android && ./gradlew assembleDebug   # debug-signed development artifact
```

For a release-signed local build, export `STUDLUME_KEYSTORE_FILE`,
`STUDLUME_KEYSTORE_PASSWORD`, `STUDLUME_KEY_ALIAS` and `STUDLUME_KEY_PASSWORD`
pointing at the dedicated release keystore, then run
`./gradlew assembleRelease` (it fails without those variables instead of
using the debug key).

The APK is arm64-v8a only and requires Android 12 (API 31) or newer.

## License

StudLume source code is available under either the MIT license
([`LICENSE-MIT`](LICENSE-MIT)) or the Apache License 2.0
([`LICENSE-APACHE`](LICENSE-APACHE)), at your option (`MIT OR Apache-2.0`).
Bundled third-party assets keep their own licenses; see
[`docs/ASSETS.md`](docs/ASSETS.md) and
[`assets/fonts/OFL.txt`](assets/fonts/OFL.txt).

## Documentation

- [`docs/DECISIONS.md`](docs/DECISIONS.md) — engineering decisions per version.
- [`docs/ASSETS.md`](docs/ASSETS.md) — asset sources, licenses and processing.
- [`SECURITY.md`](SECURITY.md) — vulnerability reporting and security scope.
- [`docs/MULTIPLAYER_EDITOR.md`](docs/MULTIPLAYER_EDITOR.md) — design-only
  architecture for future multiplayer and world-editor work.
