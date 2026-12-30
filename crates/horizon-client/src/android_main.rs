//! Android's native entry point. The simulation and renderer are shared with desktop.
#![cfg(target_os = "android")]

#[allow(dead_code, clippy::collapsible_match)]
// Shared vanilla match structure and desktop harnesses.
mod game;
#[path = "android/game_launch.rs"]
mod game_launch;
#[path = "android/launcher.rs"]
mod launcher;
// Share the desktop launcher's actual search, compatibility checks, downloads,
// dependency resolution and Java content porting; GPUI itself is desktop-only.
// These files are formatted in the launcher's separate Rust 2021 workspace.
#[rustfmt::skip]
#[allow(dead_code)]
#[path = "../../../launcher/src/account.rs"]
mod account;
#[rustfmt::skip]
#[allow(dead_code)]
#[path = "../../../launcher/src/browser.rs"]
mod browser;
#[path = "android/dns.rs"]
mod android_dns;
#[path = "android/catalog.rs"]
mod catalog;
#[path = "android/device_preferences.rs"]
mod device_preferences;
#[path = "android/device_runtime.rs"]
mod device_runtime;
#[path = "android/diagnostics.rs"]
mod diagnostics;
#[path = "android/display.rs"]
mod display;
#[path = "android/document_bridge.rs"]
mod document_bridge;
#[path = "android/document_provider.rs"]
mod document_provider;
#[path = "android/document_store.rs"]
mod document_store;
#[path = "android/documents.rs"]
mod documents;
#[path = "android/exit_reports.rs"]
mod exit_reports;
#[path = "android/gallery.rs"]
mod gallery;
#[path = "android/native_ime.rs"]
mod native_ime;
#[path = "android/performance.rs"]
mod performance;
#[path = "android/platform.rs"]
mod platform;
#[rustfmt::skip]
#[allow(dead_code)]
#[path = "../../../launcher/src/proxy.rs"]
mod proxy;
#[path = "android/search_queue.rs"]
mod search_queue;
#[path = "android/secure_store.rs"]
mod secure_store;
#[path = "android/shader_catalog.rs"]
mod shader_catalog;
#[rustfmt::skip]
#[allow(dead_code)]
#[path = "../../../launcher/src/skins.rs"]
mod skins;
// The shared account protocol needs only the launcher's version and data path.
mod backend {
    pub const VERSION: &str = if crate::PUBLIC_BUILD {
        "0.7.7"
    } else {
        "0.7.7-dev"
    };
    static HOME: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    pub fn initialize(home: std::path::PathBuf) {
        let _ = HOME.set(home);
    }
    pub fn game_home() -> std::path::PathBuf {
        data_dir()
    }
    pub fn game_mod_api_level() -> Option<u32> {
        Some(horizon_mods::api_level::LEVEL)
    }
    pub fn data_dir() -> std::path::PathBuf {
        HOME.get().expect("android_main sets account home").clone()
    }
}

use std::cell::RefCell;
pub(crate) fn keyboard_mouse_input() -> bool {
    horizon_client::android_runtime::active_input() == catalog::InputHost::KeyboardMouse
}
pub(crate) fn configure_input_mode(mode: catalog::InputHost) {
    horizon_client::android_runtime::configure_input(mode);
}
pub(crate) fn touch_visible() -> bool {
    horizon_client::android_runtime::active_input() == catalog::InputHost::Touch
}
pub(crate) fn touch_input(touch: bool) {
    horizon_client::android_runtime::note_input(if touch {
        catalog::InputHost::Touch
    } else {
        catalog::InputHost::KeyboardMouse
    });
}
pub(crate) fn save_input_mode() {
    APP.with(|app| {
        if let Some(home) = app.borrow().as_ref().and_then(|a| a.internal_data_path()) {
            let mut config = catalog::Config::load(&home);
            let mode = horizon_client::android_runtime::input_mode();
            if config.input_host != mode {
                config.input_host = mode;
                if let Err(e) = config.save(&home) {
                    log::warn!("Saving input mode: {e}");
                }
            }
        }
    });
}
pub(crate) const PUBLIC_BUILD: bool = match option_env!("HORIZON_ANDROID_PUBLIC") {
    Some(value) => value.len() == 1 && value.as_bytes()[0] == b'1',
    None => false,
};

#[unsafe(no_mangle)]
fn android_on_create(state: &winit::platform::android::activity::OnCreateState<'_>) {
    init_logging();
    horizon_protocol::install_system_srv_lookup(android_dns::query_srv);
    if let Err(error) =
        unsafe { native_ime::initialize(state.vm_as_ptr().cast(), state.activity_as_ptr().cast()) }
    {
        log::error!("Android system keyboard initialization: {error}");
    }
}
use winit::{
    event_loop::EventLoop,
    platform::android::{EventLoopBuilderExtAndroid, activity::AndroidApp},
};

thread_local! {
    static APP: RefCell<Option<AndroidApp>> = const { RefCell::new(None) };
}

pub(crate) fn android_event_loop() -> Result<EventLoop<()>, winit::error::EventLoopError> {
    APP.with(|app| {
        EventLoop::builder()
            .with_android_app(
                app.borrow()
                    .as_ref()
                    .expect("android_main sets APP")
                    .clone(),
            )
            .build()
    })
}

fn init_logging() {
    let trace_gles = !PUBLIC_BUILD && std::env::var_os("HORIZON_GLES_TRACE").is_some();
    let mut logger = android_logger::Config::default()
        .with_max_level(if trace_gles {
            log::LevelFilter::Trace
        } else {
            log::LevelFilter::Info
        })
        .with_tag("Horizon");
    if trace_gles {
        logger = logger.with_filter(
            android_logger::FilterBuilder::new()
                .parse("info,wgpu_hal::gles=trace,wgpu_core::device=debug")
                .build(),
        );
    }
    struct LocalLogger(android_logger::AndroidLogger);
    impl log::Log for LocalLogger {
        fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
            log::Log::enabled(&self.0, metadata)
        }
        fn log(&self, record: &log::Record<'_>) {
            if !self.enabled(record.metadata()) {
                return;
            }
            log::Log::log(&self.0, record);
            diagnostics::log_line(record.level(), record.target(), &record.args().to_string());
        }
        fn flush(&self) {
            diagnostics::request_flush();
        }
    }
    static LOGGER: std::sync::OnceLock<LocalLogger> = std::sync::OnceLock::new();
    let logger = LOGGER.get_or_init(|| LocalLogger(android_logger::AndroidLogger::new(logger)));
    if log::set_logger(logger).is_ok() {
        log::set_max_level(if trace_gles {
            log::LevelFilter::Trace
        } else {
            log::LevelFilter::Info
        });
    }
}

// Ravex: the launcher installs the game from its own UI, without a native window.
static RAVEX_STAGE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static RAVEX_DONE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static RAVEX_TOTAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Blocks until installed. Returns "" on success, otherwise the error text.
#[unsafe(export_name = "Java_com_nexuzbek_launcher_RustNative_install")]
pub extern "system" fn ravex_install<'a>(
    mut env: jni::JNIEnv<'a>,
    _class: jni::objects::JClass<'a>,
    home: jni::objects::JString<'a>,
    cache: jni::objects::JString<'a>,
) -> jni::sys::jstring {
    use std::sync::atomic::Ordering::Relaxed;
    init_logging();
    let paths = env
        .get_string(&home)
        .map(String::from)
        .and_then(|h| env.get_string(&cache).map(|c| (h, String::from(c))));
    let message = match paths {
        Err(error) => error.to_string(),
        Ok((home, cache)) => std::panic::catch_unwind(move || -> std::result::Result<(), String> {
            let home = std::path::PathBuf::from(home);
            let cache = std::path::PathBuf::from(cache);
            RAVEX_STAGE.store(0, Relaxed);
            RAVEX_DONE.store(0, Relaxed);
            RAVEX_TOTAL.store(0, Relaxed);
            std::env::set_current_dir(&home).map_err(|e| e.to_string())?;
            horizon_client::android_runtime::configure_cache_dir(cache.clone());
            horizon_client::official_install::configure_download_cache_dir(cache);
            horizon_client::official_install::install_with_progress(&home, |p| {
                let stage = p.stage as u64;
                if RAVEX_STAGE.swap(stage, Relaxed) != stage {
                    RAVEX_DONE.store(0, Relaxed);
                }
                RAVEX_DONE.fetch_max(p.done, Relaxed);
                RAVEX_TOTAL.store(p.total, Relaxed);
            })
            .map_err(|e| e.to_string())
        })
        .unwrap_or_else(|_| Err("Installer crashed".into()))
        .err()
        .unwrap_or_default(),
    };
    env.new_string(message)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

/// "stage|done|total"
#[unsafe(export_name = "Java_com_nexuzbek_launcher_RustNative_progress")]
pub extern "system" fn ravex_progress<'a>(
    env: jni::JNIEnv<'a>,
    _class: jni::objects::JClass<'a>,
) -> jni::sys::jstring {
    use std::sync::atomic::Ordering::Relaxed;
    let text = format!(
        "{}|{}|{}",
        RAVEX_STAGE.load(Relaxed),
        RAVEX_DONE.load(Relaxed),
        RAVEX_TOTAL.load(Relaxed)
    );
    env.new_string(text)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

/// Input from the Java buttons, drained once per frame by the game.
pub(crate) mod ravex_input {
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    };

    pub(crate) enum Input {
        Key(String, bool),
        Scroll(f32),
        /// Menu cursor position as fractions of the screen.
        Cursor(f32, f32),
        /// Left button at the menu cursor.
        Click(bool),
        /// Action (0 down, 1 up, 2 move, 3 cancel), x and y as fractions of the screen.
        Touch(i32, f32, f32),
        /// Camera turn from the Java gyroscope, in mouse pixels.
        Look(f32, f32),
        /// Open the phone keyboard (and chat, when in the world).
        Keyboard,
    }
    pub(crate) static QUEUE: Mutex<Vec<Input>> = Mutex::new(Vec::new());
    pub(crate) static MENU: AtomicBool = AtomicBool::new(false);
    /// Frames since the Java monitor last asked.
    pub(crate) static FRAMES: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
    /// The game loop is running: Java can drop its loading screen.
    pub(crate) static READY: AtomicBool = AtomicBool::new(false);

    fn push(input: Input) {
        if let Ok(mut queue) = QUEUE.lock() {
            queue.push(input);
        }
    }

    #[unsafe(export_name = "Java_com_nexuzbek_launcher_RustNative_key")]
    pub extern "system" fn key<'a>(
        mut env: jni::JNIEnv<'a>,
        _class: jni::objects::JClass<'a>,
        token: jni::objects::JString<'a>,
        down: jni::sys::jboolean,
    ) {
        if let Ok(token) = env.get_string(&token) {
            push(Input::Key(token.into(), down != 0));
        }
    }

    #[unsafe(export_name = "Java_com_nexuzbek_launcher_RustNative_scroll")]
    pub extern "system" fn scroll<'a>(
        _env: jni::JNIEnv<'a>,
        _class: jni::objects::JClass<'a>,
        y: jni::sys::jfloat,
    ) {
        push(Input::Scroll(y));
    }

    #[unsafe(export_name = "Java_com_nexuzbek_launcher_RustNative_touch")]
    pub extern "system" fn touch<'a>(
        _env: jni::JNIEnv<'a>,
        _class: jni::objects::JClass<'a>,
        action: jni::sys::jint,
        x: jni::sys::jfloat,
        y: jni::sys::jfloat,
    ) {
        push(Input::Touch(action, x, y));
    }

    #[unsafe(export_name = "Java_com_nexuzbek_launcher_RustNative_cursor")]
    pub extern "system" fn cursor<'a>(
        _env: jni::JNIEnv<'a>,
        _class: jni::objects::JClass<'a>,
        x: jni::sys::jfloat,
        y: jni::sys::jfloat,
    ) {
        push(Input::Cursor(x, y));
    }

    #[unsafe(export_name = "Java_com_nexuzbek_launcher_RustNative_click")]
    pub extern "system" fn click<'a>(
        _env: jni::JNIEnv<'a>,
        _class: jni::objects::JClass<'a>,
        down: jni::sys::jboolean,
    ) {
        push(Input::Click(down != 0));
    }

    #[unsafe(export_name = "Java_com_nexuzbek_launcher_RustNative_look")]
    pub extern "system" fn look<'a>(
        _env: jni::JNIEnv<'a>,
        _class: jni::objects::JClass<'a>,
        dx: jni::sys::jfloat,
        dy: jni::sys::jfloat,
    ) {
        push(Input::Look(dx, dy));
    }

    #[unsafe(export_name = "Java_com_nexuzbek_launcher_RustNative_keyboard")]
    pub extern "system" fn keyboard<'a>(
        _env: jni::JNIEnv<'a>,
        _class: jni::objects::JClass<'a>,
    ) {
        push(Input::Keyboard);
    }

    #[unsafe(export_name = "Java_com_nexuzbek_launcher_RustNative_frames")]
    pub extern "system" fn frames<'a>(
        _env: jni::JNIEnv<'a>,
        _class: jni::objects::JClass<'a>,
    ) -> jni::sys::jint {
        FRAMES.swap(0, Relaxed)
    }

    #[unsafe(export_name = "Java_com_nexuzbek_launcher_RustNative_ready")]
    pub extern "system" fn ready<'a>(
        _env: jni::JNIEnv<'a>,
        _class: jni::objects::JClass<'a>,
    ) -> jni::sys::jboolean {
        READY.load(Relaxed).into()
    }

    #[unsafe(export_name = "Java_com_nexuzbek_launcher_RustNative_inMenu")]
    pub extern "system" fn in_menu<'a>(
        _env: jni::JNIEnv<'a>,
        _class: jni::objects::JClass<'a>,
    ) -> jni::sys::jboolean {
        MENU.load(Relaxed).into()
    }
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    use winit::platform::android::activity::input::Axis;
    for axis in [
        Axis::Vscroll,
        Axis::Hscroll,
        Axis::RelativeX,
        Axis::RelativeY,
    ] {
        app.enable_motion_axis(axis);
    }
    init_logging();
    let Some(home) = app.internal_data_path() else {
        log::error!("Android supplied no application data directory");
        return;
    };
    backend::initialize(home.clone());
    if let Err(error) = diagnostics::initialize(&home, serde_json::json!({})) {
        log::error!("Cannot initialize local diagnostics: {error}");
    }
    if let Ok(vm) = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) } {
        secure_store::initialize(vm);
    }
    let engine_data = app.asset_manager().open(c"engine-data.zip");
    APP.with(|slot| *slot.borrow_mut() = Some(app));
    let Some(cache) = platform::cache_dir() else {
        log::error!("Android supplied no application cache directory");
        return;
    };
    horizon_client::android_runtime::configure_cache_dir(cache.clone());
    horizon_client::official_install::configure_download_cache_dir(cache);
    horizon_client::android_runtime::install_clipboard(
        horizon_client::android_runtime::ClipboardHooks {
            get: platform::clipboard_get,
            set: platform::clipboard_set,
        },
    );
    if let Err(error) =
        std::fs::create_dir_all(&home).and_then(|()| std::env::set_current_dir(&home))
    {
        log::error!("Cannot open {}: {error}", home.display());
        return;
    }
    #[cfg(debug_assertions)]
    if secure_store::development_probe() {
        std::process::exit(0);
    }
    horizon_client::crash::install(home.clone(), "client");
    exit_reports::install(&home);
    let _ = std::fs::remove_file(home.join("android-error.txt"));
    if let Some(mut data) = engine_data {
        let copied = (|| -> std::io::Result<()> {
            let mut file = std::fs::File::create(home.join("engine-data.partial"))?;
            std::io::copy(&mut data, &mut file)?;
            drop(file);
            std::fs::rename(
                home.join("engine-data.partial"),
                home.join("engine-data.zip"),
            )
        })();
        if let Err(error) = copied {
            log::error!("Cannot unpack engine data: {error}");
        }
    }
    let mut launcher = launcher::Launcher::new(home.clone());
    let result = android_event_loop()
        .map_err(|e| -> Box<dyn std::error::Error> { e.into() })
        .and_then(|events| events.run_app(&mut launcher).map_err(Into::into));
    if let Err(error) = result {
        log::error!("Horizon: {error}");
        diagnostics::record_error(&error.to_string());
        horizon_client::crash::report_error(&home, "client", &*error);
        let _ = std::fs::write(home.join("android-error.txt"), error.to_string());
    }
    // Winit permits one EventLoop per process. NativeActivity otherwise keeps
    // this process cached after Quit, making the next launch fail. run_app's
    // exiting callback has completed the world save before we get here.
    drop(launcher);
    diagnostics::finish();
    platform::finish();
    APP.with(|slot| *slot.borrow_mut() = None);
    std::process::exit(0);
}
