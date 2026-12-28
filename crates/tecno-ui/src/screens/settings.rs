use dioxus::prelude::*;

use crate::components::{Switch, songs};
use crate::icons::{Ico, Icon};
use crate::screens::library::rescan;
use crate::state::{Sheet, View, core, platform, use_app};

#[component]
pub fn Settings() -> Element {
    let app = use_app();
    let _ = app.lib_version.read();
    let s = app.settings.read().clone();
    let android = platform().name() == "android";
    let xf = s.crossfade_ms / 1000;
    let total = core().lib.count(None);
    let saved = core().lib.count(Some(tecno_core::Source::Downloaded));
    let clips = core().lib.clip_count();
    let scanning = core().is_scanning();
    let _ = app.sound_version.read();
    let (done, all) = core().analysis_progress();
    let left = all - done;
    let fx_name = tecno_core::player::dsp::EFFECT_PRESETS
        .iter()
        .find(|(_, p)| *p == s.effects)
        .map(|(n, _)| *n)
        .unwrap_or("Custom");
    rsx! {
        div { class: "settings",
            div { class: "set-hero",
                img { src: "{crate::ASSETS}/mark.svg", alt: "" }
                div { b { "TecnoMusic" } small { "Version {tecno_core::VERSION}" } }
            }

            div { class: "group-title", "Sound" }
            div { class: "group",
                button { class: "set", onclick: move |_| { let mut sh = app.sheet; sh.set(Some(Sheet::Effects)); },
                    div { b { "Sound effects" } small { "{fx_name}" } }
                    Ico { icon: Icon::Sparkle }
                }
                button { class: "set", onclick: move |_| { let mut sh = app.sheet; sh.set(Some(Sheet::Equalizer)); },
                    div { b { "Equalizer" } small { if s.eq.enabled { "On" } else { "Off" } } }
                    Ico { icon: Icon::Eq }
                }
                div { class: "set",
                    div { b { "Crossfade" } small { if xf == 0 { "Off" } else { "{xf} s between songs" } } }
                    input { r#type: "range", min: "0", max: "12", value: "{xf}", aria_label: "Crossfade seconds",
                        oninput: move |e| { let v: u32 = e.value().parse().unwrap_or(0); app.update_settings(|x| x.crossfade_ms = v * 1000); } }
                }
                div { class: "set",
                    div { b { "Gapless playback" } small { "No silence between songs" } }
                    Switch { on: s.gapless, label: "Gapless", onchange: move |on| app.update_settings(|x| x.gapless = on) }
                }
            }

            div { class: "group-title", "Playback" }
            div { class: "group",
                div { class: "set",
                    div { b { "Even volume" } small { "Quiet and loud songs play at the same level" } }
                    Switch { on: s.level, label: "Even volume", onchange: move |on| app.update_settings(|x| x.level = on) }
                }
                div { class: "set",
                    div { b { "Skip silence" } small { "Cuts the quiet at the start and end of songs" } }
                    Switch { on: s.trim, label: "Skip silence", onchange: move |on| app.update_settings(|x| x.trim = on) }
                }
                if left > 0 {
                    div { class: "set", div { b { "Measuring your songs" } small { "{done} of {done + left} done. These two work on measured songs." } } }
                }
            }

            div { class: "group-title", "Library" }
            div { class: "group",
                div { class: "set",
                    div { b { "Scan this phone" }
                        small { if scanning { "Scanning…" } else { "{songs(total as usize)} found. Copies and {clips} short clips are hidden" } }
                    }
                    button { class: "btn ghost press", disabled: scanning, onclick: move |_| rescan(app), "Scan" }
                }
                if android && !platform().has_media_permission() {
                    div { class: "set",
                        div { b { "Music access" } small { "Allow TecnoMusic to read audio on this phone" } }
                        button { class: "btn primary press", onclick: move |_| platform().request_media_permission(), "Allow" }
                    }
                }
                if !android {
                    div { class: "set",
                        div { b { "Add a folder" } small { "Scan another folder for music" } }
                        button { class: "btn ghost press", onclick: move |_| {
                            if let Some(f) = platform().pick_folder() {
                                app.update_settings(|x| if !x.extra_music_folders.contains(&f) { x.extra_music_folders.push(f.clone()) });
                                rescan(app);
                            }
                        }, Ico { icon: Icon::Folder } "Add" }
                    }
                }
                div { class: "set",
                    div { b { "Show short clips" } small { "Voice notes and sound effects" } }
                    Switch { on: s.show_clips, label: "Show short clips", onchange: move |on| app.update_settings(|x| x.show_clips = on) }
                }
                div { class: "set",
                    div { b { "Find covers and lyrics" } small { "Looks up song names in open music databases" } }
                    Switch { on: s.lookups, label: "Find covers and lyrics", onchange: move |on| app.update_settings(|x| x.lookups = on) }
                }
                button { class: "set", onclick: move |_| app.push(View::Downloads),
                    div { b { "Downloads" } small { "{songs(saved as usize)} saved on this phone" } }
                    Ico { icon: Icon::Download }
                }
                div { class: "set",
                    div { b { "Clear cache" } small { "Saved lyrics and unused covers. Downloads stay." } }
                    button { class: "btn ghost press", onclick: move |_| { core().clear_cache(); app.refresh_library(); app.toast("Cache cleared"); }, "Clear" }
                }
            }

            div { class: "group-title", "Display" }
            div { class: "group",
                div { class: "set",
                    div { b { "Reduce effects" } small { "Less blur and motion, for older phones" } }
                    Switch { on: s.reduce_effects || (app.auto_reduce)(), label: "Reduce effects", onchange: move |on| {
                        let mut auto = app.auto_reduce;
                        auto.set(false);
                        app.update_settings(|x| x.reduce_effects = on);
                    } }
                }
                div { class: "set",
                    div { b { "Visualizer" } small { "Bars that move with the music in the player" } }
                    Switch { on: s.visualizer, label: "Visualizer", onchange: move |on| app.update_settings(|x| x.visualizer = on) }
                }
                if platform().has_discord() {
                    div { class: "set",
                        div { b { "Show on Discord" } small { "Your profile shows the song you're playing. Needs the Discord app on this phone" } }
                        Switch { on: s.discord, label: "Show on Discord", onchange: move |on| app.update_settings(|x| x.discord = on) }
                    }
                }
                if android {
                    div { class: "set",
                        div { b { "Shake to skip" } small { "Shake the phone twice for the next song" } }
                        Switch { on: s.shake_skip, label: "Shake to skip", onchange: move |on: bool| {
                            app.update_settings(|x| x.shake_skip = on);
                            platform().set_shake(on);
                        } }
                    }
                    div { class: "set",
                        div { b { "Floating player" } small { "A pill over other apps" } }
                        Switch { on: s.island_overlay, label: "Floating player", onchange: move |on: bool| {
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

            div { class: "group-title", "About" }
            div { class: "group",
                button { class: "set", onclick: move |_| app.push(View::Stats),
                    div { b { "Your listening" } small { "Minutes, top artists and your sound" } }
                    Ico { icon: Icon::Chart }
                }
                button { class: "set", onclick: move |_| app.push(View::Credits),
                    div { b { "Licences and credits" } }
                    Ico { icon: Icon::Info }
                }
            }
            div { class: "about", "Made and maintained by Tecnolegend. Open source under the MIT licence." }
        }
    }
}
