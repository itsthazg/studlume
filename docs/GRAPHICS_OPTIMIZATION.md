# Graphics optimization campaign (P0–P4)

Target device: Xiaomi Redmi Note 12S — MediaTek Helio G96, Mali-G57 MC2,
2400×1080 panel, OpenGL ES. The app runs Android in LDR mode (no HDR target,
no bloom/SSAO/vignette/FXAA/volumetric fog, `Hardware2x2` shadow filtering,
1/1/2 cascades over 30/40/56 m at 512/1024/1024 px).

Workflow: **plan and identify the exact files first, implement one phase at a
time, run the benchmark on the target device, record the result here, then
start the next phase.** The working estimate is that P0 supplies the baseline
data that P1–P4 are judged against.

## P0 — Frame-time benchmark mode (implemented in v45; hardened in v47)

One-shot automated benchmark on the Baseplate world. Camera, player, physics,
animation and lighting systems keep running; player input is locked so every
scenario is deterministic.

**Metric:** this is a frame-time benchmark, not isolated GPU profiling. It
records end-to-end `Time<Real>` frame deltas (CPU systems + GPU submission +
presentation/vsync) and reports frames, seconds, average FPS, 1% low FPS, p99
frame time and max frame time. wgpu's GLES backend on Android does not expose
timestamp queries, so GPU pass time is not measured; logs explicitly record
`metric=frame_delta_e2e gpu_time=not_measured` and
`gpu_timestamp_query_supported=<true|false>` on the device line.

| Scenario | UI | Sun shadows | Sky path | Day/night |
| --- | --- | --- | --- | --- |
| `baseline` | on | on | painted/normal | on |
| `no_ui` | off | on | painted/normal | on |
| `no_shadows` | on | off | painted/normal | on |
| `no_day_night` | on | on | painted/normal | off |
| `sky_static` | on | on | procedural forced, refresh frozen | on |
| `sky_refresh` | on | on | procedural forced, normal refresh | on |
| `all_off` | off | off | painted/normal | off |
| `baseline_recheck` | on | on | painted/normal | on |

The `sky_static` vs `sky_refresh` pair isolates procedural cubemap
regeneration cost. UI off hides the HUD root with `Display::None` (layout and
render extraction skip it) and hides the touch overlay. Shadows off sets
`DirectionalLight.shadow_maps_enabled = false` and keeps the blob-shadow
fallback hidden too. Day/night off freezes the clock. Input is ignored and the
pause menu cannot open while the benchmark runs.

**Thermal safeguards (v47):** after the 3.0 s initial settle, every scenario is
preceded by a 10.0 s low-load cooldown (UI, shadows, day/night and sky refresh
disabled). Each scenario then resets default quality (Medium), clock (14:00),
default day-cycle speed, player spawn and camera snap, discards 1.5 s of
warmup, and samples 6.0 s of real frame deltas. Best-effort sysfs thermal-zone
and battery temperatures are logged at the start, before and after every
measurement, and at the end. `baseline_recheck` repeats `baseline` at the end;
`BENCH DRIFT` reports the FPS delta and logs `suspect=true` (plus a warning) if
it is at least 5%. A full run takes about 2 min 23 s
(3 s + 8 × (10 s cooldown + 1.5 s warmup + 6 s measure)); Android keeps the
screen awake during the run. If `suspect=true` appears, let the phone cool
(and avoid charging while benchmarking) and rerun before using the numbers.

### Triggering on Android (Termux, no adb needed)

Unlock the phone, then run:

```sh
am force-stop dev.itsthazg.studlume
am start -n dev.itsthazg.studlume/.LauncherActivity --ez studlume_benchmark true
```

`LauncherActivity` forwards extras to `MainActivity`; `MainActivity` writes
`benchmark.txt` into the app-specific external files dir before the native
entry starts and the Rust benchmark module deletes it once gameplay begins.
**Always force-stop first**: a hot `onNewIntent` relaunch cannot restart the
native loop and logs that the request was ignored. Normal launches clear any
stale trigger file.

Results are written as `BENCH ...` lines to both:

- `/storage/emulated/0/Android/data/dev.itsthazg.studlume/files/benchmark-results.log`
  (reset at the start of every benchmark run);
- `/storage/emulated/0/Android/data/dev.itsthazg.studlume/files/rust-crash.log`
  (alongside the normal device diagnostics the launcher screen shows).

Copy `benchmark-results.log` (or the matching tail of `rust-crash.log`) to
`/sdcard/project/` so it can be read here.

### Triggering on desktop

```sh
STUDLUME_BENCHMARK=1 cargo run --release
```

Result lines are printed to stdout (the crash log is Android-only).

### Result format

```
BENCH START platform=android quality=Medium artist_ui=on scenarios=8 warmup_secs=1.5 measure_secs=6.0 cooldown_secs=10.0 metric=frame_delta_e2e gpu_time=not_measured
BENCH DEVICE adapter="..." backend=Gl driver="..." driver_info="..." gpu_timestamp_query_supported=false
BENCH THERMAL place=start zone_c=... battery_c=...
BENCH COOLDOWN next=baseline seconds=10.0
BENCH SCENARIO baseline ui=on shadows=on sky=painted day_night=on
BENCH MEASURE scenario=baseline zone_c=... battery_c=...
BENCH RESULT scenario=baseline frames=... seconds=... avg_fps=... low1_fps=... p99_ms=... max_ms=...
BENCH THERMAL place=post_measure scenario=baseline zone_c=... battery_c=...
...
BENCH RESULT scenario=baseline_recheck ...
BENCH DRIFT start_avg_fps=... recheck_avg_fps=... delta_pct=... threshold_pct=5.0 suspect=false
BENCH THERMAL place=end zone_c=... battery_c=...
BENCH DONE
```

### Target-GPU GLES shader patch validation (pending)

`src/android_gles.rs` rewrites Bevy's embedded shadow-sampling and volumetric
fog shaders for Android GLES. The patch functions have CI unit tests, but the
target-device compile check has not been performed from the development
environment (no adb and no Redmi Note 12S attached). On the target Redmi Note
12S (Mali-G57 MC2), validate with a normal cold launch and copy
`rust-crash.log`:

- `RENDER adapter name="Mali-G57 ..." ... backend=Gl` confirms the target GPU
  and GLES backend;
- `RENDER shadow_sampling patched for GLES` and
  `RENDER volumetric_fog patched for GLES` confirm both patches applied
  before pipeline compilation;
- startup `FRAME` progress and no `LOG ERROR` shader/pipeline messages confirm
  the patched shaders compiled and rendered on the target GPU.

Evidence so far: the build-50 device log (`/sdcard/project/log/rust-crash.log`,
Mali-G57 MC3, OpenGL ES 3.2) contains both `RENDER shadow_sampling patched
for GLES` and `RENDER volumetric_fog patched for GLES` milestones and the
splash rendered frames without shader/pipeline errors — the patches apply
and compile on that GPU/driver. Full sign-off still needs a v52 cold launch
through gameplay (the build-50 run ended at splash frame 3 by user exit).

This check must be signed off from target-device logs before UI/visual tuning
is considered validated; v51 remains pending that run (v51 only changes the
boot/loading timeline stepping, orientation requests, Home portrait layout,
UI button feedback and diagnostics; v50 added the Home page that benchmark
launches skip, and v49/v48 only changed the launcher icon and splash/loading
screens, so the P0 graphics baseline is unaffected).

### Target-device results

_Pending: install the v52 release APK, run the trigger command above, and copy
`benchmark-results.log` back to `/sdcard/project/`._

| Scenario | Avg FPS | 1% low FPS | p99 ms | Max ms | Δ avg vs baseline |
| --- | --- | --- | --- | --- | --- |
| `baseline` | — | — | — | — | — |
| `no_ui` | — | — | — | — | — |
| `no_shadows` | — | — | — | — | — |
| `no_day_night` | — | — | — | — | — |
| `sky_static` | — | — | — | — | — |
| `sky_refresh` | — | — | — | — | — |
| `all_off` | — | — | — | — | — |
| `baseline_recheck` | — | — | — | — | — |

Also record `BENCH DEVICE`, `BENCH THERMAL` values and the `BENCH DRIFT`
verdict with the results.

### Files changed for P0

- `src/benchmark.rs` (new in v45; hardened in v47): trigger
  detection/consumption, scenario table (including `baseline_recheck`),
  `BenchmarkControls`, frame-time summary math, thermal telemetry and drift
  check, cooldown/measurement state machine, logging and benchmark plugin.
- `src/lib.rs`: register `benchmark` module and plugin; renderer diagnostics
  log adapter/driver/timestamp-query feature details.
- `src/lighting/mod.rs`: `apply_lighting` honors benchmark controls for
  shadows, day/night, procedural sky path and refresh.
- `src/player/mod.rs`: blob shadow stays hidden when shadows are disabled.
- `src/input/mod.rs`: ignore player input while the benchmark is active.
- `src/ui/mod.rs`: block pause toggling during the benchmark.
- `src/ui/touch.rs`: hide touch overlay when benchmark UI is off.
- `android/app/src/main/java/dev/itsthazg/studlume/LauncherActivity.java`:
  forward launch extras to `MainActivity`.
- `android/app/src/main/java/dev/itsthazg/studlume/MainActivity.java`: read
  the benchmark extra before `super.onCreate`, write/clear `benchmark.txt`
  and keep the screen awake for the benchmark.
- `android/app/build.gradle`: bump `versionCode` to 47 (`versionName` stays
  `0.1.0`); release signing hardened (v47).
- `.github/workflows/android.yml`, `SECURITY.md`, icon resources and docs:
  v47 review fixes bundled in the same release build (see
  [`docs/DECISIONS.md`](DECISIONS.md)).
- `docs/GRAPHICS_OPTIMIZATION.md`, `docs/DECISIONS.md`, `README.md`: plan and
  usage docs.

## P1 — Dynamic resolution (planned)

Gradually lower render scale while real frame time stays above the target,
raise it slowly after frame time is stable with headroom, with hysteresis and
a cooldown so the scale never changes every frame.

Planned files:
- `src/camera/mod.rs`: `DynamicRenderScale` resource + controller system;
  drive the main camera with `bevy::camera::MainPassResolutionOverride` from
  window size × current scale; thresholds, step size, cooldown and thermal
  guard constants; unit tests for the pure scale state machine.
- `src/lib.rs`: schedule wiring (inside `CameraPlugin` or a small plugin),
  ensure the controller uses `Time<Real>`.
- `src/benchmark.rs`: include active render scale in result lines so P1 can
  be compared against the fixed-scale P0 baseline.
- `docs/DECISIONS.md`, `docs/GRAPHICS_OPTIMIZATION.md`, `README.md`.

## P2 — Sky and lighting optimization (planned)

Stop continuous cubemap regeneration, cache the sky texture, reduce cloud
noise octaves, update the sky only when needed, and separate day/night
simulation from the render loop.

Planned files:
- `src/lighting/mod.rs`: split clock/day-night advancement from render sync;
  skip redundant lighting writes and only rebuild/re-upload the procedural
  cubemap when the procedural path is visible and the clock moved enough;
  cache painted/procedural sky handles; reduce `cloud_fbm` /
  `cloud_fbm_at_least` / `cloud_fbm_smoothstep` octave counts with visual
  checks; keep Android refresh timers from competing with frame time.
- `src/lib.rs`: schedule sets/order for day-night simulation vs render sync.
- `src/ui/hud.rs`: verify clock chip reads the separated simulation clock
  without extra per-frame formatting.
- `docs/DECISIONS.md`, `docs/GRAPHICS_OPTIMIZATION.md`.

Gate: re-run P0 benchmark on device, compare `baseline`, `no_day_night`,
`sky_static` and `sky_refresh` to v47.

## P3 — Geometry optimization (planned)

Instancing for identical objects, LOD for distant trees/objects, frustum
culling, fewer distinct materials, and avoiding continuous entity
spawn/despawn.

Planned files:
- `src/templates/mod.rs`: shared mesh/material batching for tree, rock, prop
  and pad meshes; reduce per-pad/per-flag material variants; keep template
  entities alive and toggle them instead of respawning on every switch where
  practical.
- `src/templates/flat_terrain.rs`: cache deterministic placements once; turn
  identical trees/rocks/props into instanced/merged renders while preserving
  per-instance transforms and trunk colliders; add distance LOD switching.
- `src/templates/baseplate.rs`, `src/templates/obby.rs`: instance repeated
  geometry/materials and reuse shared assets.
- `src/templates/lod.rs` (new) or `src/lod.rs`: distance LOD/visibility
  selection system and tests.
- `src/lighting/mod.rs`: instance ambient particles in one mesh/instanced
  draw instead of one draw per mote.
- `src/lib.rs`: register LOD plugin/systems in the update schedule.
- `docs/DECISIONS.md`, `docs/GRAPHICS_OPTIMIZATION.md`.

Gate: re-run P0 benchmark on Baseplate and inspect Forest/Obby
draw-call/visual behavior before continuing.

## P4 — CPU optimization (planned)

Avoid per-frame heap allocations, cut unnecessary ECS queries, reduce
Transform writes, run physics only when needed, and keep procedural
generation off the main thread during play.

Planned files:
- `src/ui/mod.rs`: remove per-frame `HashSet` collections in `style_buttons`
  and gate styling on actual change/removal events.
- `src/ui/hud.rs`: avoid repeated `String` formatting/clones in FPS, clock,
  health and chat updates; update only on value changes.
- `src/lighting/mod.rs`: remove per-frame asset/handle clones and command
  queue churn; cache last-applied light/camera state; skip unchanged systems.
- `src/input/mod.rs`, `src/ui/touch.rs`: query only when input/layout changes;
  remove avoidable temporary allocations.
- `src/player/mod.rs`: reduce per-frame queries/writes and avoid raycasts,
  animation and physics work when the player is idle/asleep; step physics
  only when needed.
- `src/camera/mod.rs`: skip transform/matrix updates when focus and orbit are
  unchanged.
- `src/templates/flat_terrain.rs`, `src/templates/mod.rs`: keep deterministic
  generation out of the play-time main thread path (precompute/load once).
- `src/benchmark.rs`: keep the measurement path allocation-free and use it to
  validate gains.
- `docs/DECISIONS.md`, `docs/GRAPHICS_OPTIMIZATION.md`.

Gate: re-run P0 benchmark on device and compare all scenarios to v47.
