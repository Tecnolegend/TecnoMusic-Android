//! TecnoMusic app entry point. All UI lives in `tecno-ui`, all logic in
//! `tecno-core`; this crate wires them to the platform (Android bridge or a
//! desktop dev shell) and launches the renderer.

#[cfg(target_os = "android")]
mod android;

use std::sync::{Arc, OnceLock};

use tecno_core::{Core, Paths};

/// One Core per process: Android may re-run `main` when the activity is
/// recreated while the process (and playback) lives on.
static CORE: OnceLock<Arc<Core>> = OnceLock::new();

fn main() {
    let core = CORE
        .get_or_init(|| {
            let paths = platform_paths();
            tracing::info!(
                "TecnoMusic {} data={}",
                tecno_core::VERSION,
                paths.data.display()
            );
            Core::open(paths).expect("open TecnoMusic core")
        })
        .clone();

    #[cfg(target_os = "android")]
    {
        android::start_bridge(Arc::clone(&core));
        tecno_ui::init(core, Box::new(android::AndroidPlatform));
    }
    #[cfg(not(target_os = "android"))]
    tecno_ui::init(core, Box::new(DesktopPlatform));

    launch();
}

#[cfg(feature = "desktop")]
fn launch() {
    use dioxus::desktop::{Config, LogicalSize, WindowBuilder};
    // Dev shell: phone-sized window unless TECNO_WINDOW=WxH says otherwise.
    let (w, h) = std::env::var("TECNO_WINDOW")
        .ok()
        .and_then(|v| {
            v.split_once('x')
                .map(|(a, b)| (a.parse().ok(), b.parse().ok()))
        })
        .and_then(|(a, b)| Some((a?, b?)))
        .unwrap_or((412.0, 900.0));
    let window = WindowBuilder::new()
        .with_title("TecnoMusic")
        .with_inner_size(LogicalSize::new(w, h));
    dioxus::LaunchBuilder::desktop()
        .with_cfg(
            Config::new()
                .with_window(window)
                .with_background_color((5, 5, 6, 255))
                .with_custom_head(tecno_ui::splash_head())
                .with_menu(None),
        )
        .launch(tecno_ui::App);
}

#[cfg(all(feature = "mobile", not(feature = "desktop")))]
fn launch() {
    dioxus::LaunchBuilder::mobile()
        .with_cfg(dioxus::mobile::Config::new().with_custom_head(tecno_ui::splash_head()))
        .launch(tecno_ui::App);
}

#[cfg(not(any(feature = "desktop", feature = "mobile")))]
fn launch() {
    dioxus::launch(tecno_ui::App);
}

#[cfg(target_os = "android")]
fn platform_paths() -> Paths {
    android::paths()
}

#[cfg(not(target_os = "android"))]
fn platform_paths() -> Paths {
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| ".".into());
    let base = std::env::var_os("TECNO_DATA_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share/tecnomusic"));
    Paths {
        data: base.join("data"),
        cache: base.join("cache"),
        downloads: base.join("downloads"),
        music: vec![home.join("Music")],
    }
}

#[cfg(not(target_os = "android"))]
struct DesktopPlatform;

#[cfg(not(target_os = "android"))]
impl tecno_ui::Platform for DesktopPlatform {
    fn name(&self) -> &'static str {
        "desktop"
    }
}
