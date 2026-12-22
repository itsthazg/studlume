//! GPU profiling benchmark mode (P0).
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
//! 7. `all_off` — UI, shadows and day/night all disabled together.
//!
//! Every scenario resets the clock, player, camera and quality preset to
//! default, warms up for [`WARMUP_SECS`], then samples real frame times for
//! [`MEASURE_SECS`]. Results are written as `BENCH ...` lines to
//! `rust-crash.log` and `benchmark-results.log` in the app-specific external
//! files directory on Android (`benchmark-results.log` is reset at start);
//! desktop builds print them to stdout. The app exits automatically after
//! the last scenario.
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
/// scenario starts (asset decode, pipeline warmup, fade-out and landing).
pub const INITIAL_DELAY_SECS: f32 = 3.0;
/// Seconds of discarded frames at the start of each scenario.
pub const WARMUP_SECS: f32 = 1.5;
/// Seconds of sampled real frame times per scenario.
pub const MEASURE_SECS: f32 = 6.0;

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
/// single lever, except the procedural sky pair and the combined `all_off`.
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
pub const SCENARIOS: [BenchmarkScenario; 7] = [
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

/// Read and consume the benchmark request (desktop env var, or the Android
/// trigger file written by `MainActivity`). The trigger file is deleted so
/// the next normal launch does not run the benchmark again.
fn take_benchmark_request() -> bool {
    let env_value = std::env::var(BENCHMARK_ENV).ok();
    let trigger_path = trigger_file_path();
    let trigger_contents = trigger_path
        .as_ref()
        .and_then(|path| std::fs::read_to_string(path).ok());
    let requested = benchmark_requested_from(env_value.as_deref(), trigger_contents.as_deref());
    if let Some(path) = trigger_path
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
) {
    if run.is_active() || !take_benchmark_request() {
        return;
    }
    *controls = BenchmarkControls::default();
    reset_results_file();
    log_benchmark(&format!(
        "BENCH START platform={} quality={} artist_ui={} scenarios={} warmup_secs={WARMUP_SECS:.1} measure_secs={MEASURE_SECS:.1}",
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
    run.phase = Phase::Delay { elapsed: 0.0 };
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
                begin_scenario(0, &mut controls, &mut lighting, &mut respawn, &mut snap);
                Phase::Warmup {
                    index: 0,
                    elapsed: 0.0,
                }
            }
        }
        Phase::Warmup { index, elapsed } => {
            let elapsed = elapsed + dt;
            if elapsed < WARMUP_SECS {
                Phase::Warmup { index, elapsed }
            } else {
                log_benchmark(&format!("BENCH MEASURE scenario={}", SCENARIOS[index].name));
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
                match summarize_frame_times(&samples) {
                    Some(summary) => {
                        log_benchmark(&result_line(SCENARIOS[index].name, &summary));
                    }
                    None => {
                        log_benchmark(&format!(
                            "BENCH RESULT scenario={} frames=0 (no valid frame samples)",
                            SCENARIOS[index].name
                        ));
                    }
                }
                let next_index = index + 1;
                if next_index < SCENARIOS.len() {
                    begin_scenario(
                        next_index,
                        &mut controls,
                        &mut lighting,
                        &mut respawn,
                        &mut snap,
                    );
                    Phase::Warmup {
                        index: next_index,
                        elapsed: 0.0,
                    }
                } else {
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
    fn baseline_scenario_matches_normal_defaults() {
        let baseline = SCENARIOS[0];
        assert_eq!(baseline.name, "baseline");
        assert_eq!(baseline.controls(), BenchmarkControls::default());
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
}
