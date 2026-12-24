//! Frame-time benchmark mode (P0).
//!
//! A one-shot, cold-launch benchmark on the Baseplate world. It keeps the
//! player, physics, camera and animation systems running, locks player input
//! and cycles through a fixed set of scenarios that each remove one render
//! component at a time:
//!
//! 1. `baseline` — normal gameplay (UI, sun shadows, painted sky, day/night);
//! 2. `no_ui` — HUD and touch overlay hidden;
//! 3. `no_shadows` — sun shadow maps and the blob-shadow fallback disabled;
//! 4. `no_day_night` — the clock stays fixed instead of advancing;
//! 5. `sky_static` — procedural cubemap forced with regeneration frozen;
//! 6. `sky_refresh` — procedural cubemap forced with normal timed
//!    regeneration (the pair isolates procedural sky update cost);
//! 7. `all_off` — UI, shadows and day/night all disabled together;
//! 8. `baseline_recheck` — same as `baseline` at the end of the run, used to
//!    detect thermal drift across the session.
//!
//! The benchmark reports **end-to-end real frame deltas** (`Time<Real>`,
//! including CPU, GPU work and presentation), not isolated GPU pass timing.
//! wgpu's GLES backend used on Android does not expose timestamp queries, so
//! GPU time is explicitly logged as `gpu_time=not_measured`.
//!
//! To limit thermal confounding, every scenario is preceded by a low-load
//! cooldown (UI, shadows, day/night and sky refresh off) and sysfs thermal
//! zone/battery temperatures are logged at the start, before/after each
//! measurement and at the end. The final `baseline_recheck` is compared with
//! the initial `baseline` and a warning is logged if the drift is at least
//! [`THERMAL_DRIFT_WARN_PERCENT`]. Each scenario resets the clock, player,
//! camera and quality preset to default, warms up for [`WARMUP_SECS`], then
//! samples real frame times for [`MEASURE_SECS`]. Results are written as
//! `BENCH ...` lines to `rust-crash.log` and `benchmark-results.log` in the
//! app-specific external files directory on Android
//! (`benchmark-results.log` is reset at start); desktop builds print them to
//! stdout. The app exits automatically after the last scenario.
//!
//! Triggering:
//! - Android: start [`LauncherActivity`] with the boolean extra
//!   `studlume_benchmark` (for example
//!   `am force-stop dev.itsthazg.studlume && am start -n
//!   dev.itsthazg.studlume/.LauncherActivity --ez studlume_benchmark true`);
//!   `MainActivity` writes `benchmark.txt` before the engine starts and this
//!   module consumes (deletes) it once gameplay begins.
//! - Desktop: set `STUDLUME_BENCHMARK=1`.

use std::path::PathBuf;

use bevy::{prelude::*, ui::Display};
use bevy_render::{
    renderer::{RenderAdapterInfo, RenderDevice},
    settings::WgpuFeatures,
};

use crate::{
    AppState, GameSet,
    camera::SnapCamera,
    lighting::{DEFAULT_DAY_CYCLE_SPEED, Lighting, QualityPreset},
    player::RespawnPlayer,
    ui::hud::HudRoot,
};

/// Intent/extra name shared with the Android launcher activities.
pub const BENCHMARK_EXTRA: &str = "studlume_benchmark";
/// Environment variable that triggers the benchmark on desktop builds.
pub const BENCHMARK_ENV: &str = "STUDLUME_BENCHMARK";
/// Trigger file created by `MainActivity` in the app-specific external files
/// directory on Android; consumed (deleted) when the benchmark starts.
pub const TRIGGER_FILE: &str = "benchmark.txt";
/// Dedicated result file in the app-specific external files directory on
/// Android. It is truncated at the start of every benchmark run.
pub const RESULTS_FILE: &str = "benchmark-results.log";

/// Seconds to let the world settle after entering `Playing` before the first
/// cooldown starts (asset decode, pipeline warmup, fade-out and landing).
pub const INITIAL_DELAY_SECS: f32 = 3.0;
/// Low-load cooldown before every scenario to reduce thermal carry-over from
/// the previous measurement.
pub const COOLDOWN_SECS: f32 = 10.0;
/// Seconds of discarded frames at the start of each scenario.
pub const WARMUP_SECS: f32 = 1.5;
/// Seconds of sampled real frame times per scenario.
pub const MEASURE_SECS: f32 = 6.0;
/// Absolute FPS change between `baseline` and `baseline_recheck` at or above
/// which the run is flagged as possibly thermally drifted.
pub const THERMAL_DRIFT_WARN_PERCENT: f64 = 5.0;

/// Runtime switches read by lighting, player shadows, input and UI. All
/// fields hold their normal-play values in the [`Default`] state; only the
/// benchmark changes them.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct BenchmarkControls {
    /// HUD and touch-control overlay visible.
    pub ui: bool,
    /// Sun shadow maps enabled (blob shadow fallback stays hidden too).
    pub shadows: bool,
    /// Day/night cycle advances the clock.
    pub day_night: bool,
    /// Procedural sky cubemap regenerates while time moves.
    pub sky_refresh: bool,
    /// Ignore painted skyboxes and render the procedural cubemap instead.
    pub force_procedural_sky: bool,
}

impl BenchmarkControls {
    /// Minimal-render switches used during the inter-scenario cooldown.
    pub const fn thermal_idle() -> Self {
        Self {
            ui: false,
            shadows: false,
            day_night: false,
            sky_refresh: false,
            force_procedural_sky: false,
        }
    }
}

impl Default for BenchmarkControls {
    fn default() -> Self {
        Self {
            ui: true,
            shadows: true,
            day_night: true,
            sky_refresh: true,
            force_procedural_sky: false,
        }
    }
}

/// How the sky is handled in a benchmark scenario.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkyMode {
    /// Normal gameplay: painted skyboxes when loaded, procedural fallback.
    Painted,
    /// Force the procedural cubemap but freeze its regeneration.
    ProceduralFrozen,
    /// Force the procedural cubemap with normal timed regeneration.
    ProceduralRefresh,
}

impl SkyMode {
    pub fn label(self) -> &'static str {
        match self {
            SkyMode::Painted => "painted",
            SkyMode::ProceduralFrozen => "procedural-frozen",
            SkyMode::ProceduralRefresh => "procedural-refresh",
        }
    }
}

/// One benchmark configuration. Each scenario differs from `baseline` by a
/// single lever, except the procedural sky pair, the combined `all_off` and
/// the final `baseline_recheck` drift check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BenchmarkScenario {
    pub name: &'static str,
    pub ui: bool,
    pub shadows: bool,
    pub day_night: bool,
    pub sky: SkyMode,
}

impl BenchmarkScenario {
    pub const fn controls(&self) -> BenchmarkControls {
        BenchmarkControls {
            ui: self.ui,
            shadows: self.shadows,
            day_night: self.day_night,
            sky_refresh: !matches!(self.sky, SkyMode::ProceduralFrozen),
            force_procedural_sky: !matches!(self.sky, SkyMode::Painted),
        }
    }

    /// Compact `key=value` description for result logs.
    pub fn controls_label(&self) -> String {
        format!(
            "ui={} shadows={} sky={} day_night={}",
            if self.ui { "on" } else { "off" },
            if self.shadows { "on" } else { "off" },
            self.sky.label(),
            if self.day_night { "on" } else { "off" },
        )
    }
}

/// Ordered benchmark scenarios.
pub const SCENARIOS: [BenchmarkScenario; 8] = [
    BenchmarkScenario {
        name: "baseline",
        ui: true,
        shadows: true,
        day_night: true,
        sky: SkyMode::Painted,
    },
    BenchmarkScenario {
        name: "no_ui",
        ui: false,
        shadows: true,
        day_night: true,
        sky: SkyMode::Painted,
    },
    BenchmarkScenario {
        name: "no_shadows",
        ui: true,
        shadows: false,
        day_night: true,
        sky: SkyMode::Painted,
    },
    BenchmarkScenario {
        name: "no_day_night",
        ui: true,
        shadows: true,
        day_night: false,
        sky: SkyMode::Painted,
    },
    BenchmarkScenario {
        name: "sky_static",
        ui: true,
        shadows: true,
        day_night: true,
        sky: SkyMode::ProceduralFrozen,
    },
    BenchmarkScenario {
        name: "sky_refresh",
        ui: true,
        shadows: true,
        day_night: true,
        sky: SkyMode::ProceduralRefresh,
    },
    BenchmarkScenario {
        name: "all_off",
        ui: false,
        shadows: false,
        day_night: false,
        sky: SkyMode::Painted,
    },
    BenchmarkScenario {
        name: "baseline_recheck",
        ui: true,
        shadows: true,
        day_night: true,
        sky: SkyMode::Painted,
    },
];

/// Summary of one scenario's sampled real frame times (seconds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameSummary {
    pub frames: usize,
    pub seconds: f64,
    /// `frames / seconds`.
    pub avg_fps: f64,
    /// 1% low: inverse of the mean of the slowest 1% frame times.
    pub low1_fps: f64,
    /// 99th percentile frame time in milliseconds.
    pub p99_ms: f64,
    /// Worst sampled frame time in milliseconds.
    pub max_ms: f64,
}

/// Summarize frame deltas (seconds). Non-finite and non-positive samples are
/// ignored; returns `None` when nothing measurable remains.
pub fn summarize_frame_times(samples: &[f32]) -> Option<FrameSummary> {
    let mut valid: Vec<f32> = samples
        .iter()
        .copied()
        .filter(|dt| dt.is_finite() && *dt > 0.0)
        .collect();
    if valid.is_empty() {
        return None;
    }
    let frames = valid.len();
    let seconds: f64 = valid.iter().map(|&dt| f64::from(dt)).sum();
    if seconds <= 0.0 {
        return None;
    }
    valid.sort_by(|a, b| a.total_cmp(b));
    let max = valid[frames - 1];
    let p99_index = (((frames as f64 - 1.0) * 0.99).round() as usize).min(frames - 1);
    let p99 = valid[p99_index];
    // 1% low: average the slowest 1% of frames (at least one frame).
    let slow_count = frames.div_ceil(100).max(1);
    let slow_mean = valid[frames - slow_count..]
        .iter()
        .map(|&dt| f64::from(dt))
        .sum::<f64>()
        / slow_count as f64;
    Some(FrameSummary {
        frames,
        seconds,
        avg_fps: frames as f64 / seconds,
        low1_fps: 1.0 / slow_mean,
        p99_ms: f64::from(p99) * 1000.0,
        max_ms: f64::from(max) * 1000.0,
    })
}

/// Format one scenario result line.
pub fn result_line(scenario: &str, summary: &FrameSummary) -> String {
    format!(
        "BENCH RESULT scenario={scenario} frames={} seconds={:.2} avg_fps={:.1} low1_fps={:.1} p99_ms={:.2} max_ms={:.2}",
        summary.frames,
        summary.seconds,
        summary.avg_fps,
        summary.low1_fps,
        summary.p99_ms,
        summary.max_ms
    )
}

/// Parse a trigger value (environment variable or trigger-file contents).
pub fn parse_benchmark_trigger(contents: &str) -> bool {
    matches!(
        contents.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on" | "run" | "benchmark"
    )
}

/// Pure decision helper for `(STUDLUME_BENCHMARK value, trigger-file contents)`.
pub fn benchmark_requested_from(env_value: Option<&str>, trigger_contents: Option<&str>) -> bool {
    env_value.is_some_and(parse_benchmark_trigger)
        || trigger_contents.is_some_and(parse_benchmark_trigger)
}

/// Parse a Linux/Android thermal-zone `temp` value (millidegrees Celsius).
pub fn parse_millidegrees_c(raw: &str) -> Option<f32> {
    let value = raw.trim().parse::<f32>().ok()?;
    if !value.is_finite() {
        return None;
    }
    let celsius = value / 1000.0;
    (-40.0..150.0).contains(&celsius).then_some(celsius)
}

/// Parse an Android battery `temp` value (tenths of a degree Celsius).
pub fn parse_tenths_c(raw: &str) -> Option<f32> {
    let value = raw.trim().parse::<f32>().ok()?;
    if !value.is_finite() {
        return None;
    }
    let celsius = value / 10.0;
    (-40.0..150.0).contains(&celsius).then_some(celsius)
}

/// Best-effort thermal telemetry captured at scenario boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ThermalReading {
    /// Hottest readable `/sys/class/thermal/thermal_zone*/temp`.
    pub max_zone_c: Option<f32>,
    /// Battery temperature from `/sys/class/power_supply/battery/temp`.
    pub battery_c: Option<f32>,
}

fn format_optional_temp(value: Option<f32>) -> String {
    value.map_or_else(|| "na".to_owned(), |celsius| format!("{celsius:.1}"))
}

impl ThermalReading {
    /// Compact `zone_c=... battery_c=...` fields for result logs.
    pub fn label(&self) -> String {
        format!(
            "zone_c={} battery_c={}",
            format_optional_temp(self.max_zone_c),
            format_optional_temp(self.battery_c)
        )
    }
}

#[cfg(target_os = "android")]
fn read_thermal() -> ThermalReading {
    let mut max_zone_c: Option<f32> = None;
    if let Ok(entries) = std::fs::read_dir("/sys/class/thermal") {
        for entry in entries.flatten() {
            if !entry
                .file_name()
                .to_string_lossy()
                .starts_with("thermal_zone")
            {
                continue;
            }
            let path = entry.path().join("temp");
            if let Ok(raw) = std::fs::read_to_string(path)
                && let Some(celsius) = parse_millidegrees_c(&raw)
            {
                max_zone_c = Some(max_zone_c.map_or(celsius, |current| current.max(celsius)));
            }
        }
    }
    let battery_c = std::fs::read_to_string("/sys/class/power_supply/battery/temp")
        .ok()
        .and_then(|raw| parse_tenths_c(&raw));
    ThermalReading {
        max_zone_c,
        battery_c,
    }
}

#[cfg(not(target_os = "android"))]
fn read_thermal() -> ThermalReading {
    ThermalReading::default()
}

fn log_thermal(place: &str, scenario: Option<&str>) {
    let reading = read_thermal();
    let scenario_field = match scenario {
        Some(name) => format!(" scenario={name}"),
        None => String::new(),
    };
    log_benchmark(&format!(
        "BENCH THERMAL place={place}{scenario_field} {}",
        reading.label()
    ));
}

/// Signed FPS change from `start_fps` to `end_fps` in percent.
pub fn fps_drift_percent(start_fps: f64, end_fps: f64) -> Option<f64> {
    if !start_fps.is_finite() || start_fps <= 0.0 || !end_fps.is_finite() || end_fps <= 0.0 {
        return None;
    }
    Some((end_fps - start_fps) / start_fps * 100.0)
}

#[cfg(target_os = "android")]
fn app_files_dir() -> Option<PathBuf> {
    let storage = std::env::var("EXTERNAL_STORAGE").ok()?;
    Some(PathBuf::from(storage).join("Android/data/dev.itsthazg.studlume/files"))
}

#[cfg(target_os = "android")]
fn trigger_file_path() -> Option<PathBuf> {
    app_files_dir().map(|dir| dir.join(TRIGGER_FILE))
}

#[cfg(not(target_os = "android"))]
fn trigger_file_path() -> Option<PathBuf> {
    None
}

/// Read the current benchmark request without consuming it (desktop env
/// variable, or the Android trigger file written by `MainActivity`).
/// The loading screen uses this to skip Home for benchmark launches;
/// [`take_benchmark_request`] later consumes the trigger file once gameplay
/// begins.
pub fn benchmark_requested() -> bool {
    let env_value = std::env::var(BENCHMARK_ENV).ok();
    let trigger_contents = trigger_file_path().and_then(|path| std::fs::read_to_string(path).ok());
    benchmark_requested_from(env_value.as_deref(), trigger_contents.as_deref())
}

/// Read and consume the benchmark request (desktop env var, or the Android
/// trigger file written by `MainActivity`). The trigger file is deleted so
/// the next normal launch does not run the benchmark again.
fn take_benchmark_request() -> bool {
    let requested = benchmark_requested();
    if let Some(path) = trigger_file_path()
        && path.exists()
    {
        let _ = std::fs::remove_file(path);
    }
    requested
}

#[cfg(target_os = "android")]
fn reset_results_file() {
    if let Some(dir) = app_files_dir() {
        let _ = std::fs::remove_file(dir.join(RESULTS_FILE));
    }
}

#[cfg(not(target_os = "android"))]
fn reset_results_file() {}

/// Append a benchmark line to the crash log (so it travels with the normal
/// device diagnostics) and to `benchmark-results.log` on Android; desktop
/// prints it to stdout.
fn log_benchmark(line: &str) {
    crate::log_milestone(line);
    #[cfg(target_os = "android")]
    {
        use std::io::Write as _;
        if let Some(dir) = app_files_dir() {
            let _ = std::fs::create_dir_all(&dir);
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join(RESULTS_FILE))
            {
                let _ = writeln!(file, "{line}");
            }
        }
    }
    #[cfg(not(target_os = "android"))]
    println!("{line}");
}

#[derive(Debug, Default)]
enum Phase {
    #[default]
    Idle,
    Delay {
        elapsed: f32,
    },
    Cooldown {
        index: usize,
        elapsed: f32,
    },
    Warmup {
        index: usize,
        elapsed: f32,
    },
    Measure {
        index: usize,
        elapsed: f32,
        samples: Vec<f32>,
    },
}

/// State machine of the one-shot benchmark run.
#[derive(Resource, Debug, Default)]
pub struct BenchmarkRun {
    phase: Phase,
    baseline_avg_fps: Option<f64>,
}

impl BenchmarkRun {
    /// True from the moment the benchmark starts until it finishes/exits.
    pub fn is_active(&self) -> bool {
        !matches!(self.phase, Phase::Idle)
    }
}

pub struct BenchmarkPlugin;

impl Plugin for BenchmarkPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BenchmarkRun>()
            .init_resource::<BenchmarkControls>()
            .add_systems(OnEnter(AppState::Playing), start_benchmark_if_requested)
            .add_systems(
                Update,
                drive_benchmark
                    .after(GameSet::Ui)
                    .run_if(in_state(AppState::Playing)),
            );
    }
}

/// Start the benchmark once gameplay is reached if a request is pending.
fn start_benchmark_if_requested(
    mut run: ResMut<BenchmarkRun>,
    mut controls: ResMut<BenchmarkControls>,
    lighting: Res<Lighting>,
    adapter_info: Option<Res<RenderAdapterInfo>>,
    render_device: Option<Res<RenderDevice>>,
) {
    if run.is_active() || !take_benchmark_request() {
        return;
    }
    *controls = BenchmarkControls::default();
    run.baseline_avg_fps = None;
    reset_results_file();
    log_benchmark(&format!(
        "BENCH START platform={} quality={} artist_ui={} scenarios={} warmup_secs={WARMUP_SECS:.1} measure_secs={MEASURE_SECS:.1} cooldown_secs={COOLDOWN_SECS:.1} metric=frame_delta_e2e gpu_time=not_measured",
        if cfg!(target_os = "android") {
            "android"
        } else {
            "desktop"
        },
        lighting.quality.label(),
        if cfg!(target_os = "android") {
            "on"
        } else {
            "off"
        },
        SCENARIOS.len(),
    ));
    if let Some(info) = adapter_info {
        log_benchmark(&format!(
            "BENCH DEVICE adapter={:?} backend={:?} driver={:?} driver_info={:?} gpu_timestamp_query_supported={}",
            info.name,
            info.backend,
            info.driver,
            info.driver_info,
            render_device
                .as_ref()
                .is_some_and(|device| device.features().contains(WgpuFeatures::TIMESTAMP_QUERY)),
        ));
    }
    log_thermal("start", None);
    run.phase = Phase::Delay { elapsed: 0.0 };
}

/// Set low-load controls for the cooldown before scenario `index`.
fn enter_cooldown(
    index: usize,
    controls: &mut BenchmarkControls,
    hud_roots: &mut Query<&mut Node, With<HudRoot>>,
) {
    *controls = BenchmarkControls::thermal_idle();
    sync_hud_visibility(controls, hud_roots);
    log_benchmark(&format!(
        "BENCH COOLDOWN next={} seconds={COOLDOWN_SECS:.1}",
        SCENARIOS[index].name
    ));
}

/// Restore defaults and log the start of scenario `index`.
#[allow(clippy::too_many_arguments)]
fn begin_scenario(
    index: usize,
    controls: &mut BenchmarkControls,
    lighting: &mut Lighting,
    respawn: &mut MessageWriter<RespawnPlayer>,
    snap: &mut MessageWriter<SnapCamera>,
) {
    let scenario = &SCENARIOS[index];
    *controls = scenario.controls();
    // Deterministic starting conditions for every scenario: default quality,
    // default clock time (14:00), default cycle speed, spawn position and a
    // snapped camera. Warmup absorbs the transition frame.
    let defaults = Lighting::default();
    lighting.quality = QualityPreset::Medium;
    lighting.day_cycle_hours_per_second = DEFAULT_DAY_CYCLE_SPEED;
    lighting.clock_time = defaults.clock_time;
    respawn.write(RespawnPlayer);
    snap.write(SnapCamera);
    log_benchmark(&format!(
        "BENCH SCENARIO {} {}",
        scenario.name,
        scenario.controls_label()
    ));
}

fn sync_hud_visibility(
    controls: &BenchmarkControls,
    hud_roots: &mut Query<&mut Node, With<HudRoot>>,
) {
    let desired = if controls.ui {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in hud_roots {
        if node.display != desired {
            node.display = desired;
        }
    }
}

/// Advance the benchmark state machine using real frame time.
#[allow(clippy::too_many_arguments)]
fn drive_benchmark(
    time: Res<Time<Real>>,
    mut run: ResMut<BenchmarkRun>,
    mut controls: ResMut<BenchmarkControls>,
    mut lighting: ResMut<Lighting>,
    mut respawn: MessageWriter<RespawnPlayer>,
    mut snap: MessageWriter<SnapCamera>,
    mut exit: MessageWriter<AppExit>,
    mut hud_roots: Query<&mut Node, With<HudRoot>>,
) {
    if !run.is_active() {
        return;
    }
    sync_hud_visibility(&controls, &mut hud_roots);

    let dt = time.delta_secs();
    if !dt.is_finite() || dt <= 0.0 {
        return;
    }

    // Move the phase out so logging/transition code can borrow other state.
    let phase = std::mem::take(&mut run.phase);
    let next = match phase {
        Phase::Idle => Phase::Idle,
        Phase::Delay { elapsed } => {
            let elapsed = elapsed + dt;
            if elapsed < INITIAL_DELAY_SECS {
                Phase::Delay { elapsed }
            } else {
                enter_cooldown(0, &mut controls, &mut hud_roots);
                Phase::Cooldown {
                    index: 0,
                    elapsed: 0.0,
                }
            }
        }
        Phase::Cooldown { index, elapsed } => {
            let elapsed = elapsed + dt;
            if elapsed < COOLDOWN_SECS {
                Phase::Cooldown { index, elapsed }
            } else {
                begin_scenario(index, &mut controls, &mut lighting, &mut respawn, &mut snap);
                Phase::Warmup {
                    index,
                    elapsed: 0.0,
                }
            }
        }
        Phase::Warmup { index, elapsed } => {
            let elapsed = elapsed + dt;
            if elapsed < WARMUP_SECS {
                Phase::Warmup { index, elapsed }
            } else {
                log_benchmark(&format!(
                    "BENCH MEASURE scenario={} {}",
                    SCENARIOS[index].name,
                    read_thermal().label()
                ));
                Phase::Measure {
                    index,
                    elapsed: 0.0,
                    samples: Vec::with_capacity(512),
                }
            }
        }
        Phase::Measure {
            index,
            elapsed,
            mut samples,
        } => {
            samples.push(dt);
            let elapsed = elapsed + dt;
            if elapsed < MEASURE_SECS {
                Phase::Measure {
                    index,
                    elapsed,
                    samples,
                }
            } else {
                let scenario = &SCENARIOS[index];
                match summarize_frame_times(&samples) {
                    Some(summary) => {
                        log_benchmark(&result_line(scenario.name, &summary));
                        if scenario.name == "baseline" {
                            run.baseline_avg_fps = Some(summary.avg_fps);
                        } else if scenario.name == "baseline_recheck" {
                            match run.baseline_avg_fps.and_then(|start| {
                                fps_drift_percent(start, summary.avg_fps)
                                    .map(|delta| (start, delta))
                            }) {
                                Some((start, delta)) => {
                                    let suspect = delta.abs() >= THERMAL_DRIFT_WARN_PERCENT;
                                    log_benchmark(&format!(
                                        "BENCH DRIFT start_avg_fps={:.1} recheck_avg_fps={:.1} delta_pct={:+.1} threshold_pct={:.1} suspect={}",
                                        start,
                                        summary.avg_fps,
                                        delta,
                                        THERMAL_DRIFT_WARN_PERCENT,
                                        if suspect { "true" } else { "false" }
                                    ));
                                    if suspect {
                                        log_benchmark(
                                            "BENCH WARN possible thermal drift: baseline_recheck differs from baseline by at least the threshold",
                                        );
                                    }
                                }
                                None => {
                                    log_benchmark(
                                        "BENCH DRIFT unavailable (missing or invalid baseline)",
                                    );
                                }
                            }
                        }
                    }
                    None => {
                        log_benchmark(&format!(
                            "BENCH RESULT scenario={} frames=0 (no valid frame samples)",
                            scenario.name
                        ));
                    }
                }
                log_thermal("post_measure", Some(scenario.name));
                let next_index = index + 1;
                if next_index < SCENARIOS.len() {
                    enter_cooldown(next_index, &mut controls, &mut hud_roots);
                    Phase::Cooldown {
                        index: next_index,
                        elapsed: 0.0,
                    }
                } else {
                    log_thermal("end", None);
                    *controls = BenchmarkControls::default();
                    sync_hud_visibility(&controls, &mut hud_roots);
                    log_benchmark("BENCH DONE");
                    exit.write(AppExit::Success);
                    Phase::Idle
                }
            }
        }
    };
    run.phase = next;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_parsing_accepts_truthy_tokens() {
        for value in ["1", "true", "TRUE", " yes ", "on", "run", "benchmark\n"] {
            assert!(parse_benchmark_trigger(value), "should accept {value:?}");
        }
        for value in ["", "0", "false", "off", "no", "random"] {
            assert!(!parse_benchmark_trigger(value), "should reject {value:?}");
        }
        assert!(benchmark_requested_from(Some("1"), None));
        assert!(benchmark_requested_from(None, Some("1\n")));
        assert!(!benchmark_requested_from(None, None));
        assert!(!benchmark_requested_from(Some("0"), Some("0")));
    }

    #[test]
    fn desktop_request_check_reads_the_environment_without_consuming() {
        // Removing the variable is safe; tests never set it concurrently.
        let previous = std::env::var_os(BENCHMARK_ENV);
        if let Some(value) = previous.as_ref() {
            assert!(parse_benchmark_trigger(&value.to_string_lossy()));
        }
        // SAFETY: no other test reads or writes this variable except through
        // the engine's read-only lookups, which tolerate any valid value.
        unsafe {
            std::env::remove_var(BENCHMARK_ENV);
        }
        assert!(!benchmark_requested());
        assert!(!take_benchmark_request());
        unsafe {
            std::env::set_var(BENCHMARK_ENV, "1");
        }
        assert!(benchmark_requested());
        // Non-consuming: a second check still sees the request.
        assert!(benchmark_requested());
        assert!(take_benchmark_request());
        unsafe {
            std::env::remove_var(BENCHMARK_ENV);
        }
        assert!(!benchmark_requested());
    }

    #[test]
    fn baseline_scenario_matches_normal_defaults() {
        let baseline = SCENARIOS[0];
        assert_eq!(baseline.name, "baseline");
        assert_eq!(baseline.controls(), BenchmarkControls::default());
        assert_eq!(
            BenchmarkControls::thermal_idle(),
            BenchmarkControls {
                ui: false,
                shadows: false,
                day_night: false,
                sky_refresh: false,
                force_procedural_sky: false,
            }
        );
    }

    #[test]
    fn scenarios_isolate_each_lever() {
        let baseline = SCENARIOS[0].controls();
        let mut names = std::collections::HashSet::new();
        for scenario in SCENARIOS {
            assert!(names.insert(scenario.name), "duplicate {}", scenario.name);
        }

        let by_name = |name: &str| {
            SCENARIOS
                .iter()
                .find(|scenario| scenario.name == name)
                .expect("scenario exists")
                .controls()
        };

        let no_ui = by_name("no_ui");
        assert_eq!(
            no_ui,
            BenchmarkControls {
                ui: false,
                ..baseline
            }
        );
        let no_shadows = by_name("no_shadows");
        assert_eq!(
            no_shadows,
            BenchmarkControls {
                shadows: false,
                ..baseline
            }
        );
        let no_day_night = by_name("no_day_night");
        assert_eq!(
            no_day_night,
            BenchmarkControls {
                day_night: false,
                ..baseline
            }
        );

        let sky_static = by_name("sky_static");
        assert!(sky_static.force_procedural_sky);
        assert!(!sky_static.sky_refresh);
        let sky_refresh = by_name("sky_refresh");
        assert!(sky_refresh.force_procedural_sky);
        assert!(sky_refresh.sky_refresh);

        let all_off = by_name("all_off");
        assert!(!all_off.ui && !all_off.shadows && !all_off.day_night);
        assert!(!all_off.force_procedural_sky);

        assert_eq!(SCENARIOS[4].sky.label(), "procedural-frozen");
        assert_eq!(SCENARIOS[5].sky.label(), "procedural-refresh");

        assert_eq!(SCENARIOS.len(), 8);
        let recheck = SCENARIOS[7];
        assert_eq!(recheck.name, "baseline_recheck");
        assert_eq!(recheck.controls(), baseline);
    }

    #[test]
    fn frame_summary_computes_average_and_one_percent_low() {
        let mut samples = vec![0.01_f32; 99];
        samples.push(0.05);
        let summary = summarize_frame_times(&samples).expect("valid samples");
        assert_eq!(summary.frames, 100);
        assert!((summary.seconds - 1.04).abs() < 1e-5);
        assert!((summary.avg_fps - 100.0 / 1.04).abs() < 1e-4);
        assert!((summary.low1_fps - 20.0).abs() < 1e-4);
        assert!((summary.p99_ms - 10.0).abs() < 1e-4);
        assert!((summary.max_ms - 50.0).abs() < 1e-4);

        // Invalid deltas are ignored; no valid samples yields None.
        assert_eq!(
            summarize_frame_times(&[0.0, -1.0, f32::NAN, f32::INFINITY]),
            None
        );
        assert_eq!(summarize_frame_times(&[]), None);

        // Slowest 1% with more frames averages the slow tail.
        let mut many = vec![0.02_f32; 990];
        many.extend(std::iter::repeat_n(0.04_f32, 10));
        let summary = summarize_frame_times(&many).expect("valid samples");
        assert_eq!(summary.frames, 1000);
        assert!((summary.low1_fps - 25.0).abs() < 1e-4);
        assert!((summary.avg_fps - 1000.0 / 20.2).abs() < 1e-3);
    }

    #[test]
    fn result_line_is_machine_readable() {
        let summary = summarize_frame_times(&[0.02_f32; 50]).expect("valid samples");
        let line = result_line("no_ui", &summary);
        assert!(line.starts_with("BENCH RESULT scenario=no_ui "));
        assert!(line.contains("frames=50 "));
        assert!(line.contains("avg_fps=50.0 "));
        assert!(line.contains("low1_fps=50.0 "));
        assert!(line.contains("p99_ms=20.00 "));
        assert!(line.contains("max_ms=20.00"));
    }

    #[test]
    fn thermal_parsing_and_drift_helpers() {
        assert_eq!(parse_millidegrees_c("42500\n"), Some(42.5));
        assert_eq!(parse_millidegrees_c("0"), Some(0.0));
        assert_eq!(parse_millidegrees_c("not-a-number"), None);
        assert_eq!(parse_millidegrees_c("999999"), None);
        assert_eq!(parse_millidegrees_c("NaN"), None);

        assert_eq!(parse_tenths_c("335\n"), Some(33.5));
        assert_eq!(parse_tenths_c("-50"), Some(-5.0));
        assert_eq!(parse_tenths_c("1500"), None);
        assert_eq!(parse_tenths_c(""), None);

        let reading = ThermalReading {
            max_zone_c: Some(42.34),
            battery_c: None,
        };
        assert_eq!(reading.label(), "zone_c=42.3 battery_c=na");
        assert_eq!(ThermalReading::default().label(), "zone_c=na battery_c=na");

        let delta = fps_drift_percent(50.0, 45.0).expect("valid drift");
        assert!((delta - -10.0).abs() < 1e-9);
        let delta = fps_drift_percent(50.0, 55.0).expect("valid drift");
        assert!((delta - 10.0).abs() < 1e-9);
        assert_eq!(fps_drift_percent(0.0, 30.0), None);
        assert_eq!(fps_drift_percent(30.0, f64::NAN), None);
    }
}
