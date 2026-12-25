# Decisions

Important engineering decisions for `studlume`.

> Status note: entries are chronological. The current release is `v0.1.0`
> (`versionCode 52`, pending publish); the **v52** entry fixes the launcher
> locking users out after clean early exits / updates and filters known
> GLES/winit log noise; the **v51** entry fixes splash/loading screen timing on
> slow first frames, makes the boot/loading/Home screens portrait with a
> portrait Home layout, stops scaling text-bearing buttons/pause panel (the
> corrupted-font bug), adds frame-time diagnostics and filters the known GLES
> shadow heuristic log. A **paper-&-ink UI redesign** (Home, HUD,
> pause menu and touch overlay) follows v51 and ships in v52;
> its entry sits after the v51 entry and supersedes the
> v44-era glass/amber palette statements. The **v50** entry adds the
> Roblox-inspired Home page
> (`Boot -> Loading -> Home -> Playing`) and refreshes the launcher icons, the
> **v49** entry replaces the launcher icon source with
> `/sdcard/project/icon.png` (superseding the v47 `icon_app.png` artwork),
> the **v48** entry adds the SBLS.xml splash/loading flow, the **v47** entry
> supersedes the v44 debug-key release signing fallback, and the **v44** entry
> supersedes earlier Android rendering and UI-palette statements listed there.
> The early reference sections below are kept in sync with the current code.

## Engine and dependencies

- **Bevy 0.20.1 + Avian3D 0.8.0** (exact versions pinned in `Cargo.toml` and
  `Cargo.lock`). Bevy requires edition 2024 / Rust 1.97.1; the Termux toolchain
  is rustc/cargo 1.100.1.
- Bevy is built with `default-features = false` and features `3d`, `ui`,
  `default_font`, `android-game-activity`, `bevy_gltf`, `bevy_animation`;
  `bevy_render` adds the `gles` feature for Android GLES. Leaving out 2D,
  audio, etc. keeps the Android binary smaller while `3d`/`ui` pull in
  render, light, post-processing, picking and `ui_widgets`.
- Avian3D is built with `3d`, `parry-f32`, `parallel` (no default features).
- No Mojang or other game files are bundled. Bundled assets are the Baloo 2
  font (five weights, OFL 1.1), painted royalty-free skyboxes, grass and
  baseplate textures, royalty-free/CC0 prop, nature and character models,
  original boot and Home artwork and project launcher icons. Every source,
  license and processing step is inventoried in [`docs/ASSETS.md`](ASSETS.md).

## Units

- Template design units are **studs**; the simulation runs in **meters**
  (1 stud = 0.28 m) so the engine's lighting, physics and shadows use sane scales.
- `constants.rs` is the only place studs are converted.
  - `WalkSpeed = 16 studs/s` -> `4.48 m/s`
  - gravity `196.2 studs/s^2` -> `54.936 m/s^2`
  - `JumpHeight = 7.2 studs` -> `2.016 m`, launch speed `sqrt(2 g h)`
    (~14.88 m/s, ~53.15 studs/s).
- Baseplate is 512 x 20 x 512 studs (143.36 x 5.6 x 143.36 m) with its top
  surface at `y = 0`.

## Character

- Cube R6 proportions: 4 studs wide, 5 studs tall, 1 stud deep, built
  from six boxed parts (head, torso, 2 arms, 2 legs) plus simple face
  details. The torso/head/limb visual meshes use
  `rounded_cuboid_mesh` with a slight 0.035 m corner radius (subdivided
  box projected onto the inner-box-plus-sphere shape, smooth normals);
  eyes/mouth stay sharp cuboids and the physics collider is unchanged.
- The physics root is a physics dynamic body with a cuboid collider sized to
  the full R6 box, locked rotations, zero friction and zero restitution.
  Movement uses velocity control (no forces), which gives crisp stops and starts.
- Ground detection is a downward `ShapeCaster` + `ShapeHits` probe with a
  small upward-velocity guard to avoid re-jumping while leaving the ground.
- The visual model is a child entity whose yaw smoothly turns toward
  horizontal velocity; the physics rotation itself stays locked.
- Limbs swing procedurally while walking on the ground. When idle the
  limbs sway gently and the model bobs (breathing); while airborne the
  limbs blend to a raised-arms/split-legs pose instead of stopping dead.
- Health is stored on the player (`Health`) for the HUD and respawn logic.

## Input and camera

- All devices are merged into one `PlayerInput` resource each frame by the
  `input` module; gameplay only reads that resource.
- Desktop: WASD/arrows move, Space jumps, hold right mouse button and drag to
  orbit, mouse wheel zooms.
- Touch layout is computed from logical window pixels:
  - dynamic joystick: first touch starting in the left 45% (below the top bar)
    becomes the joystick, centered where the finger lands;
  - jump button: fixed circle in the bottom-right corner;
  - look drag: any touch starting on the right side;
  - pinch zoom: a second touch on the right side starts a pinch; spreading
    fingers zooms in, pinching zooms out. If the first look finger lifts, the
    remaining finger continues as the look drag.
  - touches starting in the top 8.5% (top bar) never steer or rotate.
- Look convention: `yaw -= dx * sensitivity` (drag right turns the view right),
  `pitch += dy * sensitivity` (drag down tilts the camera down toward the
  player), clamped to -8..75 degrees. Distance 5..48 studs, default 12 studs
  at a 16 degree pitch. Focus is 1.5 studs above the player's physics origin.
- The camera snaps instead of smoothly chasing when the player moves more
  than 12 m in a frame (respawn/template teleport), and its world height is
  clamped above the floor at 0.3 m.
- `CameraSettings` resource holds the look sensitivity multiplier
  (0.5x/1.0x/1.5x/2.0x presets) and the invert-Y flag; both are adjustable
  from the pause menu CONTROLS section and applied in `update_orbit_camera`.

## Lighting

- `Lighting` resource fields: `clock_time` (hours 0..24, default 14.0),
  `brightness` (default 1.0), `ambient` (default 1.0), `fog` (0..1, default
  0.25), `bloom` (0..1, default 0.15), plus `day_cycle_hours_per_second`
  (default 24h per 10 minutes, 0 freezes) and `quality`.
- Sun path: rises east (+X) at 6:00, high at 12:00, sets west (-X) at 18:00,
  with a -0.35 Z tilt so shadows are not axis-aligned. A non-shadow-casting
  blue moon light takes over at night.
- Sky is a runtime-generated procedural cubemap (6 faces x face_size:
  32/64/96 px for Low/Medium/High on every platform) with a
  zenith/horizon gradient, sun glow/disc, moon and cube stars. Painted
  cubemaps (`assets/skybox/{day,dusk,night}.png`) replace it per day phase
  when installed; otherwise it is rebuilt immediately when quality changes
  resolution and refreshed on a timer while time advances (timer uses real
  time so sky edits still show while paused): 0.5/0.3/0.2 s on desktop and
  1.5/1.2/0.8 s on Android for Low/Medium/High.
  Each rebuild precomputes the wind phase, sun azimuth, palette, sun visibility
  and cirrus tint once, replaces fixed integer `powf` calls with multiplication
  chains, and uses early-exit FBM helpers so clear-sky texels usually evaluate
  only one or two noise octaves (cumulus coverage, sun-lit shading and cirrus
  all bound the remaining octaves exactly; unit tests compare against the full
  FBM).
- Fog is exponential-squared on the camera (`density = fog * 0.012` per
  meter), color matched to the sky horizon and `ClearColor`. Bloom is a camera
  component, inserted/removed as needed, and unavailable on Low and on Android
  (strictly gated by `post_effects_allowed`, independent of HDR).
- Volumetric fog (desktop only; see v44) is a single `FogVolume` unit cube
  centered on the player (`VolumetricFogVolume`), scaled to a side of
  22/48/88 m for Low/Medium/High (half extent 11/24/44 m). On desktop the cube
  is kept small enough that its farthest corner plus the maximum camera orbit
  offset (48 studs = 13.44 m) stays inside the sun's shadow cascade range
  (35/50/90 m); outside the cascades directional in-scattering is zero, so
  fog there would only darken the scene. Android never records the pass: the
  camera `VolumetricFog` and sun `VolumetricLight` are never inserted there
  and every preset returns 0 steps.
  - Density follows daylight and fades to zero at night (the sun is the only
    volumetric light): `density_factor = 0.0075 * day.clamp(0, 1)`, with
    absorption 0.01, scattering 0.22, Henyey-Greenstein asymmetry 0.6,
    `light_intensity = 9.0` and jitter 0.25 (v34 tuning). The fog color is the
    sky horizon palette mixed 30% toward white so the sun in-scattering picks
    up sunrise/sunset warmth and daylight blue.
  - `VolumetricFog` on desktop cameras keeps `ambient_intensity = 0`: Bevy's
    ambient fog term applies `exp(-ray_length * (absorption + scattering))`
    without the volume's density factor, so it collapses to black on long
    rays instead of matching the fog density. Lighting comes from the sun's
    `VolumetricLight` in-scattering, which is also what creates the light
    shafts.
  - `apply_lighting` inserts/removes the camera's `VolumetricFog` and the sun's
    `VolumetricLight` based on preset and daylight (only when the preset
    enables the pass, `day > 0.001` and brightness > 0). With no
    `VolumetricLight`, engine fog extraction clears render-world fog state, so
    no full-screen raymarch is recorded; the `FogVolume` itself is only
    updated while the preset enables the pass (its density fades to zero at
    night).
  - Raymarch steps are 8/16/28 for Low/Medium/High on desktop; Android always
    returns 0 steps (disabled at every preset, see v44).
- Quality presets: Low (512 shadow, 1 cascade, 35 m desktop / 30 m Android,
  first bound 20 m, no bloom, MSAA off, 32 px sky), Medium (1024 shadow, 2
  cascades desktop / 1 Android, 50 m desktop / 40 m Android, first bound 10 m
  desktop / 16 m Android, bloom on desktop only, MSAA off, 64 px sky), High
  (2048 shadow desktop / 1024 Android, 4 cascades desktop / 2 Android, 90 m
  desktop / 56 m Android, first bound 12 m desktop / 18 m Android, bloom on
  desktop only, MSAA 4x desktop / off Android, 96 px sky), default Medium.
  Android shadow filtering is `Hardware2x2` at every preset.
- Tone mapping is an explicit camera component driven by
  `Lighting::tone_mapping` (ACES by default; Reinhard/Linear/Off cycle from
  the pause menu) with `Lighting::exposure` applied through `ColorGrading`.
  LUT-based curves are avoided because they need an extra cargo feature.
  Android renders LDR without `Hdr`, so the PBR shader applies tone mapping
  and exposure in-shader (`TONEMAP_IN_SHADER`).
- Post effects are quality-gated in `apply_lighting`: on desktop, vignette on
  Medium/High, FXAA where MSAA is off (Medium), and SSAO only on High. On
  Android `post_effects_allowed()` is false, so bloom and SSAO are skipped at
  every preset and vignette/FXAA are disabled at every preset as well (v44).
  All use the engine's built-in components/plugins; no new dependencies.
- Ambient VFX: small emissive cubes (36 desktop / 14 Android) drift around the
  player (warm dust by day, green-yellow motes at night, shown as hidden on
  Low quality).
  They share one mesh/material, and the material's emissive is only written at
  ~15 Hz or when the day/night factors move; the Low hidden state writes
  `Visibility` only when it changes. The sun flare billboard (additive
  soft-disc plane placed toward the sun, fading in as it enters the view)
  provides the cinematic sun glow on all platforms, hidden at Low quality,
  with transform/visibility/material updates dirty-checked so hidden frames
  do not touch the shared material asset.
- Renderer backends are pinned per platform in `platform_backends`
  (`src/lib.rs`): GL on Android (with the highest OpenGL ES 3.x version the
  driver supports) and on Linux PCs, DirectX 12 on Windows PCs, engine
  default elsewhere. The Vulkan path crashes during renderer creation on
  some mobile GPUs, which is why Android defaults to GLES; the pause menu can
  still select Vulkan explicitly (restart required). Android renders an LDR
  sRGB target without an HDR probe or `Hdr` insertion, disables volumetric
  fog and bloom/SSAO/vignette/FXAA at every preset, and uses `Hardware2x2`
  shadow filtering at every preset; tone mapping and color grading still
  apply in the PBR shader.

## UI, pause and state

- Systems must not request overlapping mutable access to the same component
  through separate queries: Bevy panics with B0001 at system initialization.
  Give each query disjoint filters (`With<A>` vs `Without<A>`) or wrap them in
  a `ParamSet` (used by `animate_r6_limbs`; `update_ambient_particles` uses
  `Without<Player>` on its particle query).
  A successful compile does not catch this; systems are
  validated when the app initializes its schedules.
- `AppState { Boot, Loading, Home, Playing, Paused }` (default `Boot`)
  lives in `lib.rs`.
  - Esc toggles between `Playing` and `Paused`; the HUD top-left menu button
    opens the pause menu on touch devices.
  - Entering `Paused` pauses `Time<Virtual>` (physics, movement, animation,
    camera smoothing and the day/night cycle all stop), clears touch roles and
    resets `PlayerInput`. Leaving `Paused` unpauses virtual time.
  - `gather_input` only runs while `Playing`; UI systems read real time where
    needed (sky refresh timer) and virtual time for gameplay.
- HUD is spawned `OnEnter(Playing)` and despawned `OnExit(Playing)` via
  `DespawnOnExit(Playing)`; pause menu is spawned `OnEnter(Paused)` and
  despawned `OnExit(Paused)` via `DespawnOnExit(Paused)`.
- HUD layout (logical pixels): 56 px top bar area (`TOP_BAR_HEIGHT`) with a
  left flat ink panel (44 px orange menu button + world title + "Đang chơi")
  and a right flat ink panel (player count, clock, FPS chip); 3-line chat box
  top-left below the bar (recent `ChatLog` lines on a flat ink panel with a
  hairline warm border); bottom-center ink dock with health bar and 4-slot
  hotbar (hotbar bottom margin 14 px, slots 56 px with 6 px gaps, width
  242 px, dock padding 10 px, health row 20 px).
- `text_node()` already bundles `Pickable::IGNORE`; HUD builders must not
  wrap it in another `Pickable::IGNORE` in the same tuple. The v19 device log
  panicked on entering `Playing` because `chat_box()` and `hotbar_slot()` did
  exactly that, producing a bundle with duplicate `Pickable` components. A
  unit test spawns the full HUD bundle and every hotbar slot to guard against
  duplicate components.
- The pause menu is tabbed (`Chơi`, `Thế giới`, `Cài đặt`) instead of one long
  column, so it fits a landscape phone: each tab page is a node toggled
  between `Display::Flex` and `Display::None`, and the tab bar reuses
  `ButtonColors` + `ButtonSelected`. Settings splits into lighting and
  controls columns when the window is at least 640 logical px wide.
- HUD keeps the screen clear: floating flat ink panels for the menu/title,
  player count, clock and FPS instead of a full-width bar and a player-list
  panel; three recent chat lines on a flat ink panel; and one bottom ink dock
  that groups the health bar with the hotbar. Panels are flat fills with
  hairline warm borders — no gradients, glows or drop shadows (the paper-&-ink
  redesign supersedes the earlier glass-capsule wording). The touch layout
  reserves exactly the HUD top bar height, and the touch-blocking rectangle
  covers the whole bottom dock.
- Buttons get tactile feedback without node scaling (v51; supersedes v44's
  1.02/1.03/0.96 scales): `style_buttons` changes background/border colours
  only — no glow outline and no shadow. `UiTransform.scale`
  is deliberately never applied to text-bearing nodes — Bevy 0.20.1 applies
  the scaled transform to glyph quads without matching the text metadata, so
  pressed buttons showed corrupted fonts. The touch Nhảy button is
  colour-only while held, and the pause panel slides in by translation
  (`pause_panel_offset`, 14 px over 280 ms) instead of scaling. Decorative
  icon rotations keep using `UiTransform::from_rotation`; HUD panels are flat
  ink fills, the pause panel is flat paper, and the only remaining gradient is
  the Home hero artwork scrim behind its text.
- Hotbar selection: `HotbarSelection` resource; keys 1-4 (top row or numpad)
  or tapping a slot selects it. Selected slot carries `ButtonSelected`.
- Buttons use the headless `ui_widgets::Button` + `ActivateOnPress`,
  picking's `Hovered`, and the widget's `Pressed` component. A single
  `style_buttons` system applies per-button `ButtonColors` when hover/pressed/
  selected state changes (including `RemovedComponents` for unpress/unselect).
  `Activate` observers update state/resources: Resume, Reset Character
  (teleports to `RespawnPoint`, restores health, resumes), Leave
  (`AppExit::Success`), Cycle Quality, Cycle Time (6, 12, 17.5, 22 h),
  Toggle Day/Night Cycle.
- Touch taps that start inside the top bar or inside `TouchBlockedZones`
  (populated by the HUD with the hotbar rectangle, expanded by 6 px) are
  ignored by the camera/joystick/jump/pinch logic, so tapping HUD buttons never
  moves the character or turns the camera.
- Touch overlay (joystick base/knob + Nhảy) is non-interactive
  (`Pickable::IGNORE`, global z 10), hidden while paused, and hidden on
  desktop until the first touch.
- Respawn: `RespawnPlayer` message + `RespawnPoint` resource (defaults to the
  origin spawn position). Templates move the respawn point when an Obby
  checkpoint is reached.

## Templates

- Templates live in `src/templates/` (`mod.rs` for the registry, shared assets
  and switching systems; one file per world: `baseplate.rs`, `flat_terrain.rs`,
  `obby.rs`).
- `TemplateId { Baseplate, Forest, Obby }` is the built-in world list (the
  former Flat Terrain variant/file module was renamed Forest in v43; the file
  stays `flat_terrain.rs`). `TemplateDefinition { id, name, description,
  spawn }` gives menu metadata and spawn position; `TemplateRegistry` lists
  them in display order and is the single source of truth for names and
  spawns. Every template spawns at the origin
  (`stand_on_surface(Vec3::ZERO)`).
- `CurrentTemplate(TemplateId)` (default Baseplate) is the loaded world.
  `LoadTemplate(TemplateId)` message requests a switch. At `Startup` the
  initial template from `CurrentTemplate` is spawned; afterwards
  `handle_load_template` (in `GameSet::Input`) despawns every `TemplateEntity`
  (root entities despawn their children recursively), spawns the new world,
  updates `CurrentTemplate`, `RespawnPoint` and `ObbyProgress`, sends
  `RespawnPlayer` and `SnapCamera`, and pushes `"Loaded world: {name}"` to chat.
- `TemplateAssets` is built once via `FromWorld` and shared across switches:
  floor meshes/materials, grass and baseplate textures, Quaternius tree/rock
  glTF scenes, FreeStylized barrel/bench glTF scenes, flag pole and banner
  meshes, one flag material per checkpoint and one pad mesh/material per obby
  pad. Nothing is reallocated when switching worlds; flag materials are reset
  to the unreached color whenever the Obby loads.
- Every world root (floor, pads, each tree, each rock) is a top-level physics
  entity carrying `TemplateEntity`; no physics bodies are nested under an
  empty parent. Visual-only parts (tree canopies, checkpoint flag poles/banners)
  are children without colliders. The physics library scales root colliders by
  `Transform.scale`, so props use a uniformly scaled root.
- **Baseplate**: 512 x 20 x 512 studs, top at `y = 0`, static cuboid collider,
  checker `assets/textures/baseplate.png` material (v40).
- **Forest** (module `flat_terrain.rs`, renamed from Flat Terrain in v43):
  512 x 4 x 512 stud grassy floor (grass PBR textures), top at `y = 0`. 40
  trees and 14 rocks are placed by a fixed-seed LCG (`flat_terrain_props`)
  inside +-228 studs, outside a 26-stud spawn-clear radius and at least 10
  studs apart, plus 3 barrels and 2 benches from a deterministic decor pass.
  Trees are Quaternius CC0 glTF scenes (`BirchTree_1/2`, `PineTree_1`) at
  scale 0.45..0.70 with a trunk-only `0.16 x 1.0 x 0.16` half-extent collider;
  rocks (`Rock_1/2`) at 0.50..0.90 with a `0.25 x 0.3 x 0.25` collider.
  Props are `WorldAssetRoot` scenes with scaled physics roots and visual
  children.
- **Obby**: 10 floating pads along `-Z` (`OBBY_PADS`): start, six stepping
  pads, Checkpoint 1, Checkpoint 2 and the Finish. Consecutive gaps are at most
  3.5 studs and rises at most 2 studs with overlapping X footprints, well
  inside the R6 jump arc. Kill plane `KILL_PLANE_Y = -8.0 m`: falling below it
  sends `RespawnPlayer` and a chat notice (once per fall, checked after
  `respawn_player` so a respawned player is not immediately re-killed).
- Obby checkpoints (`OBBY_CHECKPOINTS`): indices 0 and 1 are pads 2 and 6, index
  2 is the finish pad. Each checkpoint pad entity carries `ObbyCheckpoint`
  (surface center, half extents, respawn position, flag material) and a child
  `CheckpointFlag` pole with a `+X` banner. A checkpoint triggers when the
  player's feet are within the pad's XZ extents and their height above the
  surface is within -0.25..+2.25 m (covers a full 7.2-stud jump so leaping over
  a pad still counts, and rejects passing underneath it).
- `ObbyProgress` tracks sequential progress through the three checkpoints
  (including the finish): only `next_index()` can be reached, `try_reach`
  advances it, and `is_finished()` completes the run. Reaching a checkpoint
  updates `RespawnPoint`, turns its flag banner green
  (`srgb(0.28, 0.86, 0.46)` from amber `srgb(0.96, 0.64, 0.16)`) and pushes a
  chat notice (author `Checkpoint` for 1/2 and 2/2, `Obby` for the finish).
  Loading a non-Obby world resets progress to 0/0.
- `SnapCamera` message: `snap_camera` (in `GameSet::Movement`, after
  `respawn_player`) consumes it, resets yaw to 0, pitch/distance to defaults and
  places the camera relative to the player's new position immediately, so a
  template switch does not leave the orbit camera sliding across the map.
- Pause menu has a **Thế giới** tab with one card per registry entry
  (`PauseAction::LoadTemplate(TemplateId)` sends `LoadTemplate` and resumes
  play); the current world is highlighted via `ButtonSelected`. The panel is
  tabbed (Chơi / Thế giới / Cài đặt), max width 700 px with two-column Cài đặt
  at >=640 px logical window width, otherwise 410 px stacked; compact rows
  under 400 px height. The HUD top bar mirrors the current template name.

## Android

- `crate-type = ["lib", "cdylib"]`; `src/lib.rs` exposes the engine entry macro on `pub fn main()`, and the desktop binary calls into it.
- Startup uses the engine's `WinitSettings::mobile()` and turns MSAA off on
  Android by default; the lighting quality preset can override render
  settings.
- Rendering uses `rustls`/wgpu defaults from the engine; no system TLS dependency.
- Packaging uses a thin Gradle project in `android/` (Gradle 8.13, AGP
  8.13.2, compileSdk 36, minSdk 31, targetSdk 36, arm64-v8a only).
  `MainActivity` (a `GameActivity` subclass) is reached from
  `LauncherActivity`, which records launch attempts, auto-forwards into the
  native boot splash/loading/3D world, and — after two launches that never
  reach gameplay (the native side writes an alive marker on entering
  `Playing`, and a panic hook appends panics with backtraces to
  `rust-crash.log` in the app-specific external dir) — stops forwarding and
  shows those logs on screen instead of crashing away silently. Since v44 the
  app (including the entry screen) requires Android 12 / API 31 or newer,
  matching Bevy 0.20.1 `GameActivity`'s runtime floor. The application id is
  `dev.itsthazg.studlume` and the native library name is `studlume`, matching
  the cdylib target and the `android.app.lib_name` manifest entry.
- `MainActivity` orientation (v51): the manifest defaults `MainActivity` to
  `sensorPortrait` and `LauncherActivity` stays `sensorLandscape`. Rust
  requests orientation through `set_android_orientation` (`src/lib.rs`), which
  posts `setStudLumeOrientationPortrait(boolean)` onto the Android main thread
  through `bevy::android::ANDROID_APP.run_on_java_main_thread` using the `jni`
  crate. `OnEnter(Boot/Loading/Home)` requests `SCREEN_ORIENTATION_PORTRAIT`;
  `OnEnter(Playing/Paused)` requests `SCREEN_ORIENTATION_SENSOR_LANDSCAPE`.
  `orientation`/`screenSize`/`screenLayout`/`smallestScreenSize` are in
  `configChanges`, so the rotation resizes the existing surface and never
  recreates the Activity or native event loop; the Home tree rebuilds for the
  new window size. On desktop the hook is a no-op.
- `MainActivity` uses `launchMode="singleTask"` so reopening the app while
  the game is already running delivers `onNewIntent` to the existing
  Activity instead of creating a second Activity and a second engine event
  loop. `LauncherActivity` uses `singleTop` and the same `configChanges`
  list so a configuration change on the entry screen does not start an
  extra launch attempt.
- `MainActivity.onDestroy()` logs the lifecycle line and kills the app
  process before calling `super.onDestroy()`, except during configuration
  changes (`isChangingConfigurations()`), where Android recreates the
  Activity in the same process. The engine's winit backend allows only one
  event loop per process and, on Android 0.30, does not exit that loop when
  the Activity is destroyed; if Android keeps the process cached and the
  user reopens the app, a second `android_main` call panics with
  `RecreationAttempt`. Ending the process with the Activity guarantees the
  next launch starts fresh.
  `MainActivity` also listens for `fontScale`, `touchscreen`, `colorMode`,
  `mcc`, `mnc` and `grammaticalGender` config changes so these do not
  recreate the Activity.
  As a last resort, a second native `main` call in one process logs
  `MAIN second call` and exits the process instead of panicking inside the
  event-loop builder.
- Crash diagnostics: native `START` lines include the process id and the
  build's `versionCode` (baked in through `STUDLUME_VERSION_CODE`), and the
  launcher writes `LAUNCHER <versionName> (versionCode <n>)` plus
  `LAUNCHER attempt=<n>` before forwarding, so a log from an older APK is
  immediately recognizable. Native milestones (`MAIN enter`,
  `MAIN plugins built`, `STATE Boot/Loading/Playing`) and the Activity
  lifecycle (`JAVA onCreate/onStart/onResume/onPause/onStop/onNewIntent/onDestroy`
  with finishing/config-change flags) are appended to `rust-crash.log`, so a
  silent process death can be located. `MainActivity` also logs every
  `finish()` call with its Java stack trace and window focus changes, and
  includes `isFinishing()` on `onPause`/`onStop`, so a native event-loop exit
  (`EXIT` followed by the `GameActivity_finish` request) can be told apart
  from the Activity being finished by Android or user input (a `JAVA finish()`
  trace without a preceding native `EXIT`). A `sigaction` handler kept open on
  that file logs `FATAL SIGNAL <n>` (SIGSEGV/SIGABRT/SIGBUS/SIGILL/SIGFPE)
  for driver crashes that bypass Rust's panic hook. The entry screen shows
  the installed version above the logs.
- Android tracing capture: a custom `LogPlugin` layer appends `ERROR` events
  from every target and `WARN` events from rendering/windowing targets
  (`bevy_render`, `bevy_pbr`, `bevy_core_pipeline`, `bevy_winit`, `winit`,
  `wgpu`, `naga`) to `rust-crash.log` as `LOG <level> <target>: <message>`
  lines, and the log filter raises `wgpu` from `error` to `warn` so driver
  diagnostics are included. This is needed because renderer errors are logged
  and converted to `AppExit::Error` without panicking. The native side also
  logs `MAIN run`, the first ten update-loop frames and every 30 frames up to
  300 as `FRAME <n> dt_ms=<ms>`, plus up to 40 `STALL frame=<n> dt_ms=<ms>`
  lines for frames taking at least 250 ms, and the value returned by
  `app.run()` (`EXIT <AppExit>`), so a silent exit is traceable to renderer
  setup, first-frame shader/pipeline compilation, a stalled loop timeline or
  event-loop shutdown. One known wgpu-hal GLES heuristic error (`view
  dimension D2 rather than D2Array`, logged when the one-cascade Android
  shadow map is bound to the array shadow layout) is filtered out of the
  captured crash log so it cannot bury the milestones. The boot/loading
  flow logs `FADE OUT -> <state>`, `FADE DONE -> <state>`, `LOADING screen built`,
  `WORLD spawn <template>` and `WORLD spawned <template>` so a death around
  the Boot -> Loading swap can be placed on either side of the state change
  and the initial template spawn. The entry screen reads the last 24 KB of
  each log (starting at the next full line after the cut) so the newest
  attempt is always visible, and drops either log at launch when it exceeds
  256 KB. The native log writer stops at 512 KB and the captured-event layer
  stops after 300 events per process, so a repeating warning cannot flood
  the file. The Java uncaught-exception handler appends to `java-crash.log`
  and chains to the previously installed handler (the system kills the
  process instead of leaving a frozen activity) and installs once; the
  native fatal-signal handlers likewise save and call the previous handlers
  with `SA_SIGINFO`/`SA_ONSTACK` and install once, so the system tombstone
  and Java runtime still receive the signal.
- Sky quality: the procedural cubemap is generated at 32/64/96 px per face
  (Low/Medium/High) on every platform (v34; Android refresh intervals are
  1.5/1.2/0.8 s), quantized
  with a 4x4 Bayer dither so the smooth gradient does not band, and the palette carries a sun-side horizon haze plus a pink
  anti-solar twilight belt. Drifting FBM clouds projected onto a cloud plane
  (sun-lit edges, shadowed cores, plus thin cirrus streaks) add depth (white by day, warm at twilight, dim blue at night) and the star
  field fades near the horizon. The rebuild hot path precomputes the wind
  phase, sun azimuth, palette and tints once per cubemap, uses multiplication
  chains for fixed integer powers, and exits FBM octaves early when the
  remaining octaves cannot change the smoothstep result (exact, covered by
  reference tests). Fog uses `ExponentialSquared`, and color
  grading warms twilight and cools night through `temperature`/`tint`.
  The sun is warm and the sky ambient cool, giving lit faces and shadowed
  faces different hues instead of a flat wash.
- Vignette and FXAA are simple full-screen passes and run on Android too
  (FXAA at Medium, and at High where Android has no MSAA); bloom and SSAO
  stay off there via `post_effects_allowed()`. The player gets a soft blob
  shadow projected from a long downward `RayCaster` as a contact cue. The
  shadow system's player and shadow queries are
  explicitly disjoint (`Without<PlayerShadow>` / `Without<Player>`) because
  both access `Transform`; a unit test initializes the system to catch a
  regression (the v25 build panicked with B0001 at the first update).
- Android always renders an LDR (8-bit sRGB) swapchain and never inserts
  `Hdr` (v44 removed the earlier runtime HDR probe/insertion): the PBR
  shader's `TONEMAP_IN_SHADER` path applies tone mapping, exposure and color
  grading in the lit fragment shader, avoiding a half-float full-resolution
  target and extra full-screen pass. Directional real-time shadow maps run on
  Android with `Hardware2x2` filtering at every preset. Volumetric fog is
  disabled at every Android preset (v44), so the camera `VolumetricFog` and
  sun `VolumetricLight` are never inserted there; the GLES volumetric-fog
  shader patch below remains harmless/dormant. Bloom, SSAO, vignette and FXAA
  stay off on Android.
- Android requests `max_storage_buffers_per_shader_stage = 0` through
  `WgpuSettings::constrained_limits` (other limits stay at their defaults,
  clamped by `or_worse_values_from`). The v15 device log showed the real
  startup failure on Mali-G57 MC3: `DownlevelFlags::VERTEX_STORAGE` is not
  supported, yet wgpu's GLES backend reports a non-zero
  `max_storage_buffers_per_shader_stage` from the fragment-stage block count,
  so Bevy built `mesh_layout`, `mesh_view_layout` and prepass bind group
  layouts with vertex-stage storage buffers and wgpu rejected them, turning
  into a fatal `Validation RenderError` during frame 2. With the limit at
  zero, Bevy takes its uniform-buffer/dynamic-offset fallback (the WebGL2
  path) for mesh, metadata, skinning, clustering and visibility ranges, so no
  vertex-stage storage buffer is requested. Desktop keeps the storage-buffer
  path. A `RENDER limits ...` / `RENDER adapter ...` startup milestone logs
  the chosen device limits on the next run.
- The procedural sky cubemap is created with `RenderAssetUsages::default()`
  (both world usages) rather than `RENDER_WORLD` alone: the time-of-day
  update rewrites its pixels in the main world, and the CPU copy must stay
  alive after the first upload for those updates to apply. Android also
  never selects 4x MSAA (even at High quality), because multisampling is
  unreliable on several GLES drivers.
- Android GLES shader compatibility: Bevy 0.20.1's embedded
  `shadow_sampling.wesl` samples the cube-array point shadow map with
  `textureSampleCompareLevel`; naga's GLSL ES backend lowers that to
  `textureLod(samplerCubeArrayShadow, ...)` and requires
  `GL_EXT_texture_shadow_lod`, which Mali-G57 MC3 (GLES 3.2) lacks, so
  `pbr_opaque_mesh_pipeline` failed shader compilation and the engine exited
  with a validation render error (v18 device log). The app's `android_gles`
  module loads the embedded shader asset, rewrites that single cube-array
  call to `textureSampleCompare` (implicit LOD 0, equivalent because shadow
  maps are single-mip) and logs `RENDER shadow_sampling patched for GLES`;
  the asset `Modified` event makes the pipeline cache use the patched source
  before the first PBR world frame. Desktop keeps the engine shader
  untouched. `GilrsPlugin` is disabled on Android because GilRs has no
  Android backend and only produced a startup error log.
- Android GLES volumetric fog shader compatibility (v28 device log): Bevy's
  `volumetric_fog.wesl` reads the main scene depth with
  `textureLoad(depth_texture, ...)`, which naga's GLSL backend rejects for
  depth textures (`textureLoad from depth textures is not supported in GLSL`),
  so creating the volumetric lighting pipeline failed with an Internal
  RenderError on frame 3. `android_gles` loads the embedded
  `embedded://bevy_pbr/volumetric_fog/volumetric_fog.wesl` asset and patches
  it in memory before pipelines compile, logging
  `RENDER volumetric_fog patched for GLES` (or `skipped` if an unexpected
  engine source or an already patched asset is found). The patch:
  - adds `directional_shadow_textures_comparison_sampler` and `frag_coord_to_uv`
    to the existing mesh-view and view-transformation imports;
  - replaces the depth `textureLoad`/`ndc_end_depth_from_buffer` setup with
    `sample_view_depth_gles(uv, z_far)`, an 8-iteration geometric binary search
    (`mid = sqrt(lo * hi)`, `lo = near`, `hi = ray exit depth`) using
    `textureSampleCompareLevel(depth_texture, comparison_sampler, uv, ndc_z)`.
    The main pass is reverse-Z with clear depth 0 and `GreaterEqual`, so a
    mid-point closer than the stored surface returns 1 and advances `lo`;
    returning `lo` recovers the opaque surface depth without ever overshooting
    through it, and sky returns `z_far`. The multisampled branch returns
    `z_far` and is unused because Android runs `Msaa::Off`. A 2-D depth
    `textureSampleCompareLevel` lowers to `textureLod(sampler2DShadow, ...,
    0.0)`, core GLSL ES 3.00 (naga already emulates the directional
    2-D-array comparison sampler's LOD-0 call with `textureGrad` at a zero
    gradient, which is why only the cube-array call needed the
    shadow-sampling patch);
  - computes the ray exit depth first, then clamps `end_depth_view` between the
    ray exit and the recovered scene depth;
  - changes the point/spot-light raymarch loop bound to `point_step_count =
    0u` (StudLume has no point or spot lights, so this skips a second
    full-screen raymarch and halves fog bandwidth on Mali). The directional
    raymarch keeps `step_count`.
  Unit tests cover the replacement, anchor uniqueness, idempotence and a
  synthetic shader source; desktop keeps the original engine shader. Since
  v44 Android never records the volumetric pass at any preset, so this patch
  is dormant in normal play.
- Android GLES shadow-map binding placeholders (v19 device log): Bevy's mesh
  view bind group declares the point shadow texture as a cube array and the
  directional shadow texture as a 2D array, while the engine's fallback
  textures have 6 (`Cube`) and 1 (`D2`) layers. wgpu-hal's GLES backend
  chooses the GL texture target from the layer count and logged a nonfatal
  heuristic error for both bindings every frame. On Android
  `AndroidGlesPlugin` creates minimal 1x1 depth placeholder textures whose
  targets match the layout (12 layers -> `CubeArray`, 2 layers -> `D2Array`)
  in `RenderStartup`, then after `prepare_lights` every frame replaces each
  view's `ViewShadowBindings` for a light type only when that type has no
  shadow-casting lights (point lights are never used; the sun stops casting
  at night). When the sun casts shadows (daytime) the real shadow maps stay
  bound; desktop keeps the engine's real shadow textures.
- v30 lighting/performance pass (reported v29 regression: scene too dark and
  app still laggy; Android volumetric-fog behavior in this entry is superseded
  by v44, which disables the pass at every Android preset):
  - Root cause of the darkness was v29's volumetric `FogVolume` extinction
    (`~0.00912 /m` at noon) darkening the whole background while its
    in-scattering was too weak to compensate. v30 retunes the volume
    (`density 0.0075`, absorption 0.01, scattering 0.14, asymmetry 0.6,
    light 5.3), fades density to zero at night (`0.0075 * day`), and adds a
    transmittance helper with unit tests proving noon loss stays under 10%
    even on the worst High-quality ray.
  - The volumetric pass is no longer always on: Android disables it on
    Low/Medium (0 steps) and runs 8 steps on High; desktop keeps 8/16/28. At
    night or `brightness == 0` the camera `VolumetricFog` and sun
    `VolumetricLight` components are removed through `Commands`, so the
    render graph never records the raymarch.
  - Bloom and SSAO are strictly disabled on Android via
    `post_effects_allowed()` (bloom no longer piggybacks on `Hdr`; Android's
    runtime HDR insertion stays because Bevy's tonemapping/ColorGrading node
    returns early without `Hdr`). Vignette and FXAA remain enabled on Android;
    earlier docs claiming all four post passes were skipped were corrected.
  - Sky rebuild cost is cut by precomputing per-rebuild frame constants
    (`SkyFrame`), using multiply chains instead of `powf`, sharing the
    cumulus coverage FBM value with cloud lighting, and early-exiting FBM
    octaves with exact bounds. Refresh intervals are 0.5/0.3/0.2 s desktop and
    1.5/0.8/0.5 s Android. A `CurrentSky` resource caches per-frame sky params
    for the particle/flare/fog systems, which run `.after(apply_lighting)`.
  - Hot-path systems now compare-before-write: `apply_lighting` guards sun,
    moon, ambient, skybox, fog, grading, bloom, vignette, MSAA and volumetric
    component/asset writes; particle material emissive updates are quantized
    to ~15 Hz/day-night changes and visibility writes only on change; sun
    flare transform/visibility/material updates are dirty-checked.
  - Release metadata bumps `versionCode` to 30 (`versionName 0.1.0`).
    Verification on a real device still needs a fresh v30 log/screenshot/FPS
    because the only available device log is from v28.
- v31 shadow/lighting/performance pass (v30 device report: shadows break
  when the camera view angle moves, lighting still looks bad/wrong, and the
  lag improved only slightly; Android shadow-filter/cascade details here are
  superseded by v44 — `Hardware2x2` at every preset, High 1024 px / 2
  cascades / 56 m):
  - The player's blob shadow and the sun's real shadow map were both drawn
    in daylight. The blob is view-independent (always directly under the
    feet) while the real cast shadow points away from the sun, so the pair
    disagrees more the more the camera orbits — read on device as a broken
    shadow. The blob now shows only when `sun_shadows_enabled(day)` is
    false (same threshold `apply_lighting` uses), i.e. deep dusk/night.
  - Shadow sampling on Android switches from the default Gaussian filter
    (9 shadow-map taps per lit fragment, 18 in cascade overlap) to
    `ShadowFilteringMethod::Hardware2x2` on the camera (single hardware
    PCF tap). This is the largest remaining per-pixel cost in the PBR pass.
    Cascade ranges tighten (Medium 60 -> 50 m with first bound 12 -> 10 m,
    High 100 -> 90 m / 14 -> 12 m) so far-cascade texels shrink instead of
    crawling, and the volumetric fog cube shrinks to match (Medium half
    24 -> 20 m, High 44 -> 40 m), keeping the cube-inside-cascades
    invariant. Sun shadow biases rise slightly (depth 0.02 -> 0.05, normal
    1.8 -> 2.0) against grazing-angle acne at those texel sizes.
  - Lighting balance is corrected rather than re-tweaked by eye: the shader
    divides the directional term by PI but not the ambient term, so the old
    6000 sun / 300 ambient pairing was a ~6.4:1 lit/shadow ratio that blew
    lit faces out while shadows collapsed. Noon is now 4200 / 520 (~2.6:1),
    ambient daylight/night colors are desaturated so shadowed faces stop
    tinting electric blue, and color-grading saturation drops 1.18 -> 1.08.
    A unit test pins the ratio band and the ambient saturation spread.
  - Android post stack is now tonemapping only: FXAA and vignette are
    disabled at every preset (both are full native-resolution passes;
    high-DPI panels hide the aliasing). Android sky faces drop to
    32/48/64 px with refresh intervals 1.5/1.0/0.8 s, halving the default
    preset's periodic CPU rebuild hitch, and High volumetric steps drop
    8 -> 6. The orbit camera and touch overlay now compare-before-write,
    and the HUD clock/health/chat labels format only when their displayed
    value changes.
  - Release metadata bumps `versionCode` to 31 (`versionName 0.1.0`).
    Device verification still needs a fresh v31 screenshot/log/FPS: the
    shadow complaint could not be reproduced in Termux (no device or
    logcat), so the fixes above target the confirmed double-shadow defect,
    cascade texel size, and the audited GPU/CPU hot paths.
- v32 font replacement: the engine's embedded default font (FiraMono) is
  replaced by Baloo 2 for all UI text. The five static faces from the
  supplied font folder (Regular/Medium/SemiBold/Bold/ExtraBold, family
  "Baloo 2", Vietnamese coverage verified) are bundled under
  `assets/fonts/` and loaded through the asset server into `AppFonts`
  (`src/fonts.rs`, mirroring `BootLogoHandle`). Installing the loaded
  Regular face into the default font slot (`AssetId::default()`) is the
  engine-supported override, so every existing `TextFont` (all use the
  default font source) renders in Baloo 2 with no call-site changes; a
  failed load leaves the embedded font in place. The other weights stay
  loaded in `AppFonts` for later per-weight use. This supersedes the
  earlier "engine's built-in default font" notes. Release metadata bumps
  `versionCode` to 32 (`versionName 0.1.0`).
- v33 correction of the v32 font install (device report: all text lost):
  replacing the asset inside the default font slot does not work in Bevy
  0.20.1. `load_font_assets_into_font_collection` registers faces keyed by
  asset id and only processes ids it has not seen, so a clone inserted
  under the already-registered default id is never registered; it also
  carries an empty `alias`, and layout resolves handles through that
  alias, so every default-sourced text node resolved to an empty family
  and rendered nothing. The fix never touches the default slot:
  `assign_app_font` rewrites every default-sourced `TextFont` to an
  explicit `FontSource::Handle(AppFonts.regular)` once the face is loaded
  and its alias is set (registration complete). Nodes spawned before
  assignment keep rendering in the embedded font, so text is visible in
  every state — explicit handle, embedded fallback, or failed load. Unit
  tests cover default-source detection and the rewrite. Release metadata
  bumps `versionCode` to 33 (`versionName 0.1.0`).
- v34 device-feedback pass (font weight, blurry High sky/shadows, dark
  image, invisible volumetric light; Android volumetric fog and High Gaussian
  shadow filtering below are superseded by v44, which disables volumetric fog
  and uses `Hardware2x2` at every Android preset):
  - The default UI face is now Baloo2-**Medium** instead of Regular:
    Regular thins out at small HUD sizes on device; Medium stays legible.
    Assignment still goes through explicit handles (`AppFonts.medium`).
  - Sky face sizes are no longer shrunk on Android: 32/64/96 px on every
    platform (Android was 32/48/64, which made clouds visibly blurred
    even on High). Android rebuild intervals become 1.5/1.2/0.8 s to
    budget the larger faces.
  - Shadow filtering follows the preset on Android: Hardware2x2 on
    Low/Medium, Gaussian (component removed) on High, so the preset users
    pick for shadow quality gets the smoother 9-tap filter.
  - Overall exposure rises by +0.45 stops (default `Lighting.exposure`):
    the v31 ratio fix was correct but the result read too dark on device.
  - Volumetric light is strengthened and raymarched from Medium up on
    Android (Medium 6 steps, High 12, was 0/6): scattering 0.14 -> 0.22,
    light gain 5.3 -> 9.0 (in-scattering ~0.015/m, ~2.7x the v31 value;
    noon extinction ~0.0017/m still keeps >85% background on the worst
    ray), jitter 0.5 -> 0.25 for crisper shafts. Release metadata bumps
    `versionCode` to 34 (`versionName 0.1.0`).
- v35 painted skies/textures from freestylized.com (user-supplied source):
  - Downloads (royalty-free license per the asset pages, free for
    commercial and non-commercial use): Skybox 05 (sunny morning),
    Skybox 81 (golden hour) and Skybox 85 (night) 2K packs, plus the
    Grass 01 1K PBR set. The sky pages note generation disclosure
    ("Gen AI used combined with Traditional Painting Methods... For
    reference only"); the stated license is royalty-free either way.
  - The 2048x1024 equirect skies are converted offline to stacked
    cubemap PNGs (512 px faces, order +X,-X,+Y,-Y,+Z,-Z, sampled with the
    same `cubemap_direction` convention as the procedural sky) under
    `assets/skybox/{day,dusk,night}.png`; grass color/normal maps are
    downscaled to 512 px under `assets/textures/`.
  - `apply_lighting` picks the painted cubemap for the current
    `SkyPhase` (night >= 0.5, else twilight >= 0.4, else day) once
    `install_free_skies` has converted the loaded asset; phases whose
    painted sky is missing/malformed keep the procedural sky, and the
    procedural rebuild is skipped entirely while a painted sky is in
    use. Flat Terrain's floor uses the grass PBR maps (white base color,
    same 8-stud tiling); Baseplate keeps the procedural stud grid.
  - Release metadata bumps `versionCode` to 35 (`versionName 0.1.0`).
- v36 boot splash animation follows the referenced "scale + fade" style
  (logo pops, then zooms away): `boot_logo_transform` pops the boot
  artwork in from 0.7x with an ease-out-back overshoot and fade-in over
  0.45 s, holds, then zooms to 1.45x while fading out over the last
  0.5 s of `boot_secs`; the existing black-overlay crossfade then hands
  over to the loading screen. Release metadata bumps `versionCode` to
  36 (`versionName 0.1.0`).
- v38 graphics API selection (OpenGL ES / Vulkan) in the pause menu:
  `GraphicsApiSetting` cycles Auto -> Vulkan -> OpenGL ES; the choice is
  persisted to `graphics-api.txt` (app external files dir on Android,
  user config dir elsewhere) and read in `main()` before the render
  plugin is built, because wgpu backends are fixed at creation — changes
  apply on the next launch and the button/chat line say so. Explicit
  preferences override the platform defaults in `platform_backends`;
  Auto keeps them (GLES on Android/Linux, DX12 on Windows). On Android
  the GLES shader patches and constrained limits stay in place under
  Vulkan too (harmless there, and they keep one code path). Release
  metadata bumps `versionCode` to 38 (`versionName 0.1.0`).
- v39 full UI/UX pass (device report: the Settings section could not be
  found; the v44 redesign keeps this layout/compact-row/motion behavior and
  supersedes the palette/radius look): the Settings page overflowed the pause panel on short landscape
  screens and its tail (including Graphics API) was clipped away. The
  pause menu is redesigned around chunky rounded tokens (24 px panel,
  12-14 px buttons, >=42 px touch targets in normal mode, 38 px compact
  rows under 400 px window height), an orange accent for the primary
  action/selected tab/setting values, and balanced Settings columns
  (GRAPHICS: Quality/Graphics API/Tone Mapping; WORLD & CONTROLS: Time/
  Day Cycle/Sensitivity/Invert Y) so every setting fits the short
  landscape panel. Motion follows a playful personality: the panel pops
  in with an ease-out-back overshoot (280 ms) and tab pages slide in
  from the right (220 ms ease-out). HUD pills/hotbar/chat get the same
  larger radii and the touch overlay gets higher-contrast fills/borders.
  Release metadata bumps `versionCode` to 39 (`versionName 0.1.0`).
- v40 baseplate prototype texture: the supplied
  `/sdcard/project/prototype.png` (1024x1024 dark-gray 8x8 checker with
  tile seams, seamlessly tileable) is bundled downscaled to 512 px as
  `assets/textures/baseplate.png` and used for the Baseplate floor with
  a white base color at the usual 8-stud tiling (each texture repeat
  covers 8 studs, so checks land at 1-stud scale), replacing the
  procedural tinted grid for that template. Flat Terrain keeps the
  grass PBR maps. Release metadata bumps `versionCode` to 40
  (`versionName 0.1.0`).
- v41 stylized models replace the cuboid vegetation/rocks: tree canopies
  and rocks are now flat-shaded low-poly displaced spheres and trunks
  are tapered 8-sided prisms (deterministic per-vertex jitter, same
  sizes/colliders as before). Downloaded FreeStylized royalty-free
  props (Barrel M3, Stone Bench 01; FBX converted to glTF off-device
  with assimp, textures downscaled to 512 px and metallic/roughness
  packed) are scattered deterministically over Flat Terrain via
  `WorldAssetRoot` scenes with cuboid colliders sized from the measured
  bounds. The site has no rigged character/tree models, so the R6
  avatar (already corner-rounded) and the procedural trees/rocks stay;
  props are the downloaded-model newcomers. Release metadata bumps
  `versionCode` to 41 (`versionName 0.1.0`).
- v42 CC0 stylized models replace the remaining procedural models:
  - Nature: Quaternius Ultimate Nature Pack (CC0, opengameart.org mirror)
    BirchTree 1/2 and PineTree 1 for trees and Rock 1/2 for rocks, bundled
    as glTF scenes in `assets/models/nature/` (Z-up FBX sources rotated
    -90 deg about X on the root node at conversion time). Trees keep a
    trunk-only collider so the player can walk under the canopy.
  - Character: KayKit Adventurers `Rogue_Hooded.glb` (CC0, Kay
    Lousberg; GitHub mirror of the free pack) in
    `assets/models/character/rogue.glb`. It replaces the R6 cube model
    once loaded (the R6 parts stay as fallback until then and are
    despawned after), is scaled 0.82 to the 1.4 m collider and rotated
    180 deg to face -Z like the camera. An `AnimationGraph` is built from
    the named clips Idle/Walking_A/Running_A/Jump_Idle and switched by
    speed/grounding, attached to the loader-spawned `AnimationPlayer`.
  - All sources are CC0 (public domain): free for commercial use, no
    attribution required (credited here anyway).
  - Release metadata bumps `versionCode` to 42 (`versionName 0.1.0`).
- v43 fixes after the v42 device report (oversized models, frozen
  character, missing FPS display):
  - The character scene was spawned but never parented to the player
    model, so it stayed at the world origin while the player moved away;
    it is now added as a child of `PlayerModel`. The animation graph is
    attached to every `AnimationPlayer` under the scene (not just the
    first), and the driver restarts after each attach.
  - Tree/rock scales drop to 0.45..0.7 / 0.5..0.9 (the Quaternius trees
    are ~3.6 m at scale 1) and the world is renamed from Flat Terrain to
    **Forest** (enum variant `TemplateId::Forest`), with 40 trees and
    14 rocks instead of 26/12.
  - The HUD gains a small top-right FPS chip (`DisplayingFps`), updated
    from real frame time with exponential smoothing at 4 Hz so the text
    entity is only touched when the rounded value changes.
  - Release metadata bumps `versionCode` to 43 (`versionName 0.1.0`).
- v44 audit pass (P0 SDK/signing/licensing, P1 docs/CI, P2 security/design,
  P3 Android lighting performance and UI redesign):
  - **Android minSdk 31** (was 28) to match Bevy 0.20.1 `GameActivity`'s API 31
    runtime floor; `targetSdk`/`compileSdk` stay 36, `versionCode` is 44 and
    `versionName` `0.1.0`. CI `cargo ndk` now uses `-P 31`, and GitHub Actions
    are updated (`checkout@v7`, `setup-java@v6`, `upload-artifact@v7`,
    `download-artifact@v8`, `cache@v6`, `setup-android@v4`,
    `Swatinem/rust-cache@v2.9.3`, `dtolnay/rust-toolchain@v1` with
    `toolchain: stable`).
  - **Release signing**: a dedicated release keystore (PKCS12, RSA 4096, alias
    `studlume`, CN/OU/O=StudLume, C=US, 10000 days, SHA-256 fingerprint
    `BF:B9:32:B4:32:AC:CE:FD:E6:7D:42:0A:04:54:72:95:78:B7:76:57:E1:9E:39:8D:BC:69:5E:AA:17:D8:81:B1`)
    was generated outside the repository and its four values are registered as
    GitHub Actions secrets, so release builds are signed with it. (The
    debug-key fallback mentioned in the original v44 note was removed in v47.)
  - **Licenses**: added `LICENSE-MIT`, `LICENSE-APACHE` (matching Cargo.toml
    `license = "MIT OR Apache-2.0"`) and `assets/fonts/OFL.txt` for Baloo 2.
    Added `docs/ASSETS.md` inventorying every bundled asset's source, license
    and processing; added root `SECURITY.md` (supported version, private
    reporting, scope, offline/no-permission posture).
  - **Lighting performance (Android)**: the v43 device report still had Low
    below 40 FPS, Medium below 30 FPS and High below 20 FPS. Android now
    renders LDR only (removed the runtime HDR probe and `Hdr` insertion from
    `src/android_gles.rs`; PBR in-shader tone mapping/color grading remain),
    disables volumetric fog at every preset (0 steps; camera `VolumetricFog`
    and sun `VolumetricLight` are never inserted), caps shadow maps at
    512/1024/1024 px with 1/1/2 cascades over 30/40/56 m (first bounds
    20/16/18 m), and uses `Hardware2x2` shadow filtering at every preset.
    Bloom, SSAO, vignette and FXAA stay off on Android at every preset;
    ambient particles drop to 14 on Android (36 desktop). Desktop budgets are
    unchanged (512/1024/2048 px, 1/2/4 cascades, 35/50/90 m, Gaussian filter,
    8/16/28 volumetric steps). This supersedes earlier Android HDR insertion,
    Android volumetric-fog/High-Gaussian-filter statements (v30/v31/v34) and
    stale early-lighting numbers above.
  - **UI redesign**: shared deep-navy glass + warm amber palette in
    `src/ui/mod.rs` (linear-gradient glass surfaces, amber-gradient brand
    accents, warm-tinted borders, soft `BoxShadow`s, amber `Outline` focus
    glow, tactile hover/select/press scales 1.02/1.03/0.96), restyled HUD
    top-bar capsules, chat box, bottom dock/hotbar, touch joystick/JUMP
    overlay and pause panel/tabs/cards. All v39 layout constants, compact
    short-landscape Settings rows, controls, observers and
    duplicate-component-free bundle tests are preserved. This supersedes the
    v39 palette/radius look while keeping its layout and motion behavior.
  - **P2 design only**: `docs/MULTIPLAYER_EDITOR.md` documents a
    host-authoritative multiplayer and world-editor architecture. No network
    or editor code is implemented; the app remains offline with no Android
    permissions.
  - **Still pending**: device FPS and visual verification of v44 still need a
    fresh device log/screenshot/FPS (the launcher icon item was resolved in
    v46).
- v45 graphics optimization campaign, phase P0 (benchmark mode):
  - Added `src/benchmark.rs` (`BenchmarkPlugin`, `BenchmarkRun`,
    `BenchmarkControls`, `SCENARIOS`, `summarize_frame_times`). A one-shot
    cold-launch run on the Baseplate world keeps the camera, player, physics,
    animation and lighting systems running while locking player input and
    cycling through 7 scenarios: `baseline`, `no_ui`, `no_shadows`,
    `no_day_night`, `sky_static` (forced procedural sky, refresh frozen),
    `sky_refresh` (forced procedural sky, normal refresh) and `all_off`.
    Each scenario resets Medium quality, 14:00 clock, default day-cycle speed,
    player spawn and a snapped camera, discards 1.5 s warmup, then samples
    6.0 s of `Time<Real>` frame deltas; results log frames, seconds, average
    FPS, 1% low FPS, p99 ms and max ms, and the app exits after the last
    scenario. Results go to `benchmark-results.log` and `rust-crash.log` on
    Android (reset per run), stdout on desktop.
  - Triggering: Android launch extra `studlume_benchmark` forwarded from
    `LauncherActivity` to `MainActivity`, which writes `benchmark.txt` in the
    app-specific external files directory before `super.onCreate`; Rust
    consumes and deletes it on entering `Playing` (force-stop first; a hot
    relaunch logs that the extra was ignored). Desktop uses
    `STUDLUME_BENCHMARK=1`.
  - Wiring: `src/lib.rs` registers the module/plugin; `src/lighting/mod.rs`
    honors `BenchmarkControls` for shadows, day/night clock advance, forced
    procedural sky and refresh timer; `src/player/mod.rs` keeps the blob
    shadow hidden when benchmark shadows are off; `src/input/mod.rs` ignores
    all input while a run is active; `src/ui/mod.rs` blocks pause/keyboard
    toggles, menu actions and hotbar clicks mid-run; `src/ui/touch.rs` hides
    the touch overlay when benchmark UI is off. `src/ui/hud.rs`'s `HudRoot`
    is set to `Display::None` by the benchmark for the `no_ui` scenarios.
  - Added `docs/GRAPHICS_OPTIMIZATION.md` with the P0–P4 plan, exact files
    per phase, benchmark procedure and target-device result table; P1–P4 are
    not implemented until P0 results are recorded from the device.
  - Release metadata bumps `versionCode` to 45 (`versionName 0.1.0`).
- v46 launcher icon replacement:
  - Replaced every launcher density (`mipmap-{mdpi,hdpi,xhdpi,xxhdpi,xxxhdpi}`)
    `ic_launcher.png` and `ic_launcher_round.png` with the user-supplied
    `/sdcard/project/icon.png` (1024x1024 RGB), Lanczos-downscaled to 48, 72,
    96, 144 and 192 px and saved as optimized RGB PNGs. Both square and round
    entries use the same full-bleed artwork, matching the previous icon
    convention; Android launchers apply their own mask.
  - Updated the icon row in `docs/ASSETS.md` and cleared the pending icon item.
  - Release metadata bumps `versionCode` to 46 (`versionName 0.1.0`).
- v47 review fixes (launcher icon, benchmark correctness/thermal mitigation,
  release signing policy, security version metadata, target-GPU validation):
  - **Launcher icon** replaced again from the newer user-supplied
    `/sdcard/project/icon_app.png` (1024x1024 RGB PNG, a distinct image from
    the earlier `icon.png`): all ten `mipmap-*/ic_launcher*.png` resources
    were regenerated by Lanczos downscaling to 48/72/96/144/192 px as RGB
    PNGs; `docs/ASSETS.md` now records `icon_app.png` as the source.
  - **Benchmark renamed and corrected**: P0 is now a frame-time benchmark,
    not "GPU profiling". `src/benchmark.rs`, `src/lib.rs`, `README.md` and
    `docs/GRAPHICS_OPTIMIZATION.md` state that it measures end-to-end
    `Time<Real>` frame deltas; logs emit `metric=frame_delta_e2e
    gpu_time=not_measured`. `log_render_diagnostics` now records adapter
    name/vendor/device/driver and wgpu timestamp-query feature support, and
    benchmark logs include a `BENCH DEVICE` line. wgpu's Android GLES backend
    does not expose `TIMESTAMP_QUERY`, so no isolated GPU-time value is
    claimed or fabricated.
  - **Thermal safeguards**: added a 10 s low-load cooldown
    (`BenchmarkControls::thermal_idle`: UI, shadows, day/night and sky
    refresh off) before every scenario, best-effort `/sys/class/thermal` and
    battery temperature logging at start/pre/post/end, an eighth
    `baseline_recheck` scenario, and a `BENCH DRIFT` comparison that flags
    `suspect=true` when baseline FPS drifts by at least 5%. `MainActivity`
    holds `FLAG_KEEP_SCREEN_ON` during the ~2 min 23 s run. Thresholds and
    tests cover temperature parsing, drift math and the new scenario.
  - **Release signing hardened**: removed the debug-key fallback from
    `android/app/build.gradle`; release signing is configured only when all
    four `STUDLUME_*` environment variables are non-empty, and Gradle fails
    any release task if signing is missing (`assembleDebug` yields a
    development artifact). CI validates the decoded keystore alias,
    passwords and expected release certificate SHA-256 fingerprint before
    building, verifies the built APK signer with `apksigner`, and gates the
    GitHub Release job on a verified release-signed artifact. If the release
    secrets are missing, CI emits explicit warnings, builds
    `assembleDebug`, uploads `StudLume-0.1.0-arm64-v8a-development.apk`, and
    skips publishing; the release job also refuses any `*-development.apk`.
  - **SECURITY.md** supported-version table updated to `versionCode 47` and
    its security posture documents the no-fallback signing/development
    artifact policy.
  - **Target-GPU GLES shader validation** remains pending: `src/android_gles.rs`
    unit tests pass in CI, but compiling the patched shaders on the target
    Redmi Note 12S / Mali-G57 MC2 requires a cold device launch and
    `rust-crash.log` evidence (`RENDER adapter ... backend=Gl`, both
    `RENDER ... patched for GLES` lines, `FRAME` progress, no shader compile
    errors), documented in `docs/GRAPHICS_OPTIMIZATION.md`. No target device
    or adb is available in the development environment, so this is
    explicitly not claimed as verified.
  - Release metadata bumps `versionCode` to 47 (`versionName 0.1.0`).
- v48 splash/boot/loading screens from the Alight Motion scene `SBLS.xml`
  (`/sdcard/project/SBLS.xml`, `SplashBootLoadingScreens`, 1080x2400,
  `totalTime=2257` ms, 120 fps):
  - **Splash timeline** (`src/loading/mod.rs`): the boot state now plays
    the XML scene over its exact 2.257 s duration. Layer timings and keyframes
    are taken from the XML: background 0–2007 ms; SL monogram 0–2083 ms at
    XML centre (590,1085), size 365.384x319.373; `StudLume` wordmark
    375–2120 ms at (580,1480), size 807.219x242.913, with scale keyframes
    (379: 0, 522: 0.505439/0.473421, 646: 1.015834/1.173087, 667:
    1.015834/1.008591) and opacity (379: 0, 522: 0.4, 667: 1); yellow disc
    (`#ffffe315`) 0→600 px at 1391 ms→1500 px at 1494 ms from 1287 ms;
    white disc (`#fffffdfa`) 0→600 px at 2116 ms→1500 px at 2219 ms from
    2012 ms; black overlay 1 at 4 ms→0.3 at 54 ms→0 at 129 ms. Every
    keyframe segment uses the XML `cubicBezier 0.42 0 0.58 1` (`ease-in-out`)
    easing, solved numerically in `ease_in_out_bezier`. Draw order
    (bottom→top) follows the XML element order (first = back): background,
    SL monogram, wordmark, yellow disc, white disc, black overlay. The discs
    therefore wipe over the logo layers — the white disc's 600 px waypoint at
    2116 ms just covers the wordmark glyph bounds and the logo trims at
    2083/2120 ms are hidden underneath it — and the black overlay is the
    topmost layer, fading out over the first 129 ms. The final frame is a
    full-white field.
  - **Landscape adaptation**: the splash scene itself is authored for
    portrait, while the app starts portrait and rotates to sensor landscape
    for gameplay (v51; supersedes the v48 landscape-only default).
    `splash_layout` uses `unit = min(window.x, window.y)/1080` for element
    sizes, cover-fits the background, centres the monogram and discs at 35%
    height and the wordmark at 73% height in landscape windows (matching the
    supplied 2400x1080 loading artwork), and maps XML fractional positions
    in portrait windows (clamping the wordmark gap at peak pop scale). Disc
    radii scale by the XML radius ×
    `max(1500*unit, farthest-corner distance + margin) / 1500` so the final
    white disc always covers any aspect ratio. The six layers are Bevy UI
    child nodes updated per frame (`Node` left/top/width/height, scaled
    wordmark node, disc `BorderRadius::MAX`, `ImageNode`/`BackgroundColor`
    alpha); there is no text or font in the splash. A unit test checks the
    six child layers match the XML draw order.
  - **Flow**: splash ends (or is skipped with tap/click/Space/Enter after
    `skip_after_secs`) on a full-white frame, then switches to `Loading`
    with a white `FadeMode::In` so the loading artwork is revealed from
    white. `FadeMode` now carries a `Color` for both `Out` and `In`
    transitions. Loading enters with `loading_landscape.png` (2400x1080) or
    `loading_portrait.png` (1080x2400) chosen by window aspect, switches
    the handle on the single `LoadingBg` image node, cover-fits it, waits
    for the active image's asset load state plus `min_loading_secs`, and
    then uses the existing black fade out to `Playing`. Asset wait for the
    splash is capped at 1 s and the loading wait by `timeout_secs` (10 s).
    `BootConfig` keeps `boot_secs = 2.257`, `skip_after_secs = 0.7`,
    `fade_secs = 0.5`, `min_loading_secs = 0.7`, `timeout_secs = 10.0`; the
    old `use_full_logo` toggle was removed with the old artwork.
  - **Assets** (`docs/ASSETS.md`): copied five supplied files from
    `/sdcard/project/boot/` unchanged into `assets/studlume/` as
    `splash_background.png` (background.png), `splash_sl.png` (SL.png),
    `splash_text.png` (text.png), `loading_landscape.png` (boot2.png) and
    `loading_portrait.png` (boot1.png); removed the obsolete
    `boot_logo.png`/`boot_logo_small.png`. The supplied `cube*.png` and
    `particles*.png` masters are not referenced by the XML or bundled.
  - **Tests** (`src/loading/mod.rs`): unit tests cover the cubic-Bézier
    easing, every XML keyframe/trim point, portrait XML layout and
    landscape/aspect coverage (including the final white disc covering all
    corners), the six-layer splash and one-artwork loading screen structure
    with no text, and default config timings. Tests run in CI (local Termux
    cannot link the Bevy test binary).
  - Release metadata bumps `versionCode` to 48 (`versionName 0.1.0`).
- v49 launcher icon replacement:
  - Replaced all ten `mipmap-*/ic_launcher.png` and `ic_launcher_round.png`
    resources from the supplied `/sdcard/project/icon.png` (1024x1024 RGBA
    PNG, fully opaque; orange particle background with the yellow SL tile
    and `StudLume` wordmark matching the splash artwork, distinct from the
    v47 `icon_app.png` source). Flattened to RGB and Lanczos-downscaled to
    48/72/96/144/192 px; square and round entries remain identical
    full-bleed artwork.
  - `docs/ASSETS.md` records `/sdcard/project/icon.png` as the icon source.
  - Release metadata bumps `versionCode` to 49 (`versionName 0.1.0`).
- v50 Roblox-inspired Home page, Discover search and launcher icon refresh:
  - **Startup flow** is now `Boot -> Loading -> Home -> Playing`.
    `AppState::MainMenu` and the old main-menu code were removed; the
    `Home` state and `HomePlugin` (`src/home/mod.rs`) are registered in
    `src/lib.rs`. Benchmark launches still skip Home: `loading::update_loading`
    calls `post_loading_state(benchmark::benchmark_requested())`, where the new
    non-consuming `benchmark::benchmark_requested()` reads the environment
    variable or Android trigger file without deleting it until entering
    `Playing` consumes it through `take_benchmark_request()`.
  - **Home layout** follows the user-supplied `/sdcard/project/template.png`:
    an orange header (`#FF9003`, rounded bottom corners, subtle confetti)
    carries the reused `splash_text.png` wordmark on the left and an offline
    status pill plus circular avatar on the right; the cream body (`#FFFDF9`)
    has a left nav rail (`Trang chủ` / `Khám phá` / `Hồ sơ`) whose active tab
    is a yellow (`#FFE04E`) thick-ink card. Content cards use the chunky
    ink-outlined paper/beige game-card look from the supplied
    `homepage/gamecard.png` and `homepage/search.png` references. All buttons
    are Bevy UI `Button` + `ActivateOnPress` + `Hovered` widgets styled by the
    shared `ButtonColors` / `style_buttons` system.
  - **Trang chủ**: a full-bleed featured hero card with the selected world's
    artwork centre-cropped to cover (`HeroImage`, `cover_source_rect`,
    `update_hero_crop` after `UiSystems::Layout`) behind a bottom dark scrim,
    category/tagline/description and a `Chơi ngay` call to action, plus three
    selectable world cards (Baseplate, Forest, Obby). Selecting a card updates
    the hero and selection.
  - **Khám phá**: a `search.png`-styled search bar with a real focusable
    `bevy_ui_widgets::TextInput` + `EditableText` (`HomeSearchBar`,
    `TextLayout::no_wrap()`, custom `TextCursorStyle`). Typing live-filters the
    three larger world cards by case-insensitive substring over name,
    category, tagline and description (`filtered_worlds`); only the result grid
    (`HomeDiscoverResults`) is rebuilt, so the focused input (and Android
    keyboard) survives filtering. An empty query keeps all worlds; no matches
    show the Vietnamese empty-state card. `HomeSearchPlaceholder` toggles with
    the query.
  - **Hồ sơ**: a local creator profile card, the currently selected world,
    quick control hints and an offline-play note (no fabricated currency or
    player statistics).
  - **Play action**: `on_home_action` handles `Activate` events. `OpenTab`
    and `SelectWorld` update `HomeTab` / `HomeSelection`; `Play(id)` emits
    `LoadTemplate(id)` only when `CurrentTemplate.0 != id`, then requests the
    black fade to `AppState::Playing` when `FadeState` is idle (ignored while
    a fade is running). `handle_load_template` still processes the message
    during Home (world swap, respawn and camera snap happen behind the fade).
    Virtual time stays paused on Home; entering `Playing` resumes it.
    Opening Home resets the tab, selects `CurrentTemplate` and clears the
    search query (`reset_home_state`, chained before `spawn_home`).
  - **Artwork**: `tools/gen_home_assets.py` deterministically generates all
    Home artwork into `assets/studlume/home/`: three 640x400 RGBA world
    thumbnails/heroes, a 256x256 RGBA avatar and seven 64x64 white-on-
    transparent icons (`icon_home`, `icon_compass`, `icon_profile`,
    `icon_play`, `icon_check`, `icon_star`, `icon_search`), all original
    project art under MIT OR Apache-2.0 (inventoried in `docs/ASSETS.md`).
  - **Launcher icons**: all ten `mipmap-*/ic_launcher.png` and
    `ic_launcher_round.png` resources were regenerated from the refreshed
    `/sdcard/project/icon.png` (1024x1024 RGB PNG, SHA-256
    `328bc0df1ab7558988b0a9e7d3b09242a933a9784a8bd6f6cab0bbd14f9ecdc9`),
    Lanczos-downscaled to 48/72/96/144/192 px as RGB PNGs; square and round
    copies remain identical full-bleed artwork.
  - **Tests**: unit tests cover Home layout metrics, world copy matching
    `TemplateRegistry`/`TemplateId`, bundled artwork formats, `cover_source_rect`
    crops, Discover filtering/placeholder/result rebuild/empty state and input
    survival, `HomeAction` tab/selection/Play gating (including no duplicate
    `LoadTemplate` for the current template and idle-gated fades), Home state
    reset, the Home/Playing loading destination, and the non-consuming
    benchmark request check. Termux cannot link Bevy test binaries locally, so
    they run in CI.
  - Release metadata bumps `versionCode` to 50 (`versionName 0.1.0`).
- v51 bug-fix release (splash/loading, portrait Home, corrupted button font):
  - **Splash/loading timeline (bug 1)**: `update_boot` and `update_loading`
    previously measured `Time<Real>::elapsed()` differences and `update_fade`
    consumed the raw `Time<Real>::delta_secs()`, so a multi-second first
    Android frame (surface setup, GLES shader/pipeline compilation) could
    jump the timeline straight past the 2.257 s splash, 0.7 s loading
    minimum and 0.5 s fades before any frame presented. The v50 device log
    `/sdcard/project/log/rust-crash.log` shows startup stalling in the first
    frames: `SPLASH start waited_ms=251 assets_ready=true`, `FRAME 2`,
    `FRAME 3`, then `JAVA onPause` with no `SPLASH done`/`STATE Loading` and
    no `FRAME 30`, with repeated wgpu-hal GLES `D2 rather than D2Array`
    heuristic errors while the one-cascade shadow map was bound. Timelines
    now skip the same-frame `OnEnter` delta and accumulate
    `capped_timeline_step(dt)` clamped to 0..0.1 s per frame (non-finite
    deltas ignored), while only the splash-asset wait and loading asset
    timeout accumulate raw real deltas; a unit test feeds 5 s frames and
    proves the splash still spans many frames. `FRAME` logs now include
    `dt_ms` for the first ten frames (then every 30 up to 300), stalled
    frames >= 250 ms log `STALL frame=<n> dt_ms=<ms>` (up to 40), and the
    known harmless GLES shadow-view heuristic error is filtered from the
    crash-log capture layer so actual milestones stay readable.
  - **Portrait boot/loading/Home (bug 2)**: `MainActivity` defaults to
    `sensorPortrait` (LauncherActivity remains `sensorLandscape`). Rust calls
    `MainActivity.setStudLumeOrientationPortrait(boolean)` via JNI on the
    Android main thread (`ANDROID_APP.run_on_java_main_thread`, `jni = "0.22"`):
    portrait on entering `Boot`, `Loading` and `Home`; `sensorLandscape` on
    entering `Playing` and `Paused`. Config changes are handled in place, so
    no Activity/native recreation occurs. Home computes `HomeLayout.portrait`
    (`window.y > window.x`); portrait stacks a horizontal top tab bar above
    the page, stacks the hero above full-width world cards, uses 132 px
    portrait thumbnails, and stacks Discover/Profile columns. A window-size
    change larger than 1 logical px despawns and respawns the whole Home tree
    (`last_window_size` in `HomeViewState`). The compact rule uses
    `x < PORTRAIT_COMPACT_MAX_WIDTH (1200)` for portrait windows so the
    1080x2400 template reference stays compact; unit tests cover portrait
    layout and resize detection.
  - **Corrupted font on buttons (bug 3)**: root cause was `UiTransform.scale`
    on text-bearing nodes in Bevy 0.20.1 (glyph quads scaled without the
    glyph metadata). Removed `button_scale` and all node scaling from
    `style_buttons` (colour/border/outline feedback remains), made the touch
    JUMP button colour-only while held, and replaced the pause panel's
    `ease_out_back` scale pop with a translation-only 14 px slide
    (`pause_panel_offset`, 280 ms). Decorative rotations are unchanged.
    `style_buttons_changes_colours_without_scaling_text_nodes` asserts
    `UiTransform.scale == Vec2::ONE` while hovered+pressed.
  - Release metadata bumps `versionCode` to 51 (`versionName 0.1.0`).
- CI (`.github/workflows/android.yml`) builds the cdylib with
  `cargo ndk -t arm64-v8a -P 31 ... build --release --lib` against NDK
  27.2.12479018, then runs `./gradlew assembleRelease`. Tagging `v*`
  publishes a GitHub Release with the APK attached as
  `StudLume-<versionName>-arm64-v8a.apk`. Pushing `main` publishes
  `v<versionName>` at that commit; when that release already exists (a fix
  rebuild with the same `versionName` and a higher `versionCode`), the job
  uploads the new APK with `--clobber` and removes any other `.apk` assets
  from the release, so the release always carries only the current APK name.
  Release signing is strictly release-keystore only (v47): CI validates the
  keystore and certificate fingerprint, verifies the signed APK, and never
  publishes a debug-signed artifact. Missing secrets produce warning-annotated
  development builds (`StudLume-0.1.0-arm64-v8a-development.apk`, artifact
  `studlume-apk-development`) and skip the release job. Signing inputs come
  from environment variables in `android/app/build.gradle`; no keystore is
  committed to the repository.
- The current release is `v0.1.0` (`versionName "0.1.0"`,
  `versionCode 52`), matching the Cargo package version `0.1.0`, with APK
  asset `StudLume-0.1.0-arm64-v8a.apk`. The earlier `v0.0.1` and `v0.0.11`
  releases/tags and the old `studlume-0.1.0-v18.apk` asset were removed so
  `v0.1.0` is the only published build.

- Paper-&-ink UI redesign (after v51; ships in v52): Home, the gameplay
  HUD, the pause menu and the touch overlay now share one warm paper & ink
  system defined in `src/ui/mod.rs` (paper `#FFFDF9`, ink `#1F1A16`, beige
  `#F3E8D6`, brand orange `#FF9003`, selection yellow `#FFE04E`; deep orange
  `#A03C00` for small accent text on paper so it keeps >5:1 contrast).
  This supersedes the v44 deep-navy glass + amber gradient/glow/shadow
  palette and the v50 Home confetti/chunky-shadow/card-in-card framing:
  surfaces are flat fills with crisp ink (Home/pause) or hairline warm
  (HUD) borders, feedback is colour/border only, and the decoration
  (header confetti, card confetti strips, layered offset shadows) is gone.
  Home keeps its portrait layout, metrics, Vietnamese copy, search and
  play/selection behaviour; the hero is now a single clipped panel instead
  of an outer frame around an inner bordered panel, and Discover cards are
  single flat cards. HUD panels are translucent warm ink; the selected
  hotbar slot uses a deep-brown fill with a yellow border so its cream
  label stays readable. All user-facing copy is Vietnamese now (pause
  tabs/actions/settings, touch "Nhảy", chat authors/messages, template
  descriptions, hotbar items `Kiếm`/`Khối`/`Bóng`/`Cờ`); engine value
  labels stay as-is (`Low`/`Medium`/`High`, `ACES`, `Vulkan`/`OpenGL ES`,
  FPS, `1.0x`), while toggles read `Bật`/`Tắt` and the graphics API reads
  via `graphics_api_display` ("Tự động (khởi động lại)", ...). Behaviour,
  layout constants (hotbar geometry, `TOP_BAR_HEIGHT = 56`, pause
  two-column threshold 640), animation offsets (panel 14 px/280 ms, tab
  16 px/220 ms, translation only) and the duplicate-component bundle
  tests are preserved. Splash/loading visuals are untouched. Device
  visual verification is still pending (no device/adb locally).
- v52 device-log fixes (build-50 `rust-crash.log`, 2026-12-25; no panic in
  the log — the run reached splash frames 1-3, then `onPause`/`onStop` with
  `finishing=false`, i.e. a clean background exit before gameplay):
  - **Launcher lock-out**: `LauncherActivity` counted every launch that
    never reached gameplay toward its 2-attempt crash limit. Backing out
    during splash/loading twice (or an Android background kill) therefore
    locked the user into the error screen, and because `SharedPreferences`
    survive APK updates, a counter stuck on v50 blocked v51 too (log tail:
    bare `LAUNCHER (versionCode 50)` / `(versionCode 51)` headers with no
    `attempt=` line after them). Fixes: reset attempts when the installed
    `versionCode` changes; before blocking, check the logs for an actual
    crash (`RUST PANIC`/`FATAL SIGNAL` after the last `START`, or a fresh
    `java-crash.log`) and reset instead when the previous exit was clean;
    log `LAUNCHER error-screen ...` when blocking so the sequence stays
    explainable. A genuine crash loop still blocks after 2 attempts.
    Follow-ups from the same audit: builds before v52 never wrote the
    stored version key, so an absent key with a non-zero counter also
    counts as "old build" and resets; `getExternalFilesDir` may return
    null and is now guarded where the alive marker is read; and because
    `LauncherActivity` is `singleTop`, tapping the app icon while the
    error screen is up now re-runs the forward check via `onNewIntent`
    instead of leaving the stale screen untouched.
  - **Crash-log noise**: the wgpu-hal GLES view-dimension heuristic ERROR
    fired 7 times in the short build-50 log (plus OIT/SSAO capability
    warnings and winit Android TODO warnings). The capture layer now
    filters all of them via `KNOWN_LOG_NOISE`/`is_known_log_noise`
    (substring match on message and fields, unit-tested with the verbatim
    device messages); real errors/panics are never matched.
  - Release metadata bumps `versionCode` to 52 (`versionName 0.1.0`),
    which also carries the paper-&-ink redesign above. Device
    re-verification (fresh v52 log: no heuristic lines, no lock-out after
    back-out/update) is still pending.

## Boot, loading and Home

- `AppState` is `Boot` (default), `Loading`, `Home`, `Playing`, `Paused`.
  Startup goes `Boot -> Loading -> Home -> Playing` (2.257 s XML splash plus
  at least 0.7 s loading, then a fade into the Home page; the world is already
  spawned behind Loading/Home). Benchmark launches (`studlume_benchmark` extra
  or `STUDLUME_BENCHMARK=1`) skip Home and fade from `Loading` straight into
  `Playing`. Virtual time is paused outside `Playing`/`Paused` handling, so
  gameplay, physics stepping and the day cycle stay frozen behind the
  boot/loading/Home screens; entering `Playing` resumes it.
- The initial template spawn moved from `Startup` to
  `OnEnter(AppState::Loading)` and stays hidden behind the loading screen.
- Boot/loading timers use `Time<Real>`, not default `Time`, because virtual
  time is paused outside `Playing`/`Paused` and would freeze them. Screen
  timelines and fades accumulate frame steps capped at 0.1 s (v51,
  `capped_timeline_step`) so slow first frames cannot skip the splash,
  loading minimum or fades before they are presented; the loading asset
  timeout accumulates raw real deltas. All splash/loading image handles live
  in `SplashAssets` created via `FromWorld` while plugins are built, because
  the initial `OnEnter(Boot)` runs in `StateTransition` before `Startup`;
  chaining each `OnEnter` system group guarantees the timers are initialized
  before the screen spawn reads them.
- The splash follows `SBLS.xml` (v48): six UI layers in the XML's
  back-to-front draw order (background, SL monogram, `StudLume` wordmark,
  yellow disc, white disc, black fade overlay), evaluated from the exact
  XML keyframes with `cubicBezier 0.42 0 0.58 1` easing, ending on a
  full-white frame. The discs wipe over the logo; the splash starts once
  its three layer textures are loaded or after a 1 s cap, and can be
  skipped with tap/click/Space/Enter after 0.7 s. On finish/skip it enters
  `Loading` with a white fade-in so the loading artwork is revealed from
  white.
- The loading screen shows one pre-composed artwork (`loading_landscape.png`
  in landscape, `loading_portrait.png` in portrait), cover-fitted with
  `NodeImageMode::Stretch` on the cover-sized node. It waits for real work:
  the active image's async asset load through the asset server (10 s timeout
  so a failed asset never hangs startup) and a 0.7 s minimum display time,
  then fades out over black to Home (or to Playing for benchmark launches).
  There is no loading bar, text, skip hint or extra overlay.
- Splash/loading artwork lives in `assets/studlume/` (`splash_background.png`,
  `splash_sl.png`, `splash_text.png`, `loading_landscape.png`,
  `loading_portrait.png`); the Gradle project packages the project-level
  `assets/` dir. Source files are the user-supplied `/sdcard/project/boot/`
  artwork, inventoried in `docs/ASSETS.md`.
- Home (`src/home/mod.rs`, v50) replaces the old main menu: orange header
  with the splash wordmark, plain offline status and avatar; sidebar tabs `Trang chủ`
  (hero + selectable world cards), `Khám phá` (search bar filtering world
  cards) and `Hồ sơ` (local profile and control hints). `Chơi ngay` loads a
  different selected world via `LoadTemplate` only when it differs from
  `CurrentTemplate`, then fades to `Playing`; the current world just fades
  straight into gameplay. Home artwork lives in `assets/studlume/home/`
  (`docs/ASSETS.md`). Portrait windows (v51) stack the nav tabs above the
  page and stack the hero, world list and profile columns vertically, and
  the whole tree rebuilds when the window size changes.
