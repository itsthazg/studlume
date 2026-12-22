//! Lighting: sun, moon, procedural skybox, distance fog, bloom, automatic
//! day/night cycle and render quality presets.
//!
//! Everything is driven by the [`Lighting`] resource:
//! - `clock_time` (hours `0..24`) positions the sun/moon and colors the sky,
//!   ambient light, fog and clear color;
//! - `brightness` scales the sun, moon, ambient and sky brightness;
//! - `ambient` scales ambient light;
//! - `fog` (0..1) drives exponential distance fog on the camera;
//! - `bloom` (0..1) drives the camera bloom intensity;
//! - `tone_mapping` selects the display transform, `exposure` shifts it in
//!   stops and `vignette` darkens the corners;
//! - `quality` selects shadow, bloom, MSAA, FXAA, SSAO, vignette and sky
//!   texture budgets.
//!
//! Painted skybox cubemaps can replace the procedural sky per day phase;
//! otherwise the cubemap is generated at runtime and refreshed when the time
//! of day changes. Android renders to an LDR target: supported effects there
//! are limited to the lit PBR pass, skybox, distance fog and in-shader tone
//! mapping/color grading; bloom, SSAO, vignette, FXAA and volumetric fog are
//! disabled at every preset.

use bevy::{
    anti_alias::fxaa::Fxaa,
    asset::RenderAssetUsages,
    color::LinearRgba,
    core_pipeline::tonemapping::Tonemapping,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    light::{
        CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLightShadowMap, FogVolume,
        ShadowFilteringMethod, Skybox, VolumetricFog, VolumetricLight,
    },
    material::AlphaMode,
    pbr::ScreenSpaceAmbientOcclusion,
    post_process::{bloom::Bloom, effect_stack::Vignette},
    prelude::*,
    render::{
        render_resource::{
            Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
        },
        view::{ColorGrading, ColorGradingGlobal},
    },
    time::{Real, Virtual},
};

use crate::{GameSet, benchmark::BenchmarkControls, camera::MainCamera, player::Player};

/// Sun illuminance at full daylight (lux), before `Lighting::brightness`.
///
/// Lower than the physical ~100k lux on purpose: the camera uses the engine's
/// default EV100, and a physical sun there clips lit surfaces to white,
/// flattening their color.
///
/// Paired with [`BASE_AMBIENT_BRIGHTNESS`] so the noon sun/ambient ratio
/// stays near 2.6:1 (the sun term is divided by PI in the lighting shader,
/// the ambient term is not). A much wider ratio blows lit faces to white
/// while shadowed faces collapse to dark blue.
pub const SUN_MAX_ILLUMINANCE: f32 = 4_200.0;
/// Moon illuminance at full night (lux), before `Lighting::brightness`.
pub const MOON_MAX_ILLUMINANCE: f32 = 900.0;
/// Ambient light brightness at full daylight with `ambient = 1.0`.
pub const BASE_AMBIENT_BRIGHTNESS: f32 = 520.0;
/// `Skybox::brightness` at full daylight with `brightness = 1.0`.
pub const SKYBOX_BASE_BRIGHTNESS: f32 = 1000.0;
/// Exponential fog density at `fog = 1.0` (per meter).
pub const FOG_DENSITY_PER_UNIT: f32 = 0.012;

/// Exponential-squared fog density for a `0..=1` fog amount.
pub fn fog_density(amount: f32) -> f32 {
    amount.clamp(0.0, 1.0) * FOG_DENSITY_PER_UNIT
}
/// Volumetric fog density at full daylight (zero at night, ramps with `day`).
///
/// The fog cube's extinction coefficient is
/// `density * (absorption + scattering)` — about `0.0017 /m` at noon, so a
/// ray crossing the whole High-quality cube (80 m) loses about 13% of the
/// background light. Scattering and `light_intensity` carry the shaft
/// brightness instead: in-scattering per meter is
/// `density * scattering * light_intensity` (~0.015), roughly triple the
/// v31 tuning whose shafts were too faint to read on device.
pub const FOG_VOLUME_DENSITY: f32 = 0.0075;
/// Volumetric fog absorption coefficient.
pub const FOG_VOLUME_ABSORPTION: f32 = 0.01;
/// Volumetric fog scattering coefficient.
pub const FOG_VOLUME_SCATTERING: f32 = 0.22;
/// Henyey-Greenstein asymmetry: positive values brighten fog toward the sun.
pub const FOG_VOLUME_ASYMMETRY: f32 = 0.6;
/// Artistic gain applied to the sun's in-scattering inside the fog.
pub const FOG_VOLUME_LIGHT_INTENSITY: f32 = 9.0;
/// Raymarch start jitter (`0..=1`): low values keep shafts crisp instead
/// of trading them for animated noise.
pub const FOG_VOLUME_JITTER: f32 = 0.25;

/// Half the side length of the camera-following volumetric fog cube, in
/// meters. Kept inside the sun's shadow cascades so every raymarch sample can
/// be lit or shadowed; fog beyond the cascades would only darken the scene.
pub fn fog_volume_half_extent(quality: QualityPreset) -> f32 {
    match quality {
        QualityPreset::Low => 11.0,
        QualityPreset::Medium => 20.0,
        QualityPreset::High => 40.0,
    }
}

/// Volumetric fog density factor for a day factor (`0..=1`).
///
/// The sun is the only volumetric light, so fog at night would contribute no
/// in-scattering and only dim the background; density fades to zero there.
pub fn fog_volume_density(day: f32) -> f32 {
    FOG_VOLUME_DENSITY * day.clamp(0.0, 1.0)
}

/// Fraction of background light that survives `distance` meters of
/// volumetric fog at a day factor (`0..=1`), from Beer-Lambert extinction.
pub fn fog_volume_transmittance(distance: f32, day: f32) -> f32 {
    (-distance.max(0.0) * fog_volume_density(day) * (FOG_VOLUME_ABSORPTION + FOG_VOLUME_SCATTERING))
        .exp()
}

/// Volumetric fog tint for the current sky: horizon haze pulled toward white,
/// so the sun-scattered fog picks up sunrise/sunset warmth and daylight blue.
pub fn fog_volume_color(params: &SkyParams) -> Color {
    let horizon = horizon_color(params);
    let rgb = mix3(horizon, [1.0, 1.0, 1.0], 0.3);
    Color::srgb(rgb[0], rgb[1], rgb[2])
}
/// Bloom intensity at `bloom = 1.0`.
pub const BLOOM_MAX_INTENSITY: f32 = 0.8;
/// Saturation applied through color grading (1.0 = neutral).
pub const COLOR_SATURATION: f32 = 1.08;

/// Support gate for the heavy post effects (bloom and SSAO), which stay off
/// on Android where their passes are unreliable on mobile GLES drivers.
/// Vignette and FXAA also stay off on Android: both are full-screen passes
/// at native panel resolution, and phone pixel densities hide the aliasing
/// FXAA would fix. Desktop keeps them per quality preset.
pub fn post_effects_allowed() -> bool {
    !cfg!(target_os = "android")
}

/// How many hours a full day takes at the default cycle speed (10 minutes).
pub const DEFAULT_DAY_LENGTH_SECONDS: f32 = 600.0;
/// Default automatic day/night speed in hours per second.
pub const DEFAULT_DAY_CYCLE_SPEED: f32 = 24.0 / DEFAULT_DAY_LENGTH_SECONDS;

/// Preset times of day (hours) cycled by the pause menu button.
pub const TIME_PRESETS: [f32; 4] = [6.0, 12.0, 17.5, 22.0];

/// Render quality presets for the lighting system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum QualityPreset {
    Low,
    #[default]
    Medium,
    High,
}

impl QualityPreset {
    pub const ALL: [QualityPreset; 3] = [
        QualityPreset::Low,
        QualityPreset::Medium,
        QualityPreset::High,
    ];

    pub fn label(self) -> &'static str {
        match self {
            QualityPreset::Low => "Low",
            QualityPreset::Medium => "Medium",
            QualityPreset::High => "High",
        }
    }

    /// Next preset in the Low -> Medium -> High -> Low cycle.
    pub fn cycle(self) -> Self {
        match self {
            QualityPreset::Low => QualityPreset::Medium,
            QualityPreset::Medium => QualityPreset::High,
            QualityPreset::High => QualityPreset::Low,
        }
    }

    /// Resolution of each directional shadow cascade.
    ///
    /// Android caps High at 1024 too: a 2048 shadow atlas is 16 MB per
    /// cascade layer and costs more fill bandwidth than the extra sharpness
    /// is worth on a phone GPU, which is already the frame-rate bottleneck.
    pub fn shadow_map_size(self) -> usize {
        match self {
            QualityPreset::Low => 512,
            QualityPreset::Medium => 1024,
            QualityPreset::High if cfg!(target_os = "android") => 1024,
            QualityPreset::High => 2048,
        }
    }

    /// Number of shadow cascades around the camera.
    ///
    /// Every cascade re-renders all shadow casters, so Android caps High at
    /// two cascades (and uses one on Low/Medium). Desktop keeps the higher
    /// quality cascade counts.
    pub fn shadow_cascades(self) -> usize {
        match self {
            QualityPreset::Low => 1,
            QualityPreset::Medium if cfg!(target_os = "android") => 1,
            QualityPreset::Medium => 2,
            QualityPreset::High if cfg!(target_os = "android") => 2,
            QualityPreset::High => 4,
        }
    }

    /// Maximum shadow distance in meters.
    ///
    /// Kept tight: the far cascade's texel size grows with this distance, so
    /// a long range means chunky, crawling shadows beyond a few meters.
    /// Where volumetric fog runs, this must stay above the fog cube corner
    /// plus the maximum camera orbit offset (see the fog/shadow invariant
    /// test). Android volumetric fog is disabled, so its ranges can shrink
    /// further to keep Mobile shadow texels dense.
    pub fn shadow_distance(self) -> f32 {
        match self {
            QualityPreset::Low if cfg!(target_os = "android") => 30.0,
            QualityPreset::Low => 35.0,
            QualityPreset::Medium if cfg!(target_os = "android") => 40.0,
            QualityPreset::Medium => 50.0,
            QualityPreset::High if cfg!(target_os = "android") => 56.0,
            QualityPreset::High => 90.0,
        }
    }

    /// Far bound of the first shadow cascade in meters (ignored when there
    /// is only one cascade, where `shadow_distance` takes precedence).
    pub fn first_cascade_far_bound(self) -> f32 {
        match self {
            QualityPreset::Low => 20.0,
            QualityPreset::Medium if cfg!(target_os = "android") => 16.0,
            QualityPreset::Medium => 10.0,
            QualityPreset::High if cfg!(target_os = "android") => 18.0,
            QualityPreset::High => 12.0,
        }
    }

    /// Whether bloom post-processing is available at this preset.
    pub fn bloom_enabled(self) -> bool {
        !matches!(self, QualityPreset::Low)
    }

    /// Camera MSAA setting. Kept off on Low/Medium for mobile GPUs.
    pub fn msaa(self) -> Msaa {
        match self {
            QualityPreset::Low | QualityPreset::Medium => Msaa::Off,
            // 4x MSAA is unreliable on OpenGL ES, so Android never uses it.
            QualityPreset::High if cfg!(target_os = "android") => Msaa::Off,
            QualityPreset::High => Msaa::Sample4,
        }
    }

    /// Edge length of each cubemap sky face, in pixels.
    pub fn sky_face_size(self) -> u32 {
        // Same face sizes on every platform: shrinking Android faces made
        // the sky (clouds especially) visibly blurred even on High.
        // Phones pay with rebuild time instead, budgeted by
        // `sky_refresh_interval`.
        match self {
            QualityPreset::Low => 32,
            QualityPreset::Medium => 64,
            QualityPreset::High => 96,
        }
    }

    /// Whether the vignette post effect is applied at this preset.
    /// Off on Android, where the pass costs a full native-resolution
    /// read/write for a purely cosmetic corner darkening.
    pub fn vignette_enabled(self) -> bool {
        !matches!(self, QualityPreset::Low) && !cfg!(target_os = "android")
    }

    /// Whether FXAA smoothing is applied (only where MSAA is off).
    /// Off on Android at every preset: high-DPI panels mostly hide the
    /// aliasing, and the pass is a full native-resolution multi-tap read.
    pub fn fxaa_enabled(self) -> bool {
        match self {
            QualityPreset::Low => false,
            QualityPreset::Medium => !cfg!(target_os = "android"),
            // Desktop High relies on 4x MSAA instead.
            QualityPreset::High => false,
        }
    }

    /// Whether screen-space ambient occlusion is applied (High only; it is
    /// the most expensive post effect in the stack on mobile GPUs).
    pub fn ssao_enabled(self) -> bool {
        matches!(self, QualityPreset::High)
    }

    /// Whether volumetric fog light shafts run at this preset.
    ///
    /// The pass is a full-screen raymarch that samples the sun's shadow maps
    /// for every fogged pixel. It is disabled at every preset on Android:
    /// the v43 device report showed Medium below 30 FPS and High below
    /// 20 FPS, and this pass was the largest remaining per-pixel cost there.
    /// Desktop keeps it on all presets (8/16/28 steps).
    pub fn volumetric_enabled(self) -> bool {
        self.volumetric_steps() > 0
    }

    /// Raymarching steps for volumetric fog (0 disables the pass).
    ///
    /// Android never records the pass (all presets return 0 so the camera
    /// and sun components are removed by `apply_lighting` and no full-screen
    /// raymarch is executed). Desktop uses 8/16/28 steps.
    pub fn volumetric_steps(self) -> u32 {
        if cfg!(target_os = "android") {
            return 0;
        }
        match self {
            QualityPreset::Low => 8,
            QualityPreset::Medium => 16,
            QualityPreset::High => 28,
        }
    }

    /// Minimum time in seconds between sky cubemap regenerations.
    ///
    /// The day cycle is slow (24 h per 10 minutes by default), so a few
    /// refreshes per second already look continuous. Android rebuilds less
    /// often because the CPU-side cubemap generation competes with the frame.
    pub fn sky_refresh_interval(self) -> f32 {
        match self {
            QualityPreset::Low if cfg!(target_os = "android") => 1.5,
            QualityPreset::Medium if cfg!(target_os = "android") => 1.2,
            QualityPreset::High if cfg!(target_os = "android") => 0.8,
            QualityPreset::Low => 0.5,
            QualityPreset::Medium => 0.3,
            QualityPreset::High => 0.2,
        }
    }
}

/// Display tone mapping curves offered in the pause menu. The LUT-based
/// curves are avoided so every preset also works without the optional
/// tonemapping LUT feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ToneMappingPreset {
    #[default]
    Aces,
    Reinhard,
    Linear,
    None,
}

impl ToneMappingPreset {
    pub fn label(self) -> &'static str {
        match self {
            ToneMappingPreset::Aces => "ACES",
            ToneMappingPreset::Reinhard => "Reinhard",
            ToneMappingPreset::Linear => "Linear",
            ToneMappingPreset::None => "Off",
        }
    }

    /// Next preset in the Aces -> Reinhard -> Linear -> Off cycle.
    pub fn cycle(self) -> Self {
        match self {
            ToneMappingPreset::Aces => ToneMappingPreset::Reinhard,
            ToneMappingPreset::Reinhard => ToneMappingPreset::Linear,
            ToneMappingPreset::Linear => ToneMappingPreset::None,
            ToneMappingPreset::None => ToneMappingPreset::Aces,
        }
    }

    /// The engine tone mapping component for this preset.
    pub fn to_component(self) -> Tonemapping {
        match self {
            ToneMappingPreset::Aces => Tonemapping::AcesFitted,
            ToneMappingPreset::Reinhard => Tonemapping::ReinhardLuminance,
            ToneMappingPreset::Linear => Tonemapping::Linear,
            ToneMappingPreset::None => Tonemapping::None,
        }
    }
}

/// Global lighting state. Edit fields at runtime (for example from the pause
/// menu) and the scene updates automatically.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct Lighting {
    /// Time of day in hours, wrapped to `0.0..24.0`.
    /// `6.0` sunrise, `12.0` noon, `18.0` sunset, `0.0` midnight.
    pub clock_time: f32,
    /// Overall light multiplier (sun, moon, ambient, sky, fog glow).
    pub brightness: f32,
    /// Ambient light multiplier.
    pub ambient: f32,
    /// Distance fog amount, `0.0..=1.0`.
    pub fog: f32,
    /// Bloom intensity, `0.0..=1.0` (disabled at [`QualityPreset::Low`]).
    pub bloom: f32,
    /// Display tone mapping curve. Applied by the engine's tonemapping
    /// pass on desktop (HDR) or inside the PBR shader on Android (LDR).
    pub tone_mapping: ToneMappingPreset,
    /// Exposure offset in stops applied through color grading.
    pub exposure: f32,
    /// Vignette darkening strength, `0.0..=1.0` (disabled at Low quality).
    pub vignette: f32,
    /// Hours of game time per second for the automatic day/night cycle.
    /// `0.0` freezes the clock. Default: a full day every 10 minutes.
    pub day_cycle_hours_per_second: f32,
    /// Render quality preset.
    pub quality: QualityPreset,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            // Mid-afternoon, close to the template default.
            clock_time: 14.0,
            brightness: 1.0,
            ambient: 1.0,
            fog: 0.25,
            bloom: 0.15,
            tone_mapping: ToneMappingPreset::Aces,
            // +0.45 stops: the v31 sun/ambient rebalance fixed the ratio
            // but left the whole image too dark on device.
            exposure: 0.45,
            vignette: 0.35,
            day_cycle_hours_per_second: DEFAULT_DAY_CYCLE_SPEED,
            quality: QualityPreset::Medium,
        }
    }
}

impl Lighting {
    /// Clock formatted as `HH:MM` in 24-hour time.
    pub fn clock_label(&self) -> String {
        format_clock_time(self.clock_time)
    }

    /// True when the automatic day/night cycle advances the clock.
    pub fn cycle_enabled(&self) -> bool {
        self.day_cycle_hours_per_second != 0.0
    }
}

/// Format hours (`0..24`) as `HH:MM`.
pub fn format_clock_time(clock_time: f32) -> String {
    let hours_total = clock_time.rem_euclid(24.0);
    let hours = hours_total.floor() as u32;
    let minutes = ((hours_total - hours as f32) * 60.0).round() as u32;
    let (hours, minutes) = if minutes >= 60 {
        ((hours + 1) % 24, 0)
    } else {
        (hours, minutes)
    };
    format!("{hours:02}:{minutes:02}")
}

/// Next time-of-day preset after `clock_time`, wrapping to the first one.
pub fn next_time_preset(clock_time: f32) -> f32 {
    let current = clock_time.rem_euclid(24.0);
    TIME_PRESETS
        .iter()
        .copied()
        .find(|preset| *preset > current + 0.05)
        .unwrap_or(TIME_PRESETS[0])
}

/// Unit vector pointing from the world toward the sun for a given time.
///
/// The sun rises in the east (`+X`) at 6:00, passes high overhead at 12:00,
/// and sets in the west (`-X`) at 18:00. A small `-Z` tilt keeps shadows from
/// lining up with the world axes.
pub fn sun_direction(clock_time: f32) -> Vec3 {
    let hours = clock_time.rem_euclid(24.0);
    let angle = (hours - 6.0) / 12.0 * std::f32::consts::PI;
    Vec3::new(angle.cos(), angle.sin(), -0.35).normalize()
}

/// Smooth Hermite interpolation between 0 and 1.
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if (edge1 - edge0).abs() <= f32::EPSILON {
        return if x < edge0 { 0.0 } else { 1.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Day/night factors derived from the clock; also used to build the sky.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkyParams {
    /// Time of day in hours, used to drift the procedural clouds.
    pub clock_time: f32,
    /// Direction toward the sun.
    pub sun_dir: Vec3,
    /// 0 at night, 1 in full daylight.
    pub day: f32,
    /// Warm glow near sunrise and sunset.
    pub twilight: f32,
    /// 1 at night, 0 during the day.
    pub night: f32,
}

impl Default for SkyParams {
    fn default() -> Self {
        sky_params(Lighting::default().clock_time)
    }
}

/// Compute sky/day factors for a clock time.
pub fn sky_params(clock_time: f32) -> SkyParams {
    let sun_dir = sun_direction(clock_time);
    let height = sun_dir.y;
    SkyParams {
        clock_time: clock_time.rem_euclid(24.0),
        sun_dir,
        day: smoothstep(-0.12, 0.18, height),
        twilight: smoothstep(-0.22, 0.02, height) * (1.0 - smoothstep(0.04, 0.34, height)),
        night: 1.0 - smoothstep(-0.22, 0.04, height),
    }
}

/// Whether the sun casts real-time shadows for a day factor (`0..=1`).
/// Single source for the threshold used by `apply_lighting` and by the
/// player's blob-shadow fallback, which must never draw on top of a real
/// sun shadow.
pub fn sun_shadows_enabled(day: f32) -> bool {
    day > 0.01
}

/// Which painted sky (FreeStylized cubemap) matches the time of day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkyPhase {
    /// Clear daytime sky.
    Day,
    /// Golden-hour / twilight sky.
    Dusk,
    /// Night sky.
    Night,
}

/// Select the sky phase for the current day/twilight/night factors.
/// Night wins first, then twilight, otherwise day.
pub fn sky_phase(params: &SkyParams) -> SkyPhase {
    if params.night >= 0.5 {
        SkyPhase::Night
    } else if params.twilight >= 0.4 {
        SkyPhase::Dusk
    } else {
        SkyPhase::Day
    }
}

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn add3(a: [f32; 3], b: [f32; 3], scale: f32) -> [f32; 3] {
    [
        a[0] + b[0] * scale,
        a[1] + b[1] * scale,
        a[2] + b[2] * scale,
    ]
}

fn clamp3(a: [f32; 3]) -> [f32; 3] {
    [
        a[0].clamp(0.0, 1.0),
        a[1].clamp(0.0, 1.0),
        a[2].clamp(0.0, 1.0),
    ]
}

/// Directional light color for the sun, shifting warm at twilight (sRGB).
pub fn sun_color(twilight: f32) -> [f32; 3] {
    mix3(
        [1.0, 0.93, 0.82],
        [1.0, 0.52, 0.22],
        twilight.clamp(0.0, 1.0),
    )
}

/// Ambient light color (sRGB) for the current day/twilight factors.
pub fn ambient_color(day: f32, twilight: f32) -> [f32; 3] {
    // Cool sky fill against the warm sun keeps shadowed faces readable.
    // Kept desaturated: a strongly blue ambient tints every shadowed face
    // electric blue against the neutral lit faces.
    let night = [0.22, 0.28, 0.48];
    let daylight = [0.72, 0.80, 0.96];
    let sunset = [0.92, 0.66, 0.55];
    let base = mix3(night, daylight, day.clamp(0.0, 1.0));
    mix3(base, sunset, twilight.clamp(0.0, 1.0) * 0.45)
}

/// Color-grading temperature and tint for the current sky.
///
/// Warm at twilight, cool at night and neutral in full daylight. Returns
/// `(temperature, tint)` in the engine's CIE chromaticity offset units.
pub fn time_of_day_grade(params: &SkyParams) -> (f32, f32) {
    let twilight = params.twilight.clamp(0.0, 1.0);
    let night = params.night.clamp(0.0, 1.0);
    (
        0.05 * twilight - 0.03 * night,
        0.02 * twilight - 0.01 * night,
    )
}

/// Zenith and horizon sky colors (sRGB) for the given sky parameters.
pub fn sky_palette(params: &SkyParams) -> ([f32; 3], [f32; 3]) {
    let night_zenith = [0.006, 0.012, 0.045];
    let night_horizon = [0.035, 0.06, 0.14];
    let day_zenith = [0.12, 0.34, 0.8];
    let day_horizon = [0.66, 0.83, 0.97];
    let sunset_zenith = [0.22, 0.24, 0.52];
    let sunset_horizon = [1.0, 0.5, 0.22];

    let day = params.day.clamp(0.0, 1.0);
    let twilight = params.twilight.clamp(0.0, 1.0);

    let mut zenith = mix3(night_zenith, day_zenith, day);
    let mut horizon = mix3(night_horizon, day_horizon, day);
    // Twilight pulls the horizon toward sunset orange and the zenith toward
    // indigo, leaving the classic warm-below/cool-above gradient.
    zenith = mix3(zenith, sunset_zenith, twilight * 0.72);
    horizon = mix3(horizon, sunset_horizon, twilight * 0.9);
    (zenith, horizon)
}

/// Horizon color used for fog and clear color (sRGB).
pub fn horizon_color(params: &SkyParams) -> [f32; 3] {
    sky_palette(params).1
}

fn hash_cell(x: i32, y: i32, z: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^ (h >> 15)
}

fn star_brightness(dir: Vec3) -> f32 {
    if dir.y <= 0.03 {
        return 0.0;
    }
    let scale = 34.0;
    let x = (dir.x * scale).floor() as i32;
    let y = (dir.y * scale).floor() as i32;
    let z = (dir.z * scale).floor() as i32;
    let hash = hash_cell(x, y, z);
    if hash.is_multiple_of(71) {
        0.35 + ((hash >> 8) & 0xff) as f32 / 255.0 * 0.65
    } else {
        0.0
    }
}

/// Smooth 2D value noise in `0..=1`.
fn value_noise_2d(p: Vec2) -> f32 {
    let i = p.floor();
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let h = |x: i32, y: i32| (hash_cell(x, y, 0) & 0xffff) as f32 / 65535.0;
    let a = h(i.x as i32, i.y as i32);
    let b = h(i.x as i32 + 1, i.y as i32);
    let c = h(i.x as i32, i.y as i32 + 1);
    let e = h(i.x as i32 + 1, i.y as i32 + 1);
    let ab = a + (b - a) * u.x;
    let ce = c + (e - c) * u.x;
    ab + (ce - ab) * u.y
}

/// Amplitudes of the five FBM octaves. Their sum (plus each octave's
/// contribution) is exact in binary floating point, so partial sums can bound
/// the final value safely.
const CLOUD_AMPLITUDES: [f32; 5] = [0.5, 0.25, 0.125, 0.0625, 0.03125];
/// Maximum contribution of the octaves after octave `i`.
const CLOUD_REMAINING: [f32; 5] = [0.46875, 0.21875, 0.09375, 0.03125, 0.0];

/// Fractal cloud noise (five octaves of value noise).
fn cloud_fbm(p: Vec2) -> f32 {
    let mut total = 0.0;
    let mut frequency = 1.0;
    for amplitude in CLOUD_AMPLITUDES {
        total += value_noise_2d(p * frequency) * amplitude;
        frequency *= 2.03;
    }
    total
}

/// Exact [`cloud_fbm`] when it can reach `threshold`; `None` as soon as even
/// the remaining octaves cannot get there (clear sky, the common case).
fn cloud_fbm_at_least(p: Vec2, threshold: f32) -> Option<f32> {
    let mut total = 0.0;
    let mut frequency = 1.0;
    for (index, amplitude) in CLOUD_AMPLITUDES.into_iter().enumerate() {
        total += value_noise_2d(p * frequency) * amplitude;
        if total + CLOUD_REMAINING[index] <= threshold {
            return None;
        }
        frequency *= 2.03;
    }
    Some(total)
}

/// `smoothstep(edge0, edge1, cloud_fbm(p))`, stopping once the partial sum
/// plus the remaining octaves already saturates the smoothstep at 0 or 1.
fn cloud_fbm_smoothstep(p: Vec2, edge0: f32, edge1: f32) -> f32 {
    let mut total = 0.0;
    let mut frequency = 1.0;
    for (index, amplitude) in CLOUD_AMPLITUDES.into_iter().enumerate() {
        total += value_noise_2d(p * frequency) * amplitude;
        if total >= edge1 {
            return 1.0;
        }
        if total + CLOUD_REMAINING[index] <= edge0 {
            return 0.0;
        }
        frequency *= 2.03;
    }
    smoothstep(edge0, edge1, total)
}

/// Sun-lit cloud factor: `smoothstep(-0.02, 0.06, here - cloud_fbm(toward))`,
/// stopping as soon as the remaining octaves cannot change which side of the
/// smoothstep the difference lands on.
fn cloud_lit_from(here: f32, toward: Vec2) -> f32 {
    let mut total = 0.0;
    let mut frequency = 1.0;
    for (index, amplitude) in CLOUD_AMPLITUDES.into_iter().enumerate() {
        total += value_noise_2d(toward * frequency) * amplitude;
        // Later octaves only add, so the final difference lies in
        // `[here - total - remaining, here - total]`.
        if here - (total + CLOUD_REMAINING[index]) >= 0.06 {
            return 1.0;
        }
        if here - total <= -0.02 {
            return 0.0;
        }
        frequency *= 2.03;
    }
    smoothstep(-0.02, 0.06, here - total)
}

/// Circular wind offset for the current clock time (continuous across
/// midnight). Computed once per sky rebuild instead of per texel.
fn cloud_wind(params: &SkyParams) -> Vec2 {
    let phase = params.clock_time / 24.0 * std::f32::consts::TAU;
    Vec2::new(phase.sin() * 3.0, phase.cos() * 2.0)
}

/// Cloud-plane coordinates for a direction at a precomputed wind offset.
///
/// The direction is projected onto a horizontal plane; coordinates grow
/// toward the horizon where the projection stretches.
fn cloud_plane_with_wind(dir: Vec3, scale: f32, wind: Vec2) -> Vec2 {
    Vec2::new(dir.x / dir.y * scale, dir.z / dir.y * scale) + wind
}

/// Cloud-plane coordinates for a direction, drifting with the clock.
fn cloud_plane(dir: Vec3, scale: f32, params: &SkyParams) -> Vec2 {
    cloud_plane_with_wind(dir, scale, cloud_wind(params))
}

/// Soft cumulus coverage (`0..=1`) for a direction, drifting with the clock.
pub fn cloud_coverage(direction: Vec3, params: &SkyParams) -> f32 {
    let dir = direction.normalize_or_zero();
    if dir.y <= 0.03 {
        return 0.0;
    }
    let p = cloud_plane(dir, 0.62, params);
    let coverage = cloud_fbm_at_least(p, 0.52).map_or(0.0, |here| smoothstep(0.52, 0.66, here));
    coverage * smoothstep(0.02, 0.2, dir.y)
}

/// High, thin cirrus streaks (`0..=1`), stretched along the wind.
pub fn cirrus_coverage(direction: Vec3, params: &SkyParams) -> f32 {
    let dir = direction.normalize_or_zero();
    if dir.y <= 0.05 {
        return 0.0;
    }
    let p = cloud_plane(dir, 1.1, params) * Vec2::new(1.0, 2.6);
    let n = cloud_fbm_smoothstep(p * 0.55, 0.55, 0.72);
    n * smoothstep(0.05, 0.28, dir.y) * 0.22
}

/// How strongly a cloud point is lit by the sun (`0..=1`).
///
/// Samples the density slightly toward the sun: a point whose sunward
/// neighbor is thinner sits on a lit edge, while a deep core is shadowed.
pub fn cloud_light(direction: Vec3, params: &SkyParams) -> f32 {
    let dir = direction.normalize_or_zero();
    if dir.y <= 0.03 {
        return 0.0;
    }
    let p = cloud_plane(dir, 0.62, params);
    let sun_offset = Vec2::new(params.sun_dir.x, params.sun_dir.z) * 0.12;
    let here = cloud_fbm(p);
    cloud_lit_from(here, p + sun_offset)
}

/// Cloud color for the current time of day and lighting (`lit` `0..=1`).
pub fn cloud_tint(params: &SkyParams, lit: f32) -> [f32; 3] {
    let lit = lit.clamp(0.0, 1.0);
    let day = mix3([0.62, 0.70, 0.85], [1.0, 0.99, 0.96], lit);
    let twilight = mix3([0.36, 0.30, 0.52], [1.0, 0.66, 0.40], lit);
    let night = mix3([0.06, 0.08, 0.15], [0.25, 0.31, 0.50], lit);
    let base = mix3(night, day, params.day.clamp(0.0, 1.0));
    mix3(base, twilight, params.twilight.clamp(0.0, 1.0) * 0.85)
}

/// Per-rebuild sky constants shared by every texel of the cubemap.
///
/// Computing these once per rebuild keeps `sin`/`cos` wind, the sun azimuth
/// and palette mixes out of the per-texel loops.
struct SkyFrame {
    zenith: [f32; 3],
    horizon: [f32; 3],
    sun_flat: Vec3,
    sun_visibility: f32,
    wind: Vec2,
    sun_offset: Vec2,
    cirrus_tint: [f32; 3],
}

impl SkyFrame {
    fn new(params: &SkyParams) -> Self {
        let (zenith, horizon) = sky_palette(params);
        Self {
            zenith,
            horizon,
            sun_flat: Vec3::new(params.sun_dir.x, 0.0, params.sun_dir.z).normalize_or_zero(),
            sun_visibility: smoothstep(-0.08, 0.04, params.sun_dir.y),
            wind: cloud_wind(params),
            sun_offset: Vec2::new(params.sun_dir.x, params.sun_dir.z) * 0.12,
            cirrus_tint: cloud_tint(params, 0.8),
        }
    }
}

/// Procedural sky color (sRGB `0..=1`) for a world direction.
pub fn sky_color(direction: Vec3, params: &SkyParams) -> [f32; 3] {
    sky_color_with_frame(direction, params, &SkyFrame::new(params))
}

fn sky_color_with_frame(direction: Vec3, params: &SkyParams, frame: &SkyFrame) -> [f32; 3] {
    let dir = direction.normalize_or_zero();

    let up = dir.y.clamp(0.0, 1.0);
    let mut color = if dir.y >= 0.0 {
        let t = up.powf(0.42);
        mix3(frame.horizon, frame.zenith, t)
    } else {
        let ground = [
            frame.horizon[0] * 0.24,
            frame.horizon[1] * 0.25,
            frame.horizon[2] * 0.28,
        ];
        let t = (-dir.y).clamp(0.0, 1.0).powf(0.45);
        mix3(frame.horizon, ground, t)
    };

    // Horizontal alignment with the sun's azimuth: 0 away, 1 toward.
    let flat = Vec3::new(dir.x, 0.0, dir.z).normalize_or_zero();
    let toward_sun = (flat.dot(frame.sun_flat) * 0.5 + 0.5).clamp(0.0, 1.0);
    let band = 1.0 - up;
    let band2 = band * band;
    let horizon_band = band2 * band2 * band2;

    // Warm haze hugging the horizon on the sun's side, strongest at twilight.
    let haze =
        horizon_band * (0.2 + 0.8 * toward_sun * toward_sun) * (0.06 + 0.34 * params.twilight);
    color = add3(
        color,
        mix3([0.55, 0.62, 0.78], [1.0, 0.55, 0.28], params.twilight),
        haze,
    );

    // Faint pink twilight belt on the side opposite the sun.
    let belt = horizon_band * (1.0 - toward_sun) * params.twilight * 0.22;
    color = add3(color, [0.62, 0.33, 0.52], belt);

    // Sun halo, glow and disc. Integer powers use multiplications instead of
    // `powf` because this runs for every cubemap texel.
    let sun_amount = dir.dot(params.sun_dir).max(0.0);
    if frame.sun_visibility > 0.0 {
        let s2 = sun_amount * sun_amount;
        let s4 = s2 * s2;
        let halo = (s4 * sun_amount) * 0.1 * frame.sun_visibility * (0.4 + 0.6 * params.twilight);
        let s8 = s4 * s4;
        let s16 = s8 * s8;
        let glow = (s16 * s8 * s4) * 0.45 * frame.sun_visibility * (0.35 + 0.65 * params.day);
        let disc = smoothstep(0.999, 0.9997, sun_amount) * 1.35 * frame.sun_visibility;
        color = add3(color, [1.0, 0.55, 0.28], halo);
        color = add3(color, [1.0, 0.8, 0.52], glow);
        color = add3(color, [1.0, 0.97, 0.88], disc);
    }

    // Moon glow and disc at night, opposite the sun.
    if params.night > 0.0 {
        let moon_amount = dir.dot(-params.sun_dir).max(0.0);
        let m2 = moon_amount * moon_amount;
        let m4 = m2 * m2;
        let m8 = m4 * m4;
        let m16 = m8 * m8;
        let halo = (m16 * m16 * m16) * 0.2 * params.night;
        let disc = smoothstep(0.9992, 0.9997, moon_amount) * 0.9 * params.night;
        color = add3(color, [0.55, 0.66, 1.0], halo);
        color = add3(color, [0.86, 0.9, 1.0], disc);

        // Cube stars above the horizon.
        let star = star_brightness(dir) * params.night * smoothstep(0.02, 0.22, dir.y);
        color = add3(color, [0.95, 0.97, 1.0], star);
    }

    // Drifting clouds over everything (they also hide the sun/stars).
    if dir.y > 0.03 {
        let height = smoothstep(0.02, 0.2, dir.y);
        if height > 0.0 {
            let p = cloud_plane_with_wind(dir, 0.62, frame.wind);
            if let Some(here) = cloud_fbm_at_least(p, 0.52) {
                let clouds = smoothstep(0.52, 0.66, here) * height;
                if clouds > 0.0 {
                    let lit = cloud_lit_from(here, p + frame.sun_offset);
                    let shade = 1.0 - clouds * 0.12;
                    let tint = cloud_tint(params, lit);
                    let tint = [tint[0] * shade, tint[1] * shade, tint[2] * shade];
                    color = mix3(color, tint, clouds * 0.95);
                }
            }
        }
    }
    if dir.y > 0.05 {
        let height = smoothstep(0.05, 0.28, dir.y);
        if height > 0.0 {
            let p = cloud_plane_with_wind(dir, 1.1, frame.wind) * Vec2::new(1.0, 2.6);
            let n = cloud_fbm_smoothstep(p * 0.55, 0.55, 0.72);
            if n > 0.0 {
                let cirrus = n * height * 0.22;
                color = mix3(color, frame.cirrus_tint, cirrus * (0.4 + 0.6 * params.day));
            }
        }
    }

    clamp3(color)
}

/// Map a cubemap face (`+X, -X, +Y, -Y, +Z, -Z`) and face UV (`0..1`,
/// top-left origin) to a world direction.
pub fn cubemap_direction(face: u32, u: f32, v: f32) -> Vec3 {
    let x = 2.0 * u - 1.0;
    let y = 2.0 * v - 1.0;
    let dir = match face {
        0 => Vec3::new(1.0, -y, -x),  // +X
        1 => Vec3::new(-1.0, -y, x),  // -X
        2 => Vec3::new(x, 1.0, y),    // +Y
        3 => Vec3::new(x, -1.0, -y),  // -Y
        4 => Vec3::new(x, -y, 1.0),   // +Z
        _ => Vec3::new(-x, -y, -1.0), // -Z
    };
    dir.normalize_or_zero()
}

/// Ordered 4x4 Bayer dither offset in `-0.5..0.5` of one 8-bit step.
///
/// The sky is a smooth gradient quantized to 8 bits; without dithering the
/// large low-resolution faces show visible banding, especially at night.
pub fn dither_offset(x: u32, y: u32) -> f32 {
    const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    let value = BAYER[(y % 4) as usize][(x % 4) as usize];
    (value as f32 + 0.5) / 16.0 - 0.5
}

/// Write all six cubemap faces into `data` (`size * size * 6 * 4` bytes,
/// faces stacked vertically in cubemap layer order).
pub fn write_sky_pixels(data: &mut [u8], size: u32, params: &SkyParams) {
    let size = size.max(1);
    let expected = (size * size * 6 * 4) as usize;
    if data.len() < expected {
        return;
    }
    let frame = SkyFrame::new(params);
    for face in 0..6u32 {
        for y in 0..size {
            let v = (y as f32 + 0.5) / size as f32;
            for x in 0..size {
                let u = (x as f32 + 0.5) / size as f32;
                let color = sky_color_with_frame(cubemap_direction(face, u, v), params, &frame);
                let offset = (((face * size + y) * size + x) * 4) as usize;
                let dither = dither_offset(x, y) / 255.0;
                for channel in 0..3 {
                    data[offset + channel] =
                        ((color[channel] + dither).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                }
                data[offset + 3] = 255;
            }
        }
    }
}

/// Build the procedural skybox cubemap image.
pub fn build_sky_image(face_size: u32, params: &SkyParams) -> Image {
    let face_size = face_size.max(1);
    let mut data = vec![0u8; (face_size * face_size * 6 * 4) as usize];
    write_sky_pixels(&mut data, face_size, params);

    let mut image = Image::new(
        Extent3d {
            width: face_size,
            height: face_size * 6,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        // The sky is rewritten while the time of day moves, so the CPU copy
        // must stay alive after the first upload (RENDER_WORLD alone drops it).
        RenderAssetUsages::default(),
    );
    image
        .reinterpret_stacked_2d_as_array(6)
        .expect("sky cubemap has 6 stacked faces");
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

/// Marker for the shadow-casting sun light.
#[derive(Component, Debug)]
pub struct Sun;

/// Marker for the non-shadow-casting night light.
#[derive(Component, Debug)]
pub struct Moon;

/// Marker for the player-following volumetric fog cube.
#[derive(Component, Debug)]
pub struct VolumetricFogVolume;

/// Runtime-generated cubemap shared by all cameras' `Skybox`.
#[derive(Resource, Debug)]
struct SkyImage {
    handle: Handle<Image>,
    face_size: u32,
    timer: f32,
    last: Option<SkyParams>,
}

/// Sky and time-of-day parameters computed once per frame by `apply_lighting`
/// and read by the other lighting systems without recomputing trig.
#[derive(Resource, Debug, Default, Clone, Copy)]
struct CurrentSky(SkyParams);

/// Asset paths of the painted FreeStylized skybox cubemaps (stacked
/// `width x 6*width` PNGs in cubemap face order +X,-X,+Y,-Y,+Z,-Z),
/// converted from the royalty-free 2K packs on freestylized.com.
/// Painted skies replace the blurry low-resolution procedural cubemap
/// whenever they have loaded; the procedural sky stays as fallback.
pub const FREE_SKY_DAY_PATH: &str = "skybox/day.png";
/// Golden-hour painted sky, used around sunrise/sunset.
pub const FREE_SKY_DUSK_PATH: &str = "skybox/dusk.png";
/// Night painted sky.
pub const FREE_SKY_NIGHT_PATH: &str = "skybox/night.png";

/// Source handles of the painted sky images, loading via the asset server.
#[derive(Resource, Debug)]
struct FreeSkySources {
    day: Handle<Image>,
    dusk: Handle<Image>,
    night: Handle<Image>,
}

impl FromWorld for FreeSkySources {
    fn from_world(world: &mut World) -> Self {
        let asset_server = world.resource::<AssetServer>();
        Self {
            day: asset_server.load(FREE_SKY_DAY_PATH),
            dusk: asset_server.load(FREE_SKY_DUSK_PATH),
            night: asset_server.load(FREE_SKY_NIGHT_PATH),
        }
    }
}

/// Painted skybox cubemaps converted from [`FreeSkySources`], per phase.
/// `None` until the source asset has loaded and converted successfully.
#[derive(Resource, Debug, Default)]
struct FreeSky {
    day: Option<Handle<Image>>,
    dusk: Option<Handle<Image>>,
    night: Option<Handle<Image>>,
}

impl FreeSky {
    fn handle_for(&self, phase: SkyPhase) -> Option<Handle<Image>> {
        match phase {
            SkyPhase::Day => self.day.clone(),
            SkyPhase::Dusk => self.dusk.clone(),
            SkyPhase::Night => self.night.clone(),
        }
    }
}

/// Clone a loaded stacked-faces image into a cubemap image asset.
fn image_as_cube(source: &Image) -> Option<Image> {
    let mut cube = source.clone();
    cube.reinterpret_stacked_2d_as_array(6).ok()?;
    cube.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    cube.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..ImageSamplerDescriptor::linear()
    });
    Some(cube)
}

/// Convert each painted sky source into a cubemap asset once loaded.
/// Failures (missing or malformed asset) leave that phase on the
/// procedural sky and are logged once.
fn install_free_skies(
    sources: Res<FreeSkySources>,
    mut images: ResMut<Assets<Image>>,
    mut free_sky: ResMut<FreeSky>,
    mut failed: Local<[bool; 3]>,
) {
    for index in 0..3 {
        if failed[index] {
            continue;
        }
        let (source, label) = match index {
            0 => (&sources.day, "day"),
            1 => (&sources.dusk, "dusk"),
            _ => (&sources.night, "night"),
        };
        let already_installed = match index {
            0 => free_sky.day.is_some(),
            1 => free_sky.dusk.is_some(),
            _ => free_sky.night.is_some(),
        };
        if already_installed {
            continue;
        }
        let Some(cube) = images
            .get(source)
            .cloned()
            .and_then(|img| image_as_cube(&img))
        else {
            if images.get(source).is_some() {
                failed[index] = true;
                crate::log_milestone(&format!(
                    "SKY freestylized {label} sky malformed; using procedural sky"
                ));
            }
            continue;
        };
        let handle = images.add(cube);
        match index {
            0 => free_sky.day = Some(handle),
            1 => free_sky.dusk = Some(handle),
            _ => free_sky.night = Some(handle),
        }
        crate::log_milestone(&format!("SKY freestylized {label} sky installed"));
    }
}

pub struct LightingPlugin;

impl Plugin for LightingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Lighting>()
            .init_resource::<GlobalAmbientLight>()
            .init_resource::<CurrentSky>()
            .init_resource::<FreeSkySources>()
            .init_resource::<FreeSky>()
            .add_systems(
                Startup,
                (
                    setup_celestial_lights,
                    setup_sky_image,
                    setup_ambient_particles,
                    setup_sun_flare,
                    setup_volumetric_fog_volume,
                ),
            )
            .add_systems(Update, apply_lighting.in_set(GameSet::Lighting))
            .add_systems(
                Update,
                (
                    install_free_skies,
                    update_ambient_particles,
                    update_sun_flare,
                    update_volumetric_fog_volume,
                )
                    .after(apply_lighting)
                    .in_set(GameSet::Lighting),
            );
    }
}

fn setup_celestial_lights(mut commands: Commands) {
    commands.insert_resource(DirectionalLightShadowMap {
        size: QualityPreset::Medium.shadow_map_size(),
    });

    commands.spawn((
        Name::new("Sun"),
        Sun,
        DirectionalLight {
            color: Color::WHITE,
            illuminance: SUN_MAX_ILLUMINANCE,
            // Shadows feed both the PBR pass and the volumetric light shafts.
            shadow_maps_enabled: true,
            // Slightly above the engine defaults (0.02 / 1.8): our cascades
            // have large texels at distance, where grazing faces otherwise
            // show acne stripes that crawl as the camera moves.
            shadow_depth_bias: 0.05,
            shadow_normal_bias: 2.0,
            ..default()
        },
        Transform::from_xyz(20.0, 50.0, 20.0).looking_at(Vec3::ZERO, Vec3::Y),
        CascadeShadowConfigBuilder {
            num_cascades: QualityPreset::Medium.shadow_cascades(),
            minimum_distance: 0.1,
            first_cascade_far_bound: QualityPreset::Medium.first_cascade_far_bound(),
            maximum_distance: QualityPreset::Medium.shadow_distance(),
            ..default()
        }
        .build(),
    ));

    commands.spawn((
        Name::new("Moon"),
        Moon,
        DirectionalLight {
            color: Color::srgb(0.55, 0.68, 1.0),
            illuminance: 0.0,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(-20.0, 50.0, 20.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

fn setup_volumetric_fog_volume(mut commands: Commands, lighting: Res<Lighting>) {
    let half = fog_volume_half_extent(lighting.quality);
    let params = sky_params(lighting.clock_time);
    commands.spawn((
        Name::new("Volumetric Fog"),
        VolumetricFogVolume,
        FogVolume {
            fog_color: fog_volume_color(&params),
            density_factor: fog_volume_density(params.day),
            absorption: FOG_VOLUME_ABSORPTION,
            scattering: FOG_VOLUME_SCATTERING,
            scattering_asymmetry: FOG_VOLUME_ASYMMETRY,
            light_tint: Color::WHITE,
            light_intensity: FOG_VOLUME_LIGHT_INTENSITY,
            ..default()
        },
        Transform::from_scale(Vec3::splat(half * 2.0)),
    ));
}

/// Whether the sun-scattered volumetric pass should run this frame.
///
/// The sun is the only volumetric light and its in-scattering is scaled by
/// the fog density: at night (or with zero brightness) the full-screen pass
/// would add nothing, so it is switched off entirely.
fn volumetric_wanted(lighting: &Lighting, params: &SkyParams) -> bool {
    lighting.quality.volumetric_enabled() && params.day > 0.001 && lighting.brightness > 0.0
}

/// Whether bloom should be on the camera this frame.
///
/// Bloom is a heavy multi-pass effect; it stays off on Android (which also
/// renders to an LDR target, so bloom has no HDR buffer to sample) and off
/// on Low quality everywhere.
fn bloom_is_wanted(quality: QualityPreset, bloom: f32) -> bool {
    quality.bloom_enabled() && bloom > 0.001 && post_effects_allowed()
}

/// Whether SSAO should be on the camera this frame (High-quality desktop
/// only; it is skipped on Android with the other heavy post passes).
fn ssao_is_wanted(quality: QualityPreset) -> bool {
    post_effects_allowed() && quality.ssao_enabled()
}

/// Keep the fog cube centered on the player and tuned to the time of day and
/// quality preset. Runs after `apply_lighting` so it sees the advanced clock.
///
/// Even while the volumetric pass is off at night the cube's density and
/// color are kept in sync (density fades to zero); only presets that never
/// render the pass skip the update entirely.
fn update_volumetric_fog_volume(
    lighting: Res<Lighting>,
    sky: Res<CurrentSky>,
    players: Query<&Transform, (With<Player>, Without<VolumetricFogVolume>)>,
    mut volumes: Query<(&mut Transform, &mut FogVolume), With<VolumetricFogVolume>>,
) {
    if !lighting.quality.volumetric_enabled() {
        return;
    }
    let params = sky.0;
    let Ok(player) = players.single() else {
        return;
    };
    let half = fog_volume_half_extent(lighting.quality);
    let density = fog_volume_density(params.day);
    let color = fog_volume_color(&params);
    let scale = Vec3::splat(half * 2.0);
    for (mut transform, mut fog) in &mut volumes {
        if transform.translation != player.translation {
            transform.translation = player.translation;
        }
        if transform.rotation != Quat::IDENTITY {
            transform.rotation = Quat::IDENTITY;
        }
        if transform.scale != scale {
            transform.scale = scale;
        }
        if fog.density_factor != density {
            fog.density_factor = density;
        }
        if fog.fog_color != color {
            fog.fog_color = color;
        }
        if fog.absorption != FOG_VOLUME_ABSORPTION {
            fog.absorption = FOG_VOLUME_ABSORPTION;
        }
        if fog.scattering != FOG_VOLUME_SCATTERING {
            fog.scattering = FOG_VOLUME_SCATTERING;
        }
        if fog.scattering_asymmetry != FOG_VOLUME_ASYMMETRY {
            fog.scattering_asymmetry = FOG_VOLUME_ASYMMETRY;
        }
        if fog.light_intensity != FOG_VOLUME_LIGHT_INTENSITY {
            fog.light_intensity = FOG_VOLUME_LIGHT_INTENSITY;
        }
        if fog.light_tint != Color::WHITE {
            fog.light_tint = Color::WHITE;
        }
    }
}

fn setup_sky_image(
    mut commands: Commands,
    lighting: Res<Lighting>,
    mut images: ResMut<Assets<Image>>,
) {
    let params = sky_params(lighting.clock_time);
    let face_size = lighting.quality.sky_face_size();
    let handle = images.add(build_sky_image(face_size, &params));
    commands.insert_resource(SkyImage {
        handle,
        face_size,
        timer: 0.0,
        last: Some(params),
    });
}

type SunQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut DirectionalLight,
        &'static mut Transform,
        &'static mut CascadeShadowConfig,
        Has<VolumetricLight>,
    ),
    (With<Sun>, Without<Moon>, Without<MainCamera>),
>;
type MoonQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut DirectionalLight, &'static mut Transform),
    (With<Moon>, Without<Sun>, Without<MainCamera>),
>;
type LightingCameraQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Skybox,
        &'static mut DistanceFog,
        Option<&'static mut Bloom>,
        &'static mut Msaa,
        Option<&'static mut Tonemapping>,
        Option<&'static mut ColorGrading>,
        Option<&'static mut Vignette>,
        Option<&'static mut Fxaa>,
        Option<&'static mut ScreenSpaceAmbientOcclusion>,
        Option<&'static mut VolumetricFog>,
        Option<&'static ShadowFilteringMethod>,
    ),
    (With<MainCamera>, Without<Sun>, Without<Moon>),
>;

/// Apply the [`Lighting`] resource to the sun, moon, sky, fog, bloom and
/// quality resources every frame.
#[allow(clippy::too_many_arguments)]
fn apply_lighting(
    virtual_time: Res<Time<Virtual>>,
    real_time: Res<Time<Real>>,
    mut lighting: ResMut<Lighting>,
    mut current_sky: ResMut<CurrentSky>,
    mut images: ResMut<Assets<Image>>,
    mut sky_image: ResMut<SkyImage>,
    free_sky: Res<FreeSky>,
    mut shadow_map: ResMut<DirectionalLightShadowMap>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut clear_color: ResMut<ClearColor>,
    mut last_quality: Local<Option<QualityPreset>>,
    benchmark: Res<BenchmarkControls>,
    mut sun_query: SunQuery,
    mut moon_query: MoonQuery,
    mut camera_query: LightingCameraQuery,
    mut commands: Commands,
) {
    // Advance the day/night cycle on virtual time (pauses with the game).
    // Benchmark scenarios can freeze the clock to isolate static lighting.
    let dt = virtual_time.delta_secs();
    if benchmark.day_night && lighting.day_cycle_hours_per_second != 0.0 && dt > 0.0 {
        lighting.clock_time =
            (lighting.clock_time + dt * lighting.day_cycle_hours_per_second).rem_euclid(24.0);
    }

    let params = sky_params(lighting.clock_time);
    if current_sky.0 != params {
        current_sky.0 = params;
    }
    let brightness = lighting.brightness.max(0.0);
    let quality = lighting.quality;
    let volumetric_wanted = volumetric_wanted(&lighting, &params);

    // Quality changes are rare; apply the expensive resource changes once.
    let quality_changed = *last_quality != Some(quality);
    if quality_changed {
        *last_quality = Some(quality);
        let shadow_size = quality.shadow_map_size();
        if shadow_map.size != shadow_size {
            shadow_map.size = shadow_size;
        }
    }

    // Sun. Every component write is guarded so paused frames and unchanged
    // settings do not mark lights, transforms and cascades as changed.
    if let Ok((entity, mut light, mut transform, mut cascade, has_volumetric)) =
        sun_query.single_mut()
    {
        let illuminance = SUN_MAX_ILLUMINANCE * params.day * brightness;
        if light.illuminance != illuminance {
            light.illuminance = illuminance;
        }
        let [r, g, b] = sun_color(params.twilight);
        let color = Color::srgb(r, g, b);
        if light.color != color {
            light.color = color;
        }
        let shadows = benchmark.shadows && sun_shadows_enabled(params.day);
        if light.shadow_maps_enabled != shadows {
            light.shadow_maps_enabled = shadows;
        }
        let dir = params.sun_dir.normalize_or_zero();
        let desired = Transform::from_translation(dir * 50.0).looking_at(Vec3::ZERO, Vec3::Y);
        if *transform != desired {
            *transform = desired;
        }
        if quality_changed {
            *cascade = CascadeShadowConfigBuilder {
                num_cascades: quality.shadow_cascades(),
                minimum_distance: 0.1,
                first_cascade_far_bound: quality.first_cascade_far_bound(),
                maximum_distance: quality.shadow_distance(),
                ..default()
            }
            .build();
        }
        if has_volumetric != volumetric_wanted {
            if volumetric_wanted {
                commands.entity(entity).insert(VolumetricLight);
            } else {
                commands.entity(entity).remove::<VolumetricLight>();
            }
        }
    }

    // Moon: opposite the sun, visible at night, no shadows.
    if let Ok((mut light, mut transform)) = moon_query.single_mut() {
        let illuminance = MOON_MAX_ILLUMINANCE * params.night * brightness;
        if light.illuminance != illuminance {
            light.illuminance = illuminance;
        }
        if light.shadow_maps_enabled {
            light.shadow_maps_enabled = false;
        }
        let moon_dir = (-params.sun_dir).normalize_or_zero();
        let desired = Transform::from_translation(moon_dir * 50.0).looking_at(Vec3::ZERO, Vec3::Y);
        if *transform != desired {
            *transform = desired;
        }
    }

    // Ambient light.
    let [ar, ag, ab] = ambient_color(params.day, params.twilight);
    let ambient_col = Color::srgb(ar, ag, ab);
    if ambient.color != ambient_col {
        ambient.color = ambient_col;
    }
    let ambient_brightness =
        BASE_AMBIENT_BRIGHTNESS * (0.2 + 0.8 * params.day) * lighting.ambient.max(0.0) * brightness;
    if ambient.brightness != ambient_brightness {
        ambient.brightness = ambient_brightness;
    }

    // Painted FreeStylized cubemap for the current phase when available;
    // the procedural cubemap is only rebuilt (and only used) for phases
    // whose painted sky has not loaded, so a missing asset can never
    // blank the sky. Benchmark scenarios can force the procedural path and
    // freeze its regeneration independently of the painted assets.
    let phase = sky_phase(&params);
    let painted_sky = if benchmark.force_procedural_sky {
        None
    } else {
        free_sky.handle_for(phase)
    };
    if painted_sky.is_none() {
        // Procedural sky cubemap. Rebuild immediately when the sky
        // resolution changes, otherwise refresh on a timer while the
        // time of day moves (unless the benchmark freezes regeneration).
        let face_size = quality.sky_face_size();
        let refresh_interval = quality.sky_refresh_interval();
        if benchmark.sky_refresh {
            sky_image.timer += real_time.delta_secs();
        }
        if face_size != sky_image.face_size {
            let image = build_sky_image(face_size, &params);
            sky_image.handle = images.add(image);
            sky_image.face_size = face_size;
            sky_image.timer = 0.0;
            sky_image.last = Some(params);
        } else if benchmark.sky_refresh
            && sky_image.last != Some(params)
            && sky_image.timer >= refresh_interval
        {
            if let Some(mut image) = images.get_mut(&sky_image.handle)
                && let Some(data) = image.data.as_mut()
            {
                write_sky_pixels(data, face_size, &params);
            }
            sky_image.timer = 0.0;
            sky_image.last = Some(params);
        }
    }
    let desired_sky_handle = painted_sky.unwrap_or_else(|| sky_image.handle.clone());

    let horizon = horizon_color(&params);
    let fog_color = Color::srgb(horizon[0], horizon[1], horizon[2]);
    if clear_color.0 != fog_color {
        clear_color.0 = fog_color;
    }

    // Camera-bound atmosphere: skybox, fog, bloom, MSAA, tone mapping.
    if let Ok((
        entity,
        mut skybox,
        mut fog,
        bloom,
        mut msaa,
        tonemapping,
        grading,
        vignette,
        fxaa,
        ssao,
        volumetric_fog,
        shadow_filter,
    )) = camera_query.single_mut()
    {
        if skybox.image.as_ref() != Some(&desired_sky_handle) {
            skybox.image = Some(desired_sky_handle.clone());
        }
        let skybox_brightness = SKYBOX_BASE_BRIGHTNESS * (0.1 + 0.9 * params.day) * brightness;
        if skybox.brightness != skybox_brightness {
            skybox.brightness = skybox_brightness;
        }
        if skybox.rotation != Quat::IDENTITY {
            skybox.rotation = Quat::IDENTITY;
        }

        if fog.color != fog_color {
            fog.color = fog_color;
        }
        let desired_density = fog_density(lighting.fog);
        let falloff_matches = matches!(
            fog.falloff,
            FogFalloff::ExponentialSquared { density } if density == desired_density
        );
        if !falloff_matches {
            fog.falloff = FogFalloff::ExponentialSquared {
                density: desired_density,
            };
        }

        // Bloom is a heavy multi-pass effect; it stays off on Android
        // (which renders to an LDR target) and off on Low quality everywhere.
        let bloom_wanted = bloom_is_wanted(quality, lighting.bloom);
        let desired_intensity =
            (lighting.bloom * BLOOM_MAX_INTENSITY).clamp(0.0, BLOOM_MAX_INTENSITY);
        match bloom {
            Some(mut active_bloom) => {
                if bloom_wanted {
                    if active_bloom.intensity != desired_intensity {
                        active_bloom.intensity = desired_intensity;
                    }
                } else {
                    commands.entity(entity).remove::<Bloom>();
                }
            }
            None => {
                if bloom_wanted {
                    commands.entity(entity).insert(Bloom {
                        intensity: desired_intensity,
                        ..Bloom::NATURAL
                    });
                }
            }
        }

        let target_msaa = quality.msaa();
        if msaa.samples() != target_msaa.samples() {
            *msaa = target_msaa;
        }

        // Volumetric fog / light shafts: no environment map, so ambient
        // contribution is zero; steps follow the quality preset. The camera
        // and sun components are removed whenever the pass is disabled
        // (all Android presets, night, zero brightness) so no full-screen
        // raymarch is recorded.
        match volumetric_fog {
            Some(mut active) => {
                if volumetric_wanted {
                    let steps = quality.volumetric_steps();
                    if active.step_count != steps {
                        active.step_count = steps;
                    }
                    if active.ambient_intensity != 0.0 {
                        active.ambient_intensity = 0.0;
                    }
                    if active.jitter != FOG_VOLUME_JITTER {
                        active.jitter = FOG_VOLUME_JITTER;
                    }
                } else {
                    commands.entity(entity).remove::<VolumetricFog>();
                }
            }
            None => {
                if volumetric_wanted {
                    commands.entity(entity).insert(VolumetricFog {
                        ambient_intensity: 0.0,
                        jitter: FOG_VOLUME_JITTER,
                        step_count: quality.volumetric_steps(),
                        ..default()
                    });
                }
            }
        }

        // Tone mapping curve and exposure (color grading).
        let desired_tonemapping = lighting.tone_mapping.to_component();
        match tonemapping {
            Some(mut active) => {
                if std::mem::discriminant(&*active) != std::mem::discriminant(&desired_tonemapping)
                {
                    *active = desired_tonemapping;
                }
            }
            None => {
                commands.entity(entity).insert(desired_tonemapping);
            }
        }
        let (grade_temperature, grade_tint) = time_of_day_grade(&params);
        match grading {
            Some(mut active_grading) => {
                if active_grading.global.exposure != lighting.exposure
                    || active_grading.global.post_saturation != COLOR_SATURATION
                    || active_grading.global.temperature != grade_temperature
                    || active_grading.global.tint != grade_tint
                {
                    active_grading.global.exposure = lighting.exposure;
                    active_grading.global.post_saturation = COLOR_SATURATION;
                    active_grading.global.temperature = grade_temperature;
                    active_grading.global.tint = grade_tint;
                }
            }
            None => {
                commands.entity(entity).insert(ColorGrading {
                    global: ColorGradingGlobal {
                        exposure: lighting.exposure,
                        post_saturation: COLOR_SATURATION,
                        temperature: grade_temperature,
                        tint: grade_tint,
                        ..default()
                    },
                    ..default()
                });
            }
        }

        // Vignette post effect (quality-gated: Medium/High on desktop
        // only; Android skips the full-screen pass at every preset).
        let vignette_wanted = quality.vignette_enabled() && lighting.vignette > 0.001;
        match vignette {
            Some(mut active_vignette) => {
                if vignette_wanted {
                    if active_vignette.intensity != lighting.vignette {
                        active_vignette.intensity = lighting.vignette;
                    }
                } else {
                    commands.entity(entity).remove::<Vignette>();
                }
            }
            None => {
                if vignette_wanted {
                    commands.entity(entity).insert(Vignette {
                        intensity: lighting.vignette,
                        ..default()
                    });
                }
            }
        }

        // FXAA smoothing where MSAA is off; SSAO only on High where allowed
        // (disabled on Android together with bloom).
        let fxaa_wanted = quality.fxaa_enabled();
        match fxaa {
            Some(_) => {
                if !fxaa_wanted {
                    commands.entity(entity).remove::<Fxaa>();
                }
            }
            None => {
                if fxaa_wanted {
                    commands.entity(entity).insert(Fxaa::default());
                }
            }
        }
        let ssao_wanted = ssao_is_wanted(quality);
        match ssao {
            Some(_) => {
                if !ssao_wanted {
                    commands
                        .entity(entity)
                        .remove::<ScreenSpaceAmbientOcclusion>();
                }
            }
            None => {
                if ssao_wanted {
                    commands
                        .entity(entity)
                        .insert(ScreenSpaceAmbientOcclusion::default());
                }
            }
        }

        // Android always uses the cheap single-tap hardware PCF shadow
        // filter, including High: the smoother 9-tap Gaussian costs nine
        // taps per lit fragment (18 in cascade overlap), which is too much
        // for the phone GPUs this build targets. Desktop keeps the engine
        // default (Gaussian).
        let hardware_shadow_filter = cfg!(target_os = "android");
        match shadow_filter {
            Some(_) => {
                if !hardware_shadow_filter {
                    commands.entity(entity).remove::<ShadowFilteringMethod>();
                }
            }
            None => {
                if hardware_shadow_filter {
                    commands
                        .entity(entity)
                        .insert(ShadowFilteringMethod::Hardware2x2);
                }
            }
        }
    }
}

/// One drifting ambient dust/firefly mote (small emissive cube).
#[derive(Component, Debug)]
struct AmbientParticle {
    velocity: Vec3,
    seed: f32,
}

/// Shared emissive material for ambient particles; its color/intensity is
/// animated by day/night.
#[derive(Resource, Debug)]
struct AmbientParticleMaterial {
    handle: Handle<StandardMaterial>,
}

/// Emissive multiplier that makes the motes visible after camera exposure.
const PARTICLE_EMISSIVE_SCALE: f32 = 60.0;

/// Number of ambient particles around the player.
///
/// Each mote is its own mesh draw, so Android uses a smaller budget; Low
/// hides the particles entirely.
#[cfg(target_os = "android")]
pub const AMBIENT_PARTICLE_COUNT: usize = 14;
/// Number of ambient particles around the player on desktop.
#[cfg(not(target_os = "android"))]
pub const AMBIENT_PARTICLE_COUNT: usize = 36;

/// Half-extent (meters) of the box particles stay inside around the player.
pub const AMBIENT_PARTICLE_RADIUS: f32 = 8.0;

fn setup_ambient_particles(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let size = 0.055;
    let mesh = meshes.add(Cuboid::new(size, size, size));
    let material = materials.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::new(0.6, 0.54, 0.42, 1.0),
        perceptual_roughness: 1.0,
        ..default()
    });
    commands.insert_resource(AmbientParticleMaterial {
        handle: material.clone(),
    });

    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % 1000) as f32 / 1000.0
    };
    for _ in 0..AMBIENT_PARTICLE_COUNT {
        let position = Vec3::new(
            (next() - 0.5) * 2.0 * AMBIENT_PARTICLE_RADIUS,
            0.3 + next() * 3.0,
            (next() - 0.5) * 2.0 * AMBIENT_PARTICLE_RADIUS,
        );
        let velocity = Vec3::new(
            (next() - 0.5) * 0.35,
            (next() - 0.5) * 0.1,
            (next() - 0.5) * 0.35,
        );
        commands.spawn((
            Name::new("Ambient Particle"),
            AmbientParticle {
                velocity,
                seed: next() * std::f32::consts::TAU,
            },
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(position),
        ));
    }
}

/// Quantized material state so the shared particle material asset is only
/// touched a few times per second instead of every frame.
type ParticleVisualState = Option<(u64, f32, f32)>;

#[allow(clippy::too_many_arguments)]
fn update_ambient_particles(
    time: Res<Time<Virtual>>,
    lighting: Res<Lighting>,
    sky: Res<CurrentSky>,
    material: Res<AmbientParticleMaterial>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    players: Query<&Transform, With<Player>>,
    mut particles: Query<(&mut Transform, &AmbientParticle, &mut Visibility), Without<Player>>,
    mut visual_state: Local<ParticleVisualState>,
) {
    let hidden = matches!(lighting.quality, QualityPreset::Low);
    if hidden {
        for (_, _, mut visibility) in &mut particles {
            if *visibility != Visibility::Hidden {
                *visibility = Visibility::Hidden;
            }
        }
        return;
    }

    let params = sky.0;
    // Animate the shared emissive material at ~15 Hz (and immediately when
    // day/night factors move while paused) rather than mutating the asset
    // every frame, which would re-extract/re-upload it continuously.
    let tick = (time.elapsed_secs() * 15.0) as u64;
    let state_changed = match *visual_state {
        None => true,
        Some((last_tick, last_day, last_night)) => {
            last_tick != tick
                || (last_day - params.day).abs() > 1e-4
                || (last_night - params.night).abs() > 1e-4
        }
    };
    if state_changed {
        let anim_time = tick as f32 / 15.0;
        let pulse = 0.75 + 0.25 * (anim_time * 2.0).sin();
        if let Some(mut material) = materials.get_mut(&material.handle) {
            // Warm dust by day, green-yellow fireflies at night. Intensity is
            // baked into the linear emissive color, which the camera exposure
            // then scales down; the scale below keeps the motes visible.
            let mixed = mix3([1.0, 0.9, 0.7], [0.55, 1.0, 0.45], params.night);
            let intensity =
                (0.25 + 0.6 * params.day + 1.4 * params.night) * pulse * PARTICLE_EMISSIVE_SCALE;
            material.emissive = LinearRgba::new(
                mixed[0] * intensity,
                mixed[1] * intensity,
                mixed[2] * intensity,
                1.0,
            );
        }
        *visual_state = Some((tick, params.day, params.night));
    }

    let center = players
        .single()
        .map(|transform| transform.translation)
        .unwrap_or_default();
    let dt = time.delta_secs();
    let elapsed = time.elapsed_secs();
    for (mut transform, particle, mut visibility) in &mut particles {
        if *visibility != Visibility::Visible {
            *visibility = Visibility::Visible;
        }
        transform.translation += particle.velocity * dt;
        // Bob gently around the drift path.
        transform.translation.y += (elapsed * 0.9 + particle.seed).sin() * 0.0015;
        for axis in [0, 1, 2] {
            let offset = transform.translation[axis] - center[axis];
            let limit = if axis == 1 {
                4.0
            } else {
                AMBIENT_PARTICLE_RADIUS
            };
            if offset > limit {
                transform.translation[axis] -= limit * 2.0;
            } else if offset < -limit {
                transform.translation[axis] += limit * 2.0;
            }
        }
        if transform.translation.y < 0.15 {
            transform.translation.y = 0.15;
        }
    }
}

/// Additive sun-flare billboard placed toward the sun each frame.
#[derive(Component, Debug)]
struct SunFlare;

/// Shared additive material for the sun flare; emissive intensity is
/// animated by sun visibility.
#[derive(Resource, Debug)]
struct SunFlareMaterial {
    handle: Handle<StandardMaterial>,
}

/// Soft radial disc texture (white center fading to black edges) used as
/// the flare's emissive map, so additive blending needs no alpha channel.
fn build_soft_disc_image() -> Image {
    const SIZE: u32 = 64;
    let mut data = vec![0u8; (SIZE * SIZE * 4) as usize];
    let center = (SIZE as f32 - 1.0) / 2.0;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt() / center;
            let falloff = (1.0 - dist).clamp(0.0, 1.0).powi(2);
            let value = (falloff * 255.0 + 0.5) as u8;
            let offset = ((y * SIZE + x) * 4) as usize;
            data[offset] = value;
            data[offset + 1] = value;
            data[offset + 2] = value;
            data[offset + 3] = 255;
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    image
}

fn setup_sun_flare(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let disc = images.add(build_soft_disc_image());
    let material = materials.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::new(0.0, 0.0, 0.0, 1.0),
        emissive_texture: Some(disc),
        alpha_mode: AlphaMode::Add,
        cull_mode: None,
        ..default()
    });
    commands.insert_resource(SunFlareMaterial {
        handle: material.clone(),
    });
    let mesh = meshes.add(Plane3d::new(Vec3::Z, Vec2::splat(11.0)).mesh());
    commands.spawn((
        Name::new("Sun Flare"),
        SunFlare,
        Mesh3d(mesh),
        MeshMaterial3d(material),
        Transform::from_xyz(0.0, -100.0, 0.0),
        Visibility::Hidden,
    ));
}

/// How visible the sun flare is: fades in as the sun enters the view,
/// stronger near the screen center, off at Low quality.
fn sun_flare_visibility(
    camera_forward: Vec3,
    sun_dir: Vec3,
    day: f32,
    quality: QualityPreset,
) -> f32 {
    if matches!(quality, QualityPreset::Low) {
        return 0.0;
    }
    let align = camera_forward
        .normalize_or_zero()
        .dot(sun_dir)
        .clamp(-1.0, 1.0);
    smoothstep(0.55, 0.95, align) * smoothstep(-0.08, 0.04, sun_dir.y) * (0.3 + 0.7 * day)
}

#[derive(Default)]
struct SunFlareState {
    material_lit: bool,
    last_intensity: f32,
}

#[allow(clippy::too_many_arguments)]
fn update_sun_flare(
    lighting: Res<Lighting>,
    sky: Res<CurrentSky>,
    flare_material: Res<SunFlareMaterial>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    cameras: Query<&Transform, (With<MainCamera>, Without<SunFlare>)>,
    mut flares: Query<(&mut Transform, &mut Visibility), With<SunFlare>>,
    mut state: Local<SunFlareState>,
) {
    let (Ok(camera_transform), Ok((mut transform, mut visibility))) =
        (cameras.single(), flares.single_mut())
    else {
        return;
    };
    let params = sky.0;
    let forward = camera_transform.rotation * Vec3::NEG_Z;
    let visibility_strength =
        sun_flare_visibility(forward, params.sun_dir, params.day, lighting.quality);
    let camera_pos = camera_transform.translation;
    if visibility_strength > 0.01 {
        let desired = Transform::from_translation(camera_pos + params.sun_dir * 70.0)
            .looking_at(camera_pos, Vec3::Y);
        if *transform != desired {
            *transform = desired;
        }
        if *visibility != Visibility::Visible {
            *visibility = Visibility::Visible;
        }
        let intensity = 2.2 * visibility_strength * lighting.brightness.max(0.0);
        if !state.material_lit || (intensity - state.last_intensity).abs() > 0.002 {
            if let Some(mut material) = materials.get_mut(&flare_material.handle) {
                material.emissive =
                    LinearRgba::new(intensity, intensity * 0.82, intensity * 0.55, 1.0);
            }
            state.material_lit = true;
            state.last_intensity = intensity;
        }
    } else {
        if *visibility != Visibility::Hidden {
            *visibility = Visibility::Hidden;
        }
        if state.material_lit {
            if let Some(mut material) = materials.get_mut(&flare_material.handle) {
                material.emissive = LinearRgba::new(0.0, 0.0, 0.0, 1.0);
            }
            state.material_lit = false;
            state.last_intensity = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sun_rises_east_and_sets_west() {
        let noon = sun_direction(12.0);
        assert!(noon.y > 0.9, "noon sun should be high: {noon:?}");
        let midnight = sun_direction(0.0);
        assert!(
            midnight.y < -0.9,
            "midnight sun should be below: {midnight:?}"
        );

        let sunrise = sun_direction(6.0);
        assert!(sunrise.y.abs() < 1e-5);
        assert!(sunrise.x > 0.9, "sunrise should be east (+X): {sunrise:?}");
        let sunset = sun_direction(18.0);
        assert!(sunset.y.abs() < 1e-5);
        assert!(sunset.x < -0.9, "sunset should be west (-X): {sunset:?}");

        // Wrapping: 26:00 == 2:00.
        assert!((sun_direction(26.0) - sun_direction(2.0)).length() < 1e-5);
        assert!((sun_direction(12.0).length() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn day_twilight_and_night_factors() {
        let noon = sky_params(12.0);
        assert!((noon.day - 1.0).abs() < 1e-4);
        assert!(noon.twilight < 1e-4);
        assert!(noon.night < 1e-4);

        let midnight = sky_params(0.0);
        assert!(midnight.day < 1e-4);
        assert!(midnight.twilight < 1e-4);
        assert!((midnight.night - 1.0).abs() < 1e-4);

        let sunrise = sky_params(6.0);
        assert!(sunrise.day > 0.2 && sunrise.day < 0.6);
        assert!(sunrise.twilight > 0.8);
        assert!(sunrise.night < 0.2);

        let afternoon = sky_params(17.5);
        assert!(afternoon.twilight > 0.3, "17:30 should have sunset glow");
    }

    #[test]
    fn quality_presets_scale_and_cycle() {
        assert_eq!(QualityPreset::Low.cycle(), QualityPreset::Medium);
        assert_eq!(QualityPreset::Medium.cycle(), QualityPreset::High);
        assert_eq!(QualityPreset::High.cycle(), QualityPreset::Low);

        assert_eq!(QualityPreset::default(), QualityPreset::Medium);

        let low = QualityPreset::Low;
        let medium = QualityPreset::Medium;
        let high = QualityPreset::High;
        // Desktop keeps three strictly distinct tiers; Android caps the
        // shadow map/cascade budgets, so those two may tie between tiers
        // there while Low < High still holds.
        assert!(low.shadow_map_size() <= medium.shadow_map_size());
        assert!(medium.shadow_map_size() <= high.shadow_map_size());
        assert!(low.shadow_cascades() <= medium.shadow_cascades());
        assert!(medium.shadow_cascades() <= high.shadow_cascades());
        assert!(low.shadow_map_size() < high.shadow_map_size());
        assert!(low.shadow_cascades() < high.shadow_cascades());
        if cfg!(target_os = "android") {
            assert_eq!(low.shadow_map_size(), 512);
            assert_eq!(medium.shadow_map_size(), 1024);
            assert_eq!(high.shadow_map_size(), 1024);
            assert_eq!(low.shadow_cascades(), 1);
            assert_eq!(medium.shadow_cascades(), 1);
            assert_eq!(high.shadow_cascades(), 2);
        } else {
            assert!(low.shadow_map_size() < medium.shadow_map_size());
            assert!(medium.shadow_map_size() < high.shadow_map_size());
            assert!(low.shadow_cascades() < medium.shadow_cascades());
            assert!(medium.shadow_cascades() < high.shadow_cascades());
        }
        assert!(low.shadow_distance() < medium.shadow_distance());
        assert!(medium.shadow_distance() < high.shadow_distance());
        assert!(!low.bloom_enabled());
        assert!(medium.bloom_enabled());
        assert!(high.bloom_enabled());
        assert_eq!(low.msaa().samples(), 1);
        assert_eq!(medium.msaa().samples(), 1);
        assert_eq!(
            high.msaa().samples(),
            if cfg!(target_os = "android") { 1 } else { 4 }
        );
        assert!(low.sky_face_size() < high.sky_face_size());
        assert!(low.sky_refresh_interval() > high.sky_refresh_interval());
        for preset in QualityPreset::ALL {
            assert!(preset.shadow_map_size().is_power_of_two());
            assert!(preset.shadow_cascades() >= 1);
            assert!(preset.sky_face_size() >= 16);
        }
    }

    #[test]
    fn volumetric_fog_volume_stays_within_shadow_cascades() {
        let max_camera_offset = crate::constants::studs(crate::camera::MAX_DISTANCE_STUDS);
        for preset in QualityPreset::ALL {
            if preset.volumetric_enabled() {
                // Only the presets that actually record the raymarch need the
                // fog cube inside the sun's shadow cascades. Android disables
                // the pass everywhere, so its shadow ranges can ignore this.
                let corner = fog_volume_half_extent(preset) * 3.0_f32.sqrt();
                assert!(
                    corner + max_camera_offset < preset.shadow_distance(),
                    "{preset:?}: fog corner {corner} + camera offset {max_camera_offset} \
                     exceeds shadow distance {}",
                    preset.shadow_distance()
                );
                assert!(preset.volumetric_steps() >= 4);
            } else {
                assert_eq!(preset.volumetric_steps(), 0);
            }
        }
        #[cfg(target_os = "android")]
        {
            for preset in QualityPreset::ALL {
                assert!(!preset.volumetric_enabled());
                assert_eq!(preset.volumetric_steps(), 0);
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            for preset in QualityPreset::ALL {
                assert!(preset.volumetric_enabled());
            }
            assert!(
                QualityPreset::Low.volumetric_steps() < QualityPreset::Medium.volumetric_steps()
            );
            assert!(
                QualityPreset::Medium.volumetric_steps() < QualityPreset::High.volumetric_steps()
            );
        }
    }

    #[test]
    fn volumetric_fog_density_and_tint_follow_daylight() {
        let noon = sky_params(12.0);
        let midnight = sky_params(0.0);
        let day_density = fog_volume_density(noon.day);
        let night_density = fog_volume_density(midnight.day);
        // Night has no volumetric light, so fog density fades to zero instead
        // of dimming the background.
        assert_eq!(night_density, 0.0);
        assert!((day_density - FOG_VOLUME_DENSITY).abs() < 1e-5);
        assert!(day_density <= FOG_VOLUME_DENSITY * 1.0001);
        assert!(fog_volume_density(0.5) > 0.0 && fog_volume_density(0.5) < day_density);
        assert_eq!(fog_volume_density(2.0), FOG_VOLUME_DENSITY);
        assert_eq!(fog_volume_density(-1.0), 0.0);

        // Noon extinction stays light: even a ray crossing the whole High
        // fog cube, or starting at the maximum camera orbit offset, keeps
        // over 85% of the background light, while scattering (with the light
        // gain) still produces clearly readable shafts.
        let high_side = fog_volume_half_extent(QualityPreset::High) * 2.0;
        let transmittance = fog_volume_transmittance(high_side, noon.day);
        assert!(
            transmittance > 0.85,
            "volumetric fog darkens too much: transmittance {transmittance}"
        );
        assert!(transmittance < 1.0);
        let worst_ray = fog_volume_half_extent(QualityPreset::High) * 3.0_f32.sqrt()
            + crate::constants::studs(crate::camera::MAX_DISTANCE_STUDS);
        let worst_transmittance = fog_volume_transmittance(worst_ray, noon.day);
        assert!(
            worst_transmittance > 0.85,
            "worst-case volumetric fog ray (> {worst_ray} m) darkens too much: \
             transmittance {worst_transmittance}"
        );
        let medium_side = fog_volume_half_extent(QualityPreset::Medium) * 2.0;
        assert!(fog_volume_transmittance(medium_side, noon.day) > transmittance);
        assert_eq!(fog_volume_transmittance(1000.0, midnight.day), 1.0);
        const {
            assert!(FOG_VOLUME_ABSORPTION < FOG_VOLUME_SCATTERING * 0.1);
        }
        let in_scatter_per_meter =
            FOG_VOLUME_DENSITY * FOG_VOLUME_SCATTERING * FOG_VOLUME_LIGHT_INTENSITY;
        assert!(
            (0.014..0.016).contains(&in_scatter_per_meter),
            "in-scattering coefficient drifted: {in_scatter_per_meter}"
        );

        let noon_linear = fog_volume_color(&noon).to_linear();
        let night_linear = fog_volume_color(&midnight).to_linear();
        let noon_luma = noon_linear.red + noon_linear.green + noon_linear.blue;
        let night_luma = night_linear.red + night_linear.green + night_linear.blue;
        assert!(noon_luma > night_luma * 3.0);
    }

    #[test]
    fn volumetric_pass_runs_only_in_daylight_when_enabled() {
        let mut lighting = Lighting::default();
        let noon = sky_params(12.0);
        let midnight = sky_params(0.0);

        lighting.quality = QualityPreset::High;
        assert!(!volumetric_wanted(&lighting, &midnight));
        assert!(!volumetric_wanted(&lighting, &sky_params(5.0)));
        assert_eq!(
            volumetric_wanted(&lighting, &noon),
            !cfg!(target_os = "android")
        );

        lighting.brightness = 0.0;
        assert!(!volumetric_wanted(&lighting, &noon));

        lighting.brightness = 1.0;
        #[cfg(target_os = "android")]
        {
            // Android never records the volumetric pass at any preset.
            for quality in QualityPreset::ALL {
                lighting.quality = quality;
                assert!(!volumetric_wanted(&lighting, &noon));
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            assert!(volumetric_wanted(&lighting, &noon));
            lighting.quality = QualityPreset::Medium;
            assert!(volumetric_wanted(&lighting, &noon));
        }
    }

    #[test]
    fn quality_gates_post_effects() {
        let (low, medium, high) = (
            QualityPreset::Low,
            QualityPreset::Medium,
            QualityPreset::High,
        );
        assert!(!low.vignette_enabled());
        assert_eq!(medium.vignette_enabled(), !cfg!(target_os = "android"));
        assert_eq!(high.vignette_enabled(), !cfg!(target_os = "android"));
        assert!(!low.fxaa_enabled());
        assert_eq!(medium.fxaa_enabled(), !cfg!(target_os = "android"));
        assert!(!high.fxaa_enabled());
        assert!(!low.ssao_enabled() && !medium.ssao_enabled() && high.ssao_enabled());
        assert_eq!(post_effects_allowed(), !cfg!(target_os = "android"));
        assert!(!bloom_is_wanted(low, 1.0));
        assert!(!bloom_is_wanted(medium, 0.0));
        assert!(!ssao_is_wanted(low) && !ssao_is_wanted(medium));
        if post_effects_allowed() {
            assert!(bloom_is_wanted(medium, 0.15));
            assert!(bloom_is_wanted(high, 0.15));
            assert!(ssao_is_wanted(high));
        } else {
            assert!(!bloom_is_wanted(medium, 1.0));
            assert!(!bloom_is_wanted(high, 1.0));
            assert!(!ssao_is_wanted(high));
        }
    }

    #[test]
    fn sky_refresh_interval_trades_cpu_for_quality() {
        let (low, medium, high) = (
            QualityPreset::Low,
            QualityPreset::Medium,
            QualityPreset::High,
        );
        assert!(low.sky_refresh_interval() > medium.sky_refresh_interval());
        assert!(medium.sky_refresh_interval() > high.sky_refresh_interval());
        assert!(high.sky_refresh_interval() > 0.0);
        #[cfg(target_os = "android")]
        {
            assert_eq!(low.sky_refresh_interval(), 1.5);
            assert_eq!(medium.sky_refresh_interval(), 1.2);
            assert_eq!(high.sky_refresh_interval(), 0.8);
            assert_eq!(low.sky_face_size(), 32);
            assert_eq!(medium.sky_face_size(), 64);
            assert_eq!(high.sky_face_size(), 96);
            assert_eq!(low.volumetric_steps(), 0);
            assert_eq!(medium.volumetric_steps(), 0);
            assert_eq!(high.volumetric_steps(), 0);
        }
        #[cfg(not(target_os = "android"))]
        {
            assert_eq!(low.sky_refresh_interval(), 0.5);
            assert_eq!(medium.sky_refresh_interval(), 0.3);
            assert_eq!(high.sky_refresh_interval(), 0.2);
            assert_eq!(low.volumetric_steps(), 8);
            assert_eq!(medium.volumetric_steps(), 16);
            assert_eq!(high.volumetric_steps(), 28);
        }
    }

    #[test]
    fn bundled_painted_skies_exist() {
        // Guards against committing the FreeSky loader without the assets
        // (phases would silently fall back to the procedural sky).
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for path in [FREE_SKY_DAY_PATH, FREE_SKY_DUSK_PATH, FREE_SKY_NIGHT_PATH] {
            let file = root.join("assets").join(path);
            assert!(file.is_file(), "missing bundled sky: {}", file.display());
            let header = std::fs::read(&file).expect("sky readable");
            assert_eq!(&header[..8], b"\x89PNG\r\n\x1a\n", "{path} is not a PNG");
        }
    }

    #[test]
    fn ambient_particle_budget_is_reduced_on_android() {
        let count = AMBIENT_PARTICLE_COUNT;
        let expected = if cfg!(target_os = "android") { 14 } else { 36 };
        assert_eq!(count, expected);
    }

    #[test]
    fn sky_phase_follows_time_of_day() {
        assert_eq!(sky_phase(&sky_params(12.0)), SkyPhase::Day);
        assert_eq!(sky_phase(&sky_params(14.0)), SkyPhase::Day);
        assert_eq!(sky_phase(&sky_params(6.0)), SkyPhase::Dusk);
        assert_eq!(sky_phase(&sky_params(17.5)), SkyPhase::Dusk);
        assert_eq!(sky_phase(&sky_params(18.5)), SkyPhase::Night);
        assert_eq!(sky_phase(&sky_params(0.0)), SkyPhase::Night);
        assert_eq!(sky_phase(&sky_params(22.0)), SkyPhase::Night);
    }

    #[test]
    fn sun_shadows_follow_day_threshold() {
        assert!(!sun_shadows_enabled(0.0));
        assert!(!sun_shadows_enabled(0.01));
        assert!(sun_shadows_enabled(0.02));
        assert!(sun_shadows_enabled(1.0));
    }

    #[test]
    fn noon_sun_to_ambient_ratio_stays_readable() {
        // The lighting shader divides the directional term by PI but not
        // the ambient term, so this is the effective lit/shadow ratio.
        let ratio = (SUN_MAX_ILLUMINANCE / std::f32::consts::PI) / BASE_AMBIENT_BRIGHTNESS;
        assert!(
            (2.0..3.0).contains(&ratio),
            "noon sun/ambient ratio drifted out of the readable band: {ratio}"
        );

        // Ambient daylight fill must stay desaturated (no channel may run
        // far ahead of the others) so shadows do not tint electric blue.
        let ambient = ambient_color(1.0, 0.0);
        let spread = ambient.iter().copied().fold(f32::MIN, f32::max)
            - ambient.iter().copied().fold(f32::MAX, f32::min);
        assert!(spread < 0.3, "ambient daylight too saturated: {ambient:?}");
    }

    #[test]
    fn sun_flare_fades_in_toward_the_sun() {
        let sun = Vec3::new(0.0, 0.8, 0.0).normalize();
        // Looking straight at the sun in daylight: fully visible.
        let facing = sun_flare_visibility(sun, sun, 1.0, QualityPreset::Medium);
        assert!(
            facing > 0.9,
            "facing the sun should show the flare: {facing}"
        );
        // Looking away: no flare.
        assert_eq!(
            sun_flare_visibility(-sun, sun, 1.0, QualityPreset::Medium),
            0.0
        );
        // Sun below the horizon: no flare.
        assert_eq!(
            sun_flare_visibility(Vec3::Z, Vec3::NEG_Y, 0.0, QualityPreset::High),
            0.0
        );
        // Low quality never shows it.
        assert_eq!(sun_flare_visibility(sun, sun, 1.0, QualityPreset::Low), 0.0);
    }

    #[test]
    fn tone_mapping_presets_cycle_and_label() {
        assert_eq!(ToneMappingPreset::Aces.cycle(), ToneMappingPreset::Reinhard);
        assert_eq!(
            ToneMappingPreset::Reinhard.cycle(),
            ToneMappingPreset::Linear
        );
        assert_eq!(ToneMappingPreset::Linear.cycle(), ToneMappingPreset::None);
        assert_eq!(ToneMappingPreset::None.cycle(), ToneMappingPreset::Aces);
        assert_eq!(ToneMappingPreset::default(), ToneMappingPreset::Aces);
        assert_eq!(ToneMappingPreset::Aces.label(), "ACES");
        assert_ne!(
            std::mem::discriminant(&ToneMappingPreset::Aces.to_component()),
            std::mem::discriminant(&ToneMappingPreset::None.to_component())
        );

        let lighting = Lighting::default();
        assert_eq!(lighting.tone_mapping, ToneMappingPreset::Aces);
        assert_eq!(lighting.exposure, 0.45);
        assert!((0.0..=1.0).contains(&lighting.vignette));
    }

    #[test]
    fn cubemap_faces_center_on_axes() {
        let expect = |face: u32, axis: Vec3| {
            let dir = cubemap_direction(face, 0.5, 0.5);
            assert!(
                dir.distance(axis) < 1e-5,
                "face {face}: {dir:?} != {axis:?}"
            );
        };
        expect(0, Vec3::X);
        expect(1, Vec3::NEG_X);
        expect(2, Vec3::Y);
        expect(3, Vec3::NEG_Y);
        expect(4, Vec3::Z);
        expect(5, Vec3::NEG_Z);
    }

    #[test]
    fn sky_pixels_are_complete_and_day_brighter_than_night() {
        let size = 8u32;
        let day = sky_params(12.0);
        let night = sky_params(0.0);

        let mut day_data = vec![0u8; (size * size * 6 * 4) as usize];
        let mut night_data = vec![0u8; (size * size * 6 * 4) as usize];
        write_sky_pixels(&mut day_data, size, &day);
        write_sky_pixels(&mut night_data, size, &night);

        let total = |data: &[u8]| -> u64 {
            data.as_chunks::<4>()
                .0
                .iter()
                .map(|px| px[0] as u64 + px[1] as u64 + px[2] as u64)
                .sum()
        };
        assert!(total(&day_data) > total(&night_data) * 2);
        assert!(day_data.as_chunks::<4>().0.iter().all(|px| px[3] == 255));

        // Upward direction at noon is blue-dominant.
        let zenith = sky_color(Vec3::Y, &day);
        assert!(zenith[2] > zenith[0]);
        let _ = night_data;
    }

    #[test]
    fn sky_image_is_a_six_layer_cube() {
        let params = sky_params(12.0);
        let image = build_sky_image(16, &params);
        assert_eq!(image.texture_descriptor.size.width, 16);
        assert_eq!(image.texture_descriptor.size.height, 16);
        assert_eq!(image.texture_descriptor.size.depth_or_array_layers, 6);
        let view = image
            .texture_view_descriptor
            .as_ref()
            .expect("view descriptor");
        assert_eq!(view.dimension, Some(TextureViewDimension::Cube));
        assert_eq!(image.data.as_ref().map(Vec::len), Some(16 * 16 * 6 * 4));
    }

    #[test]
    fn clouds_stay_above_horizon_and_are_deterministic() {
        let params = sky_params(12.0);
        assert_eq!(cloud_coverage(Vec3::NEG_Y, &params), 0.0);
        assert_eq!(cloud_coverage(Vec3::ZERO, &params), 0.0);
        let dir = Vec3::new(0.3, 0.8, 0.4);
        let first = cloud_coverage(dir, &params);
        assert!((0.0..=1.0).contains(&first));
        assert_eq!(first, cloud_coverage(dir, &params));
        assert!((first - cloud_coverage(dir * 3.0, &params)).abs() < 1e-5);

        // Clouds are bright by day and dim at night, and lit edges are
        // brighter than shadowed cores.
        let day = cloud_tint(&sky_params(12.0), 1.0);
        let night = cloud_tint(&sky_params(0.0), 1.0);
        assert!(day[0] > night[0] && day[2] >= night[2]);
        assert!(day[0] > cloud_tint(&sky_params(12.0), 0.0)[0]);

        // Cirrus and cumulus stay above the horizon.
        assert_eq!(cirrus_coverage(Vec3::NEG_Y, &params), 0.0);
        assert!((0.0..=1.0).contains(&cirrus_coverage(dir, &params)));
        assert!((0.0..=1.0).contains(&cloud_light(dir, &params)));
    }

    /// Pre-v30 sky color computed with the full five-octave FBM at every
    /// sample and `powf` exponents, used to prove optimizations are exact.
    fn reference_sky_color(direction: Vec3, params: &SkyParams) -> [f32; 3] {
        let dir = direction.normalize_or_zero();
        let (zenith, horizon) = sky_palette(params);
        let up = dir.y.clamp(0.0, 1.0);
        let mut color = if dir.y >= 0.0 {
            let t = up.powf(0.42);
            mix3(horizon, zenith, t)
        } else {
            let ground = [horizon[0] * 0.24, horizon[1] * 0.25, horizon[2] * 0.28];
            let t = (-dir.y).clamp(0.0, 1.0).powf(0.45);
            mix3(horizon, ground, t)
        };

        let flat = Vec3::new(dir.x, 0.0, dir.z).normalize_or_zero();
        let sun_flat = Vec3::new(params.sun_dir.x, 0.0, params.sun_dir.z).normalize_or_zero();
        let toward_sun = (flat.dot(sun_flat) * 0.5 + 0.5).clamp(0.0, 1.0);
        let horizon_band = (1.0 - up).powf(6.0);
        let haze =
            horizon_band * (0.2 + 0.8 * toward_sun.powi(2)) * (0.06 + 0.34 * params.twilight);
        color = add3(
            color,
            mix3([0.55, 0.62, 0.78], [1.0, 0.55, 0.28], params.twilight),
            haze,
        );
        let belt = horizon_band * (1.0 - toward_sun) * params.twilight * 0.22;
        color = add3(color, [0.62, 0.33, 0.52], belt);

        let sun_amount = dir.dot(params.sun_dir).max(0.0);
        let sun_visibility = smoothstep(-0.08, 0.04, params.sun_dir.y);
        if sun_visibility > 0.0 {
            let halo = sun_amount.powf(5.0) * 0.1 * sun_visibility * (0.4 + 0.6 * params.twilight);
            let glow = sun_amount.powf(28.0) * 0.45 * sun_visibility * (0.35 + 0.65 * params.day);
            let disc = smoothstep(0.999, 0.9997, sun_amount) * 1.35 * sun_visibility;
            color = add3(color, [1.0, 0.55, 0.28], halo);
            color = add3(color, [1.0, 0.8, 0.52], glow);
            color = add3(color, [1.0, 0.97, 0.88], disc);
        }

        if params.night > 0.0 {
            let moon_amount = dir.dot(-params.sun_dir).max(0.0);
            let halo = moon_amount.powf(48.0) * 0.2 * params.night;
            let disc = smoothstep(0.9992, 0.9997, moon_amount) * 0.9 * params.night;
            color = add3(color, [0.55, 0.66, 1.0], halo);
            color = add3(color, [0.86, 0.9, 1.0], disc);
            let star = star_brightness(dir) * params.night * smoothstep(0.02, 0.22, dir.y);
            color = add3(color, [0.95, 0.97, 1.0], star);
        }

        // Clouds with the full (non-early-exit) FBM at every step.
        let clouds = if dir.y > 0.03 {
            let p = cloud_plane(dir, 0.62, params);
            smoothstep(0.52, 0.66, cloud_fbm(p)) * smoothstep(0.02, 0.2, dir.y)
        } else {
            0.0
        };
        if clouds > 0.0 {
            let p = cloud_plane(dir, 0.62, params);
            let sun_offset = Vec2::new(params.sun_dir.x, params.sun_dir.z) * 0.12;
            let here = cloud_fbm(p);
            let toward_sun = cloud_fbm(p + sun_offset);
            let lit = smoothstep(-0.02, 0.06, here - toward_sun);
            let shade = 1.0 - clouds * 0.12;
            let tint = cloud_tint(params, lit);
            let tint = [tint[0] * shade, tint[1] * shade, tint[2] * shade];
            color = mix3(color, tint, clouds * 0.95);
        }
        if dir.y > 0.05 {
            let p = cloud_plane(dir, 1.1, params) * Vec2::new(1.0, 2.6);
            let n = cloud_fbm(p * 0.55);
            let cirrus = smoothstep(0.55, 0.72, n) * smoothstep(0.05, 0.28, dir.y) * 0.22;
            if cirrus > 0.0 {
                let tint = cloud_tint(params, 0.8);
                color = mix3(color, tint, cirrus * (0.4 + 0.6 * params.day));
            }
        }

        clamp3(color)
    }

    #[test]
    fn optimized_sky_matches_reference_fbm() {
        let mut clouded = 0usize;
        for clock in [0.0, 5.0, 6.0, 12.0, 17.5, 18.5, 22.0] {
            let params = sky_params(clock);
            let frame = SkyFrame::new(&params);
            let mut directions = vec![Vec3::Y, Vec3::NEG_Y, params.sun_dir, -params.sun_dir];
            for yi in 0..9 {
                let y = -0.35 + yi as f32 * 0.16;
                for xi in 0..12 {
                    let angle = xi as f32 / 12.0 * std::f32::consts::TAU;
                    directions
                        .push(Vec3::new(angle.cos() * 0.85, y, angle.sin() * 0.85).normalize());
                }
            }
            for dir in directions {
                let expected = reference_sky_color(dir, &params);
                let actual = sky_color_with_frame(dir, &params, &frame);
                for channel in 0..3 {
                    assert!(
                        (actual[channel] - expected[channel]).abs() < 2e-4,
                        "sky mismatch at clock {clock}, dir {dir:?}, channel {channel}: \
                         actual {actual:?} expected {expected:?}"
                    );
                }
                if cloud_coverage(dir, &params) > 0.0 {
                    clouded += 1;
                }
            }
        }
        assert!(clouded > 0, "reference test never sampled a cloud");
    }

    #[test]
    fn cloud_early_exits_match_full_fbm() {
        let mut saw_some = false;
        let mut saw_none = false;
        let mut saw_cloud = false;
        let mut saw_cirrus = false;
        for clock in [0.0, 6.0, 12.0, 17.5, 22.0] {
            let params = sky_params(clock);
            let wind = cloud_wind(&params);
            let sun_offset = Vec2::new(params.sun_dir.x, params.sun_dir.z) * 0.12;
            for yi in 0..8 {
                let y = 0.25 + yi as f32 * 0.09;
                for xi in 0..12 {
                    let x = ((xi % 6) as f32 - 2.5) * 0.55;
                    let z = ((xi * 5) % 7) as f32 * 0.4 - 1.2;
                    let dir = Vec3::new(x, y, z).normalize();

                    let p = cloud_plane_with_wind(dir, 0.62, wind);
                    let here = cloud_fbm(p);
                    match cloud_fbm_at_least(p, 0.52) {
                        Some(fast) => {
                            assert_eq!(fast, here);
                            saw_some = true;
                        }
                        None => {
                            assert!(here <= 0.52);
                            saw_none = true;
                        }
                    }

                    let cirrus_point =
                        cloud_plane_with_wind(dir, 1.1, wind) * Vec2::new(1.0, 2.6) * 0.55;
                    let cirrus_fast = cloud_fbm_smoothstep(cirrus_point, 0.55, 0.72);
                    let cirrus_full = smoothstep(0.55, 0.72, cloud_fbm(cirrus_point));
                    assert!((cirrus_fast - cirrus_full).abs() < 1e-6);
                    if cirrus_fast > 0.0 {
                        saw_cirrus = true;
                    }

                    let lit_fast = cloud_lit_from(here, p + sun_offset);
                    let lit_full = smoothstep(-0.02, 0.06, here - cloud_fbm(p + sun_offset));
                    assert!((lit_fast - lit_full).abs() < 1e-6);

                    // The public helpers agree with the raw formulas. They
                    // recompute the wind phase from the clock, so allow a
                    // little trig rounding relative to the precomputed wind.
                    let coverage_ref = smoothstep(0.52, 0.66, here) * smoothstep(0.02, 0.2, dir.y);
                    assert!((cloud_coverage(dir, &params) - coverage_ref).abs() < 1e-5);
                    if coverage_ref > 0.0 {
                        saw_cloud = true;
                    }
                    assert!((cloud_light(dir, &params) - lit_full).abs() < 1e-5);
                    let cirrus_ref = smoothstep(0.55, 0.72, cloud_fbm(cirrus_point))
                        * smoothstep(0.05, 0.28, dir.y)
                        * 0.22;
                    assert!((cirrus_coverage(dir, &params) - cirrus_ref).abs() < 1e-5);
                }
            }
        }
        assert!(
            saw_some && saw_none,
            "early-exit branches were not both hit"
        );
        assert!(
            saw_cloud && saw_cirrus,
            "cloud samples never reached tinting"
        );
    }

    #[test]
    fn fog_density_is_monotonic_and_bounded() {
        assert_eq!(fog_density(0.0), 0.0);
        assert!(fog_density(0.5) < fog_density(1.0));
        assert_eq!(fog_density(2.0), fog_density(1.0));
        assert_eq!(fog_density(-1.0), 0.0);
        assert!(fog_density(1.0) > 0.0);
    }

    #[test]
    fn dither_offsets_are_balanced_and_bounded() {
        let mut sum = 0.0;
        for y in 0..4 {
            for x in 0..4 {
                let offset = dither_offset(x, y);
                assert!((-0.5..=0.5).contains(&offset));
                sum += offset;
            }
        }
        assert!(sum.abs() < 1e-5, "mean dither should be zero: {sum}");
        assert_eq!(dither_offset(1, 2), dither_offset(5, 6));
    }

    #[test]
    fn twilight_horizon_glows_toward_the_sun() {
        let params = sky_params(6.0);
        let toward = Vec3::new(params.sun_dir.x, 0.05, params.sun_dir.z).normalize_or_zero();
        let away = Vec3::new(-toward.x, 0.05, -toward.z).normalize_or_zero();
        let warm = sky_color(toward, &params);
        let cool = sky_color(away, &params);
        assert!(
            warm[0] - warm[2] > cool[0] - cool[2],
            "sun side should be warmer: warm={warm:?} cool={cool:?}"
        );
    }

    #[test]
    fn grade_warms_twilight_and_cools_night() {
        let (noon_temperature, noon_tint) = time_of_day_grade(&sky_params(12.0));
        assert!(noon_temperature.abs() < 1e-4);
        assert!(noon_tint.abs() < 1e-4);

        let (twilight_temperature, twilight_tint) = time_of_day_grade(&sky_params(6.0));
        assert!(twilight_temperature > 0.0);
        assert!(twilight_tint > 0.0);

        let (night_temperature, night_tint) = time_of_day_grade(&sky_params(0.0));
        assert!(night_temperature < 0.0);
        assert!(night_tint < 0.0);
    }

    #[test]
    fn clock_formatting_and_presets() {
        assert_eq!(format_clock_time(14.0), "14:00");
        assert_eq!(format_clock_time(6.5), "06:30");
        assert_eq!(format_clock_time(23.999), "00:00");
        assert_eq!(format_clock_time(-1.0), "23:00");

        assert_eq!(next_time_preset(14.0), 17.5);
        assert_eq!(next_time_preset(17.5), 22.0);
        assert_eq!(next_time_preset(22.0), 6.0);
        assert_eq!(next_time_preset(6.0), 12.0);

        let lighting = Lighting::default();
        assert_eq!(lighting.clock_label(), "14:00");
        assert!(lighting.cycle_enabled());
        assert!(lighting.clock_time >= 0.0 && lighting.clock_time < 24.0);
        assert!((0.0..=1.0).contains(&lighting.fog));
        assert!((0.0..=1.0).contains(&lighting.bloom));
    }
}
