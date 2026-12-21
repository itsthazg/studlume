//! StudLume: a 3D template experience built on
//! the 3D engine and physics library, targeting Android (and desktop for development).
//!
//! Module layout:
//! - [`constants`]: studs-to-meters conversion and template defaults
//! - [`player`]: R6 avatar, physics body and movement
//! - [`camera`]: third-person orbit camera
//! - [`input`]: touch and keyboard/mouse input
//! - [`lighting`]: sun, sky, fog, bloom and day/night cycle
//! - [`ui`]: Game HUD, pause menu and touch overlay
//! - [`templates`]: template registry and world builders
//! - [`loading`]: boot splash, loading screen and main menu flow

pub mod camera;
pub mod constants;
pub mod fonts;
pub mod input;
pub mod lighting;
pub mod loading;
pub mod player;
pub mod templates;
pub mod ui;

#[cfg(any(target_os = "android", test))]
mod android_gles;

use avian3d::prelude::*;
use bevy::{log::LogPlugin, prelude::*, window::WindowResolution, winit::WinitSettings};
use bevy_render::{
    RenderPlugin,
    renderer::{RenderAdapterInfo, RenderDevice},
    settings::{Backends, Gles3MinorVersion, WgpuLimits, WgpuSettings},
};

use crate::constants::GRAVITY;

/// Top-level application state. The app boots through the splash and
/// loading screens straight into gameplay; gameplay pauses in
/// [`AppState::Paused`]. (`MainMenu` is retained off the startup path.)
#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppState {
    #[default]
    Boot,
    Loading,
    MainMenu,
    Playing,
    Paused,
}

/// Ordered system sets for the `Update` schedule.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GameSet {
    /// Gather touch, keyboard and mouse input into `PlayerInput`.
    Input,
    /// Orbit camera rotation and follow.
    Camera,
    /// Character controller and procedural animation.
    Movement,
    /// Lighting, sky and atmosphere.
    Lighting,
    /// HUD, touch overlay and menus.
    Ui,
}

/// Renderer backend per platform: OpenGL ES (latest supported) on Android,
/// OpenGL on Linux PCs, DirectX 12 on Windows PCs, engine default elsewhere.
fn platform_backends() -> Option<Backends> {
    if cfg!(target_os = "android") || cfg!(target_os = "linux") {
        Some(Backends::GL)
    } else if cfg!(target_os = "windows") {
        Some(Backends::DX12)
    } else {
        None
    }
}

/// Extra device-limit constraints requested on Android GLES.
///
/// Bevy decides between storage buffers and its uniform-buffer fallback by
/// checking `max_storage_buffers_per_shader_stage`. wgpu's GLES backend can
/// report a non-zero value from the fragment-stage storage-block count even
/// when the adapter lacks `DownlevelFlags::VERTEX_STORAGE` (observed on
/// Mali-G57 MC3: fragment storage blocks are reported while vertex storage
/// blocks are zero). Bevy then builds vertex-stage bind group layouts with
/// storage buffers (`mesh_layout`, `mesh_view_layout`, prepass layouts),
/// wgpu rejects them during validation with `VERTEX_STORAGE` required, and
/// the renderer's error handler exits the app in the first frames.
///
/// Constraining the limit to zero selects Bevy's uniform-buffer and dynamic
/// offset path for every stage, so no vertex-stage storage buffer is
/// requested. Desktop keeps the full adapter limits and storage-buffer path.
fn android_constrained_limits() -> WgpuLimits {
    WgpuLimits {
        max_storage_buffers_per_shader_stage: 0,
        ..WgpuLimits::defaults()
    }
}

/// Append a line of diagnostics to the app-specific external log file that
/// the Java entry screen displays after repeated native crashes.
#[cfg(target_os = "android")]
fn append_crash_log(text: &str) {
    use std::io::Write;

    let Ok(storage) = std::env::var("EXTERNAL_STORAGE") else {
        return;
    };
    let dir = std::path::PathBuf::from(storage).join("Android/data/dev.itsthazg.studlume/files");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("rust-crash.log"))
    {
        // Never let diagnostics grow without bound (the Java entry screen
        // also rotates oversized logs when the app is launched).
        const MAX_LOG_BYTES: u64 = 512 * 1024;
        if file.metadata().map(|m| m.len()).unwrap_or(0) > MAX_LOG_BYTES {
            return;
        }
        let _ = file.write_all(text.as_bytes());
    }
}

/// Record a startup/state milestone in the crash log. Milestones show how
/// far the native side got when the process dies without a Rust panic
/// (for example a driver crash or a process kill).
pub(crate) fn log_milestone(text: &str) {
    #[cfg(target_os = "android")]
    append_crash_log(&format!("{text}\n"));
    #[cfg(not(target_os = "android"))]
    let _ = text;
}

/// Persist rendering errors and warnings into `rust-crash.log` on Android.
///
/// Renderer failures in the engine are reported through tracing and then
/// turn into an `AppExit`, without a Rust panic or fatal signal. This layer
/// captures those messages in the same file as the lifecycle milestones so
/// the entry screen can display the exact cause.
#[cfg(target_os = "android")]
mod android_log_capture {
    use std::fmt::Write as _;

    use bevy::log::{
        tracing::{
            Event, Level, Subscriber,
            field::{Field, Visit},
        },
        tracing_subscriber::layer::{Context, Layer},
    };

    use std::sync::atomic::{AtomicU32, Ordering};

    use super::append_crash_log;

    /// Upper bound on captured engine log events per process, so a warning
    /// repeated every frame cannot flood the crash log.
    const MAX_CAPTURED_EVENTS: u32 = 300;
    static CAPTURED_EVENTS: AtomicU32 = AtomicU32::new(0);

    /// Targets whose `WARN` events are captured alongside every `ERROR`.
    const WARN_TARGETS: &[&str] = &[
        "bevy_render",
        "bevy_pbr",
        "bevy_core_pipeline",
        "bevy_winit",
        "winit",
        "wgpu",
        "naga",
    ];

    #[derive(Default)]
    struct EventMessage {
        message: String,
        fields: String,
    }

    impl Visit for EventMessage {
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            if field.name() == "message" {
                let _ = write!(self.message, "{value:?}");
            } else {
                if !self.fields.is_empty() {
                    self.fields.push(' ');
                }
                let _ = write!(self.fields, "{}={value:?}", field.name());
            }
        }
    }

    fn should_capture(level: &Level, target: &str) -> bool {
        match *level {
            Level::ERROR => true,
            Level::WARN => WARN_TARGETS.iter().any(|prefix| target.starts_with(prefix)),
            _ => false,
        }
    }

    pub(super) struct CaptureLayer;

    impl<S: Subscriber> Layer<S> for CaptureLayer {
        fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
            let meta = event.metadata();
            if !should_capture(meta.level(), meta.target()) {
                return;
            }
            if CAPTURED_EVENTS.fetch_add(1, Ordering::Relaxed) >= MAX_CAPTURED_EVENTS {
                return;
            }
            let mut message = EventMessage::default();
            event.record(&mut message);
            let fields = if message.fields.is_empty() {
                String::new()
            } else {
                format!(" ({})", message.fields)
            };
            append_crash_log(&format!(
                "LOG {} {}: {}{}\n",
                meta.level(),
                meta.target(),
                message.message,
                fields
            ));
        }
    }
}

/// Extra tracing layer for the engine's log plugin: persists renderer
/// diagnostics on Android and is a no-op everywhere else.
fn android_log_layer(_app: &mut App) -> Option<bevy::log::BoxedLayer> {
    #[cfg(target_os = "android")]
    {
        Some(Box::new(android_log_capture::CaptureLayer))
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

/// Engine logging with the crash-log capture layer and renderer warnings
/// (not just errors) enabled so GPU setup problems reach `rust-crash.log`.
fn log_plugin() -> LogPlugin {
    let mut plugin = LogPlugin {
        custom_layer: android_log_layer,
        ..default()
    };
    plugin.filter = plugin.filter.replace("wgpu=error", "wgpu=warn");
    plugin
}

/// Log the first few update-loop frames (and a coarse frame count through
/// the first five seconds) so a crash before/after the first rendered frame
/// or during the boot/loading transition can be told apart from a failure
/// during plugin setup or a stalled event loop.
fn log_startup_frames(mut frames: Local<u32>) {
    *frames += 1;
    let frame = *frames;
    if frame <= 3 || (frame <= 300 && frame.is_multiple_of(30)) {
        log_milestone(&format!("FRAME {frame}"));
    }
}

/// Record the active adapter and device limits in the crash log so the next
/// device log confirms which binding path the renderer selected.
fn log_render_diagnostics(
    device: Option<Res<RenderDevice>>,
    adapter_info: Option<Res<RenderAdapterInfo>>,
) {
    if let Some(device) = device {
        let limits = device.limits();
        log_milestone(&format!(
            "RENDER limits storage_buffers_per_stage={} uniform_buffers_per_stage={} uniform_binding_size={}",
            limits.max_storage_buffers_per_shader_stage,
            limits.max_uniform_buffers_per_shader_stage,
            limits.max_uniform_buffer_binding_size,
        ));
    }
    if let Some(info) = adapter_info {
        log_milestone(&format!(
            "RENDER adapter {} backend={:?}",
            info.name, info.backend
        ));
    }
}

/// Raw descriptor of the crash log kept open for the fatal-signal handler.
#[cfg(target_os = "android")]
static CRASH_FD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

/// Signals whose handling is wrapped by the crash logger.
#[cfg(target_os = "android")]
const LOGGED_SIGNALS: [libc::c_int; 5] = [
    libc::SIGSEGV,
    libc::SIGABRT,
    libc::SIGBUS,
    libc::SIGILL,
    libc::SIGFPE,
];

/// Handlers that were active before the crash logger (the system crash
/// reporter and the Java runtime), kept so they still run after logging.
#[cfg(target_os = "android")]
static PREVIOUS_HANDLERS: [std::sync::atomic::AtomicUsize; 5] =
    [const { std::sync::atomic::AtomicUsize::new(0) }; 5];

/// `sa_flags` of the handlers stored in [`PREVIOUS_HANDLERS`].
#[cfg(target_os = "android")]
static PREVIOUS_FLAGS: [std::sync::atomic::AtomicI32; 5] =
    [const { std::sync::atomic::AtomicI32::new(0) }; 5];

/// Writes `FATAL SIGNAL <n>` with async-signal-safe calls only, then runs the
/// handler that was installed before ours and finally lets the default
/// handler terminate the process.
#[cfg(target_os = "android")]
extern "C" fn log_fatal_signal(
    sig: libc::c_int,
    info: *mut libc::siginfo_t,
    context: *mut libc::c_void,
) {
    use std::sync::atomic::Ordering;

    let fd = CRASH_FD.load(Ordering::Relaxed);
    if fd >= 0 {
        let mut buf = [0u8; 32];
        let prefix = b"FATAL SIGNAL ";
        buf[..prefix.len()].copy_from_slice(prefix);
        let mut n = prefix.len();
        let mut value = sig.unsigned_abs();
        let mut digits = [0u8; 10];
        let mut count = 0;
        loop {
            digits[count] = b'0' + (value % 10) as u8;
            value /= 10;
            count += 1;
            if value == 0 {
                break;
            }
        }
        while count > 0 {
            count -= 1;
            buf[n] = digits[count];
            n += 1;
        }
        buf[n] = b'\n';
        n += 1;
        unsafe {
            libc::write(fd, buf.as_ptr().cast(), n);
        }
    }
    // Chain to the previous handler so the system still produces its own
    // crash report (tombstone) and the Java runtime keeps working.
    if let Some(index) = LOGGED_SIGNALS.iter().position(|&logged| logged == sig) {
        let previous = PREVIOUS_HANDLERS[index].load(Ordering::Relaxed);
        let flags = PREVIOUS_FLAGS[index].load(Ordering::Relaxed);
        let own = log_fatal_signal as *const () as usize;
        if previous != libc::SIG_DFL && previous != libc::SIG_IGN && previous != own {
            unsafe {
                if flags & libc::SA_SIGINFO != 0 {
                    let handler = std::mem::transmute::<
                        usize,
                        extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut libc::c_void),
                    >(previous);
                    handler(sig, info, context);
                } else {
                    let handler =
                        std::mem::transmute::<usize, extern "C" fn(libc::c_int)>(previous);
                    handler(sig);
                }
            }
        }
    }
    unsafe {
        libc::signal(sig, libc::SIG_DFL);
        libc::raise(sig);
    }
}

/// Log fatal signals (driver crashes, aborts) that bypass Rust's panic hook.
#[cfg(target_os = "android")]
fn install_signal_logger() {
    use std::sync::atomic::{AtomicBool, Ordering};

    // The native entry point can run more than once in a process; installing
    // twice would make the handler chain to itself.
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    if INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }

    if let Ok(storage) = std::env::var("EXTERNAL_STORAGE") {
        let dir =
            std::path::PathBuf::from(storage).join("Android/data/dev.itsthazg.studlume/files");
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("rust-crash.log"))
        {
            use std::os::fd::IntoRawFd;
            CRASH_FD.store(file.into_raw_fd(), Ordering::Relaxed);
        }
    }
    unsafe {
        for (index, sig) in LOGGED_SIGNALS.into_iter().enumerate() {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = log_fatal_signal as *const () as usize;
            action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
            let mut previous: libc::sigaction = std::mem::zeroed();
            if libc::sigaction(sig, &action, &mut previous) == 0 {
                PREVIOUS_HANDLERS[index].store(previous.sa_sigaction, Ordering::Relaxed);
                PREVIOUS_FLAGS[index].store(previous.sa_flags, Ordering::Relaxed);
            }
        }
    }
}

/// Version code injected by the Android build, used to label crash logs.
#[cfg(target_os = "android")]
const BUILD_CODE: &str = match option_env!("STUDLUME_VERSION_CODE") {
    Some(code) => code,
    None => "dev",
};

/// Record this native startup (and any later panic with backtrace) so the
/// entry screen can show why the game died instead of vanishing silently.
#[cfg(target_os = "android")]
fn install_crash_logger() {
    std::panic::set_hook(Box::new(|info| {
        let text = format!(
            "RUST PANIC: {info}\nBacktrace:\n{}\n---\n",
            std::backtrace::Backtrace::force_capture()
        );
        append_crash_log(&text);
    }));
    install_signal_logger();
    let started_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    append_crash_log(&format!(
        "START {started_ms} pid={} build={BUILD_CODE}\n",
        std::process::id()
    ));
}

#[cfg(not(target_os = "android"))]
fn install_crash_logger() {}

/// Application entry point. The engine entry macro generates the Android entry glue
/// while the desktop binary in `src/main.rs` calls this function directly.
#[bevy_main]
pub fn main() {
    install_crash_logger();
    log_milestone("MAIN enter");
    // The Android event loop can only be created once per process. A second
    // native main call means the Activity was recreated while the process
    // survived; building the app again would panic with RecreationAttempt.
    // Exit cleanly instead so the next launch starts from a fresh process.
    #[cfg(target_os = "android")]
    {
        use std::sync::atomic::{AtomicU32, Ordering};
        static MAIN_CALLS: AtomicU32 = AtomicU32::new(0);
        let call = MAIN_CALLS.fetch_add(1, Ordering::SeqCst) + 1;
        log_milestone(&format!("MAIN call {call}"));
        if call > 1 {
            log_milestone("MAIN second call in one process: exiting");
            std::process::exit(0);
        }
    }
    // Mobile wants reactive/low-power friendly winit settings; desktop wants
    // a continuous loop while focused.
    let winit_settings = if cfg!(target_os = "android") {
        WinitSettings::mobile()
    } else {
        WinitSettings::game()
    };

    let mut default_plugins = DefaultPlugins
        .set(WindowPlugin {
            primary_window: Some(Window {
                title: "StudLume".into(),
                resolution: WindowResolution::new(1280, 720),
                ..default()
            }),
            ..default()
        })
        .set(log_plugin());
    // GilRs has no Android backend and its plugin fails with an error log on
    // startup; gamepads are only wired up on desktop.
    #[cfg(target_os = "android")]
    {
        default_plugins = default_plugins.disable::<bevy::gilrs::GilrsPlugin>();
    }
    if let Some(backends) = platform_backends() {
        let mut wgpu_settings = WgpuSettings {
            backends: Some(backends),
            // Automatic lets the driver pick the highest OpenGL ES 3.x
            // version it supports (3.2 where available).
            gles3_minor_version: Gles3MinorVersion::Automatic,
            ..default()
        };
        if cfg!(target_os = "android") {
            wgpu_settings.constrained_limits = Some(android_constrained_limits());
        }
        default_plugins = default_plugins.set(RenderPlugin {
            render_creation: wgpu_settings.into(),
            ..default()
        });
    }

    let mut app = App::new();
    app.add_plugins(default_plugins)
        .insert_resource(winit_settings)
        .init_state::<AppState>()
        .insert_resource(ClearColor(Color::srgb(0.42, 0.62, 0.88)))
        .add_plugins(PhysicsPlugins::default())
        .insert_resource(Gravity(Vec3::NEG_Y * GRAVITY))
        .configure_sets(
            Update,
            (
                GameSet::Input,
                GameSet::Camera,
                GameSet::Movement,
                GameSet::Lighting,
                GameSet::Ui,
            )
                .chain(),
        )
        .add_plugins((
            camera::CameraPlugin,
            lighting::LightingPlugin,
            templates::TemplatePlugin,
            player::PlayerPlugin,
            input::InputPlugin,
            ui::UiPlugin,
            loading::LoadingPlugin,
            fonts::FontsPlugin,
        ))
        .add_systems(Startup, log_render_diagnostics)
        .add_systems(Last, log_startup_frames);
    #[cfg(target_os = "android")]
    app.add_plugins(android_gles::AndroidGlesPlugin);
    log_milestone("MAIN plugins built");
    log_milestone("MAIN run");
    let exit = app.run();
    log_milestone(&format!("EXIT {exit:?}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_limits_select_uniform_buffer_path() {
        let limits = android_constrained_limits();
        assert_eq!(limits.max_storage_buffers_per_shader_stage, 0);
        let defaults = WgpuLimits::defaults();
        assert_eq!(
            limits.max_uniform_buffers_per_shader_stage,
            defaults.max_uniform_buffers_per_shader_stage
        );
        assert_eq!(
            limits.max_uniform_buffer_binding_size,
            defaults.max_uniform_buffer_binding_size
        );
    }
}
