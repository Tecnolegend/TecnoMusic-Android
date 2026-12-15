use dioxus::prelude::*;
use tecno_core::Provider;

use crate::components::Switch;
use crate::icons::{Ico, Icon};
use crate::screens::library::rescan;
use crate::state::{Sheet, core, platform, use_app};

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
    let mut jamendo = use_signal(|| s.jamendo_client_id.clone());
    let mut audius = use_signal(|| s.audius_api_key.clone());
    rsx! {
        div { class: "settings",
            div { class: "group-title", "Playback" }
            div { class: "group glass",
                div { class: "set",
                    div { b { "Online mode" } small { "Off means Offline: no network at all. Only music on this device and your downloads." } }
                    Switch { on: !s.offline, label: "Online mode", onchange: move |on: bool| { app.update_settings(|x| x.offline = !on); app.toast(if on { "Back online" } else { "Offline: zero network requests" }); } }
                }
                div { class: "set",
                    div { b { "Crossfade" } small { if xf == 0 { "Off" } else { "{xf} s between songs" } } }
                    input { r#type: "range", min: "0", max: "12", value: "{xf}", aria_label: "Crossfade seconds",
                        oninput: move |e| { let v: u32 = e.value().parse().unwrap_or(0); app.update_settings(|x| x.crossfade_ms = v * 1000); } }
                }
                div { class: "set",
                    div { b { "Gapless playback" } small { "Opens the next song early so albums play without gaps." } }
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
                    div { b { "Reduce effects" } small { "No live blur or drifting light. Turns on by itself for a session if frames drop." } }
                    Switch { on: s.reduce_effects || (app.auto_reduce)(), label: "Reduce effects", onchange: move |on| {
                        let mut auto = app.auto_reduce;
                        auto.set(false);
                        app.update_settings(|x| x.reduce_effects = on);
                    } }
                }
                div { class: "set",
                    div { b { "Accent" } small { "Red is the TecnoMusic default." } }
                    div { class: "swatches",
                        for (name, hex) in ACCENTS {
                            button { key: "{name}", aria_label: "{name}", class: if s.accent == hex { "on" } else { "" }, style: "--c:{hex}",
                                onclick: move |_| app.update_settings(|x| x.accent = hex.to_string()) }
                        }
                    }
                }
                div { class: "set",
                    div { b { "Dynamic Island" } small { "Live pill at the top of the app: tap to expand, swipe to skip." } }
                    Switch { on: s.island, label: "Dynamic Island", onchange: move |on| app.update_settings(|x| x.island = on) }
                }
                if android {
                    div { class: "set",
                        div { b { "Island over other apps" } small { "Off by default. Shows the island while you use other apps. Needs “Display over other apps”." } }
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

            div { class: "group-title", "Online sources" }
            div { class: "group glass",
                for p in Provider::ALL {
                    div { key: "{p.as_str()}", class: "set",
                        div { b { "{p.label()}" } small { {match p {
                            Provider::Jamendo => "Creative Commons music, official API. Downloads where artists allow.",
                            Provider::Audius => "Independent artists, official API. Downloads only when the artist enables them.",
                            Provider::InternetArchive => "Public-domain and Creative Commons recordings.",
                        }} } }
                        Switch { on: s.providers.contains(&p), label: "{p.label()}", onchange: move |on: bool| app.update_settings(|x| {
                            x.providers.retain(|q| *q != p);
                            if on { x.providers.push(p); }
                        }) }
                    }
                }
                div { class: "set col",
                    div { b { "Jamendo client ID" } small { "Free from devportal.jamendo.com. Stored only on this device." } }
                    input { r#type: "password", value: "{jamendo}", placeholder: "client_id", autocomplete: "off",
                        oninput: move |e| jamendo.set(e.value()),
                        onchange: move |_| { let v = jamendo(); app.update_settings(|x| x.jamendo_client_id = v.trim().to_string()); app.toast("Saved"); } }
                }
                div { class: "set col",
                    div { b { "Audius API key (optional)" } small { "Audius works without one." } }
                    input { r#type: "password", value: "{audius}", placeholder: "api_key", autocomplete: "off",
                        oninput: move |e| audius.set(e.value()),
                        onchange: move |_| { let v = audius(); app.update_settings(|x| x.audius_api_key = v.trim().to_string()); app.toast("Saved"); } }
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
                    div { b { "Clear cache" } small { "Removes temporary files. Downloads stay." } }
                    button { class: "btn ghost press", onclick: move |_| { core().clear_cache(); app.refresh_library(); app.toast("Cache cleared"); }, "Clear" }
                }
            }

            div { class: "about",
                img { src: "{crate::ASSETS}/logo-lockup.svg", alt: "TecnoMusic" }
                "Version {tecno_core::VERSION} · {core().player.status().output}"
                br {}
                "Music from Jamendo, Audius and the Internet Archive is streamed through their official APIs under each track's licence. TecnoMusic never downloads a song its artist or provider has not allowed."
                br {}
                "© 2026 Tecnolegend. All rights reserved."
            }
        }
    }
}
