use dioxus::prelude::*;

use crate::components::Switch;
use crate::icons::{Ico, Icon};
use crate::screens::library::rescan;
use crate::state::{Sheet, View, core, platform, use_app};

pub const ACCENTS: [(&str, &str); 6] = [
    ("Crimson", "#E5171F"),
    ("Ember", "#FF5A1F"),
    ("Rose", "#E8175D"),
    ("Violet", "#8B3DFF"),
    ("Ocean", "#1F7AE5"),
    ("Mint", "#12B886"),
];

#[component]
pub fn Settings() -> Element {
    let app = use_app();
    let s = app.settings.read().clone();
    let android = platform().name() == "android";
    let xf = s.crossfade_ms / 1000;
    let roots = core().music_roots();
    let roots_label = if roots.is_empty() {
        "None found yet".to_string()
    } else {
        roots
            .iter()
            .map(|r| r.display().to_string())
            .collect::<Vec<_>>()
            .join(" · ")
    };
    let clips = core().lib.clip_count();
    let clips_label = if clips == 0 {
        "Sound effects and voice notes stay hidden.".to_string()
    } else {
        format!("{clips} sound effects and voice notes hidden")
    };
    rsx! {
        div { class: "settings",
            div { class: "group-title", "Playback" }
            div { class: "group glass",
                div { class: "set",
                    div { b { "Crossfade" } small { if xf == 0 { "Off" } else { "{xf} s between songs" } } }
                    input { r#type: "range", min: "0", max: "12", value: "{xf}", aria_label: "Crossfade seconds",
                        oninput: move |e| { let v: u32 = e.value().parse().unwrap_or(0); app.update_settings(|x| x.crossfade_ms = v * 1000); } }
                }
                div { class: "set",
                    div { b { "Gapless playback" } small { "No silence between songs." } }
                    Switch { on: s.gapless, label: "Gapless", onchange: move |on| app.update_settings(|x| x.gapless = on) }
                }
                button { class: "set", style: "width:100%;text-align:left", onclick: move |_| { let mut sh = app.sheet; sh.set(Some(Sheet::Equalizer)); },
                    div { b { "Equalizer" } small { if s.eq.enabled { "On" } else { "Off" } } }
                    Ico { icon: Icon::Eq }
                }
                div { class: "set",
                    div { b { "Volume" } small { "{(s.volume * 100.0).round()}%" } }
                    input { r#type: "range", min: "0", max: "100", value: "{(s.volume * 100.0).round()}", aria_label: "Volume",
                        oninput: move |e| { let v: f32 = e.value().parse().unwrap_or(100.0); app.update_settings(|x| x.volume = v / 100.0); } }
                }
            }

            div { class: "group-title", "Look & feel" }
            div { class: "group glass",
                div { class: "set",
                    div { b { "Reduce effects" } small { "Less blur and motion, for older phones." } }
                    Switch { on: s.reduce_effects || (app.auto_reduce)(), label: "Reduce effects", onchange: move |on| {
                        let mut auto = app.auto_reduce;
                        auto.set(false);
                        app.update_settings(|x| x.reduce_effects = on);
                    } }
                }
                div { class: "set",
                    div { b { "Accent colour" } }
                    div { class: "swatches",
                        for (name, hex) in ACCENTS {
                            button { key: "{name}", aria_label: "{name}", class: if s.accent == hex { "on" } else { "" }, style: "--c:{hex}",
                                onclick: move |_| app.update_settings(|x| x.accent = hex.to_string()) }
                        }
                    }
                }
                div { class: "set",
                    div { b { "Dynamic Island" } small { "Tap to expand, swipe to skip." } }
                    Switch { on: s.island, label: "Dynamic Island", onchange: move |on| app.update_settings(|x| x.island = on) }
                }
                if android {
                    div { class: "set",
                        div { b { "Island over other apps" } small { "Keep the island on screen in other apps." } }
                        Switch { on: s.island_overlay, label: "Island over other apps", onchange: move |on: bool| {
                            if on && !platform().has_overlay_permission() {
                                platform().request_overlay_permission();
                                app.toast("Allow “Display over other apps”, then come back");
                            }
                            app.update_settings(|x| x.island_overlay = on);
                            platform().set_overlay_enabled(on);
                        } }
                    }
                }
            }

            div { class: "group-title", "Library" }
            div { class: "group glass",
                div { class: "set",
                    div { b { "Music folders" }
                        small { "{roots_label}" }
                    }
                    button { class: "btn ghost press", onclick: move |_| rescan(app), "Rescan" }
                }
                if android && !platform().has_media_permission() {
                    div { class: "set",
                        div { b { "Music access" } small { "Allow TecnoMusic to read audio files on this phone." } }
                        button { class: "btn primary press", onclick: move |_| platform().request_media_permission(), "Allow" }
                    }
                }
                if !android {
                    div { class: "set",
                        div { b { "Add a folder" } small { "Scan another folder for music." } }
                        button { class: "btn ghost press", onclick: move |_| {
                            if let Some(f) = platform().pick_folder() {
                                app.update_settings(|x| if !x.extra_music_folders.contains(&f) { x.extra_music_folders.push(f.clone()) });
                                rescan(app);
                            }
                        }, Ico { icon: Icon::Folder } "Add" }
                    }
                }
                div { class: "set",
                    div { b { "Show short clips" } small { "{clips_label}" } }
                    Switch { on: s.show_clips, label: "Show short clips", onchange: move |on| app.update_settings(|x| x.show_clips = on) }
                }
                div { class: "set",
                    div { b { "Clear cache" } small { "Downloads stay." } }
                    button { class: "btn ghost press", onclick: move |_| { core().clear_cache(); app.refresh_library(); app.toast("Cache cleared"); }, "Clear" }
                }
            }

            div { class: "group-title", "You" }
            div { class: "group glass",
                button { class: "set", style: "width:100%;text-align:left", onclick: move |_| app.push(View::Stats),
                    div { b { "Your listening" } small { "Minutes, top artists and your sound" } }
                    Ico { icon: Icon::Chart }
                }
                button { class: "set", style: "width:100%;text-align:left", onclick: move |_| app.push(View::Credits),
                    div { b { "Licences and credits" } }
                    Ico { icon: Icon::Info }
                }
            }

            div { class: "about",
                img { src: "{crate::ASSETS}/logo-lockup.svg", alt: "TecnoMusic" }
                "Version {tecno_core::VERSION}"
                br {}
                "© 2026 Tecnolegend. All rights reserved."
            }
        }
    }
}
