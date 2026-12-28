//! Android bridge: JNI entry points called by the Kotlin shell, and calls back
//! into it for the media session, permissions and the island overlay.
//!
//! Kotlin side: `com.tecnolegend.tecnomusic.TecnoBridge` (in apps/tecnomusic/android).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::jboolean;
use jni::{JNIEnv, JavaVM};
use tecno_core::presence::Presence;
use tecno_core::{Command, Core, Paths, PlayState};

struct Bridge {
    vm: JavaVM,
    class: GlobalRef,
}

static BRIDGE: OnceLock<Bridge> = OnceLock::new();
static PATHS: OnceLock<Paths> = OnceLock::new();
static CORE: OnceLock<Arc<Core>> = OnceLock::new();
static MEDIA_PERMISSION: AtomicBool = AtomicBool::new(false);
static OVERLAY_PERMISSION: AtomicBool = AtomicBool::new(false);
static PENDING_SCAN: Mutex<bool> = Mutex::new(false);
/// Last connectivity report: 0 unknown, 1 offline, 2 online. Kept so a report
/// that arrives before the core starts still applies.
static NET: AtomicU8 = AtomicU8::new(0);

/// `TecnoBridge.nativeInit(files, cache, music, downloads, hasMedia, hasOverlay)`;
/// called from MainActivity.onCreate before the Rust app starts.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tecnolegend_tecnomusic_TecnoBridge_nativeInit(
    mut env: JNIEnv,
    class: JClass,
    files: JString,
    cache: JString,
    music: JString,
    downloads: JString,
    has_media: jboolean,
    has_overlay: jboolean,
) {
    let s = |env: &mut JNIEnv, j: &JString| -> String {
        env.get_string(j).map(|s| s.into()).unwrap_or_default()
    };
    let files = PathBuf::from(s(&mut env, &files));
    let cache = PathBuf::from(s(&mut env, &cache));
    let music = s(&mut env, &music);
    let downloads = PathBuf::from(s(&mut env, &downloads));
    MEDIA_PERMISSION.store(has_media != 0, Ordering::SeqCst);
    OVERLAY_PERMISSION.store(has_overlay != 0, Ordering::SeqCst);
    let _ = PATHS.set(Paths {
        data: files.join("data"),
        cache,
        downloads,
        music: music
            .split('|')
            .filter(|m| !m.is_empty())
            .map(PathBuf::from)
            .collect(),
    });
    if BRIDGE.get().is_none()
        && let (Ok(vm), Ok(class)) = (env.get_java_vm(), env.new_global_ref(class))
    {
        let _ = BRIDGE.set(Bridge { vm, class });
    }
}

/// `TecnoBridge.nativeCommand(cmd)` from the notification, media buttons,
/// audio focus, the overlay island and permission results.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tecnolegend_tecnomusic_TecnoBridge_nativeCommand(
    mut env: JNIEnv,
    _class: JClass,
    cmd: JString,
) {
    let cmd: String = env.get_string(&cmd).map(|s| s.into()).unwrap_or_default();
    if let Some(v) = cmd.strip_prefix("net:") {
        let online = v == "1";
        NET.store(if online { 2 } else { 1 }, Ordering::SeqCst);
        if let Some(core) = CORE.get() {
            core.set_network(online);
        }
        return;
    }
    let Some(core) = CORE.get() else { return };
    let p = &core.player;
    match cmd.as_str() {
        "toggle" => p.send(Command::Toggle),
        "play" => p.send(Command::Play),
        "pause" => p.send(Command::Pause),
        "next" => p.send(Command::Next),
        "prev" => p.send(Command::Previous),
        "stop" => p.send(Command::Pause),
        "media_granted" => {
            MEDIA_PERMISSION.store(true, Ordering::SeqCst);
            rescan(core);
        }
        "media_denied" => MEDIA_PERMISSION.store(false, Ordering::SeqCst),
        "overlay_granted" => OVERLAY_PERMISSION.store(true, Ordering::SeqCst),
        "overlay_denied" => OVERLAY_PERMISSION.store(false, Ordering::SeqCst),
        "rescan" => rescan(core),
        other => {
            if let Some(ms) = other.strip_prefix("seek:").and_then(|v| v.parse().ok()) {
                p.send(Command::Seek(ms));
            }
        }
    }
}

fn rescan(core: &Arc<Core>) {
    let mut pending = PENDING_SCAN.lock().unwrap_or_else(|e| e.into_inner());
    if *pending {
        return;
    }
    *pending = true;
    let core = Arc::clone(core);
    std::thread::spawn(move || {
        core.scan();
        *PENDING_SCAN.lock().unwrap_or_else(|e| e.into_inner()) = false;
    });
}

pub fn paths() -> Paths {
    // nativeInit runs in onCreate before the activity starts Rust; wait briefly
    // just in case, then fall back to the standard app paths.
    for _ in 0..50 {
        if let Some(p) = PATHS.get() {
            return p.clone();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let base = PathBuf::from("/data/data/com.tecnolegend.tecnomusic");
    Paths {
        data: base.join("files/data"),
        cache: base.join("cache"),
        downloads: base.join("files/downloads"),
        music: vec![PathBuf::from("/storage/emulated/0/Music")],
    }
}

fn jstr<'a>(env: &mut JNIEnv<'a>, s: &str) -> JObject<'a> {
    env.new_string(s)
        .map(JObject::from)
        .unwrap_or_else(|_| JObject::null())
}

/// Pushes playback state to the Kotlin media session / notification / overlay.
pub fn start_bridge(core: Arc<Core>) {
    if CORE.set(Arc::clone(&core)).is_err() {
        return; // already running (activity recreated)
    }
    match NET.load(Ordering::SeqCst) {
        1 => core.set_network(false),
        2 => core.set_network(true),
        _ => {}
    }
    std::thread::Builder::new()
        .name("tm-android-bridge".into())
        .spawn(move || {
            let mut last: Option<(String, bool, u64, u64, bool, bool)> = None;
            let mut last_push = std::time::Instant::now();
            let mut discord = DiscordState::default();
            loop {
                std::thread::sleep(Duration::from_millis(300));
                let st = core.player.status();
                if DISCORD {
                    discord.update(&st, core.settings().discord);
                }
                let Some(t) = st.track.clone() else { continue };
                let playing = matches!(st.state, PlayState::Playing | PlayState::Loading);
                let overlay = core.settings().island_overlay && OVERLAY_PERMISSION.load(Ordering::SeqCst);
                let has_art = core.local_artwork(&t).is_some();
                let key = (t.id.clone(), playing, st.duration_ms, st.position_ms / 5000, overlay, has_art);
                // Push on change, and every 5 s so the notification's clock stays right.
                if last.as_ref() == Some(&key) && last_push.elapsed() < Duration::from_secs(5) {
                    continue;
                }
                last = Some(key);
                last_push = std::time::Instant::now();
                // Streamed songs: their cover is fetched into the cache once.
                let art = core.local_artwork(&t).unwrap_or_default();
                let Some(b) = BRIDGE.get() else { continue };
                let Ok(mut env) = b.vm.attach_current_thread_permanently() else { continue };
                let strings = [
                    jstr(&mut env, &t.title),
                    jstr(&mut env, &t.artist),
                    jstr(&mut env, &t.album),
                    jstr(&mut env, &art),
                ];
                let class: &JClass = b.class.as_obj().into();
                let res = env.call_static_method(
                    class,
                    "onPlayback",
                    "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ZJJZ)V",
                    &[
                        JValue::Object(&strings[0]),
                        JValue::Object(&strings[1]),
                        JValue::Object(&strings[2]),
                        JValue::Object(&strings[3]),
                        JValue::Bool(playing as jboolean),
                        JValue::Long(st.position_ms as i64),
                        JValue::Long(st.duration_ms as i64),
                        JValue::Bool(overlay as jboolean),
                    ],
                );
                if let Err(e) = res {
                    let _ = env.exception_clear();
                    tracing::warn!("TecnoBridge.onPlayback: {e}");
                }
                for s in strings {
                    let _ = env.delete_local_ref(s);
                }
            }
        })
        .expect("spawn android bridge");
}

/// Set by `cargo xtask android` when the build includes Discord's SDK.
const DISCORD: bool = option_env!("TECNO_DISCORD").is_some();

/// Discord accepts about five updates in 20 seconds; skipping quickly through
/// songs shows only the one the listener stops at.
const DISCORD_GAP: Duration = Duration::from_secs(4);

#[derive(Default)]
struct DiscordState {
    shown: Option<Presence>,
    at: Option<std::time::Instant>,
}

impl DiscordState {
    fn update(&mut self, st: &tecno_core::Status, on: bool) {
        // Between two songs: leave the last one up instead of flickering.
        if on && st.state == PlayState::Loading {
            return;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        let next = if on { Presence::of(st, now) } else { None };
        let same = match (&self.shown, &next) {
            (Some(a), Some(b)) => a.looks_like(b),
            (None, None) => true,
            _ => false,
        };
        if same || (next.is_some() && self.at.is_some_and(|t| t.elapsed() < DISCORD_GAP)) {
            return;
        }
        push_discord(next.as_ref());
        self.shown = next;
        self.at = Some(std::time::Instant::now());
    }
}

/// `TecnoBridge.onDiscord(title, artist, album, image, start, end)`; an empty
/// title clears the profile.
fn push_discord(p: Option<&Presence>) {
    let Some(b) = BRIDGE.get() else { return };
    let Ok(mut env) = b.vm.attach_current_thread_permanently() else {
        return;
    };
    let text = |f: fn(&Presence) -> &str| p.map_or("", f);
    let strings = [
        jstr(&mut env, text(|p| &p.title)),
        jstr(&mut env, text(|p| &p.artist)),
        jstr(&mut env, text(|p| &p.album)),
        jstr(&mut env, text(|p| &p.image)),
    ];
    let class: &JClass = b.class.as_obj().into();
    let res = env.call_static_method(
        class,
        "onDiscord",
        "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;JJ)V",
        &[
            JValue::Object(&strings[0]),
            JValue::Object(&strings[1]),
            JValue::Object(&strings[2]),
            JValue::Object(&strings[3]),
            JValue::Long(p.map_or(0, |p| p.start)),
            JValue::Long(p.map_or(0, |p| p.end)),
        ],
    );
    if let Err(e) = res {
        let _ = env.exception_clear();
        tracing::warn!("TecnoBridge.onDiscord: {e}");
    }
    for s in strings {
        let _ = env.delete_local_ref(s);
    }
}

/// `TecnoBridge.request(kind)`: permissions, overlay toggles, haptics.
fn request(kind: &str) {
    let Some(b) = BRIDGE.get() else { return };
    let Ok(mut env) = b.vm.attach_current_thread_permanently() else {
        return;
    };
    let Ok(arg) = env.new_string(kind) else {
        return;
    };
    let class: &JClass = b.class.as_obj().into();
    if let Err(e) = env.call_static_method(
        class,
        "request",
        "(Ljava/lang/String;)V",
        &[JValue::Object(&arg)],
    ) {
        let _ = env.exception_clear();
        tracing::warn!("TecnoBridge.request({kind}): {e}");
    }
    let _ = env.delete_local_ref(arg);
}

pub struct AndroidPlatform;

impl tecno_ui::Platform for AndroidPlatform {
    fn name(&self) -> &'static str {
        "android"
    }
    fn has_media_permission(&self) -> bool {
        MEDIA_PERMISSION.load(Ordering::SeqCst)
    }
    fn request_media_permission(&self) {
        request("media");
    }
    fn has_overlay_permission(&self) -> bool {
        OVERLAY_PERMISSION.load(Ordering::SeqCst)
    }
    fn request_overlay_permission(&self) {
        request("overlay");
    }
    fn set_overlay_enabled(&self, on: bool) {
        request(if on { "overlay_on" } else { "overlay_off" });
    }
    fn haptic(&self) {
        request("haptic");
    }
    fn set_shake(&self, on: bool) {
        request(if on { "shake_on" } else { "shake_off" });
    }
    fn has_discord(&self) -> bool {
        DISCORD
    }
    fn exit_to_background(&self) {
        request("background");
    }
}
